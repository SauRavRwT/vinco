//! End-to-end cleanup safety: protected game folders, saves, junctions,
//! locked and sensitive files must survive a cleanup of *everything*.

use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use vinco_lib::junk_cleaner::{clean, precheck, CleanOptions, CleanRequest};
use vinco_lib::junk_scanner::*;
use vinco_lib::paths::KnownDirs;
use vinco_lib::safety_manager::*;

fn make_old(p: &Path) {
    let f = fs::File::options().write(true).open(p).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(3 * 86_400)).unwrap();
}

fn write_old(p: &Path, bytes: usize) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, vec![b'x'; bytes]).unwrap();
    make_old(p);
}

fn junction(link: &Path, target: &Path) {
    let st = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(st.status.success(), "mklink /J failed: {}", String::from_utf8_lossy(&st.stderr));
}

struct Env {
    _dir: tempfile::TempDir,
    junk: PathBuf,
    game: PathBuf,
    safety: SafetyManager,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let junk = dir.path().join("FakeTemp");
    let game = dir.path().join(r"Library\common\Protected Game");
    fs::create_dir_all(&junk).unwrap();
    write_old(&game.join("game.exe"), 10);
    write_old(&game.join(r"Saves\slot1.dat"), 10);
    write_old(&game.join("config.ini"), 10);
    let safety = SafetyManager::new(SafetyConfig {
        protected_paths: vec![(dir.path().to_path_buf(), ProtectionKind::ApplicationData, "test root".into())],
        soft_overrides: vec![junk.clone()],
        game_dirs: vec![GameDirRule { game_id: "steam:1".into(), game_name: "Protected Game".into(), dir: game.to_string_lossy().into(), protected: true }],
        ..Default::default()
    });
    Env { _dir: dir, junk, game, safety }
}

fn location(root: &Path) -> ScanLocation {
    ScanLocation {
        key: "test".into(),
        label: "Test temp".into(),
        category: JunkCategory::TempFiles,
        root: root.to_path_buf(),
        recursive: true,
        filter: Filter::All,
        base_safety: Safety::Green,
        green_min_age_hours: Some(24),
        requires_admin: false,
        note: None,
    }
}

fn scan_env(e: &Env) -> ScanResult {
    let mut cands = Vec::new();
    let mut id = 0;
    let (ok, err) = scan_location(&location(&e.junk), &e.safety, &mut id, &mut cands, &AtomicBool::new(false));
    assert!(ok, "{err:?}");
    ScanResult { summary: ScanSummary { scan_id: 7, ..Default::default() }, candidates: cands }
}

#[test]
fn cleanup_never_touches_protected_items() {
    let e = env();
    // Ordinary junk.
    write_old(&e.junk.join("a.tmp"), 100);
    write_old(&e.junk.join(r"sub\b.log"), 200);
    // Recently modified temp file -> YELLOW.
    fs::write(e.junk.join("fresh.tmp"), b"new").unwrap();
    // Game-looking data inside temp -> RED.
    write_old(&e.junk.join(r"SomeGame\Saves\save1.dat"), 50);
    write_old(&e.junk.join("profile.sav"), 50);
    write_old(&e.junk.join("Cookies"), 50);
    write_old(&e.junk.join("appmanifest_1.acf"), 50);
    // A junction inside temp that points at the protected game folder.
    junction(&e.junk.join("link_to_game"), &e.game);
    // A file held open exclusively by "another program".
    write_old(&e.junk.join("locked.tmp"), 30);
    let _lock = fs::OpenOptions::new().read(true).share_mode(0).open(e.junk.join("locked.tmp")).unwrap();

    let scan = scan_env(&e);
    let find = |name: &str| scan.candidates.iter().find(|c| c.file_name == name);
    assert_eq!(find("a.tmp").unwrap().safety, Safety::Green);
    assert_eq!(find("b.log").unwrap().safety, Safety::Green);
    assert_eq!(find("fresh.tmp").unwrap().safety, Safety::Yellow);
    assert_eq!(find("profile.sav").unwrap().safety, Safety::Red);
    assert_eq!(find("Cookies").unwrap().safety, Safety::Red);
    assert_eq!(find("appmanifest_1.acf").unwrap().safety, Safety::Red);
    assert_eq!(find("locked.tmp").unwrap().safety, Safety::Red);
    assert!(find("save1.dat").is_none(), "files under a Saves folder are not even listed");
    assert!(scan.candidates.iter().any(|c| c.kind == CandidateKind::ProtectedFolder && c.file_name == "Saves"));
    assert!(find("game.exe").is_none(), "the junction must not be followed");
    assert!(find("slot1.dat").is_none());

    // Ask to clean EVERYTHING, including optional items.
    let req = CleanRequest { scan_id: 7, ids: scan.candidates.iter().map(|c| c.id).collect(), approve_yellow: true };
    let report = clean(&scan, &req, &e.safety, CleanOptions { use_recycle_bin: false, elevated: false }, &AtomicBool::new(false), &|_| {});

    assert!(!e.junk.join("a.tmp").exists());
    assert!(!e.junk.join(r"sub\b.log").exists());
    assert!(!e.junk.join("sub").exists(), "emptied sub-folder removed");
    assert!(!e.junk.join("fresh.tmp").exists(), "approved YELLOW item removed");
    for kept in ["profile.sav", "Cookies", "appmanifest_1.acf", "locked.tmp", r"SomeGame\Saves\save1.dat"] {
        assert!(e.junk.join(kept).exists(), "{kept} must survive");
    }
    // The game folder is completely intact, also through the junction.
    for f in ["game.exe", r"Saves\slot1.dat", "config.ini"] {
        assert!(e.game.join(f).exists(), "game file {f} must survive");
    }
    assert!(e.junk.join("link_to_game").exists(), "junction itself is not removed");
    assert_eq!(report.deleted_count, 3);
    assert!(report.skipped_count >= 4);
}

#[test]
fn yellow_items_need_approval_and_changes_are_detected() {
    let e = env();
    fs::write(e.junk.join("fresh.tmp"), b"new").unwrap();
    write_old(&e.junk.join("old.tmp"), 10);
    let scan = scan_env(&e);
    let ids: Vec<u64> = scan.candidates.iter().map(|c| c.id).collect();
    let req = CleanRequest { scan_id: 7, ids: ids.clone(), approve_yellow: false };
    // Modify the GREEN file after the scan.
    fs::write(e.junk.join("old.tmp"), b"changed content").unwrap();
    let r = clean(&scan, &req, &e.safety, CleanOptions { use_recycle_bin: false, elevated: false }, &AtomicBool::new(false), &|_| {});
    assert_eq!(r.deleted_count, 0);
    assert!(e.junk.join("fresh.tmp").exists(), "unapproved YELLOW kept");
    assert!(e.junk.join("old.tmp").exists(), "changed file kept");
    // Wrong scan id -> nothing happens.
    let r = clean(&scan, &CleanRequest { scan_id: 99, ids, approve_yellow: true }, &e.safety, CleanOptions { use_recycle_bin: false, elevated: false }, &AtomicBool::new(false), &|_| {});
    assert_eq!(r.deleted_count, 0);
}

#[test]
fn tampered_candidate_pointing_into_game_folder_is_refused() {
    let e = env();
    write_old(&e.junk.join("x.tmp"), 10);
    let mut scan = scan_env(&e);
    // Simulate a forged candidate for a real game file (as if scan data were tampered with).
    let target = e.game.join("game.exe");
    let meta = fs::metadata(&target).unwrap();
    let mut forged = scan.candidates[0].clone();
    forged.id = 999;
    forged.path = target.clone();
    forged.size = meta.len();
    forged.modified = meta.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
    scan.candidates.push(forged.clone());
    // Even with its root set to the game's parent folder, the game rule wins.
    let mut forged2 = forged.clone();
    forged2.id = 1000;
    forged2.root = e.game.parent().unwrap().to_path_buf();
    scan.candidates.push(forged2.clone());
    // And through the junction path.
    junction(&e.junk.join("lnk"), &e.game);
    let mut forged3 = forged.clone();
    forged3.id = 1001;
    forged3.path = e.junk.join(r"lnk\game.exe");
    scan.candidates.push(forged3.clone());

    let req = CleanRequest { scan_id: 7, ids: vec![999, 1000, 1001], approve_yellow: true };
    let opts = CleanOptions { use_recycle_bin: false, elevated: false };
    for c in [&forged, &forged2, &forged3] {
        assert!(precheck(c, &req, &opts, &e.safety).is_err());
    }
    let r = clean(&scan, &req, &e.safety, opts, &AtomicBool::new(false), &|_| {});
    assert_eq!(r.deleted_count, 0);
    assert!(target.exists(), "game executable must never be deleted");
}

#[test]
fn recycle_bin_mode_moves_files_recoverably() {
    let e = env();
    write_old(&e.junk.join("recycle_me.tmp"), 10);
    let scan = scan_env(&e);
    let req = CleanRequest { scan_id: 7, ids: scan.candidates.iter().map(|c| c.id).collect(), approve_yellow: false };
    let r = clean(&scan, &req, &e.safety, CleanOptions { use_recycle_bin: true, elevated: false }, &AtomicBool::new(false), &|_| {});
    assert!(r.recycled);
    assert!(!e.junk.join("recycle_me.tmp").exists());
    assert_eq!(r.deleted_count, 1);
}

#[test]
fn cancel_stops_cleanup() {
    let e = env();
    for i in 0..20 {
        write_old(&e.junk.join(format!("f{i}.tmp")), 10);
    }
    let scan = scan_env(&e);
    let req = CleanRequest { scan_id: 7, ids: scan.candidates.iter().map(|c| c.id).collect(), approve_yellow: false };
    let r = clean(&scan, &req, &e.safety, CleanOptions { use_recycle_bin: false, elevated: false }, &AtomicBool::new(true), &|_| {});
    assert!(r.cancelled);
    assert_eq!(r.deleted_count, 0);
}

#[test]
fn real_system_rules_protect_personal_folders_and_allow_junk_roots() {
    let k = KnownDirs::detect();
    let m = SafetyManager::new(SafetyConfig::for_system(&k));
    for d in [&k.documents, &k.desktop, &k.downloads, &k.pictures, &k.videos].into_iter().flatten() {
        assert!(m.path_protection(&d.join("file.txt")).is_some(), "{d:?} must be protected");
    }
    assert!(m.path_protection(&k.windows.join(r"System32\drivers\x.sys")).is_some());
    assert!(m.path_protection(&k.windows.join(r"SoftwareDistribution\Download\x")).is_some(), "Windows Update folders are never modified");
    assert!(m.path_protection(&k.local_app_data.join(r"D3DSCache\x")).is_some(), "shader caches are protected");
    assert!(m.path_protection(&k.local_low.join(r"Company\Game\save.dat")).is_some());
    assert!(m.path_protection(&k.local_app_data.join(r"Google\Chrome\User Data\Default\Login Data")).is_some());
    // Junk locations themselves are allowed.
    assert!(m.path_protection(&k.temp.join("abc.tmp")).is_none());
    assert!(m.path_protection(&k.windows.join(r"Temp\abc.tmp")).is_none());
    assert!(m.path_protection(&k.local_app_data.join(r"CrashDumps\app.dmp")).is_none());
    for loc in default_locations(&k, &ScanOptions { include_browser_caches: true, include_special: false }) {
        if loc.key == "memory_dmp" {
            assert!(m.path_protection(&loc.root.join("MEMORY.DMP")).is_none());
            continue;
        }
        assert!(m.path_protection(&loc.root.join("probe.tmp")).is_none(), "junk location {} should be cleanable", loc.label);
    }
}
