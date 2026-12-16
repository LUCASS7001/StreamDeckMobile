//! Built-in action types. Each one is small on purpose: it reads its parameters, then makes
//! one or two [`Platform`] calls.

use std::thread;
use std::time::Duration;

use sdm_core::{ActionSpec, Live, Tone};
use serde_json::Value;

use crate::keys::{Chord, Key};
use crate::platform::{expand_path, AudioDevice, CommandSpec, Platform, VolumeChange};
use crate::{opt_str, str_param, Action, ActionError, ActionMeta, Ctx, LiveCtx, ParamMeta, Params, Registry};

pub(crate) fn register_all(r: &mut Registry) {
    r.register(MediaKey);
    r.register(Hotkey);
    r.register(AppOpen);
    r.register(AppFocus);
    r.register(AppClose);
    r.register(OpenUrl);
    r.register(OpenPath);
    r.register(RunCommand);
    r.register(AudioMute);
    r.register(SystemLock);
    r.register(SystemSleep);
    r.register(Multi);
    r.register(HoldKeys);
    r.register(AppVolumeAction);
    r.register(DeckFolder);
    r.register(DeckMode);
}

// ── deck.folder / deck.mode ────────────────────────────────────────────────────────────
// Navigation keys. The phone opens folders itself and the server switches modes, so these
// only describe themselves for the editor; running one here does nothing.

struct DeckFolder;

impl Action for DeckFolder {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: sdm_core::FOLDER_ACTION,
            name: "Open folder",
            category: "Deck",
            description: "Opens a folder of more keys on the phone.",
            params: vec![param("folder", "Folder", "folder", true)],
            toggle: false,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, _: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        Ok(())
    }
}

struct DeckMode;

impl Action for DeckMode {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: sdm_core::MODE_ACTION,
            name: "Switch mode",
            category: "Deck",
            description: "Switches the whole deck to another mode.",
            params: vec![param("mode", "Mode", "mode", true)],
            toggle: false,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, _: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        Ok(())
    }
}

const fn param(key: &'static str, label: &'static str, kind: &'static str, required: bool) -> ParamMeta {
    ParamMeta { key, label, kind, required }
}

// ── media.key ──────────────────────────────────────────────────────────────────────────

struct MediaKey;

impl Action for MediaKey {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "media.key",
            name: "Media key",
            category: "Media",
            description: "Play/pause, next, previous, stop, volume up/down or mute.",
            params: vec![param(
                "key",
                "Key",
                "choice:playPause|next|previous|stop|volumeUp|volumeDown|volumeMute",
                true,
            )],
            toggle: false,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let key = match str_param(p, "key")? {
            "playPause" => Key::MediaPlayPause,
            "next" => Key::MediaNext,
            "previous" => Key::MediaPrevious,
            "stop" => Key::MediaStop,
            "volumeUp" => Key::VolumeUp,
            "volumeDown" => Key::VolumeDown,
            "volumeMute" => Key::VolumeMute,
            other => return Err(ActionError::BadParams(format!("unknown media key \"{other}\""))),
        };
        ctx.platform.send_chord(&Chord::single(key))
    }
}

// ── keys.hotkey ────────────────────────────────────────────────────────────────────────

struct Hotkey;

impl Action for Hotkey {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "keys.hotkey",
            name: "Hotkey",
            category: "Keyboard",
            description: "Presses a key combination, e.g. Ctrl+Shift+M.",
            params: vec![param("keys", "Keys", "keys", true)],
            toggle: false,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let chord = Chord::parse(str_param(p, "keys")?).map_err(ActionError::BadParams)?;
        ctx.platform.send_chord(&chord)
    }
}

// ── app.open / app.focus / app.close ──────────────────────────────────────────────────

/// Focuses the app when it is running, launches it otherwise. The default for app keys.
struct AppOpen;

impl Action for AppOpen {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "app.open",
            name: "Open app",
            category: "Apps",
            description: "Brings the app to the front, or launches it when it is not running.",
            params: vec![
                param("target", "Program, shortcut or URL", "path", true),
                param("process", "Process name (to focus)", "text", false),
                param("args", "Arguments", "text", false),
            ],
            toggle: false,
            live_ms: 2500,
            ..ActionMeta::default()
        }
    }

    fn live(&self, p: &Params, ctx: &LiveCtx<'_>) -> Option<Live> {
        running_badge(opt_str(p, "process")?, ctx)
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        if let Some(process) = opt_str(p, "process") {
            if ctx.platform.focus_process(process)? {
                return Ok(());
            }
        }
        let target = expand_path(str_param(p, "target")?);
        ctx.platform.shell_open(&target, opt_str(p, "args"), opt_str(p, "cwd"))
    }
}

struct AppFocus;

impl Action for AppFocus {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "app.focus",
            name: "Focus app",
            category: "Apps",
            description: "Brings a running app to the front.",
            params: vec![param("process", "Process name", "text", true)],
            toggle: false,
            live_ms: 2500,
            ..ActionMeta::default()
        }
    }

    fn live(&self, p: &Params, ctx: &LiveCtx<'_>) -> Option<Live> {
        running_badge(opt_str(p, "process")?, ctx)
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let process = str_param(p, "process")?;
        if ctx.platform.focus_process(process)? {
            Ok(())
        } else {
            Err(ActionError::NotRunning(process.to_owned()))
        }
    }
}

/// "Running" pill on app keys whose program is open (games show which one you are in).
fn running_badge(process: &str, ctx: &LiveCtx<'_>) -> Option<Live> {
    ctx.is_running(process).then(|| Live {
        badge: Some("Running".into()),
        tone: Some(Tone::Ok),
        active: true,
        ..Live::default()
    })
}

struct AppClose;

impl Action for AppClose {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "app.close",
            name: "Close app",
            category: "Apps",
            description: "Asks a running app to close its windows.",
            params: vec![param("process", "Process name", "text", true)],
            toggle: false,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let process = str_param(p, "process")?;
        if ctx.platform.close_process(process)? {
            Ok(())
        } else {
            Err(ActionError::NotRunning(process.to_owned()))
        }
    }
}

// ── open.url / open.path / system.command ─────────────────────────────────────────────

struct OpenUrl;

impl Action for OpenUrl {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "open.url",
            name: "Open URL",
            category: "Open",
            description: "Opens a web page or app link (steam://, discord://, …).",
            params: vec![param("url", "URL", "url", true)],
            toggle: false,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let url = str_param(p, "url")?.trim();
        let scheme = url.split(':').next().unwrap_or_default().to_ascii_lowercase();
        if !url.contains(':') || matches!(scheme.as_str(), "javascript" | "file" | "vbscript" | "data") {
            return Err(ActionError::BadParams(format!("\"{url}\" is not an allowed URL")));
        }
        ctx.platform.shell_open(url, None, None)
    }
}

struct OpenPath;

impl Action for OpenPath {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "open.path",
            name: "Open folder or file",
            category: "Open",
            description: "Opens a folder in Explorer, or a file in its default app.",
            params: vec![param("path", "Path", "path", true)],
            toggle: false,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let path = expand_path(str_param(p, "path")?);
        if !std::path::Path::new(&path).exists() {
            return Err(ActionError::BadParams(format!("\"{path}\" does not exist")));
        }
        ctx.platform.shell_open(&path, None, None)
    }
}

struct RunCommand;

impl Action for RunCommand {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "system.command",
            name: "Run command",
            category: "System",
            description: "Runs a script or command line. With \"wait\", the key shows success or failure.",
            params: vec![
                param("command", "Command", "text", true),
                param("cwd", "Working folder", "path", false),
                param("wait", "Wait and report result", "bool", false),
                param("hidden", "Hide window", "bool", false),
            ],
            toggle: false,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let args = match p.get("args") {
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| v.as_str().map(expand_path).ok_or_else(|| ActionError::BadParams("args must be text".into())))
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => return Err(ActionError::BadParams("args must be a list".into())),
            None => Vec::new(),
        };
        let cmd = CommandSpec {
            command: expand_path(str_param(p, "command")?),
            args,
            cwd: opt_str(p, "cwd").map(expand_path),
            hidden: p.get("hidden").and_then(Value::as_bool).unwrap_or(true),
            wait: p.get("wait").and_then(Value::as_bool).unwrap_or(false),
        };
        ctx.platform.run_command(&cmd)
    }
}

// ── audio.mute (toggle) ───────────────────────────────────────────────────────────────

struct AudioMute;

fn audio_device(p: &Params) -> Result<AudioDevice, ActionError> {
    match opt_str(p, "device").unwrap_or("mic") {
        "mic" => Ok(AudioDevice::Mic),
        "speakers" => Ok(AudioDevice::Speakers),
        other => Err(ActionError::BadParams(format!("unknown audio device \"{other}\""))),
    }
}

impl Action for AudioMute {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "audio.mute",
            name: "Mute",
            category: "Audio",
            description: "Mutes the default microphone or speakers. The key turns red while muted.",
            params: vec![
                param("device", "Device", "choice:mic|speakers", true),
                param("set", "Action", "choice:toggle|on|off", false),
            ],
            toggle: true,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let device = audio_device(p)?;
        let target = match opt_str(p, "set").unwrap_or("toggle") {
            "toggle" => !ctx.platform.get_mute(device)?,
            "on" => true,
            "off" => false,
            other => return Err(ActionError::BadParams(format!("unknown set \"{other}\""))),
        };
        ctx.platform.set_mute(device, target)
    }

    fn state(&self, p: &Params, platform: &dyn Platform) -> Option<bool> {
        platform.get_mute(audio_device(p).ok()?).ok()
    }
}

// ── system.lock / system.sleep ────────────────────────────────────────────────────────

struct SystemLock;

impl Action for SystemLock {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "system.lock",
            name: "Lock PC",
            category: "System",
            description: "Locks Windows.",
            params: vec![],
            toggle: false,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, _: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        ctx.platform.lock_screen()
    }
}

struct SystemSleep;

impl Action for SystemSleep {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "system.sleep",
            name: "Sleep PC",
            category: "System",
            description: "Puts the PC to sleep. The phone reconnects when it wakes.",
            params: vec![],
            toggle: false,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, _: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        ctx.platform.sleep()
    }
}

// ── multi ─────────────────────────────────────────────────────────────────────────────

/// Runs a list of actions in order, with optional delays. Stops at the first failure.
struct Multi;

const MAX_STEPS: usize = 64;
const MAX_DELAY_MS: u64 = 60_000;

impl Action for Multi {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "multi",
            name: "Multi-action",
            category: "Advanced",
            description: "Runs several actions in a row, with delays between them.",
            params: vec![param("steps", "Steps", "actions", true)],
            toggle: false,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let steps = p.get("steps").and_then(Value::as_array).ok_or_else(|| ActionError::missing("steps"))?;
        if steps.len() > MAX_STEPS {
            return Err(ActionError::BadParams(format!("at most {MAX_STEPS} steps")));
        }
        for (i, step) in steps.iter().enumerate() {
            let delay = step.get("delayMs").and_then(Value::as_u64).unwrap_or(0).min(MAX_DELAY_MS);
            if delay > 0 {
                thread::sleep(Duration::from_millis(delay));
            }
            let Some(action) = step.get("action") else { continue };
            let spec: ActionSpec = serde_json::from_value(action.clone())
                .map_err(|e| ActionError::BadParams(format!("step {}: {e}", i + 1)))?;
            if spec.kind == "multi" {
                return Err(ActionError::BadParams("multi-actions cannot be nested".into()));
            }
            ctx.registry.execute(&spec, ctx.platform).map_err(|e| ActionError::Os(format!("step {}: {e}", i + 1)))?;
        }
        Ok(())
    }
}

// ── keys.hold ─────────────────────────────────────────────────────────────────────────

/// Holds a key combination for as long as the finger stays on the key: push-to-talk.
struct HoldKeys;

impl Action for HoldKeys {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "keys.hold",
            name: "Hold keys (push-to-talk)",
            category: "Keyboard",
            description: "Holds the keys down while your finger is on the key, e.g. a push-to-talk key.",
            params: vec![param("keys", "Keys", "keys", true)],
            hold: true,
            ..ActionMeta::default()
        }
    }

    /// A plain tap still works (press and release), e.g. from the editor's Test button.
    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let chord = Chord::parse(str_param(p, "keys")?).map_err(ActionError::BadParams)?;
        ctx.platform.send_chord(&chord)
    }

    fn hold(&self, p: &Params, ctx: &Ctx<'_>, down: bool) -> Result<(), ActionError> {
        let chord = Chord::parse(str_param(p, "keys")?).map_err(ActionError::BadParams)?;
        ctx.platform.chord_edge(&chord, down)
    }
}

// ── audio.app ─────────────────────────────────────────────────────────────────────────

/// One app's slider in the Windows volume mixer.
struct AppVolumeAction;

impl Action for AppVolumeAction {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "audio.app",
            name: "App volume",
            category: "Audio",
            description: "Turns one app up or down in the Windows volume mixer, or mutes it. Shows its level.",
            params: vec![
                param("process", "Program, e.g. Spotify.exe", "text", true),
                param("change", "Action", "choice:up|down|mute", true),
                param("step", "Step in % (default 10)", "text", false),
            ],
            live_ms: 1500,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let process = str_param(p, "process")?;
        let step = opt_str(p, "step").and_then(|s| s.trim().trim_end_matches('%').parse::<f32>().ok()).unwrap_or(10.0);
        let change = match opt_str(p, "change").unwrap_or("up") {
            "down" => VolumeChange::Step(-step / 100.0),
            "mute" => VolumeChange::ToggleMute,
            _ => VolumeChange::Step(step / 100.0),
        };
        match ctx.platform.app_volume(process, change)? {
            Some(_) => Ok(()),
            None => Err(ActionError::Os(format!("{process} is not playing any sound right now"))),
        }
    }

    fn live(&self, p: &Params, ctx: &LiveCtx<'_>) -> Option<Live> {
        let process = opt_str(p, "process")?;
        if !ctx.is_running(process) {
            return Some(Live { sub: Some("Not running".into()), ..Live::default() });
        }
        let v = ctx.platform.app_volume(process, VolumeChange::Read).ok().flatten()?;
        Some(Live {
            text: Some(if v.muted { "Muted".into() } else { format!("{}%", (v.level * 100.0).round()) }),
            progress: Some(if v.muted { 0.0 } else { v.level }),
            tone: v.muted.then_some(Tone::Bad),
            ..Live::default()
        })
    }
}
