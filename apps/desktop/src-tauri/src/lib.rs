//! The tray app: runs the deck server, shows the phone link + QR code, approves phones.

mod editor;
mod logs;
mod update;

use std::sync::Arc;

use sdm_actions::Registry;
use sdm_discovery::{default_config, Discovery};
use sdm_server::{ApprovedDevice, Hub, HubEvent, HubOptions, Identify, Paths, ServerStatus, TailscaleIdentify};
use sdm_tailscale::{PeerIdentity, Tailscale};
use serde::Serialize;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, UserAttentionType, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;

pub(crate) struct AppState {
    pub(crate) hub: Arc<Hub>,
    pub(crate) obs: Arc<sdm_obs::Obs>,
    stop: tokio::sync::watch::Sender<bool>,
}

impl AppState {
    /// Stops the server so the port is free for the next instance (quit, update restart).
    pub(crate) fn shutdown(&self) {
        let _ = self.stop.send(true);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UiState {
    version: &'static str,
    status: ServerStatus,
    qr_svg: Option<String>,
    devices: Vec<ApprovedDevice>,
    pending: Vec<PeerIdentity>,
    clients: usize,
    config_path: String,
    modes: Vec<ModeSummary>,
    autostart: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModeSummary {
    id: String,
    name: String,
    accent: String,
    keys: usize,
    active: bool,
}

fn qr_svg(url: &str) -> Option<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::new(url.as_bytes()).ok()?;
    Some(
        code.render::<svg::Color>()
            .min_dimensions(200, 200)
            .quiet_zone(false)
            .dark_color(svg::Color("#000000"))
            .light_color(svg::Color("#ffffff"))
            .build(),
    )
}

#[tauri::command]
fn get_state(app: AppHandle, state: State<'_, AppState>) -> UiState {
    let hub = &state.hub;
    let status = hub.status();
    let cfg = hub.config();
    UiState {
        version: env!("CARGO_PKG_VERSION"),
        qr_svg: status.url.as_deref().and_then(qr_svg),
        status,
        devices: hub.devices(),
        pending: hub.pending(),
        clients: hub.clients(),
        config_path: hub.paths.config().display().to_string(),
        modes: cfg
            .modes
            .iter()
            .map(|m| ModeSummary {
                id: m.id.clone(),
                name: m.name.clone(),
                accent: m.accent.clone(),
                keys: m.pages.iter().map(|p| p.buttons.len()).sum(),
                active: m.id == cfg.active_mode,
            })
            .collect(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
    }
}

#[tauri::command]
fn approve(state: State<'_, AppState>, node_id: String) -> bool {
    state.hub.approve(&node_id)
}

#[tauri::command]
fn deny(state: State<'_, AppState>, node_id: String) -> bool {
    state.hub.deny(&node_id)
}

#[tauri::command]
fn revoke(state: State<'_, AppState>, node_id: String) {
    state.hub.revoke(&node_id);
}

#[tauri::command]
fn set_mode(state: State<'_, AppState>, mode: String) -> Result<(), String> {
    state.hub.set_mode(&mode).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_config(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    app.opener().open_path(state.hub.paths.config().display().to_string(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_folder(app: AppHandle, state: State<'_, AppState>, which: String) -> Result<(), String> {
    let dir = match which.as_str() {
        "logs" => state.hub.paths.logs(),
        _ => state.hub.paths.root.clone(),
    };
    app.opener().open_path(dir.display().to_string(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn copy_text(app: AppHandle, text: String) -> Result<(), String> {
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_autostart(app: AppHandle, on: bool) -> Result<bool, String> {
    let l = app.autolaunch();
    if on { l.enable() } else { l.disable() }.map_err(|e| e.to_string())?;
    l.is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
fn recent_logs(state: State<'_, AppState>) -> Vec<logs::LogLine> {
    logs::tail(&state.hub.paths.logs(), 300)
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Stream Deck Mobile", true, None::<&str>)?;
    let copy = MenuItem::with_id(app, "copy", "Copy phone link", true, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        "Start with Windows",
        true,
        app.autolaunch().is_enabled().unwrap_or(false),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &copy, &sep, &autostart, &PredefinedMenuItem::separator(app)?, &quit])?;
    let autostart_item = autostart.clone();
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Stream Deck Mobile")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "copy" => {
                if let Some(url) = app.state::<AppState>().hub.status().url {
                    let _ = app.clipboard().write_text(url);
                }
            }
            "autostart" => {
                let l = app.autolaunch();
                let on = !l.is_enabled().unwrap_or(false);
                let _ = if on { l.enable() } else { l.disable() };
                let _ = autostart_item.set_checked(l.is_enabled().unwrap_or(false));
                let _ = app.emit("autostart", on);
            }
            "quit" => {
                app.state::<AppState>().shutdown();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

pub fn run() {
    let Some(paths) = Paths::default_location() else {
        eprintln!("Stream Deck Mobile could not find your AppData folder.");
        return;
    };
    let _log_guard = logs::init(&paths.logs());
    sdm_server::init_tls();
    let first_run = !paths.config().exists();
    let start_hidden = std::env::args().any(|a| a == "--hidden");
    tracing::info!(version = env!("CARGO_PKG_VERSION"), first_run, "starting");

    let icon_dir = paths.icons();
    let context = tauri::generate_context!();
    // Only release builds from the release workflow carry updater settings.
    let updates = context.config().plugins.0.contains_key("updater");
    let mut builder = tauri::Builder::default();
    if updates {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    let result = builder
        .manage(update::Updates(updates))
        .register_uri_scheme_protocol("sdm", move |_ctx, req| editor::serve_icon(&icon_dir, &req))
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(move |app| {
            let handle = app.handle().clone();
            let ts = Tailscale::locate();
            if let Err(e) = &ts {
                tracing::error!(error = %e, "Tailscale not found");
            }
            let identify: Arc<dyn Identify> = Arc::new(Arc::new(match &ts {
                Ok(ts) => TailscaleIdentify::new(ts.clone()),
                Err(_) => TailscaleIdentify::new_unavailable(),
            }));
            let icons = paths.icons();
            let rt = tauri::async_runtime::block_on(async { tokio::runtime::Handle::current() });
            let obs = sdm_obs::Obs::spawn(rt);
            let mut registry = Registry::with_builtins();
            sdm_obs::register(&mut registry, &obs);
            sdm_live::register(&mut registry);
            let hub = Hub::open(
                paths.clone(),
                registry,
                Arc::from(sdm_actions::platform::native()),
                identify,
                HubOptions::default(),
                move || {
                    let mut found = Discovery::scan();
                    found.extract_icons(&icons);
                    default_config(&found)
                },
            );
            let (stop, stop_rx) = tokio::sync::watch::channel(false);
            app.manage(AppState { hub: hub.clone(), obs: obs.clone(), stop });

            // Server, file watcher and toggle poller live on Tauri's tokio runtime.
            let server_hub = hub.clone();
            tauri::async_runtime::spawn(async move {
                let _watcher = sdm_server::spawn_config_watcher(server_hub.clone());
                server_hub.spawn_toggle_poller();
                server_hub.spawn_context_loop();
                obs.on_change(server_hub.live_notifier("obs."));
                obs.on_levels(server_hub.meter_notifier());
                // Where games live, so smart switching and the Gaming mode know when one is running.
                let games_hub = server_hub.clone();
                tokio::task::spawn_blocking(move || games_hub.set_game_dirs(sdm_discovery::game_dirs()));
                match ts {
                    Ok(ts) => sdm_server::run(server_hub, ts, stop_rx).await,
                    Err(e) => {
                        server_hub.set_status(ServerStatus {
                            state: "error".into(),
                            url: None,
                            message: Some(e.to_string()),
                            tailscale_version: None,
                            tailscale_version_ok: true,
                        });
                        let mut stop_rx = stop_rx;
                        let _ = stop_rx.changed().await;
                    }
                }
            });

            // Hub events → the window (and pull the window forward for pairing requests).
            let events_hub = hub.clone();
            let events_app = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut rx = events_hub.subscribe_events();
                loop {
                    match rx.recv().await {
                        Ok(ev) => {
                            if matches!(ev, HubEvent::PairingRequest { .. }) {
                                show_main(&events_app);
                                if let Some(w) = events_app.get_webview_window("main") {
                                    let _ = w.request_user_attention(Some(UserAttentionType::Critical));
                                }
                            }
                            let _ = events_app.emit("hub", &ev);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(_) => break,
                    }
                }
            });

            build_tray(&handle)?;
            // Dev builds never register themselves to start with Windows.
            if first_run && !cfg!(debug_assertions) {
                if let Err(e) = handle.autolaunch().enable() {
                    tracing::warn!(error = %e, "could not enable start with Windows");
                }
            }
            if !start_hidden {
                show_main(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the deck running in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            approve,
            deny,
            revoke,
            set_mode,
            open_config,
            open_folder,
            copy_text,
            set_autostart,
            recent_logs,
            editor::get_config,
            editor::save_config,
            editor::action_catalog,
            editor::capabilities,
            editor::app_panels,
            editor::test_key,
            editor::installed_apps,
            editor::icon_from_target,
            editor::icon_from_picture,
            update::check_update,
            update::install_update
        ])
        .run(context);
    if let Err(e) = result {
        tracing::error!(error = %e, "the app failed to start");
    }
}
