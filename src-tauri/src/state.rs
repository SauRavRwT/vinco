//! Shared application state.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use crate::activity_logger::{ActivityLogger, LogCategory};
use crate::game_detector::{self, DetectionResult};
use crate::game_protection::GameDb;
use crate::junk_scanner::ScanResult;
use crate::optimization_engine::{profile_config, ProfileConfig, ProfileKind};
use crate::paths::KnownDirs;
use crate::ram_optimizer::AutoRun;
use crate::registry_cleaner::RegScan;
use crate::safety_manager::{ProtectionKind, SafetyConfig, SafetyManager};
use crate::settings::{is_low_end_device, AppPaths, Settings, SettingsStore};
use crate::startup_manager;
use crate::system_monitor::Monitor;
use crate::winutil;

pub struct AppState {
    pub paths: AppPaths,
    pub known: KnownDirs,
    pub settings_store: SettingsStore,
    pub settings: RwLock<Settings>,
    pub games: RwLock<GameDb>,
    pub monitor: Mutex<Monitor>,
    pub logger: ActivityLogger,
    pub scan: Mutex<Option<ScanResult>>,
    pub registry_scan: Mutex<Option<RegScan>>,
    pub registry_busy: AtomicBool,
    pub scan_counter: AtomicU64,
    pub cancel: AtomicBool,
    pub cleanup_running: AtomicBool,
    pub scan_running: AtomicBool,
    pub detect_lock: Mutex<()>,
    pub elevated: bool,
    pub low_end_device: bool,
    /// Applications (by group key) closed by automatic optimization, and when.
    /// They are not closed automatically again for a while: reopening one
    /// means the user wants it.
    pub auto_closed: Mutex<HashMap<String, Instant>>,
    /// When the last automatic pass that closed something ran, and its result.
    pub last_auto_run: Mutex<Option<(Instant, AutoRun)>>,
    /// Ask the automatic optimizer to check right away (profile changed).
    pub auto_kick: AtomicBool,
    /// An elevated copy has taken over (dev builds keep this one running only
    /// so the dev server stays up); this copy must do no more work.
    pub handed_over: AtomicBool,
    /// (enabled, total) startup entries for the dashboard.
    startup_counts: Mutex<Option<(Instant, (usize, usize))>>,
    safety_cache: Mutex<Option<(Instant, Arc<SafetyManager>)>>,
}

impl AppState {
    pub fn new(paths: AppPaths) -> Self {
        paths.ensure();
        let settings_store = SettingsStore::new(&paths.config_dir);
        let settings = settings_store.load();
        let monitor = Monitor::new();
        AppState {
            low_end_device: is_low_end_device(monitor.sys.total_memory(), monitor.sys.cpus().len()),
            startup_counts: Mutex::new(None),
            registry_scan: Mutex::new(None),
            registry_busy: AtomicBool::new(false),
            known: KnownDirs::detect(),
            games: RwLock::new(GameDb::load(&paths.config_dir)),
            logger: ActivityLogger::new(&paths.logs_dir),
            monitor: Mutex::new(monitor),
            settings: RwLock::new(settings),
            settings_store,
            scan: Mutex::new(None),
            scan_counter: AtomicU64::new(0),
            cancel: AtomicBool::new(false),
            cleanup_running: AtomicBool::new(false),
            scan_running: AtomicBool::new(false),
            detect_lock: Mutex::new(()),
            elevated: winutil::is_elevated(),
            auto_closed: Mutex::new(HashMap::new()),
            last_auto_run: Mutex::new(None),
            auto_kick: AtomicBool::new(false),
            handed_over: AtomicBool::new(false),
            safety_cache: Mutex::new(None),
            paths,
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn low_resource(&self) -> bool {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).low_resource_mode.is_active(self.low_end_device)
    }

    /// A scan or cleanup is in progress.
    pub fn is_busy(&self) -> bool {
        [&self.scan_running, &self.cleanup_running, &self.registry_busy].iter().any(|b| b.load(Ordering::SeqCst))
    }

    /// Free what only the UI needs, after the UI itself was unloaded.
    pub fn release_memory(&self) {
        if self.is_busy() {
            return;
        }
        self.monitor.lock().unwrap_or_else(|e| e.into_inner()).release();
        *self.registry_scan.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // Junk results survive a short stay in the tray, unless they are large
        // (up to 150,000 entries) or memory is scarce. A scan is quick to repeat.
        let mut scan = self.scan.lock().unwrap_or_else(|e| e.into_inner());
        if self.low_resource() || scan.as_ref().is_some_and(|s| s.candidates.len() > 10_000) {
            *scan = None;
        }
    }

    /// Reading startup entries opens every program file for its publisher, far
    /// too much work for each dashboard refresh.
    pub fn startup_counts(&self) -> (usize, usize) {
        let mut c = self.startup_counts.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, v)) = c.as_ref().filter(|(t, _)| t.elapsed() < Duration::from_secs(60)) {
            return *v;
        }
        let list = startup_manager::list_entries();
        let v = (list.iter().filter(|e| e.enabled).count(), list.len());
        *c = Some((Instant::now(), v));
        v
    }

    pub fn invalidate_startup(&self) {
        *self.startup_counts.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn invalidate_safety(&self) {
        *self.safety_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Safety manager built from the built-in rules, the game database and
    /// the user's exclusions. Cached for a minute; invalidated on changes.
    pub fn safety(&self) -> Arc<SafetyManager> {
        let mut cache = self.safety_cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((t, m)) = cache.as_ref() {
            if t.elapsed() < Duration::from_secs(60) {
                return m.clone();
            }
        }
        let settings = self.settings();
        let mut cfg = SafetyConfig::for_system(&self.known);
        for d in &settings.excluded_dirs {
            cfg.protected_paths.push((d.into(), ProtectionKind::UserExcluded, "Excluded by you".into()));
        }
        cfg.excluded_process_names = settings.protected_apps.clone();
        let (games, launchers) = self.games.read().unwrap_or_else(|e| e.into_inner()).safety_rules();
        cfg.game_dirs = games;
        cfg.launcher_dirs = launchers;
        let m = Arc::new(SafetyManager::new(cfg));
        *cache = Some((Instant::now(), m.clone()));
        m
    }

    /// Run game detection and store the result (always logged).
    pub fn detect_games(&self) -> DetectionResult {
        let _g = self.detect_lock.lock().unwrap_or_else(|e| e.into_inner());
        let r = game_detector::detect_all();
        let n = r.games.len();
        {
            let mut db = self.games.write().unwrap_or_else(|e| e.into_inner());
            db.apply_detection(r.clone());
            if let Err(e) = db.save() {
                tracing::warn!("could not save game database: {e}");
            }
        }
        self.invalidate_safety();
        self.monitor.lock().unwrap_or_else(|e| e.into_inner()).invalidate_processes();
        self.logger.ok(
            LogCategory::GameDetection,
            "Scanned for installed games",
            &format!("{n} game(s), {} launcher(s)", r.launchers.len()),
            (!r.warnings.is_empty()).then(|| format!("{} warning(s)", r.warnings.len())),
        );
        r
    }

    /// Game detection MUST happen before any optimization or cleanup.
    pub fn ensure_games_scanned(&self) {
        let scanned = self.games.read().unwrap_or_else(|e| e.into_inner()).scanned_this_session();
        if !scanned {
            self.detect_games();
        }
    }

    pub fn profile(&self) -> (ProfileKind, ProfileConfig) {
        let s = self.settings();
        (s.active_profile, profile_config(s.active_profile, &s.custom_profile))
    }

    pub fn next_scan_id(&self) -> u64 {
        self.scan_counter.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Names of detected games that are currently running.
    pub fn running_games(&self) -> Vec<String> {
        let safety = self.safety();
        let mut mon = self.monitor.lock().unwrap_or_else(|e| e.into_inner());
        let mut v: Vec<String> = mon.processes(&safety, Duration::from_secs(5)).into_iter().filter_map(|p| p.game_name).collect();
        v.sort();
        v.dedup();
        v
    }

    /// Whether a notification should be shown right now.
    pub fn notifications_allowed(&self) -> bool {
        let s = self.settings();
        if !s.notifications.enabled {
            return false;
        }
        let (_, cfg) = self.profile();
        if cfg.quiet_notifications {
            return false;
        }
        if s.notifications.suppress_while_gaming && !self.running_games().is_empty() {
            return false;
        }
        true
    }
}
