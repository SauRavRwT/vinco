//! Startup registration and removal against a throwaway HKCU test key.

use std::path::Path;

use vinco_lib::startup_manager::{register_self, self_status, unregister_self, SelfStartupKeys, APP_VALUE_NAME};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

struct TestKey(String);
impl Drop for TestKey {
    fn drop(&mut self) {
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.0);
    }
}

#[test]
fn register_and_unregister_only_touches_own_value() {
    let base = format!(r"Software\SmartOptimizerTests\{}", std::process::id());
    let _guard = TestKey(base.clone());
    let keys = SelfStartupKeys { run_key: format!(r"{base}\Run"), approved_key: format!(r"{base}\Approved") };
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (run, _) = hkcu.create_subkey(&keys.run_key).unwrap();
    run.set_value("OtherApp", &r"C:\Other\other.exe".to_string()).unwrap();
    let (approved, _) = hkcu.create_subkey(&keys.approved_key).unwrap();
    approved.set_raw_value(APP_VALUE_NAME, &winreg::RegValue { bytes: vec![3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], vtype: winreg::enums::RegType::REG_BINARY }).unwrap();

    assert!(!self_status(&keys).registered);
    assert!(self_status(&keys).disabled_in_task_manager);

    let exe = Path::new(r"C:\Program Files\vinco\vinco.exe");
    register_self(&keys, exe, true).unwrap();
    let s = self_status(&keys);
    assert!(s.registered);
    assert!(s.minimized);
    assert!(!s.disabled_in_task_manager, "explicit enable clears our own disabled flag");
    let cmd: String = run.get_value(APP_VALUE_NAME).unwrap();
    assert_eq!(cmd, r#""C:\Program Files\vinco\vinco.exe" --minimized"#);

    register_self(&keys, exe, false).unwrap();
    assert!(!self_status(&keys).minimized);

    assert!(unregister_self(&keys).unwrap());
    assert!(!self_status(&keys).registered);
    assert!(!unregister_self(&keys).unwrap(), "second removal is a no-op");
    let other: String = run.get_value("OtherApp").unwrap();
    assert_eq!(other, r"C:\Other\other.exe", "other startup entries are untouched");
}

#[test]
fn real_startup_entries_can_be_listed() {
    let entries = vinco_lib::startup_manager::list_entries();
    for e in &entries {
        assert!(!e.id.is_empty());
        if e.reason.is_some() && !e.is_self {
            assert!(!e.eligible);
        }
    }
}
