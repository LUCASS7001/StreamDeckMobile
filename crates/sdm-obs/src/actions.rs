//! Deck actions for OBS. Each key also shows OBS's live state: the scene on air, stream
//! and recording timers, mutes, sources that are shown or hidden.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sdm_actions::{opt_str, str_param, Action, ActionError, ActionMeta, Ctx, LiveCtx, ParamMeta, Params, Registry};
use sdm_core::{Live, Tone};
use serde_json::{json, Value};

use crate::client::{Link, Obs, ObsError};

/// Adds every OBS action to the registry, all sharing one connection.
pub fn register(r: &mut Registry, obs: &Arc<Obs>) {
    r.register(Scene { obs: Arc::clone(obs), thumbs: Mutex::new(HashMap::new()) });
    r.register(Stream(Arc::clone(obs)));
    r.register(Record(Arc::clone(obs)));
    r.register(Replay(Arc::clone(obs)));
    r.register(Studio(Arc::clone(obs)));
    r.register(Transition(Arc::clone(obs)));
    r.register(SourceToggle(Arc::clone(obs)));
    r.register(FilterToggle(Arc::clone(obs)));
    r.register(Mute(Arc::clone(obs)));
    r.register(Volume(Arc::clone(obs)));
}

const fn param(key: &'static str, label: &'static str, kind: &'static str, required: bool) -> ParamMeta {
    ParamMeta { key, label, kind, required }
}

fn err(e: ObsError) -> ActionError {
    ActionError::Os(e.to_string())
}

fn meta(
    kind: &'static str,
    name: &'static str,
    description: &'static str,
    params: Vec<ParamMeta>,
    live_ms: u32,
) -> ActionMeta {
    ActionMeta { kind, name, category: "OBS", description, params, live_ms, ..ActionMeta::default() }
}

/// "toggle" (default), "on" or "off" → the new state, given the current one.
fn want(p: &Params, current: impl FnOnce() -> Result<bool, ActionError>) -> Result<bool, ActionError> {
    match opt_str(p, "set").unwrap_or("toggle") {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => current().map(|c| !c),
    }
}

/// A quiet hint on OBS keys while OBS is not reachable.
fn offline(obs: &Obs) -> Option<Live> {
    let sub = match obs.link() {
        Link::Connected => return None,
        Link::ServerOff => "Turn on OBS WebSocket",
        Link::AuthFailed => "Wrong password",
        Link::NotInstalled => "OBS not found",
        Link::Offline => "OBS closed",
    };
    Some(Live { sub: Some(sub.into()), ..Live::default() })
}

// ── scenes ─────────────────────────────────────────────────────────────────────────────

struct Scene {
    obs: Arc<Obs>,
    /// Scene name → (taken at, data URL). Thumbnails refresh every few seconds at most.
    thumbs: Mutex<HashMap<String, (Instant, String)>>,
}

impl Scene {
    fn thumbnail(&self, scene: &str) -> Option<String> {
        let fresh =
            self.thumbs.lock().ok().and_then(|t| {
                t.get(scene).filter(|(at, _)| at.elapsed() < Duration::from_secs(6)).map(|(_, u)| u.clone())
            });
        if fresh.is_some() {
            return fresh;
        }
        let shot = self
            .obs
            .call(
                "GetSourceScreenshot",
                json!({"sourceName": scene, "imageFormat": "jpg", "imageWidth": 192, "imageCompressionQuality": 55}),
            )
            .ok()?;
        let url = shot.get("imageData")?.as_str()?.to_owned();
        if let Ok(mut t) = self.thumbs.lock() {
            t.insert(scene.to_owned(), (Instant::now(), url.clone()));
        }
        Some(url)
    }
}

impl Action for Scene {
    fn meta(&self) -> ActionMeta {
        meta(
            "obs.scene",
            "Switch scene",
            "Puts a scene on air. In Studio Mode it goes to the preview first. Can show a live thumbnail.",
            vec![
                param("scene", "Scene name", "text", true),
                param("thumbnail", "Show a live picture of the scene", "bool", false),
            ],
            1000,
        )
    }

    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        let scene = str_param(p, "scene")?;
        let request = if self.obs.state().studio { "SetCurrentPreviewScene" } else { "SetCurrentProgramScene" };
        self.obs.call(request, json!({"sceneName": scene})).map(|_| ()).map_err(err)
    }

    fn live(&self, p: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        if let Some(l) = offline(&self.obs) {
            return Some(l);
        }
        let scene = opt_str(p, "scene")?;
        let st = self.obs.state();
        let on_air = st.program.as_deref() == Some(scene);
        let in_preview = st.studio && st.preview.as_deref() == Some(scene);
        let image =
            p.get("thumbnail").and_then(Value::as_bool).unwrap_or(false).then(|| self.thumbnail(scene)).flatten();
        Some(Live {
            badge: if on_air {
                Some(if st.stream.active { "On air" } else { "Live" }.into())
            } else {
                in_preview.then(|| "Preview".into())
            },
            tone: if on_air {
                Some(if st.stream.active { Tone::Live } else { Tone::Ok })
            } else {
                in_preview.then_some(Tone::Info)
            },
            active: on_air,
            image,
            ..Live::default()
        })
    }
}

// ── stream / record / replay ───────────────────────────────────────────────────────────

struct Stream(Arc<Obs>);

impl Action for Stream {
    fn meta(&self) -> ActionMeta {
        meta(
            "obs.stream",
            "Stream",
            "Starts or stops streaming. Shows the stream time, bitrate and dropped frames.",
            vec![param("set", "Action", "choice:toggle|on|off", false)],
            1000,
        )
    }

    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        let on = want(p, || Ok(self.0.state().stream.active))?;
        self.0.call(if on { "StartStream" } else { "StopStream" }, Value::Null).map(|_| ()).map_err(err)
    }

    fn live(&self, _: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        if let Some(l) = offline(&self.0) {
            return Some(l);
        }
        let s = self.0.state().stream;
        if !s.active {
            return Some(Live { sub: Some("Offline".into()), ..Live::default() });
        }
        let dropped = if s.total > 0 { s.skipped as f64 / s.total as f64 } else { 0.0 };
        let sub = match (s.kbps, dropped > 0.005) {
            (_, true) => Some(format!("{:.1}% dropped", dropped * 100.0)),
            (Some(k), false) => Some(format!("{:.1} Mb/s", f64::from(k) / 1000.0)),
            (None, false) => None,
        };
        Some(Live {
            text: s.timecode,
            sub,
            badge: Some("LIVE".into()),
            tone: Some(if dropped > 0.02 { Tone::Warn } else { Tone::Live }),
            active: true,
            ..Live::default()
        })
    }
}

struct Record(Arc<Obs>);

impl Action for Record {
    fn meta(&self) -> ActionMeta {
        meta(
            "obs.record",
            "Record",
            "Starts, stops or pauses recording. Shows the recording time.",
            vec![param("set", "Action", "choice:toggle|on|off|pause", false)],
            1000,
        )
    }

    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        if opt_str(p, "set") == Some("pause") {
            return self.0.call("ToggleRecordPause", Value::Null).map(|_| ()).map_err(err);
        }
        let on = want(p, || Ok(self.0.state().record.active))?;
        self.0.call(if on { "StartRecord" } else { "StopRecord" }, Value::Null).map(|_| ()).map_err(err)
    }

    fn live(&self, _: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        if let Some(l) = offline(&self.0) {
            return Some(l);
        }
        let r = self.0.state().record;
        if !r.active {
            return None;
        }
        Some(Live {
            text: r.timecode,
            badge: Some(if r.paused { "Paused" } else { "REC" }.into()),
            tone: Some(if r.paused { Tone::Warn } else { Tone::Live }),
            active: true,
            ..Live::default()
        })
    }
}

struct Replay(Arc<Obs>);

impl Action for Replay {
    fn meta(&self) -> ActionMeta {
        meta(
            "obs.replay",
            "Replay buffer",
            "Saves the last moments as a clip, or turns the replay buffer on and off.",
            vec![param("set", "Action", "choice:save|toggle|on|off", false)],
            2000,
        )
    }

    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        let request = match opt_str(p, "set").unwrap_or("save") {
            "save" => "SaveReplayBuffer",
            "on" => "StartReplayBuffer",
            "off" => "StopReplayBuffer",
            _ => "ToggleReplayBuffer",
        };
        self.0.call(request, Value::Null).map(|_| ()).map_err(|e| match e {
            ObsError::Request(_) if request == "SaveReplayBuffer" => {
                ActionError::Os("The replay buffer is off: turn it on first".into())
            }
            e => err(e),
        })
    }

    fn live(&self, _: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        if let Some(l) = offline(&self.0) {
            return Some(l);
        }
        let on = self.0.state().replay_buffer;
        Some(Live { sub: Some(if on { "Buffer on" } else { "Buffer off" }.into()), active: on, ..Live::default() })
    }
}

// ── studio mode & transitions ──────────────────────────────────────────────────────────

struct Studio(Arc<Obs>);

impl Action for Studio {
    fn meta(&self) -> ActionMeta {
        meta(
            "obs.studio",
            "Studio Mode",
            "Turns Studio Mode (preview and program side by side) on or off.",
            vec![param("set", "Action", "choice:toggle|on|off", false)],
            2000,
        )
    }

    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        let on = want(p, || Ok(self.0.state().studio))?;
        self.0.call("SetStudioModeEnabled", json!({"studioModeEnabled": on})).map(|_| ()).map_err(err)
    }

    fn live(&self, _: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        offline(&self.0).or_else(|| Some(Live { active: self.0.state().studio, ..Live::default() }))
    }
}

struct Transition(Arc<Obs>);

impl Action for Transition {
    fn meta(&self) -> ActionMeta {
        meta(
            "obs.transition",
            "Transition",
            "Sends the preview to air in Studio Mode. Can pick the transition and its length first.",
            vec![
                param("transition", "Transition (e.g. Fade)", "text", false),
                param("durationMs", "Length in ms", "text", false),
            ],
            0,
        )
    }

    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        if let Some(t) = opt_str(p, "transition") {
            self.0.call("SetCurrentSceneTransition", json!({"transitionName": t})).map_err(err)?;
        }
        let ms =
            p.get("durationMs").and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())));
        if let Some(ms) = ms {
            self.0
                .call("SetCurrentSceneTransitionDuration", json!({"transitionDuration": ms.clamp(50, 20_000)}))
                .map_err(err)?;
        }
        if !self.0.state().studio {
            return Err(ActionError::Os("Studio Mode is off in OBS".into()));
        }
        self.0.call("TriggerStudioModeTransition", Value::Null).map(|_| ()).map_err(err)
    }
}

// ── sources & filters ──────────────────────────────────────────────────────────────────

struct SourceToggle(Arc<Obs>);

impl SourceToggle {
    /// (scene, scene item id) of the source; the scene defaults to the one on air.
    fn locate(&self, p: &Params) -> Result<(String, i64), ActionError> {
        let source = str_param(p, "source")?;
        let scene = match opt_str(p, "scene") {
            Some(s) => s.to_owned(),
            None => self.0.state().program.ok_or_else(|| err(ObsError::NotConnected(self.0.link())))?,
        };
        let r = self
            .0
            .call("GetSceneItemId", json!({"sceneName": scene, "sourceName": source}))
            .map_err(|_| ActionError::BadParams(format!("\"{source}\" is not in the scene \"{scene}\"")))?;
        let id = r
            .get("sceneItemId")
            .and_then(Value::as_i64)
            .ok_or_else(|| ActionError::Os("OBS gave no item id".into()))?;
        Ok((scene, id))
    }

    fn enabled(&self, scene: &str, id: i64) -> Result<bool, ActionError> {
        let r = self.0.call("GetSceneItemEnabled", json!({"sceneName": scene, "sceneItemId": id})).map_err(err)?;
        Ok(r.get("sceneItemEnabled").and_then(Value::as_bool).unwrap_or(false))
    }
}

impl Action for SourceToggle {
    fn meta(&self) -> ActionMeta {
        meta(
            "obs.source",
            "Show or hide source",
            "Shows or hides a source (camera, overlay, alert...) in a scene.",
            vec![
                param("source", "Source name", "text", true),
                param("scene", "Scene (default: the one on air)", "text", false),
                param("set", "Action", "choice:toggle|on|off", false),
            ],
            2500,
        )
    }

    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        let (scene, id) = self.locate(p)?;
        let on = want(p, || self.enabled(&scene, id))?;
        self.0
            .call("SetSceneItemEnabled", json!({"sceneName": scene, "sceneItemId": id, "sceneItemEnabled": on}))
            .map(|_| ())
            .map_err(err)
    }

    fn live(&self, p: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        if let Some(l) = offline(&self.0) {
            return Some(l);
        }
        let (scene, id) = self.locate(p).ok()?;
        let on = self.enabled(&scene, id).ok()?;
        Some(Live { sub: Some(if on { "Shown" } else { "Hidden" }.into()), active: on, ..Live::default() })
    }
}

struct FilterToggle(Arc<Obs>);

impl FilterToggle {
    fn enabled(&self, source: &str, filter: &str) -> Result<bool, ActionError> {
        let r = self.0.call("GetSourceFilter", json!({"sourceName": source, "filterName": filter})).map_err(err)?;
        Ok(r.get("filterEnabled").and_then(Value::as_bool).unwrap_or(false))
    }
}

impl Action for FilterToggle {
    fn meta(&self) -> ActionMeta {
        meta(
            "obs.filter",
            "Filter on/off",
            "Turns a filter on a source on or off (noise suppression, color correction...).",
            vec![
                param("source", "Source or scene name", "text", true),
                param("filter", "Filter name", "text", true),
                param("set", "Action", "choice:toggle|on|off", false),
            ],
            2500,
        )
    }

    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        let (source, filter) = (str_param(p, "source")?, str_param(p, "filter")?);
        let on = want(p, || self.enabled(source, filter))?;
        self.0
            .call("SetSourceFilterEnabled", json!({"sourceName": source, "filterName": filter, "filterEnabled": on}))
            .map(|_| ())
            .map_err(err)
    }

    fn live(&self, p: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        if let Some(l) = offline(&self.0) {
            return Some(l);
        }
        let on = self.enabled(opt_str(p, "source")?, opt_str(p, "filter")?).ok()?;
        Some(Live { active: on, ..Live::default() })
    }
}

// ── audio ──────────────────────────────────────────────────────────────────────────────

struct Mute(Arc<Obs>);

impl Mute {
    fn muted(&self, input: &str) -> Result<bool, ActionError> {
        if let Some(m) = self.0.state().muted.get(input) {
            return Ok(*m);
        }
        let r = self.0.call("GetInputMute", json!({"inputName": input})).map_err(err)?;
        Ok(r.get("inputMuted").and_then(Value::as_bool).unwrap_or(false))
    }
}

impl Action for Mute {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            meter: true,
            ..meta(
                "obs.mute",
                "Mute OBS input",
                "Mutes or unmutes an audio source in OBS (Mic/Aux, Desktop Audio...). Shows its sound level live.",
                vec![
                    param("input", "Audio source name", "text", true),
                    param("set", "Action", "choice:toggle|on|off", false),
                ],
                1500,
            )
        }
    }

    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        let input = str_param(p, "input")?;
        let muted = want(p, || self.muted(input))?;
        self.0.call("SetInputMute", json!({"inputName": input, "inputMuted": muted})).map(|_| ()).map_err(err)
    }

    fn live(&self, p: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        if let Some(l) = offline(&self.0) {
            return Some(l);
        }
        let muted = self.muted(opt_str(p, "input")?).ok()?;
        Some(Live {
            badge: muted.then(|| "Muted".into()),
            tone: muted.then_some(Tone::Bad),
            active: muted,
            ..Live::default()
        })
    }

    fn meter(&self, p: &Params) -> Option<f32> {
        let input = opt_str(p, "input")?;
        (self.0.link() == Link::Connected).then(|| self.0.level(input))
    }
}

struct Volume(Arc<Obs>);

impl Volume {
    fn db(&self, input: &str) -> Result<f64, ActionError> {
        if let Some(db) = self.0.state().volume_db.get(input) {
            return Ok(*db);
        }
        let r = self.0.call("GetInputVolume", json!({"inputName": input})).map_err(err)?;
        Ok(r.get("inputVolumeDb").and_then(Value::as_f64).unwrap_or(0.0))
    }
}

impl Action for Volume {
    fn meta(&self) -> ActionMeta {
        meta(
            "obs.volume",
            "OBS input volume",
            "Turns an OBS audio source up or down by a few dB.",
            vec![
                param("input", "Audio source name", "text", true),
                param("stepDb", "Step in dB (e.g. 3 or -3)", "text", true),
            ],
            1500,
        )
    }

    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        let input = str_param(p, "input")?;
        let step = p
            .get("stepDb")
            .and_then(|v| {
                v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().trim_end_matches("dB").trim().parse().ok()))
            })
            .unwrap_or(3.0);
        // OBS faders go from -100 dB (silent) to +26 dB.
        let db = (self.db(input)?.max(-60.0) + step).clamp(-100.0, 26.0);
        self.0.call("SetInputVolume", json!({"inputName": input, "inputVolumeDb": db})).map(|_| ()).map_err(err)
    }

    fn live(&self, p: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        if let Some(l) = offline(&self.0) {
            return Some(l);
        }
        let db = self.db(opt_str(p, "input")?).ok()?;
        // Map -60..0 dB onto the progress bar, the useful range of the fader.
        Some(Live {
            text: Some(if db <= -99.0 { "−∞ dB".into() } else { format!("{db:.0} dB") }),
            progress: Some(((db + 60.0) / 60.0).clamp(0.0, 1.0) as f32),
            ..Live::default()
        })
    }
}
