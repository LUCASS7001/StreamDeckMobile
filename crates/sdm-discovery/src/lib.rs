//! First-run discovery: what is installed on this PC, and a sensible deck built from it.
//! Nothing here is specific to one machine: every path comes from the scan.

mod epic;
pub mod icons;
mod known;
mod panels;
mod projects;
mod steam;

use std::path::{Path, PathBuf};

use sdm_core::{ActionSpec, AutoSwitch, Button, Config, Grid, I18n, Icon, Mode, Page, Settings, Trigger};

pub use epic::{epic_games, EpicGame};
pub use known::{KnownApp, Slot, KNOWN_APPS};
pub use panels::{is_obs, obs_panel, panel_keys, process_of, PanelKey};
pub use projects::{on_path, recent_projects, Project};
pub use steam::{steam_games, SteamGame};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundApp {
    pub app: &'static KnownApp,
    /// Shortcut or exe to launch, with user folders written as %APPDATA% etc.
    pub target: String,
    /// Extracted icon (`user-icons/...png`), once [`Discovery::extract_icons`] ran.
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Discovery {
    pub apps: Vec<FoundApp>,
    pub games: Vec<SteamGame>,
    pub epic: Vec<EpicGame>,
    /// Per game key ("steam-<id>", "epic-<app>"): extracted exe icon.
    pub game_icons: std::collections::HashMap<String, String>,
    /// Per game key: cover art copied into the icon folder.
    pub game_covers: std::collections::HashMap<String, String>,
    /// Per game key: the main exe's file name, so the deck can tell the game is running.
    pub game_exes: std::collections::HashMap<String, String>,
}

/// Install folders of every installed game with its name, for "a game is running" detection.
/// Cheap (reads the stores' manifest files only), so it runs at every start.
pub fn game_dirs() -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> =
        steam_games().into_iter().filter_map(|g| Some((g.name, g.install_dir?))).collect();
    out.extend(epic_games().into_iter().map(|g| (g.name, g.install_dir)));
    out
}

impl Discovery {
    pub fn scan() -> Self {
        let shortcuts = start_menu_shortcuts();
        let apps = KNOWN_APPS
            .iter()
            .filter_map(|app| {
                let target = app
                    .shortcut
                    .iter()
                    .find_map(|name| shortcuts.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)))
                    .map(|(_, p)| portable(p))
                    .or_else(|| app.fallback.map(str::to_owned))?;
                Some(FoundApp { app, target, icon: None })
            })
            .collect();
        let games = steam_games();
        let epic = epic_games();
        tracing::info!(apps = KNOWN_APPS.len(), steam = games.len(), epic = epic.len(), "discovery finished");
        Self {
            apps,
            games,
            epic,
            game_icons: Default::default(),
            game_covers: Default::default(),
            game_exes: Default::default(),
        }
    }

    /// Pulls the real icon of every found app and game into `dir`. Failures are logged and
    /// the key keeps its built-in icon.
    pub fn extract_icons(&mut self, dir: &Path) {
        for f in &mut self.apps {
            match icons::save_icon(Path::new(&expand_env(&f.target)), dir, f.app.id) {
                Ok(src) => f.icon = Some(src),
                Err(e) => tracing::debug!(app = f.app.id, error = %e, "no icon"),
            }
        }
        let mut found: Vec<(String, Option<PathBuf>, Option<&PathBuf>)> = Vec::new();
        for g in &self.games {
            found.push((format!("steam-{}", g.app_id), g.main_exe(), g.cover.as_ref()));
        }
        for g in &self.epic {
            found.push((format!("epic-{}", icons::slug(&g.app_name)), g.exe.clone(), None));
        }
        for (id, exe, cover) in found {
            if let Some(cover) = cover {
                match icons::save_cover(cover, dir, &format!("{id}-cover")) {
                    Ok(src) => {
                        self.game_covers.insert(id.clone(), src);
                    }
                    Err(e) => tracing::debug!(game = id, error = %e, "no cover"),
                }
            }
            let Some(exe) = exe else { continue };
            if let Some(name) = exe.file_name() {
                self.game_exes.insert(id.clone(), name.to_string_lossy().into_owned());
            }
            match icons::save_icon(&exe, dir, &id) {
                Ok(src) => {
                    self.game_icons.insert(id, src);
                }
                Err(e) => tracing::debug!(game = id, error = %e, "no icon"),
            }
        }
    }

    pub fn has(&self, id: &str) -> Option<&FoundApp> {
        self.apps.iter().find(|a| a.app.id == id)
    }
}

/// All Start Menu shortcuts: (display name, path).
pub fn start_menu_shortcuts() -> Vec<(String, PathBuf)> {
    let mut roots = Vec::new();
    for var in ["ProgramData", "APPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            roots.push(Path::new(&base).join("Microsoft").join("Windows").join("Start Menu").join("Programs"));
        }
    }
    let mut out = Vec::new();
    for root in roots {
        walk(&root, 0, &mut out);
    }
    out
}

fn walk(dir: &Path, depth: u8, out: &mut Vec<(String, PathBuf)>) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, depth + 1, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            if let Some(stem) = p.file_stem() {
                out.push((stem.to_string_lossy().into_owned(), p));
            }
        }
    }
}

/// Expands `%VAR%` references (the reverse of [`portable`]).
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else { break };
        let name = &rest[start + 1..start + 1 + len];
        out.push_str(&rest[..start]);
        match std::env::var(name) {
            Ok(v) if !name.is_empty() => out.push_str(&v),
            _ => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

/// Rewrites user-specific prefixes as environment variables so layouts can be shared.
pub fn portable(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    for var in ["APPDATA", "LOCALAPPDATA", "ProgramData", "USERPROFILE"] {
        if let Ok(v) = std::env::var(var) {
            if !v.is_empty() && s.to_ascii_lowercase().starts_with(&v.to_ascii_lowercase()) {
                return format!("%{var}%{}", &s[v.len()..]);
            }
        }
    }
    s
}

// ── building the first deck ───────────────────────────────────────────────────────────

struct Key {
    id: String,
    label: String,
    ar: String,
    icon: &'static str,
    /// Extracted app/game icon; wins over the built-in one.
    image: Option<String>,
    color: Option<&'static str>,
    /// Draw `image` as a full-bleed tile (game cover art).
    tile: bool,
    action: ActionSpec,
    /// Controls a long-press opens (app keys); empty for everything else.
    panel: Vec<PanelKey>,
}

fn key(id: &str, label: &str, ar: &str, icon: &'static str, action: ActionSpec) -> Key {
    Key {
        id: id.to_owned(),
        label: label.to_owned(),
        ar: ar.to_owned(),
        icon,
        image: None,
        color: None,
        tile: false,
        action,
        panel: Vec::new(),
    }
}

fn media(id: &str, label: &str, ar: &str, icon: &'static str, k: &str) -> Key {
    key(id, label, ar, icon, ActionSpec::new("media.key").with("key", k))
}

fn hotkey(id: &str, label: &str, ar: &str, icon: &'static str, keys: &str) -> Key {
    key(id, label, ar, icon, ActionSpec::new("keys.hotkey").with("keys", keys))
}

fn app_key(d: &Discovery, mode: &str, app_id: &str) -> Option<Key> {
    let f = d.has(app_id)?;
    let mut action = ActionSpec::new("app.open").with("target", f.target.as_str());
    if let Some(p) = f.app.process {
        action = action.with("process", p);
    }
    Some(Key {
        id: format!("{mode}-{app_id}"),
        label: f.app.label.to_owned(),
        ar: f.app.ar.to_owned(),
        icon: f.app.icon,
        image: f.icon.clone(),
        color: Some(f.app.color),
        tile: false,
        panel: f.app.process.map(panel_keys).unwrap_or_default(),
        action,
    })
}

fn apps_in(d: &Discovery, mode: &str, slot: Slot) -> Vec<Key> {
    KNOWN_APPS.iter().filter(|a| a.slots.contains(&slot)).filter_map(|a| app_key(d, mode, a.id)).collect()
}

fn mic(mode: &str) -> Key {
    key(&format!("{mode}-mic"), "Mic", "الميكروفون", "mic", ActionSpec::new("audio.mute").with("device", "mic"))
}

fn speakers(mode: &str) -> Key {
    key(
        &format!("{mode}-speakers"),
        "Speakers",
        "السماعات",
        "spk",
        ActionSpec::new("audio.mute").with("device", "speakers"),
    )
}

fn panel_id(key_id: &str) -> String {
    format!("{key_id}-panel")
}

/// Lays keys out row by row, adding pages as needed.
fn mode(id: &str, name: &str, ar: &str, accent: &str, keys: Vec<Key>) -> Mode {
    let grid = Grid::default();
    let per_page = usize::from(grid.cols) * usize::from(grid.rows);
    let mut pages: Vec<Page> = keys
        .chunks(per_page)
        .enumerate()
        .map(|(n, chunk)| Page {
            id: format!("{id}-{}", n + 1),
            buttons: chunk
                .iter()
                .enumerate()
                .map(|(i, k)| Button {
                    id: k.id.clone(),
                    col: (i % usize::from(grid.cols)) as u8,
                    row: (i / usize::from(grid.cols)) as u8,
                    label: k.label.clone(),
                    i18n: I18n { ar: Some(k.ar.clone()) },
                    icon: match &k.image {
                        Some(src) => Icon::Image { src: src.clone() },
                        None => Icon::Builtin { name: k.icon.to_owned() },
                    },
                    color: k.color.map(str::to_owned),
                    tile: k.tile,
                    panel: (!k.panel.is_empty()).then(|| panel_id(&k.id)),
                    action: k.action.clone(),
                })
                .collect(),
        })
        .collect();
    // One folder per app panel, laid out like a page (extra keys beyond one page are dropped).
    let folders = keys
        .iter()
        .filter(|k| !k.panel.is_empty())
        .map(|k| Page {
            id: panel_id(&k.id),
            buttons: k
                .panel
                .iter()
                .take(per_page)
                .enumerate()
                .map(|(i, p)| Button {
                    id: format!("{}-{}", panel_id(&k.id), i + 1),
                    col: (i % usize::from(grid.cols)) as u8,
                    row: (i / usize::from(grid.cols)) as u8,
                    label: p.label.to_owned(),
                    i18n: I18n { ar: Some(p.ar.to_owned()) },
                    icon: Icon::Builtin { name: p.icon.to_owned() },
                    color: k.color.map(str::to_owned),
                    tile: false,
                    panel: None,
                    action: p.action.clone(),
                })
                .collect(),
        })
        .collect();
    if pages.is_empty() {
        pages.push(Page { id: format!("{id}-1"), buttons: vec![] });
    }
    Mode {
        id: id.to_owned(),
        name: name.to_owned(),
        i18n: I18n { ar: Some(ar.to_owned()) },
        accent: accent.to_owned(),
        grid,
        pages,
        folders,
        auto: None,
    }
}

fn auto(trigger: Trigger, games: bool, apps: &[&str]) -> Option<AutoSwitch> {
    Some(AutoSwitch { enabled: true, apps: apps.iter().map(|a| (*a).to_owned()).collect(), games, trigger })
}

/// The first-run deck: Desktop, Stream, Dev, Gaming and Media modes, filled with what was found.
pub fn default_config(d: &Discovery) -> Config {
    let m = "desktop";
    let mut desktop = vec![
        media(&format!("{m}-play"), "Play / Pause", "تشغيل", "play", "playPause"),
        media(&format!("{m}-prev"), "Previous", "السابق", "prev", "previous"),
        media(&format!("{m}-next"), "Next", "التالي", "next", "next"),
        media(&format!("{m}-voldown"), "Volume −", "خفض الصوت", "voldown", "volumeDown"),
        media(&format!("{m}-volup"), "Volume +", "رفع الصوت", "volup", "volumeUp"),
        mic(m),
        speakers(m),
        hotkey(&format!("{m}-shot"), "Screenshot", "لقطة شاشة", "shot", "Win+Shift+S"),
        key(&format!("{m}-lock"), "Lock", "قفل", "lock", ActionSpec::new("system.lock")),
        hotkey(&format!("{m}-desktop"), "Show desktop", "سطح المكتب", "apps", "Win+D"),
    ];
    desktop.extend(apps_in(d, m, Slot::Desktop));

    let m = "stream";
    let mut stream = apps_in(d, m, Slot::Stream);
    stream.extend([
        mic(m),
        speakers(m),
        hotkey(&format!("{m}-replay"), "Save replay", "حفظ الإعادة", "replay", "Alt+F10"),
        hotkey(&format!("{m}-record"), "Record clip", "تسجيل", "rec", "Alt+F9"),
        hotkey(&format!("{m}-gameshot"), "Game screenshot", "لقطة لعبة", "shot", "Alt+F1"),
    ]);
    if d.has("discord").is_some() {
        stream.push(hotkey(&format!("{m}-dmute"), "Discord mute", "كتم ديسكورد", "micoff", "Ctrl+Shift+M"));
        stream.push(hotkey(&format!("{m}-deafen"), "Discord deafen", "صم ديسكورد", "headset", "Ctrl+Shift+D"));
    }

    let m = "dev";
    let mut dev = apps_in(d, m, Slot::Dev);
    dev.extend([
        key(
            &format!("{m}-terminal"),
            "Terminal",
            "الطرفية",
            "terminal",
            ActionSpec::new("app.open").with("target", "wt.exe"),
        ),
        key(
            &format!("{m}-downloads"),
            "Downloads",
            "التنزيلات",
            "folder",
            ActionSpec::new("open.path").with("path", "%USERPROFILE%\\Downloads"),
        ),
        key(
            &format!("{m}-github"),
            "GitHub",
            "GitHub",
            "git",
            ActionSpec::new("open.url").with("url", "https://github.com"),
        ),
        key(
            &format!("{m}-localhost"),
            "localhost:3000",
            "localhost:3000",
            "globe",
            ActionSpec::new("open.url").with("url", "http://localhost:3000"),
        ),
        hotkey(&format!("{m}-taskmgr"), "Task Manager", "مدير المهام", "cpu", "Ctrl+Shift+Escape"),
    ]);

    let m = "gaming";
    // Games, most recently played first: cover art as a full tile when Steam has it, the
    // exe's icon otherwise. "Open app" focuses a running game instead of relaunching it, and
    // shows a Running badge.
    let game = |id: String, name: &str, url: String| {
        let cover = d.game_covers.get(&id).cloned();
        let mut action = ActionSpec::new("app.open").with("target", url);
        if let Some(exe) = d.game_exes.get(&id) {
            action = action.with("process", exe.clone());
        }
        Key {
            id: format!("{m}-{id}"),
            label: name.to_owned(),
            ar: name.to_owned(),
            icon: "pad",
            tile: cover.is_some(),
            panel: Vec::new(),
            image: cover.or_else(|| d.game_icons.get(&id).cloned()),
            color: Some("#B794FF"),
            action,
        }
    };
    let mut gaming: Vec<Key> = d
        .games
        .iter()
        .map(|g| game(format!("steam-{}", g.app_id), &g.name, format!("steam://rungameid/{}", g.app_id)))
        .collect();
    gaming.extend(
        d.epic.iter().map(|g| game(format!("epic-{}", icons::slug(&g.app_name)), &g.name, g.launch_url.clone())),
    );
    gaming.extend(apps_in(d, m, Slot::Gaming));
    gaming.push(mic(m));
    gaming.push(hotkey(&format!("{m}-replay"), "Save replay", "حفظ الإعادة", "replay", "Alt+F10"));
    if d.has("discord").is_some() {
        gaming.push(hotkey(&format!("{m}-dmute"), "Discord mute", "كتم ديسكورد", "micoff", "Ctrl+Shift+M"));
    }
    gaming.push(hotkey(&format!("{m}-gamebar"), "Game Bar", "شريط الألعاب", "apps", "Win+G"));

    let m = "media";
    let mut media_keys = vec![
        media(&format!("{m}-prev"), "Previous", "السابق", "prev", "previous"),
        media(&format!("{m}-play"), "Play / Pause", "تشغيل", "play", "playPause"),
        media(&format!("{m}-next"), "Next", "التالي", "next", "next"),
        media(&format!("{m}-voldown"), "Volume −", "خفض الصوت", "voldown", "volumeDown"),
        media(&format!("{m}-volup"), "Volume +", "رفع الصوت", "volup", "volumeUp"),
        speakers(m),
        media(&format!("{m}-stop"), "Stop", "إيقاف", "stop", "stop"),
        key(
            &format!("{m}-youtube"),
            "YouTube",
            "يوتيوب",
            "film",
            ActionSpec::new("open.url").with("url", "https://youtube.com"),
        ),
    ];
    media_keys.extend(apps_in(d, m, Slot::Media));

    let mut stream = mode("stream", "Stream", "البث", "#FF6B81", stream);
    stream.auto = auto(Trigger::Running, false, &["obs64.exe", "obs32.exe"]);
    let mut dev = mode("dev", "Dev", "التطوير", "#7AA2FF", dev);
    dev.auto = auto(
        Trigger::Focus,
        false,
        &["Code.exe", "Cursor.exe", "devenv.exe", "idea64.exe", "pycharm64.exe", "studio64.exe", "WindowsTerminal.exe"],
    );
    let mut gaming = mode("gaming", "Gaming", "الألعاب", "#B794FF", gaming);
    gaming.auto = auto(Trigger::Running, true, &[]);
    let mut media = mode("media", "Media", "الوسائط", "#FFB547", media_keys);
    media.auto = auto(Trigger::Focus, false, &["Spotify.exe", "Resolve.exe"]);

    Config {
        version: sdm_core::config::CONFIG_VERSION,
        settings: Settings { home_mode: Some("desktop".into()), ..Settings::default() },
        active_mode: "desktop".into(),
        modes: vec![mode("desktop", "Desktop", "سطح المكتب", "#5EF2B5", desktop), stream, dev, gaming, media],
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn empty_machine_still_gets_a_valid_deck() {
        let cfg = default_config(&Discovery::default());
        cfg.validate().unwrap();
        assert_eq!(cfg.modes.len(), 5);
        assert!(cfg.mode("desktop").unwrap().pages[0].buttons.len() >= 10);
    }

    #[test]
    fn app_keys_get_a_long_press_panel() {
        let discord = KNOWN_APPS.iter().find(|a| a.id == "discord").unwrap();
        let d = Discovery {
            apps: vec![FoundApp { app: discord, target: "%APPDATA%\\x\\Discord.lnk".into(), icon: None }],
            ..Discovery::default()
        };
        let cfg = default_config(&d);
        cfg.validate().unwrap();
        let desktop = cfg.mode("desktop").unwrap();
        let key = desktop.all_pages().flat_map(|p| &p.buttons).find(|b| b.id == "desktop-discord").unwrap();
        // A tap still opens Discord; a long-press opens its panel.
        assert_eq!(key.action.kind, "app.open");
        let panel = desktop.folders.iter().find(|f| Some(&f.id) == key.panel.as_ref()).unwrap();
        assert_eq!(panel.buttons[0].label, "Push to talk");
        assert_eq!(panel.buttons[0].action.kind, "keys.hold");
        // Keys without an app have no panel.
        assert!(desktop.pages[0].buttons.iter().filter(|b| b.action.kind != "app.open").all(|b| b.panel.is_none()));
    }

    #[test]
    fn found_apps_and_games_are_added_and_overflow_to_new_pages() {
        let discord = KNOWN_APPS.iter().find(|a| a.id == "discord").unwrap();
        let mut d = Discovery {
            apps: vec![FoundApp { app: discord, target: "%APPDATA%\\x\\Discord.lnk".into(), icon: None }],
            games: vec![],
            epic: vec![],
            game_icons: Default::default(),
            game_covers: Default::default(),
            game_exes: Default::default(),
        };
        for i in 0..20 {
            d.games.push(SteamGame {
                app_id: 1000 + i,
                name: format!("Game {i}"),
                install_dir: None,
                cover: None,
                last_played: 0,
            });
        }
        d.game_icons.insert("steam-1000".into(), "user-icons/steam-1000-00000000.png".into());
        d.game_covers.insert("steam-1001".into(), "user-icons/steam-1001-cover-00000000.jpg".into());
        d.game_exes.insert("steam-1001".into(), "Game1.exe".into());
        let cfg = default_config(&d);
        cfg.validate().unwrap();
        let gaming = cfg.mode("gaming").unwrap();
        assert!(gaming.pages.len() >= 2, "20 games overflow onto a second page");
        let text = cfg.to_json_pretty();
        assert!(text.contains("steam://rungameid/1000"));
        assert!(text.contains("Discord.exe"));
        assert!(text.contains("Ctrl+Shift+M"), "Discord found: mute hotkey added");
        assert!(text.contains("user-icons/steam-1000-00000000.png"), "extracted game icon used");
        let g1 = gaming.pages.iter().flat_map(|p| &p.buttons).find(|b| b.id == "gaming-steam-1001").unwrap();
        assert!(g1.tile, "cover art shown as a tile");
        assert_eq!(g1.action.params.get("process").and_then(|v| v.as_str()), Some("Game1.exe"));
    }

    #[test]
    fn env_vars_expand_and_unknown_ones_stay() {
        std::env::set_var("SDM_TEST_DIR", "C:\\X");
        assert_eq!(expand_env("%SDM_TEST_DIR%\\a.lnk"), "C:\\X\\a.lnk");
        assert_eq!(expand_env("%NOPE_NOT_SET%\\b"), "%NOPE_NOT_SET%\\b");
        assert_eq!(expand_env("100% sure"), "100% sure");
    }

    #[test]
    fn paths_become_portable() {
        std::env::set_var("APPDATA", "C:\\Users\\someone\\AppData\\Roaming");
        let p = portable(Path::new("C:\\Users\\someone\\AppData\\Roaming\\Microsoft\\Discord.lnk"));
        assert_eq!(p, "%APPDATA%\\Microsoft\\Discord.lnk");
    }
}
