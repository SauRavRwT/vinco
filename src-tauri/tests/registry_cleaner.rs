//! Registry cleaner tests. Both hives are redirected into a throwaway
//! `HKCU\Software\vincoTests\…` key, so the real registry is never cleaned.

use std::path::{Path, PathBuf};

use vinco_lib::junk_scanner::Safety;
use vinco_lib::registry_cleaner::{self as rc, RegCategory, RegCleanReport, RegCleanRequest, RegFinding, RegScan, Roots};
use vinco_lib::safety_manager::{GameDirRule, SafetyConfig, SafetyManager};
use winreg::enums::{RegType, HKEY_CURRENT_USER};
use winreg::{RegKey, RegValue};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";

struct Env {
    base: String,
    dir: tempfile::TempDir,
    safety: SafetyManager,
}

impl Drop for Env {
    fn drop(&mut self) {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let _ = hkcu.delete_subkey_all(&self.base);
        // Only succeeds once the last test has finished and the key is empty.
        let _ = hkcu.delete_subkey(r"Software\vincoTests");
    }
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("Library").join("My Shooter");
        Env {
            base: format!(r"Software\vincoTests\{}-{name}", std::process::id()),
            safety: SafetyManager::new(SafetyConfig {
                game_dirs: vec![GameDirRule { game_id: "t:1".into(), game_name: "My Shooter".into(), dir: game.to_string_lossy().into(), protected: true }],
                ..Default::default()
            }),
            dir,
        }
    }
    fn roots(&self) -> Roots {
        Roots::redirected(&self.base)
    }
    fn key(&self, hive: &str, path: &str) -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!(r"{}\{hive}\{path}", self.base)).unwrap().0
    }
    fn exists(&self, hive: &str, path: &str) -> bool {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"{}\{hive}\{path}", self.base)).is_ok()
    }
    fn missing(&self, file: &str) -> String {
        self.dir.path().join(file).to_string_lossy().into()
    }
    fn present(&self, file: &str) -> String {
        let p = self.dir.path().join(file);
        std::fs::write(&p, b"x").unwrap();
        p.to_string_lossy().into()
    }
    fn backups(&self) -> PathBuf {
        self.dir.path().join("backups")
    }
    fn scan(&self) -> RegScan {
        rc::scan(7, &self.roots(), &self.safety, true)
    }
    fn clean(&self, scan: &RegScan, ids: Vec<u32>, approve_yellow: bool) -> RegCleanReport {
        rc::clean(scan, &RegCleanRequest { scan_id: scan.scan_id, ids, approve_yellow }, &self.roots(), &self.safety, true, &self.backups()).unwrap()
    }
}

fn find<'a>(s: &'a RegScan, c: RegCategory, title: &str) -> Option<&'a RegFinding> {
    s.findings().find(|f| f.category == c && f.title.contains(title))
}

fn all_ids(s: &RegScan) -> Vec<u32> {
    s.findings().map(|f| f.id).collect()
}

#[test]
fn finds_only_what_is_provably_unused() {
    let e = Env::new("find");
    let run = e.key("User", RUN);
    run.set_value("Gone", &format!("\"{}\" --tray", e.missing("gone.exe"))).unwrap();
    run.set_value("Alive", &format!("\"{}\" --tray", e.present("alive.exe"))).unwrap();
    run.set_value("Network", &r"\\nas\tools\sync.exe".to_string()).unwrap();
    run.set_value("Steam", &format!("\"{}\"", e.missing("steam.exe"))).unwrap();
    run.set_value("Shooter helper", &format!("\"{}\"", e.missing(r"Library\My Shooter\helper.exe"))).unwrap();
    e.key("User", &format!(r"{APP_PATHS}\old.exe")).set_value("", &e.missing("old.exe")).unwrap();
    e.key("User", r"Software\EmptyVendor\App\Sub");
    e.key("User", r"Software\CD Projekt Red");
    e.key("User", r"Software\UsedVendor\App").set_value("a", &1u32).unwrap();
    e.key("User", r"Software\UsedVendor\OldApp");
    e.key("User", r"Software\Microsoft\EmptyButWindows");
    e.key("User", r"Software\Classes\EmptyClass");

    let s = e.scan();
    assert_eq!(find(&s, RegCategory::StartupLeftover, "Gone").unwrap().safety, Safety::Green);
    assert!(find(&s, RegCategory::AppPath, "old.exe").is_some());
    // Recently written, so it needs approval even though it is empty.
    assert_eq!(find(&s, RegCategory::EmptyKey, "EmptyVendor").unwrap().safety, Safety::Yellow);
    assert_eq!(find(&s, RegCategory::EmptyKey, r"UsedVendor\OldApp").unwrap().safety, Safety::Yellow);
    let titles: Vec<_> = s.findings().map(|f| f.title.as_str()).collect();
    assert_eq!(s.total, 4, "{titles:?}");
    assert_eq!(s.protected_skipped, 3, "the launcher, the game helper and the game publisher are left alone");
}

#[test]
fn uninstall_entries_need_program_and_uninstaller_gone() {
    let e = Env::new("uninstall");
    let add = |id: &str, cmd: String, folder: String| {
        let k = e.key("Machine", &format!(r"{UNINSTALL}\{id}"));
        k.set_value("DisplayName", &id.to_string()).unwrap();
        k.set_value("UninstallString", &cmd).unwrap();
        k.set_value("InstallLocation", &folder).unwrap();
        k
    };
    add("Gone App", format!("\"{}\" /S", e.missing("unins.exe")), e.missing("GoneApp"));
    add("Folder left", e.missing("unins2.exe"), e.dir.path().to_string_lossy().into());
    add("Msi App", "MsiExec.exe /X{0}".into(), e.missing("x"));
    add("Msi flag", e.missing("u3.exe"), e.missing("x")).set_value("WindowsInstaller", &1u32).unwrap();
    let s = e.scan();
    let f = find(&s, RegCategory::UninstallLeftover, "Gone App").unwrap();
    assert_eq!(f.safety, Safety::Yellow);
    assert_eq!(s.total, 1);
}

#[test]
fn harmful_settings_are_reported_and_sign_in_settings_never_removed() {
    let e = Env::new("harmful");
    e.key("User", r"Software\Microsoft\Windows\CurrentVersion\Policies\System").set_value("DisableTaskMgr", &1u32).unwrap();
    e.key("User", RUN).set_value("Updater", &"mshta https://example.test/x.hta".to_string()).unwrap();
    e.key("User", r"Software\Classes\mscfile\shell\open\command").set_value("", &r"C:\x\evil.exe".to_string()).unwrap();
    e.key("Machine", WINLOGON).set_value("Shell", &"explorer.exe, evil.exe".to_string()).unwrap();
    e.key("Machine", r"Software\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\sethc.exe").set_value("Debugger", &"cmd.exe".to_string()).unwrap();

    let s = e.scan();
    assert_eq!(s.harmful, 5);
    assert_eq!(s.safe, 0, "nothing harmful is ever pre-approved");
    let shell = find(&s, RegCategory::Harmful, "desktop program").unwrap();
    assert_eq!(shell.safety, Safety::Red);

    let r = e.clean(&s, all_ids(&s), false);
    assert_eq!(r.removed, 0, "needs explicit approval");
    let r = e.clean(&s, all_ids(&s), true);
    assert_eq!((r.removed, r.failed, r.skipped.len()), (4, 0, 1));
    assert_eq!(e.key("Machine", WINLOGON).get_value::<String, _>("Shell").unwrap(), "explorer.exe, evil.exe");
    assert!(!e.exists("User", r"Software\Classes\mscfile\shell\open\command"));
    assert_eq!(e.scan().harmful, 1);
}

#[test]
fn clean_backs_up_and_restore_brings_everything_back() {
    let e = Env::new("roundtrip");
    let gone = e.missing("gone.exe");
    let run = e.key("User", RUN);
    run.set_value("Gone", &gone).unwrap();
    run.set_value("Keep", &e.present("keep.exe")).unwrap();
    let app = e.key("User", &format!(r"{APP_PATHS}\gone.exe"));
    app.set_value("", &gone).unwrap();
    app.set_raw_value("Odd \"name\"", &RegValue { bytes: vec![1, 2, 3, 0, 255], vtype: RegType::REG_BINARY }).unwrap();
    e.key("User", &format!(r"{APP_PATHS}\gone.exe\Child")).set_value("n", &42u32).unwrap();

    let mut s = e.scan();
    let r = e.clean(&s, all_ids(&s), true);
    assert_eq!((r.removed, r.failed), (2, 0));
    assert!(run.get_raw_value("Gone").is_err());
    assert!(run.get_raw_value("Keep").is_ok(), "entries that were not selected stay");
    assert!(!e.exists("User", &format!(r"{APP_PATHS}\gone.exe")));
    s.forget(&r.removed_ids);
    assert_eq!(s.total, 0);

    let list = rc::list_backups(&e.backups());
    assert_eq!((list.len(), list[0].count), (1, 2));
    let id = r.backup_id.unwrap();
    let reg = std::fs::read(e.backups().join(format!("{id}.reg"))).unwrap();
    assert_eq!(&reg[..2], &[0xFF, 0xFE]);
    let text = String::from_utf16(&reg[2..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap();
    assert!(text.starts_with("Windows Registry Editor Version 5.00\r\n"));
    assert!(text.contains(&format!("[HKEY_CURRENT_USER\\{APP_PATHS}\\gone.exe]")));
    assert!(text.contains("\"Odd \\\"name\\\"\"=hex:01,02,03,00,ff"));

    // A value written in the meantime must survive the restore.
    run.set_value("Gone", &"newer".to_string()).unwrap();
    let back = rc::restore(&e.backups(), &id, &e.roots()).unwrap();
    assert_eq!((back.restored, back.kept, back.failed.len()), (1, 1, 0));
    assert_eq!(run.get_value::<String, _>("Gone").unwrap(), "newer");
    let app = e.key("User", &format!(r"{APP_PATHS}\gone.exe"));
    assert_eq!(app.get_value::<String, _>("").unwrap(), gone);
    assert_eq!(app.get_raw_value("Odd \"name\"").unwrap().bytes, vec![1, 2, 3, 0, 255]);
    assert_eq!(app.open_subkey("Child").unwrap().get_value::<u32, _>("n").unwrap(), 42);
    assert!(rc::list_backups(&e.backups())[0].restored_at.is_some());
}

#[test]
fn anything_that_changed_since_the_scan_is_kept() {
    let e = Env::new("changed");
    let run = e.key("User", RUN);
    for n in ["Edited", "Installed"] {
        run.set_value(n, &e.missing(&format!("{n}.exe"))).unwrap();
    }
    e.key("User", r"Software\EmptyVendor");
    let s = e.scan();
    assert_eq!(s.total, 3);
    run.set_value("Edited", &e.missing("other.exe")).unwrap();
    e.present("Installed.exe");
    e.key("User", r"Software\EmptyVendor").set_value("now", &"used".to_string()).unwrap();
    let r = e.clean(&s, all_ids(&s), true);
    assert_eq!((r.removed, r.skipped.len()), (0, 3));
    assert!(r.backup_id.is_none());
    assert!(e.exists("User", r"Software\EmptyVendor"));
}

#[test]
fn no_backup_no_removal() {
    let e = Env::new("nobackup");
    let run = e.key("User", RUN);
    run.set_value("Gone", &e.missing("gone.exe")).unwrap();
    let s = e.scan();
    let blocked = e.present("a-file-not-a-folder");
    let req = RegCleanRequest { scan_id: s.scan_id, ids: all_ids(&s), approve_yellow: true };
    assert!(rc::clean(&s, &req, &e.roots(), &e.safety, true, Path::new(&blocked)).is_err());
    assert!(run.get_raw_value("Gone").is_ok());
    let stale = RegCleanRequest { scan_id: 99, ..req };
    assert!(rc::clean(&s, &stale, &e.roots(), &e.safety, true, &e.backups()).is_err());
    assert!(run.get_raw_value("Gone").is_ok());
}

#[test]
fn a_tampered_backup_cannot_write_elsewhere() {
    let e = Env::new("tamper");
    e.key("User", RUN).set_value("Gone", &e.missing("gone.exe")).unwrap();
    let s = e.scan();
    let id = e.clean(&s, all_ids(&s), true).backup_id.unwrap();
    let file = e.backups().join(format!("{id}.json"));
    let json = std::fs::read_to_string(&file).unwrap().replace(r"CurrentVersion\\Run", r"CurrentVersion\\Elsewhere");
    std::fs::write(&file, json).unwrap();
    let r = rc::restore(&e.backups(), &id, &e.roots()).unwrap();
    assert_eq!((r.restored, r.failed.len()), (0, 1));
    assert!(!e.exists("User", r"Software\Microsoft\Windows\CurrentVersion\Elsewhere"));
    assert!(rc::restore(&e.backups(), r"..\settings", &e.roots()).is_err());
}
