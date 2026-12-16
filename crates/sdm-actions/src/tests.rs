//! Engine tests against a recording fake platform: no real keys are pressed.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use sdm_core::ActionSpec;
use serde_json::json;

use crate::keys::{Chord, Key};
use crate::platform::{AudioDevice, CommandSpec, Platform, Proc};
use crate::{Action, ActionError, ActionMeta, Ctx, LiveCtx, Params, Registry};

#[derive(Default)]
struct Fake {
    log: Mutex<Vec<String>>,
    mic_muted: Mutex<bool>,
    running: Vec<&'static str>,
}

impl Fake {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
    fn push(&self, s: String) {
        self.log.lock().unwrap().push(s);
    }
}

impl Platform for Fake {
    fn send_chord(&self, c: &Chord) -> Result<(), ActionError> {
        let mods: Vec<String> = c.modifiers.iter().map(ToString::to_string).collect();
        let keys: Vec<String> = c.keys.iter().map(ToString::to_string).collect();
        self.push(format!("keys {}|{}", mods.join("+"), keys.join("+")));
        Ok(())
    }
    fn shell_open(&self, t: &str, a: Option<&str>, _: Option<&str>) -> Result<(), ActionError> {
        self.push(format!("open {t} {}", a.unwrap_or("")).trim().to_owned());
        Ok(())
    }
    fn focus_process(&self, exe: &str) -> Result<bool, ActionError> {
        let hit = self.running.contains(&exe);
        if hit {
            self.push(format!("focus {exe}"));
        }
        Ok(hit)
    }
    fn close_process(&self, exe: &str) -> Result<bool, ActionError> {
        Ok(self.running.contains(&exe))
    }
    fn run_command(&self, c: &CommandSpec) -> Result<(), ActionError> {
        self.push(format!("run {} hidden={} wait={}", c.command, c.hidden, c.wait));
        Ok(())
    }
    fn get_mute(&self, _: AudioDevice) -> Result<bool, ActionError> {
        Ok(*self.mic_muted.lock().unwrap())
    }
    fn set_mute(&self, _: AudioDevice, m: bool) -> Result<(), ActionError> {
        *self.mic_muted.lock().unwrap() = m;
        Ok(())
    }
    fn lock_screen(&self) -> Result<(), ActionError> {
        self.push("lock".into());
        Ok(())
    }
    fn sleep(&self) -> Result<(), ActionError> {
        self.push("sleep".into());
        Ok(())
    }
    fn chord_edge(&self, c: &Chord, down: bool) -> Result<(), ActionError> {
        let keys: Vec<String> = c.modifiers.iter().chain(c.keys.iter()).map(ToString::to_string).collect();
        self.push(format!("{} {}", if down { "down" } else { "up" }, keys.join("+")));
        Ok(())
    }
}

fn spec(v: serde_json::Value) -> ActionSpec {
    serde_json::from_value(v).unwrap()
}

#[test]
fn media_and_hotkeys_reach_the_platform() {
    let r = Registry::with_builtins();
    let f = Fake::default();
    r.execute(&spec(json!({"type":"media.key","key":"playPause"})), &f).unwrap();
    r.execute(&spec(json!({"type":"keys.hotkey","keys":"Ctrl+Shift+M"})), &f).unwrap();
    assert_eq!(f.log(), vec!["keys |MediaPlayPause", "keys Ctrl+Shift|M"]);
    let err = r.execute(&spec(json!({"type":"media.key","key":"louder"})), &f).unwrap_err();
    assert!(matches!(err, ActionError::BadParams(_)));
}

#[test]
fn app_open_focuses_when_running_and_launches_otherwise() {
    let r = Registry::with_builtins();
    let f = Fake { running: vec!["Discord.exe"], ..Fake::default() };
    r.execute(&spec(json!({"type":"app.open","target":"discord.lnk","process":"Discord.exe"})), &f).unwrap();
    r.execute(&spec(json!({"type":"app.open","target":"obs.lnk","process":"obs64.exe"})), &f).unwrap();
    assert_eq!(f.log(), vec!["focus Discord.exe", "open obs.lnk"]);
    let err = r.execute(&spec(json!({"type":"app.focus","process":"obs64.exe"})), &f).unwrap_err();
    assert_eq!(err, ActionError::NotRunning("obs64.exe".into()));
}

#[test]
fn urls_are_filtered() {
    let r = Registry::with_builtins();
    let f = Fake::default();
    r.execute(&spec(json!({"type":"open.url","url":"steam://rungameid/2073850"})), &f).unwrap();
    for bad in ["javascript:alert(1)", "file:///C:/x", "not a url"] {
        assert!(r.execute(&spec(json!({"type":"open.url","url":bad})), &f).is_err(), "{bad}");
    }
    assert_eq!(f.log(), vec!["open steam://rungameid/2073850"]);
}

#[test]
fn mute_is_a_live_toggle() {
    let r = Registry::with_builtins();
    let f = Fake::default();
    let mic = spec(json!({"type":"audio.mute","device":"mic"}));
    assert!(r.is_toggle(&mic));
    assert_eq!(r.state(&mic, &f), Some(false));
    r.execute(&mic, &f).unwrap();
    assert_eq!(r.state(&mic, &f), Some(true));
    r.execute(&mic, &f).unwrap();
    assert_eq!(r.state(&mic, &f), Some(false));
    let play = spec(json!({"type":"media.key","key":"next"}));
    assert!(!r.is_toggle(&play));
    assert_eq!(r.state(&play, &f), None);
}

#[test]
fn multi_runs_steps_in_order_and_refuses_nesting() {
    let r = Registry::with_builtins();
    let f = Fake::default();
    let m = spec(json!({"type":"multi","steps":[
        {"action":{"type":"keys.hotkey","keys":"Win+D"}},
        {"delayMs":5,"action":{"type":"system.lock"}}
    ]}));
    r.execute(&m, &f).unwrap();
    assert_eq!(f.log(), vec!["keys Win|D", "lock"]);
    let nested = spec(json!({"type":"multi","steps":[{"action":{"type":"multi","steps":[]}}]}));
    assert!(r.execute(&nested, &f).is_err());
}

#[test]
fn commands_default_to_hidden_and_async() {
    let r = Registry::with_builtins();
    let f = Fake::default();
    r.execute(&spec(json!({"type":"system.command","command":"npm run dev"})), &f).unwrap();
    r.execute(&spec(json!({"type":"system.command","command":"cargo build","wait":true,"hidden":false})), &f).unwrap();
    assert_eq!(f.log(), vec!["run npm run dev hidden=true wait=false", "run cargo build hidden=false wait=true"]);
}

#[test]
fn unknown_types_and_missing_params_are_clear_errors() {
    let r = Registry::with_builtins();
    let f = Fake::default();
    let e = r.execute(&spec(json!({"type":"obs.scene"})), &f).unwrap_err();
    assert_eq!(e.to_string(), "unknown action type \"obs.scene\"");
    let e = r.execute(&spec(json!({"type":"keys.hotkey"})), &f).unwrap_err();
    assert_eq!(e.to_string(), "missing \"keys\"");
}

struct Hello;
impl Action for Hello {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "plugin.hello",
            name: "Hello",
            category: "Plugins",
            description: "test plugin",
            params: vec![],
            toggle: false,
            ..ActionMeta::default()
        }
    }
    fn execute(&self, _: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        ctx.platform.send_chord(&Chord::single(Key::F(13)))
    }
}

#[test]
fn plugins_register_new_types() {
    let mut r = Registry::with_builtins();
    r.register(Hello);
    assert!(r.catalog().iter().any(|m| m.kind == "plugin.hello"));
    let f = Fake::default();
    r.execute(&spec(json!({"type":"plugin.hello"})), &f).unwrap();
    assert_eq!(f.log(), vec!["keys |F13"]);
}

#[test]
fn hold_keys_press_and_release_separately() {
    let r = Registry::with_builtins();
    let f = Fake::default();
    let ptt = spec(json!({"type":"keys.hold","keys":"Ctrl+F13"}));
    assert!(r.is_hold(&ptt));
    r.hold(&ptt, &f, true).unwrap();
    r.hold(&ptt, &f, false).unwrap();
    assert_eq!(f.log(), vec!["down Ctrl+F13", "up Ctrl+F13"]);
    // Plain keys are not hold keys.
    assert!(!r.is_hold(&spec(json!({"type":"keys.hotkey","keys":"A"}))));
}

#[test]
fn app_keys_show_when_their_program_runs() {
    let r = Registry::with_builtins();
    let f = Fake::default();
    let procs = vec![Proc { pid: 7, exe: "obs64.exe".into(), path: None }];
    let ctx = LiveCtx { platform: &f, procs: &procs, foreground: None };
    let obs = spec(json!({"type":"app.open","target":"obs.lnk","process":"OBS64.exe"}));
    assert!(r.live_ms(&obs) > 0);
    let live = r.live(&obs, &ctx).unwrap();
    assert!(live.active && live.badge.as_deref() == Some("Running"));
    let code = spec(json!({"type":"app.open","target":"code","process":"Code"}));
    assert_eq!(r.live(&code, &ctx), None);
    // No process name: nothing to watch.
    assert_eq!(r.live(&spec(json!({"type":"app.open","target":"x"})), &ctx), None);
}
