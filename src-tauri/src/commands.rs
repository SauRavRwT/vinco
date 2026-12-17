//! Tauri commands (the only interface between the UI and system operations).
//!
//! All system work happens here in Rust. Destructive commands require an
//! explicit `confirmed: true` flag that the UI only sends after showing a
//! confirmation dialog, and every action is written to the activity log.

use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::activity_logger::{LogCategory, LogEntry, LogResult};
use crate::error::{AppError, AppResult};
use crate::game_detector::{self, LauncherInfo};
use crate::game_protection::GameView;
use crate::junk_cleaner::{self, CleanOptions, CleanRequest, CleanupReport};
use crate::junk_scanner::{self, Candidate, Safety, ScanOptions, ScanSummary, ScanTotals};
use crate::optimization_engine::{all_profiles, ProfileConfig, ProfileInfo, ProfileKind};
use crate::process_manager::{self, CloseOutcome, CloseRequest, CloseResult, ProcessInfo};
use crate::ram_optimizer::{self, AutoRun, OptimizationReport, RamAnalysis};
use crate::registry_cleaner::{self, BackupInfo, RegCleanReport, RegCleanRequest, RegScan, RestoreReport, Roots};
use crate::safety_manager::ProtectedPath;
use crate::service_manager::ServiceInfo;
use crate::settings::Settings;
use crate::startup_manager::{self, SelfStartupKeys, SelfStartupStatus, StartupEntry};
use crate::state::AppState;
use crate::system_monitor::SystemStats;
use crate::{paths, winutil};

type St<'a> = State<'a, Arc<AppState>>;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::msg(format!("Background task failed: {e}")))?
}

fn require_confirmation(confirmed: bool, what: &str) -> AppResult<()> {
    if confirmed {
        Ok(())
    } else {
        Err(AppError::ConfirmationRequired(what.into()))
    }
}

pub fn notify(app: &AppHandle, st: &AppState, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    if st.notifications_allowed() {
        let _ = app.notification().builder().title(title).body(body).show();
    }
}

// Dashboard & monitoring

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardData {
    pub stats: SystemStats,
    pub junk: Option<ScanTotals>,
    pub last_scan_at: Option<String>,
    pub startup_count: usize,
    pub startup_enabled: usize,
    pub games_count: usize,
    pub protected_games: usize,
    pub profile: ProfileKind,
    pub optimization_status: String,
    pub elevated: bool,
    pub scan_running: bool,
    pub cleanup_running: bool,
}

/// How old the process list may be for the dashboard counters.
fn process_age(st: &AppState) -> Duration {
    if st.low_resource() {
        Duration::from_secs(15)
    } else {
        Duration::from_secs(4)
    }
}

#[tauri::command]
pub async fn get_dashboard(state: St<'_>) -> AppResult<DashboardData> {
    let st = state.inner().clone();
    blocking(move || {
        let safety = st.safety();
        let stats = st.monitor.lock().unwrap_or_else(|e| e.into_inner()).stats(&safety, process_age(&st));
        let (junk, last_scan_at) = st
            .scan
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| (Some(s.summary.totals.clone()), Some(s.summary.finished_at.clone())))
            .unwrap_or((None, None));
        let (startup_enabled, startup_count) = st.startup_counts();
        let (games_count, protected_games) = {
            let db = st.games.read().unwrap_or_else(|e| e.into_inner());
            let all = db.all_games();
            let p = all.iter().filter(|g| db.is_protected(&g.id)).count();
            (all.len(), p)
        };
        let (profile, _) = st.profile();
        let profile_name = all_profiles(&st.settings().custom_profile).into_iter().find(|p| p.kind == profile).map(|p| p.name).unwrap_or_default();
        let status = if st.cleanup_running.load(Ordering::Relaxed) {
            "Cleaning selected files…".to_string()
        } else if st.scan_running.load(Ordering::Relaxed) {
            "Scanning for junk files…".to_string()
        } else if !stats.processes.running_games.is_empty() {
            format!("{profile_name} mode · protecting {} (running)", stats.processes.running_games.join(", "))
        } else {
            format!("{profile_name} mode · {protected_games} of {games_count} games protected")
        };
        Ok(DashboardData {
            junk,
            last_scan_at,
            startup_enabled,
            startup_count,
            games_count,
            protected_games,
            profile,
            optimization_status: status,
            elevated: st.elevated,
            scan_running: st.scan_running.load(Ordering::Relaxed),
            cleanup_running: st.cleanup_running.load(Ordering::Relaxed),
            stats,
        })
    })
    .await
}

#[tauri::command]
pub async fn get_system_stats(state: St<'_>) -> AppResult<SystemStats> {
    let st = state.inner().clone();
    blocking(move || {
        let safety = st.safety();
        Ok(st.monitor.lock().unwrap_or_else(|e| e.into_inner()).stats(&safety, process_age(&st)))
    })
    .await
}

// Processes & services

#[tauri::command]
pub async fn get_processes(state: St<'_>, force_refresh: Option<bool>) -> AppResult<Vec<ProcessInfo>> {
    let st = state.inner().clone();
    blocking(move || {
        let safety = st.safety();
        let max_age = if force_refresh.unwrap_or(false) { Duration::ZERO } else { Duration::from_millis(1500) };
        Ok(st.monitor.lock().unwrap_or_else(|e| e.into_inner()).processes(&safety, max_age))
    })
    .await
}

#[tauri::command]
pub async fn get_services(state: St<'_>) -> AppResult<Vec<ServiceInfo>> {
    let st = state.inner().clone();
    blocking(move || Ok(st.monitor.lock().unwrap_or_else(|e| e.into_inner()).services(Duration::from_secs(15)).to_vec())).await
}

fn log_close_results(st: &AppState, results: &[CloseResult], force: bool, category: LogCategory) {
    for r in results {
        let (res, err) = match r.outcome {
            CloseOutcome::Closed => (LogResult::Success, None),
            CloseOutcome::Refused => (LogResult::Skipped, Some(r.message.clone())),
            CloseOutcome::NotFound => (LogResult::Skipped, Some(r.message.clone())),
            CloseOutcome::StillRunning | CloseOutcome::NeedsForce => (LogResult::Partial, Some(r.message.clone())),
            CloseOutcome::Failed => (LogResult::Failed, Some(r.message.clone())),
        };
        let action = if force { "Close process (end if not responding)" } else { "Close process gracefully" };
        st.logger.log(category, action, &format!("{} (PID {})", r.name, r.pid), res, (res == LogResult::Success).then(|| r.message.clone()), err);
    }
}

#[tauri::command]
pub async fn close_processes(state: St<'_>, requests: Vec<CloseRequest>, force: bool, confirmed: bool) -> AppResult<Vec<CloseResult>> {
    require_confirmation(confirmed, "closing applications needs your confirmation")?;
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    let st = state.inner().clone();
    blocking(move || {
        st.ensure_games_scanned();
        let safety = st.safety();
        let results = {
            let mut mon = st.monitor.lock().unwrap_or_else(|e| e.into_inner());
            let svc = mon.service_map();
            let r = process_manager::close_processes(&mut mon.sys, &requests, force, &safety, &svc);
            mon.invalidate_processes();
            r
        };
        log_close_results(&st, &results, force, LogCategory::Process);
        Ok(results)
    })
    .await
}

#[tauri::command]
pub async fn set_process_exclusion(state: St<'_>, name: String, excluded: bool) -> AppResult<Settings> {
    let st = state.inner().clone();
    blocking(move || {
        let n = name.trim().to_lowercase();
        if n.is_empty() {
            return Err(AppError::msg("Invalid process name"));
        }
        let s = {
            let mut s = st.settings.write().unwrap_or_else(|e| e.into_inner());
            s.protected_apps.retain(|x| x != &n);
            if excluded {
                s.protected_apps.push(n.clone());
            }
            *s = s.clone().sanitized();
            st.settings_store.save(&s)?;
            s.clone()
        };
        st.invalidate_safety();
        st.monitor.lock().unwrap_or_else(|e| e.into_inner()).invalidate_processes();
        st.logger.ok(LogCategory::Exclusion, if excluded { "Excluded application permanently" } else { "Removed application exclusion" }, &n, None);
        Ok(s)
    })
    .await
}

// RAM optimizer

#[tauri::command]
pub async fn get_ram_analysis(state: St<'_>) -> AppResult<RamAnalysis> {
    let st = state.inner().clone();
    blocking(move || {
        st.ensure_games_scanned();
        let safety = st.safety();
        let (kind, cfg) = st.profile();
        let mut analysis = {
            let mut mon = st.monitor.lock().unwrap_or_else(|e| e.into_inner());
            let procs = mon.processes(&safety, Duration::from_millis(1500));
            let mem = mon.memory();
            ram_optimizer::analyze(&procs, mem, kind, &cfg, winutil::foreground_pid())
        };
        analysis.auto.last_run = st.last_auto_run.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, r)| r.clone());
        Ok(analysis)
    })
    .await
}

/// An application closed automatically is not closed automatically again for
/// this long (reopening it means it is wanted).
const AUTO_CLOSE_COOLDOWN: Duration = Duration::from_secs(30 * 60);
/// After a pass that closed something, give Windows time to settle.
const AUTO_PASS_SPACING: Duration = Duration::from_secs(3 * 60);

/// One automatic optimization check, run by the background loop. Does nothing
/// unless the active profile has automatic optimization on and memory use has
/// reached its limit. Then the largest eligible *windowed* applications —
/// never games, launchers, anti-cheat, security software, Windows, excluded
/// apps or the app in the foreground — are asked to close (`WM_CLOSE`), just
/// enough of them to get back under the limit. Nothing is ever ended forcefully,
/// so an app with unsaved work asks the user and stays open.
pub fn auto_optimize_pass(app: &AppHandle, st: &AppState) -> Option<AutoRun> {
    let (kind, cfg) = st.profile();
    if !cfg.auto_optimize || !cfg.suggest_process_closing {
        return None;
    }
    let recent = st.last_auto_run.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(t, _)| t.elapsed() < AUTO_PASS_SPACING);
    if recent == Some(true) {
        return None;
    }
    // Cheap check first: reading every process is only worth it when needed.
    let before = st.monitor.lock().unwrap_or_else(|e| e.into_inner()).memory();
    if before.percent < cfg.auto_optimize_at_percent as f32 {
        return None;
    }
    st.ensure_games_scanned();
    let safety = st.safety();
    let cooling: HashSet<String> = {
        let mut closed = st.auto_closed.lock().unwrap_or_else(|e| e.into_inner());
        closed.retain(|_, t| t.elapsed() < AUTO_CLOSE_COOLDOWN);
        closed.keys().cloned().collect()
    };
    let (before, results, picked) = {
        let mut mon = st.monitor.lock().unwrap_or_else(|e| e.into_inner());
        let procs = mon.processes(&safety, Duration::from_secs(2));
        let analysis = ram_optimizer::analyze(&procs, mon.memory(), kind, &cfg, winutil::foreground_pid());
        let picked = ram_optimizer::pick_auto_targets(&analysis, cfg.auto_optimize_at_percent, &cooling);
        if picked.is_empty() {
            return None;
        }
        let targets: Vec<CloseRequest> = picked.iter().flat_map(|s| s.targets.clone()).collect();
        let svc = mon.service_map();
        let results = process_manager::close_processes(&mut mon.sys, &targets, false, &safety, &svc);
        mon.invalidate_processes();
        (analysis.memory, results, picked)
    };
    {
        let mut closed = st.auto_closed.lock().unwrap_or_else(|e| e.into_inner());
        for s in &picked {
            closed.insert(s.key.clone(), Instant::now());
        }
    }
    log_close_results(st, &results, false, LogCategory::RamOptimization);
    std::thread::sleep(Duration::from_millis(1500));
    let after = st.monitor.lock().unwrap_or_else(|e| e.into_inner()).memory();
    let closed_pids: HashSet<u32> = results.iter().filter(|r| r.outcome == CloseOutcome::Closed).map(|r| r.pid).collect();
    let (closed, not_closed): (Vec<_>, Vec<_>) = picked.iter().partition(|s| s.targets.iter().any(|t| closed_pids.contains(&t.pid)));
    let run = AutoRun {
        at: chrono::Local::now().to_rfc3339(),
        memory_percent_before: before.percent,
        closed: closed.iter().map(|s| s.name.clone()).collect(),
        not_closed: not_closed.iter().map(|s| s.name.clone()).collect(),
        available_change_bytes: after.available as i64 - before.available as i64,
    };
    st.logger.log(
        LogCategory::RamOptimization,
        "Automatic RAM optimization",
        &format!("{} of {} application(s) closed", run.closed.len(), picked.len()),
        if run.not_closed.is_empty() { LogResult::Success } else if !run.closed.is_empty() { LogResult::Partial } else { LogResult::Skipped },
        Some(format!("{kind:?} profile · memory use {:.0}% (limit {}%) · available memory change: {:+} MB", before.percent, cfg.auto_optimize_at_percent, run.available_change_bytes / 1024 / 1024)),
        None,
    );
    if !run.closed.is_empty() {
        notify(app, st, "Memory freed", &format!("Closed {} to free memory", run.closed.join(", ")));
    }
    *st.last_auto_run.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), run.clone()));
    let _ = app.emit("auto-optimized", &run);
    Some(run)
}

/// `graceful` targets are only asked to close (WM_CLOSE) and are never ended
/// forcefully — an app showing a "save changes?" prompt stays open.
/// `end_windowless` targets have no window and are ended only because the
/// user ticked an extra confirmation for them.
#[tauri::command]
pub async fn optimize_ram(state: St<'_>, graceful: Vec<CloseRequest>, end_windowless: Vec<CloseRequest>, confirmed: bool) -> AppResult<OptimizationReport> {
    require_confirmation(confirmed, "closing applications needs your confirmation")?;
    let st = state.inner().clone();
    blocking(move || {
        st.ensure_games_scanned();
        let safety = st.safety();
        let (before, results) = {
            let mut mon = st.monitor.lock().unwrap_or_else(|e| e.into_inner());
            let before = mon.memory();
            let svc = mon.service_map();
            let mut results = process_manager::close_processes(&mut mon.sys, &graceful, false, &safety, &svc);
            log_close_results(&st, &results, false, LogCategory::RamOptimization);
            if !end_windowless.is_empty() {
                let forced = process_manager::close_processes(&mut mon.sys, &end_windowless, true, &safety, &svc);
                log_close_results(&st, &forced, true, LogCategory::RamOptimization);
                results.extend(forced);
            }
            mon.invalidate_processes();
            (before, results)
        };
        std::thread::sleep(Duration::from_millis(1500));
        let after = st.monitor.lock().unwrap_or_else(|e| e.into_inner()).memory();
        let report = ram_optimizer::report(before, after, results);
        let closed = report.results.iter().filter(|r| r.outcome == CloseOutcome::Closed).count();
        st.logger.log(
            LogCategory::RamOptimization,
            "RAM optimization",
            &format!("{closed} of {} application(s) closed", report.results.len()),
            if closed == report.results.len() { LogResult::Success } else if closed > 0 { LogResult::Partial } else { LogResult::Skipped },
            Some(format!("Available memory change: {:+} MB", report.available_change_bytes / 1024 / 1024)),
            None,
        );
        Ok(report)
    })
    .await
}

// Games

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamesResponse {
    pub games: Vec<GameView>,
    pub launchers: Vec<LauncherInfo>,
    pub warnings: Vec<String>,
    pub scanned_at: Option<String>,
}

fn games_response(st: &AppState) -> GamesResponse {
    let safety = st.safety();
    let procs = st.monitor.lock().unwrap_or_else(|e| e.into_inner()).processes(&safety, Duration::from_secs(3));
    let db = st.games.read().unwrap_or_else(|e| e.into_inner());
    let mut games = db.views();
    for g in games.iter_mut() {
        let dir = paths::normalize_str(&g.game.install_dir);
        g.running_pids = procs
            .iter()
            .filter(|p| p.exe_path.as_deref().map(|e| paths::is_within(&paths::normalize_str(&expand_profile(e)), &dir)).unwrap_or(false))
            .map(|p| p.pid)
            .collect();
    }
    let det = db.last_detection();
    GamesResponse {
        games,
        launchers: db.launchers(),
        warnings: det.map(|d| d.warnings.clone()).unwrap_or_default(),
        scanned_at: det.map(|d| d.scanned_at.clone()),
    }
}

/// Undo [`paths::redact`] for comparisons.
fn expand_profile(s: &str) -> String {
    match dirs::home_dir() {
        Some(h) => s.replace("%USERPROFILE%", &h.to_string_lossy()),
        None => s.to_string(),
    }
}

#[tauri::command]
pub async fn get_games(state: St<'_>) -> AppResult<GamesResponse> {
    let st = state.inner().clone();
    blocking(move || {
        st.ensure_games_scanned();
        Ok(games_response(&st))
    })
    .await
}

#[tauri::command]
pub async fn scan_games(state: St<'_>) -> AppResult<GamesResponse> {
    let st = state.inner().clone();
    blocking(move || {
        st.detect_games();
        Ok(games_response(&st))
    })
    .await
}

#[tauri::command]
pub async fn set_game_protection(state: St<'_>, id: String, protected: bool, confirmed: bool) -> AppResult<GamesResponse> {
    let st = state.inner().clone();
    blocking(move || {
        let name = st.games.write().unwrap_or_else(|e| e.into_inner()).set_protected(&id, protected, confirmed)?;
        st.invalidate_safety();
        st.monitor.lock().unwrap_or_else(|e| e.into_inner()).invalidate_processes();
        st.logger.ok(
            LogCategory::GameProtection,
            if protected { "Protected game" } else { "Removed process protection from game (folder stays protected)" },
            &name,
            None,
        );
        Ok(games_response(&st))
    })
    .await
}

#[tauri::command]
pub async fn add_manual_game(state: St<'_>, name: String, install_dir: String) -> AppResult<GamesResponse> {
    let st = state.inner().clone();
    blocking(move || {
        let g = st.games.write().unwrap_or_else(|e| e.into_inner()).add_manual(&name, &install_dir)?;
        st.invalidate_safety();
        st.logger.ok(LogCategory::GameProtection, "Added game manually (protected)", &format!("{} — {}", g.name, g.install_dir), None);
        Ok(games_response(&st))
    })
    .await
}

#[tauri::command]
pub async fn remove_manual_game(state: St<'_>, id: String, confirmed: bool) -> AppResult<GamesResponse> {
    let st = state.inner().clone();
    blocking(move || {
        let name = st.games.write().unwrap_or_else(|e| e.into_inner()).remove_manual(&id, confirmed)?;
        st.invalidate_safety();
        st.logger.ok(LogCategory::GameProtection, "Removed manually added game", &name, None);
        Ok(games_response(&st))
    })
    .await
}

#[tauri::command]
pub async fn compute_game_size(state: St<'_>, id: String) -> AppResult<u64> {
    let st = state.inner().clone();
    blocking(move || {
        let dir = st
            .games
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .all_games()
            .into_iter()
            .find(|g| g.id == id)
            .map(|g| g.install_dir)
            .ok_or_else(|| AppError::msg("Game not found"))?;
        Ok(game_detector::dir_size(std::path::Path::new(&dir)))
    })
    .await
}

#[tauri::command]
pub async fn get_protected_paths(state: St<'_>) -> AppResult<Vec<ProtectedPath>> {
    let st = state.inner().clone();
    blocking(move || {
        let mut v: Vec<ProtectedPath> = st.safety().protected_paths().to_vec();
        for p in v.iter_mut() {
            p.path = paths::redact(&p.path);
        }
        v.sort_by_key(|p| p.path.to_lowercase());
        v.dedup_by(|a, b| a.path.eq_ignore_ascii_case(&b.path) && a.kind == b.kind);
        Ok(v)
    })
    .await
}

// Junk cleaner

pub fn run_scan(app: &AppHandle, st: &AppState) -> AppResult<ScanSummary> {
    if st.scan_running.swap(true, Ordering::SeqCst) {
        return Err(AppError::msg("A scan is already running"));
    }
    if st.cleanup_running.load(Ordering::SeqCst) {
        st.scan_running.store(false, Ordering::SeqCst);
        return Err(AppError::msg("Please wait for the cleanup to finish"));
    }
    st.cancel.store(false, Ordering::SeqCst);
    st.ensure_games_scanned();
    let safety = st.safety();
    let settings = st.settings();
    let opts = ScanOptions { include_browser_caches: settings.include_browser_caches, include_special: true };
    let id = st.next_scan_id();
    let app2 = app.clone();
    let result = junk_scanner::scan(id, &safety, &opts, &st.cancel, &move |p| {
        let _ = app2.emit("scan-progress", p);
    });
    st.scan_running.store(false, Ordering::SeqCst);
    let summary = result.summary.clone();
    st.logger.log(
        LogCategory::Cleanup,
        "Junk scan (no files changed)",
        &format!("{} item(s) found", summary.totals.count),
        if summary.cancelled { LogResult::Skipped } else { LogResult::Info },
        Some(format!(
            "{} safe, {} optional, {} protected; {} MB reclaimable",
            summary.totals.green,
            summary.totals.yellow,
            summary.totals.red,
            summary.totals.reclaimable_bytes / 1024 / 1024
        )),
        None,
    );
    *st.scan.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
    if st.settings().notifications.on_scan_complete {
        notify(app, st, "Scan complete", &format!("{} MB can be reclaimed safely.", summary.totals.green_bytes / 1024 / 1024));
    }
    Ok(summary)
}

#[tauri::command]
pub async fn start_junk_scan(app: AppHandle, state: St<'_>) -> AppResult<ScanSummary> {
    let st = state.inner().clone();
    blocking(move || run_scan(&app, &st)).await
}

#[tauri::command]
pub async fn get_scan_summary(state: St<'_>) -> AppResult<Option<ScanSummary>> {
    let st = state.inner().clone();
    blocking(move || Ok(st.scan.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|s| s.summary.clone()))).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemQuery {
    pub location_key: Option<String>,
    pub safety: Option<Safety>,
    pub search: Option<String>,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemPage {
    pub items: Vec<Candidate>,
    pub total: usize,
}

fn matches_query(c: &Candidate, q: &ItemQuery) -> bool {
    q.location_key.as_ref().is_none_or(|k| &c.location_key == k)
        && q.safety.is_none_or(|s| c.safety == s)
        && q.search.as_ref().is_none_or(|s| s.is_empty() || c.display_path.to_lowercase().contains(&s.to_lowercase()))
}

#[tauri::command]
pub async fn get_scan_items(state: St<'_>, query: ItemQuery) -> AppResult<ItemPage> {
    let st = state.inner().clone();
    blocking(move || {
        let guard = st.scan.lock().unwrap_or_else(|e| e.into_inner());
        let Some(scan) = guard.as_ref() else { return Ok(ItemPage { items: vec![], total: 0 }) };
        let filtered: Vec<&Candidate> = scan.candidates.iter().filter(|c| matches_query(c, &query)).collect();
        let total = filtered.len();
        let items = filtered.into_iter().skip(query.offset).take(query.limit.min(1000)).cloned().collect();
        Ok(ItemPage { items, total })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateRef {
    pub id: u64,
    pub size: u64,
    pub safety: Safety,
    pub location_key: String,
}

/// Selectable (non-RED) candidates matching a filter, for "select all" actions.
#[tauri::command]
pub async fn get_candidate_ids(state: St<'_>, safety: Option<Safety>, location_key: Option<String>) -> AppResult<Vec<CandidateRef>> {
    let st = state.inner().clone();
    blocking(move || {
        let guard = st.scan.lock().unwrap_or_else(|e| e.into_inner());
        let q = ItemQuery { location_key, safety, search: None, offset: 0, limit: 0 };
        Ok(guard
            .as_ref()
            .map(|s| {
                s.candidates
                    .iter()
                    .filter(|c| c.safety != Safety::Red && c.kind != junk_scanner::CandidateKind::ProtectedFolder && matches_query(c, &q))
                    .map(|c| CandidateRef { id: c.id, size: c.size, safety: c.safety, location_key: c.location_key.clone() })
                    .collect()
            })
            .unwrap_or_default())
    })
    .await
}

pub fn run_cleanup(app: &AppHandle, st: &AppState, request: CleanRequest) -> AppResult<CleanupReport> {
    if st.cleanup_running.swap(true, Ordering::SeqCst) {
        return Err(AppError::msg("A cleanup is already running"));
    }
    if st.scan_running.load(Ordering::SeqCst) {
        st.cleanup_running.store(false, Ordering::SeqCst);
        return Err(AppError::msg("Please wait for the scan to finish"));
    }
    st.cancel.store(false, Ordering::SeqCst);
    // Re-check games and rebuild the safety rules right before deleting anything.
    st.ensure_games_scanned();
    st.invalidate_safety();
    let safety = st.safety();
    let settings = st.settings();
    let opts = CleanOptions { use_recycle_bin: settings.use_recycle_bin, elevated: st.elevated };
    let report = {
        let guard = st.scan.lock().unwrap_or_else(|e| e.into_inner());
        let Some(scan) = guard.as_ref() else {
            st.cleanup_running.store(false, Ordering::SeqCst);
            return Err(AppError::msg("Run a scan first"));
        };
        let app2 = app.clone();
        junk_cleaner::clean(scan, &request, &safety, opts, &st.cancel, &move |p| {
            let _ = app2.emit("clean-progress", p);
        })
    };
    st.cleanup_running.store(false, Ordering::SeqCst);
    let result = if report.failed_count == 0 && !report.cancelled && report.deleted_count == report.requested {
        LogResult::Success
    } else if report.deleted_count > 0 {
        LogResult::Partial
    } else {
        LogResult::Skipped
    };
    st.logger.log(
        LogCategory::Cleanup,
        if report.cancelled { "File cleanup (cancelled)" } else { "File cleanup" },
        &format!("{} of {} selected item(s) removed", report.deleted_count, report.requested),
        result,
        Some(format!(
            "{} MB freed{}; {} skipped, {} failed{}",
            report.deleted_bytes / 1024 / 1024,
            if report.recycled && report.deleted_count > report.folders_removed { " (moved to Recycle Bin)" } else { "" },
            report.skipped_count,
            report.failed_count,
            [
                if report.folders_removed > 0 { format!("; {} empty folder(s) removed", report.folders_removed) } else { String::new() },
                if report.special_results.is_empty() { String::new() } else { format!("; {}", report.special_results.join("; ")) },
            ]
            .concat()
        )),
        None,
    );
    // Drop the cleaned items from the stored scan so they cannot be selected again.
    if report.deleted_count > 0 {
        let mut guard = st.scan.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(scan) = guard.as_mut() {
            scan.forget_removed();
        }
    }
    if settings.notifications.on_cleanup_complete {
        notify(app, st, "Cleanup complete", &format!("{} MB freed from {} item(s).", report.deleted_bytes / 1024 / 1024, report.deleted_count));
    }
    Ok(report)
}

#[tauri::command]
pub async fn clean_junk(app: AppHandle, state: St<'_>, request: CleanRequest, confirmed: bool) -> AppResult<CleanupReport> {
    require_confirmation(confirmed, "cleaning files needs your confirmation")?;
    let st = state.inner().clone();
    blocking(move || run_cleanup(&app, &st, request)).await
}

#[tauri::command]
pub fn cancel_operation(state: St<'_>) {
    state.cancel.store(true, Ordering::SeqCst);
}

// Registry cleaner

/// Marks the registry cleaner as busy until dropped.
struct RegistryBusy(Arc<AppState>);

impl RegistryBusy {
    fn start(st: &Arc<AppState>) -> AppResult<Self> {
        if st.registry_busy.swap(true, Ordering::SeqCst) {
            return Err(AppError::msg("The registry cleaner is already working"));
        }
        Ok(RegistryBusy(st.clone()))
    }
}

impl Drop for RegistryBusy {
    fn drop(&mut self) {
        self.0.registry_busy.store(false, Ordering::SeqCst);
    }
}

#[tauri::command]
pub async fn scan_registry(state: St<'_>) -> AppResult<RegScan> {
    let st = state.inner().clone();
    blocking(move || {
        let _busy = RegistryBusy::start(&st)?;
        st.ensure_games_scanned();
        let r = registry_cleaner::scan(st.next_scan_id(), &Roots::system(), &st.safety(), st.elevated);
        st.logger.info(
            LogCategory::Registry,
            "Registry scan (nothing changed)",
            &format!("{} entries found", r.total),
            Some(format!("{} safe, {} optional, {} potentially harmful, {} of protected software skipped", r.safe, r.optional, r.harmful, r.protected_skipped)),
        );
        *st.registry_scan.lock().unwrap_or_else(|e| e.into_inner()) = Some(r.clone());
        Ok(r)
    })
    .await
}

#[tauri::command]
pub async fn get_registry_scan(state: St<'_>) -> AppResult<Option<RegScan>> {
    Ok(state.registry_scan.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

#[tauri::command]
pub async fn clean_registry(state: St<'_>, request: RegCleanRequest, confirmed: bool) -> AppResult<RegCleanReport> {
    require_confirmation(confirmed, "cleaning the registry needs your confirmation")?;
    let st = state.inner().clone();
    blocking(move || {
        let _busy = RegistryBusy::start(&st)?;
        st.ensure_games_scanned();
        st.invalidate_safety();
        let safety = st.safety();
        let mut guard = st.registry_scan.lock().unwrap_or_else(|e| e.into_inner());
        let scan = guard.as_mut().ok_or_else(|| AppError::msg("Scan the registry first"))?;
        let report = registry_cleaner::clean(scan, &request, &Roots::system(), &safety, st.elevated, &st.paths.registry_backups())
            .inspect_err(|e| st.logger.fail(LogCategory::Registry, "Registry cleanup", "Registry", e.to_string()))?;
        for f in scan.findings().filter(|f| report.removed_ids.contains(&f.id)) {
            let name = f.value_name.as_ref().map(|v| format!(" → {v}")).unwrap_or_default();
            st.logger.ok(LogCategory::Registry, "Removed registry entry", &format!("{}{name}", f.location), report.backup_id.as_ref().map(|b| format!("Backup {b}")));
        }
        scan.forget(&report.removed_ids);
        st.logger.log(
            LogCategory::Registry,
            "Registry cleanup",
            &format!("{} of {} selected entries removed", report.removed, report.requested),
            if report.removed == report.requested { LogResult::Success } else if report.removed > 0 { LogResult::Partial } else { LogResult::Skipped },
            report.backup_id.as_ref().map(|b| format!("Backup {b}; {} skipped, {} failed", report.skipped.len() - report.failed, report.failed)),
            None,
        );
        st.invalidate_startup();
        Ok(report)
    })
    .await
}

#[tauri::command]
pub async fn get_registry_backups(state: St<'_>) -> AppResult<Vec<BackupInfo>> {
    let st = state.inner().clone();
    blocking(move || Ok(registry_cleaner::list_backups(&st.paths.registry_backups()))).await
}

#[tauri::command]
pub async fn restore_registry_backup(state: St<'_>, id: String, confirmed: bool) -> AppResult<RestoreReport> {
    require_confirmation(confirmed, "restoring a registry backup needs your confirmation")?;
    let st = state.inner().clone();
    blocking(move || {
        let _busy = RegistryBusy::start(&st)?;
        let r = registry_cleaner::restore(&st.paths.registry_backups(), &id, &Roots::system())
            .inspect_err(|e| st.logger.fail(LogCategory::Registry, "Restore registry backup", &id, e.to_string()))?;
        // The stored scan no longer matches the registry.
        *st.registry_scan.lock().unwrap_or_else(|e| e.into_inner()) = None;
        st.invalidate_startup();
        st.logger.log(
            LogCategory::Registry,
            "Restored registry backup",
            &format!("Backup {id}"),
            if r.failed.is_empty() { LogResult::Success } else if r.restored > 0 { LogResult::Partial } else { LogResult::Failed },
            Some(format!("{} restored, {} already present, {} failed", r.restored, r.kept, r.failed.len())),
            None,
        );
        Ok(r)
    })
    .await
}

// Appearance

/// Accent shades from lightest to darkest, or an empty list when unavailable.
#[tauri::command]
pub fn get_accent_palette() -> Vec<String> {
    winutil::accent_palette().unwrap_or_default()
}

/// Match the title bar to the theme and turn the Windows backdrop material on
/// or off. `dark: None` follows the system.
#[tauri::command]
pub async fn set_window_appearance(window: tauri::WebviewWindow, dark: Option<bool>, backdrop: bool) -> AppResult<()> {
    use tauri::window::{Effect, EffectsBuilder};
    let theme = dark.map(|d| if d { tauri::Theme::Dark } else { tauri::Theme::Light });
    let effects = backdrop.then(|| EffectsBuilder::new().effect(Effect::Acrylic).build());
    window.set_theme(theme).and_then(|_| window.set_effects(effects)).map_err(|e| AppError::msg(e.to_string()))
}

/// The UI has drawn its first frame in the right colours.
#[tauri::command]
pub fn ui_ready(window: tauri::WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

// Startup

#[tauri::command]
pub async fn get_startup_entries() -> AppResult<Vec<StartupEntry>> {
    blocking(|| Ok(startup_manager::list_entries())).await
}

#[tauri::command]
pub async fn set_startup_entry(state: St<'_>, id: String, enabled: bool) -> AppResult<StartupEntry> {
    let st = state.inner().clone();
    blocking(move || match startup_manager::set_entry_enabled(&id, enabled) {
        Ok(e) => {
            st.invalidate_startup();
            st.logger.ok(LogCategory::Startup, if enabled { "Enabled startup entry" } else { "Disabled startup entry (reversible)" }, &format!("{} — {}", e.name, e.location), None);
            Ok(e)
        }
        Err(e) => {
            st.logger.fail(LogCategory::Startup, if enabled { "Enable startup entry" } else { "Disable startup entry" }, &id, e.to_string());
            Err(e)
        }
    })
    .await
}

#[tauri::command]
pub async fn get_self_startup() -> AppResult<SelfStartupStatus> {
    blocking(|| Ok(startup_manager::self_startup_status())).await
}

/// Elevated, the app starts at sign-in through a scheduled task (Windows does
/// not start programs that require administrator rights from `Run` keys);
/// otherwise through the per-user `Run` value.
pub fn apply_self_startup(st: &AppState, enabled: bool, minimized: bool) -> AppResult<SelfStartupStatus> {
    let keys = SelfStartupKeys::default();
    st.invalidate_startup();
    if enabled {
        let exe = std::env::current_exe()?;
        if st.elevated {
            startup_manager::register_self_task(&exe, minimized)?;
            // A `Run` value from an earlier version would be blocked at sign-in.
            startup_manager::unregister_self(&keys)?;
        } else {
            startup_manager::register_self(&keys, &exe, minimized)?;
        }
        st.logger.ok(
            LogCategory::Startup,
            "Enabled launch on Windows startup",
            "vinco",
            Some(format!("{} · {}", if minimized { "Starts minimized" } else { "Starts normally" }, if st.elevated { "scheduled task, as administrator" } else { "Run key" })),
        );
    } else {
        let task = if st.elevated { startup_manager::unregister_self_task()? } else { false };
        if startup_manager::unregister_self(&keys)? || task {
            st.logger.ok(LogCategory::Startup, "Disabled launch on Windows startup", "vinco", None);
        }
    }
    {
        let mut s = st.settings.write().unwrap_or_else(|e| e.into_inner());
        s.launch_on_startup = enabled;
        s.start_minimized = minimized;
        st.settings_store.save(&s)?;
    }
    Ok(startup_manager::self_startup_status())
}

#[tauri::command]
pub async fn set_self_startup(state: St<'_>, enabled: bool, minimized: bool) -> AppResult<SelfStartupStatus> {
    let st = state.inner().clone();
    blocking(move || apply_self_startup(&st, enabled, minimized)).await
}

// Profiles

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesResponse {
    pub active: ProfileKind,
    pub profiles: Vec<ProfileInfo>,
}

fn profiles_response(st: &AppState) -> ProfilesResponse {
    let s = st.settings();
    ProfilesResponse { active: s.active_profile, profiles: all_profiles(&s.custom_profile) }
}

#[tauri::command]
pub async fn get_profiles(state: St<'_>) -> AppResult<ProfilesResponse> {
    let st = state.inner().clone();
    blocking(move || Ok(profiles_response(&st))).await
}

#[tauri::command]
pub async fn set_profile(state: St<'_>, kind: ProfileKind) -> AppResult<ProfilesResponse> {
    let st = state.inner().clone();
    blocking(move || {
        {
            let mut s = st.settings.write().unwrap_or_else(|e| e.into_inner());
            s.active_profile = kind;
            st.settings_store.save(&s)?;
        }
        st.logger.ok(LogCategory::Profile, "Switched optimization profile", &format!("{kind:?}"), None);
        st.auto_kick.store(true, Ordering::SeqCst);
        Ok(profiles_response(&st))
    })
    .await
}

#[tauri::command]
pub async fn update_custom_profile(state: St<'_>, config: ProfileConfig) -> AppResult<ProfilesResponse> {
    let st = state.inner().clone();
    blocking(move || {
        {
            let mut s = st.settings.write().unwrap_or_else(|e| e.into_inner());
            s.custom_profile = config.sanitized();
            st.settings_store.save(&s)?;
        }
        st.logger.ok(LogCategory::Profile, "Updated custom profile", "Custom", None);
        st.auto_kick.store(true, Ordering::SeqCst);
        Ok(profiles_response(&st))
    })
    .await
}

// Logs, settings, privileges

#[tauri::command]
pub async fn get_logs(state: St<'_>, limit: Option<usize>, category: Option<LogCategory>) -> AppResult<Vec<LogEntry>> {
    let st = state.inner().clone();
    blocking(move || Ok(st.logger.entries(limit.unwrap_or(500).min(3000), category))).await
}

#[tauri::command]
pub async fn clear_logs(state: St<'_>, confirmed: bool) -> AppResult<()> {
    require_confirmation(confirmed, "clearing the activity log needs your confirmation")?;
    state.logger.clear();
    Ok(())
}

#[tauri::command]
pub async fn get_settings(state: St<'_>) -> AppResult<Settings> {
    let st = state.inner().clone();
    blocking(move || {
        // Reflect the real registry state of our own startup registration.
        let status = startup_manager::self_startup_status();
        let mut s = st.settings();
        s.launch_on_startup = status.registered;
        if status.registered {
            s.start_minimized = status.minimized;
        }
        Ok(s)
    })
    .await
}

#[tauri::command]
pub async fn update_settings(state: St<'_>, settings: Settings) -> AppResult<Settings> {
    let st = state.inner().clone();
    blocking(move || {
        let new = settings.sanitized();
        let old = st.settings();
        if new.launch_on_startup != old.launch_on_startup || (new.launch_on_startup && new.start_minimized != old.start_minimized) {
            apply_self_startup(&st, new.launch_on_startup, new.start_minimized)?;
        }
        {
            let mut s = st.settings.write().unwrap_or_else(|e| e.into_inner());
            *s = new.clone();
            st.settings_store.save(&s)?;
        }
        if new.excluded_dirs != old.excluded_dirs || new.protected_apps != old.protected_apps {
            st.invalidate_safety();
            st.monitor.lock().unwrap_or_else(|e| e.into_inner()).invalidate_processes();
            st.logger.ok(LogCategory::Exclusion, "Updated exclusions", &format!("{} folder(s), {} application(s)", new.excluded_dirs.len(), new.protected_apps.len()), None);
        }
        if new.automatic_cleanup != old.automatic_cleanup {
            st.logger.ok(LogCategory::Settings, if new.automatic_cleanup { "Enabled automatic cleanup of safe (GREEN) files" } else { "Disabled automatic cleanup" }, "Settings", None);
        }
        st.logger.info(LogCategory::Settings, "Settings saved", "Settings", None);
        Ok(new)
    })
    .await
}

#[tauri::command]
pub async fn restore_default_settings(state: St<'_>, confirmed: bool) -> AppResult<Settings> {
    require_confirmation(confirmed, "restoring defaults needs your confirmation")?;
    let st = state.inner().clone();
    blocking(move || {
        let defaults = Settings::default();
        apply_self_startup(&st, false, false)?;
        {
            let mut s = st.settings.write().unwrap_or_else(|e| e.into_inner());
            *s = defaults.clone();
            st.settings_store.save(&s)?;
        }
        st.invalidate_safety();
        st.logger.ok(LogCategory::Settings, "Restored default settings", "Settings", Some("Game protection choices were kept".into()));
        Ok(defaults)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub elevated: bool,
    pub config_dir: String,
    pub logs_dir: String,
    pub registry_backup_dir: String,
    pub low_end_device: bool,
}

#[tauri::command]
pub fn get_app_info(state: St<'_>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        elevated: state.elevated,
        config_dir: paths::redact(&state.paths.config_dir.to_string_lossy()),
        logs_dir: paths::redact(&state.paths.logs_dir.to_string_lossy()),
        registry_backup_dir: paths::redact(&state.paths.registry_backups().to_string_lossy()),
        low_end_device: state.low_end_device,
    }
}

#[tauri::command]
pub async fn restart_as_admin(app: AppHandle, state: St<'_>) -> AppResult<()> {
    if state.elevated {
        return Ok(());
    }
    let child = winutil::relaunch_elevated("--elevated").map_err(AppError::msg)?;
    state.logger.info(LogCategory::System, "Restarted with administrator privileges", "vinco", None);
    match child {
        // `tauri dev` stops its dev server as soon as this process exits, and
        // the elevated copy would then show "localhost refused to connect".
        // Stay alive, out of sight and idle, until the elevated copy closes.
        Some(child) if tauri::is_dev() => {
            state.handed_over.store(true, Ordering::SeqCst);
            for (_, w) in app.webview_windows() {
                let _ = w.hide();
            }
            let _ = app.remove_tray_by_id("main-tray");
            std::thread::spawn(move || {
                child.wait();
                app.exit(0);
            });
        }
        _ => app.exit(0),
    }
    Ok(())
}
