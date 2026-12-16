//! Win32 implementation of [`Platform`].

use std::mem::size_of;
use std::os::windows::process::CommandExt;

use windows::core::Interface;
use windows::core::BOOL;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, TRUE, WPARAM};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
    MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, PostMessageW, SetForegroundWindow, ShowWindow, GW_OWNER, SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE,
};

use super::{AppVolume, AudioDevice, CommandSpec, Platform, Proc, VolumeChange};
use crate::keys::{Chord, Key};
use crate::ActionError;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct WindowsPlatform;

fn os(e: windows::core::Error) -> ActionError {
    ActionError::Os(e.message().trim().to_owned())
}

/// COM must be initialised on every thread that uses the shell or audio APIs. Calling it
/// again on the same thread is harmless.
fn com_init() {
    // SAFETY: plain FFI call; failure (already initialised in another mode) is fine to ignore
    // because the APIs we use work in either apartment.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
}

fn vk(key: Key) -> (VIRTUAL_KEY, bool) {
    match key {
        Key::Ctrl => (VK_CONTROL, false),
        Key::Shift => (VK_SHIFT, false),
        Key::Alt => (VK_MENU, false),
        Key::Win => (VK_LWIN, true),
        Key::F(n) => (VIRTUAL_KEY(VK_F1.0 + u16::from(n) - 1), false),
        Key::Enter => (VK_RETURN, false),
        Key::Escape => (VK_ESCAPE, false),
        Key::Tab => (VK_TAB, false),
        Key::Space => (VK_SPACE, false),
        Key::Backspace => (VK_BACK, false),
        Key::Delete => (VK_DELETE, true),
        Key::Insert => (VK_INSERT, true),
        Key::Home => (VK_HOME, true),
        Key::End => (VK_END, true),
        Key::PageUp => (VK_PRIOR, true),
        Key::PageDown => (VK_NEXT, true),
        Key::Up => (VK_UP, true),
        Key::Down => (VK_DOWN, true),
        Key::Left => (VK_LEFT, true),
        Key::Right => (VK_RIGHT, true),
        Key::PrintScreen => (VK_SNAPSHOT, false),
        Key::MediaPlayPause => (VK_MEDIA_PLAY_PAUSE, true),
        Key::MediaNext => (VK_MEDIA_NEXT_TRACK, true),
        Key::MediaPrevious => (VK_MEDIA_PREV_TRACK, true),
        Key::MediaStop => (VK_MEDIA_STOP, true),
        Key::VolumeUp => (VK_VOLUME_UP, true),
        Key::VolumeDown => (VK_VOLUME_DOWN, true),
        Key::VolumeMute => (VK_VOLUME_MUTE, true),
        Key::Char(c) => {
            if c.is_ascii_alphanumeric() {
                (VIRTUAL_KEY(c.to_ascii_uppercase() as u16), false)
            } else {
                let mut buf = [0u16; 2];
                let unit = c.encode_utf16(&mut buf)[0];
                // SAFETY: plain FFI lookup of the current keyboard layout.
                let scan = unsafe { VkKeyScanW(unit) };
                (VIRTUAL_KEY((scan as u16) & 0xFF), false)
            }
        }
    }
}

fn key_input(key: VIRTUAL_KEY, up: bool, extended: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

fn send(inputs: &[INPUT]) -> Result<(), ActionError> {
    // SAFETY: `inputs` is a valid slice of INPUT structs for the duration of the call.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(ActionError::Os("Windows blocked the key press (is an admin window in front?)".into()))
    }
}

fn find_pids(exe: &str) -> Vec<u32> {
    let wanted = exe.trim().to_ascii_lowercase();
    let wanted_exe = if wanted.ends_with(".exe") { wanted } else { format!("{wanted}.exe") };
    let mut pids = Vec::new();
    // SAFETY: the snapshot handle is closed below; the entry struct is sized as required.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
                if name == wanted_exe {
                    pids.push(entry.th32ProcessID);
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    pids
}

struct WindowSearch {
    pids: Vec<u32>,
    found: Vec<HWND>,
}

unsafe extern "system" fn collect_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the &mut WindowSearch passed to EnumWindows below, alive for the call.
    let search = unsafe { &mut *(lparam.0 as *mut WindowSearch) };
    let mut pid = 0u32;
    // SAFETY: plain FFI queries on a window handle supplied by EnumWindows.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let top_level = GetWindow(hwnd, GW_OWNER).map_or(true, |owner| owner.is_invalid());
        if search.pids.contains(&pid) && IsWindowVisible(hwnd).as_bool() && top_level && GetWindowTextLengthW(hwnd) > 0
        {
            search.found.push(hwnd);
        }
    }
    TRUE
}

fn windows_of(exe: &str) -> Vec<HWND> {
    let pids = find_pids(exe);
    if pids.is_empty() {
        return Vec::new();
    }
    let mut search = WindowSearch { pids, found: Vec::new() };
    // SAFETY: the callback only dereferences `search`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(collect_window), LPARAM(&mut search as *mut WindowSearch as isize)) };
    search.found
}

/// Full image path of a process, or `None` when Windows will not tell us (protected processes).
fn process_path(pid: u32) -> Option<String> {
    // SAFETY: the handle is closed before returning; the buffer outlives the call.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        ok.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_ascii_lowercase()
}

fn all_processes() -> Vec<Proc> {
    let mut out = Vec::new();
    // SAFETY: the snapshot handle is closed below; the entry struct is sized as required.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
                out.push(Proc { pid: entry.th32ProcessID, exe, path: None });
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    for p in &mut out {
        if p.pid > 4 {
            p.path = process_path(p.pid);
        }
    }
    out
}

fn chord_inputs(chord: &Chord, down: bool) -> Vec<INPUT> {
    let mut inputs = Vec::new();
    if down {
        for k in chord.modifiers.iter().chain(chord.keys.iter()) {
            let (v, ext) = vk(*k);
            inputs.push(key_input(v, false, ext));
        }
    } else {
        for k in chord.keys.iter().rev().chain(chord.modifiers.iter().rev()) {
            let (v, ext) = vk(*k);
            inputs.push(key_input(v, true, ext));
        }
    }
    inputs
}

fn app_sessions(exe: &str) -> Result<Vec<ISimpleAudioVolume>, ActionError> {
    let pids = find_pids(exe);
    if pids.is_empty() {
        return Ok(Vec::new());
    }
    com_init();
    let mut out = Vec::new();
    // SAFETY: standard Core Audio session enumeration; every interface is reference counted.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(os)?;
        let dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).map_err(os)?;
        let manager = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).map_err(os)?;
        let sessions = manager.GetSessionEnumerator().map_err(os)?;
        for i in 0..sessions.GetCount().map_err(os)? {
            let Ok(control) = sessions.GetSession(i) else { continue };
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else { continue };
            let Ok(pid) = control2.GetProcessId() else { continue };
            if pids.contains(&pid) {
                if let Ok(vol) = control.cast::<ISimpleAudioVolume>() {
                    out.push(vol);
                }
            }
        }
    }
    Ok(out)
}

impl Platform for WindowsPlatform {
    fn send_chord(&self, chord: &Chord) -> Result<(), ActionError> {
        let mut inputs = Vec::new();
        for m in &chord.modifiers {
            let (k, ext) = vk(*m);
            inputs.push(key_input(k, false, ext));
        }
        for key in &chord.keys {
            let (k, ext) = vk(*key);
            inputs.push(key_input(k, false, ext));
            inputs.push(key_input(k, true, ext));
        }
        for m in chord.modifiers.iter().rev() {
            let (k, ext) = vk(*m);
            inputs.push(key_input(k, true, ext));
        }
        send(&inputs)
    }

    fn shell_open(&self, target: &str, args: Option<&str>, cwd: Option<&str>) -> Result<(), ActionError> {
        com_init();
        let file = HSTRING::from(target);
        let params = args.map(HSTRING::from);
        let dir = cwd.map(HSTRING::from);
        let p = params.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
        let d = dir.as_ref().map_or(PCWSTR::null(), |h| PCWSTR(h.as_ptr()));
        // SAFETY: all strings live until the call returns.
        let result = unsafe { ShellExecuteW(None, w!("open"), &file, p, d, SW_SHOWNORMAL) };
        if result.0 as isize > 32 {
            Ok(())
        } else {
            Err(ActionError::Os(format!("Windows could not open \"{target}\"")))
        }
    }

    fn focus_process(&self, exe: &str) -> Result<bool, ActionError> {
        let Some(hwnd) = windows_of(exe).into_iter().next() else {
            return Ok(false);
        };
        // SAFETY: FFI calls on a valid window handle. Tapping Alt first lets a background
        // process take the foreground (Windows' focus-stealing rule).
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = send(&[key_input(VK_MENU, false, false), key_input(VK_MENU, true, false)]);
            Ok(SetForegroundWindow(hwnd).as_bool())
        }
    }

    fn close_process(&self, exe: &str) -> Result<bool, ActionError> {
        let windows = windows_of(exe);
        for hwnd in &windows {
            // SAFETY: posting a message to a window handle we just enumerated.
            unsafe {
                let _ = PostMessageW(Some(*hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        Ok(!windows.is_empty())
    }

    fn run_command(&self, cmd: &CommandSpec) -> Result<(), ActionError> {
        let mut c = if cmd.args.is_empty() {
            let mut c = std::process::Command::new("cmd");
            c.arg("/C").raw_arg(&cmd.command);
            c
        } else {
            let mut c = std::process::Command::new(&cmd.command);
            c.args(&cmd.args);
            c
        };
        if let Some(cwd) = &cmd.cwd {
            c.current_dir(cwd);
        }
        if cmd.hidden {
            c.creation_flags(CREATE_NO_WINDOW);
        }
        if cmd.wait {
            let status = c.status().map_err(|e| ActionError::Os(e.to_string()))?;
            if status.success() {
                Ok(())
            } else {
                Err(ActionError::Os(format!("command failed ({status})")))
            }
        } else {
            c.spawn().map(|_| ()).map_err(|e| ActionError::Os(e.to_string()))
        }
    }

    fn get_mute(&self, device: AudioDevice) -> Result<bool, ActionError> {
        let vol = endpoint(device)?;
        // SAFETY: COM call on a live interface.
        unsafe { vol.GetMute() }.map(|b| b.as_bool()).map_err(os)
    }

    fn set_mute(&self, device: AudioDevice, mute: bool) -> Result<(), ActionError> {
        let vol = endpoint(device)?;
        // SAFETY: COM call on a live interface; a null event context is allowed.
        unsafe { vol.SetMute(mute, std::ptr::null()) }.map_err(os)
    }

    fn lock_screen(&self) -> Result<(), ActionError> {
        // SAFETY: plain FFI call.
        unsafe { LockWorkStation() }.map_err(os)
    }

    fn sleep(&self) -> Result<(), ActionError> {
        // SAFETY: plain FFI call.
        let ok = unsafe { SetSuspendState(false, false, false) };
        if ok {
            Ok(())
        } else {
            Err(ActionError::Os("Windows refused to sleep".into()))
        }
    }

    fn chord_edge(&self, chord: &Chord, down: bool) -> Result<(), ActionError> {
        send(&chord_inputs(chord, down))
    }

    fn processes(&self) -> Result<Vec<Proc>, ActionError> {
        Ok(all_processes())
    }

    fn foreground(&self) -> Option<Proc> {
        // SAFETY: plain FFI queries on the current foreground window.
        let pid = unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_invalid() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            pid
        };
        let path = process_path(pid)?;
        Some(Proc { pid, exe: file_name(&path), path: Some(path) })
    }

    fn app_volume(&self, exe: &str, change: VolumeChange) -> Result<Option<AppVolume>, ActionError> {
        let sessions = app_sessions(exe)?;
        let Some(first) = sessions.first() else { return Ok(None) };
        // SAFETY: ISimpleAudioVolume calls on live session interfaces.
        unsafe {
            let level = first.GetMasterVolume().map_err(os)?;
            let muted = first.GetMute().map_err(os)?.as_bool();
            let (level, muted) = match change {
                VolumeChange::Read => (level, muted),
                VolumeChange::Step(d) => ((level + d).clamp(0.0, 1.0), muted && d <= 0.0),
                VolumeChange::ToggleMute => (level, !muted),
            };
            if change != VolumeChange::Read {
                for s in &sessions {
                    s.SetMasterVolume(level, std::ptr::null()).map_err(os)?;
                    s.SetMute(muted, std::ptr::null()).map_err(os)?;
                }
            }
            Ok(Some(AppVolume { level, muted }))
        }
    }
}

fn endpoint(device: AudioDevice) -> Result<IAudioEndpointVolume, ActionError> {
    com_init();
    let flow = match device {
        AudioDevice::Mic => eCapture,
        AudioDevice::Speakers => eRender,
    };
    // SAFETY: standard Core Audio COM activation sequence.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(os)?;
        let dev = enumerator.GetDefaultAudioEndpoint(flow, eConsole).map_err(|_| {
            ActionError::Os(match device {
                AudioDevice::Mic => "no microphone found".into(),
                AudioDevice::Speakers => "no speakers found".into(),
            })
        })?;
        dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).map_err(os)
    }
}
