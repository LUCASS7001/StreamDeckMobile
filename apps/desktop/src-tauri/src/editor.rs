//! Commands behind the PC editor: read and save the layout, list actions and apps, and
//! manage key icons. Everything the editor saves goes through the hub, so it is validated
//! and pushed to every phone at once.

use std::path::Path;

use sdm_actions::ActionMeta;
use sdm_core::Config;
use sdm_discovery::icons;
use serde::Serialize;
use tauri::http::{Request, Response, StatusCode};
use tauri::State;

use crate::AppState;

/// Largest picture accepted as a custom icon.
const MAX_PICTURE: usize = 8 * 1024 * 1024;

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> Config {
    (*state.hub.config()).clone()
}

/// Validates, saves and pushes the layout. The error text is shown in the editor.
#[tauri::command]
pub fn save_config(state: State<'_, AppState>, config: Config) -> Result<(), String> {
    state.hub.set_config(config).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn action_catalog(state: State<'_, AppState>) -> Vec<ActionMeta> {
    state.hub.registry.catalog()
}

/// Runs a key's action right now, from the editor ("Test" button).
#[tauri::command]
pub async fn test_key(state: State<'_, AppState>, button: String) -> Result<(), String> {
    state.hub.press(&button).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApp {
    pub name: String,
    /// Launch target with user folders written as %APPDATA% etc.
    pub target: String,
}

/// Every Start Menu shortcut, for the editor's app picker.
#[tauri::command]
pub async fn installed_apps() -> Vec<InstalledApp> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut apps: Vec<InstalledApp> = sdm_discovery::start_menu_shortcuts()
            .into_iter()
            .filter(|(name, _)| {
                let n = name.to_ascii_lowercase();
                !["uninstall", "readme", "help", "documentation", "release notes", "website", "faq"]
                    .iter()
                    .any(|w| n.contains(w))
            })
            .map(|(name, path)| InstalledApp { name, target: sdm_discovery::portable(&path) })
            .collect();
        apps.sort_by_key(|a| a.name.to_lowercase());
        apps.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
        apps
    })
    .await
    .unwrap_or_default()
}

/// Extracts the icon of an app, file or folder and returns its `src` for the config.
#[tauri::command]
pub async fn icon_from_target(state: State<'_, AppState>, target: String, name: String) -> Result<String, String> {
    let dir = state.hub.paths.icons();
    tauri::async_runtime::spawn_blocking(move || {
        icons::save_icon(Path::new(&sdm_discovery::expand_env(&target)), &dir, &name)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Stores a picture the user picked (PNG, JPEG, ...) as a key icon.
#[tauri::command]
pub async fn icon_from_picture(state: State<'_, AppState>, bytes: Vec<u8>, name: String) -> Result<String, String> {
    if bytes.len() > MAX_PICTURE {
        return Err("That picture is larger than 8 MB.".into());
    }
    let dir = state.hub.paths.icons();
    tauri::async_runtime::spawn_blocking(move || icons::save_picture(&bytes, &dir, &name))
        .await
        .map_err(|e| e.to_string())?
}

/// `sdm://localhost/user-icons/<name>.png` → the icon file, so the editor previews exactly
/// what the phone shows.
pub fn serve_icon(dir: &Path, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let name = req.uri().path().trim_start_matches('/').strip_prefix("user-icons/").unwrap_or_default();
    let found = icons::icon_mime(name).and_then(|mime| Some((mime, std::fs::read(dir.join(name)).ok()?)));
    let builder = Response::builder();
    match found {
        Some((mime, bytes)) => {
            builder.header("Content-Type", mime).header("Cache-Control", "max-age=31536000, immutable").body(bytes)
        }
        None => builder.status(StatusCode::NOT_FOUND).body(Vec::new()),
    }
    .unwrap_or_else(|_| Response::new(Vec::new()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    id: &'static str,
    name: &'static str,
    found: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameCap {
    id: String,
    name: String,
    store: &'static str,
    /// Launch link (steam:// or com.epicgames.launcher://).
    url: String,
    /// Main exe file name, so the key can show "Running".
    process: Option<String>,
    /// Cover art served from the icon folder.
    cover: Option<String>,
}

/// What this PC can do, for the editor's Capabilities section: ready-made keys for games,
/// recent projects and the dev tools that are installed.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    tools: Vec<Tool>,
    obs: sdm_obs::Link,
    games: Vec<GameCap>,
    projects: Vec<sdm_discovery::Project>,
}

#[tauri::command]
pub async fn capabilities(state: State<'_, AppState>) -> Result<Capabilities, String> {
    let obs = state.obs.link();
    let icons_dir = state.hub.paths.icons();
    tauri::async_runtime::spawn_blocking(move || {
        let tools = [
            ("git", "Git"),
            ("node", "Node.js"),
            ("npm", "npm"),
            ("pnpm", "pnpm"),
            ("cargo", "Rust (cargo)"),
            ("python", "Python"),
            ("docker", "Docker"),
            ("code", "VS Code"),
            ("cursor", "Cursor"),
        ]
        .into_iter()
        .map(|(id, name)| Tool { id, name, found: sdm_discovery::on_path(id).is_some() })
        .collect();
        let mut games: Vec<GameCap> = sdm_discovery::steam_games()
            .into_iter()
            .map(|g| {
                let id = format!("steam-{}", g.app_id);
                GameCap {
                    cover: g.cover.as_ref().and_then(|c| icons::save_cover(c, &icons_dir, &format!("{id}-cover")).ok()),
                    process: g.main_exe().and_then(|e| e.file_name().map(|n| n.to_string_lossy().into_owned())),
                    url: format!("steam://rungameid/{}", g.app_id),
                    name: g.name,
                    store: "steam",
                    id,
                }
            })
            .collect();
        games.extend(sdm_discovery::epic_games().into_iter().map(|g| GameCap {
            id: format!("epic-{}", icons::slug(&g.app_name)),
            process: g.exe.as_ref().and_then(|e| e.file_name().map(|n| n.to_string_lossy().into_owned())),
            url: g.launch_url,
            name: g.name,
            store: "epic",
            cover: None,
        }));
        Capabilities { tools, obs, games, projects: sdm_discovery::recent_projects(12) }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Long-press panels for app keys: for each key's action, the keys of its panel as editor
/// drafts (label, Arabic label, icon, action). Empty when the key is not an app or there is
/// no program to talk to.
/// OBS gets its live scene list and audio source names when it is connected. `fit` is the
/// number of cells a panel has in the key's mode.
#[tauri::command]
pub fn app_panels(
    actions: Vec<sdm_core::ActionSpec>,
    fit: Option<usize>,
    state: State<'_, AppState>,
) -> Vec<Vec<serde_json::Value>> {
    let obs = state.obs.state();
    let fit = fit.unwrap_or(15);
    actions
        .iter()
        .map(|a| {
            let Some(process) = sdm_discovery::process_of(a) else { return Vec::new() };
            let keys = if sdm_discovery::is_obs(&process) && obs.link == sdm_obs::Link::Connected {
                sdm_discovery::obs_panel(&obs.scenes, obs.mic.as_deref(), obs.desktop.as_deref(), fit)
            } else {
                sdm_discovery::panel_keys(&process)
            };
            keys.into_iter()
                .map(|k| {
                    serde_json::json!({
                        "label": k.label,
                        "i18n": { "ar": k.ar },
                        "icon": { "kind": "builtin", "name": k.icon },
                        "action": k.action,
                    })
                })
                .collect()
        })
        .collect()
}
