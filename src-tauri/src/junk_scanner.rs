//! Junk-file scanner (scan only — never deletes).
//!
//! Only an explicit allow-list of Windows junk locations is scanned. Every
//! file found is additionally checked against the protected-path registry
//! (games, launchers, user data, security software, system folders) and given
//! a safety classification:
//!
//! * **GREEN** — temporary data that Windows or the owning app recreates;
//! * **YELLOW** — optional cleanup that needs explicit approval;
//! * **RED** — protected, sensitive or in use; never deleted.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Instant, SystemTime};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::empty_folders::{self, EmptyFolder, Place};
use crate::paths::{self, KnownDirs};
use crate::safety_manager::{is_cloud_placeholder, is_reparse_point, is_system_file, ProtectionKind, SafetyManager};
use crate::winutil;

pub const MAX_CANDIDATES: usize = 150_000;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum Safety {
    Green,
    Yellow,
    Red,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum JunkCategory {
    TempFiles,
    RecycleBin,
    CrashDumps,
    ErrorReports,
    ThumbnailCache,
    LogFiles,
    AppTemp,
    BrowserCache,
    DeliveryOptimization,
    WindowsUpdate,
    EmptyFolders,
}

impl JunkCategory {
    pub fn label(self) -> &'static str {
        match self {
            JunkCategory::TempFiles => "Temporary files",
            JunkCategory::RecycleBin => "Recycle Bin",
            JunkCategory::CrashDumps => "Crash dumps",
            JunkCategory::ErrorReports => "Windows error reports",
            JunkCategory::ThumbnailCache => "Thumbnail cache",
            JunkCategory::LogFiles => "Old log files",
            JunkCategory::AppTemp => "Application temporary files",
            JunkCategory::BrowserCache => "Browser cache",
            JunkCategory::DeliveryOptimization => "Delivery Optimization cache",
            JunkCategory::WindowsUpdate => "Windows Update cleanup",
            JunkCategory::EmptyFolders => "Empty folders",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CandidateKind {
    File,
    /// A folder without any file in it (see [`crate::empty_folders`]).
    EmptyFolder,
    /// A protected folder found inside a junk location (shown, never cleaned).
    ProtectedFolder,
    RecycleBin,
    DeliveryOptimization,
    ComponentCleanup,
}

#[derive(Clone, Copy, Debug)]
pub enum Filter {
    All,
    /// File name prefix + extension (both lower-case).
    PrefixExt(&'static str, &'static str),
    Extensions(&'static [&'static str]),
    ExactName(&'static str),
    /// Extensions, but only files not modified for this many days.
    OldExtensions(u64, &'static [&'static str]),
}

impl Filter {
    fn matches(&self, name_lower: &str, age_days: Option<u64>) -> bool {
        let ext = Path::new(name_lower).extension().and_then(|e| e.to_str()).unwrap_or("");
        match self {
            Filter::All => true,
            Filter::PrefixExt(p, e) => name_lower.starts_with(p) && ext == *e,
            Filter::Extensions(list) => list.contains(&ext),
            Filter::ExactName(n) => name_lower == *n,
            Filter::OldExtensions(days, list) => list.contains(&ext) && age_days.is_some_and(|a| a >= *days),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ScanLocation {
    pub key: String,
    pub label: String,
    pub category: JunkCategory,
    pub root: PathBuf,
    pub recursive: bool,
    pub filter: Filter,
    pub base_safety: Safety,
    /// GREEN files modified more recently than this are downgraded to YELLOW.
    pub green_min_age_hours: Option<u64>,
    pub requires_admin: bool,
    pub note: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: u64,
    pub kind: CandidateKind,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip)]
    pub root: PathBuf,
    pub display_path: String,
    pub file_name: String,
    pub location_key: String,
    pub location_label: String,
    pub category: JunkCategory,
    pub size: u64,
    pub modified: Option<i64>,
    pub safety: Safety,
    pub reason: String,
    pub excluded: bool,
    pub requires_admin: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct GroupSummary {
    pub key: String,
    pub label: String,
    pub category: Option<JunkCategory>,
    pub category_label: String,
    pub root_display: String,
    pub count: usize,
    pub bytes: u64,
    pub green: usize,
    pub yellow: usize,
    pub red: usize,
    pub green_bytes: u64,
    pub yellow_bytes: u64,
    pub requires_admin: bool,
    pub accessible: bool,
    pub note: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanTotals {
    pub count: usize,
    pub bytes: u64,
    pub green: usize,
    pub yellow: usize,
    pub red: usize,
    pub green_bytes: u64,
    pub yellow_bytes: u64,
    pub reclaimable_bytes: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    pub scan_id: u64,
    pub finished_at: String,
    pub duration_ms: u64,
    pub groups: Vec<GroupSummary>,
    pub totals: ScanTotals,
    pub errors: Vec<String>,
    pub truncated: bool,
    pub cancelled: bool,
    pub elevated: bool,
    pub browser_caches_included: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ScanResult {
    pub summary: ScanSummary,
    pub candidates: Vec<Candidate>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub location: String,
    pub index: usize,
    pub total: usize,
    pub found: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ScanOptions {
    pub include_browser_caches: bool,
    pub include_special: bool,
}

/// Chromium / Firefox cache folders for every browser profile.
pub fn browser_cache_dirs(k: &KnownDirs) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for (browser, rel) in [
        ("Google Chrome", r"Google\Chrome\User Data"),
        ("Microsoft Edge", r"Microsoft\Edge\User Data"),
        ("Brave", r"BraveSoftware\Brave-Browser\User Data"),
        ("Vivaldi", r"Vivaldi\User Data"),
        ("Opera", r"Opera Software\Opera Stable"),
    ] {
        let ud = k.local_app_data.join(rel);
        let Ok(rd) = std::fs::read_dir(&ud) else { continue };
        let mut profiles: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                n == "default" || n.starts_with("profile ") || n == "guest profile"
            })
            .collect();
        profiles.push(ud.clone()); // Opera keeps caches at the root
        for prof in profiles {
            let pname = if prof == ud { String::new() } else { prof.file_name().map(|n| format!(" ({})", n.to_string_lossy())).unwrap_or_default() };
            for sub in [r"Cache\Cache_Data", "Code Cache", "GPUCache"] {
                let d = prof.join(sub);
                if d.is_dir() {
                    out.push((format!("{browser}{pname}"), d));
                }
            }
        }
    }
    let ff = k.local_app_data.join(r"Mozilla\Firefox\Profiles");
    if let Ok(rd) = std::fs::read_dir(&ff) {
        for e in rd.flatten() {
            let d = e.path().join("cache2");
            if d.is_dir() {
                out.push(("Mozilla Firefox".to_string(), d));
            }
        }
    }
    out
}

/// `TempState` folders of Microsoft Store apps (documented as temporary).
/// Game and Xbox packages are skipped entirely.
pub fn uwp_temp_dirs(k: &KnownDirs) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(k.local_app_data.join("Packages")) else { return out };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if ["xbox", "gaming", "game", "minecraft", "solitaire", "bethesda", "ea.", "ubisoft", "mojang"].iter().any(|s| n.contains(s)) {
            continue;
        }
        let d = e.path().join("TempState");
        if d.is_dir() {
            out.push(d);
        }
    }
    out
}

pub fn default_locations(k: &KnownDirs, opts: &ScanOptions) -> Vec<ScanLocation> {
    let loc = |key: &str, label: &str, category, root: PathBuf, recursive, filter, base_safety, age: Option<u64>, admin: bool, note: Option<&str>| ScanLocation {
        key: key.into(),
        label: label.into(),
        category,
        root,
        recursive,
        filter,
        base_safety,
        green_min_age_hours: age,
        requires_admin: admin,
        note: note.map(String::from),
    };
    use JunkCategory::*;
    use Safety::*;
    let mut v = vec![
        loc("user_temp", "User temporary files", TempFiles, k.temp.clone(), true, Filter::All, Green, Some(24), false, Some("Files changed in the last 24 hours are left for your review (YELLOW).")),
        loc("windows_temp", "Windows temporary files", TempFiles, k.windows.join("Temp"), true, Filter::All, Green, Some(24), true, None),
        loc("crash_dumps_user", "Application crash dumps", CrashDumps, k.local_app_data.join("CrashDumps"), false, Filter::Extensions(&["dmp"]), Green, None, false, None),
        loc("minidump", "System crash dumps (minidumps)", CrashDumps, k.windows.join("Minidump"), false, Filter::Extensions(&["dmp"]), Yellow, None, true, Some("Useful for diagnosing blue-screen crashes. Keep them if you are troubleshooting.")),
        loc("memory_dmp", "Full memory dump", CrashDumps, k.windows.clone(), false, Filter::ExactName("memory.dmp"), Yellow, None, true, Some("Created after a system crash. Can be very large.")),
        loc("wer_user", "Windows error reports (user)", ErrorReports, k.local_app_data.join(r"Microsoft\Windows\WER"), true, Filter::All, Green, None, false, None),
        loc("wer_archive", "Windows error reports (archived)", ErrorReports, k.program_data.join(r"Microsoft\Windows\WER\ReportArchive"), true, Filter::All, Green, None, true, None),
        loc("wer_queue", "Windows error reports (queued)", ErrorReports, k.program_data.join(r"Microsoft\Windows\WER\ReportQueue"), true, Filter::All, Green, None, true, None),
        loc("wer_temp", "Windows error reports (temporary)", ErrorReports, k.program_data.join(r"Microsoft\Windows\WER\Temp"), true, Filter::All, Green, None, true, None),
        loc("thumbcache", "Thumbnail cache", ThumbnailCache, k.local_app_data.join(r"Microsoft\Windows\Explorer"), false, Filter::PrefixExt("thumbcache_", "db"), Green, None, false, Some("Windows rebuilds thumbnails automatically. Files used by Explorer are skipped.")),
        loc("cbs_logs", "Old servicing logs (CBS)", LogFiles, k.windows.join(r"Logs\CBS"), false, Filter::OldExtensions(30, &["log", "cab"]), Yellow, None, true, Some("Only logs older than 30 days.")),
        loc("dism_logs", "Old DISM logs", LogFiles, k.windows.join(r"Logs\DISM"), false, Filter::OldExtensions(30, &["log", "bak"]), Yellow, None, true, Some("Only logs older than 30 days.")),
        loc("inetcache", "Internet cache used by Windows apps", AppTemp, k.local_app_data.join(r"Microsoft\Windows\INetCache"), true, Filter::All, Yellow, None, false, None),
    ];
    for (i, d) in uwp_temp_dirs(k).into_iter().enumerate() {
        let app = d.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().split('_').next().unwrap_or("").to_string()).unwrap_or_default();
        v.push(loc(&format!("uwp_temp_{i}"), &format!("Store app temp: {app}"), AppTemp, d, true, Filter::All, Green, Some(24), false, None));
    }
    if opts.include_browser_caches {
        for (i, (browser, d)) in browser_cache_dirs(k).into_iter().enumerate() {
            let what = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            v.push(loc(&format!("browser_{i}"), &format!("{browser} — {what}"), BrowserCache, d, true, Filter::All, Yellow, None, false, Some("Close the browser first. Passwords, cookies, history and bookmarks are never touched.")));
        }
    }
    v
}

fn age_days(modified: Option<SystemTime>) -> Option<u64> {
    modified.and_then(|m| SystemTime::now().duration_since(m).ok()).map(|d| d.as_secs() / 86_400)
}

fn age_hours(modified: Option<SystemTime>) -> Option<u64> {
    modified.and_then(|m| SystemTime::now().duration_since(m).ok()).map(|d| d.as_secs() / 3600)
}

pub(crate) fn unix(m: Option<SystemTime>) -> Option<i64> {
    m.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64)
}

/// Classify a single file found in a junk location.
pub fn classify_file(
    path: &Path,
    meta: &std::fs::Metadata,
    loc: &ScanLocation,
    safety: &SafetyManager,
    check_locks: bool,
) -> (Safety, String, bool) {
    if let Some(r) = safety.path_protection_lexical(path) {
        return (Safety::Red, format!("Protected: {}", r.reason), r.kind == ProtectionKind::UserExcluded);
    }
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if let Some(why) = SafetyManager::sensitive_file_reason(name) {
            return (Safety::Red, why, false);
        }
    }
    if is_system_file(meta) {
        return (Safety::Red, "Marked as a Windows system file".into(), false);
    }
    if is_cloud_placeholder(meta) {
        return (Safety::Red, "Cloud (OneDrive) placeholder — never touched".into(), false);
    }
    if check_locks && winutil::is_file_locked(path) {
        return (Safety::Red, "In use by a running program".into(), false);
    }
    let modified = meta.modified().ok();
    if loc.base_safety == Safety::Green {
        if let Some(min) = loc.green_min_age_hours {
            if age_hours(modified).is_none_or(|h| h < min) {
                return (Safety::Yellow, format!("Modified in the last {min} hours — may still be needed"), false);
            }
        }
        return (Safety::Green, format!("{} — safe to remove", loc.category.label()), false);
    }
    (Safety::Yellow, format!("{} — optional, needs your approval", loc.category.label()), false)
}

/// Scan a single location, appending candidates. Returns (accessible, error).
pub fn scan_location(
    loc: &ScanLocation,
    safety: &SafetyManager,
    next_id: &mut u64,
    out: &mut Vec<Candidate>,
    cancel: &AtomicBool,
) -> (bool, Option<String>) {
    if !loc.root.exists() {
        return (true, None);
    }
    if let Ok(m) = std::fs::symlink_metadata(&loc.root) {
        if is_reparse_point(&m) {
            return (true, Some(format!("{}: location is a link — skipped", loc.label)));
        }
    }
    let mut accessible = true;
    let mut err = None;
    let walker = WalkDir::new(&loc.root)
        .follow_links(false)
        .min_depth(1)
        .max_depth(if loc.recursive { 32 } else { 1 })
        .into_iter();
    let mut it = walker;
    loop {
        if cancel.load(Ordering::Relaxed) || out.len() >= MAX_CANDIDATES {
            break;
        }
        let Some(entry) = it.next() else { break };
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                if e.depth() == 0 {
                    accessible = false;
                    err = Some(format!("{}: access denied{}", loc.label, if loc.requires_admin { " — run as administrator to include it" } else { "" }));
                    break;
                }
                continue;
            }
        };
        let Ok(meta) = entry.metadata() else { continue };
        if is_reparse_point(&meta) || entry.path_is_symlink() {
            if entry.file_type().is_dir() {
                it.skip_current_dir();
            }
            continue;
        }
        if entry.file_type().is_dir() {
            if !loc.recursive {
                continue;
            }
            if let Some(r) = safety.path_protection_lexical(entry.path()) {
                it.skip_current_dir();
                out.push(Candidate {
                    id: { *next_id += 1; *next_id },
                    kind: CandidateKind::ProtectedFolder,
                    path: entry.path().to_path_buf(),
                    root: loc.root.clone(),
                    display_path: paths::redact(&entry.path().to_string_lossy()),
                    file_name: entry.file_name().to_string_lossy().to_string(),
                    location_key: loc.key.clone(),
                    location_label: loc.label.clone(),
                    category: loc.category,
                    size: 0,
                    modified: unix(meta.modified().ok()),
                    safety: Safety::Red,
                    reason: format!("Protected folder: {}", r.reason),
                    excluded: r.kind == ProtectionKind::UserExcluded,
                    requires_admin: loc.requires_admin,
                });
            }
            continue;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let name_lower = entry.file_name().to_string_lossy().to_lowercase();
        let modified = meta.modified().ok();
        if !loc.filter.matches(&name_lower, age_days(modified)) {
            continue;
        }
        let (safety_class, reason, excluded) = classify_file(entry.path(), &meta, loc, safety, true);
        out.push(Candidate {
            id: { *next_id += 1; *next_id },
            kind: CandidateKind::File,
            path: entry.path().to_path_buf(),
            root: loc.root.clone(),
            display_path: paths::redact(&entry.path().to_string_lossy()),
            file_name: entry.file_name().to_string_lossy().to_string(),
            location_key: loc.key.clone(),
            location_label: loc.label.clone(),
            category: loc.category,
            size: meta.len(),
            modified: unix(modified),
            safety: safety_class,
            reason,
            excluded,
            requires_admin: loc.requires_admin,
        });
    }
    (accessible, err)
}

const EMPTY_FOLDERS: &str = "empty_folders";
const USER_EMPTY_FOLDERS: &str = "empty_folders_user";
/// Locations scanned at the same time. More would mostly wait for the disk.
const MAX_WORKERS: usize = 4;

/// Empty folders in temporary locations and AppData as candidates of one group.
pub fn empty_folder_candidates(
    src: &empty_folders::Sources,
    safety: &SafetyManager,
    elevated: bool,
    next_id: &mut u64,
    out: &mut Vec<Candidate>,
    cancel: &AtomicBool,
) -> GroupSummary {
    folder_group(
        EMPTY_FOLDERS,
        "Empty folders",
        "Folders with no files inside. Removing them tidies up but does not free space.",
        empty_folders::find(src, safety, elevated, cancel),
        next_id,
        out,
    )
}

/// Empty folders in the user folder as candidates of one group.
pub fn user_folder_candidates(
    src: &empty_folders::Sources,
    safety: &SafetyManager,
    next_id: &mut u64,
    out: &mut Vec<Candidate>,
    cancel: &AtomicBool,
) -> GroupSummary {
    folder_group(
        USER_EMPTY_FOLDERS,
        "Empty folders in your user folder",
        "In Documents, Desktop, Downloads and similar, unchanged for a week. Open the list to keep any you still want.",
        empty_folders::find_in_user_folder(src, safety, cancel),
        next_id,
        out,
    )
}

fn folder_group(key: &str, label: &str, note: &str, found: Vec<EmptyFolder>, next_id: &mut u64, out: &mut Vec<Candidate>) -> GroupSummary {
    let category = JunkCategory::EmptyFolders;
    let mut group = GroupSummary {
        key: key.into(),
        label: label.into(),
        category: Some(category),
        category_label: category.label().into(),
        root_display: label.into(),
        accessible: true,
        note: Some(note.into()),
        ..Default::default()
    };
    for f in found {
        let days = age_days(Some(f.newest)).unwrap_or(0);
        let unchanged = if days == 1 { "1 day".to_string() } else { format!("{days} days") };
        let c = Candidate {
            id: { *next_id += 1; *next_id },
            kind: CandidateKind::EmptyFolder,
            display_path: paths::redact(&f.path.to_string_lossy()),
            file_name: f.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            path: f.path,
            root: f.root,
            location_key: key.into(),
            location_label: label.into(),
            category,
            size: 0,
            modified: unix(Some(f.newest)),
            safety: if f.place == Place::Temp { Safety::Green } else { Safety::Yellow },
            reason: match f.place {
                Place::Temp => format!("Empty temporary folder, unchanged for {unchanged}"),
                Place::AppData => format!("Empty, unchanged for {unchanged}; no installed program with this name was found"),
                Place::User => format!("Empty, unchanged for {unchanged} — keep it if you still plan to use it"),
            },
            excluded: false,
            requires_admin: f.requires_admin,
        };
        add_to_group(&mut group, &c);
        out.push(c);
    }
    group
}

fn special_candidates(k: &KnownDirs, next_id: &mut u64, elevated: bool) -> Vec<(GroupSummary, Candidate)> {
    let mut v = Vec::new();
    let mut mk = |key: &str, label: &str, cat: JunkCategory, kind: CandidateKind, size: u64, reason: &str, admin: bool, note: &str| {
        *next_id += 1;
        let c = Candidate {
            id: *next_id,
            kind,
            path: PathBuf::new(),
            root: PathBuf::new(),
            display_path: label.into(),
            file_name: label.into(),
            location_key: key.into(),
            location_label: label.into(),
            category: cat,
            size,
            modified: None,
            safety: Safety::Yellow,
            reason: reason.into(),
            excluded: false,
            requires_admin: admin,
        };
        let g = GroupSummary {
            key: key.into(),
            label: label.into(),
            category: Some(cat),
            category_label: cat.label().into(),
            root_display: label.into(),
            requires_admin: admin,
            accessible: true,
            note: Some(note.into()),
            ..Default::default()
        };
        (g, c)
    };
    if let Some(rb) = winutil::query_recycle_bin() {
        if rb.items > 0 {
            v.push(mk("recycle_bin", "Recycle Bin", JunkCategory::RecycleBin, CandidateKind::RecycleBin, rb.size,
                &format!("{} deleted item(s) — emptying cannot be undone", rb.items), false,
                "Items you deleted earlier. Check it for anything you still need before emptying."));
        }
    }
    // Delivery Optimization: size measured when readable; cleaned only via the
    // supported Windows cmdlet.
    let do_dirs = [
        k.windows.join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache"),
        k.windows.join(r"SoftwareDistribution\DeliveryOptimization"),
    ];
    let do_size: u64 = do_dirs.iter().filter(|d| d.exists()).map(|d| crate::game_detector::dir_size(d)).sum();
    if do_size > 0 || elevated {
        v.push(mk("delivery_optimization", "Delivery Optimization cache", JunkCategory::DeliveryOptimization, CandidateKind::DeliveryOptimization, do_size,
            "Update files shared with other PCs. Cleared with Windows' own Delete-DeliveryOptimizationCache command.", true,
            "Uses the Windows-supported cleanup command. Requires administrator."));
    }
    v.push(mk("component_cleanup", "Windows Update cleanup (component store)", JunkCategory::WindowsUpdate, CandidateKind::ComponentCleanup, 0,
        "Removes superseded Windows components using DISM /StartComponentCleanup. Size is determined by Windows.", true,
        "Uses Windows' own DISM tool. Windows Update settings are never changed. May take several minutes. Requires administrator."));
    v
}

/// What one scan job found.
struct JobResult {
    group: GroupSummary,
    candidates: Vec<Candidate>,
    error: Option<String>,
}

enum JobEvent {
    Started(usize),
    Finished(usize, JobResult),
}

/// Run a full scan. Locations are read in parallel; `progress` is only called
/// from the calling thread.
pub fn scan(
    scan_id: u64,
    safety: &SafetyManager,
    opts: &ScanOptions,
    cancel: &AtomicBool,
    progress: &dyn Fn(ScanProgress),
) -> ScanResult {
    let started = Instant::now();
    let k = KnownDirs::detect();
    let locations = default_locations(&k, opts);
    let elevated = winutil::is_elevated();
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut groups: Vec<GroupSummary> = Vec::new();
    let mut errors = Vec::new();
    let mut next_id = 0u64;

    // The two searches for empty folders follow the locations.
    let jobs = locations.len() + 2;
    let total = jobs + usize::from(opts.include_special);
    let sources = empty_folders::Sources::system(&k);
    let label_of = |job: usize| match job.checked_sub(locations.len()) {
        None => locations[job].label.clone(),
        Some(0) => "Empty folders".to_string(),
        Some(_) => "Empty folders in your user folder".to_string(),
    };
    let run = |job: usize| {
        let mut found = Vec::new();
        let mut ids = 0u64; // numbered again below
        let mut error = None;
        let group = match job.checked_sub(locations.len()) {
            None => {
                let loc = &locations[job];
                let (accessible, err) = scan_location(loc, safety, &mut ids, &mut found, cancel);
                error = err;
                GroupSummary {
                    key: loc.key.clone(),
                    label: loc.label.clone(),
                    category: Some(loc.category),
                    category_label: loc.category.label().into(),
                    root_display: paths::redact(&loc.root.to_string_lossy()),
                    requires_admin: loc.requires_admin,
                    accessible,
                    note: loc.note.clone(),
                    ..Default::default()
                }
            }
            Some(0) => empty_folder_candidates(&sources, safety, elevated, &mut ids, &mut found, cancel),
            Some(_) => user_folder_candidates(&sources, safety, &mut ids, &mut found, cancel),
        };
        JobResult { group, candidates: found, error }
    };

    let mut results: Vec<Option<JobResult>> = (0..jobs).map(|_| None).collect();
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(MAX_WORKERS);
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::channel();
        for _ in 0..workers {
            let (tx, next, run) = (tx.clone(), &next, &run);
            s.spawn(move || {
                while !cancel.load(Ordering::Relaxed) {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= jobs {
                        break;
                    }
                    // Last job first: the user folder is usually the largest.
                    let job = jobs - 1 - n;
                    let _ = tx.send(JobEvent::Started(job));
                    let _ = tx.send(JobEvent::Finished(job, run(job)));
                }
            });
        }
        drop(tx);
        let (mut done, mut found) = (0, 0);
        let mut location = String::new();
        for event in rx {
            match event {
                JobEvent::Started(job) => location = label_of(job),
                JobEvent::Finished(job, r) => {
                    done += 1;
                    found += r.candidates.len();
                    results[job] = Some(r);
                }
            }
            progress(ScanProgress { location: location.clone(), index: done, total, found });
        }
    });

    let mut truncated = false;
    for r in results.into_iter().flatten() {
        let mut g = GroupSummary { count: 0, bytes: 0, green: 0, yellow: 0, red: 0, green_bytes: 0, yellow_bytes: 0, ..r.group };
        errors.extend(r.error.map(|e| paths::redact(&e)));
        let room = MAX_CANDIDATES.saturating_sub(candidates.len());
        truncated |= r.candidates.len() >= MAX_CANDIDATES || r.candidates.len() > room;
        for mut c in r.candidates.into_iter().take(room) {
            next_id += 1;
            c.id = next_id;
            add_to_group(&mut g, &c);
            candidates.push(c);
        }
        if g.count > 0 || !g.accessible {
            groups.push(g);
        }
    }
    if opts.include_special && !cancel.load(Ordering::Relaxed) {
        progress(ScanProgress { location: "Recycle Bin and Windows components".into(), index: jobs, total, found: candidates.len() });
        for (mut g, c) in special_candidates(&k, &mut next_id, elevated) {
            add_to_group(&mut g, &c);
            groups.push(g);
            candidates.push(c);
        }
    }

    let totals = total_of(&candidates);

    ScanResult {
        summary: ScanSummary {
            scan_id,
            finished_at: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
            duration_ms: started.elapsed().as_millis() as u64,
            groups,
            totals,
            errors,
            truncated,
            cancelled: cancel.load(Ordering::Relaxed),
            elevated,
            browser_caches_included: opts.include_browser_caches,
        },
        candidates,
    }
}

fn total_of(candidates: &[Candidate]) -> ScanTotals {
    let mut totals = ScanTotals::default();
    for c in candidates {
        totals.count += 1;
        totals.bytes += c.size;
        match c.safety {
            Safety::Green => {
                totals.green += 1;
                totals.green_bytes += c.size;
            }
            Safety::Yellow => {
                totals.yellow += 1;
                totals.yellow_bytes += c.size;
            }
            Safety::Red => totals.red += 1,
        }
    }
    totals.reclaimable_bytes = totals.green_bytes + totals.yellow_bytes;
    totals
}

impl ScanResult {
    /// Drop files and folders that no longer exist and count the rest again, so
    /// the page shows what is left after a cleanup.
    pub fn forget_removed(&mut self) {
        self.candidates.retain(|c| !matches!(c.kind, CandidateKind::File | CandidateKind::EmptyFolder) || c.path.exists());
        for g in &mut self.summary.groups {
            let had_items = g.count > 0;
            (g.count, g.bytes, g.green, g.yellow, g.red, g.green_bytes, g.yellow_bytes) = Default::default();
            let key = g.key.clone();
            for c in self.candidates.iter().filter(|c| c.location_key == key) {
                add_to_group(g, c);
            }
            // Locations listed only because they could not be read stay listed.
            if had_items && g.count == 0 {
                g.key.clear();
            }
        }
        self.summary.groups.retain(|g| !g.key.is_empty());
        self.summary.totals = total_of(&self.candidates);
    }
}

fn add_to_group(g: &mut GroupSummary, c: &Candidate) {
    g.count += 1;
    g.bytes += c.size;
    match c.safety {
        Safety::Green => {
            g.green += 1;
            g.green_bytes += c.size;
        }
        Safety::Yellow => {
            g.yellow += 1;
            g.yellow_bytes += c.size;
        }
        Safety::Red => g.red += 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters() {
        assert!(Filter::PrefixExt("thumbcache_", "db").matches("thumbcache_256.db", None));
        assert!(!Filter::PrefixExt("thumbcache_", "db").matches("iconcache_256.db", None));
        assert!(Filter::OldExtensions(30, &["log"]).matches("cbs.log", Some(31)));
        assert!(!Filter::OldExtensions(30, &["log"]).matches("cbs.log", Some(2)));
        assert!(!Filter::OldExtensions(30, &["log"]).matches("cbs.log", None));
        assert!(Filter::ExactName("memory.dmp").matches("memory.dmp", None));
    }
}
