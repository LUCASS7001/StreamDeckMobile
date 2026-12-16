//! Auto-update from GitHub Releases. Only release builds made by the release workflow carry
//! the updater settings (public key and feed URL); other builds have no updater at all and
//! these commands report "no update".

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::UpdaterExt;

/// Whether this build was made with updater settings (decided once at start-up).
pub struct Updates(pub bool);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    notes: Option<String>,
}

#[tauri::command]
pub async fn check_update(app: AppHandle, updates: State<'_, Updates>) -> Result<Option<UpdateInfo>, String> {
    if !updates.0 {
        return Ok(None);
    }
    let updater = app.updater().map_err(|e| e.to_string())?;
    match updater.check().await {
        Ok(Some(u)) => {
            tracing::info!(version = %u.version, "an update is available");
            Ok(Some(UpdateInfo { version: u.version.clone(), notes: u.body.clone() }))
        }
        Ok(None) => Ok(None),
        // Offline or GitHub unreachable: not worth bothering the user.
        Err(e) => {
            tracing::warn!(error = %e, "update check failed");
            Ok(None)
        }
    }
}

/// Downloads, verifies (signature against the built-in public key), installs and restarts.
#[tauri::command]
pub async fn install_update(app: AppHandle, updates: State<'_, Updates>) -> Result<(), String> {
    if !updates.0 {
        return Err("This build does not update itself".into());
    }
    let update = app
        .updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or("You already have the latest version")?;
    tracing::info!(version = %update.version, "installing update");
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| format!("The update could not be installed: {e}"))?;
    if let Some(state) = app.try_state::<crate::AppState>() {
        state.shutdown();
    }
    app.restart();
}
