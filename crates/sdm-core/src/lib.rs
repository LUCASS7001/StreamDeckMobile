//! Core types shared by every part of Stream Deck Mobile.
//!
//! * [`config`]: the human-readable, shareable layout file (modes → pages → buttons).
//! * [`protocol`]: the versioned WebSocket messages between the PC and the phone.
//! * [`view`]: the resolved, phone-ready projection of a config.

pub mod config;
pub mod protocol;
pub mod view;

pub use config::{
    ActionSpec, AutoSwitch, Button, Config, ConfigError, Grid, I18n, Icon, Language, Mode, Page, Settings, Trigger,
    FOLDER_ACTION, MODE_ACTION,
};
pub use protocol::{ClientMsg, PairingState, ServerMsg, PROTOCOL_VERSION};
pub use view::{ButtonView, DeckView, Live, ModeView, PageView, Tone};
