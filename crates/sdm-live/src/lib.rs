//! Live keys: keys that show what is happening on the PC and act on it.
//!
//! * `system.stats`: CPU, RAM, GPU load, VRAM, GPU temperature.
//! * `media.now`: what is playing (Spotify, a browser tab, any app using Windows media
//!   controls), with play/pause and next.
//! * `dev.git`: branch, changed files, ahead/behind; fetch or pull on press.
//! * `dev.docker`: running containers, or start/stop one container.
//! * `dev.script`: runs a command (build, test, dev server) and shows running, done or
//!   failed with its last output line; press again to stop it.
//!
//! Every live read happens only while a phone shows the key (the hub decides), so an idle PC
//! pays nothing for them.

mod dev;
mod media;
mod run;
mod stats;

use sdm_actions::Registry;

/// Adds every live action type.
pub fn register(r: &mut Registry) {
    r.register(stats::SystemStats::new());
    r.register(media::NowPlaying);
    r.register(dev::Git);
    r.register(dev::Docker);
    r.register(dev::Script::default());
}

pub(crate) const fn param(
    key: &'static str,
    label: &'static str,
    kind: &'static str,
    required: bool,
) -> sdm_actions::ParamMeta {
    sdm_actions::ParamMeta { key, label, kind, required }
}

#[cfg(test)]
mod tests {
    use sdm_actions::{LiveCtx, Registry};
    use sdm_core::ActionSpec;

    /// Prints what the live keys read on this PC: `cargo test -p sdm-live -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads the real PC"]
    fn prints_real_readings() {
        let mut r = Registry::empty();
        super::register(&mut r);
        let platform = sdm_actions::platform::native();
        let procs = platform.processes().unwrap_or_default();
        let ctx = LiveCtx { platform: platform.as_ref(), procs: &procs, foreground: None };
        let here = env!("CARGO_MANIFEST_DIR");
        let specs = [
            ActionSpec::new("system.stats").with("metric", "cpu"),
            ActionSpec::new("system.stats").with("metric", "ram"),
            ActionSpec::new("system.stats").with("metric", "gpu"),
            ActionSpec::new("system.stats").with("metric", "vram"),
            ActionSpec::new("system.stats").with("metric", "gputemp"),
            ActionSpec::new("media.now"),
            ActionSpec::new("dev.git").with("path", format!("{here}/../..")),
            ActionSpec::new("dev.docker"),
        ];
        for _ in 0..2 {
            for s in &specs {
                println!("{:<14} {:?}", s.kind, r.live(s, &ctx));
            }
            std::thread::sleep(std::time::Duration::from_millis(600));
        }
    }
}
