//! The HTTPS + WebSocket server.
//!
//! [`run`] keeps the server alive for the life of the app: it waits for Tailscale, fetches
//! the machine's `*.ts.net` certificate, binds **only** to the Tailscale addresses, and
//! rebinds by itself after sleep, a network change or a Tailscale reconnect.

pub mod hub;
pub mod smart;
pub mod store;
mod web;
mod ws;

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::routing::get;
use axum::Router;
use axum_server::tls_rustls::RustlsConfig;
use axum_server::Handle;
use notify::{RecursiveMode, Watcher};
use sdm_tailscale::{PeerIdentity, SelfStatus, Tailscale};
use tokio::sync::watch;

pub use hub::{Hub, HubEvent, HubOptions, Identify, ServerStatus};
pub use store::{ApprovedDevice, Paths};

const CHECK_EVERY: Duration = Duration::from_secs(5);
const CERT_REFRESH: Duration = Duration::from_secs(12 * 60 * 60);

/// Installs the TLS crypto provider. Call once at startup.
#[allow(deprecated)] // ring is used to avoid aws-lc's C toolchain requirements on Windows.
pub fn init_tls() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub fn router(hub: Arc<Hub>) -> Router {
    Router::new()
        .route("/ws", get(ws::upgrade))
        .route("/user-icons/{name}", get(web::user_icon))
        .fallback(web::static_file)
        .with_state(hub)
}

/// Production identity: `tailscale whois`, cached per IP for a minute.
pub struct TailscaleIdentify {
    ts: Option<Tailscale>,
    cache: std::sync::Mutex<std::collections::HashMap<IpAddr, (Instant, PeerIdentity)>>,
}

impl TailscaleIdentify {
    pub fn new(ts: Tailscale) -> Self {
        Self { ts: Some(ts), cache: std::sync::Mutex::new(Default::default()) }
    }

    /// For machines without Tailscale (local development): every lookup fails.
    pub fn new_unavailable() -> Self {
        Self { ts: None, cache: std::sync::Mutex::new(Default::default()) }
    }
}

impl Identify for Arc<TailscaleIdentify> {
    fn identify(&self, ip: IpAddr) -> hub::BoxFuture<Result<PeerIdentity, String>> {
        let this = Arc::clone(self);
        Box::pin(async move {
            if let Ok(cache) = this.cache.lock() {
                if let Some((at, id)) = cache.get(&ip) {
                    if at.elapsed() < Duration::from_secs(60) {
                        return Ok(id.clone());
                    }
                }
            }
            let ts = this.ts.as_ref().ok_or("Tailscale is not installed")?;
            let id = ts.whois(ip).await.map_err(|e| e.to_string())?;
            if let Ok(mut cache) = this.cache.lock() {
                cache.insert(ip, (Instant::now(), id.clone()));
            }
            Ok(id)
        })
    }
}

/// Watches config.json and pushes edits made in any text editor to the phones.
pub fn spawn_config_watcher(hub: Arc<Hub>) -> Option<notify::RecommendedWatcher> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let file = hub.paths.config();
    let file_name = file.file_name().map(ToOwned::to_owned);
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            if ev.paths.iter().any(|p| p.file_name() == file_name.as_deref()) {
                let _ = tx.send(());
            }
        }
    })
    .map_err(|e| tracing::error!(error = %e, "config watcher unavailable"))
    .ok()?;
    if let Err(e) = watcher.watch(&hub.paths.root, RecursiveMode::NonRecursive) {
        tracing::error!(error = %e, "could not watch the config folder");
        return None;
    }
    tokio::spawn(async move {
        while rx.recv().await.is_some() {
            // Editors write in bursts: wait for the dust to settle.
            tokio::time::sleep(Duration::from_millis(200)).await;
            while rx.try_recv().is_ok() {}
            hub.reload_from_disk();
        }
    });
    Some(watcher)
}

fn error_status(message: String, ts: Option<&SelfStatus>) -> ServerStatus {
    ServerStatus {
        state: "error".into(),
        url: None,
        message: Some(message),
        tailscale_version: ts.map(|s| s.version.clone()),
        tailscale_version_ok: ts.is_none_or(|s| s.version_ok),
    }
}

struct Running {
    handles: Vec<Handle>,
    ips: Vec<IpAddr>,
    dns: String,
    port: u16,
    tls: RustlsConfig,
    cert_at: Instant,
    /// Cleared when any listener task ends unexpectedly.
    alive: Arc<AtomicBool>,
}

impl Running {
    fn stop(&self) {
        for h in &self.handles {
            h.graceful_shutdown(Some(Duration::from_secs(2)));
        }
    }
}

/// Runs until `shutdown` flips to true. Never returns early on errors: it reports them in
/// the hub status and retries.
pub async fn run(hub: Arc<Hub>, ts: Tailscale, mut shutdown: watch::Receiver<bool>) {
    let mut running: Option<Running> = None;
    let mut last_error = String::new();
    loop {
        let status = ts.status().await;
        match status {
            Err(e) => {
                if let Some(r) = running.take() {
                    r.stop();
                }
                let msg = e.to_string();
                if msg != last_error {
                    tracing::warn!(error = %msg, "waiting for Tailscale");
                    last_error = msg.clone();
                }
                hub.set_status(error_status(msg, None));
            }
            Ok(st) => {
                if !st.version_ok {
                    tracing::warn!(version = %st.version, "Tailscale is older than 1.104.4; please update it");
                }
                let want_port = hub.config().settings.port;
                let ips: Vec<IpAddr> = st.ips.clone();
                let stale = running.as_ref().is_some_and(|r| {
                    r.ips != ips
                        || r.dns != st.dns_name
                        || (r.port != want_port && !(want_port == 443 && r.port == 8443))
                });
                if stale {
                    tracing::info!("network changed; restarting the server");
                    if let Some(r) = running.take() {
                        r.stop();
                    }
                }
                if let Some(r) = &mut running {
                    if r.cert_at.elapsed() > CERT_REFRESH {
                        refresh_cert(&ts, &hub, r).await;
                    }
                    // A server task that died (e.g. adapter vanished during sleep) restarts.
                    if !r.alive.load(Ordering::Relaxed) {
                        r.stop();
                        running = None;
                    }
                }
                if running.is_none() {
                    match start(&hub, &ts, &st, want_port).await {
                        Ok(r) => {
                            let url = if r.port == 443 {
                                format!("https://{}/", st.dns_name)
                            } else {
                                format!("https://{}:{}/", st.dns_name, r.port)
                            };
                            hub.set_origin(Some(url.trim_end_matches('/').to_owned()));
                            tracing::info!(%url, "server running");
                            hub.set_status(ServerStatus {
                                state: "running".into(),
                                url: Some(url),
                                message: None,
                                tailscale_version: Some(st.version.clone()),
                                tailscale_version_ok: st.version_ok,
                            });
                            last_error.clear();
                            running = Some(r);
                        }
                        Err(msg) => {
                            if msg != last_error {
                                tracing::error!(error = %msg, "could not start the server");
                                last_error = msg.clone();
                            }
                            hub.set_status(error_status(msg, Some(&st)));
                        }
                    }
                }
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(CHECK_EVERY) => {}
            _ = shutdown.changed() => {
                if *shutdown.borrow() {
                    if let Some(r) = running.take() { r.stop(); }
                    return;
                }
            }
        }
    }
}

fn cert_paths(hub: &Hub) -> (PathBuf, PathBuf) {
    let dir = hub.paths.certs();
    (dir.join("cert.pem"), dir.join("key.pem"))
}

async fn ensure_cert(ts: &Tailscale, hub: &Hub, st: &SelfStatus) -> Result<(PathBuf, PathBuf), String> {
    if !st.https_enabled {
        return Err("HTTPS certificates are off for your tailnet. Turn on MagicDNS and HTTPS at \
                    login.tailscale.com/admin/dns, then wait a few seconds."
            .into());
    }
    let (cert, key) = cert_paths(hub);
    std::fs::create_dir_all(hub.paths.certs()).map_err(|e| format!("could not create the certs folder: {e}"))?;
    match ts.cert(&st.dns_name, &cert, &key).await {
        Ok(()) => Ok((cert, key)),
        // Offline but we still have a certificate from before: use it.
        Err(e) if cert.exists() && key.exists() => {
            tracing::warn!(error = %e, "could not renew the certificate; using the saved one");
            Ok((cert, key))
        }
        Err(e) => Err(format!("could not get an HTTPS certificate: {e}")),
    }
}

async fn refresh_cert(ts: &Tailscale, hub: &Hub, r: &mut Running) {
    let (cert, key) = cert_paths(hub);
    match ts.cert(&r.dns, &cert, &key).await {
        Ok(()) => match r.tls.reload_from_pem_file(&cert, &key).await {
            Ok(()) => tracing::info!("certificate refreshed"),
            Err(e) => tracing::error!(error = %e, "could not load the refreshed certificate"),
        },
        Err(e) => tracing::warn!(error = %e, "certificate refresh failed; will retry"),
    }
    r.cert_at = Instant::now();
}

async fn start(hub: &Arc<Hub>, ts: &Tailscale, st: &SelfStatus, port: u16) -> Result<Running, String> {
    if st.ips.is_empty() {
        return Err("Tailscale has no IP address for this PC yet".into());
    }
    let (cert, key) = ensure_cert(ts, hub, st).await?;
    let tls = RustlsConfig::from_pem_file(&cert, &key)
        .await
        .map_err(|e| format!("the HTTPS certificate could not be loaded: {e}"))?;

    let mut last_err = String::new();
    let ports: &[u16] = if port == 443 { &[443, 8443] } else { &[port] };
    for &p in ports {
        let mut handles = Vec::new();
        let mut ok = true;
        let alive = Arc::new(AtomicBool::new(true));
        for ip in &st.ips {
            let addr = SocketAddr::new(*ip, p);
            // Bind synchronously first so a busy port is reported, not lost in a task.
            let listener = match std::net::TcpListener::bind(addr) {
                Ok(l) => l,
                Err(e) => {
                    if ip.is_ipv6() {
                        // IPv6 is optional: phones fall back to IPv4.
                        tracing::debug!(%addr, error = %e, "skipping IPv6 address");
                        continue;
                    }
                    last_err = format!("port {p} on {ip} is busy or blocked ({e})");
                    ok = false;
                    break;
                }
            };
            let _ = listener.set_nonblocking(true);
            let handle = Handle::new();
            let server = axum_server::from_tcp_rustls(listener, tls.clone()).handle(handle.clone());
            let app = router(Arc::clone(hub)).into_make_service_with_connect_info::<SocketAddr>();
            let alive_flag = Arc::clone(&alive);
            tokio::spawn(async move {
                if let Err(e) = server.serve(app).await {
                    tracing::error!(%addr, error = %e, "server stopped");
                }
                alive_flag.store(false, Ordering::Relaxed);
            });
            handles.push(handle);
        }
        if ok && !handles.is_empty() {
            if p != port {
                tracing::warn!(port = p, "port {port} was busy; using {p} instead");
            }
            return Ok(Running {
                handles,
                ips: st.ips.clone(),
                dns: st.dns_name.clone(),
                port: p,
                tls,
                cert_at: Instant::now(),
                alive,
            });
        }
        for h in handles {
            h.shutdown();
        }
    }
    Err(last_err)
}
