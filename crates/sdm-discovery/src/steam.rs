//! Installed Steam games, read from Steam's own library files.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamGame {
    pub app_id: u32,
    pub name: String,
    /// Install folder, when the manifest names one that exists.
    pub install_dir: Option<PathBuf>,
    /// Steam's cached 600x900 cover art.
    pub cover: Option<PathBuf>,
    /// Unix time of the last session, 0 when never played.
    pub last_played: u64,
}

impl SteamGame {
    /// The game's main executable, guessed from its install folder: names close to the
    /// game's name win, then the biggest exe that is not an installer or crash reporter.
    pub fn main_exe(&self) -> Option<PathBuf> {
        let dir = self.install_dir.as_ref()?;
        let mut exes = Vec::new();
        collect_exes(dir, 0, &mut exes);
        let wanted: String =
            self.name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
        exes.into_iter()
            .filter(|(p, _)| {
                let n = p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                ![
                    "unins", "crash", "setup", "redist", "vc_", "dxsetup", "report", "helper", "eac", "battleye",
                    "updater",
                ]
                .iter()
                .any(|bad| n.contains(bad))
            })
            .max_by_key(|(p, size)| {
                let n: String = p
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default()
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .collect();
                let close = !n.is_empty() && (wanted.contains(&n) || n.contains(&wanted));
                (close, *size)
            })
            .map(|(p, _)| p)
    }
}

fn collect_exes(dir: &Path, depth: u8, out: &mut Vec<(PathBuf, u64)>) {
    if depth > 2 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_exes(&p, depth + 1, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
            out.push((p, e.metadata().map(|m| m.len()).unwrap_or(0)));
        }
    }
}

/// Tools and runtimes Steam installs that are not games.
fn is_tool(app_id: u32, name: &str) -> bool {
    const TOOL_IDS: &[u32] = &[228980, 1070560, 1391110, 1628350, 1493710, 2180100];
    let n = name.to_ascii_lowercase();
    TOOL_IDS.contains(&app_id)
        || n.contains("redistributable")
        || n.contains("steamworks")
        || n.contains("proton")
        || n.contains("steam linux runtime")
        || n.contains("dedicated server")
}

fn steam_root() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        if let Ok(key) = hkcu.open_subkey("Software\\Valve\\Steam") {
            if let Ok(p) = key.get_value::<String, _>("SteamPath") {
                return Some(PathBuf::from(p));
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var_os("HOME")?;
        [".steam/steam", ".local/share/Steam", "Library/Application Support/Steam"]
            .iter()
            .map(|p| Path::new(&home).join(p))
            .find(|p| p.is_dir())
    }
}

/// Pulls `"key" "value"` pairs out of Valve's KeyValues text format.
fn kv_values<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    let needle = format!("\"{key}\"");
    text.lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix(needle.as_str())?.trim();
            rest.strip_prefix('"')?.strip_suffix('"')
        })
        .collect()
}

pub fn steam_games() -> Vec<SteamGame> {
    let Some(root) = steam_root() else { return Vec::new() };
    let mut libraries = vec![root.clone()];
    if let Ok(text) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        for p in kv_values(&text, "path") {
            let p = PathBuf::from(p.replace("\\\\", "\\"));
            if !libraries.contains(&p) {
                libraries.push(p);
            }
        }
    }
    let mut games = Vec::new();
    for lib in libraries {
        games.extend(read_library(&lib.join("steamapps")));
    }
    let cache = root.join("appcache").join("librarycache");
    for g in &mut games {
        g.cover = find_cover(&cache, g.app_id);
    }
    games.sort_by_key(|g| g.app_id);
    games.dedup_by_key(|g| g.app_id);
    // Most recently played first, the way the Steam library opens.
    games.sort_by(|a, b| {
        b.last_played.cmp(&a.last_played).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    games
}

/// Steam's portrait cover art. Steam has stored it three ways over the years:
/// `<id>_library_600x900.jpg`, `<id>/library_600x900.jpg`, and now
/// `<id>/<hash>/library_capsule.jpg`. The wide header art is the last resort.
fn find_cover(cache: &Path, app_id: u32) -> Option<PathBuf> {
    let dir = cache.join(app_id.to_string());
    let flat = [
        cache.join(format!("{app_id}_library_600x900.jpg")),
        dir.join("library_600x900.jpg"),
        dir.join("library_capsule.jpg"),
    ];
    if let Some(p) = flat.into_iter().find(|p| p.is_file()) {
        return Some(p);
    }
    let subdirs: Vec<PathBuf> =
        std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    ["library_capsule.jpg", "library_600x900.jpg", "library_header.jpg"]
        .iter()
        .find_map(|name| subdirs.iter().map(|d| d.join(name)).find(|p| p.is_file()))
        .or_else(|| Some(dir.join("header.jpg")).filter(|p| p.is_file()))
}

fn read_library(dir: &Path) -> Vec<SteamGame> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("appmanifest_"))
        .filter_map(|e| {
            let text = std::fs::read_to_string(e.path()).ok()?;
            let mut game = parse_manifest(&text)?;
            game.install_dir =
                kv_values(&text, "installdir").first().map(|d| dir.join("common").join(d)).filter(|p| p.is_dir());
            Some(game)
        })
        .collect()
}

pub fn parse_manifest(text: &str) -> Option<SteamGame> {
    let app_id = kv_values(text, "appid").first()?.parse().ok()?;
    let name = (*kv_values(text, "name").first()?).to_owned();
    let last_played = kv_values(text, "LastPlayed").first().and_then(|t| t.parse().ok()).unwrap_or(0);
    (!is_tool(app_id, &name)).then_some(SteamGame { app_id, name, install_dir: None, cover: None, last_played })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_manifests_and_skips_tools() {
        let m = "\"AppState\"\n{\n\t\"appid\"\t\t\"2073850\"\n\t\"name\"\t\t\"THE FINALS\"\n\t\"LastPlayed\"\t\t\"1797376085\"\n}";
        assert_eq!(
            parse_manifest(m),
            Some(SteamGame {
                app_id: 2073850,
                name: "THE FINALS".into(),
                install_dir: None,
                cover: None,
                last_played: 1_797_376_085
            })
        );
        let tool = "\"appid\" \"228980\"\n\"name\" \"Steamworks Common Redistributables\"";
        assert_eq!(parse_manifest(tool), None);
        assert_eq!(parse_manifest("garbage"), None);
    }
}
