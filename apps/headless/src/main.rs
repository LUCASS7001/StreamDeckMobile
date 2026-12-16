//! `sdm-headless`: runs the deck server without the tray app.
//!
//!   sdm-headless                    serve on the tailnet (HTTPS), like the desktop app
//!   sdm-headless --local 8787       serve http://127.0.0.1:8787 only (UI development)
//!   sdm-headless --dry-run          log actions instead of pressing keys
//!   sdm-headless --approve-all      skip pairing approval (development only)
//!   sdm-headless --dir <folder>     use another config folder
//!   sdm-headless --catalog          print every action type as JSON and exit

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use sdm_actions::{ActionError, AudioDevice, Chord, CommandSpec, Platform, Registry};
use sdm_server::{Hub, HubOptions, Paths, TailscaleIdentify};
use sdm_tailscale::Tailscale;

/// Logs every action instead of touching the OS. Mute state is simulated.
#[derive(Default)]
struct DryRun {
    muted: Mutex<[bool; 2]>,
}

fn idx(d: AudioDevice) -> usize {
    match d {
        AudioDevice::Mic => 0,
        AudioDevice::Speakers => 1,
    }
}

impl Platform for DryRun {
    fn send_chord(&self, c: &Chord) -> Result<(), ActionError> {
        tracing::info!(?c, "[dry-run] keys");
        Ok(())
    }
    fn shell_open(&self, t: &str, _: Option<&str>, _: Option<&str>) -> Result<(), ActionError> {
        tracing::info!(target = t, "[dry-run] open");
        Ok(())
    }
    fn focus_process(&self, exe: &str) -> Result<bool, ActionError> {
        tracing::info!(exe, "[dry-run] focus");
        Ok(true)
    }
    fn close_process(&self, exe: &str) -> Result<bool, ActionError> {
        tracing::info!(exe, "[dry-run] close");
        Ok(true)
    }
    fn run_command(&self, c: &CommandSpec) -> Result<(), ActionError> {
        tracing::info!(command = %c.command, "[dry-run] run");
        Ok(())
    }
    fn get_mute(&self, d: AudioDevice) -> Result<bool, ActionError> {
        Ok(self.muted.lock().map(|m| m[idx(d)]).unwrap_or(false))
    }
    fn set_mute(&self, d: AudioDevice, on: bool) -> Result<(), ActionError> {
        tracing::info!(?d, on, "[dry-run] mute");
        if let Ok(mut m) = self.muted.lock() {
            m[idx(d)] = on;
        }
        Ok(())
    }
    fn lock_screen(&self) -> Result<(), ActionError> {
        tracing::info!("[dry-run] lock");
        Ok(())
    }
    fn sleep(&self) -> Result<(), ActionError> {
        tracing::info!("[dry-run] sleep");
        Ok(())
    }
}

struct Args {
    local: Option<u16>,
    dry_run: bool,
    approve_all: bool,
    dir: Option<String>,
}

fn args() -> Result<Args, String> {
    let mut a = Args { local: None, dry_run: false, approve_all: false, dir: None };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--local" => a.local = Some(it.next().and_then(|p| p.parse().ok()).ok_or("--local needs a port")?),
            "--dry-run" => a.dry_run = true,
            "--approve-all" => a.approve_all = true,
            "--dir" => a.dir = Some(it.next().ok_or("--dir needs a folder")?),
            "--catalog" => {
                match serde_json::to_string_pretty(&catalog()) {
                    Ok(json) => println!("{json}"),
                    Err(e) => eprintln!("{e}"),
                }
                std::process::exit(0);
            }
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(a)
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sdm=debug".into()),
        )
        .init();
    let a = match args() {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("{e}");
            }
            eprintln!("usage: sdm-headless [--local PORT] [--dry-run] [--approve-all] [--dir FOLDER] [--catalog]");
            std::process::exit(2);
        }
    };
    sdm_server::init_tls();
    let Some(paths) = a.dir.map(Paths::at).or_else(Paths::default_location) else {
        eprintln!("could not find a config folder; pass --dir");
        std::process::exit(1);
    };
    let platform: Arc<dyn Platform> = if a.dry_run {
        tracing::warn!("dry run: actions are logged, not performed");
        Arc::new(DryRun::default())
    } else {
        Arc::from(sdm_actions::platform::native())
    };
    let ts = Tailscale::locate();
    let identify: Arc<dyn sdm_server::Identify> = match &ts {
        Ok(ts) => Arc::new(Arc::new(TailscaleIdentify::new(ts.clone()))),
        Err(_) => Arc::new(Arc::new(TailscaleIdentify::new_unavailable())),
    };
    let options = HubOptions { approve_all: a.approve_all, allow_loopback: a.local.is_some() };
    let icons = paths.icons();
    let obs = sdm_obs::Obs::spawn(tokio::runtime::Handle::current());
    let mut registry = Registry::with_builtins();
    sdm_obs::register(&mut registry, &obs);
    sdm_live::register(&mut registry);
    let hub = Hub::open(paths, registry, platform, identify, options, move || {
        let mut found = sdm_discovery::Discovery::scan();
        found.extract_icons(&icons);
        sdm_discovery::default_config(&found)
    });
    let _watcher = sdm_server::spawn_config_watcher(hub.clone());
    hub.spawn_toggle_poller();
    hub.spawn_context_loop();
    obs.on_change(hub.live_notifier("obs."));
    obs.on_levels(hub.meter_notifier());
    // Where games live, so smart switching and the Gaming mode know when one is running.
    let games_hub = hub.clone();
    tokio::task::spawn_blocking(move || games_hub.set_game_dirs(sdm_discovery::game_dirs()));

    if let Some(port) = a.local {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let listener = match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("could not bind {addr}: {e}");
                std::process::exit(1);
            }
        };
        tracing::info!("local development server on http://{addr}/");
        let app = sdm_server::router(hub).into_make_service_with_connect_info::<SocketAddr>();
        if let Err(e) = axum::serve(listener, app).await {
            eprintln!("server error: {e}");
        }
        return;
    }

    let ts = match ts {
        Ok(ts) => ts,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let (_stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let mut events = hub.subscribe_events();
    tokio::spawn(async move {
        while let Ok(ev) = events.recv().await {
            if let sdm_server::HubEvent::PairingRequest { name, os, .. } = ev {
                tracing::warn!(device = %name, %os, "pairing request: approve it in the desktop app, or restart with --approve-all");
            }
        }
    });
    sdm_server::run(hub, ts, stop_rx).await;
}

/// Every action type, OBS included, for the editor and plugin authors.
fn catalog() -> Vec<sdm_actions::ActionMeta> {
    let mut r = Registry::with_builtins();
    sdm_live::register(&mut r);
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        sdm_obs::register(&mut r, &sdm_obs::Obs::spawn(rt));
    }
    r.catalog()
}
