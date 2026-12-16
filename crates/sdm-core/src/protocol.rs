//! The WebSocket protocol between the PC (server) and the phone (client).
//!
//! Every frame is a JSON object with a `t` tag. The client opens with `hello` carrying
//! [`PROTOCOL_VERSION`]; the server answers `hello` and refuses with `error` (code
//! `protocol`) when the major version differs. New message types may be added without a
//! version bump: both sides ignore tags they do not know.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::view::{DeckView, Live};

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum ClientMsg {
    #[serde(rename_all = "camelCase")]
    Hello {
        protocol: u32,
        /// e.g. "pwa/0.1.0".
        client: String,
        /// The phone's preferred language (BCP 47), used when the PC setting is `auto`.
        #[serde(default)]
        lang: Option<String>,
    },
    /// A key was tapped. `req` is echoed back in `result`.
    Press {
        req: u64,
        button: String,
    },
    SetMode {
        mode: String,
    },
    /// A hold key (push-to-talk) went down or up.
    Hold {
        button: String,
        down: bool,
    },
    /// `ts` is the phone's own clock (`performance.now()`, a fraction of ms), echoed back
    /// untouched in `pong` to measure the round trip.
    Ping {
        ts: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum ServerMsg {
    #[serde(rename_all = "camelCase")]
    Hello {
        protocol: u32,
        server_version: String,
        /// Name the PC shows for this phone (from Tailscale).
        device_name: String,
    },
    /// This phone has not been approved on the PC yet.
    Pairing {
        state: PairingState,
    },
    /// The whole deck. Sent on connect and after any change on the PC.
    Snapshot {
        rev: u64,
        deck: DeckView,
    },
    /// Outcome of a `press`.
    Result {
        req: u64,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Live state of a toggle key changed (e.g. mic muted elsewhere).
    State {
        button: String,
        on: bool,
    },
    /// The active mode changed (from the PC, another phone or smart switching).
    Mode {
        mode: String,
        /// True when smart switching chose it, so the phone can say why.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        auto: bool,
    },
    /// Live information on one key changed. `None` clears it.
    Live {
        button: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        live: Option<Live>,
    },
    /// Sound levels (0..=1) of the meter keys on screen, about 20 times a second while
    /// sound is moving (OBS mic, desktop audio). Keys not listed are silent.
    Meters {
        levels: BTreeMap<String, f32>,
    },
    Pong {
        ts: f64,
    },
    Error {
        code: String,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PairingState {
    /// Waiting for someone to press Approve on the PC.
    Pending,
    Approved,
    Denied,
}

impl ServerMsg {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl ClientMsg {
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn client_messages_use_the_t_tag() {
        let m = ClientMsg::from_json(r#"{"t":"press","req":7,"button":"mic"}"#).unwrap();
        assert_eq!(m, ClientMsg::Press { req: 7, button: "mic".into() });
        let m = ClientMsg::from_json(r#"{"t":"hello","protocol":1,"client":"pwa/0.1.0"}"#).unwrap();
        assert!(matches!(m, ClientMsg::Hello { lang: None, .. }));
        let m = ClientMsg::from_json(r#"{"t":"setMode","mode":"dev"}"#).unwrap();
        assert_eq!(m, ClientMsg::SetMode { mode: "dev".into() });
    }

    #[test]
    fn unknown_client_tags_are_errors_not_panics() {
        assert!(ClientMsg::from_json(r#"{"t":"selfDestruct"}"#).is_err());
        assert!(ClientMsg::from_json("not json").is_err());
    }

    #[test]
    fn server_messages_serialise_camel_case() {
        let s = ServerMsg::Hello {
            protocol: PROTOCOL_VERSION,
            server_version: "0.1.0".into(),
            device_name: "pixel".into(),
        }
        .to_json();
        assert!(s.contains(r#""t":"hello""#) && s.contains("serverVersion") && s.contains("deviceName"));
        let s = ServerMsg::Result { req: 1, ok: true, error: None }.to_json();
        assert_eq!(s, r#"{"t":"result","req":1,"ok":true}"#);
        let s = ServerMsg::Pairing { state: PairingState::Pending }.to_json();
        assert_eq!(s, r#"{"t":"pairing","state":"pending"}"#);
        let s = ServerMsg::Mode { mode: "dev".into(), auto: false }.to_json();
        assert_eq!(s, r#"{"t":"mode","mode":"dev"}"#);
        let live = Live { badge: Some("LIVE".into()), tone: Some(crate::view::Tone::Live), ..Live::text("01:02:03") };
        let s = ServerMsg::Live { button: "rec".into(), live: Some(live) }.to_json();
        assert_eq!(s, r#"{"t":"live","button":"rec","live":{"text":"01:02:03","badge":"LIVE","tone":"live"}}"#);
        let levels = BTreeMap::from([("mic".to_owned(), 0.5)]);
        assert_eq!(ServerMsg::Meters { levels }.to_json(), r#"{"t":"meters","levels":{"mic":0.5}}"#);
        let m = ClientMsg::from_json(r#"{"t":"hold","button":"ptt","down":true}"#).unwrap();
        assert_eq!(m, ClientMsg::Hold { button: "ptt".into(), down: true });
    }
}
