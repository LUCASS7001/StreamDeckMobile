//! Platform-neutral keys and hotkey parsing ("Ctrl+Shift+M", "Win+Shift+S", "Alt+F10").

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Ctrl,
    Shift,
    Alt,
    Win,
    /// A printable character key, stored upper-case for letters.
    Char(char),
    F(u8),
    Enter,
    Escape,
    Tab,
    Space,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    PrintScreen,
    MediaPlayPause,
    MediaNext,
    MediaPrevious,
    MediaStop,
    VolumeUp,
    VolumeDown,
    VolumeMute,
}

impl Key {
    pub fn is_modifier(self) -> bool {
        matches!(self, Key::Ctrl | Key::Shift | Key::Alt | Key::Win)
    }

    pub fn parse(token: &str) -> Option<Key> {
        let t = token.trim().to_ascii_lowercase();
        let k = match t.as_str() {
            "ctrl" | "control" | "ctl" => Key::Ctrl,
            "shift" => Key::Shift,
            "alt" | "option" => Key::Alt,
            "win" | "windows" | "super" | "meta" | "cmd" => Key::Win,
            "enter" | "return" => Key::Enter,
            "esc" | "escape" => Key::Escape,
            "tab" => Key::Tab,
            "space" => Key::Space,
            "backspace" => Key::Backspace,
            "del" | "delete" => Key::Delete,
            "ins" | "insert" => Key::Insert,
            "home" => Key::Home,
            "end" => Key::End,
            "pgup" | "pageup" => Key::PageUp,
            "pgdn" | "pagedown" => Key::PageDown,
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "prtsc" | "printscreen" | "print" => Key::PrintScreen,
            "playpause" | "mediaplaypause" => Key::MediaPlayPause,
            "next" | "medianext" => Key::MediaNext,
            "previous" | "prev" | "mediaprevious" => Key::MediaPrevious,
            "stop" | "mediastop" => Key::MediaStop,
            "volumeup" => Key::VolumeUp,
            "volumedown" => Key::VolumeDown,
            "volumemute" | "mute" => Key::VolumeMute,
            "plus" => Key::Char('+'),
            _ => {
                if let Some(n) = t.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
                    if (1..=24).contains(&n) {
                        return Some(Key::F(n));
                    }
                    return None;
                }
                let mut chars = t.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) if !c.is_whitespace() => Key::Char(c.to_ascii_uppercase()),
                    _ => return None,
                }
            }
        };
        Some(k)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Key::Char(c) => write!(f, "{c}"),
            Key::F(n) => write!(f, "F{n}"),
            other => write!(f, "{other:?}"),
        }
    }
}

/// Modifiers held while the main keys are tapped in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    pub modifiers: Vec<Key>,
    pub keys: Vec<Key>,
}

impl Chord {
    pub fn single(key: Key) -> Self {
        Self { modifiers: vec![], keys: vec![key] }
    }

    /// Parses "Ctrl+Shift+M". A lone "+" is written "Plus".
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut modifiers = Vec::new();
        let mut keys = Vec::new();
        for token in text.split('+') {
            if token.trim().is_empty() {
                return Err(format!("\"{text}\" has an empty key (write + as Plus)"));
            }
            let key = Key::parse(token).ok_or_else(|| format!("unknown key \"{}\"", token.trim()))?;
            if key.is_modifier() {
                if !modifiers.contains(&key) {
                    modifiers.push(key);
                }
            } else {
                keys.push(key);
            }
        }
        if keys.is_empty() {
            // "Win" alone, or "Ctrl+Shift" as a modifier tap, is still a valid chord.
            match modifiers.pop() {
                Some(last) => keys.push(last),
                None => return Err("no keys given".into()),
            }
        }
        Ok(Self { modifiers, keys })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_hotkeys() {
        let c = Chord::parse("Ctrl+Shift+M").unwrap();
        assert_eq!(c.modifiers, vec![Key::Ctrl, Key::Shift]);
        assert_eq!(c.keys, vec![Key::Char('M')]);
        let c = Chord::parse("win + shift + s").unwrap();
        assert_eq!(c.modifiers, vec![Key::Win, Key::Shift]);
        assert_eq!(c.keys, vec![Key::Char('S')]);
        let c = Chord::parse("Alt+F10").unwrap();
        assert_eq!(c.keys, vec![Key::F(10)]);
        let c = Chord::parse("Win").unwrap();
        assert_eq!(c, Chord::single(Key::Win));
        let c = Chord::parse("Ctrl+Plus").unwrap();
        assert_eq!(c.keys, vec![Key::Char('+')]);
    }

    #[test]
    fn rejects_garbage() {
        assert!(Chord::parse("").is_err());
        assert!(Chord::parse("Ctrl++").is_err());
        assert!(Chord::parse("Ctrl+Banana").is_err());
        assert!(Chord::parse("F25").is_err());
    }
}
