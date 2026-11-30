//! vinco & Game-Safe Cleaner — application library.

pub mod activity_logger;
pub mod commands;
pub mod error;
pub mod game_detector;
pub mod game_protection;
pub mod junk_cleaner;
pub mod junk_scanner;
pub mod known_lists;
pub mod optimization_engine;
pub mod paths;
pub mod process_manager;
pub mod ram_optimizer;
pub mod safety_manager;
pub mod service_manager;
pub mod settings;
pub mod startup_manager;
pub mod state;
pub mod system_monitor;
pub mod winutil;

use std::sync::{Arc, OnceLock};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WindowEvent};

use crate::activity_logger::LogCategory;
use crate::junk_cleaner::CleanRequest;
use crate::junk_scanner::Safety;
use crate::settings::AppPaths;
use crate::state::AppState;

static LOG_GUARD: OnceLock<tracing_appender::non_blocking::WorkerGuard> = OnceLock::new();

fn init_tracing(paths: &AppPaths) {
    let _ = std::fs::create_dir_all(&paths.logs_dir);
    let appender = tracing_appender::rolling::daily(&paths.logs_dir, "vinco.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let _ = LOG_GUARD.set(guard);
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,tao=warn,wry=warn".into());
    let _ = tracing_subscriber::fmt().with_env_filter(filter).with_writer(writer).with_ansi(false).try_init();
}

fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Startup tasks: detect games first (always), then the optional launch scan
/// and the optional GREEN-only automatic cleanup.
fn startup_tasks(app: tauri::AppHandle, st: Arc<AppState>) {
    std::thread::spawn(move || {
        st.detect_games();
        let s = st.settings();
        if !s.auto_scan_on_launch {
            return;
        }
        let (_, cfg) = st.profile();
        if cfg.pause_scans_while_gaming && !st.running_games().is_empty() {
            st.logger.info(LogCategory::Cleanup, "Automatic scan skipped", "A game is running", None);
            return;
        }
        let Ok(summary) = commands::run_scan(&app, &st) else { return };
        if s.automatic_cleanup && summary.totals.green > 0 {
            let ids: Vec<u64> = st
                .scan
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .map(|r| r.candidates.iter().filter(|c| c.safety == Safety::Green).map(|c| c.id).collect())
                .unwrap_or_default();
            let req = CleanRequest { scan_id: summary.scan_id, ids, approve_yellow: false };
            let _ = commands::run_cleanup(&app, &st, req);
        }
    });
}

pub fn run() {
    let paths = AppPaths::detect();
    init_tracing(&paths);
    let args: Vec<String> = std::env::args().collect();
    let launched_minimized = args.iter().any(|a| a == "--minimized");
    let elevated_relaunch = args.iter().any(|a| a == "--elevated");

    let state = Arc::new(AppState::new(paths));
    state.logger.info(
        LogCategory::System,
        "Application started",
        "vinco",
        Some(format!("Version {} · {}", env!("CARGO_PKG_VERSION"), if state.elevated { "administrator" } else { "standard user" })),
    );

    let mut builder = tauri::Builder::default();
    if !elevated_relaunch {
        // A second launch focuses the existing window instead of starting a copy.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)));
    }
    let start_state = state.clone();
    builder
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(move |app| {
            let open = MenuItem::with_id(app, "open", "Open vinco", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit])?;
            let mut tray = TrayIconBuilder::with_id("main-tray")
                .tooltip("vinco")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "open" => show_main(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        show_main(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            // `--minimized` is only passed by our own startup registration when
            // "start minimized" is enabled: the app then waits in the tray.
            if let Some(w) = app.get_webview_window("main") {
                if !launched_minimized {
                    let _ = w.show();
                }
            }
            startup_tasks(app.handle().clone(), start_state.clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let st = window.state::<Arc<AppState>>();
                if st.settings().minimize_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_dashboard,
            commands::get_system_stats,
            commands::get_processes,
            commands::get_services,
            commands::close_processes,
            commands::set_process_exclusion,
            commands::get_ram_analysis,
            commands::optimize_ram,
            commands::get_games,
            commands::scan_games,
            commands::set_game_protection,
            commands::add_manual_game,
            commands::remove_manual_game,
            commands::compute_game_size,
            commands::get_protected_paths,
            commands::start_junk_scan,
            commands::get_scan_summary,
            commands::get_scan_items,
            commands::get_candidate_ids,
            commands::clean_junk,
            commands::cancel_operation,
            commands::get_startup_entries,
            commands::set_startup_entry,
            commands::get_self_startup,
            commands::set_self_startup,
            commands::get_profiles,
            commands::set_profile,
            commands::update_custom_profile,
            commands::get_logs,
            commands::clear_logs,
            commands::get_settings,
            commands::update_settings,
            commands::restore_default_settings,
            commands::get_app_info,
            commands::restart_as_admin,
        ])
        .run(tauri::generate_context!())
        .expect("error while running vinco");
}
