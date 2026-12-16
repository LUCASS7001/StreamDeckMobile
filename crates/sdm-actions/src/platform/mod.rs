//! The thin OS layer every action goes through.

#[cfg(windows)]
mod windows;

use crate::keys::Chord;
use crate::ActionError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioDevice {
    /// The default recording device.
    Mic,
    /// The default playback device.
    Speakers,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandSpec {
    /// A full command line (run through the shell when `args` is empty) or a program.
    pub command: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    /// Hide the console window.
    pub hidden: bool,
    /// Wait for the command and report failure when it exits non-zero.
    pub wait: bool,
}

/// One running process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    /// File name, lowercase (e.g. "obs64.exe").
    pub exe: String,
    /// Full path when the OS lets us read it.
    pub path: Option<String>,
}

/// A change to one app's volume in the Windows mixer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VolumeChange {
    Read,
    /// Add this much (-1..=1) to the level.
    Step(f32),
    ToggleMute,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppVolume {
    /// 0..=1
    pub level: f32,
    pub muted: bool,
}

pub trait Platform: Send + Sync {
    fn send_chord(&self, chord: &Chord) -> Result<(), ActionError>;
    /// Opens a file, folder, program, shortcut or URL the way a double-click would.
    fn shell_open(&self, target: &str, args: Option<&str>, cwd: Option<&str>) -> Result<(), ActionError>;
    /// Brings the main window of a running process (by exe name) to the front.
    /// `Ok(false)` when no window of that process could be found.
    fn focus_process(&self, exe: &str) -> Result<bool, ActionError>;
    /// Politely asks every window of a process to close. `Ok(false)` when none was found.
    fn close_process(&self, exe: &str) -> Result<bool, ActionError>;
    fn run_command(&self, cmd: &CommandSpec) -> Result<(), ActionError>;
    fn get_mute(&self, device: AudioDevice) -> Result<bool, ActionError>;
    fn set_mute(&self, device: AudioDevice, mute: bool) -> Result<(), ActionError>;
    fn lock_screen(&self) -> Result<(), ActionError>;
    fn sleep(&self) -> Result<(), ActionError>;

    /// Presses (`down`) or releases a chord without the other half, for hold keys.
    fn chord_edge(&self, _chord: &Chord, _down: bool) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
    /// Every running process.
    fn processes(&self) -> Result<Vec<Proc>, ActionError> {
        Err(ActionError::Unsupported)
    }
    /// The process that owns the window in front.
    fn foreground(&self) -> Option<Proc> {
        None
    }
    /// Reads or changes the mixer volume of every audio session of `exe`.
    /// `Ok(None)` when the app is not playing through the mixer right now.
    fn app_volume(&self, _exe: &str, _change: VolumeChange) -> Result<Option<AppVolume>, ActionError> {
        Err(ActionError::Unsupported)
    }
}

/// The platform this build runs on.
pub fn native() -> Box<dyn Platform> {
    #[cfg(windows)]
    {
        Box::new(windows::WindowsPlatform)
    }
    #[cfg(not(windows))]
    {
        Box::new(Unsupported)
    }
}

/// Fallback for systems without a native layer yet: commands still work.
#[cfg(not(windows))]
pub struct Unsupported;

#[cfg(not(windows))]
impl Platform for Unsupported {
    fn send_chord(&self, _: &Chord) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
    fn shell_open(&self, target: &str, _: Option<&str>, _: Option<&str>) -> Result<(), ActionError> {
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        std::process::Command::new(opener).arg(target).spawn().map(|_| ()).map_err(|e| ActionError::Os(e.to_string()))
    }
    fn focus_process(&self, _: &str) -> Result<bool, ActionError> {
        Err(ActionError::Unsupported)
    }
    fn close_process(&self, _: &str) -> Result<bool, ActionError> {
        Err(ActionError::Unsupported)
    }
    fn run_command(&self, cmd: &CommandSpec) -> Result<(), ActionError> {
        let mut c = if cmd.args.is_empty() {
            let mut c = std::process::Command::new("sh");
            c.arg("-c").arg(&cmd.command);
            c
        } else {
            let mut c = std::process::Command::new(&cmd.command);
            c.args(&cmd.args);
            c
        };
        if let Some(cwd) = &cmd.cwd {
            c.current_dir(cwd);
        }
        if cmd.wait {
            let status = c.status().map_err(|e| ActionError::Os(e.to_string()))?;
            if !status.success() {
                return Err(ActionError::Os(format!("exited with {status}")));
            }
            Ok(())
        } else {
            c.spawn().map(|_| ()).map_err(|e| ActionError::Os(e.to_string()))
        }
    }
    fn get_mute(&self, _: AudioDevice) -> Result<bool, ActionError> {
        Err(ActionError::Unsupported)
    }
    fn set_mute(&self, _: AudioDevice, _: bool) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
    fn lock_screen(&self) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
    fn sleep(&self) -> Result<(), ActionError> {
        Err(ActionError::Unsupported)
    }
}

/// Expands `%VAR%` environment variables and a leading `~` so shared layouts avoid
/// machine-specific paths.
pub fn expand_path(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    if let Some(stripped) = out.strip_prefix('~') {
        if stripped.is_empty() || stripped.starts_with(['/', '\\']) {
            if let Some(home) = dirs::home_dir() {
                return format!("{}{}", home.display(), stripped);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::expand_path;

    #[test]
    fn expands_env_vars_and_leaves_unknown_ones() {
        std::env::set_var("SDM_TEST_DIR", "C:\\Games");
        assert_eq!(expand_path("%SDM_TEST_DIR%\\x"), "C:\\Games\\x");
        assert_eq!(expand_path("%SDM_NOPE_123%\\x"), "%SDM_NOPE_123%\\x");
        assert_eq!(expand_path("100% sure"), "100% sure");
        assert_eq!(expand_path("plain"), "plain");
    }
}
