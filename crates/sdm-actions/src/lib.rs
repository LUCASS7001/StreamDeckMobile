//! The action engine.
//!
//! An action type is anything that implements [`Action`]. Built-in types are registered by
//! [`Registry::with_builtins`]; a plugin adds its own with [`Registry::register`]. Actions
//! never touch the OS directly: they go through a [`Platform`], so the whole engine can be
//! tested with a recording fake and ported to other systems by adding one implementation.

mod builtin;
pub mod keys;
pub mod platform;

use std::collections::BTreeMap;
use std::sync::Arc;

use sdm_core::{ActionSpec, Live};
use serde::Serialize;
use serde_json::{Map, Value};

pub use keys::{Chord, Key};
pub use platform::{AppVolume, AudioDevice, CommandSpec, Platform, Proc, VolumeChange};

/// Parameters of one action, exactly as written in the config file.
pub type Params = Map<String, Value>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActionError {
    #[error("unknown action type \"{0}\"")]
    UnknownType(String),
    #[error("{0}")]
    BadParams(String),
    #[error("{0} is not running")]
    NotRunning(String),
    #[error("not supported on this system")]
    Unsupported,
    #[error("{0}")]
    Os(String),
}

impl ActionError {
    pub fn missing(param: &str) -> Self {
        Self::BadParams(format!("missing \"{param}\""))
    }
}

/// Describes an action type for the PC editor's action picker.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionMeta {
    pub kind: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub params: Vec<ParamMeta>,
    /// True when the key shows a live on/off state.
    pub toggle: bool,
    /// How often (ms) the key's live info is refreshed while it is on screen; 0 = never.
    pub live_ms: u32,
    /// The key acts while held (push-to-talk) instead of on tap.
    pub hold: bool,
    /// The key shows a live sound meter (see [`Action::meter`]).
    pub meter: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamMeta {
    pub key: &'static str,
    pub label: &'static str,
    /// "text", "keys", "path", "url", "choice:a|b|c", "bool", "actions".
    pub kind: &'static str,
    pub required: bool,
}

/// What a live action can look at while refreshing its key. The process list is read once
/// per refresh round and shared by every key.
pub struct LiveCtx<'a> {
    pub platform: &'a dyn Platform,
    pub procs: &'a [Proc],
    pub foreground: Option<&'a Proc>,
}

impl LiveCtx<'_> {
    /// True when a process with this exe name (case-insensitive, ".exe" optional) runs.
    pub fn is_running(&self, exe: &str) -> bool {
        let want = exe.trim().to_ascii_lowercase();
        let want = if want.ends_with(".exe") { want } else { format!("{want}.exe") };
        self.procs.iter().any(|p| p.exe == want)
    }
}

/// Everything an action may use while it runs.
pub struct Ctx<'a> {
    pub platform: &'a dyn Platform,
    pub registry: &'a Registry,
}

pub trait Action: Send + Sync + 'static {
    fn meta(&self) -> ActionMeta;

    /// Runs the action. Called on a blocking thread, so it may wait (e.g. multi-action delays).
    fn execute(&self, params: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError>;

    /// Live state for toggle keys. `None` means "not a toggle" or "state unknown".
    fn state(&self, _params: &Params, _platform: &dyn Platform) -> Option<bool> {
        None
    }

    /// Live information for the key (only called when `meta().live_ms > 0`).
    fn live(&self, _params: &Params, _ctx: &LiveCtx<'_>) -> Option<Live> {
        None
    }

    /// Sound level (0..=1) for meter keys, read many times a second: return a cached value,
    /// never block. `None` for keys without a meter.
    fn meter(&self, _params: &Params) -> Option<f32> {
        None
    }

    /// Hold keys: called with `true` when the finger goes down and `false` when it lifts.
    fn hold(&self, _params: &Params, _ctx: &Ctx<'_>, _down: bool) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
}

#[derive(Clone)]
pub struct Registry {
    actions: BTreeMap<&'static str, Arc<dyn Action>>,
}

impl Registry {
    pub fn empty() -> Self {
        Self { actions: BTreeMap::new() }
    }

    pub fn with_builtins() -> Self {
        let mut r = Self::empty();
        builtin::register_all(&mut r);
        r
    }

    /// Adds (or replaces) an action type. This is the plugin entry point.
    pub fn register(&mut self, action: impl Action) {
        let kind = action.meta().kind;
        self.actions.insert(kind, Arc::new(action));
    }

    pub fn catalog(&self) -> Vec<ActionMeta> {
        self.actions.values().map(|a| a.meta()).collect()
    }

    pub fn execute(&self, spec: &ActionSpec, platform: &dyn Platform) -> Result<(), ActionError> {
        let action = self.actions.get(spec.kind.as_str()).ok_or_else(|| ActionError::UnknownType(spec.kind.clone()))?;
        let ctx = Ctx { platform, registry: self };
        action.execute(&spec.params, &ctx)
    }

    pub fn state(&self, spec: &ActionSpec, platform: &dyn Platform) -> Option<bool> {
        self.actions.get(spec.kind.as_str())?.state(&spec.params, platform)
    }

    pub fn is_toggle(&self, spec: &ActionSpec) -> bool {
        self.actions.get(spec.kind.as_str()).is_some_and(|a| a.meta().toggle)
    }

    /// Refresh interval for live keys; 0 when the action has no live info.
    pub fn live_ms(&self, spec: &ActionSpec) -> u32 {
        self.actions.get(spec.kind.as_str()).map_or(0, |a| a.meta().live_ms)
    }

    pub fn live(&self, spec: &ActionSpec, ctx: &LiveCtx<'_>) -> Option<Live> {
        self.actions.get(spec.kind.as_str())?.live(&spec.params, ctx)
    }

    pub fn has_meter(&self, spec: &ActionSpec) -> bool {
        self.actions.get(spec.kind.as_str()).is_some_and(|a| a.meta().meter)
    }

    pub fn meter(&self, spec: &ActionSpec) -> Option<f32> {
        self.actions.get(spec.kind.as_str())?.meter(&spec.params)
    }

    pub fn is_hold(&self, spec: &ActionSpec) -> bool {
        self.actions.get(spec.kind.as_str()).is_some_and(|a| a.meta().hold)
    }

    pub fn hold(&self, spec: &ActionSpec, platform: &dyn Platform, down: bool) -> Result<(), ActionError> {
        let action = self.actions.get(spec.kind.as_str()).ok_or_else(|| ActionError::UnknownType(spec.kind.clone()))?;
        action.hold(&spec.params, &Ctx { platform, registry: self }, down)
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::with_builtins()
    }
}

pub fn str_param<'a>(p: &'a Params, key: &str) -> Result<&'a str, ActionError> {
    p.get(key).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).ok_or_else(|| ActionError::missing(key))
}

pub fn opt_str<'a>(p: &'a Params, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Value::as_str).filter(|s| !s.trim().is_empty())
}

#[cfg(test)]
mod tests;
