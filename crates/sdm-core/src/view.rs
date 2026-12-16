//! What the phone actually renders: labels resolved to one language, toggle states filled
//! in, nothing the phone does not need (action parameters stay on the PC).

use serde::{Deserialize, Serialize};

use crate::config::{Config, Grid, Icon, Language, Settings};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckView {
    pub lang: Language,
    pub haptics: bool,
    pub click_sound: bool,
    pub active_mode: String,
    pub modes: Vec<ModeView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeView {
    pub id: String,
    pub name: String,
    pub accent: String,
    pub grid: Grid,
    pub pages: Vec<PageView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<PageView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageView {
    pub id: String,
    pub buttons: Vec<ButtonView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ButtonView {
    pub id: String,
    pub col: u8,
    pub row: u8,
    pub label: String,
    pub icon: Icon,
    pub color: String,
    /// `Some` for toggle keys: the live on/off state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// Folder keys open this folder on the phone instead of calling the PC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Folder a long-press opens (the app's panel). A tap still presses the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    /// Full-bleed picture tile (game covers).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tile: bool,
    /// Hold keys send `hold` down/up instead of `press` (push-to-talk).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hold: bool,
    /// The key shows a live sound meter, fed by `meters` messages.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub meter: bool,
    /// Live information drawn on the key (stream timer, CPU, branch name, album art...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<Live>,
}

/// Live information for one key. Every field is optional; the phone draws what is there.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    /// Main value, e.g. "42%", "01:12:09", "main".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Second line, e.g. "3 changed", "6 Mb/s", an artist name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    /// Small pill in the corner, e.g. "LIVE", "REC", "Running".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
    /// 0..=1, drawn as a bar along the bottom of the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<f32>,
    /// Picture that fills the key (album art, scene thumbnail) as a URL or `data:` URI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Highlight the key (current scene, running game).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    /// Neutral information.
    Info,
    /// Healthy / success (mint).
    Ok,
    /// Attention (amber).
    Warn,
    /// Failure (red).
    Bad,
    /// On air: red with a pulse.
    Live,
}

impl Live {
    pub fn text(text: impl Into<String>) -> Self {
        Self { text: Some(text.into()), ..Self::default() }
    }
}

/// Pick the language for one phone: the PC setting wins unless it is `auto`.
pub fn pick_language(settings: &Settings, phone_lang: Option<&str>) -> Language {
    match settings.language {
        Language::Auto => match phone_lang {
            Some(l) if l.to_ascii_lowercase().starts_with("ar") => Language::Ar,
            _ => Language::En,
        },
        other => other,
    }
}

impl DeckView {
    /// `toggle_state` returns the live state for toggle actions (None for plain keys).
    pub fn build(
        cfg: &Config,
        phone_lang: Option<&str>,
        toggle_state: impl Fn(&crate::config::ActionSpec) -> Option<bool>,
    ) -> Self {
        let lang = pick_language(&cfg.settings, phone_lang);
        let modes = cfg
            .modes
            .iter()
            .map(|m| {
                let page = |p: &crate::config::Page| PageView {
                    id: p.id.clone(),
                    buttons: p
                        .buttons
                        .iter()
                        .map(|b| ButtonView {
                            id: b.id.clone(),
                            col: b.col,
                            row: b.row,
                            label: b.i18n.resolve(&b.label, lang).to_owned(),
                            icon: b.icon.clone(),
                            color: b.color.clone().unwrap_or_else(|| m.accent.clone()),
                            on: toggle_state(&b.action),
                            folder: b.action.folder_target().map(str::to_owned),
                            panel: b.panel.clone(),
                            tile: b.tile && matches!(b.icon, Icon::Image { .. }),
                            hold: false,
                            meter: false,
                            live: None,
                        })
                        .collect(),
                };
                ModeView {
                    id: m.id.clone(),
                    name: m.i18n.resolve(&m.name, lang).to_owned(),
                    accent: m.accent.clone(),
                    grid: m.grid,
                    pages: m.pages.iter().map(page).collect(),
                    folders: m.folders.iter().map(page).collect(),
                }
            })
            .collect();
        Self {
            lang,
            haptics: cfg.settings.haptics,
            click_sound: cfg.settings.click_sound,
            active_mode: cfg.active_mode.clone(),
            modes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_language_follows_phone() {
        let s = Settings::default();
        assert_eq!(pick_language(&s, Some("ar-SA")), Language::Ar);
        assert_eq!(pick_language(&s, Some("en-US")), Language::En);
        assert_eq!(pick_language(&s, None), Language::En);
        let s = Settings { language: Language::Ar, ..Settings::default() };
        assert_eq!(pick_language(&s, Some("en-US")), Language::Ar);
    }
}
