//! The obs-websocket v5 connection: handshake, requests, events and a live state cache.
//!
//! One background task owns the socket. It reconnects by itself (OBS closed, restarted,
//! server turned on later) and reads the address and password from OBS's own settings
//! file, so there is nothing to set up when OBS runs on the same PC.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

const RPC_VERSION: u64 = 1;
/// General, Config, Scenes, Inputs, Transitions, Filters, Outputs, SceneItems, MediaInputs, Ui,
/// and InputVolumeMeters (sound levels, ~20 a second) for the meter keys.
const EVENTS: u64 = 1 | 2 | 4 | 8 | 16 | 32 | 64 | 128 | 256 | 1024 | (1 << 16);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);

/// Where to reach OBS. Read from OBS's own `obs-websocket/config.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub password: Option<String>,
    /// False when "Enable WebSocket server" is off in OBS.
    pub enabled: bool,
}

impl Endpoint {
    /// Reads OBS's settings on this PC. `None` when OBS (28+) has never run here.
    pub fn from_obs_settings() -> Option<Self> {
        let path =
            dirs::config_dir()?.join("obs-studio").join("plugin_config").join("obs-websocket").join("config.json");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
        let auth = v.get("auth_required").and_then(Value::as_bool).unwrap_or(false);
        Some(Self {
            host: "127.0.0.1".into(),
            port: v.get("server_port").and_then(Value::as_u64).and_then(|p| u16::try_from(p).ok()).unwrap_or(4455),
            password: auth
                .then(|| v.get("server_password").and_then(Value::as_str).map(str::to_owned))
                .flatten()
                .filter(|p| !p.is_empty()),
            enabled: v.get("server_enabled").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// `base64(sha256(base64(sha256(password + salt)) + challenge))`, as the v5 spec defines.
pub fn auth_string(password: &str, salt: &str, challenge: &str) -> String {
    let b64 = base64::engine::general_purpose::STANDARD;
    let secret = b64.encode(Sha256::digest(format!("{password}{salt}")));
    b64.encode(Sha256::digest(format!("{secret}{challenge}")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Link {
    /// OBS is not running (or not reachable).
    #[default]
    Offline,
    /// OBS has never run on this PC, so there are no settings to read.
    NotInstalled,
    /// OBS runs but its WebSocket server is turned off.
    ServerOff,
    /// The password in OBS's settings was refused.
    AuthFailed,
    Connected,
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    pub active: bool,
    pub paused: bool,
    /// When the output started (for a ticking timer between polls).
    pub since: Option<Instant>,
    /// "HH:MM:SS" from OBS.
    pub timecode: Option<String>,
    pub kbps: Option<u32>,
    pub skipped: u64,
    pub total: u64,
    last_bytes: Option<(u64, Instant)>,
}

/// Everything the deck shows about OBS, kept current by events and light polling.
#[derive(Debug, Clone, Default)]
pub struct State {
    pub link: Link,
    pub program: Option<String>,
    pub preview: Option<String>,
    pub studio: bool,
    pub transition: Option<String>,
    pub transition_ms: Option<u64>,
    pub stream: Output,
    pub record: Output,
    pub replay_buffer: bool,
    pub muted: HashMap<String, bool>,
    pub volume_db: HashMap<String, f64>,
    pub cpu: Option<f64>,
    pub fps: Option<f64>,
    /// Scene names in the order OBS lists them (top first).
    pub scenes: Vec<String>,
    /// OBS's own Mic/Aux and Desktop Audio sources, by their current names.
    pub mic: Option<String>,
    pub desktop: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObsError {
    NotConnected(Link),
    Request(String),
    Timeout,
}

impl std::fmt::Display for ObsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConnected(Link::ServerOff) => f.write_str(
                "OBS's WebSocket server is off: in OBS open Tools → WebSocket Server Settings and tick Enable",
            ),
            Self::NotConnected(Link::AuthFailed) => f.write_str("OBS refused the WebSocket password"),
            Self::NotConnected(Link::NotInstalled) => f.write_str("OBS Studio is not set up on this PC"),
            Self::NotConnected(_) => f.write_str("OBS is not running"),
            Self::Request(m) => write!(f, "OBS: {m}"),
            Self::Timeout => f.write_str("OBS did not answer"),
        }
    }
}

type Pending = Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value, ObsError>>>>>;

pub struct Obs {
    state: Mutex<State>,
    outbox: Mutex<Option<mpsc::Sender<Message>>>,
    pending: Pending,
    next_id: AtomicU64,
    rt: tokio::runtime::Handle,
    on_change: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// Sound level per input (0..=1, peak on a -60..0 dB scale). Kept apart from `state`
    /// because it changes ~20 times a second.
    levels: Mutex<HashMap<String, f32>>,
    on_levels: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl Obs {
    /// Starts the connection task on the given Tokio runtime.
    pub fn spawn(rt: tokio::runtime::Handle) -> Arc<Self> {
        let obs = Arc::new(Self {
            state: Mutex::new(State::default()),
            outbox: Mutex::new(None),
            pending: Arc::new(Mutex::new(HashMap::new())),
            next_id: AtomicU64::new(1),
            rt,
            on_change: Mutex::new(None),
            levels: Mutex::new(HashMap::new()),
            on_levels: Mutex::new(None),
        });
        let o = Arc::clone(&obs);
        obs.rt.spawn(async move { o.run().await });
        obs
    }

    /// Called whenever OBS's state changes (to refresh the deck's OBS keys right away).
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut slot) = self.on_change.lock() {
            *slot = Some(Box::new(f));
        }
    }

    /// Called each time OBS reports new sound levels.
    pub fn on_levels(&self, f: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut slot) = self.on_levels.lock() {
            *slot = Some(Box::new(f));
        }
    }

    /// Latest sound level of an input, 0..=1. 0 when silent or unknown.
    pub fn level(&self, input: &str) -> f32 {
        self.levels.lock().ok().and_then(|l| l.get(input).copied()).unwrap_or(0.0)
    }

    fn set_levels(&self, inputs: &Value) {
        let Some(list) = inputs.as_array() else { return };
        if let Ok(mut levels) = self.levels.lock() {
            levels.clear();
            for i in list {
                let Some(name) = i.get("inputName").and_then(Value::as_str) else { continue };
                levels.insert(name.to_owned(), meter_level(i.get("inputLevelsMul").unwrap_or(&Value::Null)));
            }
        }
        if let Ok(slot) = self.on_levels.lock() {
            if let Some(f) = slot.as_ref() {
                f();
            }
        }
    }

    fn changed(&self) {
        if let Ok(slot) = self.on_change.lock() {
            if let Some(f) = slot.as_ref() {
                f();
            }
        }
    }

    pub fn state(&self) -> State {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn link(&self) -> Link {
        self.state.lock().map(|s| s.link).unwrap_or_default()
    }

    fn update(&self, f: impl FnOnce(&mut State)) {
        if let Ok(mut s) = self.state.lock() {
            f(&mut s);
        }
        self.changed();
    }

    /// Sends one request and waits for its answer.
    pub async fn request(&self, kind: &str, data: Value) -> Result<Value, ObsError> {
        let link = self.link();
        let tx = self.outbox.lock().ok().and_then(|o| o.clone());
        let Some(tx) = tx.filter(|_| link == Link::Connected) else { return Err(ObsError::NotConnected(link)) };
        let id = self.next_id.fetch_add(1, Ordering::Relaxed).to_string();
        let (done, wait) = oneshot::channel();
        if let Ok(mut p) = self.pending.lock() {
            p.insert(id.clone(), done);
        }
        let frame = json!({"op": 6, "d": {"requestType": kind, "requestId": id, "requestData": data}});
        if tx.send(Message::text(frame.to_string())).await.is_err() {
            return Err(ObsError::NotConnected(Link::Offline));
        }
        match tokio::time::timeout(REQUEST_TIMEOUT, wait).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err(ObsError::NotConnected(Link::Offline)),
            Err(_) => {
                if let Ok(mut p) = self.pending.lock() {
                    p.remove(&id);
                }
                Err(ObsError::Timeout)
            }
        }
    }

    /// The same, from a blocking thread (actions run on one).
    pub fn call(&self, kind: &str, data: Value) -> Result<Value, ObsError> {
        self.rt.block_on(self.request(kind, data))
    }

    // ── connection loop ────────────────────────────────────────────────────────────────

    async fn run(self: Arc<Self>) {
        let mut wait = Duration::from_secs(1);
        loop {
            let endpoint = Endpoint::from_obs_settings();
            let link = match &endpoint {
                None => Link::NotInstalled,
                // Turned off in OBS: nothing will be listening, so say so right away and look
                // at the settings file again shortly (it changes when the user ticks Enable).
                Some(e) if !e.enabled => Link::ServerOff,
                Some(e) => match self.session(e).await {
                    Ok(()) => {
                        wait = Duration::from_secs(1);
                        Link::Offline
                    }
                    Err(l) => l,
                },
            };
            self.close_pending();
            if self.link() != link || link != Link::Offline {
                self.update(|s| {
                    *s = State { link, ..State::default() };
                });
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(Duration::from_secs(10));
        }
    }

    fn close_pending(&self) {
        if let Ok(mut out) = self.outbox.lock() {
            *out = None;
        }
        if let Ok(mut l) = self.levels.lock() {
            l.clear();
        }
        if let Ok(mut p) = self.pending.lock() {
            for (_, tx) in p.drain() {
                let _ = tx.send(Err(ObsError::NotConnected(Link::Offline)));
            }
        }
    }

    /// One connection, from handshake to close. `Err` tells why it could not connect.
    async fn session(self: &Arc<Self>, ep: &Endpoint) -> Result<(), Link> {
        let url = format!("ws://{}:{}", ep.host, ep.port);
        let Ok((ws, _)) = tokio_tungstenite::connect_async(&url).await else {
            // Nothing listening: OBS is closed, or open with the server turned off.
            return Err(if ep.enabled { Link::Offline } else { Link::ServerOff });
        };
        let (mut sink, mut stream) = ws.split();

        // Hello → Identify → Identified
        let hello = next_json(&mut stream).await.ok_or(Link::Offline)?;
        let auth = hello.pointer("/d/authentication").and_then(|a| {
            let challenge = a.get("challenge")?.as_str()?;
            let salt = a.get("salt")?.as_str()?;
            Some(auth_string(ep.password.as_deref().unwrap_or_default(), salt, challenge))
        });
        let mut identify = json!({"op": 1, "d": {"rpcVersion": RPC_VERSION, "eventSubscriptions": EVENTS}});
        if let Some(a) = auth {
            identify["d"]["authentication"] = Value::String(a);
        }
        sink.send(Message::text(identify.to_string())).await.map_err(|_| Link::Offline)?;
        match next_json(&mut stream).await {
            Some(v) if v.get("op").and_then(Value::as_u64) == Some(2) => {}
            _ => return Err(Link::AuthFailed),
        }
        tracing::info!("connected to OBS");

        let (tx, mut rx) = mpsc::channel::<Message>(64);
        if let Ok(mut out) = self.outbox.lock() {
            *out = Some(tx);
        }
        self.update(|s| s.link = Link::Connected);
        let writer = tokio::spawn(async move {
            while let Some(m) = rx.recv().await {
                if sink.send(m).await.is_err() {
                    break;
                }
            }
        });

        let me = Arc::clone(self);
        let poller = tokio::spawn(async move { me.poll().await });
        let me = Arc::clone(self);
        tokio::spawn(async move { me.load_initial().await });

        while let Some(Ok(msg)) = stream.next().await {
            let Message::Text(t) = msg else { continue };
            let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
            match v.get("op").and_then(Value::as_u64) {
                Some(7) => self.on_response(&v["d"]),
                Some(5) => self.on_event(&v["d"]),
                _ => {}
            }
        }
        tracing::info!("OBS connection closed");
        poller.abort();
        writer.abort();
        Ok(())
    }

    fn on_response(&self, d: &Value) {
        let Some(id) = d.get("requestId").and_then(Value::as_str) else { return };
        let Some(tx) = self.pending.lock().ok().and_then(|mut p| p.remove(id)) else { return };
        let ok = d.pointer("/requestStatus/result").and_then(Value::as_bool).unwrap_or(false);
        let r = if ok {
            Ok(d.get("responseData").cloned().unwrap_or(Value::Null))
        } else {
            let comment = d.pointer("/requestStatus/comment").and_then(Value::as_str).unwrap_or("request failed");
            Err(ObsError::Request(comment.to_owned()))
        };
        let _ = tx.send(r);
    }

    fn on_event(&self, d: &Value) {
        let kind = d.get("eventType").and_then(Value::as_str).unwrap_or_default();
        let e = d.get("eventData").cloned().unwrap_or(Value::Null);
        let s = |k: &str| e.get(k).and_then(Value::as_str).map(str::to_owned);
        let b = |k: &str| e.get(k).and_then(Value::as_bool).unwrap_or(false);
        match kind {
            "CurrentProgramSceneChanged" => self.update(|st| st.program = s("sceneName")),
            "CurrentPreviewSceneChanged" => self.update(|st| st.preview = s("sceneName")),
            "StudioModeStateChanged" => self.update(|st| st.studio = b("studioModeEnabled")),
            "CurrentSceneTransitionChanged" => self.update(|st| st.transition = s("transitionName")),
            "CurrentSceneTransitionDurationChanged" => {
                self.update(|st| st.transition_ms = e.get("transitionDuration").and_then(Value::as_u64));
            }
            "StreamStateChanged" => {
                let active = b("outputActive");
                self.update(|st| set_output(&mut st.stream, active));
            }
            "RecordStateChanged" => {
                let active = b("outputActive");
                let paused = s("outputState").as_deref() == Some("OBS_WEBSOCKET_OUTPUT_PAUSED");
                self.update(|st| {
                    set_output(&mut st.record, active);
                    st.record.paused = paused;
                });
            }
            "ReplayBufferStateChanged" => self.update(|st| st.replay_buffer = b("outputActive")),
            "InputMuteStateChanged" => {
                if let Some(name) = s("inputName") {
                    self.update(|st| {
                        st.muted.insert(name, b("inputMuted"));
                    });
                }
            }
            "InputVolumeChanged" => {
                if let (Some(name), Some(db)) = (s("inputName"), e.get("inputVolumeDb").and_then(Value::as_f64)) {
                    self.update(|st| {
                        st.volume_db.insert(name, db);
                    });
                }
            }
            "InputVolumeMeters" => self.set_levels(&e["inputs"]),
            "SceneListChanged" => self.update(|st| st.scenes = scene_names(&e["scenes"])),
            "SceneNameChanged" => {
                if let (Some(old), Some(new)) = (s("oldSceneName"), s("sceneName")) {
                    self.update(|st| {
                        for name in st.scenes.iter_mut().filter(|n| **n == old) {
                            *name = new.clone();
                        }
                    });
                }
            }
            "InputNameChanged" => {
                if let (Some(old), Some(new)) = (s("oldInputName"), s("inputName")) {
                    self.update(|st| {
                        for slot in [&mut st.mic, &mut st.desktop] {
                            if slot.as_deref() == Some(old.as_str()) {
                                *slot = Some(new.clone());
                            }
                        }
                    });
                }
            }
            // Anything else that changes what keys show (sources, filters).
            "SceneItemEnableStateChanged" | "SourceFilterEnableStateChanged" => {
                self.changed();
            }
            _ => {}
        }
    }

    async fn load_initial(&self) {
        let get = |k: &'static str| self.request(k, Value::Null);
        let (scene, studio, stream, record, replay, transition, list, special) = tokio::join!(
            get("GetCurrentProgramScene"),
            get("GetStudioModeEnabled"),
            get("GetStreamStatus"),
            get("GetRecordStatus"),
            get("GetReplayBufferStatus"),
            get("GetCurrentSceneTransition"),
            get("GetSceneList"),
            get("GetSpecialInputs"),
        );
        let preview = match &studio {
            Ok(v) if v["studioModeEnabled"].as_bool() == Some(true) => {
                self.request("GetCurrentPreviewScene", Value::Null).await.ok()
            }
            _ => None,
        };
        self.update(|st| {
            if let Ok(v) = &scene {
                st.program = v["currentProgramSceneName"].as_str().map(str::to_owned);
            }
            st.preview = preview.and_then(|v| v["currentPreviewSceneName"].as_str().map(str::to_owned));
            if let Ok(v) = &studio {
                st.studio = v["studioModeEnabled"].as_bool().unwrap_or(false);
            }
            if let Ok(v) = &stream {
                set_output(&mut st.stream, v["outputActive"].as_bool().unwrap_or(false));
                st.stream.timecode = v["outputTimecode"].as_str().map(short_tc);
            }
            if let Ok(v) = &record {
                set_output(&mut st.record, v["outputActive"].as_bool().unwrap_or(false));
                st.record.paused = v["outputPaused"].as_bool().unwrap_or(false);
                st.record.timecode = v["outputTimecode"].as_str().map(short_tc);
            }
            if let Ok(v) = &replay {
                st.replay_buffer = v["outputActive"].as_bool().unwrap_or(false);
            }
            if let Ok(v) = &transition {
                st.transition = v["transitionName"].as_str().map(str::to_owned);
                st.transition_ms = v["transitionDuration"].as_u64();
            }
            if let Ok(v) = &list {
                st.scenes = scene_names(&v["scenes"]);
            }
            if let Ok(v) = &special {
                st.mic = v["mic1"].as_str().map(str::to_owned);
                st.desktop = v["desktop1"].as_str().map(str::to_owned);
            }
        });
    }

    /// Timers, bitrate, dropped frames and CPU: polled once a second, only while live.
    async fn poll(&self) {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut n = 0u64;
        loop {
            tick.tick().await;
            n += 1;
            let st = self.state();
            if st.link != Link::Connected {
                continue;
            }
            if st.stream.active {
                if let Ok(v) = self.request("GetStreamStatus", Value::Null).await {
                    self.update(|s| {
                        s.stream.timecode = v["outputTimecode"].as_str().map(short_tc);
                        s.stream.skipped = v["outputSkippedFrames"].as_u64().unwrap_or(0);
                        s.stream.total = v["outputTotalFrames"].as_u64().unwrap_or(0);
                        let bytes = v["outputBytes"].as_u64().unwrap_or(0);
                        let now = Instant::now();
                        if let Some((b0, t0)) = s.stream.last_bytes {
                            let secs = now.duration_since(t0).as_secs_f64();
                            if secs > 0.2 && bytes >= b0 {
                                s.stream.kbps = Some(((bytes - b0) as f64 * 8.0 / 1000.0 / secs) as u32);
                            }
                        }
                        s.stream.last_bytes = Some((bytes, now));
                    });
                }
            }
            if st.record.active {
                if let Ok(v) = self.request("GetRecordStatus", Value::Null).await {
                    self.update(|s| {
                        s.record.timecode = v["outputTimecode"].as_str().map(short_tc);
                        s.record.paused = v["outputPaused"].as_bool().unwrap_or(false);
                    });
                }
            }
            if n.is_multiple_of(3) && (st.stream.active || st.record.active) {
                if let Ok(v) = self.request("GetStats", Value::Null).await {
                    self.update(|s| {
                        s.cpu = v["cpuUsage"].as_f64();
                        s.fps = v["activeFps"].as_f64();
                    });
                }
            }
        }
    }
}

/// OBS lists scenes bottom-first (`sceneIndex` 0 is the last one in its Scenes dock).
fn scene_names(scenes: &Value) -> Vec<String> {
    let mut list: Vec<(u64, String)> = scenes
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| Some((s["sceneIndex"].as_u64().unwrap_or(0), s["sceneName"].as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default();
    list.sort_by_key(|(i, _)| std::cmp::Reverse(*i));
    list.into_iter().map(|(_, n)| n).collect()
}

/// Loudest channel peak of one input (`[[magnitude, peak, input peak], ...]`, linear) on a
/// -60..0 dB scale, like OBS's own mixer meters.
fn meter_level(levels: &Value) -> f32 {
    let peak = levels
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|ch| ch.get(1).and_then(Value::as_f64))
        .fold(0.0_f64, f64::max);
    if peak <= 0.0 {
        return 0.0;
    }
    ((20.0 * peak.log10() + 60.0) / 60.0).clamp(0.0, 1.0) as f32
}

fn set_output(o: &mut Output, active: bool) {
    if active && !o.active {
        o.since = Some(Instant::now());
    }
    if !active {
        *o = Output::default();
    }
    o.active = active;
}

/// "01:02:03.456" → "01:02:03"; drops a leading "00:" hour for short sessions.
fn short_tc(tc: &str) -> String {
    let t = tc.split('.').next().unwrap_or(tc);
    t.strip_prefix("00:").unwrap_or(t).to_owned()
}

async fn next_json<S>(stream: &mut S) -> Option<Value>
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    let read = async {
        while let Some(Ok(m)) = stream.next().await {
            if let Message::Text(t) = m {
                return serde_json::from_str(t.as_str()).ok();
            }
        }
        None
    };
    tokio::time::timeout(Duration::from_secs(5), read).await.ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_matches_the_obs_websocket_spec_example() {
        // Worked example from the obs-websocket v5 protocol document.
        let a = auth_string(
            "supersecretpassword",
            "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
            "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=",
        );
        assert_eq!(a, "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
    }

    #[test]
    fn scenes_come_in_dock_order() {
        let v = json!([
            {"sceneIndex": 0, "sceneName": "Extras"},
            {"sceneIndex": 2, "sceneName": "Stream Starting Soon"},
            {"sceneIndex": 1, "sceneName": "Live Scene"},
        ]);
        assert_eq!(scene_names(&v), ["Stream Starting Soon", "Live Scene", "Extras"]);
    }

    #[test]
    fn meter_follows_the_loudest_channel_in_db() {
        assert_eq!(meter_level(&json!([[0.0, 0.0, 0.0]])), 0.0);
        assert!((meter_level(&json!([[0.5, 1.0, 1.0], [0.1, 0.1, 0.1]])) - 1.0).abs() < 1e-6);
        // 0.001 linear is -60 dB: the bottom of the meter. -30 dB is half way.
        assert_eq!(meter_level(&json!([[0.0, 0.001, 0.0]])), 0.0);
        assert!((meter_level(&json!([[0.0, 0.031_622_8, 0.0]])) - 0.5).abs() < 1e-3);
    }

    #[test]
    fn timecodes_are_trimmed() {
        assert_eq!(short_tc("00:12:09.554"), "12:09");
        assert_eq!(short_tc("02:00:01.000"), "02:00:01");
    }

    #[test]
    fn outputs_reset_when_they_stop() {
        let mut o = Output::default();
        set_output(&mut o, true);
        assert!(o.active && o.since.is_some());
        o.timecode = Some("1:00".into());
        set_output(&mut o, false);
        assert!(!o.active && o.timecode.is_none());
    }
}
