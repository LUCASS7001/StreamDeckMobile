//! Recent projects (from VS Code and Cursor) and developer tools on PATH, for the Dev
//! capabilities panel.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub name: String,
    pub path: PathBuf,
    /// "code" or "cursor": the editor that opened it last.
    pub editor: &'static str,
    /// `npm run` script names from package.json.
    pub scripts: Vec<String>,
    pub cargo: bool,
    pub git: bool,
}

/// `file:///c%3A/Users/me/app` → `c:\Users\me\app` (or `/home/me/app` elsewhere).
pub fn path_from_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let s = String::from_utf8(out).ok()?;
    if cfg!(windows) {
        // "/c:/Users" → "c:\Users"
        let s = s.strip_prefix('/').unwrap_or(&s);
        (s.as_bytes().get(1) == Some(&b':')).then(|| PathBuf::from(s.replace('/', "\\")))
    } else {
        Some(PathBuf::from(s))
    }
}

/// Every `"file:///..."` folder URI in a file. Works on JSON and on VS Code's SQLite state
/// file alike, because SQLite stores the JSON text as-is.
fn folder_uris(bytes: &[u8]) -> Vec<String> {
    let needle = b"file:///";
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(pos) = bytes[i..].windows(needle.len()).position(|w| w == needle) {
        let start = i + pos;
        let end = bytes[start..]
            .iter()
            .position(|b| matches!(b, b'"' | b'\\' | 0 | b'\n'))
            .map_or(bytes.len(), |e| start + e);
        if let Ok(s) = std::str::from_utf8(&bytes[start..end]) {
            let quoted_before = start > 0 && bytes[start - 1] == b'"';
            if quoted_before && !out.iter().any(|o: &String| o == s) {
                out.push(s.to_owned());
            }
        }
        i = end.max(start + 1);
        if i >= bytes.len() {
            break;
        }
    }
    out
}

fn scripts_of(dir: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(dir.join("package.json")) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    v.get("scripts").and_then(|s| s.as_object()).map(|m| m.keys().cloned().collect()).unwrap_or_default()
}

/// True for folders that look like a project, not a home folder, Desktop or drive.
fn looks_like_project(p: &Path) -> bool {
    const MARKERS: &[&str] = &[
        ".git",
        "package.json",
        "Cargo.toml",
        "pyproject.toml",
        "requirements.txt",
        "go.mod",
        "pom.xml",
        "build.gradle",
        "pubspec.yaml",
        "composer.json",
        "Gemfile",
        "CMakeLists.txt",
        "deno.json",
    ];
    MARKERS.iter().any(|m| p.join(m).exists())
        || std::fs::read_dir(p).is_ok_and(|mut d| {
            d.any(|e| e.is_ok_and(|e| e.path().extension().is_some_and(|x| x == "sln" || x == "csproj")))
        })
}

fn modified(p: &Path) -> SystemTime {
    // A project's own folder changes when files come and go; .git changes on every commit.
    [p.join(".git"), p.to_path_buf()]
        .iter()
        .filter_map(|x| x.metadata().and_then(|m| m.modified()).ok())
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Folders recently opened in VS Code or Cursor that still exist, most recently changed first.
pub fn recent_projects(limit: usize) -> Vec<Project> {
    let Some(config) = dirs_config() else { return Vec::new() };
    let mut seen: Vec<(PathBuf, &'static str)> = Vec::new();
    for (app, editor) in [("Code", "code"), ("Cursor", "cursor")] {
        let storage = config.join(app).join("User").join("globalStorage");
        for file in ["state.vscdb", "storage.json"] {
            let Ok(bytes) = std::fs::read(storage.join(file)) else { continue };
            for uri in folder_uris(&bytes) {
                let Some(p) = path_from_uri(&uri) else { continue };
                let key = p.to_string_lossy().to_lowercase();
                if p.is_absolute()
                    && p.file_name().is_some()
                    && p.is_dir()
                    && looks_like_project(&p)
                    && !seen.iter().any(|(s, _)| s.to_string_lossy().to_lowercase() == key)
                {
                    seen.push((p, editor));
                }
            }
        }
    }
    let mut projects: Vec<(SystemTime, Project)> = seen
        .into_iter()
        .map(|(path, editor)| {
            let name = path
                .file_name()
                .map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
            let p = Project {
                name,
                scripts: scripts_of(&path),
                cargo: path.join("Cargo.toml").is_file(),
                git: path.join(".git").exists(),
                editor,
                path,
            };
            (modified(&p.path), p)
        })
        .collect();
    projects.sort_by_key(|p| std::cmp::Reverse(p.0));
    projects.into_iter().take(limit).map(|(_, p)| p).collect()
}

fn dirs_config() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Application Support"))
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }
}

/// Finds a program on PATH without running it.
pub fn on_path(program: &str) -> Option<PathBuf> {
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".into()).split(';').map(str::to_lowercase).collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .find_map(|dir| exts.iter().map(|e| dir.join(format!("{program}{e}"))).find(|p| p.is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_are_found_and_decoded() {
        let blob =
            br#"x{"folderUri":"file:///c%3A/Users/me/My%20App"}..."file:///c%3A/Users/me/My%20App"\0"file:///d%3A/x""#;
        let uris = folder_uris(blob);
        assert_eq!(uris, vec!["file:///c%3A/Users/me/My%20App", "file:///d%3A/x"]);
        if cfg!(windows) {
            assert_eq!(path_from_uri(&uris[0]), Some(PathBuf::from("c:\\Users\\me\\My App")));
        }
        assert_eq!(path_from_uri("http://x"), None);
    }
}

#[cfg(test)]
mod real {
    /// `cargo test -p sdm-discovery -- --ignored --nocapture` lists what this PC has.
    #[test]
    #[ignore = "reads the real PC"]
    fn prints_projects_and_tools() {
        for p in super::recent_projects(12) {
            println!("{:<24} {:<7} git={} cargo={} scripts={:?}", p.name, p.editor, p.git, p.cargo, p.scripts);
        }
        for t in ["git", "node", "npm", "pnpm", "cargo", "python", "docker", "code", "cursor"] {
            println!("{t:<7} {}", super::on_path(t).is_some());
        }
    }
}
