//! Windows service inspection (**read-only**).
//!
//! The application never stops, disables or reconfigures Windows services.
//! Services are enumerated so the Process Manager can show which services a
//! process hosts, and so that service-hosting processes are protected.

use std::collections::HashMap;

use serde::Serialize;
use windows::core::PCWSTR;
use windows::Win32::System::Services::{
    CloseServiceHandle, EnumServicesStatusExW, OpenSCManagerW, OpenServiceW, QueryServiceConfigW,
    ENUM_SERVICE_STATUS_PROCESSW, QUERY_SERVICE_CONFIGW, SC_ENUM_PROCESS_INFO, SC_HANDLE,
    SC_MANAGER_ENUMERATE_SERVICE, SERVICE_AUTO_START, SERVICE_BOOT_START, SERVICE_DEMAND_START,
    SERVICE_DISABLED, SERVICE_PAUSED, SERVICE_QUERY_CONFIG, SERVICE_RUNNING, SERVICE_STATE_ALL,
    SERVICE_STOPPED, SERVICE_SYSTEM_START, SERVICE_WIN32,
};

use crate::known_lists as kl;
use crate::paths;
use crate::safety_manager::SafetyManager;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ServiceCategory {
    Windows,
    Security,
    Gaming,
    ThirdParty,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ServiceInfo {
    pub name: String,
    pub display_name: String,
    pub state: String,
    pub pid: u32,
    pub start_type: Option<String>,
    pub binary_path: Option<String>,
    pub category: ServiceCategory,
    pub protected_reason: String,
}

unsafe fn pwstr_to_string(p: windows::core::PWSTR) -> String {
    if p.is_null() {
        String::new()
    } else {
        p.to_string().unwrap_or_default()
    }
}

struct Scm(SC_HANDLE);
impl Drop for Scm {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn query_config(scm: SC_HANDLE, name: &str) -> (Option<String>, Option<String>) {
    let w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let Ok(h) = OpenServiceW(scm, PCWSTR(w.as_ptr()), SERVICE_QUERY_CONFIG) else { return (None, None) };
        let h = Scm(h);
        let mut needed = 0u32;
        let _ = QueryServiceConfigW(h.0, None, 0, &mut needed);
        if needed == 0 || needed > 64 * 1024 {
            return (None, None);
        }
        let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
        let cfg = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
        if QueryServiceConfigW(h.0, Some(cfg), needed, &mut needed).is_err() {
            return (None, None);
        }
        let c = &*cfg;
        let start = match c.dwStartType {
            SERVICE_AUTO_START => "Automatic",
            SERVICE_DEMAND_START => "Manual",
            SERVICE_DISABLED => "Disabled",
            SERVICE_BOOT_START => "Boot",
            SERVICE_SYSTEM_START => "System",
            _ => "Other",
        };
        let bin = pwstr_to_string(c.lpBinaryPathName);
        (Some(start.to_string()), (!bin.is_empty()).then_some(bin))
    }
}

pub fn classify(name: &str, display: &str, binary: Option<&str>, windows_dir_norm: &str) -> (ServiceCategory, String) {
    let bin_lower = binary.map(|b| b.to_lowercase()).unwrap_or_default();
    if kl::contains(kl::SECURITY_SERVICES, name) || kl::contains_keyword(kl::SECURITY_KEYWORDS, &bin_lower) {
        return (ServiceCategory::Security, "Security service".into());
    }
    if let Some(r) = SafetyManager::is_protected_service(name, display) {
        if r.starts_with("Gaming") {
            return (ServiceCategory::Gaming, r.into());
        }
        return (ServiceCategory::Security, r.into());
    }
    let bin_norm = paths::normalize_str(bin_lower.trim_start_matches('"').split('"').next().unwrap_or(""));
    if bin_norm.is_empty() || paths::is_within(&bin_norm, windows_dir_norm) || bin_lower.contains("svchost.exe") {
        return (ServiceCategory::Windows, "Windows service".into());
    }
    (ServiceCategory::ThirdParty, "Services are never stopped by this app".into())
}

/// Enumerate all Win32 services. Requires no administrator rights.
pub fn list_services() -> Vec<ServiceInfo> {
    let windows_dir = paths::normalize(&paths::KnownDirs::detect().windows);
    let mut out = Vec::new();
    unsafe {
        let Ok(scm) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ENUMERATE_SERVICE) else {
            return out;
        };
        let scm = Scm(scm);
        let mut needed = 0u32;
        let mut count = 0u32;
        let mut resume = 0u32;
        let _ = EnumServicesStatusExW(scm.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, None, &mut needed, &mut count, Some(&mut resume), PCWSTR::null());
        if needed == 0 {
            return out;
        }
        // Allocate with 8-byte alignment for the structs at the start of the buffer.
        let mut storage = vec![0u64; (needed as usize + 4096).div_ceil(8)];
        let bytes = std::slice::from_raw_parts_mut(storage.as_mut_ptr() as *mut u8, storage.len() * 8);
        resume = 0;
        if EnumServicesStatusExW(scm.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, Some(bytes), &mut needed, &mut count, Some(&mut resume), PCWSTR::null()).is_err() {
            return out;
        }
        let items = std::slice::from_raw_parts(storage.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize);
        for it in items {
            let name = pwstr_to_string(it.lpServiceName);
            let display = pwstr_to_string(it.lpDisplayName);
            let st = it.ServiceStatusProcess.dwCurrentState;
            let state = match st {
                SERVICE_RUNNING => "Running",
                SERVICE_STOPPED => "Stopped",
                SERVICE_PAUSED => "Paused",
                _ => "Changing",
            }
            .to_string();
            let (start_type, binary_path) = query_config(scm.0, &name);
            let (category, reason) = classify(&name, &display, binary_path.as_deref(), &windows_dir);
            out.push(ServiceInfo {
                name,
                display_name: display,
                state,
                pid: it.ServiceStatusProcess.dwProcessId,
                start_type,
                binary_path: binary_path.map(|b| paths::redact(&b)),
                category,
                protected_reason: reason,
            });
        }
    }
    out.sort_by_key(|s| s.display_name.to_lowercase());
    out
}

/// Running services grouped by hosting process ID.
pub fn services_by_pid(services: &[ServiceInfo]) -> HashMap<u32, Vec<String>> {
    let mut map: HashMap<u32, Vec<String>> = HashMap::new();
    for s in services.iter().filter(|s| s.pid != 0) {
        map.entry(s.pid).or_default().push(s.name.clone());
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification() {
        let w = r"c:\windows";
        assert_eq!(classify("WinDefend", "Microsoft Defender Antivirus Service", None, w).0, ServiceCategory::Security);
        assert_eq!(classify("EasyAntiCheat", "EasyAntiCheat", Some(r#""C:\Program Files (x86)\EasyAntiCheat\EasyAntiCheat.exe""#), w).0, ServiceCategory::Gaming);
        assert_eq!(classify("Spooler", "Print Spooler", Some(r"C:\Windows\System32\spoolsv.exe"), w).0, ServiceCategory::Windows);
        assert_eq!(classify("FooSvc", "Foo Updater", Some(r#""C:\Program Files\Foo\foo.exe" -svc"#), w).0, ServiceCategory::ThirdParty);
    }

    #[test]
    fn enumerates_real_services_read_only() {
        let s = list_services();
        assert!(!s.is_empty(), "expected Windows services to be enumerable without admin rights");
        assert!(s.iter().any(|x| x.category == ServiceCategory::Windows));
    }
}
