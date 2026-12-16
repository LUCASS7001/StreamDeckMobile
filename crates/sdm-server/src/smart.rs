//! Smart mode switching: picks a mode from what is happening on the PC.
//!
//! Each mode can have a rule ([`AutoSwitch`]): a list of programs and a trigger (the program
//! is in front, or merely running), plus "any game". Every second the hub hands the
//! [`Switcher`] a [`Context`]; it answers with a mode to switch to, or nothing.
//!
//! It is careful not to fight the user:
//! * it only acts when the *situation* changes, so a mode picked by hand stays until
//!   something new happens (a game starts, OBS closes...);
//! * when nothing matches any more it returns to the home mode only if the mode on screen
//!   is the one it chose itself;
//! * a situation must hold for a moment (debounce) before it acts, so alt-tabbing through
//!   apps does not make the deck flicker;
//! * focusing an unrelated window (a browser, the deck's own window) keeps the last
//!   focus-based mode while that app is still running.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use sdm_core::{Config, Trigger};

/// What is happening on the PC right now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Context {
    /// Exe name of the window in front, lowercase ("code.exe").
    pub foreground: Option<String>,
    /// Exe names of every running process, lowercase.
    pub running: HashSet<String>,
    /// Name of a running game, when one is detected.
    pub game: Option<String>,
    /// True when the window in front belongs to a game.
    pub game_in_front: bool,
}

fn norm(exe: &str) -> String {
    let e = exe.trim().to_ascii_lowercase();
    if e.ends_with(".exe") {
        e
    } else {
        format!("{e}.exe")
    }
}

/// Why a mode was chosen; focus beats running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Strength {
    Running,
    Focus,
}

/// The rule-matching part, with no memory. `sticky` is the exe of the last focused app that
/// matched a focus rule; it still counts while that app runs.
fn best_mode(cfg: &Config, ctx: &Context, sticky: Option<&str>) -> Option<(String, Strength, Option<String>)> {
    let fg = ctx.foreground.as_deref().map(norm);
    let mut best: Option<(String, Strength, Option<String>)> = None;
    for mode in &cfg.modes {
        let Some(rule) = mode.auto.as_ref().filter(|r| r.enabled) else { continue };
        let apps: Vec<String> = rule.apps.iter().map(|a| norm(a)).collect();
        let found = match rule.trigger {
            Trigger::Focus => {
                if let Some(f) = fg.as_ref().filter(|f| apps.contains(f)) {
                    Some((Strength::Focus, Some(f.clone())))
                } else if rule.games && ctx.game_in_front {
                    Some((Strength::Focus, None))
                } else {
                    sticky
                        .filter(|s| apps.iter().any(|a| a == s) && ctx.running.contains(*s))
                        .map(|s| (Strength::Focus, Some(s.to_owned())))
                }
            }
            Trigger::Running => {
                let app = apps.iter().any(|a| ctx.running.contains(a));
                (app || (rule.games && ctx.game.is_some())).then_some((Strength::Running, None))
            }
        };
        if let Some((strength, focused)) = found {
            // Strictly stronger wins; on a tie the mode listed first keeps it.
            if best.as_ref().is_none_or(|(_, s, _)| strength > *s) {
                best = Some((mode.id.clone(), strength, focused));
            }
        }
    }
    best
}

#[derive(Debug)]
pub struct Switcher {
    debounce: Duration,
    /// The situation we last acted on (`None` = no rule matched).
    settled: Option<Option<String>>,
    candidate: Option<(Option<String>, Instant)>,
    sticky: Option<String>,
    /// The mode this switcher put on screen most recently.
    auto_mode: Option<String>,
}

impl Switcher {
    pub fn new(debounce: Duration) -> Self {
        Self { debounce, settled: None, candidate: None, sticky: None, auto_mode: None }
    }

    /// Returns the mode to switch to, if any. `now` is passed in so tests control time.
    pub fn tick(&mut self, cfg: &Config, ctx: &Context, now: Instant) -> Option<String> {
        if !cfg.settings.smart_switch {
            self.settled = None;
            self.candidate = None;
            return None;
        }
        let best = best_mode(cfg, ctx, self.sticky.as_deref());
        if let Some((_, Strength::Focus, Some(exe))) = &best {
            self.sticky = Some(exe.clone());
        } else if self.sticky.as_ref().is_some_and(|s| !ctx.running.contains(s)) {
            self.sticky = None;
        }
        let target = best.map(|(m, _, _)| m);

        if self.settled.as_ref() == Some(&target) {
            self.candidate = None;
            return None;
        }
        match &self.candidate {
            Some((c, since)) if *c == target => {
                if now.duration_since(*since) < self.debounce {
                    return None;
                }
            }
            _ => {
                self.candidate = Some((target.clone(), now));
                if !self.debounce.is_zero() {
                    return None;
                }
            }
        }
        // The situation changed and held: act on it.
        self.candidate = None;
        let first_look = self.settled.is_none();
        self.settled = Some(target.clone());
        let switch_to = match target {
            Some(mode) => Some(mode),
            None => {
                // Nothing matches: go home, but only if the deck shows a mode we chose
                // (never undo the user's own choice, and never on the first look).
                let home = cfg.settings.home_mode.clone()?;
                let ours = self.auto_mode.as_deref() == Some(cfg.active_mode.as_str());
                (!first_look && ours).then_some(home)
            }
        };
        let switch_to = switch_to.filter(|m| *m != cfg.active_mode && cfg.mode(m).is_some())?;
        self.auto_mode = Some(switch_to.clone());
        Some(switch_to)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sdm_core::{AutoSwitch, Grid, I18n, Mode, Page, Settings};

    fn mode(id: &str, auto: Option<AutoSwitch>) -> Mode {
        Mode {
            id: id.into(),
            name: id.into(),
            i18n: I18n::default(),
            accent: "#5EF2B5".into(),
            grid: Grid { cols: 5, rows: 3 },
            pages: vec![Page { id: format!("{id}-1"), buttons: vec![] }],
            folders: vec![],
            auto,
        }
    }

    fn rule(apps: &[&str], trigger: Trigger, games: bool) -> Option<AutoSwitch> {
        Some(AutoSwitch { enabled: true, apps: apps.iter().map(|s| (*s).to_owned()).collect(), games, trigger })
    }

    fn cfg() -> Config {
        Config {
            version: 1,
            settings: Settings { home_mode: Some("desktop".into()), ..Settings::default() },
            active_mode: "desktop".into(),
            modes: vec![
                mode("desktop", None),
                mode("stream", rule(&["obs64.exe"], Trigger::Running, false)),
                mode("dev", rule(&["Code.exe", "cursor"], Trigger::Focus, false)),
                mode("gaming", rule(&[], Trigger::Running, true)),
            ],
        }
    }

    fn ctx(fg: Option<&str>, running: &[&str]) -> Context {
        Context {
            foreground: fg.map(str::to_owned),
            running: running.iter().map(|s| (*s).to_owned()).collect(),
            game: None,
            game_in_front: false,
        }
    }

    /// Runs one tick with no debounce and applies the switch to the config like the hub does.
    fn step(s: &mut Switcher, c: &mut Config, x: &Context) -> Option<String> {
        let r = s.tick(c, x, Instant::now());
        if let Some(m) = &r {
            c.active_mode = m.clone();
        }
        r
    }

    #[test]
    fn focus_running_and_games_pick_their_modes() {
        let mut c = cfg();
        let mut s = Switcher::new(Duration::ZERO);
        assert_eq!(step(&mut s, &mut c, &ctx(Some("code.exe"), &["code.exe"])), Some("dev".into()));
        assert_eq!(step(&mut s, &mut c, &ctx(Some("explorer.exe"), &["obs64.exe"])), Some("stream".into()));
        let mut g = ctx(None, &[]);
        g.game = Some("THE FINALS".into());
        assert_eq!(step(&mut s, &mut c, &g), Some("gaming".into()));
    }

    #[test]
    fn focus_beats_running_and_is_sticky_while_the_app_runs() {
        let mut c = cfg();
        let mut s = Switcher::new(Duration::ZERO);
        let both = ctx(Some("Code.exe"), &["code.exe", "obs64.exe"]);
        assert_eq!(step(&mut s, &mut c, &both), Some("dev".into()));
        // Alt-tab to a browser: Code still runs, so the deck stays on Dev.
        assert_eq!(step(&mut s, &mut c, &ctx(Some("msedge.exe"), &["code.exe", "obs64.exe"])), None);
        assert_eq!(c.active_mode, "dev");
        // Close Code: OBS is still running, so Stream.
        assert_eq!(step(&mut s, &mut c, &ctx(Some("msedge.exe"), &["obs64.exe"])), Some("stream".into()));
    }

    #[test]
    fn returns_home_only_from_a_mode_it_chose() {
        let mut c = cfg();
        let mut s = Switcher::new(Duration::ZERO);
        step(&mut s, &mut c, &ctx(None, &[]));
        assert_eq!(step(&mut s, &mut c, &ctx(None, &["obs64.exe"])), Some("stream".into()));
        assert_eq!(step(&mut s, &mut c, &ctx(None, &[])), Some("desktop".into()));

        // The user picks Media by hand while OBS runs; closing OBS must not undo that.
        step(&mut s, &mut c, &ctx(None, &["obs64.exe"]));
        c.active_mode = "media".into();
        c.modes.push(mode("media", None));
        assert_eq!(step(&mut s, &mut c, &ctx(None, &[])), None);
        assert_eq!(c.active_mode, "media");
    }

    #[test]
    fn a_manual_choice_stays_until_the_situation_changes() {
        let mut c = cfg();
        let mut s = Switcher::new(Duration::ZERO);
        assert_eq!(step(&mut s, &mut c, &ctx(None, &["obs64.exe"])), Some("stream".into()));
        c.active_mode = "desktop".into(); // user switches back by hand
        assert_eq!(step(&mut s, &mut c, &ctx(None, &["obs64.exe"])), None);
        assert_eq!(c.active_mode, "desktop");
    }

    #[test]
    fn debounce_ignores_brief_changes() {
        let mut c = cfg();
        let mut s = Switcher::new(Duration::from_millis(1500));
        let t0 = Instant::now();
        let obs = ctx(None, &["obs64.exe"]);
        assert_eq!(s.tick(&c, &obs, t0), None);
        assert_eq!(s.tick(&c, &obs, t0 + Duration::from_millis(500)), None);
        assert_eq!(s.tick(&c, &obs, t0 + Duration::from_millis(1600)), Some("stream".into()));
        c.active_mode = "stream".into();
        // A flicker shorter than the debounce changes nothing.
        let none = ctx(None, &[]);
        assert_eq!(s.tick(&c, &none, t0 + Duration::from_millis(1700)), None);
        assert_eq!(s.tick(&c, &obs, t0 + Duration::from_millis(1900)), None);
        assert_eq!(s.tick(&c, &obs, t0 + Duration::from_millis(4000)), None);
    }

    #[test]
    fn turned_off_does_nothing() {
        let mut c = cfg();
        c.settings.smart_switch = false;
        let mut s = Switcher::new(Duration::ZERO);
        assert_eq!(step(&mut s, &mut c, &ctx(Some("code.exe"), &["code.exe"])), None);
    }
}
