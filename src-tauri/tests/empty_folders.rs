//! Empty folders: what is offered, and that removing them can never cost a file.

use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use vinco_lib::empty_folders::{self, Sources, TempRoot};
use vinco_lib::junk_cleaner::{clean, CleanOptions, CleanRequest, CleanupReport};
use vinco_lib::junk_scanner::*;
use vinco_lib::safety_manager::*;

const DAY: u64 = 86_400;

/// Sets the modification time of a folder.
fn age(dir: &Path, days: u64) {
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let f = fs::OpenOptions::new().write(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(dir).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(days * DAY + 60)).unwrap();
}

/// Creates `root\rel` and ages every folder below `root` on the way, inner ones first.
fn folder(root: &Path, rel: &str, days: u64) -> PathBuf {
    let p = root.join(rel);
    fs::create_dir_all(&p).unwrap();
    let mut cur = p.as_path();
    while cur != root {
        age(cur, days);
        cur = cur.parent().unwrap();
    }
    p
}

struct Env {
    _dir: tempfile::TempDir,
    temp: PathBuf,
    local: PathBuf,
    game: PathBuf,
    safety: SafetyManager,
    src: Sources,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("Local");
    let temp = local.join("Temp");
    let game = local.join("TestGameFolder");
    fs::create_dir_all(&temp).unwrap();
    let safety = SafetyManager::new(SafetyConfig {
        protected_paths: vec![
            (local.clone(), ProtectionKind::ApplicationData, "app data".into()),
            (local.join("Excluded"), ProtectionKind::UserExcluded, "excluded by you".into()),
            (local.join(r"VendorX\Vault"), ProtectionKind::Security, "security".into()),
        ],
        soft_overrides: vec![temp.clone(), local.join(r"Holder\Cache")],
        game_dirs: vec![GameDirRule { game_id: "g".into(), game_name: "Test".into(), dir: game.to_string_lossy().into(), protected: true }],
        ..Default::default()
    });
    let src = Sources {
        temp_roots: vec![TempRoot { path: temp.clone(), requires_admin: false }],
        app_roots: vec![local.clone()],
        installed: vec!["Contoso Editor 4".into(), "Fabrikam Ltd".into()],
    };
    Env { _dir: dir, temp, local, game, safety, src }
}

fn scan(e: &Env) -> ScanResult {
    let mut candidates = Vec::new();
    let g = empty_folder_candidates(&e.src, &e.safety, false, &mut 0, &mut candidates, &AtomicBool::new(false));
    assert_eq!(g.count, candidates.len());
    ScanResult { summary: ScanSummary { scan_id: 1, groups: vec![g], ..Default::default() }, candidates }
}

fn run(e: &Env, s: &ScanResult, approve_yellow: bool) -> CleanupReport {
    let req = CleanRequest { scan_id: 1, ids: s.candidates.iter().map(|c| c.id).collect(), approve_yellow };
    clean(s, &req, &e.safety, CleanOptions { use_recycle_bin: true, elevated: false }, &AtomicBool::new(false), &|_| {})
}

fn names(s: &ScanResult, level: Safety) -> Vec<String> {
    let mut v: Vec<String> = s.candidates.iter().filter(|c| c.safety == level).map(|c| c.file_name.clone()).collect();
    v.sort();
    v
}

#[test]
fn offers_only_old_unowned_and_really_empty_folders() {
    let e = env();
    // Temp: the whole empty tree is one entry.
    folder(&e.temp, r"old\a\b", 3);
    folder(&e.temp, "fresh", 0);
    folder(&e.temp, r"old_outside_new_inside\x", 3);
    fs::create_dir(e.temp.join(r"old_outside_new_inside\x\y")).unwrap();
    folder(&e.temp, "Low", 90);
    folder(&e.temp, r"SomeGame\Saves", 90);
    // An empty folder next to a file is offered by itself.
    folder(&e.temp, r"mixed\hollow", 3);
    fs::write(e.temp.join(r"mixed\keep.txt"), b"x").unwrap();

    // AppData.
    folder(&e.local, "Leftover Tool", 40);
    folder(&e.local, "Recent Tool", 10);
    folder(&e.local, "Contoso", 400);
    folder(&e.local, "FabrikamHelper", 400);
    folder(&e.local, "VirtualStore", 400);
    folder(&e.local, "CrashDumps", 400);
    folder(&e.local, "Excluded", 400);
    folder(&e.local, "VendorX", 400);
    folder(&e.local, "Holder", 400);
    folder(&e.local, "TestGameFolder", 400);
    folder(&e.local, "Bethesda", 400);
    let used = folder(&e.local, r"Used Tool\deep\deeper", 400);
    fs::write(used.join("settings.json"), b"{}").unwrap();

    let s = scan(&e);
    assert_eq!(names(&s, Safety::Green), ["hollow", "old"]);
    assert_eq!(names(&s, Safety::Yellow), ["Leftover Tool"]);
    assert!(s.candidates.iter().all(|c| c.kind == CandidateKind::EmptyFolder && c.size == 0));
}

#[test]
fn app_data_is_not_searched_without_a_list_of_programs() {
    let mut e = env();
    folder(&e.local, "Leftover Tool", 40);
    e.src.installed.clear();
    assert!(scan(&e).candidates.is_empty());
}

#[test]
fn removal_needs_approval_and_updates_the_result() {
    let e = env();
    let tmp = folder(&e.temp, r"old\a\b", 3);
    let left = folder(&e.local, r"Leftover Tool\sub", 40);
    let mut s = scan(&e);

    let r = run(&e, &s, false);
    assert_eq!((r.deleted_count, r.folders_removed, r.skipped_count), (1, 1, 1));
    assert!(!tmp.exists() && !e.temp.join("old").exists());
    assert!(e.temp.exists(), "the location itself stays");
    assert!(left.exists(), "optional folder kept without approval");

    s.forget_removed();
    assert_eq!((s.summary.totals.green, s.summary.totals.yellow, s.summary.groups[0].count), (0, 1, 1));
    assert_eq!(run(&e, &s, true).folders_removed, 1);
    assert!(!e.local.join("Leftover Tool").exists());
    s.forget_removed();
    assert!(s.summary.groups.is_empty());
}

#[test]
fn a_folder_that_got_content_or_is_in_use_is_kept() {
    let e = env();
    let filled = folder(&e.temp, r"filled\inner", 3);
    let grown = folder(&e.temp, "grown", 3);
    let held = folder(&e.temp, "held", 3);
    let s = scan(&e);
    assert_eq!(s.candidates.len(), 3);

    fs::write(filled.join("important.txt"), b"data").unwrap();
    age(&filled, 3); // even when the time stamps look unchanged
    fs::create_dir(grown.join("new")).unwrap();
    // A running program has the folder as its working directory.
    let mut busy = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).current_dir(&held).stdout(std::process::Stdio::null()).spawn().unwrap();

    let r = run(&e, &s, true);
    busy.kill().unwrap();
    busy.wait().unwrap();
    assert_eq!((r.deleted_count, r.skipped_count), (0, 3), "{:?}", r.skipped);
    assert_eq!(fs::read(filled.join("important.txt")).unwrap(), b"data");
    assert!(grown.join("new").exists() && held.exists());
}

#[test]
fn links_and_forged_entries_are_refused() {
    let e = env();
    let game_dir = folder(&e.game, r"empty\inside", 400);
    let link = e.temp.join("link");
    let st = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(&e.game).output().unwrap();
    assert!(st.status.success());
    folder(&e.temp, "old", 3);
    let mut s = scan(&e);
    assert_eq!(names(&s, Safety::Green), ["old"], "a link is never followed or offered");

    for (path, root) in [
        (game_dir.clone(), e.temp.clone()),
        (game_dir.clone(), e.local.clone()),
        (link.join(r"empty\inside"), e.temp.clone()),
        (link.clone(), e.temp.clone()),
        (e.temp.clone(), e.temp.clone()),
    ] {
        let newest = fs::metadata(&path).unwrap().modified().unwrap().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs() as i64;
        assert!(empty_folders::remove(&path, &root, Some(newest), &e.safety).is_err(), "{path:?}");
        let mut c = s.candidates[0].clone();
        (c.id, c.path, c.root, c.modified) = (c.id + 100, path, root, Some(newest));
        s.candidates.push(c);
    }
    run(&e, &s, true);
    assert!(game_dir.exists() && link.exists() && e.temp.exists());
}
