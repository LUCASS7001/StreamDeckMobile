//! OBS Studio control for Stream Deck Mobile over obs-websocket v5.

mod actions;
mod client;

pub use actions::register;
pub use client::{auth_string, Endpoint, Link, Obs, ObsError, Output, State};
