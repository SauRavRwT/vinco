//! Process enumeration, classification and (user-approved) shutdown.
//!
//! Closing is always *graceful first*: the application receives `WM_CLOSE`,
//! exactly as if the user clicked its close button, so it can save work.
//! Force termination is only performed when the user separately confirms it,
//! and never for protected processes.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::known_lists as kl;
use crate::paths;
use crate::safety_manager::{ProcessFacts, SafetyManager};
use crate::winutil::{self, GracefulResult, PublisherCache};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ProcessCategory {
    WindowsSystem,
    Security,
    UserApplication,
    GamingApplication,
    GamingService,
    BackgroundApplication,
    Unknown,
}

impl ProcessCategory {
    pub fn label(self) -> &'static str {
        match self {
            ProcessCategory::WindowsSystem => "Windows System",
            ProcessCategory::Security => "Security",
            ProcessCategory::UserApplication => "User Application",
            ProcessCategory::GamingApplication => "Gaming Application",
            ProcessCategory::GamingService => "Gaming Service",
            ProcessCategory::BackgroundApplication => "Background Application",
            ProcessCategory::Unknown => "Unknown",
        }
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub exe_path: Option<String>,
    pub memory_bytes: u64,
    pub cpu_percent: f32,
    pub publisher: Option<String>,
    pub category: ProcessCategory,
    pub category_label: String,
    pub protected: bool,
    pub protection_reason: Option<String>,
    pub excluded: bool,
    pub has_window: bool,
    pub status: String,
    pub start_time: u64,
    pub game_name: Option<String>,
    pub services: Vec<String>,
    pub session_id: Option<u32>,
}

static WINDOWS_DIR: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| paths::normalize(&paths::KnownDirs::detect().windows));

/// Classify a process. Pure function over facts + safety rules (unit tested).
pub fn classify(f: &ProcessFacts, safety: &SafetyManager) -> (ProcessCategory, Option<String>) {
    let name = f.name.to_lowercase();
    let exe_n = f.exe_path.as_deref().map(paths::normalize_str);
    if f.pid <= 4 || kl::contains(kl::WINDOWS_SYSTEM_PROCESSES, &name) {
        return (ProcessCategory::WindowsSystem, None);
    }
    if kl::contains(kl::SECURITY_PROCESSES, &name) || exe_n.as_deref().is_some_and(|e| kl::contains_keyword(kl::SECURITY_KEYWORDS, e)) {
        return (ProcessCategory::Security, None);
    }
    if let Some(e) = &exe_n {
        if let Some(g) = safety.game_for_path(e) {
            return (ProcessCategory::GamingApplication, Some(g.game_name.clone()));
        }
    }
    if kl::contains(kl::GAMING_SERVICE_PROCESSES, &name) {
        return (ProcessCategory::GamingService, None);
    }
    if kl::contains(kl::LAUNCHER_PROCESSES, &name) || exe_n.as_deref().is_some_and(|e| safety.is_launcher_path(e)) {
        return (ProcessCategory::GamingApplication, None);
    }
    if let Some(e) = &exe_n {
        if paths::is_within(e, &WINDOWS_DIR) {
            return (ProcessCategory::WindowsSystem, None);
        }
    }
    if exe_n.is_none() {
        return (ProcessCategory::Unknown, None);
    }
    if f.session_id == Some(0) || !f.hosted_services.is_empty() {
        return (ProcessCategory::BackgroundApplication, None);
    }
    if f.has_window {
        return (ProcessCategory::UserApplication, None);
    }
    (ProcessCategory::BackgroundApplication, None)
}

pub fn refresh_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing().with_memory().with_cpu().with_exe(UpdateKind::OnlyIfNotSet)
}

/// Build the classified process list from an already refreshed `System`.
pub fn build_list(
    sys: &System,
    safety: &SafetyManager,
    publishers: &mut PublisherCache,
    services_by_pid: &HashMap<u32, Vec<String>>,
) -> Vec<ProcessInfo> {
    let windows = winutil::pids_with_visible_windows();
    let cpus = sys.cpus().len().max(1) as f32;
    let mut out = Vec::with_capacity(sys.processes().len());
    for (pid, p) in sys.processes() {
        // Skip thread entries (Linux only) and the idle pseudo-process.
        let pid = pid.as_u32();
        let name = p.name().to_string_lossy().to_string();
        let exe = p.exe().map(|e| e.to_string_lossy().to_string()).filter(|s| !s.is_empty());
        let facts = ProcessFacts {
            pid,
            name: name.clone(),
            exe_path: exe.clone(),
            session_id: winutil::session_id(pid),
            has_window: windows.contains(&pid),
            hosted_services: services_by_pid.get(&pid).cloned().unwrap_or_default(),
        };
        let (category, game) = classify(&facts, safety);
        let reason = safety.process_block_reason(&facts);
        let publisher = exe.as_deref().and_then(|e| publishers.get(e));
        out.push(ProcessInfo {
            pid,
            parent_pid: p.parent().map(|x| x.as_u32()),
            exe_path: exe.map(|e| paths::redact(&e)),
            memory_bytes: p.memory(),
            cpu_percent: (p.cpu_usage() / cpus).clamp(0.0, 100.0),
            publisher,
            category_label: category.label().into(),
            category,
            protected: reason.is_some(),
            excluded: safety.is_process_excluded(&name),
            protection_reason: reason,
            has_window: facts.has_window,
            status: "Running".into(),
            start_time: p.start_time(),
            game_name: game,
            services: facts.hosted_services,
            session_id: facts.session_id,
            name,
        });
    }
    out.sort_by(|a, b| b.memory_bytes.cmp(&a.memory_bytes));
    out
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CloseRequest {
    pub pid: u32,
    /// Start time from the snapshot the user looked at; protects against PID reuse.
    pub start_time: u64,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CloseOutcome {
    Closed,
    StillRunning,
    NeedsForce,
    Refused,
    NotFound,
    Failed,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CloseResult {
    pub pid: u32,
    pub name: String,
    pub outcome: CloseOutcome,
    pub message: String,
    pub freed_estimate_bytes: u64,
}

/// Close processes after re-verifying identity and protection.
///
/// * `force == false`: graceful `WM_CLOSE` only. Windowless processes report
///   `NeedsForce` and are left running.
/// * `force == true`: graceful first, then `TerminateProcess` for whatever is
///   still running. The UI only sends this after a second, explicit confirmation.
pub fn close_processes(
    sys: &mut System,
    requests: &[CloseRequest],
    force: bool,
    safety: &SafetyManager,
    services_by_pid: &HashMap<u32, Vec<String>>,
) -> Vec<CloseResult> {
    let pids: Vec<Pid> = requests.iter().map(|r| Pid::from_u32(r.pid)).collect();
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&pids), true, refresh_kind());
    let windows: HashSet<u32> = winutil::pids_with_visible_windows();

    // Validate everything first (sequential), then close in parallel.
    let mut results: Vec<Option<CloseResult>> = Vec::new();
    let mut to_close: Vec<(usize, u32, String, u64)> = Vec::new();
    for (i, r) in requests.iter().enumerate() {
        let Some(p) = sys.process(Pid::from_u32(r.pid)) else {
            results.push(Some(CloseResult { pid: r.pid, name: String::new(), outcome: CloseOutcome::NotFound, message: "The process has already exited".into(), freed_estimate_bytes: 0 }));
            continue;
        };
        let name = p.name().to_string_lossy().to_string();
        if p.start_time() != r.start_time {
            results.push(Some(CloseResult { pid: r.pid, name, outcome: CloseOutcome::Refused, message: "The process changed since the list was refreshed (PID reused). Refresh and try again.".into(), freed_estimate_bytes: 0 }));
            continue;
        }
        let facts = ProcessFacts {
            pid: r.pid,
            name: name.clone(),
            exe_path: p.exe().map(|e| e.to_string_lossy().to_string()).filter(|s| !s.is_empty()),
            session_id: winutil::session_id(r.pid),
            has_window: windows.contains(&r.pid),
            hosted_services: services_by_pid.get(&r.pid).cloned().unwrap_or_default(),
        };
        if let Some(reason) = safety.process_block_reason(&facts) {
            results.push(Some(CloseResult { pid: r.pid, name, outcome: CloseOutcome::Refused, message: format!("Protected: {reason}"), freed_estimate_bytes: 0 }));
            continue;
        }
        to_close.push((i, r.pid, name, p.memory()));
        results.push(None);
    }

    let closed: Vec<(usize, CloseResult)> = std::thread::scope(|s| {
        let handles: Vec<_> = to_close
            .iter()
            .map(|(i, pid, name, mem)| {
                let (i, pid, name, mem) = (*i, *pid, name.clone(), *mem);
                s.spawn(move || {
                    let g = winutil::close_gracefully(pid, Duration::from_secs(6));
                    let res = match (g, force) {
                        (GracefulResult::Exited, _) => CloseResult { pid, name, outcome: CloseOutcome::Closed, message: "Closed normally".into(), freed_estimate_bytes: mem },
                        (other, true) => match winutil::terminate(pid) {
                            Ok(()) => CloseResult { pid, name, outcome: CloseOutcome::Closed, message: if other == GracefulResult::NoWindow { "Ended (no window to close)".into() } else { "Ended after it did not close normally".into() }, freed_estimate_bytes: mem },
                            Err(e) => CloseResult { pid, name, outcome: CloseOutcome::Failed, message: e, freed_estimate_bytes: 0 },
                        },
                        (GracefulResult::StillRunning, false) => CloseResult { pid, name, outcome: CloseOutcome::StillRunning, message: "Asked to close but still running — it may be showing a save prompt".into(), freed_estimate_bytes: 0 },
                        (GracefulResult::NoWindow, false) => CloseResult { pid, name, outcome: CloseOutcome::NeedsForce, message: "Has no window to close; ending it requires your extra confirmation".into(), freed_estimate_bytes: 0 },
                    };
                    (i, res)
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    for (i, r) in closed {
        results[i] = Some(r);
    }
    results.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safety_manager::{GameDirRule, SafetyConfig};
    use std::path::PathBuf;

    fn mgr() -> SafetyManager {
        SafetyManager::new(SafetyConfig {
            game_dirs: vec![GameDirRule { game_id: "x".into(), game_name: "Mock Game".into(), dir: r"E:\Games\Mock".into(), protected: true }],
            launcher_dirs: vec![PathBuf::from(r"C:\Program Files\Epic Games\Launcher")],
            self_pid: 1,
            ..Default::default()
        })
    }

    fn facts(name: &str, exe: Option<&str>, window: bool) -> ProcessFacts {
        ProcessFacts { pid: 4242, name: name.into(), exe_path: exe.map(String::from), session_id: Some(1), has_window: window, hosted_services: vec![] }
    }

    #[test]
    fn classifies_all_categories() {
        let m = mgr();
        assert_eq!(classify(&facts("lsass.exe", Some(r"C:\Windows\System32\lsass.exe"), false), &m).0, ProcessCategory::WindowsSystem);
        assert_eq!(classify(&facts("MsMpEng.exe", None, false), &m).0, ProcessCategory::Security);
        assert_eq!(classify(&facts("x.exe", Some(r"C:\Program Files\Malwarebytes\x.exe"), false), &m).0, ProcessCategory::Security);
        let (c, g) = classify(&facts("mock.exe", Some(r"E:\Games\Mock\bin\mock.exe"), true), &m);
        assert_eq!(c, ProcessCategory::GamingApplication);
        assert_eq!(g.as_deref(), Some("Mock Game"));
        assert_eq!(classify(&facts("EasyAntiCheat.exe", Some(r"C:\Program Files (x86)\EasyAntiCheat\EasyAntiCheat.exe"), false), &m).0, ProcessCategory::GamingService);
        assert_eq!(classify(&facts("steam.exe", Some(r"D:\Steam\steam.exe"), true), &m).0, ProcessCategory::GamingApplication);
        assert_eq!(classify(&facts("EpicWebHelper2.exe", Some(r"C:\Program Files\Epic Games\Launcher\Engine\x.exe"), false), &m).0, ProcessCategory::GamingApplication);
        assert_eq!(classify(&facts("notepad.exe", Some(r"C:\Windows\System32\notepad.exe"), true), &m).0, ProcessCategory::WindowsSystem);
        assert_eq!(classify(&facts("code.exe", Some(r"C:\Apps\Code\code.exe"), true), &m).0, ProcessCategory::UserApplication);
        assert_eq!(classify(&facts("updater.exe", Some(r"C:\Apps\Foo\updater.exe"), false), &m).0, ProcessCategory::BackgroundApplication);
        assert_eq!(classify(&facts("mystery.exe", None, false), &m).0, ProcessCategory::Unknown);
    }

    #[test]
    fn game_and_anticheat_processes_are_protected() {
        let m = mgr();
        assert!(m.process_block_reason(&facts("mock.exe", Some(r"E:\Games\Mock\mock.exe"), true)).is_some());
        assert!(m.process_block_reason(&facts("BEService.exe", Some(r"C:\Program Files (x86)\Common Files\BattlEye\BEService.exe"), false)).is_some());
        assert!(m.process_block_reason(&facts("vgc.exe", Some(r"C:\Program Files\Riot Vanguard\vgc.exe"), false)).is_some());
        assert!(m.process_block_reason(&facts("code.exe", Some(r"C:\Apps\Code\code.exe"), true)).is_none());
    }
}
