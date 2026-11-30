//! Process protection with real dummy processes.

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;

use vinco_lib::process_manager::{self, classify, CloseOutcome, CloseRequest, ProcessCategory};
use vinco_lib::safety_manager::{GameDirRule, ProcessFacts, SafetyConfig, SafetyManager};
use vinco_lib::service_manager;
use sysinfo::{Pid, ProcessesToUpdate, System};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Copy PING.EXE to `dir` and run it for ~60 seconds as a harmless dummy process.
fn spawn_dummy(dir: &Path) -> (Child, PathBuf) {
    std::fs::create_dir_all(dir).unwrap();
    let src = PathBuf::from(std::env::var("SystemRoot").unwrap()).join(r"System32\PING.EXE");
    let exe = dir.join("dummy_ping.exe");
    std::fs::copy(&src, &exe).unwrap();
    let child = Command::new(&exe).args(["-n", "60", "127.0.0.1"]).creation_flags(CREATE_NO_WINDOW).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    (child, exe)
}

fn safety_for(game_dir: &Path, protected: bool) -> SafetyManager {
    SafetyManager::new(SafetyConfig {
        game_dirs: vec![GameDirRule { game_id: "test:game".into(), game_name: "Dummy Game".into(), dir: game_dir.to_string_lossy().into(), protected }],
        self_pid: std::process::id(),
        ..Default::default()
    })
}

fn start_time(sys: &mut System, pid: u32) -> u64 {
    sys.refresh_processes(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), true);
    sys.process(Pid::from_u32(pid)).expect("dummy process visible").start_time()
}

fn alive(sys: &mut System, pid: u32) -> bool {
    sys.refresh_processes(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), true);
    sys.process(Pid::from_u32(pid)).is_some()
}

#[test]
fn protected_game_process_cannot_be_closed_even_with_force() {
    let tmp = tempfile::tempdir().unwrap();
    let game_dir = tmp.path().join(r"Games\Dummy Game");
    let (mut child, exe) = spawn_dummy(&game_dir.join("bin"));
    let pid = child.id();
    let safety = safety_for(&game_dir, true);
    let mut sys = System::new().unwrap();
    let st = start_time(&mut sys, pid);

    let facts = ProcessFacts { pid, name: "dummy_ping.exe".into(), exe_path: Some(exe.to_string_lossy().into()), session_id: Some(1), ..Default::default() };
    let (cat, game) = classify(&facts, &safety);
    assert_eq!(cat, ProcessCategory::GamingApplication);
    assert_eq!(game.as_deref(), Some("Dummy Game"));

    let r = process_manager::close_processes(&mut sys, &[CloseRequest { pid, start_time: st }], true, &safety, &HashMap::new());
    assert_eq!(r[0].outcome, CloseOutcome::Refused, "{}", r[0].message);
    assert!(alive(&mut sys, pid), "protected game process must still be running");
    let _ = child.kill();
}

#[test]
fn eligible_process_closes_only_with_force_when_windowless() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut child, _exe) = spawn_dummy(&tmp.path().join("Tools"));
    let pid = child.id();
    let safety = safety_for(&tmp.path().join("NoGameHere"), true);
    let mut sys = System::new().unwrap();
    let st = start_time(&mut sys, pid);

    // Wrong start time (PID reuse protection) -> refused.
    let r = process_manager::close_processes(&mut sys, &[CloseRequest { pid, start_time: st + 1000 }], true, &safety, &HashMap::new());
    assert_eq!(r[0].outcome, CloseOutcome::Refused);
    assert!(alive(&mut sys, pid));

    // Graceful only: no window to close -> left running.
    let r = process_manager::close_processes(&mut sys, &[CloseRequest { pid, start_time: st }], false, &safety, &HashMap::new());
    assert_eq!(r[0].outcome, CloseOutcome::NeedsForce);
    assert!(alive(&mut sys, pid));

    // With explicit force -> ended.
    let r = process_manager::close_processes(&mut sys, &[CloseRequest { pid, start_time: st }], true, &safety, &HashMap::new());
    assert_eq!(r[0].outcome, CloseOutcome::Closed, "{}", r[0].message);
    let _ = child.wait();
    assert!(!alive(&mut sys, pid));
}

#[test]
fn unprotected_game_folder_still_protected_from_cleanup() {
    let tmp = tempfile::tempdir().unwrap();
    let game_dir = tmp.path().join("Game");
    std::fs::create_dir_all(&game_dir).unwrap();
    let safety = safety_for(&game_dir, false);
    assert!(safety.path_protection(&game_dir.join("data.pak")).is_some());
}

#[test]
fn real_critical_processes_are_always_refused() {
    // Only protection decisions are tested here — nothing is ever closed.
    let mut sys = System::new().unwrap();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let safety = SafetyManager::new(SafetyConfig { self_pid: std::process::id(), ..Default::default() });
    let services = service_manager::list_services();
    let by_pid = service_manager::services_by_pid(&services);
    let mut checked = 0;
    for (pid, p) in sys.processes() {
        let name = p.name().to_string_lossy().to_lowercase();
        if ["csrss.exe", "lsass.exe", "winlogon.exe", "services.exe", "svchost.exe", "dwm.exe", "explorer.exe", "msmpeng.exe"].contains(&name.as_str()) {
            let facts = ProcessFacts {
                pid: pid.as_u32(),
                name: name.clone(),
                exe_path: p.exe().map(|e| e.to_string_lossy().into()),
                session_id: vinco_lib::winutil::session_id(pid.as_u32()),
                hosted_services: by_pid.get(&pid.as_u32()).cloned().unwrap_or_default(),
                ..Default::default()
            };
            assert!(safety.process_block_reason(&facts).is_some(), "{name} must be protected");
            checked += 1;
        }
    }
    assert!(checked > 3);
    // This test process itself is protected.
    let me = ProcessFacts { pid: std::process::id(), name: "x.exe".into(), exe_path: Some(r"C:\x.exe".into()), session_id: Some(1), ..Default::default() };
    assert!(safety.process_block_reason(&me).is_some());
}

#[test]
fn service_hosting_processes_are_protected() {
    let safety = SafetyManager::new(SafetyConfig::default());
    let f = ProcessFacts {
        pid: 5000,
        name: "someservice.exe".into(),
        exe_path: Some(r"C:\Program Files\Vendor\someservice.exe".into()),
        session_id: Some(1),
        hosted_services: vec!["VendorSvc".into()],
        ..Default::default()
    };
    assert!(safety.process_block_reason(&f).unwrap().contains("service"));
    for svc in ["EasyAntiCheat", "BEService", "vgc", "Steam Client Service", "GamingServices", "XblGameSave", "EABackgroundService", "Rockstar Service"] {
        assert!(SafetyManager::is_protected_service(svc, svc).is_some(), "{svc} must be a protected service");
    }
}
