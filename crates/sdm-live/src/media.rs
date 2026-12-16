//! "Now playing" from Windows' media controls: the same source as the volume flyout, so it
//! covers Spotify, browsers, media players and games that report what they play.

use sdm_actions::{opt_str, Action, ActionError, ActionMeta, Ctx, LiveCtx, Params};
use sdm_core::Live;

use crate::param;

pub struct NowPlaying;

#[cfg(windows)]
mod gsmtc {
    use std::time::{SystemTime, UNIX_EPOCH};

    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };

    pub struct Now {
        pub title: String,
        pub artist: String,
        pub playing: bool,
        pub progress: Option<f32>,
    }

    fn session() -> Option<Session> {
        // SAFETY: COM initialisation for this thread; extra calls are harmless.
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED)
        };
        Manager::RequestAsync().ok()?.get().ok()?.GetCurrentSession().ok()
    }

    /// 100 ns ticks since 1601, the clock Windows timelines use.
    fn ticks_now() -> i64 {
        let unix = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() / 100).unwrap_or(0);
        unix as i64 + 116_444_736_000_000_000
    }

    pub fn now() -> Option<Now> {
        let s = session()?;
        let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
        let playing = s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? == Status::Playing;
        let progress = s.GetTimelineProperties().ok().and_then(|t| {
            let end = t.EndTime().ok()?.Duration;
            let mut pos = t.Position().ok()?.Duration;
            if playing {
                // The position is only reported now and then: add the time since.
                pos += ticks_now() - t.LastUpdatedTime().ok()?.UniversalTime;
            }
            (end > 0).then(|| (pos as f64 / end as f64).clamp(0.0, 1.0) as f32)
        });
        Some(Now {
            title: props.Title().ok()?.to_string(),
            artist: props.Artist().map(|a| a.to_string()).unwrap_or_default(),
            playing,
            progress,
        })
    }

    pub fn control(what: &str) -> Result<(), String> {
        let s = session().ok_or("Nothing is playing")?;
        let op = match what {
            "next" => s.TrySkipNextAsync(),
            "previous" => s.TrySkipPreviousAsync(),
            _ => s.TryTogglePlayPauseAsync(),
        };
        match op.and_then(|o| o.get()) {
            Ok(true) => Ok(()),
            _ => Err("The player did not accept the command".into()),
        }
    }
}

impl Action for NowPlaying {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "media.now",
            name: "Now playing",
            category: "Media",
            description: "Shows the song or video playing on the PC with its progress. Press to play/pause or skip.",
            params: vec![param("press", "On press", "choice:playPause|next|previous", false)],
            live_ms: 1000,
            ..ActionMeta::default()
        }
    }

    #[cfg(windows)]
    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        gsmtc::control(opt_str(p, "press").unwrap_or("playPause")).map_err(ActionError::Os)
    }

    #[cfg(not(windows))]
    fn execute(&self, _: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }

    #[cfg(windows)]
    fn live(&self, _: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        let Some(n) = gsmtc::now().filter(|n| !n.title.is_empty()) else {
            return Some(Live { sub: Some("Nothing playing".into()), ..Live::default() });
        };
        Some(Live {
            text: Some(n.title),
            sub: (!n.artist.is_empty()).then_some(n.artist),
            progress: n.progress,
            active: n.playing,
            badge: (!n.playing).then(|| "Paused".into()),
            ..Live::default()
        })
    }
}
