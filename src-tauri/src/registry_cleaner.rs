//! Registry cleaner.
//!
//! Finds three kinds of entries and nothing else:
//!
//! * **empty** — vendor keys under `Software` whose whole tree holds no value;
//! * **unused** — entries that point to a program file that no longer exists;
//! * **harmful** — a short list of well-known hijack and lock-out settings.
//!
//! Deliberately out of scope: COM classes, type libraries, file extensions,
//! services, drivers and everything below `Software\Microsoft` that is not
//! listed in [`bases`]. Guessing there is how registry cleaners break Windows.
//!
//! Safety rules, in the same spirit as the junk cleaner:
//!
//! 1. a scan never writes; the UI sends finding **IDs**, never registry paths;
//! 2. "missing" needs proof: the drive must be a connected fixed drive and
//!    Windows must answer *not found*. Access denied, network paths, unplugged
//!    drives and unresolved variables all count as "unknown" and are ignored;
//! 3. entries of games, launchers, anti-cheat, security and driver software are
//!    skipped;
//! 4. right before removal the registry is scanned again and only findings that
//!    are rediscovered with identical content are removed;
//! 5. a backup (JSON for in-app restore and a standard `.reg` file) is written
//!    and flushed first. No backup, no removal.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use winreg::enums::{RegType, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE};
use winreg::types::FromRegValue;
use winreg::{RegKey, RegValue, HKEY};

use crate::error::{AppError, AppResult};
use crate::junk_scanner::Safety;
use crate::known_lists as kl;
use crate::paths;
use crate::safety_manager::{ProtectionKind, SafetyManager};
use crate::settings::write_json_atomic;
use crate::startup_manager::expand_env;
use crate::winutil;

const MAX_FINDINGS: usize = 5000;
const MAX_TREE_KEYS: usize = 2000;
const MAX_TREE_BYTES: usize = 4 * 1024 * 1024;
const PREVIEW_CHARS: usize = 220;
/// An empty vendor key must have been untouched this long to be called safe.
const EMPTY_KEY_MIN_AGE_DAYS: i64 = 30;
const ACCESS_DELETE: u32 = 0x0001_0000;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const RUN_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
const SHARED_DLLS: &str = r"Software\Microsoft\Windows\CurrentVersion\SharedDLLs";
const SHARED_DLLS_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\SharedDLLs";
const MUI_CACHE: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
const COMPAT_STORE: &str = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store";
const OPEN_WITH: &str = r"Software\Classes\Applications";
const IFEO: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";
const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const NT_WINDOWS: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Windows";
const POLICIES_SYSTEM: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\System";
const POLICIES_EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
const POLICIES_CMD: &str = r"Software\Policies\Microsoft\Windows\System";
const POLICIES_DEFENDER: &str = r"Software\Policies\Microsoft\Windows Defender";
const CLASSES: &str = r"Software\Classes";

/// Keys directly below `Software` that are never treated as vendor keys.
const RESERVED_SOFTWARE_KEYS: &[&str] = &[
    "microsoft", "classes", "policies", "wow6432node", "clients", "registeredapplications", "odbc", "partner",
    "setup", "cvsm", "windows", "openssh", "appdatalow", "khronos", "defaultuserenvironment", "ole", "rpc",
];

/// Helpers reachable from the sign-in screen. A `Debugger` on one of them gives
/// anyone at the keyboard a program running as SYSTEM.
const SIGN_IN_TOOLS: &[&str] =
    &["sethc.exe", "utilman.exe", "osk.exe", "magnify.exe", "narrator.exe", "displayswitch.exe", "atbroker.exe"];
const REPAIR_TOOLS: &[&str] = &["taskmgr.exe", "regedit.exe", "msconfig.exe", "mmc.exe", "rstrui.exe", "explorer.exe"];

/// Per-user overrides of these classes redirect how programs or elevated
/// Windows tools start. Windows itself never creates them.
const HIJACKABLE_CLASSES: &[&str] = &["exefile", "comfile", "batfile", "cmdfile", "piffile", "mscfile", "ms-settings"];

const EXECUTABLE_EXTENSIONS: &[&str] = &[".exe", ".com", ".bat", ".cmd", ".scr", ".vbs", ".js", ".msc", ".lnk"];

// ---------------------------------------------------------------------------
// Model

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum Hive {
    User,
    Machine,
}

impl Hive {
    fn long_name(self) -> &'static str {
        match self {
            Hive::User => "HKEY_CURRENT_USER",
            Hive::Machine => "HKEY_LOCAL_MACHINE",
        }
    }
    fn short_name(self) -> &'static str {
        match self {
            Hive::User => "HKCU",
            Hive::Machine => "HKLM",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum RegCategory {
    Harmful,
    EmptyKey,
    StartupLeftover,
    AppPath,
    OpenWith,
    UninstallLeftover,
    SharedDll,
    MuiCache,
    CompatStore,
}

impl RegCategory {
    pub const ALL: [RegCategory; 9] = [
        RegCategory::Harmful,
        RegCategory::EmptyKey,
        RegCategory::StartupLeftover,
        RegCategory::AppPath,
        RegCategory::OpenWith,
        RegCategory::UninstallLeftover,
        RegCategory::SharedDll,
        RegCategory::MuiCache,
        RegCategory::CompatStore,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RegCategory::Harmful => "Potentially harmful settings",
            RegCategory::EmptyKey => "Empty keys",
            RegCategory::StartupLeftover => "Startup entries of missing programs",
            RegCategory::AppPath => "App shortcuts to missing programs",
            RegCategory::OpenWith => "\"Open with\" entries of missing programs",
            RegCategory::UninstallLeftover => "Leftover uninstall entries",
            RegCategory::SharedDll => "Shared files that no longer exist",
            RegCategory::MuiCache => "Cached names of missing programs",
            RegCategory::CompatStore => "Compatibility records of missing programs",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            RegCategory::Harmful => "Settings often used by malware to hijack programs or lock you out of Windows tools. Review each one: an administrator can set some of them on purpose.",
            RegCategory::EmptyKey => "Keys left behind by programs, with no value anywhere inside them.",
            RegCategory::StartupLeftover => "Windows tries to start these at sign-in, but the program file is gone.",
            RegCategory::AppPath => "Names for the Run dialog that lead to a deleted program.",
            RegCategory::OpenWith => "Programs offered in \"Open with\" that are no longer installed.",
            RegCategory::UninstallLeftover => "Listed under Installed apps, but both the program and its uninstaller are gone.",
            RegCategory::SharedDll => "Usage counters for files that were already deleted.",
            RegCategory::MuiCache => "Display names Windows remembered for programs that are gone.",
            RegCategory::CompatStore => "Notes from the compatibility assistant about programs that are gone.",
        }
    }
}

/// A registry location. `value: None` means the key with everything in it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct RegTarget {
    pub hive: Hive,
    pub key: String,
    pub value: Option<String>,
}

impl RegTarget {
    fn key(hive: Hive, key: impl Into<String>) -> Self {
        RegTarget { hive, key: key.into(), value: None }
    }
    fn value(hive: Hive, key: impl Into<String>, value: impl Into<String>) -> Self {
        RegTarget { hive, key: key.into(), value: Some(value.into()) }
    }
    fn display(&self) -> String {
        format!(r"{}\{}", self.hive.short_name(), self.key)
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RegFinding {
    pub id: u32,
    pub category: RegCategory,
    pub safety: Safety,
    pub title: String,
    pub location: String,
    pub value_name: Option<String>,
    pub data: String,
    pub reason: String,
    pub requires_admin: bool,
    #[serde(skip)]
    pub target: RegTarget,
    #[serde(skip)]
    fingerprint: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RegGroup {
    pub category: RegCategory,
    pub label: String,
    pub description: String,
    pub findings: Vec<RegFinding>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RegScan {
    pub scan_id: u64,
    pub finished_at: String,
    pub duration_ms: u64,
    pub groups: Vec<RegGroup>,
    pub total: usize,
    pub safe: usize,
    pub optional: usize,
    pub harmful: usize,
    /// Entries left out because they belong to protected software.
    pub protected_skipped: usize,
    pub elevated: bool,
}

impl RegScan {
    pub fn findings(&self) -> impl Iterator<Item = &RegFinding> {
        self.groups.iter().flat_map(|g| g.findings.iter())
    }

    fn recount(&mut self) {
        self.groups.retain(|g| !g.findings.is_empty());
        let count = |s: Safety| self.groups.iter().flat_map(|g| &g.findings).filter(|f| f.safety == s).count();
        self.safe = count(Safety::Green);
        self.optional = count(Safety::Yellow);
        self.total = self.groups.iter().map(|g| g.findings.len()).sum();
        self.harmful = self.groups.iter().filter(|g| g.category == RegCategory::Harmful).map(|g| g.findings.len()).sum();
    }

    /// Drop entries that were just removed so they cannot be selected again.
    pub fn forget(&mut self, removed: &[u32]) {
        let ids: HashSet<u32> = removed.iter().copied().collect();
        for g in self.groups.iter_mut() {
            g.findings.retain(|f| !ids.contains(&f.id));
        }
        self.recount();
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RegCleanRequest {
    pub scan_id: u64,
    pub ids: Vec<u32>,
    pub approve_yellow: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RegSkipped {
    pub location: String,
    pub reason: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RegCleanReport {
    pub requested: usize,
    pub removed: usize,
    pub skipped: Vec<RegSkipped>,
    pub failed: usize,
    pub backup_id: Option<String>,
    #[serde(skip)]
    pub removed_ids: Vec<u32>,
}

// ---------------------------------------------------------------------------
// Registry access

/// Where the two hives live. Tests redirect both into a throwaway key, so no
/// test can ever touch the real `Software` tree.
pub struct Roots {
    user: (HKEY, String),
    machine: (HKEY, String),
}

impl Roots {
    pub fn system() -> Self {
        Roots { user: (HKEY_CURRENT_USER, String::new()), machine: (HKEY_LOCAL_MACHINE, String::new()) }
    }

    pub fn redirected(base: &str) -> Self {
        Roots { user: (HKEY_CURRENT_USER, format!(r"{base}\User")), machine: (HKEY_CURRENT_USER, format!(r"{base}\Machine")) }
    }

    fn resolve(&self, hive: Hive, path: &str) -> (RegKey, String) {
        let (root, prefix) = match hive {
            Hive::User => &self.user,
            Hive::Machine => &self.machine,
        };
        let full = if prefix.is_empty() { path.to_string() } else { format!(r"{prefix}\{path}") };
        (RegKey::predef(*root), full)
    }

    fn open_with(&self, hive: Hive, path: &str, flags: u32) -> std::io::Result<RegKey> {
        let (root, full) = self.resolve(hive, path);
        root.open_subkey_with_flags(full, flags)
    }

    fn open(&self, hive: Hive, path: &str) -> Option<RegKey> {
        self.open_with(hive, path, KEY_READ).ok()
    }

    fn create(&self, hive: Hive, path: &str) -> std::io::Result<RegKey> {
        let (root, full) = self.resolve(hive, path);
        root.create_subkey(full).map(|(k, _)| k)
    }

    /// Whether this process may remove the target. Opening a key with write
    /// access changes nothing; it only asks Windows to check permissions.
    fn can_remove(&self, t: &RegTarget) -> bool {
        let flags = if t.value.is_some() { KEY_SET_VALUE } else { ACCESS_DELETE | KEY_READ | KEY_SET_VALUE };
        self.open_with(t.hive, &t.key, flags).is_ok()
    }

    fn remove(&self, t: &RegTarget) -> std::io::Result<()> {
        match &t.value {
            Some(v) => self.open_with(t.hive, &t.key, KEY_SET_VALUE)?.delete_value(v),
            None => {
                let (root, full) = self.resolve(t.hive, &t.key);
                root.delete_subkey_all(&full)
            }
        }
    }
}

fn type_code(t: &RegType) -> u32 {
    match t {
        RegType::REG_NONE => 0,
        RegType::REG_SZ => 1,
        RegType::REG_EXPAND_SZ => 2,
        RegType::REG_BINARY => 3,
        RegType::REG_DWORD => 4,
        RegType::REG_DWORD_BIG_ENDIAN => 5,
        RegType::REG_LINK => 6,
        RegType::REG_MULTI_SZ => 7,
        RegType::REG_RESOURCE_LIST => 8,
        RegType::REG_FULL_RESOURCE_DESCRIPTOR => 9,
        RegType::REG_RESOURCE_REQUIREMENTS_LIST => 10,
        RegType::REG_QWORD => 11,
    }
}

fn type_from_code(c: u32) -> Option<RegType> {
    Some(match c {
        0 => RegType::REG_NONE,
        1 => RegType::REG_SZ,
        2 => RegType::REG_EXPAND_SZ,
        3 => RegType::REG_BINARY,
        4 => RegType::REG_DWORD,
        5 => RegType::REG_DWORD_BIG_ENDIAN,
        7 => RegType::REG_MULTI_SZ,
        8 => RegType::REG_RESOURCE_LIST,
        9 => RegType::REG_FULL_RESOURCE_DESCRIPTOR,
        10 => RegType::REG_RESOURCE_REQUIREMENTS_LIST,
        11 => RegType::REG_QWORD,
        _ => return None,
    })
}

fn text(v: &RegValue) -> Option<String> {
    matches!(v.vtype, RegType::REG_SZ | RegType::REG_EXPAND_SZ).then(|| String::from_reg_value(v).unwrap_or_default())
}

fn text_value(k: &RegKey, name: &str) -> Option<String> {
    k.get_raw_value(name).ok().and_then(|v| text(&v)).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn flag_is_set(k: &RegKey, name: &str) -> bool {
    k.get_value::<u32, _>(name).is_ok_and(|v| v != 0)
}

// ---------------------------------------------------------------------------
// Snapshots (used for the fingerprint, the backup and the restore)

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
struct SavedValue {
    name: String,
    kind: u32,
    hex: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
struct SavedKey {
    path: String,
    values: Vec<SavedValue>,
}

fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn saved(name: &str, v: &RegValue) -> SavedValue {
    SavedValue { name: name.to_string(), kind: type_code(&v.vtype), hex: to_hex(&v.bytes) }
}

fn snapshot_tree(key: &RegKey, path: &str, out: &mut Vec<SavedKey>, bytes: &mut usize) -> Result<(), String> {
    if out.len() >= MAX_TREE_KEYS || *bytes > MAX_TREE_BYTES {
        return Err("Contains more data than expected".into());
    }
    let mut values = Vec::new();
    for item in key.enum_values() {
        let (name, v) = item.map_err(|e| format!("Cannot read every value: {e}"))?;
        *bytes += v.bytes.len();
        values.push(saved(&name, &v));
    }
    values.sort_by(|a, b| a.name.cmp(&b.name));
    out.push(SavedKey { path: path.to_string(), values });
    for sub in key.enum_keys() {
        let sub = sub.map_err(|e| format!("Cannot read every subkey: {e}"))?;
        let child = key.open_subkey(&sub).map_err(|e| format!("Cannot open a subkey: {e}"))?;
        snapshot_tree(&child, &format!(r"{path}\{sub}"), out, bytes)?;
    }
    Ok(())
}

fn snapshot(roots: &Roots, t: &RegTarget) -> Result<Vec<SavedKey>, String> {
    let key = roots.open_with(t.hive, &t.key, KEY_READ).map_err(|_| "No longer exists".to_string())?;
    match &t.value {
        Some(name) => {
            let v = key.get_raw_value(name).map_err(|_| "No longer exists".to_string())?;
            Ok(vec![SavedKey { path: t.key.clone(), values: vec![saved(name, &v)] }])
        }
        None => {
            let mut out = Vec::new();
            snapshot_tree(&key, &t.key, &mut out, &mut 0)?;
            Ok(out)
        }
    }
}

fn fingerprint(keys: &[SavedKey]) -> u64 {
    let mut h = DefaultHasher::new();
    keys.hash(&mut h);
    h.finish()
}

// ---------------------------------------------------------------------------
// "Does this file still exist?"

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Exists,
    Missing,
    /// Not provable either way; such entries are never reported.
    Unknown,
}

/// Look up a full path. Only a connected fixed drive can prove absence.
pub fn presence(raw: &str) -> Presence {
    let p = expand_env(raw.trim().trim_matches('"'));
    let b = p.as_bytes();
    let absolute = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    if !absolute || p.contains(['%', '<', '>', '|', '?', '*', '"', '\0']) {
        return Presence::Unknown;
    }
    if !winutil::is_fixed_drive(&p[..2]) {
        return Presence::Unknown;
    }
    let mut candidates = vec![PathBuf::from(&p)];
    // 32-bit programs record System32 while the file lives in SysWOW64.
    let lower = p.to_ascii_lowercase();
    for (from, to) in [(r"\system32\", r"\SysWOW64\"), (r"\sysnative\", r"\System32\")] {
        if let Some(i) = lower.find(from) {
            candidates.push(PathBuf::from(format!("{}{}{}", &p[..i], to, &p[i + from.len()..])));
        }
    }
    for c in candidates {
        match std::fs::symlink_metadata(&c) {
            Ok(_) => return Presence::Exists,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Presence::Unknown,
        }
    }
    Presence::Missing
}

fn has_executable_extension(p: &str) -> bool {
    let l = p.trim().to_ascii_lowercase();
    EXECUTABLE_EXTENSIONS.iter().any(|e| l.ends_with(e))
}

/// Presence of the program a command line starts, with the path that was
/// examined. Unquoted paths with spaces are resolved the way Windows does:
/// every possible end of the path is tried, and one hit means "exists".
pub fn command_presence(cmd: &str) -> (Presence, String) {
    let c = expand_env(cmd.trim());
    if let Some(rest) = c.strip_prefix('"') {
        let p = rest.split('"').next().unwrap_or_default().to_string();
        let found = if has_executable_extension(&p) { presence(&p) } else { Presence::Unknown };
        return (found, p);
    }
    let lower = c.to_ascii_lowercase();
    let mut ends: Vec<usize> = EXECUTABLE_EXTENSIONS
        .iter()
        .flat_map(|e| lower.match_indices(e).map(|(i, _)| i + e.len()))
        .filter(|&end| lower[end..].chars().next().is_none_or(|n| n.is_whitespace() || matches!(n, ',' | '"' | '/')))
        .collect();
    ends.sort_unstable();
    let mut first_missing = None;
    for end in ends {
        match presence(&c[..end]) {
            Presence::Exists => return (Presence::Exists, c[..end].to_string()),
            Presence::Unknown => return (Presence::Unknown, c[..end].to_string()),
            Presence::Missing => first_missing = first_missing.or(Some(end)),
        }
    }
    match first_missing {
        Some(end) => (Presence::Missing, c[..end].to_string()),
        None => (Presence::Unknown, c),
    }
}

// ---------------------------------------------------------------------------
// Scan

/// Registry locations a category may read, remove from and restore to.
fn bases(c: RegCategory) -> &'static [&'static str] {
    match c {
        RegCategory::Harmful => &[
            RUN, RUN_ONCE, RUN_32, IFEO, WINLOGON, NT_WINDOWS, POLICIES_SYSTEM, POLICIES_EXPLORER, POLICIES_CMD,
            POLICIES_DEFENDER, CLASSES,
        ],
        RegCategory::EmptyKey => &["Software"],
        RegCategory::StartupLeftover => &[RUN, RUN_ONCE, RUN_32],
        RegCategory::AppPath => &[APP_PATHS],
        RegCategory::OpenWith => &[OPEN_WITH],
        RegCategory::UninstallLeftover => &[UNINSTALL, UNINSTALL_32],
        RegCategory::SharedDll => &[SHARED_DLLS, SHARED_DLLS_32],
        RegCategory::MuiCache => &[MUI_CACHE],
        RegCategory::CompatStore => &[COMPAT_STORE],
    }
}

fn is_reserved_software_key(name: &str) -> bool {
    kl::contains(RESERVED_SOFTWARE_KEYS, name)
}

fn in_scope(c: RegCategory, t: &RegTarget) -> bool {
    let key = t.key.to_lowercase();
    if c == RegCategory::EmptyKey {
        let rest = key.strip_prefix(r"software\").map(|r| r.strip_prefix(r"wow6432node\").unwrap_or(r));
        return t.value.is_none() && rest.is_some_and(|r| !r.is_empty() && !is_reserved_software_key(r.split('\\').next().unwrap_or("")));
    }
    bases(c).iter().any(|b| {
        let b = b.to_lowercase();
        // Removing a base key itself is never allowed, only what is inside it.
        if t.value.is_some() { paths::is_within(&key, &b) } else { key != b && paths::is_within(&key, &b) }
    })
}

/// Software whose registry entries are left alone, even when a file is missing:
/// a game on a library that is being moved must keep its entries.
pub(crate) fn protected_name(name: &str) -> bool {
    let n = format!("\\{}\\", name.to_lowercase());
    kl::contains_keyword(kl::SECURITY_KEYWORDS, &n)
        || kl::contains_keyword(kl::GAMING_SERVICE_KEYWORDS, &n)
        || kl::contains_keyword(kl::GAME_PUBLISHER_KEYWORDS, &n)
        || kl::contains_keyword(kl::PROTECTED_STARTUP_KEYWORDS, &n)
        || n.split('\\').any(|c| kl::contains(kl::GAME_DATA_COMPONENTS, c))
}

fn protected_path(safety: &SafetyManager, path: &str) -> bool {
    let norm = paths::normalize_str(path);
    if safety.game_for_path(&norm).is_some() || safety.is_launcher_path(&norm) {
        return true;
    }
    if kl::contains_keyword(kl::SECURITY_KEYWORDS, &norm) || kl::contains_keyword(kl::DRIVER_PATH_KEYWORDS, &norm) {
        return true;
    }
    if let Some(file) = Path::new(&norm).file_name().and_then(|f| f.to_str()) {
        if [kl::SECURITY_PROCESSES, kl::DRIVER_PROCESSES, kl::GAMING_SERVICE_PROCESSES, kl::LAUNCHER_PROCESSES, kl::WINDOWS_SYSTEM_PROCESSES]
            .iter()
            .any(|l| kl::contains(l, file))
        {
            return true;
        }
    }
    // Personal folders are fine here: only a registry note about a file that is
    // already gone would be removed, never a file.
    safety.path_protection_lexical(Path::new(path)).is_some_and(|r| {
        !matches!(r.kind, ProtectionKind::System | ProtectionKind::ApplicationData | ProtectionKind::UserData)
    })
}

struct Scanner<'a> {
    roots: &'a Roots,
    safety: &'a SafetyManager,
    elevated: bool,
    seen: HashSet<RegTarget>,
    found: Vec<RegFinding>,
    protected: usize,
}

impl Scanner<'_> {
    fn add(&mut self, category: RegCategory, safety: Safety, target: RegTarget, title: String, data: String, reason: impl Into<String>) {
        if self.found.len() >= MAX_FINDINGS || self.seen.contains(&target) || !in_scope(category, &target) {
            return;
        }
        // Entries that cannot be read completely could not be backed up.
        let Ok(keys) = snapshot(self.roots, &target) else { return };
        let requires_admin = safety != Safety::Red && !self.elevated && !self.roots.can_remove(&target);
        let mut preview: String = paths::redact(&data).chars().take(PREVIEW_CHARS).collect();
        if data.chars().count() > PREVIEW_CHARS {
            preview.push('…');
        }
        self.found.push(RegFinding {
            id: self.found.len() as u32 + 1,
            category,
            safety,
            title,
            location: paths::redact(&target.display()),
            value_name: target.value.as_ref().map(|v| if v.is_empty() { "(Default)".into() } else { paths::redact(v) }),
            data: preview,
            reason: reason.into(),
            requires_admin,
            fingerprint: fingerprint(&keys),
            target: target.clone(),
        });
        self.seen.insert(target);
    }

    /// True (and counted) when the entry belongs to protected software.
    fn guarded(&mut self, name: &str, path: &str) -> bool {
        let g = protected_name(name) || protected_path(self.safety, path);
        if g {
            self.protected += 1;
        }
        g
    }

    fn harmful(&mut self) {
        const C: RegCategory = RegCategory::Harmful;
        let y = Safety::Yellow;

        // Programs that are silently replaced when started.
        if let Some(ifeo) = self.roots.open(Hive::Machine, IFEO) {
            for exe in ifeo.enum_keys().flatten() {
                let Some(dbg) = ifeo.open_subkey(&exe).ok().and_then(|k| text_value(&k, "Debugger")) else { continue };
                let name = exe.to_lowercase();
                let reason = if kl::contains(SIGN_IN_TOOLS, &name) {
                    format!("{exe} can be opened from the sign-in screen, and it is redirected to another program. This is a known way to get in without a password.")
                } else if kl::contains(kl::SECURITY_PROCESSES, &name) {
                    format!("{exe} is security software, and starting it is redirected to another program.")
                } else if kl::contains(REPAIR_TOOLS, &name) && !dbg.to_lowercase().contains("procexp") {
                    format!("{exe} is redirected to another program when it starts.")
                } else if command_presence(&dbg).0 == Presence::Missing {
                    format!("{exe} cannot start: it is redirected to a program that no longer exists.")
                } else {
                    continue;
                };
                self.add(C, y, RegTarget::value(Hive::Machine, format!(r"{IFEO}\{exe}"), "Debugger"), format!("{exe} is redirected"), dbg, reason);
            }
        }

        // Windows tools switched off.
        for (hive, key, value, what) in [
            (Hive::User, POLICIES_SYSTEM, "DisableTaskMgr", "Task Manager is turned off"),
            (Hive::Machine, POLICIES_SYSTEM, "DisableTaskMgr", "Task Manager is turned off for everyone"),
            (Hive::User, POLICIES_SYSTEM, "DisableRegistryTools", "Registry Editor is turned off"),
            (Hive::Machine, POLICIES_SYSTEM, "DisableRegistryTools", "Registry Editor is turned off for everyone"),
            (Hive::User, POLICIES_CMD, "DisableCMD", "Command Prompt is turned off"),
            (Hive::User, POLICIES_EXPLORER, "NoControlPanel", "Settings and Control Panel are turned off"),
            (Hive::User, POLICIES_EXPLORER, "NoFolderOptions", "Folder options are turned off"),
        ] {
            if self.roots.open(hive, key).is_some_and(|k| flag_is_set(&k, value)) {
                self.add(C, y, RegTarget::value(hive, key, value), what.into(), format!("{value} is on"),
                    "Malware turns this off to make removal harder. Keep it if your school or workplace manages this PC.");
            }
        }

        // Microsoft Defender switched off by policy.
        let realtime = format!(r"{POLICIES_DEFENDER}\Real-Time Protection");
        for (key, value) in [
            (POLICIES_DEFENDER, "DisableAntiSpyware"),
            (POLICIES_DEFENDER, "DisableAntiVirus"),
            (realtime.as_str(), "DisableRealtimeMonitoring"),
            (realtime.as_str(), "DisableBehaviorMonitoring"),
            (realtime.as_str(), "DisableOnAccessProtection"),
        ] {
            if self.roots.open(Hive::Machine, key).is_some_and(|k| flag_is_set(&k, value)) {
                self.add(C, y, RegTarget::value(Hive::Machine, key, value), "Microsoft Defender protection is turned off".into(), format!("{value} is on"),
                    "A policy switches off part of Microsoft Defender. Keep it if your school or workplace manages this PC.");
            }
        }

        // Programs started instead of, or together with, the desktop.
        if let Some(shell) = self.roots.open(Hive::User, WINLOGON).and_then(|k| text_value(&k, "Shell")) {
            if !shell.eq_ignore_ascii_case("explorer.exe") {
                self.add(C, y, RegTarget::value(Hive::User, WINLOGON, "Shell"), "The Windows desktop is replaced for your account".into(), shell,
                    "Another program starts instead of the desktop. Removing it brings the normal desktop back at the next sign-in.");
            }
        }
        for value in ["Load", "Run"] {
            if let Some(cmd) = self.roots.open(Hive::User, NT_WINDOWS).and_then(|k| text_value(&k, value)) {
                self.add(C, y, RegTarget::value(Hive::User, NT_WINDOWS, value), "Hidden startup command".into(), cmd,
                    "Starts at sign-in from a location that Task Manager does not show. Current programs do not use it.");
            }
        }
        // Wrong values here stop Windows from signing in, so these are only reported.
        if let Some(k) = self.roots.open(Hive::Machine, WINLOGON) {
            if let Some(shell) = text_value(&k, "Shell").filter(|s| !s.eq_ignore_ascii_case("explorer.exe")) {
                self.add(C, Safety::Red, RegTarget::value(Hive::Machine, WINLOGON, "Shell"), "The Windows desktop program was changed".into(), shell,
                    "Not removed automatically because a mistake here prevents sign-in. Run a full scan with Windows Security.");
            }
            if let Some(init) = text_value(&k, "Userinit").filter(|s| !is_default_userinit(s)) {
                self.add(C, Safety::Red, RegTarget::value(Hive::Machine, WINLOGON, "Userinit"), "The Windows sign-in program was changed".into(), init,
                    "Not removed automatically because a mistake here prevents sign-in. Run a full scan with Windows Security.");
            }
        }

        // Per-user overrides of how programs open.
        for class in HIJACKABLE_CLASSES {
            let key = format!(r"{CLASSES}\{class}\shell\open\command");
            let Some(k) = self.roots.open(Hive::User, &key) else { continue };
            let cmd = text_value(&k, "");
            if cmd.is_none() && k.get_raw_value("DelegateExecute").is_err() {
                continue;
            }
            self.add(C, y, RegTarget::key(Hive::User, key.clone()), format!("\"{class}\" is overridden for your account"), cmd.unwrap_or_default(),
                "Changes what runs when a program or Windows tool opens. Removing it brings back the Windows default.");
        }
        let dot_exe = format!(r"{CLASSES}\.exe");
        if let Some(kind) = self.roots.open(Hive::User, &dot_exe).and_then(|k| text_value(&k, "")) {
            if !kind.eq_ignore_ascii_case("exefile") {
                self.add(C, y, RegTarget::value(Hive::User, dot_exe, ""), "The .exe file type is overridden for your account".into(), kind,
                    "Programs no longer open the normal way. Removing it brings back the Windows default.");
            }
        }

        // Startup commands that look like malware.
        for (hive, key) in startup_keys() {
            let Some(k) = self.roots.open(hive, key) else { continue };
            for (name, v) in k.enum_values().flatten() {
                let Some(cmd) = text(&v) else { continue };
                if let Some(why) = suspicious_command(&cmd) {
                    self.add(C, y, RegTarget::value(hive, key, name.clone()), format!("Suspicious startup command: {name}"), cmd, why);
                }
            }
        }
    }

    fn startup(&mut self) {
        for (hive, key) in startup_keys() {
            let Some(k) = self.roots.open(hive, key) else { continue };
            for (name, v) in k.enum_values().flatten() {
                let Some(cmd) = text(&v) else { continue };
                let (found, path) = command_presence(&cmd);
                if name.is_empty() || found != Presence::Missing || self.guarded(&name, &path) {
                    continue;
                }
                self.add(RegCategory::StartupLeftover, Safety::Green, RegTarget::value(hive, key, name.clone()), name, cmd, "The program no longer exists");
            }
        }
    }

    fn app_paths(&mut self) {
        for hive in [Hive::User, Hive::Machine] {
            let Some(k) = self.roots.open(hive, APP_PATHS) else { continue };
            for name in k.enum_keys().flatten() {
                let Some(path) = k.open_subkey(&name).ok().and_then(|s| text_value(&s, "")) else { continue };
                if presence(&path) != Presence::Missing || self.guarded(&name, &path) {
                    continue;
                }
                self.add(RegCategory::AppPath, Safety::Green, RegTarget::key(hive, format!(r"{APP_PATHS}\{name}")), name, path, "The program no longer exists");
            }
        }
    }

    fn open_with(&mut self) {
        for hive in [Hive::User, Hive::Machine] {
            let Some(k) = self.roots.open(hive, OPEN_WITH) else { continue };
            for name in k.enum_keys().flatten() {
                let Some(shell) = k.open_subkey(format!(r"{name}\shell")).ok() else { continue };
                let commands: Vec<String> = shell
                    .enum_keys()
                    .flatten()
                    .filter_map(|verb| shell.open_subkey(format!(r"{verb}\command")).ok())
                    .filter_map(|c| text_value(&c, ""))
                    .collect();
                // Every verb has to point to a missing program.
                let Some(first) = commands.first() else { continue };
                if commands.iter().any(|c| command_presence(c).0 != Presence::Missing) {
                    continue;
                }
                let path = command_presence(first).1;
                if self.guarded(&name, &path) {
                    continue;
                }
                self.add(RegCategory::OpenWith, Safety::Green, RegTarget::key(hive, format!(r"{OPEN_WITH}\{name}")), name, path, "The program no longer exists");
            }
        }
    }

    fn uninstall(&mut self) {
        for (hive, base) in [(Hive::User, UNINSTALL), (Hive::Machine, UNINSTALL), (Hive::Machine, UNINSTALL_32)] {
            let Some(k) = self.roots.open(hive, base) else { continue };
            for id in k.enum_keys().flatten() {
                let Ok(app) = k.open_subkey(&id) else { continue };
                let Some(name) = text_value(&app, "DisplayName") else { continue };
                // Windows Installer products, updates and components are managed by Windows.
                if flag_is_set(&app, "WindowsInstaller") || flag_is_set(&app, "SystemComponent") || text_value(&app, "ParentKeyName").is_some() {
                    continue;
                }
                let Some(cmd) = text_value(&app, "UninstallString") else { continue };
                let (found, path) = command_presence(&cmd);
                if found != Presence::Missing {
                    continue;
                }
                let folder = text_value(&app, "InstallLocation");
                if folder.as_deref().is_some_and(|f| presence(f) != Presence::Missing) {
                    continue;
                }
                let publisher = text_value(&app, "Publisher").unwrap_or_default();
                if protected_name(&publisher) || self.guarded(&name, &path) || folder.as_deref().is_some_and(|f| protected_path(self.safety, f)) {
                    continue;
                }
                self.add(RegCategory::UninstallLeftover, Safety::Yellow, RegTarget::key(hive, format!(r"{base}\{id}")), name, cmd,
                    "The uninstaller no longer exists. Removing this takes the program off the Installed apps list.");
            }
        }
    }

    fn values_named_by_path(&mut self, category: RegCategory, hive: Hive, base: &str, safety: Safety, reason: &str) {
        let Some(k) = self.roots.open(hive, base) else { return };
        let windows = paths::normalize(&paths::KnownDirs::detect().windows);
        for (name, v) in k.enum_values().flatten() {
            let path = if category == RegCategory::MuiCache {
                match name.strip_suffix(".FriendlyAppName").or_else(|| name.strip_suffix(".ApplicationCompany")) {
                    Some(p) => p.to_string(),
                    None => continue,
                }
            } else {
                name.clone()
            };
            // Windows ships with counters for files it never installs; those are its own.
            if category == RegCategory::SharedDll && paths::is_within(&paths::normalize_str(&path), &windows) {
                continue;
            }
            if presence(&path) != Presence::Missing || self.guarded("", &path) {
                continue;
            }
            let title = Path::new(&path).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| path.clone());
            let data = if category == RegCategory::MuiCache { text(&v).unwrap_or_default() } else { path };
            self.add(category, safety, RegTarget::value(hive, base, name), title, data, reason);
        }
    }

    fn empty_keys(&mut self) {
        for (hive, base) in [(Hive::User, "Software"), (Hive::Machine, "Software"), (Hive::Machine, r"Software\WOW6432Node")] {
            let Some(root) = self.roots.open(hive, base) else { continue };
            for vendor in root.enum_keys().flatten() {
                if is_reserved_software_key(&vendor) {
                    continue;
                }
                let Ok(vk) = root.open_subkey(&vendor) else { continue };
                let path = format!(r"{base}\{vendor}");
                let empty: Vec<(RegKey, String, bool)> = if is_empty_tree(&vk, 0) {
                    vec![(vk, path, true)]
                } else {
                    // One level deeper: "Vendor\App" left over next to apps still in use.
                    vk.enum_keys()
                        .flatten()
                        .filter_map(|app| vk.open_subkey(&app).ok().map(|k| (k, format!(r"{path}\{app}"), false)))
                        .filter(|(k, _, _)| is_empty_tree(k, 1))
                        .collect()
                };
                for (key, path, whole_vendor) in empty {
                    let rel = path[base.len() + 1..].to_string();
                    if self.guarded(&rel, "") {
                        continue;
                    }
                    let age = age_days(&key);
                    let safe = hive == Hive::User && whole_vendor && age.is_some_and(|d| d >= EMPTY_KEY_MIN_AGE_DAYS);
                    let reason = match age {
                        Some(d) if safe => format!("No values inside, unchanged for {d} days"),
                        Some(d) if d < EMPTY_KEY_MIN_AGE_DAYS => "No values inside, but it was changed recently and may still be in use".into(),
                        _ if !whole_vendor => "No values inside, but other keys of the same program are in use".into(),
                        _ => "No values inside. It is shared by all users of this PC".into(),
                    };
                    self.add(RegCategory::EmptyKey, if safe { Safety::Green } else { Safety::Yellow }, RegTarget::key(hive, path), rel, String::new(), reason);
                }
            }
        }
    }
}

fn startup_keys() -> [(Hive, &'static str); 5] {
    [(Hive::User, RUN), (Hive::User, RUN_ONCE), (Hive::Machine, RUN), (Hive::Machine, RUN_ONCE), (Hive::Machine, RUN_32)]
}

fn is_default_userinit(s: &str) -> bool {
    let v = expand_env(s.trim().trim_end_matches(',').trim()).to_lowercase();
    v == "userinit.exe" || (v.ends_with(r"\windows\system32\userinit.exe") && !v.contains(','))
}

/// Reason a startup command looks malicious, or `None`.
fn suspicious_command(cmd: &str) -> Option<&'static str> {
    let c = expand_env(cmd).to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| c.contains(w));
    // PowerShell accepts any prefix of the switch; `-Encoding` is something else.
    let encoded = c.split_whitespace().any(|t| {
        let t = t.trim_start_matches(['-', '/']);
        t == "e" || t == "ec" || (t.len() >= 2 && "encodedcommand".starts_with(t))
    });
    if has(&["powershell", "pwsh"]) && encoded {
        return Some("Runs a hidden, encoded script at sign-in. Legitimate programs rarely do this.");
    }
    if has(&["mshta"]) && has(&["http:", "https:", "javascript:", "vbscript:"]) {
        return Some("Runs a script from the internet or from the command line at sign-in.");
    }
    if (has(&["regsvr32"]) && has(&["http:", "https:", "scrobj"])) || (has(&["rundll32"]) && has(&["javascript:"])) {
        return Some("Uses a Windows tool to run a script at sign-in, a known way to hide malware.");
    }
    if has(&["wscript", "cscript"]) && has(&[r"\temp\", r"\users\public\"]) {
        return Some("Runs a script from a temporary or shared folder at sign-in.");
    }
    if has(&[r"\$recycle.bin\"]) {
        return Some("Starts a program from the Recycle Bin folder.");
    }
    None
}

/// No value anywhere in the tree. Unreadable or very deep trees are not empty.
fn is_empty_tree(k: &RegKey, depth: usize) -> bool {
    if depth > 8 || k.enum_values().next().is_some() {
        return false;
    }
    k.enum_keys().all(|s| s.ok().and_then(|n| k.open_subkey(n).ok()).is_some_and(|c| is_empty_tree(&c, depth + 1)))
}

fn age_days(k: &RegKey) -> Option<i64> {
    let t = k.query_info().ok()?.get_last_write_time_chrono();
    Some((chrono::Utc::now().naive_utc() - t).num_days())
}

/// Read-only scan.
pub fn scan(scan_id: u64, roots: &Roots, safety: &SafetyManager, elevated: bool) -> RegScan {
    let t0 = Instant::now();
    let mut s = Scanner { roots, safety, elevated, seen: HashSet::new(), found: Vec::new(), protected: 0 };
    s.harmful();
    s.empty_keys();
    s.startup();
    s.app_paths();
    s.open_with();
    s.uninstall();
    for base in [SHARED_DLLS, SHARED_DLLS_32] {
        s.values_named_by_path(RegCategory::SharedDll, Hive::Machine, base, Safety::Yellow, "The shared file no longer exists");
    }
    s.values_named_by_path(RegCategory::MuiCache, Hive::User, MUI_CACHE, Safety::Green, "The program no longer exists; Windows rebuilds this cache");
    s.values_named_by_path(RegCategory::CompatStore, Hive::User, COMPAT_STORE, Safety::Green, "The program no longer exists");

    let mut found = s.found;
    let groups = RegCategory::ALL
        .iter()
        .map(|&c| {
            let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut found).into_iter().partition(|f| f.category == c);
            found = rest;
            RegGroup { category: c, label: c.label().into(), description: c.description().into(), findings: mine }
        })
        .collect();
    let mut out = RegScan {
        scan_id,
        finished_at: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        duration_ms: t0.elapsed().as_millis() as u64,
        groups,
        total: 0,
        safe: 0,
        optional: 0,
        harmful: 0,
        protected_skipped: s.protected,
        elevated,
    };
    out.recount();
    out
}

// ---------------------------------------------------------------------------
// Clean

/// Remove the selected findings after re-validating and backing them up.
pub fn clean(scan_result: &RegScan, req: &RegCleanRequest, roots: &Roots, safety: &SafetyManager, elevated: bool, backup_dir: &Path) -> AppResult<RegCleanReport> {
    if req.scan_id != scan_result.scan_id {
        return Err(AppError::msg("The scan is out of date. Scan again before cleaning."));
    }
    let wanted: HashSet<u32> = req.ids.iter().copied().collect();
    let mut report = RegCleanReport { requested: wanted.len(), ..Default::default() };
    let fresh = scan(0, roots, safety, elevated);

    let mut ready: Vec<(&RegFinding, SavedItem)> = Vec::new();
    for f in scan_result.findings().filter(|f| wanted.contains(&f.id)) {
        let checked = (|| {
            if f.safety == Safety::Red {
                return Err("Shown for information only, never removed".to_string());
            }
            if f.safety == Safety::Yellow && !req.approve_yellow {
                return Err("Optional item was not approved".into());
            }
            if f.requires_admin {
                return Err("Requires administrator".into());
            }
            let again = fresh.findings().any(|n| {
                n.category == f.category && n.target == f.target && n.fingerprint == f.fingerprint && n.safety == f.safety
            });
            if !again {
                return Err("Changed since the scan, or no longer unused".into());
            }
            let keys = snapshot(roots, &f.target)?;
            if fingerprint(&keys) != f.fingerprint {
                return Err("Changed since the scan".into());
            }
            Ok(SavedItem { category: f.category, title: f.title.clone(), target: f.target.clone(), keys })
        })();
        match checked {
            Ok(item) => ready.push((f, item)),
            Err(reason) => report.skipped.push(RegSkipped { location: f.location.clone(), reason }),
        }
    }
    if ready.is_empty() {
        return Ok(report);
    }

    let backup = Backup {
        version: 1,
        id: chrono::Local::now().format("%Y%m%d-%H%M%S-%3f").to_string(),
        created_at: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        restored_at: None,
        items: ready.iter().map(|(_, i)| i.clone()).collect(),
    };
    write_backup(backup_dir, &backup).map_err(|e| AppError::msg(format!("Nothing was removed because the backup could not be saved: {e}")))?;

    for (f, _) in ready {
        match roots.remove(&f.target) {
            Ok(()) => {
                report.removed += 1;
                report.removed_ids.push(f.id);
            }
            Err(e) => {
                report.failed += 1;
                report.skipped.push(RegSkipped { location: f.location.clone(), reason: format!("Failed: {e}") });
            }
        }
    }
    // Kept even when a removal failed: a key can be removed partially first.
    report.backup_id = Some(backup.id);
    Ok(report)
}

// ---------------------------------------------------------------------------
// Backup and restore

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct SavedItem {
    category: RegCategory,
    title: String,
    target: RegTarget,
    keys: Vec<SavedKey>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct Backup {
    version: u32,
    id: String,
    created_at: String,
    restored_at: Option<String>,
    items: Vec<SavedItem>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub id: String,
    pub created_at: String,
    pub restored_at: Option<String>,
    pub count: usize,
    pub titles: Vec<String>,
    pub reg_file: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub restored: usize,
    /// Already present (for example recreated by the program); left untouched.
    pub kept: usize,
    pub failed: Vec<RegSkipped>,
}

/// Standard `.reg` text, so a backup can be restored without this app.
fn reg_file_text(items: &[SavedItem]) -> String {
    let esc = |s: &str| s.replace('\\', r"\\").replace('"', "\\\"");
    let mut out = String::from("Windows Registry Editor Version 5.00\r\n");
    for item in items {
        for key in &item.keys {
            out.push_str(&format!("\r\n[{}\\{}]\r\n", item.target.hive.long_name(), key.path));
            for v in &key.values {
                let name = if v.name.is_empty() { "@".to_string() } else { format!("\"{}\"", esc(&v.name)) };
                let bytes: Vec<String> = v.hex.as_bytes().chunks(2).map(|c| String::from_utf8_lossy(c).to_string()).collect();
                let kind = if v.kind == 3 { "hex:".to_string() } else { format!("hex({:x}):", v.kind) };
                out.push_str(&format!("{name}={kind}{}\r\n", bytes.join(",")));
            }
        }
    }
    out
}

fn write_backup(dir: &Path, b: &Backup) -> AppResult<()> {
    std::fs::create_dir_all(dir)?;
    // regedit expects UTF-16 with a byte-order mark.
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(reg_file_text(&b.items).encode_utf16().flat_map(u16::to_le_bytes));
    let mut f = std::fs::File::create(dir.join(format!("{}.reg", b.id)))?;
    f.write_all(&bytes)?;
    f.sync_all()?;
    let json = dir.join(format!("{}.json", b.id));
    write_json_atomic(&json, b)?;
    // Read it back: a backup that cannot be parsed is no backup.
    let check: Backup = serde_json::from_str(&std::fs::read_to_string(&json)?)?;
    if check.items.len() != b.items.len() {
        return Err(AppError::msg("backup verification failed"));
    }
    Ok(())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 40 && id.chars().all(|c| c.is_ascii_digit() || c == '-')
}

fn read_backup(dir: &Path, id: &str) -> AppResult<Backup> {
    if !valid_id(id) {
        return Err(AppError::msg("Invalid backup"));
    }
    let text = std::fs::read_to_string(dir.join(format!("{id}.json"))).map_err(|_| AppError::msg("Backup not found"))?;
    Ok(serde_json::from_str(&text)?)
}

/// Newest first.
pub fn list_backups(dir: &Path) -> Vec<BackupInfo> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<BackupInfo> = rd
        .flatten()
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".json")).map(str::to_string))
        .filter_map(|id| read_backup(dir, &id).ok().filter(|b| b.id == id))
        .map(|b| BackupInfo {
            reg_file: paths::redact(&dir.join(format!("{}.reg", b.id)).to_string_lossy()),
            count: b.items.len(),
            titles: b.items.iter().map(|i| format!("{} · {}", i.category.label(), i.title)).collect(),
            id: b.id,
            created_at: b.created_at,
            restored_at: b.restored_at,
        })
        .collect();
    v.sort_by(|a, b| b.id.cmp(&a.id));
    v
}

/// Put everything from a backup back. Existing values are never overwritten,
/// and only locations the cleaner itself works in are written to.
pub fn restore(dir: &Path, id: &str, roots: &Roots) -> AppResult<RestoreReport> {
    let mut backup = read_backup(dir, id)?;
    let mut report = RestoreReport::default();
    for item in &backup.items {
        match restore_item(roots, item) {
            Ok(true) => report.restored += 1,
            Ok(false) => report.kept += 1,
            Err(reason) => report.failed.push(RegSkipped { location: item.target.display(), reason }),
        }
    }
    if report.failed.is_empty() {
        backup.restored_at = Some(chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false));
        write_json_atomic(&dir.join(format!("{id}.json")), &backup)?;
    }
    Ok(report)
}

fn restore_item(roots: &Roots, item: &SavedItem) -> Result<bool, String> {
    let base = item.target.key.to_lowercase();
    if !in_scope(item.category, &item.target) || item.keys.iter().any(|k| !paths::is_within(&k.path.to_lowercase(), &base)) {
        return Err("Outside the locations this app cleans".into());
    }
    let mut changed = false;
    for key in &item.keys {
        if roots.open(item.target.hive, &key.path).is_none() {
            changed = true;
        }
        let k = roots.create(item.target.hive, &key.path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::PermissionDenied { "Requires administrator".to_string() } else { e.to_string() }
        })?;
        for v in &key.values {
            if k.get_raw_value(&v.name).is_ok() {
                continue;
            }
            let bytes = from_hex(&v.hex).ok_or("The backup is damaged")?;
            let vtype = type_from_code(v.kind).ok_or("The backup is damaged")?;
            k.set_raw_value(&v.name, &RegValue { bytes, vtype }).map_err(|e| e.to_string())?;
            changed = true;
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absence_needs_proof() {
        let dir = tempfile::tempdir().unwrap();
        let here = dir.path().join("tool.exe");
        std::fs::write(&here, b"x").unwrap();
        assert_eq!(presence(&here.to_string_lossy()), Presence::Exists);
        assert_eq!(presence(&dir.path().join("gone.exe").to_string_lossy()), Presence::Missing);
        for unknown in [r"\\server\share\a.exe", "tool.exe", r"%NOT_A_VAR%\a.exe", "", r"C:\x*.exe", "shell:startup"] {
            assert_eq!(presence(unknown), Presence::Unknown, "{unknown}");
        }
        // A drive letter that is not connected proves nothing.
        if let Some(free) = (b'D'..=b'Z').map(|c| format!("{}:", c as char)).find(|d| !Path::new(&format!("{d}\\")).exists()) {
            assert_eq!(presence(&format!(r"{free}\Games\a.exe")), Presence::Unknown);
        }
    }

    #[test]
    fn unquoted_commands_with_spaces() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("My App.exe files");
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("run me.exe");
        std::fs::write(&exe, b"x").unwrap();
        let e = exe.to_string_lossy();
        assert_eq!(command_presence(&format!("{e} --tray")).0, Presence::Exists);
        assert_eq!(command_presence(&format!("\"{e}\" --tray")).0, Presence::Exists);
        std::fs::remove_file(&exe).unwrap();
        assert_eq!(command_presence(&format!("\"{e}\" --tray")).0, Presence::Missing);
        assert_eq!(command_presence(r#"C:\Program Files\Some Folder\thing --x"#).0, Presence::Unknown, "no known extension");
        assert_eq!(command_presence("MsiExec.exe /X{00000000-0000-0000-0000-000000000000}").0, Presence::Unknown);
    }

    #[test]
    fn scope_is_enforced() {
        let t = |k: &str| RegTarget::key(Hive::User, k);
        assert!(in_scope(RegCategory::EmptyKey, &t(r"Software\OldVendor")));
        assert!(in_scope(RegCategory::EmptyKey, &t(r"Software\WOW6432Node\OldVendor\App")));
        for bad in ["Software", r"Software\Microsoft", r"Software\Microsoft\Windows", r"Software\Classes\x", r"Software\WOW6432Node", r"Software\WOW6432Node\Microsoft\x", r"System\CurrentControlSet"] {
            assert!(!in_scope(RegCategory::EmptyKey, &t(bad)), "{bad}");
        }
        assert!(in_scope(RegCategory::AppPath, &t(&format!(r"{APP_PATHS}\a.exe"))));
        assert!(!in_scope(RegCategory::AppPath, &t(APP_PATHS)), "a base key itself is never removable");
        assert!(!in_scope(RegCategory::AppPath, &t(&format!("{APP_PATHS}X\\a.exe"))));
    }

    #[test]
    fn userinit_default_is_recognized() {
        assert!(is_default_userinit(r"C:\Windows\system32\userinit.exe,"));
        assert!(is_default_userinit("userinit.exe"));
        assert!(!is_default_userinit(r"C:\Windows\system32\userinit.exe,C:\x\evil.exe"));
        assert!(!is_default_userinit(r"C:\x\evil.exe"));
    }

    #[test]
    fn ordinary_startup_commands_are_not_suspicious() {
        for ok in [
            r#""C:\Users\u\AppData\Local\Discord\Update.exe" --processStart Discord.exe"#,
            r"%windir%\system32\SecurityHealthSystray.exe",
            r#"powershell.exe -File "C:\Scripts\mount.ps1""#,
            r"C:\Windows\System32\rundll32.exe shell32.dll,Control_RunDLL",
        ] {
            assert!(suspicious_command(ok).is_none(), "{ok}");
        }
        assert!(suspicious_command("mshta https://example.test/a.hta").is_some());
        assert!(suspicious_command("powershell -w hidden -enc AAAA").is_some());
        assert!(suspicious_command("powershell -File C:\\x.ps1 -Encoding utf8").is_none());
    }

    #[test]
    fn hex_roundtrip_and_ids() {
        assert_eq!(from_hex(&to_hex(&[0, 255, 16])).unwrap(), vec![0, 255, 16]);
        assert!(from_hex("abc").is_none());
        assert!(valid_id("20261213-101500-123"));
        assert!(!valid_id(r"..\settings"));
    }
}
