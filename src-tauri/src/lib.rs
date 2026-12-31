pub mod api;
pub mod auto_launch;
pub mod commands;
pub mod config;
pub mod db;
pub mod i18n;
pub mod services;
pub mod time;

use config::Config;
use db::{init_db, init_stats_db};
use sqlx::SqlitePool;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, LogicalSize, Manager, Size, WebviewWindow};

// Type wrappers for Tauri state
pub struct LogDb(pub SqlitePool);
pub struct StatsDb(pub SqlitePool);

#[derive(Clone)]
pub struct GatewayRuntimeSnapshot {
    pub status: &'static str,
    pub error_message: Option<String>,
    pub error_code: Option<&'static str>,
    pub started_at: Option<Instant>,
}

pub struct GatewayRuntimeState {
    snapshot: RwLock<GatewayRuntimeSnapshot>,
}

impl Default for GatewayRuntimeState {
    fn default() -> Self {
        Self {
            snapshot: RwLock::new(GatewayRuntimeSnapshot {
                status: "starting",
                error_message: None,
                error_code: None,
                started_at: None,
            }),
        }
    }
}

impl GatewayRuntimeState {
    pub fn snapshot(&self) -> GatewayRuntimeSnapshot {
        self.snapshot
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn set_running(&self) {
        *self
            .snapshot
            .write()
            .unwrap_or_else(|error| error.into_inner()) = GatewayRuntimeSnapshot {
            status: "running",
            error_message: None,
            error_code: None,
            started_at: Some(Instant::now()),
        };
    }

    fn set_error(&self, error_code: &'static str, error_message: String) {
        *self
            .snapshot
            .write()
            .unwrap_or_else(|error| error.into_inner()) = GatewayRuntimeSnapshot {
            status: "error",
            error_message: Some(error_message),
            error_code: Some(error_code),
            started_at: None,
        };
    }
}

pub struct WindowBehaviorState {
    minimize_to_tray_on_close: AtomicBool,
    exit_requested: AtomicBool,
}

impl Default for WindowBehaviorState {
    fn default() -> Self {
        Self {
            minimize_to_tray_on_close: AtomicBool::new(true),
            exit_requested: AtomicBool::new(false),
        }
    }
}

impl WindowBehaviorState {
    pub fn set_minimize_to_tray_on_close(&self, value: bool) {
        self.minimize_to_tray_on_close
            .store(value, Ordering::Relaxed);
    }

    pub fn minimize_to_tray_on_close(&self) -> bool {
        self.minimize_to_tray_on_close.load(Ordering::Relaxed)
    }

    pub fn request_exit(&self) -> bool {
        !self.exit_requested.swap(true, Ordering::SeqCst)
    }
}

pub fn set_minimize_to_tray_on_close(app: &tauri::AppHandle, value: bool) {
    app.state::<WindowBehaviorState>()
        .set_minimize_to_tray_on_close(value);
}

fn show_main_window(window: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    let _ = window.set_skip_taskbar(false);
    // tao 的 set_focus 在窗口最小化时是空操作，必须先 unminimize 使其脱离最小化状态，
    // set_focus 内部的强前台逻辑（含抢占前台权限）才能生效。
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

fn request_app_exit(app: &AppHandle) {
    if !app.state::<WindowBehaviorState>().request_exit() {
        return;
    }

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        app.exit(0);
    });
}

/// 托盘图标 id：语言切换时需要按 id 寻回托盘以重建菜单
pub const TRAY_ID: &str = "main";

fn build_tray_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let show_item = MenuItemBuilder::with_id("show", i18n::t("tray.show", &[])).build(app)?;
    let quit_item = MenuItemBuilder::with_id("quit", i18n::t("tray.quit", &[])).build(app)?;
    MenuBuilder::new(app)
        .items(&[&show_item, &quit_item])
        .build()
}

/// 按当前语言重建托盘菜单（语言切换时调用）
pub fn rebuild_tray_menu(app: &AppHandle) {
    let menu = match build_tray_menu(app) {
        Ok(menu) => menu,
        Err(error) => {
            tracing::warn!("Failed to build tray menu: {}", error);
            return;
        }
    };

    let id = tauri::tray::TrayIconId::from(TRAY_ID);
    if let Some(tray) = app.tray_by_id(&id) {
        if let Err(error) = tray.set_menu(Some(menu)) {
            tracing::warn!("Failed to update tray menu: {}", error);
        }
    }
}

fn valid_window_logical_size(width: f64, height: f64) -> Option<(f64, f64)> {
    if width.is_finite() && height.is_finite() && width >= 320.0 && height >= 240.0 {
        Some((width, height))
    } else {
        None
    }
}

fn startup_window_size(settings: &db::models::GatewaySettings) -> Option<Size> {
    let (width, height) =
        valid_window_logical_size(settings.window_width?, settings.window_height?)?;
    Some(Size::Logical(LogicalSize { width, height }))
}

async fn save_window_logical_size(db: SqlitePool, width: f64, height: f64) {
    let Some((width, height)) = valid_window_logical_size(width, height) else {
        return;
    };

    if let Err(e) = sqlx::query(
        "UPDATE gateway_settings SET window_width = ?, window_height = ?, updated_at = ? WHERE id = 1",
    )
    .bind(width)
    .bind(height)
    .bind(crate::time::now_timestamp())
    .execute(&db)
    .await
    {
        tracing::warn!("Failed to save window size: {}", e);
    }
}

impl std::ops::Deref for LogDb {
    type Target = SqlitePool;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::Deref for StatsDb {
    type Target = SqlitePool;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let config = Config::default();

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(WindowBehaviorState::default())
        .manage(GatewayRuntimeState::default())
        .manage(services::updater::UpdateDownloadState::default())
        .setup(move |app| {
            let base_config = config.clone();
            services::updater::cleanup_update_cache();

            // Initialize database
            let db_path = base_config.database.path.clone();
            let log_db_path = base_config.database.log_path.clone();
            let stats_db_path = base_config.database.stats_path.clone();

            let startup_settings = tauri::async_runtime::block_on(async {
                // Ensure data directory exists
                if let Some(parent) = db_path.parent() {
                    std::fs::create_dir_all(parent).ok();
                }

                let db = match init_db(&db_path).await {
                    Ok(db) => db,
                    Err(e) => {
                        tracing::error!("Failed to init database: {}", e);
                        std::process::exit(1);
                    }
                };
                let log_db = match init_db(&log_db_path).await {
                    Ok(db) => db,
                    Err(e) => {
                        tracing::error!("Failed to init log database: {}", e);
                        std::process::exit(1);
                    }
                };
                let stats_db = match init_stats_db(&stats_db_path).await {
                    Ok(db) => db,
                    Err(e) => {
                        tracing::error!("Failed to init stats database: {}", e);
                        std::process::exit(1);
                    }
                };

                app.manage(db.clone());
                app.manage(LogDb(log_db.clone()));
                app.manage(StatsDb(stats_db.clone()));

                // Resolve UI language from settings (auto → system locale) before
                // anything user-visible is produced (tray menu, gateway errors).
                crate::i18n::init_from_db(&db).await;

                let startup_settings = sqlx::query_as::<_, db::models::GatewaySettings>(
                    "SELECT debug_log, log_detail_mode, launch_on_startup, silent_startup, minimize_to_tray_on_close, gateway_host, gateway_port, window_width, window_height, update_auto_check, update_accel_enabled, update_accel_prefix, max_request_body_mb FROM gateway_settings WHERE id = 1",
                )
                .fetch_one(&db)
                .await
                .unwrap_or(db::models::GatewaySettings {
                    debug_log: 0,
                    log_detail_mode: "failure_only".to_string(),
                    launch_on_startup: 0,
                    silent_startup: 0,
                    minimize_to_tray_on_close: 1,
                    gateway_host: "127.0.0.1".to_string(),
                    gateway_port: 7788,
                    window_width: None,
                    window_height: None,
                    update_auto_check: 1,
                    update_accel_enabled: 1,
                    update_accel_prefix: "https://gh-proxy.com/".to_string(),
                    max_request_body_mb: config::DEFAULT_MAX_REQUEST_BODY_MB,
                });

                let config = base_config.clone().with_stored_server(
                    &startup_settings.gateway_host,
                    startup_settings.gateway_port,
                );
                app.manage(config.clone());

                let app_handle = app.handle().clone();
                services::scheduler::start_scheduler(
                    db.clone(),
                    log_db.clone(),
                    app_handle.clone(),
                );
                services::pricing::start_background_sync(db.clone());

                let redaction = match services::redaction::RedactionRuntime::load(&db).await {
                    Ok(runtime) => Arc::new(runtime),
                    Err(e) => {
                        tracing::warn!(error = %e, "Failed to load redaction runtime, starting with empty rules");
                        Arc::new(services::redaction::RedactionRuntime::default())
                    }
                };
                app.manage(redaction.clone());

                let addr = config.bind_addr();

                tokio::spawn(async move {
                    let runtime_app_handle = app_handle.clone();
                    let http_client = reqwest::Client::builder()
                        .pool_max_idle_per_host(10)
                        .pool_idle_timeout(std::time::Duration::from_secs(45))
                        .tcp_keepalive(std::time::Duration::from_secs(30))
                        .connect_timeout(std::time::Duration::from_secs(15))
                        .build()
                        .unwrap_or_default();

                    let state = api::AppState {
                        db,
                        log_db,
                        stats_db,
                        app_handle,
                        http_client,
                        redaction,
                    };

                    let router = api::create_router(state);

                    let listener = match tokio::net::TcpListener::bind(&addr).await {
                        Ok(listener) => {
                            tracing::info!("Gateway HTTP server listening on {}", addr);
                            listener
                        }
                        Err(e) => {
                            tracing::error!("Failed to listen on {}: {}", addr, e);
                            runtime_app_handle
                                .state::<GatewayRuntimeState>()
                                .set_error("bind_failed", e.to_string());
                            if let Some(window) = runtime_app_handle.get_webview_window("main") {
                                show_main_window(&window);
                            }
                            return;
                        }
                    };

                    runtime_app_handle
                        .state::<GatewayRuntimeState>()
                        .set_running();

                    if let Err(e) = axum::serve(listener, router).await {
                        tracing::error!("Gateway service stopped unexpectedly: {}", e);
                        runtime_app_handle
                            .state::<GatewayRuntimeState>()
                            .set_error("serve_stopped", e.to_string());
                        if let Some(window) = runtime_app_handle.get_webview_window("main") {
                            show_main_window(&window);
                        }
                    }
                });

                startup_settings
            });

            app.state::<WindowBehaviorState>()
                .set_minimize_to_tray_on_close(startup_settings.minimize_to_tray_on_close != 0);

            // Setup tray icon with menu
            let menu = build_tray_menu(app.handle())?;

            // Get default app icon for tray
            let icon = match app.default_window_icon().cloned() {
                Some(icon) => icon,
                None => {
                    tracing::error!("Failed to get default window icon");
                    std::process::exit(1);
                }
            };

            let _tray = TrayIconBuilder::with_id(TRAY_ID)
                .icon(icon)
                .tooltip("CCG Gateway")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            show_main_window(&window);
                        }
                    }
                    "quit" => {
                        request_app_exit(app);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click {
                        button: tauri::tray::MouseButton::Left,
                        button_state: tauri::tray::MouseButtonState::Up,
                        ..
                    } => {
                        if let Some(window) = tray.app_handle().get_webview_window("main") {
                            show_main_window(&window);
                        }
                    }
                    _ => {}
                })
                .build(app)?;

            // Apply startup visibility after creating the tray so silent startup remains reachable.
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(target_os = "linux")]
                let _ = window.set_decorations(false);

                if let Some(size) = startup_window_size(&startup_settings) {
                    if let Err(e) = window.set_size(size) {
                        tracing::warn!("Failed to restore window size: {}", e);
                    } else {
                        let _ = window.center();
                    }
                }

                let gateway_failed = app
                    .state::<GatewayRuntimeState>()
                    .snapshot()
                    .status
                    == "error";
                if startup_settings.silent_startup != 0 && !gateway_failed {
                    let _ = window.hide();
                    #[cfg(target_os = "windows")]
                    let _ = window.set_skip_taskbar(true);
                } else {
                    show_main_window(&window);
                }
            }

            // Handle window close event according to the persisted window behavior setting.
            if let Some(window) = app.get_webview_window("main") {
                let app_handle = app.handle().clone();
                let db = app.state::<SqlitePool>().inner().clone();
                let resize_seq = Arc::new(AtomicU64::new(0));
                let window_clone = window.clone();
                let window_for_events = window.clone();
                window.on_window_event(move |event| {
                    match event {
                        tauri::WindowEvent::Resized(size) => {
                            if window_for_events.is_maximized().unwrap_or(false) {
                                return;
                            }

                            let scale_factor = window_for_events.scale_factor().unwrap_or(1.0);
                            let width = size.width as f64 / scale_factor;
                            let height = size.height as f64 / scale_factor;
                            let seq = resize_seq.fetch_add(1, Ordering::SeqCst) + 1;
                            let db = db.clone();
                            let resize_seq = resize_seq.clone();
                            tauri::async_runtime::spawn(async move {
                                tokio::time::sleep(Duration::from_millis(350)).await;
                                if resize_seq.load(Ordering::SeqCst) == seq {
                                    save_window_logical_size(db, width, height).await;
                                }
                            });
                        }
                        tauri::WindowEvent::CloseRequested { api, .. } => {
                            if app_handle
                                .state::<WindowBehaviorState>()
                                .minimize_to_tray_on_close()
                            {
                                let _ = window_clone.hide();
                                #[cfg(target_os = "windows")]
                                let _ = window_clone.set_skip_taskbar(true);
                                api.prevent_close();
                            }
                        }
                        _ => {}
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::agent_commands::get_agents,
            commands::agent_commands::get_agent_definition_errors,
            commands::agent_commands::get_agent_diagnostics,
            commands::agent_commands::validate_config_content,
            commands::provider_commands::get_providers,
            commands::provider_commands::get_provider_profiles,
            commands::provider_commands::create_provider_profile,
            commands::provider_commands::rename_provider_profile,
            commands::provider_commands::delete_provider_profile,
            commands::provider_commands::get_provider,
            commands::provider_commands::create_provider,
            commands::provider_commands::update_provider,
            commands::provider_commands::delete_provider,
            commands::provider_commands::reorder_providers,
            commands::provider_commands::reset_provider_failures,
            commands::provider_commands::test_provider_models,
            commands::pricing_commands::get_price_sync_status,
            commands::pricing_commands::sync_model_prices,
            commands::pricing_commands::get_model_price_catalog,
            commands::pricing_commands::get_model_price_overrides,
            commands::pricing_commands::save_model_price_override,
            commands::pricing_commands::delete_model_price_override,
            commands::model_sync_commands::get_provider_models,
            commands::model_sync_commands::sync_provider_models,
            commands::model_sync_commands::sync_all_provider_models,
            commands::model_sync_commands::add_provider_manual_model,
            commands::model_sync_commands::delete_provider_model,
            commands::scheduled_task_commands::get_scheduled_tasks,
            commands::scheduled_task_commands::get_scheduled_task,
            commands::scheduled_task_commands::create_scheduled_task,
            commands::scheduled_task_commands::update_scheduled_task,
            commands::scheduled_task_commands::delete_scheduled_task,
            commands::scheduled_task_commands::run_scheduled_task_now,
            commands::scheduled_task_commands::get_scheduled_task_runs,
            commands::scheduled_task_commands::get_scheduled_task_run_items,
            commands::settings_commands::get_gateway_settings,
            commands::settings_commands::update_gateway_settings,
            commands::settings_commands::validate_gateway_bind,
            commands::settings_commands::get_timeout_settings,
            commands::settings_commands::update_timeout_settings,
            commands::settings_commands::get_cli_settings,
            commands::settings_commands::get_profile_settings_status,
            commands::settings_commands::ensure_profile_settings,
            commands::settings_commands::update_cli_settings,
            commands::settings_commands::get_ui_locale,
            commands::settings_commands::set_ui_language,
            commands::redaction_commands::get_redaction_config,
            commands::redaction_commands::set_redaction_enabled,
            commands::redaction_commands::update_redaction_rule,
            commands::redaction_commands::save_custom_redaction_rules,
            commands::redaction_commands::test_redaction,
            commands::log_commands::get_request_logs,
            commands::log_commands::get_request_log_detail,
            commands::log_commands::clear_request_logs,
            commands::log_commands::clear_request_detail_files,
            commands::log_commands::clear_old_request_logs,
            commands::log_commands::clear_old_request_detail_files,
            commands::log_commands::get_system_logs,
            commands::log_commands::clear_system_logs,
            commands::system_commands::get_system_status,
            commands::system_commands::update_bootstrap_settings,
            commands::system_commands::close_app,
            commands::system_commands::toggle_devtools,
            commands::mcp_commands::get_mcps,
            commands::mcp_commands::get_mcp,
            commands::mcp_commands::create_mcp,
            commands::mcp_commands::update_mcp,
            commands::mcp_commands::toggle_mcp_cli,
            commands::mcp_commands::delete_mcp,
            commands::prompt_commands::get_prompts,
            commands::prompt_commands::get_prompt,
            commands::prompt_commands::create_prompt,
            commands::prompt_commands::update_prompt,
            commands::prompt_commands::toggle_prompt_cli,
            commands::prompt_commands::delete_prompt,
            commands::skill_commands::get_skill_repos,
            commands::skill_commands::add_skill_repo,
            commands::skill_commands::remove_skill_repo,
            commands::skill_commands::discover_repo_skills,
            commands::skill_commands::reinstall_skill_repo,
            commands::skill_commands::install_skill,
            commands::skill_commands::reinstall_skill,
            commands::skill_commands::uninstall_skill,
            commands::skill_commands::get_installed_skills,
            commands::skill_commands::get_skill_shared_groups,
            commands::skill_commands::toggle_skill_cli,
            commands::skill_commands::get_skill_favorites,
            commands::skill_commands::add_skill_favorite,
            commands::skill_commands::toggle_installed_skill_favorite,
            commands::skill_commands::remove_skill_favorite,
            commands::skill_commands::install_favorite_skill,
            commands::skill_commands::reinstall_favorite_skill,
            commands::stats_commands::clear_stats_data,
            commands::stats_commands::get_provider_stats,
            commands::stats_commands::get_advanced_stats,
            commands::session_commands::get_session_projects,
            commands::session_commands::get_project_sessions,
            commands::session_commands::get_session_messages,
            commands::session_commands::delete_session,
            commands::session_commands::delete_project,
            commands::backup_commands::get_webdav_settings,
            commands::backup_commands::update_webdav_settings,
            commands::backup_commands::test_webdav_connection,
            commands::backup_commands::export_to_local_path,
            commands::backup_commands::import_from_local,
            commands::backup_commands::export_to_webdav,
            commands::backup_commands::list_webdav_backups,
            commands::backup_commands::import_from_webdav,
            commands::backup_commands::delete_webdav_backup,
            commands::update_commands::get_update_settings,
            commands::update_commands::update_update_settings,
            commands::update_commands::check_for_updates,
            commands::update_commands::download_update,
            commands::update_commands::cancel_update_download,
            commands::update_commands::install_update,
            commands::update_commands::take_update_result,
            commands::credential_commands::get_credentials,
            commands::credential_commands::get_credential,
            commands::credential_commands::create_credential,
            commands::credential_commands::update_credential,
            commands::credential_commands::delete_credential,
            commands::credential_commands::reorder_credentials,
            commands::credential_commands::read_cli_credential,
            commands::credential_commands::write_credential_config,
            commands::credential_commands::get_cli_mode,
            commands::credential_commands::set_cli_mode,
            commands::credential_commands::set_dashboard_cli_mode,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            tracing::error!("Failed to run tauri application: {}", e);
            std::process::exit(1);
        });
}
