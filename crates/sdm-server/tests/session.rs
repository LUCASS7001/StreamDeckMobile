//! End-to-end protocol tests: a real WebSocket client against the real router, over
//! loopback, with a fake OS layer so no keys are actually pressed.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use sdm_actions::{ActionError, AudioDevice, Chord, CommandSpec, Platform, Registry};
use sdm_core::{ActionSpec, Button, Config, Grid, I18n, Icon, Mode, Page, Settings};
use sdm_server::hub::BoxFuture;
use sdm_server::{Hub, HubEvent, HubOptions, Identify, Paths};
use sdm_tailscale::PeerIdentity;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
struct Fake {
    keys: Mutex<Vec<String>>,
    muted: Mutex<bool>,
}

impl Platform for Fake {
    fn send_chord(&self, c: &Chord) -> Result<(), ActionError> {
        self.keys.lock().unwrap().push(format!("{:?}", c.keys));
        Ok(())
    }
    fn shell_open(&self, _: &str, _: Option<&str>, _: Option<&str>) -> Result<(), ActionError> {
        Err(ActionError::Os("nope".into()))
    }
    fn focus_process(&self, _: &str) -> Result<bool, ActionError> {
        Ok(false)
    }
    fn close_process(&self, _: &str) -> Result<bool, ActionError> {
        Ok(false)
    }
    fn run_command(&self, _: &CommandSpec) -> Result<(), ActionError> {
        Ok(())
    }
    fn get_mute(&self, _: AudioDevice) -> Result<bool, ActionError> {
        Ok(*self.muted.lock().unwrap())
    }
    fn set_mute(&self, _: AudioDevice, m: bool) -> Result<(), ActionError> {
        *self.muted.lock().unwrap() = m;
        Ok(())
    }
    fn lock_screen(&self) -> Result<(), ActionError> {
        Ok(())
    }
    fn sleep(&self) -> Result<(), ActionError> {
        Ok(())
    }
}

struct NoWhois;
impl Identify for NoWhois {
    fn identify(&self, _: IpAddr) -> BoxFuture<Result<PeerIdentity, String>> {
        Box::pin(async { Err("not on a tailnet".to_owned()) })
    }
}

fn button(id: &str, col: u8, action: ActionSpec) -> Button {
    Button {
        id: id.into(),
        col,
        row: 0,
        label: id.into(),
        i18n: I18n { ar: Some(format!("ar-{id}")) },
        icon: Icon::None,
        color: None,
        tile: false,
        panel: None,
        action,
    }
}

fn config() -> Config {
    let mode = |id: &str, buttons: Vec<Button>| Mode {
        id: id.into(),
        name: id.into(),
        i18n: I18n::default(),
        accent: "#5EF2B5".into(),
        grid: Grid::default(),
        pages: vec![Page { id: format!("{id}-1"), buttons }],
        folders: Vec::new(),
        auto: None,
    };
    Config {
        version: 1,
        settings: Settings::default(),
        active_mode: "desktop".into(),
        modes: vec![
            mode(
                "desktop",
                vec![
                    button("play", 0, ActionSpec::new("media.key").with("key", "playPause")),
                    button("mic", 1, ActionSpec::new("audio.mute").with("device", "mic")),
                    button("broken", 2, ActionSpec::new("app.launch").with("target", "x")),
                ],
            ),
            mode("dev", vec![]),
        ],
    }
}

struct Rig {
    hub: Arc<Hub>,
    fake: Arc<Fake>,
    addr: SocketAddr,
    _dir: tempfile::TempDir,
}

async fn rig(approve_all: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(Fake::default());
    let hub = Hub::open(
        Paths::at(dir.path()),
        Registry::with_builtins(),
        fake.clone(),
        Arc::new(NoWhois),
        HubOptions { approve_all, allow_loopback: true },
        config,
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = sdm_server::router(hub.clone()).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Rig { hub, fake, addr, _dir: dir }
}

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(addr: SocketAddr, lang: &str) -> Ws {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws")).await.unwrap();
    send(&mut ws, json!({"t":"hello","protocol":1,"client":"test","lang":lang})).await;
    ws
}

async fn send(ws: &mut Ws, v: Value) {
    ws.send(Message::Text(v.to_string().into())).await.unwrap();
}

/// Next message of type `t`, skipping others (e.g. state pushes).
async fn expect(ws: &mut Ws, t: &str) -> Value {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for {t}"))
            .unwrap()
            .unwrap();
        if let Message::Text(text) = msg {
            let v: Value = serde_json::from_str(text.as_str()).unwrap();
            if v["t"] == t {
                return v;
            }
        }
    }
}

#[tokio::test]
async fn hello_snapshot_press_and_results() {
    let r = rig(true).await;
    let mut ws = connect(r.addr, "en-US").await;
    let hello = expect(&mut ws, "hello").await;
    assert_eq!(hello["protocol"], 1);
    let snap = expect(&mut ws, "snapshot").await;
    let buttons = &snap["deck"]["modes"][0]["pages"][0]["buttons"];
    assert_eq!(buttons[0]["label"], "play");
    assert_eq!(buttons[0]["color"], "#5EF2B5", "colour falls back to the mode accent");
    assert_eq!(buttons[1]["on"], false, "toggle keys carry their state");
    assert!(buttons[0].get("on").is_none(), "plain keys carry no state");

    send(&mut ws, json!({"t":"press","req":1,"button":"play"})).await;
    let res = expect(&mut ws, "result").await;
    assert_eq!((res["req"].clone(), res["ok"].clone()), (json!(1), json!(true)));
    assert_eq!(r.fake.keys.lock().unwrap().len(), 1);

    send(&mut ws, json!({"t":"press","req":2,"button":"broken"})).await;
    let res = expect(&mut ws, "result").await;
    assert_eq!(res["ok"], false);
    assert!(res["error"].as_str().unwrap().contains("unknown action type"));

    send(&mut ws, json!({"t":"press","req":3,"button":"ghost"})).await;
    assert_eq!(expect(&mut ws, "result").await["ok"], false);
}

#[tokio::test]
async fn toggles_push_live_state() {
    let r = rig(true).await;
    let mut ws = connect(r.addr, "en").await;
    expect(&mut ws, "snapshot").await;
    send(&mut ws, json!({"t":"press","req":9,"button":"mic"})).await;
    let st = expect(&mut ws, "state").await;
    assert_eq!((st["button"].clone(), st["on"].clone()), (json!("mic"), json!(true)));
    // Muted from somewhere else (e.g. Discord): the poller notices.
    *r.fake.muted.lock().unwrap() = false;
    r.hub.refresh_toggles().await;
    assert_eq!(expect(&mut ws, "state").await["on"], false);
}

#[tokio::test]
async fn pc_changes_reach_the_phone_live() {
    let r = rig(true).await;
    let mut ws = connect(r.addr, "ar-SA").await;
    let snap = expect(&mut ws, "snapshot").await;
    assert_eq!(snap["deck"]["lang"], "ar");
    assert_eq!(snap["deck"]["modes"][0]["pages"][0]["buttons"][0]["label"], "ar-play");

    let mut cfg = (*r.hub.config()).clone();
    cfg.modes[0].pages[0].buttons[0].label = "Pause".into();
    cfg.modes[0].pages[0].buttons[0].i18n = I18n::default();
    r.hub.set_config(cfg).unwrap();
    let snap = expect(&mut ws, "snapshot").await;
    assert_eq!(snap["deck"]["modes"][0]["pages"][0]["buttons"][0]["label"], "Pause");

    send(&mut ws, json!({"t":"setMode","mode":"dev"})).await;
    assert_eq!(expect(&mut ws, "mode").await["mode"], "dev");
    assert_eq!(r.hub.config().active_mode, "dev");
    send(&mut ws, json!({"t":"setMode","mode":"nope"})).await;
    assert_eq!(expect(&mut ws, "error").await["code"], "mode");
}

#[tokio::test]
async fn edits_to_the_file_are_picked_up_and_bad_edits_rejected() {
    let r = rig(true).await;
    let mut events = r.hub.subscribe_events();
    let path = r.hub.paths.config();
    let text = std::fs::read_to_string(&path).unwrap().replace("\"label\": \"play\"", "\"label\": \"Play!\"");
    std::fs::write(&path, text).unwrap();
    r.hub.reload_from_disk();
    assert!(r.hub.config().buttons().any(|b| b.label == "Play!"));
    std::fs::write(&path, "{ not json").unwrap();
    r.hub.reload_from_disk();
    assert!(r.hub.config().buttons().any(|b| b.label == "Play!"), "last good config is kept");
    let mut saw_error = false;
    while let Ok(ev) = events.try_recv() {
        saw_error |= matches!(ev, HubEvent::ConfigError { .. });
    }
    assert!(saw_error);
}

#[tokio::test]
async fn new_phones_wait_for_approval() {
    let r = rig(false).await;
    let mut events = r.hub.subscribe_events();
    let mut ws = connect(r.addr, "en").await;
    expect(&mut ws, "hello").await;
    assert_eq!(expect(&mut ws, "pairing").await["state"], "pending");
    let node = loop {
        if let Ok(HubEvent::PairingRequest { node_id, .. }) = events.recv().await {
            break node_id;
        }
    };
    assert_eq!(r.hub.pending().len(), 1);
    assert!(r.hub.approve(&node));
    assert_eq!(expect(&mut ws, "pairing").await["state"], "approved");
    expect(&mut ws, "snapshot").await;
    assert!(r.hub.is_approved(&node));

    // Approved phones go straight in next time.
    let mut ws2 = connect(r.addr, "en").await;
    expect(&mut ws2, "snapshot").await;

    // Revoking kicks the phone out.
    r.hub.revoke(&node);
    assert_eq!(expect(&mut ws2, "pairing").await["state"], "denied");
}

#[tokio::test]
async fn denied_phones_are_told_so() {
    let r = rig(false).await;
    let mut events = r.hub.subscribe_events();
    let mut ws = connect(r.addr, "en").await;
    expect(&mut ws, "pairing").await;
    let node = loop {
        if let Ok(HubEvent::PairingRequest { node_id, .. }) = events.recv().await {
            break node_id;
        }
    };
    r.hub.deny(&node);
    assert_eq!(expect(&mut ws, "pairing").await["state"], "denied");
    assert!(!r.hub.is_approved(&node));
}

#[tokio::test]
async fn wrong_protocol_version_is_refused() {
    let r = rig(true).await;
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{}/ws", r.addr)).await.unwrap();
    send(&mut ws, json!({"t":"hello","protocol":99,"client":"future"})).await;
    assert_eq!(expect(&mut ws, "error").await["code"], "protocol");
}

/// A key with a sound meter whose level the test sets.
struct Level(Arc<Mutex<f32>>);

impl sdm_actions::Action for Level {
    fn meta(&self) -> sdm_actions::ActionMeta {
        sdm_actions::ActionMeta { kind: "test.level", name: "Level", meter: true, ..Default::default() }
    }
    fn execute(&self, _: &sdm_actions::Params, _: &sdm_actions::Ctx<'_>) -> Result<(), ActionError> {
        Ok(())
    }
    fn meter(&self, _: &sdm_actions::Params) -> Option<f32> {
        self.0.lock().ok().map(|l| *l)
    }
}

#[tokio::test]
async fn sound_levels_stream_to_the_phone() {
    let dir = tempfile::tempdir().unwrap();
    let level = Arc::new(Mutex::new(0.0_f32));
    let mut registry = Registry::with_builtins();
    registry.register(Level(level.clone()));
    let with_meter = || {
        let mut c = config();
        c.modes[0].pages[0].buttons.push(button("vu", 3, ActionSpec::new("test.level")));
        c
    };
    let hub = Hub::open(
        Paths::at(dir.path()),
        registry,
        Arc::new(Fake::default()),
        Arc::new(NoWhois),
        HubOptions { approve_all: true, allow_loopback: true },
        with_meter,
    );
    // No phone yet: nothing is computed or sent.
    hub.push_meters();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = sdm_server::router(hub.clone()).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let mut ws = connect(addr, "en").await;
    let snap = expect(&mut ws, "snapshot").await;
    let buttons = snap["deck"]["modes"][0]["pages"][0]["buttons"].as_array().unwrap();
    let vu = buttons.iter().find(|b| b["id"] == "vu").unwrap();
    assert_eq!(vu["meter"], true, "meter keys are marked so the phone draws the track");
    assert!(buttons.iter().filter(|b| b["id"] != "vu").all(|b| b.get("meter").is_none()));

    *level.lock().unwrap() = 0.5;
    hub.push_meters();
    let m = expect(&mut ws, "meters").await;
    assert_eq!(m["levels"]["vu"], 0.5);

    // The same level again sends nothing; silence clears the key.
    hub.push_meters();
    *level.lock().unwrap() = 0.0;
    hub.push_meters();
    let m = expect(&mut ws, "meters").await;
    assert!(m["levels"].as_object().unwrap().is_empty());
}
