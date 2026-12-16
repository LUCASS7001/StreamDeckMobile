//! The layout file. It is plain JSON on purpose so people can read, diff and share it.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Bumped when the file format changes in a way older builds cannot read.
pub const CONFIG_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default = "config_version")]
    pub version: u32,
    #[serde(default)]
    pub settings: Settings,
    pub active_mode: String,
    pub modes: Vec<Mode>,
}

fn config_version() -> u32 {
    CONFIG_VERSION
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// UI language on the phone. `auto` follows the phone's own language.
    pub language: Language,
    /// Vibrate on press / release / result.
    pub haptics: bool,
    /// Play a subtle mechanical click on press.
    pub click_sound: bool,
    /// HTTPS port on the Tailscale interface.
    pub port: u16,
    /// Switch modes by itself when a mode's apps are focused or running.
    pub smart_switch: bool,
    /// Mode to return to when no smart-switch rule matches any more. `None`: stay put.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_mode: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::Auto,
            haptics: true,
            click_sound: false,
            port: 443,
            smart_switch: true,
            home_mode: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Auto,
    En,
    Ar,
}

/// Translations for a piece of text. English lives in the main field.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct I18n {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ar: Option<String>,
}

impl I18n {
    pub fn is_empty(&self) -> bool {
        self.ar.is_none()
    }

    pub fn resolve<'a>(&'a self, english: &'a str, lang: Language) -> &'a str {
        match (lang, &self.ar) {
            (Language::Ar, Some(ar)) => ar,
            _ => english,
        }
    }
}

/// A whole deck for one activity (Desktop, Stream, Dev, Gaming, Media, or custom).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mode {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "I18n::is_empty")]
    pub i18n: I18n,
    /// Accent / glow colour for this mode, as `#RRGGBB`.
    pub accent: String,
    #[serde(default)]
    pub grid: Grid,
    pub pages: Vec<Page>,
    /// Pages that are not in the swipe strip: opened by a `deck.folder` key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Page>,
    /// When to switch to this mode automatically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<AutoSwitch>,
}

/// Smart-switch rule for one mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoSwitch {
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Executable names, e.g. `obs64.exe`. Matched case-insensitively.
    #[serde(default)]
    pub apps: Vec<String>,
    /// Also match any game from a detected game library (Steam, Epic, ...).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub games: bool,
    /// `focus`: while one of the apps is the window in front. `running`: while it runs at all.
    #[serde(default)]
    pub trigger: Trigger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trigger {
    #[default]
    Focus,
    Running,
}

fn yes() -> bool {
    true
}

impl Mode {
    /// Swipe pages followed by folders.
    pub fn all_pages(&self) -> impl Iterator<Item = &Page> {
        self.pages.iter().chain(self.folders.iter())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grid {
    pub cols: u8,
    pub rows: u8,
}

impl Default for Grid {
    fn default() -> Self {
        Self { cols: 5, rows: 3 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub id: String,
    #[serde(default)]
    pub buttons: Vec<Button>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Button {
    pub id: String,
    pub col: u8,
    pub row: u8,
    pub label: String,
    #[serde(default, skip_serializing_if = "I18n::is_empty")]
    pub i18n: I18n,
    #[serde(default)]
    pub icon: Icon,
    /// Key colour as `#RRGGBB`. Falls back to the mode accent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Draw the image icon as a full-bleed tile (game cover art) instead of a small logo.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tile: bool,
    /// Folder of this mode that a long-press opens: the app's panel. A tap still runs `action`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    pub action: ActionSpec,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Icon {
    #[default]
    None,
    /// One of the built-in SVG icons shipped with the phone UI.
    Builtin {
        name: String,
    },
    Emoji {
        value: String,
    },
    /// An image served by the PC (extracted .exe icon or a custom file).
    Image {
        src: String,
    },
}

/// An action is a type name plus free-form parameters, so plugins can add new types
/// without touching this crate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionSpec {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(flatten)]
    pub params: Map<String, Value>,
}

impl ActionSpec {
    pub fn new(kind: impl Into<String>) -> Self {
        Self { kind: kind.into(), params: Map::new() }
    }

    #[must_use]
    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.params.insert(key.to_owned(), value.into());
        self
    }

    pub fn str_param(&self, key: &str) -> Option<&str> {
        self.params.get(key).and_then(Value::as_str)
    }

    /// The folder a `deck.folder` key opens (handled on the phone, never sent to the PC).
    pub fn folder_target(&self) -> Option<&str> {
        (self.kind == FOLDER_ACTION).then(|| self.str_param("folder")).flatten()
    }
}

/// Opens a folder on the phone.
pub const FOLDER_ACTION: &str = "deck.folder";
/// Switches the deck to another mode.
pub const MODE_ACTION: &str = "deck.mode";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("the config file is not valid JSON: {0}")]
    Parse(String),
    #[error("this config was made by a newer version (format {found}, this build reads up to {supported})")]
    TooNew { found: u32, supported: u32 },
    #[error("the config has no modes")]
    NoModes,
    #[error("activeMode \"{0}\" does not match any mode id")]
    UnknownActiveMode(String),
    #[error("duplicate id \"{0}\"")]
    DuplicateId(String),
    #[error("mode \"{mode}\" has an invalid grid {cols}x{rows} (1-12 columns, 1-8 rows)")]
    BadGrid { mode: String, cols: u8, rows: u8 },
    #[error("button \"{button}\" sits at column {col}, row {row}, outside the {cols}x{rows} grid")]
    OutOfGrid { button: String, col: u8, row: u8, cols: u8, rows: u8 },
    #[error("buttons \"{a}\" and \"{b}\" share the same cell")]
    Overlap { a: String, b: String },
    #[error("\"{0}\" is not a #RRGGBB colour")]
    BadColor(String),
    #[error("button \"{button}\" opens folder \"{folder}\", which does not exist in its mode")]
    MissingFolder { button: String, folder: String },
    #[error("button \"{button}\" switches to mode \"{mode}\", which does not exist")]
    MissingMode { button: String, mode: String },
    #[error("homeMode \"{0}\" does not match any mode id")]
    UnknownHomeMode(String),
}

impl Config {
    pub fn from_json(text: &str) -> Result<Self, ConfigError> {
        let cfg: Config = serde_json::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
        if cfg.version > CONFIG_VERSION {
            return Err(ConfigError::TooNew { found: cfg.version, supported: CONFIG_VERSION });
        }
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn to_json_pretty(&self) -> String {
        // Serialising plain data into a String cannot fail.
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn mode(&self, id: &str) -> Option<&Mode> {
        self.modes.iter().find(|m| m.id == id)
    }

    pub fn find_button(&self, id: &str) -> Option<&Button> {
        self.buttons().find(|b| b.id == id)
    }

    /// Every key in every mode, page and folder.
    pub fn buttons(&self) -> impl Iterator<Item = &Button> {
        self.modes.iter().flat_map(Mode::all_pages).flat_map(|p| p.buttons.iter())
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.modes.is_empty() {
            return Err(ConfigError::NoModes);
        }
        if self.mode(&self.active_mode).is_none() {
            return Err(ConfigError::UnknownActiveMode(self.active_mode.clone()));
        }
        if let Some(home) = &self.settings.home_mode {
            if self.mode(home).is_none() {
                return Err(ConfigError::UnknownHomeMode(home.clone()));
            }
        }
        let mut ids = HashSet::new();
        let mut unique = |id: &str| {
            if ids.insert(id.to_owned()) {
                Ok(())
            } else {
                Err(ConfigError::DuplicateId(id.to_owned()))
            }
        };
        for mode in &self.modes {
            unique(&mode.id)?;
            check_color(&mode.accent)?;
            let Grid { cols, rows } = mode.grid;
            if !(1..=12).contains(&cols) || !(1..=8).contains(&rows) {
                return Err(ConfigError::BadGrid { mode: mode.id.clone(), cols, rows });
            }
            for page in mode.all_pages() {
                unique(&page.id)?;
                let mut cells: Vec<(u8, u8, &str)> = Vec::with_capacity(page.buttons.len());
                for b in &page.buttons {
                    unique(&b.id)?;
                    if let Some(c) = &b.color {
                        check_color(c)?;
                    }
                    for folder in b.action.folder_target().into_iter().chain(b.panel.as_deref()) {
                        if !mode.folders.iter().any(|f| f.id == folder) {
                            return Err(ConfigError::MissingFolder { button: b.id.clone(), folder: folder.to_owned() });
                        }
                    }
                    if b.action.kind == MODE_ACTION {
                        let target = b.action.str_param("mode").unwrap_or_default();
                        if self.mode(target).is_none() {
                            return Err(ConfigError::MissingMode { button: b.id.clone(), mode: target.to_owned() });
                        }
                    }
                    if b.col >= cols || b.row >= rows {
                        return Err(ConfigError::OutOfGrid {
                            button: b.id.clone(),
                            col: b.col,
                            row: b.row,
                            cols,
                            rows,
                        });
                    }
                    if let Some((_, _, other)) = cells.iter().find(|(c, r, _)| *c == b.col && *r == b.row) {
                        return Err(ConfigError::Overlap { a: (*other).to_owned(), b: b.id.clone() });
                    }
                    cells.push((b.col, b.row, &b.id));
                }
            }
        }
        Ok(())
    }
}

fn check_color(c: &str) -> Result<(), ConfigError> {
    let ok = c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit());
    if ok {
        Ok(())
    } else {
        Err(ConfigError::BadColor(c.to_owned()))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn sample() -> Config {
        Config {
            version: CONFIG_VERSION,
            settings: Settings::default(),
            active_mode: "desktop".into(),
            modes: vec![Mode {
                id: "desktop".into(),
                name: "Desktop".into(),
                i18n: I18n { ar: Some("سطح المكتب".into()) },
                accent: "#5EF2B5".into(),
                grid: Grid::default(),
                folders: Vec::new(),
                auto: None,
                pages: vec![Page {
                    id: "desktop-1".into(),
                    buttons: vec![Button {
                        id: "play".into(),
                        col: 0,
                        row: 0,
                        label: "Play / Pause".into(),
                        i18n: I18n::default(),
                        icon: Icon::Builtin { name: "play".into() },
                        color: None,
                        tile: false,
                        panel: None,
                        action: ActionSpec::new("media.key").with("key", "playPause"),
                    }],
                }],
            }],
        }
    }

    #[test]
    fn round_trips_through_json() {
        let cfg = sample();
        let text = cfg.to_json_pretty();
        assert!(text.contains("\"type\": \"media.key\""), "action params are flattened");
        assert_eq!(Config::from_json(&text).unwrap(), cfg);
    }

    #[test]
    fn rejects_unknown_active_mode() {
        let mut cfg = sample();
        cfg.active_mode = "nope".into();
        assert_eq!(cfg.validate(), Err(ConfigError::UnknownActiveMode("nope".into())));
    }

    #[test]
    fn rejects_overlap_and_out_of_grid() {
        let mut cfg = sample();
        let mut b = cfg.modes[0].pages[0].buttons[0].clone();
        b.id = "other".into();
        cfg.modes[0].pages[0].buttons.push(b.clone());
        assert!(matches!(cfg.validate(), Err(ConfigError::Overlap { .. })));
        let last = cfg.modes[0].pages[0].buttons.len() - 1;
        cfg.modes[0].pages[0].buttons[last].col = 9;
        assert!(matches!(cfg.validate(), Err(ConfigError::OutOfGrid { .. })));
    }

    #[test]
    fn rejects_duplicate_ids_and_bad_colours() {
        let mut cfg = sample();
        cfg.modes[0].pages[0].id = "play".into();
        assert_eq!(cfg.validate(), Err(ConfigError::DuplicateId("play".into())));
        let mut cfg = sample();
        cfg.modes[0].accent = "green".into();
        assert_eq!(cfg.validate(), Err(ConfigError::BadColor("green".into())));
    }

    #[test]
    fn refuses_newer_format() {
        let mut cfg = sample();
        cfg.version = CONFIG_VERSION + 1;
        let err = Config::from_json(&serde_json::to_string(&cfg).unwrap()).unwrap_err();
        assert!(matches!(err, ConfigError::TooNew { .. }));
    }

    #[test]
    fn a_panel_must_be_a_folder_of_its_mode() {
        let mut cfg = sample();
        cfg.modes[0].pages[0].buttons[0].panel = Some("discord-panel".into());
        assert!(matches!(cfg.validate(), Err(ConfigError::MissingFolder { .. })));
        cfg.modes[0].folders.push(Page { id: "discord-panel".into(), buttons: Vec::new() });
        assert_eq!(cfg.validate(), Ok(()));
    }

    #[test]
    fn folder_and_mode_keys_must_point_somewhere() {
        let mut cfg = sample();
        cfg.modes[0].pages[0].buttons[0].action = ActionSpec::new(FOLDER_ACTION).with("folder", "apps");
        assert!(matches!(cfg.validate(), Err(ConfigError::MissingFolder { .. })));
        cfg.modes[0].folders.push(Page { id: "apps".into(), buttons: Vec::new() });
        assert_eq!(cfg.validate(), Ok(()));
        cfg.modes[0].pages[0].buttons[0].action = ActionSpec::new(MODE_ACTION).with("mode", "nope");
        assert!(matches!(cfg.validate(), Err(ConfigError::MissingMode { .. })));
        cfg.modes[0].pages[0].buttons[0].action = ActionSpec::new(MODE_ACTION).with("mode", "desktop");
        assert_eq!(cfg.validate(), Ok(()));
    }

    #[test]
    fn old_files_without_new_fields_still_load() {
        let text = r##"{"activeMode":"m","modes":[{"id":"m","name":"M","accent":"#000000","pages":[]}]}"##;
        let cfg = Config::from_json(text).unwrap();
        assert!(cfg.settings.smart_switch);
        assert!(cfg.modes[0].folders.is_empty() && cfg.modes[0].auto.is_none());
    }

    #[test]
    fn i18n_falls_back_to_english() {
        let t = I18n::default();
        assert_eq!(t.resolve("Mic", Language::Ar), "Mic");
        let t = I18n { ar: Some("الميكروفون".into()) };
        assert_eq!(t.resolve("Mic", Language::Ar), "الميكروفون");
        assert_eq!(t.resolve("Mic", Language::En), "Mic");
    }
}
