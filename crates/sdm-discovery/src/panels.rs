//! App panels: the few controls that matter for an app, opened by a long-press on its key
//! (a tap still opens the app). Known apps get a hand-made set; any other app gets the
//! generic one (volume, mute, close). Add your favourite app here (PRs welcome).

use sdm_core::ActionSpec;
use serde_json::json;

/// One key of a panel, before it is placed on a grid.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelKey {
    pub label: String,
    pub ar: String,
    /// Built-in phone icon.
    pub icon: &'static str,
    pub action: ActionSpec,
}

fn k(label: impl Into<String>, ar: impl Into<String>, icon: &'static str, action: ActionSpec) -> PanelKey {
    PanelKey { label: label.into(), ar: ar.into(), icon, action }
}

/// A hotkey that works wherever you are (the app listens for it globally).
fn global(label: &'static str, ar: &'static str, icon: &'static str, keys: &str) -> PanelKey {
    k(label, ar, icon, ActionSpec::new("keys.hotkey").with("keys", keys))
}

/// A hotkey for the app itself: brings it to the front first, then presses the keys.
fn inside(process: &str, label: &'static str, ar: &'static str, icon: &'static str, keys: &str) -> PanelKey {
    let steps = json!([
        { "action": ActionSpec::new("app.focus").with("process", process) },
        { "delayMs": 150, "action": ActionSpec::new("keys.hotkey").with("keys", keys) },
    ]);
    k(label, ar, icon, ActionSpec::new("multi").with("steps", steps))
}

fn media(label: &'static str, ar: &'static str, icon: &'static str, key: &str) -> PanelKey {
    k(label, ar, icon, ActionSpec::new("media.key").with("key", key))
}

fn url(label: &'static str, ar: &'static str, icon: &'static str, to: &str) -> PanelKey {
    k(label, ar, icon, ActionSpec::new("open.url").with("url", to))
}

fn volume(process: &str) -> [PanelKey; 3] {
    let v = |label, ar, icon, change: &str| {
        k(label, ar, icon, ActionSpec::new("audio.app").with("process", process).with("change", change))
    };
    [
        v("Volume −", "خفض الصوت", "voldown", "down"),
        v("Volume +", "رفع الصوت", "volup", "up"),
        v("Mute app", "كتم التطبيق", "mute", "mute"),
    ]
}

fn close(process: &str) -> PanelKey {
    k("Close", "إغلاق", "x", ActionSpec::new("app.close").with("process", process))
}

/// The panel for an app, found by its process name (`Discord.exe`). Empty when there is no
/// process to talk to, so the key simply gets no panel.
pub fn panel_keys(process: &str) -> Vec<PanelKey> {
    let process = process.trim();
    if process.is_empty() {
        return Vec::new();
    }
    let p = process;
    let mut keys = match process.to_ascii_lowercase().as_str() {
        // Discord's own default keybinds for mute and deafen. Push-to-talk has no default:
        // set it in Discord (User Settings → Keybinds → Push to Talk) by holding this key.
        "discord.exe" => vec![
            k("Push to talk", "اضغط للتحدث", "mic", ActionSpec::new("keys.hold").with("keys", "F13")),
            global("Mute", "كتم", "micoff", "Ctrl+Shift+M"),
            global("Deafen", "صم", "headset", "Ctrl+Shift+D"),
        ],
        "spotify.exe" => vec![
            media("Play / Pause", "تشغيل", "play", "playPause"),
            media("Previous", "السابق", "prev", "previous"),
            media("Next", "التالي", "next", "next"),
            k("Now playing", "يعمل الآن", "music", ActionSpec::new("media.now")),
        ],
        // Without OBS running there are no scenes to read; see `obs_panel` for the full one.
        "obs64.exe" | "obs32.exe" | "obs.exe" => return obs_panel(&[], None, None, usize::MAX),
        "code.exe" | "cursor.exe" => {
            return vec![
                inside(p, "Command palette", "لوحة الأوامر", "search", "Ctrl+Shift+P"),
                inside(p, "Quick open", "فتح سريع", "folder", "Ctrl+P"),
                inside(p, "Terminal", "الطرفية", "terminal", "Ctrl+`"),
                inside(p, "Run", "تشغيل", "play", "F5"),
                inside(p, "Save all", "حفظ الكل", "download", "Ctrl+Alt+S"),
                inside(p, "Format", "تنسيق", "code", "Shift+Alt+F"),
                close(p),
            ];
        }
        "devenv.exe" => {
            return vec![
                inside(p, "Build", "بناء", "bolt", "Ctrl+Shift+B"),
                inside(p, "Run", "تشغيل", "play", "F5"),
                inside(p, "Stop", "إيقاف", "stop", "Shift+F5"),
                inside(p, "Search", "بحث", "search", "Ctrl+Q"),
                close(p),
            ];
        }
        "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "opera.exe" => vec![
            inside(p, "New tab", "تبويب جديد", "plus", "Ctrl+T"),
            inside(p, "Reopen tab", "إعادة فتح", "rotate", "Ctrl+Shift+T"),
            inside(p, "Close tab", "إغلاق التبويب", "x", "Ctrl+W"),
            inside(p, "Refresh", "تحديث", "refresh", "F5"),
            inside(p, "Back", "رجوع", "back", "Alt+Left"),
        ],
        "steam.exe" | "steamwebhelper.exe" => {
            return vec![
                url("Library", "المكتبة", "pad", "steam://open/games"),
                url("Downloads", "التنزيلات", "download", "steam://open/downloads"),
                url("Friends", "الأصدقاء", "chat", "steam://open/friends"),
                url("Big Picture", "الشاشة الكبيرة", "film", "steam://open/bigpicture"),
                close(p),
            ];
        }
        "resolve.exe" => {
            return vec![
                inside(p, "Play / Stop", "تشغيل", "play", "Space"),
                inside(p, "Cut", "قص", "scissors", "Ctrl+B"),
                inside(p, "Ripple delete", "حذف متتابع", "x", "Shift+Delete"),
                inside(p, "Undo", "تراجع", "rotate", "Ctrl+Z"),
                inside(p, "Save", "حفظ", "download", "Ctrl+S"),
            ];
        }
        _ => Vec::new(),
    };
    keys.extend(volume(p));
    keys.push(close(p));
    keys
}

/// Is this the OBS Studio process?
pub fn is_obs(process: &str) -> bool {
    matches!(process.trim().to_ascii_lowercase().as_str(), "obs64.exe" | "obs32.exe" | "obs.exe")
}

/// The OBS panel: your scenes first (tap one to put it on air), then streaming, recording
/// and both audio sources (mute with a live sound meter, and volume). OBS is driven through
/// its WebSocket, so all of it works with OBS in the background. No close key: closing OBS
/// by accident mid-stream would hurt. `fit` is the number of cells in the panel; scenes
/// that do not fit are left out.
pub fn obs_panel(scenes: &[String], mic: Option<&str>, desktop: Option<&str>, fit: usize) -> Vec<PanelKey> {
    let mic = mic.unwrap_or("Mic/Aux");
    let desktop = desktop.unwrap_or("Desktop Audio");
    let mute = |label, ar, icon, input: &str| k(label, ar, icon, ActionSpec::new("obs.mute").with("input", input));
    let vol = |label, ar, icon, input: &str, step: &str| {
        k(label, ar, icon, ActionSpec::new("obs.volume").with("input", input).with("stepDb", step))
    };
    let controls = vec![
        k("Go live", "بث مباشر", "stream", ActionSpec::new("obs.stream")),
        k("Record", "تسجيل", "rec", ActionSpec::new("obs.record")),
        k("Save replay", "حفظ الإعادة", "replay", ActionSpec::new("obs.replay").with("set", "save")),
        mute("Mic", "الميكروفون", "mic", mic),
        mute("Desktop audio", "صوت الجهاز", "spk", desktop),
        vol("Mic −", "خفض المايك", "voldown", mic, "-3"),
        vol("Mic +", "رفع المايك", "volup", mic, "3"),
        vol("Desktop −", "خفض الجهاز", "voldown", desktop, "-3"),
        vol("Desktop +", "رفع الجهاز", "volup", desktop, "3"),
    ];
    let room = fit.saturating_sub(controls.len());
    let mut keys: Vec<PanelKey> = scenes
        .iter()
        .take(room)
        .map(|s| k(s.as_str(), s.as_str(), "scene", ActionSpec::new("obs.scene").with("scene", s.as_str())))
        .collect();
    keys.extend(controls);
    keys
}

/// Process name for an app key: its `process` parameter, or the file name of an `.exe` target.
pub fn process_of(action: &ActionSpec) -> Option<String> {
    if let Some(p) = action.str_param("process").filter(|p| !p.trim().is_empty()) {
        return Some(p.trim().to_owned());
    }
    let target = action.str_param("target")?.trim().trim_matches('"');
    let name = target.rsplit(['\\', '/']).next()?;
    name.to_ascii_lowercase().ends_with(".exe").then(|| name.to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn labels(process: &str) -> Vec<String> {
        panel_keys(process).into_iter().map(|k| k.label).collect()
    }

    #[test]
    fn discord_gets_its_important_controls_first() {
        let l = labels("Discord.exe");
        assert_eq!(&l[..3], ["Push to talk", "Mute", "Deafen"]);
        assert!(l.iter().any(|x| x == "Volume −") && l.iter().any(|x| x == "Close"));
        assert_eq!(panel_keys("DISCORD.EXE").len(), l.len());
    }

    #[test]
    fn any_app_gets_the_generic_panel_and_no_process_gets_none() {
        assert_eq!(labels("Notepad.exe"), ["Volume −", "Volume +", "Mute app", "Close"]);
        assert!(panel_keys("  ").is_empty());
    }

    #[test]
    fn obs_has_no_close_key() {
        assert!(!labels("obs64.exe").iter().any(|x| x == "Close"));
    }

    #[test]
    fn obs_panel_puts_your_scenes_first_and_uses_your_audio_names() {
        let scenes: Vec<String> = ["Stream Starting Soon", "Live Scene", "Be Right Back"].map(String::from).to_vec();
        let keys = obs_panel(&scenes, Some("Mic"), Some("Desktop"), 15);
        assert_eq!(keys[0].label, "Stream Starting Soon");
        assert_eq!(keys[0].action.str_param("scene"), Some("Stream Starting Soon"));
        let mic = keys.iter().find(|k| k.label == "Mic").unwrap();
        assert_eq!(mic.action.str_param("input"), Some("Mic"));
        assert!(keys.iter().any(|k| k.label == "Desktop +" && k.action.str_param("input") == Some("Desktop")));
        // Scenes that do not fit the panel are left out; the controls always stay.
        let many: Vec<String> = (0..20).map(|i| format!("Scene {i}")).collect();
        let keys = obs_panel(&many, None, None, 15);
        assert_eq!(keys.len(), 15);
        assert_eq!(keys.iter().filter(|k| k.action.kind == "obs.scene").count(), 6);
        assert!(is_obs("OBS64.EXE") && !is_obs("Discord.exe"));
    }

    #[test]
    fn hotkeys_for_an_app_focus_it_first() {
        let keys = panel_keys("Code.exe");
        let palette = &keys[0].action;
        assert_eq!(palette.kind, "multi");
        let steps = palette.params["steps"].as_array().unwrap();
        assert_eq!(steps[0]["action"]["type"], "app.focus");
        assert_eq!(steps[0]["action"]["process"], "Code.exe");
        assert_eq!(steps[1]["action"]["keys"], "Ctrl+Shift+P");
    }

    #[test]
    fn panels_fit_the_default_grid() {
        for p in ["Discord.exe", "Spotify.exe", "obs64.exe", "Code.exe", "devenv.exe", "chrome.exe", "steam.exe"] {
            assert!(panel_keys(p).len() <= 15, "{p}");
        }
    }

    #[test]
    fn process_comes_from_the_param_or_an_exe_target() {
        let a = ActionSpec::new("app.open").with("target", "C:\\Apps\\Tool.exe");
        assert_eq!(process_of(&a).as_deref(), Some("Tool.exe"));
        let a = ActionSpec::new("app.open").with("target", "x.lnk").with("process", "Real.exe");
        assert_eq!(process_of(&a).as_deref(), Some("Real.exe"));
        assert_eq!(process_of(&ActionSpec::new("app.open").with("target", "x.lnk")), None);
        assert_eq!(process_of(&ActionSpec::new("app.open").with("target", "steam://rungameid/1")), None);
    }
}
