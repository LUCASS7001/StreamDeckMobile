//! Installed Epic Games Store games, read from the launcher's manifest files.

use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicGame {
    pub app_name: String,
    pub name: String,
    pub install_dir: PathBuf,
    /// Main executable, when the manifest names one that exists.
    pub exe: Option<PathBuf>,
    /// Opens the game through the Epic launcher (handles sign-in and updates).
    pub launch_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Manifest {
    display_name: String,
    app_name: String,
    install_location: String,
    #[serde(default)]
    launch_executable: String,
    #[serde(default)]
    catalog_namespace: String,
    #[serde(default)]
    catalog_item_id: String,
    #[serde(default)]
    app_categories: Vec<String>,
    #[serde(default, rename = "bIsIncompleteInstall")]
    incomplete: bool,
    #[serde(default)]
    main_game_app_name: String,
}

fn manifests_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let base = std::env::var_os("ProgramData").map_or_else(|| PathBuf::from("C:\\ProgramData"), PathBuf::from);
        Some(base.join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests"))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn epic_games() -> Vec<EpicGame> {
    let Some(dir) = manifests_dir() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut games: Vec<EpicGame> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("item")))
        .filter_map(|e| parse_manifest(&std::fs::read_to_string(e.path()).ok()?))
        .filter(|g| g.install_dir.is_dir())
        .collect();
    games.sort_by_key(|g| g.name.to_lowercase());
    games
}

pub fn parse_manifest(text: &str) -> Option<EpicGame> {
    let m: Manifest = serde_json::from_str(text).ok()?;
    // Skip DLC (its main game differs), unfinished installs, and non-game apps (Unreal Engine).
    let is_game = m.app_categories.iter().any(|c| c == "games");
    let is_dlc = !m.main_game_app_name.is_empty() && m.main_game_app_name != m.app_name;
    if m.incomplete || !is_game || is_dlc {
        return None;
    }
    let install_dir = PathBuf::from(&m.install_location);
    let exe = (!m.launch_executable.is_empty()).then(|| install_dir.join(&m.launch_executable));
    let id = if m.catalog_namespace.is_empty() {
        m.app_name.clone()
    } else {
        format!("{}%3A{}%3A{}", m.catalog_namespace, m.catalog_item_id, m.app_name)
    };
    Some(EpicGame {
        launch_url: format!("com.epicgames.launcher://apps/{id}?action=launch&silent=true"),
        app_name: m.app_name,
        name: m.display_name,
        install_dir,
        exe: exe.filter(|p| Path::new(p).is_file()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_games_and_skips_dlc_and_tools() {
        let game = r#"{"DisplayName":"Rocket League","AppName":"Sugar","InstallLocation":"C:\\Games\\rocketleague",
            "LaunchExecutable":"Binaries\\Win64\\RocketLeague.exe","CatalogNamespace":"9773aa1aa54f4f7b80e44bef04986cea",
            "CatalogItemId":"530145df28a24424923f5828cc9031a1","AppCategories":["public","games","applications"],
            "bIsIncompleteInstall":false,"MainGameAppName":"Sugar"}"#;
        let g = parse_manifest(game).unwrap_or_else(|| panic!("game parsed"));
        assert_eq!(g.name, "Rocket League");
        assert_eq!(
            g.launch_url,
            "com.epicgames.launcher://apps/9773aa1aa54f4f7b80e44bef04986cea%3A530145df28a24424923f5828cc9031a1%3ASugar?action=launch&silent=true"
        );
        let dlc = game.replace(r#""MainGameAppName":"Sugar""#, r#""MainGameAppName":"Other""#);
        assert_eq!(parse_manifest(&dlc), None);
        let engine = game.replace(r#""games","#, "");
        assert_eq!(parse_manifest(&engine), None);
        assert_eq!(parse_manifest("not json"), None);
    }
}
