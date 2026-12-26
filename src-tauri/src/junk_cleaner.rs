//! Safe cleanup of items selected from a scan.
//!
//! The frontend only sends candidate **IDs** from the last scan — never paths
//! — so it cannot ask for arbitrary files to be deleted. Every item is
//! re-validated immediately before deletion:
//!
//! 1. RED items are never deleted; YELLOW items need explicit approval;
//! 2. the file must be unchanged since the scan (size + modification time);
//! 3. it must pass [`SafetyManager::validate_deletion`] (inside its junk
//!    location both lexically and canonically, not protected, not a link,
//!    not a system file, not sensitive) using the *current* game database;
//! 4. it must not be in use by another process.
//!
//! Empty folders go through [`crate::empty_folders::remove`] instead, which can
//! only remove folders that hold nothing.
//!
//! By default files are moved to the Recycle Bin so the cleanup can be undone.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::empty_folders;
use crate::junk_scanner::{Candidate, CandidateKind, ScanResult, Safety};
use crate::paths;
use crate::safety_manager::{is_reparse_point, SafetyManager};
use crate::winutil;

const RECYCLE_BATCH: usize = 100;
const MAX_REPORTED_SKIPS: usize = 300;

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CleanRequest {
    pub scan_id: u64,
    pub ids: Vec<u64>,
    /// The user explicitly approved YELLOW (optional) items in this selection.
    pub approve_yellow: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct CleanOptions {
    pub use_recycle_bin: bool,
    pub elevated: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CleanProgress {
    pub processed: usize,
    pub total: usize,
    pub deleted: usize,
    pub bytes: u64,
    pub current: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SkippedItem {
    pub display_path: String,
    pub reason: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReport {
    pub scan_id: u64,
    pub requested: usize,
    pub deleted_count: usize,
    /// How many of the deleted items were empty folders (never recycled).
    pub folders_removed: usize,
    pub deleted_bytes: u64,
    pub skipped_count: usize,
    pub failed_count: usize,
    pub skipped: Vec<SkippedItem>,
    pub special_results: Vec<String>,
    pub cancelled: bool,
    pub recycled: bool,
    pub duration_ms: u64,
}

impl CleanupReport {
    fn skip(&mut self, c: &Candidate, reason: impl Into<String>) {
        self.skipped_count += 1;
        if self.skipped.len() < MAX_REPORTED_SKIPS {
            self.skipped.push(SkippedItem { display_path: c.display_path.clone(), reason: reason.into() });
        }
    }
    fn fail(&mut self, c: &Candidate, reason: impl Into<String>) {
        self.failed_count += 1;
        if self.skipped.len() < MAX_REPORTED_SKIPS {
            self.skipped.push(SkippedItem { display_path: c.display_path.clone(), reason: format!("Failed: {}", reason.into()) });
        }
    }
}

/// Checks that apply to files and folders alike.
fn check_approval(c: &Candidate, req: &CleanRequest, opts: &CleanOptions) -> Result<(), String> {
    match c.safety {
        Safety::Red => return Err("RED items are never deleted".into()),
        Safety::Yellow if !req.approve_yellow => return Err("Optional (YELLOW) item not approved".into()),
        _ => {}
    }
    if c.requires_admin && !opts.elevated {
        return Err("Requires administrator — restart the app as administrator to clean this".into());
    }
    Ok(())
}

/// Pre-deletion checks for one file candidate. Returns the reason to skip.
pub fn precheck(c: &Candidate, req: &CleanRequest, opts: &CleanOptions, safety: &SafetyManager) -> Result<(), String> {
    check_approval(c, req, opts)?;
    if c.kind != CandidateKind::File {
        return Err("Not a file".into());
    }
    let meta = std::fs::symlink_metadata(&c.path).map_err(|_| "No longer exists".to_string())?;
    if meta.len() != c.size {
        return Err("Changed since the scan".into());
    }
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
    if mtime != c.modified {
        return Err("Changed since the scan".into());
    }
    safety.validate_deletion(&c.path, &c.root)?;
    if winutil::is_file_locked(&c.path) {
        return Err("In use by a running program".into());
    }
    Ok(())
}

fn run_hidden(program: &str, args: &[&str]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("could not start {program}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().chars().take(400).collect())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().chars().take(400).collect::<String>();
        Err(if err.is_empty() { format!("{program} exited with {}", out.status) } else { err })
    }
}

fn system_tool(name: &str) -> String {
    let k = paths::KnownDirs::detect();
    k.windows.join("System32").join(name).to_string_lossy().to_string()
}

fn run_special(c: &Candidate, req: &CleanRequest, opts: &CleanOptions, report: &mut CleanupReport) {
    if !req.approve_yellow {
        report.skip(c, "Optional (YELLOW) item not approved");
        return;
    }
    if c.requires_admin && !opts.elevated {
        report.skip(c, "Requires administrator — restart the app as administrator");
        return;
    }
    let result = match c.kind {
        CandidateKind::RecycleBin => winutil::empty_recycle_bin().map(|_| "Recycle Bin emptied".to_string()),
        CandidateKind::DeliveryOptimization => run_hidden(
            &system_tool(r"WindowsPowerShell\v1.0\powershell.exe"),
            &["-NoProfile", "-NonInteractive", "-Command", "Delete-DeliveryOptimizationCache -Force"],
        )
        .map(|_| "Delivery Optimization cache cleared by Windows".to_string()),
        CandidateKind::ComponentCleanup => run_hidden(&system_tool("Dism.exe"), &["/Online", "/Cleanup-Image", "/StartComponentCleanup", "/Quiet", "/NoRestart"])
            .map(|_| "Windows component store cleaned by DISM".to_string()),
        _ => return,
    };
    match result {
        Ok(msg) => {
            report.deleted_count += 1;
            report.deleted_bytes += c.size;
            report.special_results.push(msg);
        }
        Err(e) => {
            report.special_results.push(format!("{}: {}", c.location_label, e));
            report.fail(c, e);
        }
    }
}

/// Remove folders left empty by the cleanup (never the location root itself).
fn remove_empty_dirs(dirs: &BTreeSet<(PathBuf, PathBuf)>, safety: &SafetyManager) {
    // Deepest first.
    let mut list: Vec<&(PathBuf, PathBuf)> = dirs.iter().collect();
    list.sort_by_key(|(d, _)| std::cmp::Reverse(d.components().count()));
    for (dir, root) in list {
        let mut cur: Option<&Path> = Some(dir.as_path());
        while let Some(d) = cur {
            let dn = paths::normalize(d);
            let rn = paths::normalize(root);
            if dn == rn || !paths::is_within(&dn, &rn) {
                break;
            }
            let Ok(meta) = std::fs::symlink_metadata(d) else { break };
            if is_reparse_point(&meta) || safety.path_protection(d).is_some() {
                break;
            }
            // remove_dir only succeeds on empty folders.
            if std::fs::remove_dir(d).is_err() {
                break;
            }
            cur = d.parent();
        }
    }
}

pub fn clean(
    scan: &ScanResult,
    req: &CleanRequest,
    safety: &SafetyManager,
    opts: CleanOptions,
    cancel: &AtomicBool,
    progress: &dyn Fn(CleanProgress),
) -> CleanupReport {
    let started = Instant::now();
    let mut report = CleanupReport { scan_id: req.scan_id, recycled: opts.use_recycle_bin, ..Default::default() };
    if scan.summary.scan_id != req.scan_id {
        report.special_results.push("The scan results are out of date. Please scan again.".into());
        return report;
    }
    let by_id: HashMap<u64, &Candidate> = scan.candidates.iter().map(|c| (c.id, c)).collect();
    let mut selected: Vec<&Candidate> = req.ids.iter().filter_map(|id| by_id.get(id).copied()).collect();
    selected.sort_by_key(|c| c.id);
    selected.dedup_by_key(|c| c.id);
    report.requested = selected.len();
    let total = selected.len();

    // Empty the Recycle Bin first, so files recycled by this cleanup stay recoverable.
    for c in selected.iter().filter(|c| c.kind == CandidateKind::RecycleBin) {
        run_special(c, req, &opts, &mut report);
    }

    let mut batch: Vec<&Candidate> = Vec::new();
    let mut touched_dirs: BTreeSet<(PathBuf, PathBuf)> = BTreeSet::new();
    let flush = |batch: &mut Vec<&Candidate>, report: &mut CleanupReport, touched: &mut BTreeSet<(PathBuf, PathBuf)>| {
        if batch.is_empty() {
            return;
        }
        let paths: Vec<&Path> = batch.iter().map(|c| c.path.as_path()).collect();
        match winutil::recycle_files(&paths) {
            Ok(()) => {
                for c in batch.iter() {
                    if c.path.exists() {
                        report.fail(c, "Could not be moved to the Recycle Bin");
                    } else {
                        report.deleted_count += 1;
                        report.deleted_bytes += c.size;
                        if let Some(p) = c.path.parent() {
                            touched.insert((p.to_path_buf(), c.root.clone()));
                        }
                    }
                }
            }
            Err(e) => {
                // Count what actually moved; never fall back to permanent deletion.
                for c in batch.iter() {
                    if c.path.exists() {
                        report.fail(c, e.clone());
                    } else {
                        report.deleted_count += 1;
                        report.deleted_bytes += c.size;
                    }
                }
            }
        }
        batch.clear();
    };

    for (i, c) in selected.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        if i % 50 == 0 {
            progress(CleanProgress { processed: i, total, deleted: report.deleted_count, bytes: report.deleted_bytes, current: c.location_label.clone() });
        }
        match c.kind {
            // Folders come last: files inside their parents are gone by then.
            CandidateKind::RecycleBin | CandidateKind::EmptyFolder => continue,
            CandidateKind::DeliveryOptimization | CandidateKind::ComponentCleanup => {
                run_special(c, req, &opts, &mut report);
                continue;
            }
            CandidateKind::ProtectedFolder => {
                report.skip(c, "Protected folders are never cleaned");
                continue;
            }
            CandidateKind::File => {}
        }
        if let Err(why) = precheck(c, req, &opts, safety) {
            report.skip(c, why);
            continue;
        }
        if opts.use_recycle_bin {
            batch.push(c);
            if batch.len() >= RECYCLE_BATCH {
                flush(&mut batch, &mut report, &mut touched_dirs);
            }
        } else {
            match std::fs::remove_file(&c.path) {
                Ok(()) => {
                    report.deleted_count += 1;
                    report.deleted_bytes += c.size;
                    if let Some(p) = c.path.parent() {
                        touched_dirs.insert((p.to_path_buf(), c.root.clone()));
                    }
                }
                Err(e) => report.fail(c, e.to_string()),
            }
        }
    }
    flush(&mut batch, &mut report, &mut touched_dirs);
    let folders: Vec<&Candidate> = selected.iter().copied().filter(|c| c.kind == CandidateKind::EmptyFolder).collect();
    for (i, c) in folders.iter().enumerate() {
        if report.cancelled || cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        if i % 50 == 0 {
            progress(CleanProgress { processed: total - folders.len() + i, total, deleted: report.deleted_count, bytes: report.deleted_bytes, current: c.location_label.clone() });
        }
        match check_approval(c, req, &opts).and_then(|_| empty_folders::remove(&c.path, &c.root, c.modified, safety)) {
            Ok(()) => {
                report.deleted_count += 1;
                report.folders_removed += 1;
            }
            Err(why) => report.skip(c, why),
        }
    }
    if !report.cancelled {
        remove_empty_dirs(&touched_dirs, safety);
    }
    progress(CleanProgress { processed: total, total, deleted: report.deleted_count, bytes: report.deleted_bytes, current: String::new() });
    report.duration_ms = started.elapsed().as_millis() as u64;
    report
}
