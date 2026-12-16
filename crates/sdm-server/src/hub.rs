//! The hub owns the live config, approved devices, pending pairings and connected phones.
//! The desktop app talks to it directly; phones talk to it through `ws.rs`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sdm_actions::{LiveCtx, Platform, Proc, Registry};
use sdm_core::{ActionSpec, Config, ConfigError, DeckView, Live, PairingState};
use sdm_tailscale::PeerIdentity;
use serde::Serialize;
use tokio::sync::{broadcast, watch};

use crate::smart::{Context, Switcher};
use crate::store::{write_atomic, ApprovedDevice, Devices, Paths};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Resolves who is behind an IP address. Production uses Tailscale whois.
pub trait Identify: Send + Sync + 'static {
    fn identify(&self, ip: IpAddr) -> BoxFuture<Result<PeerIdentity, String>>;
}

/// Messages fanned out to every connected phone session.
#[derive(Debug, Clone)]
pub enum Fanout {
    /// The config changed: rebuild and send a snapshot.
    Config,
    State {
        button: String,
        on: bool,
    },
    Mode {
        mode: String,
        auto: bool,
    },
    Live {
        button: String,
        live: Option<Live>,
    },
    /// A device was revoked on the PC: its sessions must close.
    Revoked(String),
}

/// Events for the desktop UI.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum HubEvent {
    #[serde(rename_all = "camelCase")]
    PairingRequest {
        node_id: String,
        name: String,
        os: String,
        user: String,
    },
    PairingResolved {
        node_id: String,
    },
    DevicesChanged,
    ClientsChanged {
        count: usize,
    },
    ConfigReloaded,
    ConfigError {
        message: String,
    },
    Server {
        status: ServerStatus,
    },
    ModeChanged {
        mode: String,
        /// Chosen by smart switching.
        auto: bool,
    },
    /// The layout was saved from the editor.
    ConfigSaved,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    /// "starting" | "running" | "error"
    pub state: String,
    /// The address to open on the phone.
    pub url: Option<String>,
    pub message: Option<String>,
    pub tailscale_version: Option<String>,
    /// False when Tailscale is older than 1.104.4.
    pub tailscale_version_ok: bool,
}

impl ServerStatus {
    pub fn starting() -> Self {
        Self { state: "starting".into(), url: None, message: None, tailscale_version: None, tailscale_version_ok: true }
    }
}

#[derive(Debug, Clone, Default)]
pub struct HubOptions {
    /// Approve every tailnet device without asking (development only).
    pub approve_all: bool,
    /// Accept 127.0.0.1 connections as the local machine (tests and local development).
    pub allow_loopback: bool,
}

struct Pending {
    identity: PeerIdentity,
    tx: watch::Sender<PairingState>,
}

pub struct Hub {
    pub paths: Paths,
    pub registry: Registry,
    pub platform: Arc<dyn Platform>,
    pub identify: Arc<dyn Identify>,
    pub options: HubOptions,
    config: RwLock<Arc<Config>>,
    rev: AtomicU64,
    devices: Mutex<Devices>,
    pending: Mutex<HashMap<String, Pending>>,
    toggles: Mutex<HashMap<String, bool>>,
    live: Mutex<HashMap<String, Live>>,
    /// When each live key was last refreshed.
    live_at: Mutex<HashMap<String, Instant>>,
    /// Hold keys currently down, so they can be released if the phone disappears.
    held: Mutex<HashSet<String>>,
    /// Latest process list and window in front, shared by smart switching and live keys.
    procs: Mutex<Arc<Vec<Proc>>>,
    foreground: Mutex<Option<Proc>>,
    /// Install folders of known games (lowercase, with a trailing separator) and their names.
    game_dirs: RwLock<Vec<(String, String)>>,
    clients: AtomicUsize,
    origin: RwLock<Option<String>>,
    status: watch::Sender<ServerStatus>,
    fanout: broadcast::Sender<Fanout>,
    /// Latest sound levels of the meter keys on screen. A watch channel: a slow phone just
    /// gets the newest levels, never a backlog.
    meters: watch::Sender<Arc<BTreeMap<String, f32>>>,
    events: broadcast::Sender<HubEvent>,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Hub {
    /// Loads `config.json` (creating it with `make_default` on first run) and `devices.json`.
    pub fn open(
        paths: Paths,
        registry: Registry,
        platform: Arc<dyn Platform>,
        identify: Arc<dyn Identify>,
        options: HubOptions,
        make_default: impl FnOnce() -> Config,
    ) -> Arc<Self> {
        let config = match std::fs::read_to_string(paths.config()) {
            Ok(text) => match Config::from_json(&text) {
                Ok(cfg) => cfg,
                Err(e) => {
                    // Keep the broken file for the user and start from defaults.
                    let backup = paths.root.join(format!("config.broken-{}.json", now_secs()));
                    let _ = std::fs::copy(paths.config(), &backup);
                    tracing::error!(error = %e, backup = %backup.display(), "config.json is invalid; using defaults");
                    let cfg = make_default();
                    let _ = write_atomic(&paths.config(), &cfg.to_json_pretty());
                    cfg
                }
            },
            Err(_) => {
                let cfg = make_default();
                if let Err(e) = write_atomic(&paths.config(), &cfg.to_json_pretty()) {
                    tracing::error!(error = %e, "could not write the first config.json");
                }
                tracing::info!(path = %paths.config().display(), "created a new config");
                cfg
            }
        };
        let devices = Devices::load(&paths.devices());
        let (status, _) = watch::channel(ServerStatus::starting());
        let (fanout, _) = broadcast::channel(256);
        let (meters, _) = watch::channel(Arc::new(BTreeMap::new()));
        let (events, _) = broadcast::channel(64);
        Arc::new(Self {
            paths,
            registry,
            platform,
            identify,
            options,
            config: RwLock::new(Arc::new(config)),
            rev: AtomicU64::new(1),
            devices: Mutex::new(devices),
            pending: Mutex::new(HashMap::new()),
            toggles: Mutex::new(HashMap::new()),
            live: Mutex::new(HashMap::new()),
            live_at: Mutex::new(HashMap::new()),
            held: Mutex::new(HashSet::new()),
            procs: Mutex::new(Arc::new(Vec::new())),
            foreground: Mutex::new(None),
            game_dirs: RwLock::new(Vec::new()),
            clients: AtomicUsize::new(0),
            origin: RwLock::new(None),
            status,
            fanout,
            meters,
            events,
        })
    }

    // ── config ─────────────────────────────────────────────────────────────────────────

    pub fn config(&self) -> Arc<Config> {
        self.config.read().map(|c| Arc::clone(&c)).unwrap_or_else(|p| Arc::clone(&p.into_inner()))
    }

    pub fn rev(&self) -> u64 {
        self.rev.load(Ordering::Relaxed)
    }

    fn swap_config(&self, cfg: Config) {
        match self.config.write() {
            Ok(mut slot) => *slot = Arc::new(cfg),
            Err(p) => *p.into_inner() = Arc::new(cfg),
        }
        self.rev.fetch_add(1, Ordering::Relaxed);
        let _ = self.fanout.send(Fanout::Config);
    }

    /// Validates, saves and pushes a new config to every phone.
    pub fn set_config(&self, cfg: Config) -> Result<(), ConfigError> {
        cfg.validate()?;
        write_atomic(&self.paths.config(), &cfg.to_json_pretty())
            .map_err(|e| ConfigError::Parse(format!("could not save: {e}")))?;
        self.swap_config(cfg);
        Ok(())
    }

    /// Called by the file watcher when config.json changed on disk.
    pub fn reload_from_disk(&self) {
        let text = match std::fs::read_to_string(self.paths.config()) {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!(error = %e, "could not read config.json");
                return;
            }
        };
        match Config::from_json(&text) {
            Ok(cfg) if cfg == *self.config() => {}
            Ok(cfg) => {
                tracing::info!("config.json changed; pushing to phones");
                self.swap_config(cfg);
                let _ = self.events.send(HubEvent::ConfigReloaded);
            }
            Err(e) => {
                tracing::warn!(error = %e, "config.json has an error; keeping the last good version");
                let _ = self.events.send(HubEvent::ConfigError { message: e.to_string() });
            }
        }
    }

    /// Switches mode by hand (phone, PC window, mode key).
    pub fn set_mode(&self, mode: &str) -> Result<(), ConfigError> {
        self.set_mode_from(mode, false)
    }

    fn set_mode_from(&self, mode: &str, auto: bool) -> Result<(), ConfigError> {
        let mut cfg = (*self.config()).clone();
        if cfg.active_mode == mode {
            return Ok(());
        }
        if cfg.mode(mode).is_none() {
            return Err(ConfigError::UnknownActiveMode(mode.to_owned()));
        }
        cfg.active_mode = mode.to_owned();
        write_atomic(&self.paths.config(), &cfg.to_json_pretty())
            .map_err(|e| ConfigError::Parse(format!("could not save: {e}")))?;
        match self.config.write() {
            Ok(mut slot) => *slot = Arc::new(cfg),
            Err(p) => *p.into_inner() = Arc::new(cfg),
        }
        let _ = self.fanout.send(Fanout::Mode { mode: mode.to_owned(), auto });
        let _ = self.events.send(HubEvent::ModeChanged { mode: mode.to_owned(), auto });
        if auto {
            tracing::info!(mode, "smart switching changed the mode");
        }
        Ok(())
    }

    /// Builds the phone view. Toggle states come from the live cache (refreshed by the poller).
    pub fn deck_view(&self, phone_lang: Option<&str>) -> DeckView {
        let cfg = self.config();
        let toggles = self.toggles.lock().map(|t| t.clone()).unwrap_or_default();
        let live = self.live.lock().map(|l| l.clone()).unwrap_or_default();
        let mut view = DeckView::build(&cfg, phone_lang, |_| None);
        for mode in &mut view.modes {
            for page in mode.pages.iter_mut().chain(mode.folders.iter_mut()) {
                for b in &mut page.buttons {
                    if let Some(spec) = cfg.find_button(&b.id).map(|x| &x.action) {
                        if self.registry.is_toggle(spec) {
                            b.on = Some(toggles.get(&b.id).copied().unwrap_or(false));
                        }
                        b.hold = self.registry.is_hold(spec);
                        b.meter = self.registry.has_meter(spec);
                        b.live = live.get(&b.id).cloned();
                    }
                }
            }
        }
        view
    }

    // ── actions ────────────────────────────────────────────────────────────────────────

    /// Runs the action behind a button on a blocking thread.
    pub async fn press(self: &Arc<Self>, button: &str) -> Result<(), String> {
        let spec: ActionSpec = self
            .config()
            .find_button(button)
            .map(|b| b.action.clone())
            .ok_or_else(|| "This key no longer exists".to_owned())?;
        if spec.kind == sdm_core::MODE_ACTION {
            let target = spec.str_param("mode").unwrap_or_default().to_owned();
            return self.set_mode(&target).map_err(|e| e.to_string());
        }
        let hub = Arc::clone(self);
        let started = std::time::Instant::now();
        let result = tokio::task::spawn_blocking(move || {
            let r = hub.registry.execute(&spec, hub.platform.as_ref());
            let state =
                hub.registry.is_toggle(&spec).then(|| hub.registry.state(&spec, hub.platform.as_ref())).flatten();
            (r, state)
        })
        .await;
        match result {
            Ok((r, state)) => {
                tracing::info!(button, ms = started.elapsed().as_millis() as u64, ok = r.is_ok(), "press");
                if let Some(on) = state {
                    self.update_toggle_for_action(button, on);
                }
                r.map_err(|e| e.to_string())
            }
            Err(e) => {
                tracing::error!(error = %e, button, "action panicked");
                Err("The action crashed; see the PC log".into())
            }
        }
    }

    /// Updates every key that shares the pressed key's action (e.g. two mic keys).
    fn update_toggle_for_action(&self, button: &str, on: bool) {
        let cfg = self.config();
        let Some(spec) = cfg.find_button(button).map(|b| b.action.clone()) else { return };
        let ids: Vec<String> = cfg.buttons().filter(|b| b.action == spec).map(|b| b.id.clone()).collect();
        for id in ids {
            self.set_toggle(&id, on);
        }
    }

    fn set_toggle(&self, button: &str, on: bool) {
        let changed = match self.toggles.lock() {
            Ok(mut t) => t.insert(button.to_owned(), on) != Some(on),
            Err(_) => false,
        };
        if changed {
            let _ = self.fanout.send(Fanout::State { button: button.to_owned(), on });
        }
    }

    /// Re-reads every toggle's real state (e.g. the mic was muted from Discord).
    pub async fn refresh_toggles(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        let states = tokio::task::spawn_blocking(move || {
            let cfg = hub.config();
            let mut cache: Vec<(ActionSpec, Option<bool>)> = Vec::new();
            let mut out = Vec::new();
            for b in cfg.buttons() {
                if !hub.registry.is_toggle(&b.action) {
                    continue;
                }
                let state = match cache.iter().find(|(s, _)| *s == b.action) {
                    Some((_, st)) => *st,
                    None => {
                        let st = hub.registry.state(&b.action, hub.platform.as_ref());
                        cache.push((b.action.clone(), st));
                        st
                    }
                };
                if let Some(on) = state {
                    out.push((b.id.clone(), on));
                }
            }
            out
        })
        .await
        .unwrap_or_default();
        for (id, on) in states {
            self.set_toggle(&id, on);
        }
    }

    /// A hold key went down or up. Releases are always honoured, even for unknown keys.
    pub async fn hold(self: &Arc<Self>, button: &str, down: bool) -> Result<(), String> {
        let spec = self.config().find_button(button).map(|b| b.action.clone());
        let Some(spec) = spec.filter(|s| self.registry.is_hold(s)) else {
            return Err("This key is not a hold key".into());
        };
        if let Ok(mut held) = self.held.lock() {
            if down {
                held.insert(button.to_owned());
            } else if !held.remove(button) {
                return Ok(()); // already released (e.g. by a disconnect)
            }
        }
        let hub = Arc::clone(self);
        tokio::task::spawn_blocking(move || hub.registry.hold(&spec, hub.platform.as_ref(), down))
            .await
            .map_err(|_| "The action crashed; see the PC log".to_owned())?
            .map_err(|e| e.to_string())
    }

    /// Lets go of every held key in `buttons` (a phone dropped while holding).
    pub async fn release_all(self: &Arc<Self>, buttons: &[String]) {
        for b in buttons {
            let _ = self.hold(b, false).await;
        }
    }

    pub fn is_held(&self, button: &str) -> bool {
        self.held.lock().is_ok_and(|h| h.contains(button))
    }

    /// Tells smart switching where games are installed (from the PC scan).
    pub fn set_game_dirs(&self, dirs: Vec<(String, std::path::PathBuf)>) {
        let dirs = dirs
            .into_iter()
            .map(|(name, d)| {
                let mut p = d.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
                if !p.ends_with('\\') {
                    p.push('\\');
                }
                (p, name)
            })
            .collect();
        match self.game_dirs.write() {
            Ok(mut g) => *g = dirs,
            Err(p) => *p.into_inner() = dirs,
        }
    }

    fn running_game(&self, procs: &[Proc]) -> Option<(String, u32)> {
        let dirs = self.game_dirs.read().ok()?;
        procs.iter().find_map(|p| {
            let path = p.path.as_ref()?.to_ascii_lowercase();
            dirs.iter().find(|(d, _)| path.starts_with(d.as_str())).map(|(_, n)| (n.clone(), p.pid))
        })
    }

    /// Reads the window in front and (every few seconds) the process list.
    async fn sense(self: &Arc<Self>, with_procs: bool) -> Context {
        let hub = Arc::clone(self);
        let (fg, procs) = tokio::task::spawn_blocking(move || {
            let fg = hub.platform.foreground();
            let procs = with_procs.then(|| hub.platform.processes().unwrap_or_default());
            (fg, procs)
        })
        .await
        .unwrap_or((None, None));
        if let Some(p) = procs {
            if let Ok(mut slot) = self.procs.lock() {
                *slot = Arc::new(p);
            }
        }
        if let Ok(mut slot) = self.foreground.lock() {
            slot.clone_from(&fg);
        }
        let procs = self.procs.lock().map(|p| Arc::clone(&p)).unwrap_or_default();
        let game = self.running_game(&procs);
        Context {
            game_in_front: matches!((&game, &fg), (Some((_, pid)), Some(f)) if f.pid == *pid),
            foreground: fg.map(|f| f.exe),
            running: procs.iter().map(|p| p.exe.clone()).collect(),
            game: game.map(|(n, _)| n),
        }
    }

    /// Refreshes live keys of the mode on screen whose interval has passed.
    pub async fn refresh_live(self: &Arc<Self>) {
        let cfg = self.config();
        let Some(mode) = cfg.mode(&cfg.active_mode) else { return };
        let now = Instant::now();
        let due: Vec<(String, ActionSpec)> = {
            let Ok(at) = self.live_at.lock() else { return };
            mode.pages
                .iter()
                .chain(mode.folders.iter())
                .flat_map(|p| p.buttons.iter())
                .filter_map(|b| {
                    let ms = self.registry.live_ms(&b.action);
                    let fresh =
                        at.get(&b.id).is_some_and(|t| now.duration_since(*t) < Duration::from_millis(u64::from(ms)));
                    (ms > 0 && !fresh).then(|| (b.id.clone(), b.action.clone()))
                })
                .collect()
        };
        if due.is_empty() {
            return;
        }
        let hub = Arc::clone(self);
        let results = tokio::task::spawn_blocking(move || {
            let procs = hub.procs.lock().map(|p| Arc::clone(&p)).unwrap_or_default();
            let fg = hub.foreground.lock().ok().and_then(|f| f.clone());
            let ctx = LiveCtx { platform: hub.platform.as_ref(), procs: &procs, foreground: fg.as_ref() };
            let mut cache: Vec<(ActionSpec, Option<Live>)> = Vec::new();
            due.into_iter()
                .map(|(id, spec)| {
                    let live = match cache.iter().find(|(s, _)| *s == spec) {
                        Some((_, l)) => l.clone(),
                        None => {
                            let l = hub.registry.live(&spec, &ctx);
                            cache.push((spec, l.clone()));
                            l
                        }
                    };
                    (id, live)
                })
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        let now = Instant::now();
        for (id, live) in results {
            if let Ok(mut at) = self.live_at.lock() {
                at.insert(id.clone(), now);
            }
            let changed = match self.live.lock() {
                Ok(mut map) => match &live {
                    Some(l) => map.insert(id.clone(), l.clone()).as_ref() != Some(l),
                    None => map.remove(&id).is_some(),
                },
                Err(_) => false,
            };
            if changed {
                let _ = self.fanout.send(Fanout::Live { button: id, live });
            }
        }
    }

    /// Pushes live info that an action produced outside the polling rhythm (OBS events,
    /// a script finishing). Matching keys are refreshed on the next round.
    pub fn poke_live(&self, kind_prefix: &str) {
        let cfg = self.config();
        if let Ok(mut at) = self.live_at.lock() {
            for b in cfg.buttons().filter(|b| b.action.kind.starts_with(kind_prefix)) {
                at.remove(&b.id);
            }
        }
    }

    /// A callback that refreshes keys whose action type starts with `kind_prefix` on the next
    /// round, for integrations that report changes themselves (OBS scene cut, stream start...).
    pub fn live_notifier(self: &Arc<Self>, kind_prefix: &'static str) -> impl Fn() + Send + Sync + 'static {
        let hub = Arc::downgrade(self);
        move || {
            if let Some(h) = hub.upgrade() {
                h.poke_live(kind_prefix);
            }
        }
    }

    /// The PC-awareness loop: smart switching (always) and live keys (while a phone is
    /// connected). Cheap when idle: one foreground query a second, the process list every
    /// few seconds, nothing else.
    pub fn spawn_context_loop(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            let mut switcher = Switcher::new(Duration::from_millis(1500));
            let mut tick = tokio::time::interval(Duration::from_millis(500));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut n: u64 = 0;
            // Counts the rounds that look at the PC; every third also reads the process list
            // (every 1.5 s with a phone open, every 3 s for smart switching alone).
            let mut senses: u64 = 0;
            loop {
                tick.tick().await;
                n += 1;
                let cfg = hub.config();
                let smart =
                    cfg.settings.smart_switch && cfg.modes.iter().any(|m| m.auto.as_ref().is_some_and(|a| a.enabled));
                let phones = hub.clients() > 0;
                if !(smart || phones) || (!phones && !n.is_multiple_of(2)) {
                    continue; // idle: once a second for smart switching only
                }
                let ctx = hub.sense(senses.is_multiple_of(3)).await;
                senses += 1;
                if smart {
                    if let Some(mode) = switcher.tick(&cfg, &ctx, Instant::now()) {
                        if let Err(e) = hub.set_mode_from(&mode, true) {
                            tracing::warn!(error = %e, "smart switching could not change mode");
                        }
                    }
                }
                if phones {
                    hub.refresh_live().await;
                }
            }
        });
    }

    // ── devices & pairing ──────────────────────────────────────────────────────────────

    pub fn devices(&self) -> Vec<ApprovedDevice> {
        self.devices.lock().map(|d| d.approved.clone()).unwrap_or_default()
    }

    pub fn is_approved(&self, node_id: &str) -> bool {
        self.devices.lock().map(|d| d.is_approved(node_id)).unwrap_or(false)
    }

    pub fn pending(&self) -> Vec<PeerIdentity> {
        self.pending.lock().map(|p| p.values().map(|x| x.identity.clone()).collect()).unwrap_or_default()
    }

    fn add_device(&self, id: &PeerIdentity) {
        if let Ok(mut d) = self.devices.lock() {
            if !d.is_approved(&id.node_id) {
                d.approved.push(ApprovedDevice {
                    node_id: id.node_id.clone(),
                    name: id.name.clone(),
                    os: id.os.clone(),
                    user: id.user.clone(),
                    approved_at: now_secs(),
                });
                if let Err(e) = d.save(&self.paths.devices()) {
                    tracing::error!(error = %e, "could not save devices.json");
                }
            }
        }
        let _ = self.events.send(HubEvent::DevicesChanged);
    }

    /// Registers a pairing request and returns a receiver that resolves when the PC decides.
    pub fn request_pairing(&self, identity: PeerIdentity) -> watch::Receiver<PairingState> {
        if self.options.approve_all {
            self.add_device(&identity);
            let (_tx, rx) = watch::channel(PairingState::Approved);
            return rx;
        }
        let Ok(mut pending) = self.pending.lock() else {
            let (_tx, rx) = watch::channel(PairingState::Denied);
            return rx;
        };
        if let Some(p) = pending.get(&identity.node_id) {
            return p.tx.subscribe();
        }
        let (tx, rx) = watch::channel(PairingState::Pending);
        tracing::info!(device = %identity.name, os = %identity.os, "new phone wants to pair");
        let _ = self.events.send(HubEvent::PairingRequest {
            node_id: identity.node_id.clone(),
            name: identity.name.clone(),
            os: identity.os.clone(),
            user: identity.user.clone(),
        });
        pending.insert(identity.node_id.clone(), Pending { identity, tx });
        rx
    }

    pub fn approve(&self, node_id: &str) -> bool {
        let p = self.pending.lock().ok().and_then(|mut p| p.remove(node_id));
        let Some(p) = p else { return false };
        self.add_device(&p.identity);
        let _ = p.tx.send(PairingState::Approved);
        let _ = self.events.send(HubEvent::PairingResolved { node_id: node_id.to_owned() });
        tracing::info!(device = %p.identity.name, "phone approved");
        true
    }

    pub fn deny(&self, node_id: &str) -> bool {
        let p = self.pending.lock().ok().and_then(|mut p| p.remove(node_id));
        let Some(p) = p else { return false };
        let _ = p.tx.send(PairingState::Denied);
        let _ = self.events.send(HubEvent::PairingResolved { node_id: node_id.to_owned() });
        tracing::info!(device = %p.identity.name, "phone denied");
        true
    }

    /// Forgets a phone and disconnects it. It must pair again.
    pub fn revoke(&self, node_id: &str) {
        if let Ok(mut d) = self.devices.lock() {
            d.approved.retain(|x| x.node_id != node_id);
            if let Err(e) = d.save(&self.paths.devices()) {
                tracing::error!(error = %e, "could not save devices.json");
            }
        }
        let _ = self.fanout.send(Fanout::Revoked(node_id.to_owned()));
        let _ = self.events.send(HubEvent::DevicesChanged);
    }

    /// A phone left while waiting for approval: drop the request if nobody else waits on it.
    pub(crate) fn abandon_pairing(&self, node_id: &str) {
        if let Ok(mut p) = self.pending.lock() {
            let unused = p.get(node_id).is_some_and(|x| x.tx.receiver_count() <= 1);
            if unused {
                p.remove(node_id);
                let _ = self.events.send(HubEvent::PairingResolved { node_id: node_id.to_owned() });
            }
        }
    }

    // ── connections & status ───────────────────────────────────────────────────────────

    pub fn clients(&self) -> usize {
        self.clients.load(Ordering::Relaxed)
    }

    pub(crate) fn client_joined(&self) {
        let n = self.clients.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.events.send(HubEvent::ClientsChanged { count: n });
    }

    pub(crate) fn client_left(&self) {
        let n = self.clients.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
        let _ = self.events.send(HubEvent::ClientsChanged { count: n });
    }

    pub fn subscribe_fanout(&self) -> broadcast::Receiver<Fanout> {
        self.fanout.subscribe()
    }

    pub fn subscribe_meters(&self) -> watch::Receiver<Arc<BTreeMap<String, f32>>> {
        self.meters.subscribe()
    }

    /// Reads the meter keys of the active mode and sends their levels to the phones when
    /// they moved. Called by integrations whenever they have new levels (OBS: ~20 times a
    /// second); does nothing without a phone.
    pub fn push_meters(&self) {
        if self.clients() == 0 {
            return;
        }
        let cfg = self.config();
        let Some(mode) = cfg.mode(&cfg.active_mode) else { return };
        let mut levels = BTreeMap::new();
        for b in mode.pages.iter().chain(mode.folders.iter()).flat_map(|p| p.buttons.iter()) {
            if let Some(level) = self.registry.meter(&b.action) {
                // 40 steps are plenty for a meter and keep identical frames from being sent.
                let q = (level.clamp(0.0, 1.0) * 40.0).round() / 40.0;
                if q > 0.0 {
                    levels.insert(b.id.clone(), q);
                }
            }
        }
        self.meters.send_if_modified(|current| {
            if **current == levels {
                return false;
            }
            *current = Arc::new(levels);
            true
        });
    }

    /// A callback for [`Hub::push_meters`] that does not keep the hub alive.
    pub fn meter_notifier(self: &Arc<Self>) -> impl Fn() + Send + Sync + 'static {
        let hub = Arc::downgrade(self);
        move || {
            if let Some(h) = hub.upgrade() {
                h.push_meters();
            }
        }
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<HubEvent> {
        self.events.subscribe()
    }

    pub fn status(&self) -> ServerStatus {
        self.status.borrow().clone()
    }

    pub fn set_status(&self, status: ServerStatus) {
        let changed = *self.status.borrow() != status;
        if changed {
            self.status.send_replace(status.clone());
            let _ = self.events.send(HubEvent::Server { status });
        }
    }

    /// The only browser origin allowed to open the WebSocket.
    pub fn set_origin(&self, origin: Option<String>) {
        if let Ok(mut o) = self.origin.write() {
            *o = origin;
        }
    }

    pub fn origin_allowed(&self, origin: Option<&str>) -> bool {
        let expected = self.origin.read().ok().and_then(|o| o.clone());
        match (expected, origin) {
            (Some(e), Some(o)) => e.eq_ignore_ascii_case(o),
            // No origin configured (tests / loopback development): accept.
            (None, _) => self.options.allow_loopback,
            // Non-browser clients send no Origin; only allowed in development.
            (Some(_), None) => self.options.allow_loopback,
        }
    }

    /// Polls toggle states while phones are connected. Near-zero cost when idle.
    pub fn spawn_toggle_poller(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(1500));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                if hub.clients() > 0 {
                    hub.refresh_toggles().await;
                }
            }
        });
    }
}
