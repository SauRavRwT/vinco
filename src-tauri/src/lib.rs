//! vinco & Game-Safe Cleaner — application library.

pub mod activity_logger;
pub mod commands;
pub mod empty_folders;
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
pub mod registry_cleaner;
pub mod safety_manager;
pub mod service_manager;
pub mod settings;
pub mod startup_manager;
pub mod state;
pub mod system_monitor;
pub mod winutil;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, RunEvent, WebviewWindowBuilder, WindowEvent};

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

/// How long a window closed to the tray keeps its UI loaded. Reopening within
/// this time is instant; afterwards the WebView processes are released.
const UNLOAD_AFTER: Duration = Duration::from_secs(120);

/// The window is shown by the UI itself once it is drawn. If that message never
/// arrives the window must still appear.
const SHOW_FALLBACK: Duration = Duration::from_secs(4);

static OPENING: AtomicBool = AtomicBool::new(false);
/// Bumped whenever the window is shown or hidden, so a pending unload can tell
/// that it is out of date.
static VISIBILITY: AtomicU64 = AtomicU64::new(0);

fn show_main(app: &tauri::AppHandle) {
    if app.state::<Arc<AppState>>().handed_over.load(Ordering::SeqCst) {
        return;
    }
    let ticket = VISIBILITY.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    if OPENING.swap(true, Ordering::SeqCst) {
        return;
    }
    // Creating a WebView from an event handler deadlocks on Windows.
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = open_main(&app, ticket) {
            tracing::error!("could not open the window: {e}");
        }
        OPENING.store(false, Ordering::SeqCst);
    });
}

fn open_main(app: &tauri::AppHandle, ticket: u64) -> tauri::Result<()> {
    let st = app.state::<Arc<AppState>>().inner().clone();
    let config = app.config().app.windows.first().cloned().unwrap_or_default();
    let mut builder = WebviewWindowBuilder::from_config(app, &config)?;
    if let Some(root) = AppPaths::custom_root() {
        builder = builder.data_directory(root.join("webview"));
    }
    let window = builder.build()?;
    std::thread::spawn(move || {
        std::thread::sleep(SHOW_FALLBACK);
        // Not when the user already closed it to the tray again.
        if VISIBILITY.load(Ordering::SeqCst) == ticket && !window.is_visible().unwrap_or(true) {
            let _ = window.show();
        }
    });
    // Games must be known before anything is optimized. Commands check this
    // too; starting now means the dashboard is complete sooner.
    std::thread::spawn(move || st.ensure_games_scanned());
    Ok(())
}

/// Close to the tray. The UI is what uses memory, so it is unloaded: at once in
/// low-resource mode, otherwise when the window stays closed for a while.
fn hide_to_tray(window: &tauri::Window) {
    let _ = window.hide();
    let ticket = VISIBILITY.fetch_add(1, Ordering::SeqCst) + 1;
    let app = window.app_handle().clone();
    std::thread::spawn(move || {
        let st = app.state::<Arc<AppState>>().inner().clone();
        std::thread::sleep(if st.low_resource() { Duration::ZERO } else { UNLOAD_AFTER });
        // A running scan or cleanup reports to the open UI; let it finish.
        while st.is_busy() && VISIBILITY.load(Ordering::SeqCst) == ticket {
            std::thread::sleep(Duration::from_secs(2));
        }
        if VISIBILITY.load(Ordering::SeqCst) != ticket {
            return;
        }
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.destroy();
        }
        st.release_memory();
    });
}

/// Startup tasks: the optional launch scan (after detecting games) and the
/// optional GREEN-only automatic cleanup. Low-resource mode does none of this;
/// everything then happens when the user asks for it.
fn startup_tasks(app: tauri::AppHandle, st: Arc<AppState>) {
    if st.elevated {
        // Earlier versions registered a `Run` value, which Windows no longer
        // starts now that the app requires administrator rights: move it to
        // the sign-in task.
        let st = st.clone();
        std::thread::spawn(move || {
            let legacy = startup_manager::self_status(&startup_manager::SelfStartupKeys::default());
            if legacy.registered {
                if let Err(e) = commands::apply_self_startup(&st, true, legacy.minimized) {
                    tracing::warn!("could not move launch-at-startup to a scheduled task: {e}");
                }
            }
        });
    }
    let s = st.settings();
    if !s.auto_scan_on_launch || st.low_resource() {
        return;
    }
    std::thread::spawn(move || {
        st.ensure_games_scanned();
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

/// Background loop for profiles with automatic optimization. Checking memory
/// use is cheap; processes are only read once the profile's limit is reached.
/// A profile change is checked at once.
fn auto_optimizer(app: tauri::AppHandle, st: Arc<AppState>) {
    std::thread::spawn(move || loop {
        let interval = if st.low_resource() { 60 } else { 20 };
        for _ in 0..interval {
            if st.auto_kick.swap(false, Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        if st.handed_over.load(Ordering::SeqCst) {
            return;
        }
        let pass = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| commands::auto_optimize_pass(&app, &st)));
        if pass.is_err() {
            tracing::error!("automatic RAM optimization failed");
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
    if !elevated_relaunch && AppPaths::custom_root().is_none() {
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
            // "start minimized" is enabled: the app then waits in the tray and
            // loads no UI at all until it is opened.
            if !launched_minimized {
                show_main(app.handle());
            }
            startup_tasks(app.handle().clone(), start_state.clone());
            auto_optimizer(app.handle().clone(), start_state.clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let st = window.state::<Arc<AppState>>();
                if st.settings().minimize_to_tray {
                    api.prevent_close();
                    hide_to_tray(window);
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
            commands::scan_registry,
            commands::get_registry_scan,
            commands::clean_registry,
            commands::get_registry_backups,
            commands::restore_registry_backup,
            commands::get_accent_palette,
            commands::set_window_appearance,
            commands::ui_ready,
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
        .build(tauri::generate_context!())
        .expect("error while running vinco")
        .run(|app, event| {
            // Unloading the UI closes the last window, which would end the app.
            // `code` is set when quitting on purpose (tray menu, restart).
            if let RunEvent::ExitRequested { code: None, api, .. } = event {
                if app.state::<Arc<AppState>>().settings().minimize_to_tray {
                    api.prevent_exit();
                }
            }
        });
}
