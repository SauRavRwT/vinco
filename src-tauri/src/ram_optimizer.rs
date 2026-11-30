//! Safe RAM optimization.
//!
//! This module does **not** empty working sets, purge the standby list or use
//! any "memory cleaning" trick. Windows already manages memory well and uses
//! spare RAM as cache, which *helps* performance. The only way this module
//! frees memory is by closing applications **you** choose, gracefully.

use std::collections::HashMap;

use serde::Serialize;

use crate::optimization_engine::{ProfileConfig, ProfileKind};
use crate::process_manager::{CloseRequest, CloseResult, ProcessCategory, ProcessInfo};
use crate::system_monitor::MemoryStats;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub key: String,
    pub name: String,
    pub publisher: Option<String>,
    pub category: ProcessCategory,
    pub category_label: String,
    pub memory_bytes: u64,
    pub process_count: usize,
    /// Processes that receive the close request (windowed main processes when
    /// available; child processes exit with them).
    pub targets: Vec<CloseRequest>,
    pub has_window: bool,
    pub reason: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RamAnalysis {
    pub memory: MemoryStats,
    pub top_processes: Vec<ProcessInfo>,
    pub suggestions: Vec<Suggestion>,
    pub suggested_bytes: u64,
    pub profile: ProfileKind,
    pub threshold_mb: u64,
    pub notes: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OptimizationReport {
    pub before: MemoryStats,
    pub after: MemoryStats,
    pub available_change_bytes: i64,
    pub results: Vec<CloseResult>,
    pub note: String,
}

pub fn notes() -> Vec<String> {
    vec![
        "Windows keeps recently used data in memory as cache. High \"used\" memory is normal and is not wasted.".into(),
        "This optimizer never empties working sets or the standby list — those tricks usually make Windows slower afterwards.".into(),
        "Memory is freed only by closing applications you approve. Applications are asked to close normally so they can save your work.".into(),
    ]
}

/// Group processes by executable and pick eligible suggestions.
pub fn analyze(
    procs: &[ProcessInfo],
    memory: MemoryStats,
    profile: ProfileKind,
    cfg: &ProfileConfig,
    foreground_pid: Option<u32>,
) -> RamAnalysis {
    let threshold = cfg.memory_threshold_mb * 1024 * 1024;
    let mut groups: HashMap<String, Vec<&ProcessInfo>> = HashMap::new();
    for p in procs {
        let key = p.exe_path.clone().unwrap_or_else(|| p.name.clone()).to_lowercase();
        groups.entry(key).or_default().push(p);
    }
    let mut suggestions = Vec::new();
    if cfg.suggest_process_closing {
        for (key, members) in groups {
            // A group is only eligible if *every* member is eligible.
            let eligible = members.iter().all(|p| {
                !p.protected
                    && !p.excluded
                    && p.exe_path.is_some()
                    && Some(p.pid) != foreground_pid
                    && (p.category == ProcessCategory::UserApplication
                        || (cfg.include_background_apps && p.category == ProcessCategory::BackgroundApplication))
            });
            if !eligible {
                continue;
            }
            let total: u64 = members.iter().map(|p| p.memory_bytes).sum();
            if total < threshold {
                continue;
            }
            let windowed: Vec<&&ProcessInfo> = members.iter().filter(|p| p.has_window).collect();
            let targets: Vec<CloseRequest> = if windowed.is_empty() {
                members.iter().map(|p| CloseRequest { pid: p.pid, start_time: p.start_time }).collect()
            } else {
                windowed.iter().map(|p| CloseRequest { pid: p.pid, start_time: p.start_time }).collect()
            };
            let first = members[0];
            let has_window = !windowed.is_empty();
            suggestions.push(Suggestion {
                key,
                name: first.name.clone(),
                publisher: first.publisher.clone(),
                category: first.category,
                category_label: first.category_label.clone(),
                memory_bytes: total,
                process_count: members.len(),
                targets,
                has_window,
                reason: if has_window {
                    format!("Open application using {} MB", total / 1024 / 1024)
                } else {
                    format!("Background application using {} MB (no window — closing ends it)", total / 1024 / 1024)
                },
            });
        }
    }
    suggestions.sort_by(|a, b| b.memory_bytes.cmp(&a.memory_bytes));
    suggestions.truncate(20);
    RamAnalysis {
        suggested_bytes: suggestions.iter().map(|s| s.memory_bytes).sum(),
        top_processes: procs.iter().take(30).cloned().collect(),
        memory,
        suggestions,
        profile,
        threshold_mb: cfg.memory_threshold_mb,
        notes: notes(),
    }
}

pub fn report(before: MemoryStats, after: MemoryStats, results: Vec<CloseResult>) -> OptimizationReport {
    let change = after.available as i64 - before.available as i64;
    OptimizationReport {
        note: if change > 0 {
            "Available memory increased because the selected applications were closed. Windows will reuse free memory for caching over time — that is normal and good.".into()
        } else {
            "Available memory did not increase noticeably. Windows may have immediately reused the memory, or applications are still closing.".into()
        },
        available_change_bytes: change,
        before,
        after,
        results,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, name: &str, mem_mb: u64, cat: ProcessCategory, protected: bool, window: bool) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: None,
            name: name.into(),
            exe_path: Some(format!(r"C:\Apps\{name}")),
            memory_bytes: mem_mb * 1024 * 1024,
            cpu_percent: 0.0,
            publisher: None,
            category: cat,
            category_label: cat.label().into(),
            protected,
            protection_reason: protected.then(|| "x".into()),
            excluded: false,
            has_window: window,
            status: "Running".into(),
            start_time: 1,
            game_name: None,
            services: vec![],
            session_id: Some(1),
        }
    }

    #[test]
    fn suggests_only_eligible_apps_above_threshold() {
        let procs = vec![
            p(10, "big.exe", 900, ProcessCategory::UserApplication, false, true),
            p(11, "game.exe", 4000, ProcessCategory::GamingApplication, true, true),
            p(12, "small.exe", 20, ProcessCategory::UserApplication, false, true),
            p(13, "bg.exe", 500, ProcessCategory::BackgroundApplication, false, false),
            p(14, "MsMpEng.exe", 600, ProcessCategory::Security, true, false),
        ];
        let mut cfg = ProfileConfig::custom_default();
        cfg.memory_threshold_mb = 300;
        cfg.include_background_apps = false;
        let a = analyze(&procs, MemoryStats::default(), ProfileKind::Custom, &cfg, None);
        let names: Vec<_> = a.suggestions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["big.exe"]);
        cfg.include_background_apps = true;
        let a = analyze(&procs, MemoryStats::default(), ProfileKind::Custom, &cfg, None);
        assert_eq!(a.suggestions.len(), 2);
        assert!(a.suggestions.iter().all(|s| s.name != "game.exe" && s.name != "MsMpEng.exe"));
    }

    #[test]
    fn never_suggests_foreground_or_partially_protected_groups() {
        let mut child = p(21, "app.exe", 400, ProcessCategory::UserApplication, true, false);
        child.exe_path = Some(r"C:\Apps\app.exe".into());
        let procs = vec![p(20, "app.exe", 400, ProcessCategory::UserApplication, false, true), child];
        let cfg = ProfileConfig::custom_default();
        assert!(analyze(&procs, MemoryStats::default(), ProfileKind::Custom, &cfg, None).suggestions.is_empty());
        let procs = vec![p(30, "fg.exe", 900, ProcessCategory::UserApplication, false, true)];
        assert!(analyze(&procs, MemoryStats::default(), ProfileKind::Custom, &cfg, Some(30)).suggestions.is_empty());
    }

    #[test]
    fn group_targets_windowed_processes() {
        let mut a = p(40, "browser.exe", 300, ProcessCategory::UserApplication, false, true);
        let mut b = p(41, "browser.exe", 300, ProcessCategory::UserApplication, false, false);
        a.exe_path = Some(r"C:\B\browser.exe".into());
        b.exe_path = a.exe_path.clone();
        let cfg = ProfileConfig::custom_default();
        let r = analyze(&[a, b], MemoryStats::default(), ProfileKind::Custom, &cfg, None);
        assert_eq!(r.suggestions.len(), 1);
        assert_eq!(r.suggestions[0].process_count, 2);
        assert_eq!(r.suggestions[0].targets.len(), 1);
        assert_eq!(r.suggestions[0].targets[0].pid, 40);
    }
}
