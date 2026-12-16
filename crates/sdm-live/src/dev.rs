//! Developer keys: git status, Docker, and scripts or dev servers run from the deck.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sdm_actions::platform::expand_path;
use sdm_actions::{opt_str, str_param, Action, ActionError, ActionMeta, Ctx, LiveCtx, Params};
use sdm_core::{Live, Tone};

use crate::param;
use crate::run::{hidden, output};

const TOOL_LIMIT: Duration = Duration::from_secs(4);

fn folder(p: &Params, key: &str) -> Result<PathBuf, ActionError> {
    let dir = PathBuf::from(expand_path(str_param(p, key)?));
    if dir.is_dir() {
        Ok(dir)
    } else {
        Err(ActionError::BadParams(format!("folder not found: {}", dir.display())))
    }
}

// ── git ────────────────────────────────────────────────────────────────────────────────

pub struct Git;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct GitStatus {
    pub branch: String,
    pub changed: usize,
    pub ahead: u32,
    pub behind: u32,
}

/// Parses `git status --porcelain=v1 --branch`.
pub fn parse_status(out: &str) -> GitStatus {
    let mut s = GitStatus::default();
    for line in out.lines() {
        if let Some(head) = line.strip_prefix("## ") {
            let (name, rest) = head.split_once(" [").unwrap_or((head, ""));
            let name = name.split("...").next().unwrap_or(name);
            s.branch = name.strip_prefix("No commits yet on ").unwrap_or(name).to_owned();
            for part in rest.trim_end_matches(']').split(", ") {
                if let Some(n) = part.strip_prefix("ahead ") {
                    s.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix("behind ") {
                    s.behind = n.parse().unwrap_or(0);
                }
            }
        } else if !line.trim().is_empty() {
            s.changed += 1;
        }
    }
    s
}

impl Action for Git {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "dev.git",
            name: "Git repo",
            category: "Developer",
            description:
                "Shows a repository's branch, changed files and commits to push or pull. Press to open, fetch or pull.",
            params: vec![
                param("path", "Repository folder", "folder", true),
                param("press", "On press", "choice:open|fetch|pull", false),
            ],
            live_ms: 5000,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let dir = folder(p, "path")?;
        match opt_str(p, "press").unwrap_or("open") {
            "fetch" | "pull" => {
                let cmd = opt_str(p, "press").unwrap_or("fetch");
                output("git", &[cmd], Some(&dir), Duration::from_secs(60)).map(|_| ()).map_err(ActionError::Os)
            }
            _ => ctx.platform.shell_open(&dir.to_string_lossy(), None, None),
        }
    }

    fn live(&self, p: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        let dir = folder(p, "path").ok()?;
        let out = match output("git", &["status", "--porcelain=v1", "--branch"], Some(&dir), TOOL_LIMIT) {
            Ok(o) => o,
            Err(_) => return Some(Live { sub: Some("Not a git repo".into()), ..Live::default() }),
        };
        let s = parse_status(&out);
        let sync = match (s.ahead, s.behind) {
            (0, 0) => None,
            (a, 0) => Some(format!("↑{a}")),
            (0, b) => Some(format!("↓{b}")),
            (a, b) => Some(format!("↑{a} ↓{b}")),
        };
        Some(Live {
            text: Some(s.branch),
            sub: Some(if s.changed == 0 { "Clean".into() } else { format!("{} changed", s.changed) }),
            badge: sync,
            tone: Some(if s.behind > 0 {
                Tone::Warn
            } else if s.changed > 0 {
                Tone::Info
            } else {
                Tone::Ok
            }),
            ..Live::default()
        })
    }
}

// ── docker ─────────────────────────────────────────────────────────────────────────────

pub struct Docker;

fn container_running(name: &str) -> Result<bool, String> {
    output("docker", &["inspect", "-f", "{{.State.Running}}", name], None, TOOL_LIMIT).map(|o| o.trim() == "true")
}

impl Action for Docker {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "dev.docker",
            name: "Docker",
            category: "Developer",
            description: "Shows how many containers run, or starts and stops one container (with its live state).",
            params: vec![
                param("container", "Container (empty: all)", "text", false),
                param("set", "Action", "choice:toggle|on|off", false),
            ],
            live_ms: 4000,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, ctx: &Ctx<'_>) -> Result<(), ActionError> {
        let Some(name) = opt_str(p, "container") else {
            // No container: open Docker Desktop.
            let exe = expand_path("%ProgramFiles%\\Docker\\Docker\\Docker Desktop.exe");
            return ctx.platform.shell_open(&exe, None, None);
        };
        let start = match opt_str(p, "set").unwrap_or("toggle") {
            "on" => true,
            "off" => false,
            _ => !container_running(name).map_err(ActionError::Os)?,
        };
        output("docker", &[if start { "start" } else { "stop" }, name], None, Duration::from_secs(30))
            .map(|_| ())
            .map_err(ActionError::Os)
    }

    fn live(&self, p: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        let down = || Some(Live { sub: Some("Docker not running".into()), ..Live::default() });
        match opt_str(p, "container") {
            Some(name) => match container_running(name) {
                Ok(on) => Some(Live {
                    sub: Some(if on { "Running" } else { "Stopped" }.into()),
                    tone: on.then_some(Tone::Ok),
                    active: on,
                    ..Live::default()
                }),
                Err(_) => down(),
            },
            None => match output("docker", &["ps", "-q"], None, TOOL_LIMIT) {
                Ok(o) => {
                    let n = o.lines().filter(|l| !l.trim().is_empty()).count();
                    Some(Live {
                        text: Some(n.to_string()),
                        sub: Some(if n == 1 { "container" } else { "containers" }.into()),
                        active: n > 0,
                        ..Live::default()
                    })
                }
                Err(_) => down(),
            },
        }
    }
}

// ── scripts & dev servers ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum JobState {
    Running,
    Done,
    Failed(Option<i32>),
}

struct Job {
    child: Option<Child>,
    state: JobState,
    started: Instant,
    ended: Option<Instant>,
    last_line: Arc<Mutex<String>>,
}

/// Runs commands as tracked jobs: the key shows running / done / failed with the last
/// line of output, and a second press stops a running job (with its child processes).
#[derive(Default)]
pub struct Script {
    jobs: Mutex<HashMap<String, Job>>,
}

fn job_key(p: &Params) -> String {
    format!("{}\u{1}{}", opt_str(p, "command").unwrap_or_default(), opt_str(p, "cwd").unwrap_or_default())
}

fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn stop_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let _ = output("taskkill", &["/T", "/F", "/PID", &pid], None, Duration::from_secs(5));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn read_lines(stream: impl std::io::Read + Send + 'static, last: Arc<Mutex<String>>) {
    std::thread::spawn(move || {
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            // Strip colour codes; keep the last meaningful line.
            let clean: String = strip_ansi(&line).trim().chars().take(80).collect();
            if !clean.is_empty() {
                if let Ok(mut l) = last.lock() {
                    *l = clean;
                }
            }
        }
    });
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn port_open(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(60)).is_ok()
}

impl Script {
    fn start(&self, p: &Params) -> Result<(), ActionError> {
        let command = str_param(p, "command")?;
        let cwd = opt_str(p, "cwd").map(|_| folder(p, "cwd")).transpose()?;
        let mut c = if cfg!(windows) {
            let mut c = hidden("cmd");
            c.args(["/D", "/S", "/C", command]);
            c
        } else {
            let mut c = hidden("sh");
            c.args(["-c", command]);
            c
        };
        if let Some(d) = &cwd {
            c.current_dir(d);
        }
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| ActionError::Os(e.to_string()))?;
        let last = Arc::new(Mutex::new(String::new()));
        if let Some(o) = child.stdout.take() {
            read_lines(o, Arc::clone(&last));
        }
        if let Some(e) = child.stderr.take() {
            read_lines(e, Arc::clone(&last));
        }
        let job =
            Job { child: Some(child), state: JobState::Running, started: Instant::now(), ended: None, last_line: last };
        if let Ok(mut jobs) = self.jobs.lock() {
            jobs.insert(job_key(p), job);
        }
        Ok(())
    }

    /// Updates a job's state from its process.
    fn poll(job: &mut Job) {
        if job.state != JobState::Running {
            return;
        }
        let Some(child) = job.child.as_mut() else { return };
        if let Ok(Some(status)) = child.try_wait() {
            job.state = if status.success() { JobState::Done } else { JobState::Failed(status.code()) };
            job.ended = Some(Instant::now());
            job.child = None;
        }
    }
}

impl Drop for Script {
    /// Leaving the app stops the scripts it started.
    fn drop(&mut self) {
        if let Ok(mut jobs) = self.jobs.lock() {
            for job in jobs.values_mut() {
                if let Some(c) = job.child.as_mut() {
                    stop_tree(c);
                }
            }
        }
    }
}

impl Action for Script {
    fn meta(&self) -> ActionMeta {
        ActionMeta {
            kind: "dev.script",
            name: "Run script",
            category: "Developer",
            description: "Runs a build, test or dev server and shows whether it is running, done or failed. Press again to stop it.",
            params: vec![
                param("command", "Command (e.g. npm run dev)", "text", true),
                param("cwd", "Folder", "folder", false),
                param("port", "Port to watch (dev servers)", "text", false),
            ],
            live_ms: 1000,
            ..ActionMeta::default()
        }
    }

    fn execute(&self, p: &Params, _: &Ctx<'_>) -> Result<(), ActionError> {
        let key = job_key(p);
        let mut running = None;
        if let Ok(mut jobs) = self.jobs.lock() {
            if let Some(job) = jobs.get_mut(&key) {
                Self::poll(job);
                if job.state == JobState::Running {
                    running = job.child.take();
                    job.state = JobState::Failed(None);
                    job.ended = Some(Instant::now());
                    if let Ok(mut l) = job.last_line.lock() {
                        "Stopped".clone_into(&mut l);
                    }
                }
            }
        }
        match running {
            Some(mut child) => {
                stop_tree(&mut child);
                Ok(())
            }
            None => self.start(p),
        }
    }

    fn live(&self, p: &Params, _: &LiveCtx<'_>) -> Option<Live> {
        let port = opt_str(p, "port").and_then(|s| s.trim().trim_start_matches(':').parse::<u16>().ok());
        let mut jobs = self.jobs.lock().ok()?;
        let Some(job) = jobs.get_mut(&job_key(p)) else {
            // Not started from the deck, but a dev server may already be up.
            return port.filter(|p| port_open(*p)).map(|p| Live {
                sub: Some(format!("Listening :{p}")),
                tone: Some(Tone::Ok),
                ..Live::default()
            });
        };
        Self::poll(job);
        let line = job.last_line.lock().map(|l| l.clone()).unwrap_or_default();
        let line = (!line.is_empty()).then_some(line);
        Some(match &job.state {
            JobState::Running => {
                let listening = port.filter(|p| port_open(*p));
                Live {
                    text: Some(clock(job.started.elapsed())),
                    sub: listening.map(|p| format!("Listening :{p}")).or(line),
                    badge: Some("Running".into()),
                    tone: Some(if listening.is_some() { Tone::Ok } else { Tone::Info }),
                    active: true,
                    ..Live::default()
                }
            }
            JobState::Done => Live {
                text: Some("Done".into()),
                sub: job.ended.map(|e| format!("in {}", clock(e.duration_since(job.started)))).or(line),
                tone: Some(Tone::Ok),
                ..Live::default()
            },
            JobState::Failed(code) => Live {
                text: Some(match code {
                    Some(c) => format!("Failed ({c})"),
                    None => "Stopped".into(),
                }),
                sub: line,
                tone: Some(if code.is_some() { Tone::Bad } else { Tone::Warn }),
                ..Live::default()
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_status_is_parsed() {
        let out = "## main...origin/main [ahead 2, behind 1]\n M src/lib.rs\n?? new.txt\n";
        assert_eq!(parse_status(out), GitStatus { branch: "main".into(), changed: 2, ahead: 2, behind: 1 });
        assert_eq!(parse_status("## No commits yet on dev\n").branch, "dev");
        assert_eq!(parse_status("## feature/x\n").changed, 0);
    }

    #[test]
    fn ansi_colours_are_removed() {
        assert_eq!(strip_ansi("\u{1b}[32m  ready\u{1b}[0m in 300 ms"), "  ready in 300 ms");
        assert_eq!(clock(Duration::from_secs(75)), "1:15");
        assert_eq!(clock(Duration::from_secs(3725)), "1:02:05");
    }

    #[test]
    fn scripts_run_and_report_their_result() {
        let s = Script::default();
        let reg = sdm_actions::Registry::empty();
        let platform = sdm_actions::platform::native();
        let ctx = Ctx { platform: platform.as_ref(), registry: &reg };
        let procs = Vec::new();
        let lctx = LiveCtx { platform: platform.as_ref(), procs: &procs, foreground: None };
        let mut p = Params::new();
        p.insert("command".into(), "echo hello-deck".into());
        assert!(s.live(&p, &lctx).is_none(), "nothing before the first run");
        s.execute(&p, &ctx).unwrap_or_else(|e| panic!("{e}"));
        let mut live = None;
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(30));
            live = s.live(&p, &lctx);
            if live.as_ref().and_then(|l| l.text.as_deref()) == Some("Done") {
                break;
            }
        }
        let live = live.unwrap_or_else(|| panic!("live state"));
        assert_eq!(live.text.as_deref(), Some("Done"));
        p.insert("command".into(), "exit 3".into());
        s.execute(&p, &ctx).unwrap_or_else(|e| panic!("{e}"));
        let mut text = None;
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(30));
            text = s.live(&p, &lctx).and_then(|l| l.text);
            if text.as_deref().is_some_and(|t| t.starts_with("Failed")) {
                break;
            }
        }
        assert_eq!(text.as_deref(), Some("Failed (3)"));
    }
}
