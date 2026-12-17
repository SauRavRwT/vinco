//! Startup Manager.
//!
//! Enabling/disabling other applications' startup entries uses the same
//! mechanism as Task Manager's Startup tab: a flag in the `StartupApproved`
//! registry keys. The original `Run` value or shortcut is **never deleted**, so
//! every change is fully reversible.
//!
//! This application's own startup: the release build always runs as
//! administrator, and Windows does not start such programs from `Run` keys at
//! sign-in. So, when elevated, it is registered as a scheduled task for the
//! current user only (trigger: this user signs in; run level: highest), named
//! [`TASK_NAME`]. Without elevation (debug builds) the per-user `Run` value
//! (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\SmartSystemOptimizer`)
//! is used. Either is removed again when disabled; no services are created.

use std::path::{Path, PathBuf};

use serde::Serialize;
use winreg::enums::{RegType, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, KEY_WOW64_64KEY};
use winreg::{RegKey, RegValue, HKEY};

use crate::error::{AppError, AppResult};
use crate::known_lists as kl;
use crate::paths::{self, KnownDirs};
use crate::winutil;

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_KEY_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
pub const APPROVED_BASE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
pub const APP_VALUE_NAME: &str = "SmartSystemOptimizer";

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StartupSource {
    RegistryUser,
    RegistryMachine,
    RegistryMachine32,
    StartupFolderUser,
    StartupFolderCommon,
}

impl StartupSource {
    fn slug(self) -> &'static str {
        match self {
            StartupSource::RegistryUser => "hkcu",
            StartupSource::RegistryMachine => "hklm",
            StartupSource::RegistryMachine32 => "hklm32",
            StartupSource::StartupFolderUser => "folder_user",
            StartupSource::StartupFolderCommon => "folder_common",
        }
    }
    fn from_slug(s: &str) -> Option<Self> {
        Some(match s {
            "hkcu" => StartupSource::RegistryUser,
            "hklm" => StartupSource::RegistryMachine,
            "hklm32" => StartupSource::RegistryMachine32,
            "folder_user" => StartupSource::StartupFolderUser,
            "folder_common" => StartupSource::StartupFolderCommon,
            _ => return None,
        })
    }
    fn display(self) -> &'static str {
        match self {
            StartupSource::RegistryUser => r"Registry: HKCU\...\Run",
            StartupSource::RegistryMachine => r"Registry: HKLM\...\Run",
            StartupSource::RegistryMachine32 => r"Registry: HKLM\...\WOW6432Node\...\Run",
            StartupSource::StartupFolderUser => "Startup folder (you)",
            StartupSource::StartupFolderCommon => "Startup folder (all users)",
        }
    }
    fn approved(self) -> (HKEY, String) {
        match self {
            StartupSource::RegistryUser => (HKEY_CURRENT_USER, format!(r"{APPROVED_BASE}\Run")),
            StartupSource::RegistryMachine => (HKEY_LOCAL_MACHINE, format!(r"{APPROVED_BASE}\Run")),
            StartupSource::RegistryMachine32 => (HKEY_LOCAL_MACHINE, format!(r"{APPROVED_BASE}\Run32")),
            StartupSource::StartupFolderUser => (HKEY_CURRENT_USER, format!(r"{APPROVED_BASE}\StartupFolder")),
            StartupSource::StartupFolderCommon => (HKEY_LOCAL_MACHINE, format!(r"{APPROVED_BASE}\StartupFolder")),
        }
    }
    fn machine_wide(self) -> bool {
        matches!(self, StartupSource::RegistryMachine | StartupSource::RegistryMachine32 | StartupSource::StartupFolderCommon)
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StartupEntry {
    pub id: String,
    pub name: String,
    pub command: String,
    pub source: StartupSource,
    pub location: String,
    pub enabled: bool,
    pub eligible: bool,
    pub reason: Option<String>,
    pub requires_admin: bool,
    pub publisher: Option<String>,
    pub impact: String,
    pub is_self: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SelfStartupStatus {
    pub registered: bool,
    pub minimized: bool,
    pub command: Option<String>,
    pub disabled_in_task_manager: bool,
}

/// `StartupApproved` value: first byte even = enabled, odd = disabled.
pub fn approved_is_enabled(bytes: Option<&[u8]>) -> bool {
    match bytes {
        Some(b) if !b.is_empty() => b[0] & 1 == 0,
        _ => true,
    }
}

pub fn approved_value(enabled: bool) -> Vec<u8> {
    let mut v = vec![0u8; 12];
    if enabled {
        v[0] = 0x02;
    } else {
        v[0] = 0x03;
        // FILETIME of the change, as written by Task Manager.
        let ft = (chrono::Utc::now().timestamp() as u64 + 11_644_473_600) * 10_000_000;
        v[4..12].copy_from_slice(&ft.to_le_bytes());
    }
    v
}

/// Expand `%VAR%` references.
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            match std::env::var(var) {
                Ok(v) if !var.is_empty() => out.push_str(&v),
                _ => {
                    out.push('%');
                    out.push_str(var);
                    out.push('%');
                }
            }
            rest = &after[end + 1..];
        } else {
            out.push('%');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Executable path from a command line.
pub fn exe_from_command(cmd: &str) -> Option<PathBuf> {
    let c = expand_env(cmd.trim());
    if let Some(rest) = c.strip_prefix('"') {
        return rest.split('"').next().filter(|s| !s.is_empty()).map(PathBuf::from);
    }
    let lower = c.to_lowercase();
    if let Some(i) = lower.find(".exe") {
        return Some(PathBuf::from(&c[..i + 4]));
    }
    c.split_whitespace().next().map(PathBuf::from)
}

fn protected_reason(name: &str, command: &str) -> Option<String> {
    let hay = format!("{} {}", name.to_lowercase(), command.to_lowercase());
    if kl::contains_keyword(kl::PROTECTED_STARTUP_KEYWORDS, &hay) || kl::contains_keyword(kl::SECURITY_KEYWORDS, &hay) {
        return Some("Security, driver, cloud-sync or anti-cheat component — kept enabled".into());
    }
    if let Some(exe) = exe_from_command(command) {
        let fname = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if kl::contains(kl::SECURITY_PROCESSES, &fname) || kl::contains(kl::DRIVER_PROCESSES, &fname) || kl::contains(kl::GAMING_SERVICE_PROCESSES, &fname) {
            return Some("Security, driver or anti-cheat component — kept enabled".into());
        }
    }
    None
}

fn read_approved(source: StartupSource, value_name: &str) -> Option<Vec<u8>> {
    let (root, path) = source.approved();
    let flags = KEY_READ | if source.machine_wide() { KEY_WOW64_64KEY } else { 0 };
    let k = RegKey::predef(root).open_subkey_with_flags(&path, flags).ok()?;
    k.get_raw_value(value_name).ok().map(|v| v.bytes)
}

fn run_values(root: HKEY, path: &str) -> Vec<(String, String)> {
    let flags = KEY_READ | if root == HKEY_LOCAL_MACHINE { KEY_WOW64_64KEY } else { 0 };
    let Ok(k) = RegKey::predef(root).open_subkey_with_flags(path, flags) else { return Vec::new() };
    k.enum_values()
        .flatten()
        .filter(|(n, v)| !n.is_empty() && matches!(v.vtype, RegType::REG_SZ | RegType::REG_EXPAND_SZ))
        .map(|(n, v)| (n, v.to_string().trim_matches('"').to_string()))
        .collect()
}

fn startup_folder(source: StartupSource, k: &KnownDirs) -> PathBuf {
    match source {
        StartupSource::StartupFolderUser => k.roaming_app_data.join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
        _ => k.program_data.join(r"Microsoft\Windows\Start Menu\Programs\StartUp"),
    }
}

/// All startup entries for this user and machine.
pub fn list_entries() -> Vec<StartupEntry> {
    let k = KnownDirs::detect();
    let elevated = winutil::is_elevated();
    let mut out = Vec::new();
    let mut push = |source: StartupSource, value_name: String, display_name: String, command: String| {
        let is_self = source == StartupSource::RegistryUser && value_name == APP_VALUE_NAME;
        let enabled = approved_is_enabled(read_approved(source, &value_name).as_deref());
        let reason = if is_self { Some("Managed with the toggle in Settings".into()) } else { protected_reason(&display_name, &command) };
        let publisher = exe_from_command(&command).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))).and_then(|p| winutil::file_company_name(&p));
        out.push(StartupEntry {
            id: format!("{}|{}", source.slug(), value_name),
            name: display_name,
            command: paths::redact(&command),
            location: source.display().into(),
            enabled,
            eligible: reason.is_none() || is_self,
            requires_admin: source.machine_wide() && !elevated,
            reason,
            publisher,
            impact: "Not measured".into(),
            is_self,
            source,
        });
    };
    for (src, root, path) in [
        (StartupSource::RegistryUser, HKEY_CURRENT_USER, RUN_KEY),
        (StartupSource::RegistryMachine, HKEY_LOCAL_MACHINE, RUN_KEY),
        (StartupSource::RegistryMachine32, HKEY_LOCAL_MACHINE, RUN_KEY_32),
    ] {
        for (name, cmd) in run_values(root, path) {
            push(src, name.clone(), name, cmd);
        }
    }
    for src in [StartupSource::StartupFolderUser, StartupSource::StartupFolderCommon] {
        let dir = startup_folder(src, &k);
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let fname = e.file_name().to_string_lossy().to_string();
            if fname.eq_ignore_ascii_case("desktop.ini") || !e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let display = Path::new(&fname).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(fname.clone());
            push(src, fname.clone(), display, e.path().to_string_lossy().to_string());
        }
    }
    out
}

/// Enable or disable another application's startup entry (Task Manager method).
pub fn set_entry_enabled(id: &str, enabled: bool) -> AppResult<StartupEntry> {
    let (slug, value_name) = id.split_once('|').ok_or_else(|| AppError::msg("Invalid startup entry"))?;
    let source = StartupSource::from_slug(slug).ok_or_else(|| AppError::msg("Invalid startup entry"))?;
    let entry = list_entries().into_iter().find(|e| e.id == id).ok_or_else(|| AppError::msg("Startup entry not found"))?;
    if entry.is_self {
        return Err(AppError::msg("Use the \"Launch when Windows starts\" toggle for this app"));
    }
    if !entry.eligible {
        return Err(AppError::Safety(entry.reason.unwrap_or_else(|| "This entry is protected".into())));
    }
    if source.machine_wide() && !winutil::is_elevated() {
        return Err(AppError::NeedsAdmin("this entry applies to all users".into()));
    }
    let (root, path) = source.approved();
    let flags = KEY_SET_VALUE | KEY_READ | if source.machine_wide() { KEY_WOW64_64KEY } else { 0 };
    let key = match RegKey::predef(root).open_subkey_with_flags(&path, flags) {
        Ok(k) => k,
        Err(_) => RegKey::predef(root).create_subkey(&path).map(|(k, _)| k)?,
    };
    key.set_raw_value(value_name, &RegValue { bytes: approved_value(enabled), vtype: RegType::REG_BINARY })?;
    list_entries().into_iter().find(|e| e.id == id).ok_or_else(|| AppError::msg("Startup entry not found after update"))
}

// This application's own startup registration

/// Registry locations for the app's own registration (parameterized for tests).
#[derive(Clone, Debug)]
pub struct SelfStartupKeys {
    pub run_key: String,
    pub approved_key: String,
}

impl Default for SelfStartupKeys {
    fn default() -> Self {
        SelfStartupKeys { run_key: RUN_KEY.into(), approved_key: format!(r"{APPROVED_BASE}\Run") }
    }
}

pub fn self_command(exe: &Path, minimized: bool) -> String {
    format!("\"{}\"{}", exe.display(), if minimized { " --minimized" } else { "" })
}

pub fn register_self(keys: &SelfStartupKeys, exe: &Path, minimized: bool) -> AppResult<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (run, _) = hkcu.create_subkey(&keys.run_key)?;
    run.set_value(APP_VALUE_NAME, &self_command(exe, minimized))?;
    // The user explicitly enabled startup here, so clear a previous
    // "disabled" flag for *this app's own* entry.
    if let Ok(approved) = hkcu.open_subkey_with_flags(&keys.approved_key, KEY_SET_VALUE | KEY_READ) {
        if approved.get_raw_value(APP_VALUE_NAME).is_ok() {
            let _ = approved.delete_value(APP_VALUE_NAME);
        }
    }
    Ok(())
}

/// Remove only this application's own registration.
pub fn unregister_self(keys: &SelfStartupKeys) -> AppResult<bool> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(run) = hkcu.open_subkey_with_flags(&keys.run_key, KEY_SET_VALUE | KEY_READ) else { return Ok(false) };
    if run.get_raw_value(APP_VALUE_NAME).is_err() {
        return Ok(false);
    }
    run.delete_value(APP_VALUE_NAME)?;
    if let Ok(approved) = hkcu.open_subkey_with_flags(&keys.approved_key, KEY_SET_VALUE | KEY_READ) {
        let _ = approved.delete_value(APP_VALUE_NAME);
    }
    Ok(true)
}

/// The `Run`-value registration only (see [`self_startup_status`]).
pub fn self_status(keys: &SelfStartupKeys) -> SelfStartupStatus {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let command = hkcu.open_subkey(&keys.run_key).ok().and_then(|k| k.get_value::<String, _>(APP_VALUE_NAME).ok());
    let disabled = hkcu
        .open_subkey(&keys.approved_key)
        .ok()
        .and_then(|k| k.get_raw_value(APP_VALUE_NAME).ok())
        .is_some_and(|v| !approved_is_enabled(Some(&v.bytes)));
    SelfStartupStatus {
        registered: command.is_some(),
        minimized: command.as_deref().is_some_and(|c| c.contains("--minimized")),
        command: command.map(|c| paths::redact(&c)),
        disabled_in_task_manager: disabled,
    }
}

// Scheduled-task registration (elevated)

/// Name of this app's own sign-in task in Task Scheduler.
pub const TASK_NAME: &str = "vinco (start at sign-in)";

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// `DOMAIN\user` of the signed-in user.
pub fn current_user() -> Option<String> {
    let user = std::env::var("USERNAME").ok().filter(|u| !u.is_empty())?;
    Some(match std::env::var("USERDOMAIN").ok().filter(|d| !d.is_empty()) {
        Some(d) => format!(r"{d}\{user}"),
        None => user,
    })
}

/// Task definition: start `exe` with the highest privileges when `user` signs
/// in, for that user only, with no time limit and also on battery.
pub fn task_xml(exe: &Path, minimized: bool, user: &str) -> String {
    let user = xml_escape(user);
    let exe = xml_escape(&exe.display().to_string());
    let args = if minimized { "<Arguments>--minimized</Arguments>" } else { "" };
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Starts vinco with administrator privileges when you sign in. Managed with "Launch when Windows starts" in vinco's Settings.</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command>{args}</Exec></Actions>
</Task>
"#
    )
}

fn schtasks(args: &[&str]) -> std::io::Result<std::process::Output> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("schtasks.exe").args(args).creation_flags(CREATE_NO_WINDOW).output()
}

/// schtasks prints UTF-16 when asked for XML and the console code page otherwise.
fn decode_output(bytes: &[u8]) -> String {
    let utf16 = bytes.len() >= 2 && (bytes.starts_with(&[0xFF, 0xFE]) || bytes.iter().skip(1).step_by(2).take(64).all(|b| *b == 0));
    if utf16 {
        let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units).trim_start_matches('\u{feff}').to_string()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn failure(out: &std::process::Output) -> AppError {
    let text = decode_output(&out.stderr);
    let text = text.trim();
    AppError::msg(if text.is_empty() { "Task Scheduler refused the change".to_string() } else { text.to_string() })
}

pub fn register_self_task(exe: &Path, minimized: bool) -> AppResult<()> {
    let user = current_user().ok_or_else(|| AppError::msg("Could not tell which user is signed in"))?;
    let xml = task_xml(exe, minimized, &user);
    let file = std::env::temp_dir().join(format!("vinco-task-{}.xml", std::process::id()));
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(xml.encode_utf16().flat_map(|u| u.to_le_bytes()));
    std::fs::write(&file, bytes)?;
    let out = schtasks(&["/Create", "/TN", TASK_NAME, "/XML", &file.to_string_lossy(), "/F"]);
    let _ = std::fs::remove_file(&file);
    let out = out?;
    if out.status.success() {
        Ok(())
    } else {
        Err(failure(&out))
    }
}

fn query_task_xml() -> Option<String> {
    let out = schtasks(&["/Query", "/TN", TASK_NAME, "/XML"]).ok()?;
    out.status.success().then(|| decode_output(&out.stdout))
}

/// Remove this app's own sign-in task. `Ok(false)` when there is none.
pub fn unregister_self_task() -> AppResult<bool> {
    if query_task_xml().is_none() {
        return Ok(false);
    }
    let out = schtasks(&["/Delete", "/TN", TASK_NAME, "/F"])?;
    if out.status.success() {
        Ok(true)
    } else {
        Err(failure(&out))
    }
}

fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&format!("</{name}>"))? + start;
    Some(&xml[start..end])
}

/// Command line of a task definition, and whether it is enabled.
pub fn parse_task(xml: &str) -> Option<(String, bool)> {
    let exe = xml_unescape(tag(xml, "Command")?.trim());
    let args = tag(xml, "Arguments").map(|a| xml_unescape(a.trim())).unwrap_or_default();
    let command = if args.is_empty() { format!("\"{exe}\"") } else { format!("\"{exe}\" {args}") };
    Some((command, !xml.contains("<Enabled>false</Enabled>")))
}

/// This app's startup registration: the sign-in task, or else the `Run` value.
pub fn self_startup_status() -> SelfStartupStatus {
    if let Some((command, enabled)) = query_task_xml().as_deref().and_then(parse_task) {
        return SelfStartupStatus {
            registered: true,
            minimized: command.contains("--minimized"),
            command: Some(paths::redact(&command)),
            disabled_in_task_manager: !enabled,
        };
    }
    self_status(&SelfStartupKeys::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_definition_roundtrip() {
        let exe = Path::new(r"C:\Users\A & B\AppData\Local\vinco\vinco.exe");
        let xml = task_xml(exe, true, r"PC\A & B");
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains(r"<UserId>PC\A &amp; B</UserId>"));
        let (command, enabled) = parse_task(&xml).unwrap();
        assert_eq!(command, r#""C:\Users\A & B\AppData\Local\vinco\vinco.exe" --minimized"#);
        assert!(enabled);
        let (command, _) = parse_task(&task_xml(exe, false, "u")).unwrap();
        assert!(!command.contains("--minimized"));
        assert!(!parse_task(&xml.replacen("<Enabled>true</Enabled>", "<Enabled>false</Enabled>", 1)).unwrap().1);
    }

    #[test]
    fn decodes_both_schtasks_encodings() {
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend("<Task/>".encode_utf16().flat_map(|u| u.to_le_bytes()));
        assert_eq!(decode_output(&utf16), "<Task/>");
        assert_eq!(decode_output(b"ERROR: x"), "ERROR: x");
    }

    #[test]
    fn approved_flag_semantics() {
        assert!(approved_is_enabled(None));
        assert!(approved_is_enabled(Some(&[0x02, 0, 0])));
        assert!(approved_is_enabled(Some(&[0x06])));
        assert!(!approved_is_enabled(Some(&[0x03])));
        assert!(!approved_is_enabled(Some(&approved_value(false))));
        assert!(approved_is_enabled(Some(&approved_value(true))));
        assert_eq!(approved_value(false).len(), 12);
    }

    #[test]
    fn parses_commands() {
        assert_eq!(exe_from_command(r#""C:\Program Files\App\app.exe" --tray"#), Some(PathBuf::from(r"C:\Program Files\App\app.exe")));
        assert_eq!(exe_from_command(r"C:\Tools\x.exe /min"), Some(PathBuf::from(r"C:\Tools\x.exe")));
        std::env::set_var("SO_TEST_VAR", r"C:\Env");
        assert_eq!(expand_env(r"%SO_TEST_VAR%\a.exe"), r"C:\Env\a.exe");
        assert_eq!(expand_env("100% sure"), "100% sure");
    }

    #[test]
    fn protected_entries() {
        assert!(protected_reason("SecurityHealth", r"%windir%\system32\SecurityHealthSystray.exe").is_some());
        assert!(protected_reason("RtkAudUService", r#""C:\Windows\System32\RtkAudUService64.exe" -background"#).is_some());
        assert!(protected_reason("Spotify", r#""C:\Users\x\AppData\Roaming\Spotify\Spotify.exe" /background"#).is_none());
    }
}
