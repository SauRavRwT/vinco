//! Central safety layer.
//!
//! Every destructive operation (file deletion, process shutdown) must pass
//! through [`SafetyManager`]. The manager holds:
//!
//! * the **protected directory registry** — hard rules (games, launchers, user
//!   data, security software, system-critical folders, user exclusions) and soft
//!   rules (broad roots such as `C:\Windows` or `AppData`) that can only be
//!   overridden by the explicit, built-in junk locations;
//! * the **protected process registry** — games, launchers, anti-cheat, security
//!   software, drivers, Windows components and user exclusions;
//! * the **protected service registry** — gaming, anti-cheat and security
//!   services (the application never stops services at all; the registry is
//!   used for classification and display).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::known_lists as kl;
use crate::paths::{self, is_within, normalize, KnownDirs};

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ProtectionKind {
    System,
    UserData,
    Game,
    GameData,
    Launcher,
    Security,
    Driver,
    UserExcluded,
    ApplicationData,
}

impl ProtectionKind {
    /// Soft rules cover broad roots and may be overridden by explicit junk
    /// locations (e.g. `C:\Windows\Temp` inside `C:\Windows`). Hard rules can
    /// never be overridden.
    pub fn is_soft(self) -> bool {
        matches!(self, ProtectionKind::System | ProtectionKind::ApplicationData)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtectedPath {
    pub path: String,
    #[serde(skip)]
    pub norm: String,
    pub kind: ProtectionKind,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDirRule {
    pub game_id: String,
    pub game_name: String,
    pub dir: String,
    pub protected: bool,
}

/// Everything the safety manager needs to know. Built from the live system by
/// [`SafetyConfig::for_system`] and constructed by hand in tests.
#[derive(Clone, Debug, Default)]
pub struct SafetyConfig {
    pub protected_paths: Vec<(PathBuf, ProtectionKind, String)>,
    /// Explicit junk locations allowed inside soft-protected roots.
    pub soft_overrides: Vec<PathBuf>,
    pub game_dirs: Vec<GameDirRule>,
    pub launcher_dirs: Vec<PathBuf>,
    pub excluded_process_names: Vec<String>,
    pub self_pid: u32,
}

impl SafetyConfig {
    /// Built-in rules for the current machine. Game and launcher information
    /// is added by the caller from the game database.
    pub fn for_system(k: &KnownDirs) -> Self {
        use ProtectionKind::*;
        let mut p: Vec<(PathBuf, ProtectionKind, String)> = Vec::new();
        let mut add = |path: PathBuf, kind: ProtectionKind, reason: &str| p.push((path, kind, reason.to_string()));

        // --- Windows (soft root + hard critical sub-folders) ---
        add(k.windows.clone(), System, "Windows installation folder");
        for sub in [
            "System32", "SysWOW64", "WinSxS", "Boot", "Fonts", "servicing", "SoftwareDistribution",
            "Installer", "assembly", "Microsoft.NET", "INF", "SystemApps", "SystemResources",
            "ImmersiveControlPanel", "Prefetch", "ServiceProfiles", "security", "CSC",
        ] {
            add(k.windows.join(sub), System, "Windows system-critical folder");
        }
        add(k.windows.join(r"System32\drivers"), Driver, "Windows driver files");
        add(k.windows.join(r"System32\DriverStore"), Driver, "Windows driver store");
        add(k.windows.join(r"System32\config"), System, "Windows registry hives");
        // Hard markers for the most critical folders (soft above only covers the root).
        for sub in ["System32", "SysWOW64", "WinSxS", "servicing", "SoftwareDistribution", "Boot"] {
            add(k.windows.join(sub), Security, "Windows system-critical folder (never modified)");
        }

        // --- Program files / ProgramData (soft) ---
        add(k.program_files.clone(), System, "Installed programs");
        add(k.program_files_x86.clone(), System, "Installed programs");
        add(k.program_data.clone(), ApplicationData, "Shared application data");
        add(k.program_files.join("WindowsApps"), Game, "Microsoft Store / Xbox app packages");
        add(k.program_files.join("ModifiableWindowsApps"), Game, "Microsoft Store / Xbox games");

        // --- Security software ---
        for root in [&k.program_files, &k.program_files_x86, &k.program_data] {
            for vendor in [
                "Windows Defender", "Windows Defender Advanced Threat Protection", "Microsoft Defender",
                "Kaspersky Lab", "AVAST Software", "AVG", "Norton", "NortonLifeLock", "McAfee",
                "Bitdefender", "ESET", "Malwarebytes", "Sophos", "CrowdStrike", "SentinelOne",
                "Trend Micro", "Webroot", "F-Secure", "Panda Security", "Avira",
            ] {
                add(root.join(vendor), Security, "Security software");
            }
        }
        add(k.program_data.join(r"Microsoft\Windows Defender"), Security, "Microsoft Defender data");
        add(k.program_data.join(r"Microsoft\Windows Security Health"), Security, "Windows Security data");

        // --- User data (hard) ---
        add(k.user_profile.clone(), ApplicationData, "User profile");
        for (dir, why) in [
            (&k.documents, "Documents"),
            (&k.desktop, "Desktop"),
            (&k.downloads, "Downloads"),
            (&k.pictures, "Pictures"),
            (&k.videos, "Videos"),
            (&k.music, "Music"),
            (&k.public, "Public user folders"),
        ] {
            if let Some(d) = dir {
                add(d.clone(), UserData, why);
            }
        }
        for sub in [
            "Documents", "Desktop", "Downloads", "Pictures", "Videos", "Music", "OneDrive", "Favorites",
            "Contacts", "Links", "Searches", "3D Objects", "Saved Games", ".ssh", ".gnupg",
        ] {
            add(k.user_profile.join(sub), UserData, "Personal files");
        }
        add(k.user_profile.join("Saved Games"), GameData, "Game save files");
        add(k.local_low.clone(), GameData, "Game saves and settings (AppData\\LocalLow)");

        // --- Application data (soft roots) ---
        add(k.local_app_data.clone(), ApplicationData, "Application data and settings");
        add(k.roaming_app_data.clone(), ApplicationData, "Application data and settings");
        add(k.local_app_data.join(r"Microsoft\Credentials"), Security, "Windows credentials");
        add(k.roaming_app_data.join(r"Microsoft\Credentials"), Security, "Windows credentials");
        add(k.roaming_app_data.join(r"Microsoft\Protect"), Security, "Windows data-protection keys");
        add(k.local_app_data.join(r"Microsoft\Windows\WebCache"), Security, "Browser history and cookies database");
        add(k.local_app_data.join(r"Microsoft\Windows\INetCookies"), Security, "Browser cookies");

        // --- GPU shader caches (used by games; never cleaned) ---
        for sub in [
            "D3DSCache", r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"NVIDIA Corporation\NV_Cache",
            r"AMD\DxCache", r"AMD\DxcCache", r"AMD\GLCache", r"AMD\VkCache", r"Intel\ShaderCache",
        ] {
            add(k.local_app_data.join(sub), GameData, "GPU shader cache used by games");
        }
        add(k.local_low.join(r"NVIDIA\PerDriverVersion"), GameData, "GPU shader cache used by games");

        // --- Launcher data that might sit outside a game folder ---
        for (root, sub) in [
            (&k.program_data, "Epic"),
            (&k.program_data, "Battle.net"),
            (&k.program_data, "Blizzard Entertainment"),
            (&k.program_data, "Riot Games"),
            (&k.program_data, "EA Desktop"),
            (&k.program_data, "Electronic Arts"),
            (&k.program_data, "Origin"),
            (&k.program_data, "GOG.com"),
            (&k.program_data, "Ubisoft"),
            (&k.program_data, "Rockstar Games"),
            (&k.local_app_data, "EpicGamesLauncher"),
            (&k.local_app_data, "Riot Games"),
            (&k.local_app_data, "Battle.net"),
            (&k.local_app_data, "Blizzard Entertainment"),
            (&k.local_app_data, "Electronic Arts"),
            (&k.local_app_data, "EADesktop"),
            (&k.local_app_data, "Ubisoft Game Launcher"),
            (&k.local_app_data, "GOG.com"),
            (&k.local_app_data, "Rockstar Games"),
            (&k.local_app_data, "Steam"),
            (&k.roaming_app_data, "Battle.net"),
            (&k.roaming_app_data, "Origin"),
            (&k.roaming_app_data, "EA"),
            (&k.roaming_app_data, "Ubisoft"),
            (&k.roaming_app_data, "Riot Games"),
        ] {
            add(root.join(sub), Launcher, "Game launcher data");
        }
        add(k.local_app_data.join("Packages"), ApplicationData, "Microsoft Store app data");

        let mut soft_overrides = vec![
            k.temp.clone(),
            k.windows.join("Temp"),
            k.windows.join("Minidump"),
            k.windows.join("MEMORY.DMP"),
            k.windows.join(r"Logs\CBS"),
            k.windows.join(r"Logs\DISM"),
            k.local_app_data.join("Temp"),
            k.local_app_data.join("CrashDumps"),
            k.local_app_data.join(r"Microsoft\Windows\WER"),
            k.local_app_data.join(r"Microsoft\Windows\Explorer"),
            k.local_app_data.join(r"Microsoft\Windows\INetCache"),
            k.program_data.join(r"Microsoft\Windows\WER"),
        ];
        // Only the exact cache folders of browsers and the TempState folders of
        // Store apps are opened up — never whole browser profiles or app data.
        soft_overrides.extend(crate::junk_scanner::browser_cache_dirs(k).into_iter().map(|(_, p)| p));
        soft_overrides.extend(crate::junk_scanner::uwp_temp_dirs(k));

        SafetyConfig {
            protected_paths: p,
            soft_overrides,
            game_dirs: Vec::new(),
            launcher_dirs: Vec::new(),
            excluded_process_names: Vec::new(),
            self_pid: std::process::id(),
        }
    }
}

/// Facts about a process used for protection decisions.
#[derive(Clone, Debug, Default)]
pub struct ProcessFacts {
    pub pid: u32,
    pub name: String,
    pub exe_path: Option<String>,
    pub session_id: Option<u32>,
    pub has_window: bool,
    pub hosted_services: Vec<String>,
}

pub struct SafetyManager {
    paths: Vec<ProtectedPath>,
    overrides: Vec<String>,
    games: Vec<(String, GameDirRule)>,
    launcher_dirs: Vec<String>,
    excluded_procs: HashSet<String>,
    self_pid: u32,
}

impl SafetyManager {
    pub fn new(cfg: SafetyConfig) -> Self {
        let mut paths: Vec<ProtectedPath> = cfg
            .protected_paths
            .iter()
            .map(|(p, kind, reason)| ProtectedPath {
                path: p.to_string_lossy().to_string(),
                norm: normalize(p),
                kind: *kind,
                reason: reason.clone(),
            })
            .filter(|p| !p.norm.is_empty())
            .collect();
        for g in &cfg.game_dirs {
            paths.push(ProtectedPath {
                path: g.dir.clone(),
                norm: paths::normalize_str(&g.dir),
                kind: ProtectionKind::Game,
                reason: format!("Installation folder of {}", g.game_name),
            });
        }
        for l in &cfg.launcher_dirs {
            paths.push(ProtectedPath {
                path: l.to_string_lossy().to_string(),
                norm: normalize(l),
                kind: ProtectionKind::Launcher,
                reason: "Game launcher installation".into(),
            });
        }
        // Most specific rule first gives the most helpful reason text.
        paths.sort_by(|a, b| b.norm.len().cmp(&a.norm.len()));
        SafetyManager {
            paths,
            overrides: cfg.soft_overrides.iter().map(|p| normalize(p)).filter(|s| !s.is_empty()).collect(),
            games: cfg
                .game_dirs
                .iter()
                .map(|g| (paths::normalize_str(&g.dir), g.clone()))
                .filter(|(n, _)| !n.is_empty())
                .collect(),
            launcher_dirs: cfg.launcher_dirs.iter().map(|p| normalize(p)).filter(|s| !s.is_empty()).collect(),
            excluded_procs: cfg.excluded_process_names.iter().map(|s| s.to_lowercase()).collect(),
            self_pid: cfg.self_pid,
        }
    }

    pub fn protected_paths(&self) -> &[ProtectedPath] {
        &self.paths
    }

    fn check_norm(&self, norm: &str) -> Option<ProtectedPath> {
        self.check_norm_in(norm, None)
    }

    /// `root` is treated as one more explicit location that lifts soft rules. It
    /// also lifts the rule for personal folders; only empty folders pass a root.
    fn check_norm_in(&self, norm: &str, root: Option<&str>) -> Option<ProtectedPath> {
        for rule in &self.paths {
            if !is_within(norm, &rule.norm) {
                continue;
            }
            if root.is_some_and(|r| rule.kind == ProtectionKind::UserData && r.len() >= rule.norm.len() && is_within(norm, r)) {
                continue;
            }
            if rule.kind.is_soft() {
                // A soft rule is lifted only by an explicit junk location that
                // is at least as specific as the rule itself.
                let overridden = self
                    .overrides
                    .iter()
                    .map(String::as_str)
                    .chain(root)
                    .any(|o| o.len() >= rule.norm.len() && is_within(norm, o));
                if overridden {
                    continue;
                }
            }
            return Some(rule.clone());
        }
        // Path components that indicate game data anywhere on disk.
        for comp in norm.split('\\') {
            if kl::GAME_DATA_COMPONENTS.contains(&comp) {
                return Some(ProtectedPath {
                    path: norm.to_string(),
                    norm: norm.to_string(),
                    kind: ProtectionKind::GameData,
                    reason: format!("Path contains game-related folder \"{comp}\""),
                });
            }
        }
        None
    }

    /// Returns the protection rule covering `path`, if any. Checks both the
    /// lexical form and (when the path exists) the canonical form, so junctions
    /// and short names cannot be used to escape protection.
    pub fn path_protection(&self, path: &Path) -> Option<ProtectedPath> {
        if let Some(r) = self.check_norm(&normalize(path)) {
            return Some(r);
        }
        if let Some(c) = paths::canonical(path) {
            if let Some(r) = self.check_norm(&normalize(&c)) {
                return Some(r);
            }
        }
        None
    }

    /// Lexical-only check (no file system access). Used while scanning, where
    /// links are never followed; deletion always re-checks canonically.
    pub fn path_protection_lexical(&self, path: &Path) -> Option<ProtectedPath> {
        self.check_norm(&normalize(path))
    }

    pub fn is_path_protected(&self, path: &Path) -> bool {
        self.path_protection(path).is_some()
    }

    /// Detected game whose installation directory contains `path`.
    pub fn game_for_path(&self, path_norm: &str) -> Option<&GameDirRule> {
        self.games
            .iter()
            .filter(|(dir, _)| is_within(path_norm, dir))
            .max_by_key(|(dir, _)| dir.len())
            .map(|(_, g)| g)
    }

    pub fn is_launcher_path(&self, path_norm: &str) -> bool {
        self.launcher_dirs.iter().any(|d| is_within(path_norm, d))
    }

    pub fn is_process_excluded(&self, name: &str) -> bool {
        self.excluded_procs.contains(&name.to_lowercase())
    }

    pub fn self_pid(&self) -> u32 {
        self.self_pid
    }

    /// Sensitive file name / extension check.
    pub fn sensitive_file_reason(file_name: &str) -> Option<String> {
        let lower = file_name.to_lowercase();
        if kl::SENSITIVE_FILE_NAMES.contains(&lower.as_str()) {
            return Some(format!("\"{file_name}\" may contain credentials, settings or game metadata"));
        }
        if let Some(ext) = Path::new(&lower).extension().and_then(|e| e.to_str()) {
            if kl::SENSITIVE_EXTENSIONS.contains(&ext) {
                return Some(format!(".{ext} files may be saves, mods, game assets, drivers or keys"));
            }
        }
        None
    }

    /// Full validation performed immediately before a file is deleted.
    ///
    /// * the file must lie inside `allowed_root`, both lexically and after
    ///   canonicalization (so a junction inside a temp folder cannot redirect a
    ///   deletion into a game folder);
    /// * neither form may be covered by a protection rule;
    /// * the file must be a regular file, not a reparse point or system file;
    /// * the name/extension must not be sensitive.
    pub fn validate_deletion(&self, path: &Path, allowed_root: &Path) -> Result<(), String> {
        let lex = normalize(path);
        let root_lex = normalize(allowed_root);
        if !is_within(&lex, &root_lex) || lex == root_lex {
            return Err("Outside the approved cleanup location".into());
        }
        if let Some(r) = self.check_norm(&lex) {
            return Err(format!("Protected: {}", r.reason));
        }
        let meta = std::fs::symlink_metadata(path).map_err(|e| format!("Cannot read file: {e}"))?;
        if meta.file_type().is_symlink() || is_reparse_point(&meta) {
            return Err("Links and reparse points are never followed or deleted".into());
        }
        if !meta.is_file() {
            return Err("Not a regular file".into());
        }
        if is_system_file(&meta) {
            return Err("Marked as a Windows system file".into());
        }
        let canon = paths::canonical(path).ok_or("Cannot resolve the real file location")?;
        let canon_root = paths::canonical(allowed_root).ok_or("Cannot resolve the cleanup location")?;
        let canon_n = normalize(&canon);
        if !is_within(&canon_n, &normalize(&canon_root)) {
            return Err("Real location is outside the approved cleanup location".into());
        }
        if let Some(r) = self.check_norm(&canon_n) {
            return Err(format!("Protected: {}", r.reason));
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if let Some(why) = Self::sensitive_file_reason(name) {
                return Err(why);
            }
        }
        Ok(())
    }

    /// Reason why the folder `path` below `root` must stay even when it is empty.
    ///
    /// Unlike files, empty folders may be removed directly below `AppData` and in
    /// personal folders, so the rule covering `root` is lifted. Every more specific rule still
    /// applies, also for a protected place *inside* the folder.
    pub fn empty_folder_block(&self, path: &Path, root: &Path) -> Option<String> {
        self.empty_folder_block_norm(&normalize(path), &normalize(root))
    }

    fn empty_folder_block_norm(&self, norm: &str, root: &str) -> Option<String> {
        if root.is_empty() || norm == root || !is_within(norm, root) {
            return Some("Outside the approved cleanup location".into());
        }
        if let Some(r) = self.check_norm_in(norm, Some(root)) {
            return Some(format!("Protected: {}", r.reason));
        }
        if let Some(r) = self.paths.iter().find(|r| is_within(&r.norm, norm)) {
            return Some(format!("Protected: {}", r.reason));
        }
        self.overrides.iter().any(|o| is_within(o, norm)).then(|| "Used by Windows or an app for temporary files".into())
    }

    /// Checks an empty folder right before it is removed, like
    /// [`validate_deletion`](Self::validate_deletion) does for files.
    pub fn validate_empty_folder(&self, path: &Path, root: &Path) -> Result<(), String> {
        if let Some(why) = self.empty_folder_block(path, root) {
            return Err(why);
        }
        let meta = std::fs::symlink_metadata(path).map_err(|_| "No longer exists".to_string())?;
        if !meta.is_dir() || is_reparse_point(&meta) {
            return Err("Not an ordinary folder".into());
        }
        let canon = paths::canonical(path).ok_or("Cannot resolve the real folder location")?;
        let canon_root = paths::canonical(root).ok_or("Cannot resolve the cleanup location")?;
        match self.empty_folder_block_norm(&normalize(&canon), &normalize(&canon_root)) {
            Some(why) => Err(why),
            None => Ok(()),
        }
    }

    /// Final gate before closing a process. Returns the reason the process must
    /// not be closed, or `None` when closing is permitted (with user consent).
    pub fn process_block_reason(&self, f: &ProcessFacts) -> Option<String> {
        let name = f.name.to_lowercase();
        if f.pid == self.self_pid {
            return Some("This is vinco itself".into());
        }
        if f.pid <= 4 || kl::contains(kl::WINDOWS_SYSTEM_PROCESSES, &name) {
            return Some("Critical Windows process".into());
        }
        if kl::contains(kl::SECURITY_PROCESSES, &name) {
            return Some("Security software".into());
        }
        if let Some(exe) = &f.exe_path {
            if kl::contains_keyword(kl::SECURITY_KEYWORDS, exe) {
                return Some("Security software".into());
            }
        }
        if kl::contains(kl::GAMING_SERVICE_PROCESSES, &name) {
            return Some("Anti-cheat or gaming service".into());
        }
        if kl::contains(kl::LAUNCHER_PROCESSES, &name) {
            return Some("Game launcher".into());
        }
        if kl::contains(kl::DRIVER_PROCESSES, &name) {
            return Some("Hardware driver component".into());
        }
        if self.is_process_excluded(&name) {
            return Some("Excluded by you".into());
        }
        if f.session_id == Some(0) {
            return Some("Runs as a Windows service (session 0)".into());
        }
        if !f.hosted_services.is_empty() {
            return Some(format!("Hosts Windows service(s): {}", f.hosted_services.join(", ")));
        }
        let Some(exe) = &f.exe_path else {
            return Some("Process details unavailable; cannot verify it is safe".into());
        };
        let exe_n = paths::normalize_str(exe);
        if let Some(g) = self.game_for_path(&exe_n) {
            if g.protected {
                return Some(format!("Protected game: {}", g.game_name));
            }
        }
        if self.is_launcher_path(&exe_n) {
            return Some("Game launcher component".into());
        }
        if kl::contains_keyword(kl::DRIVER_PATH_KEYWORDS, &exe_n) {
            return Some("Hardware driver component".into());
        }
        // Executables under the Windows folder are part of Windows.
        if self.paths.iter().any(|p| p.kind == ProtectionKind::System && p.reason == "Windows installation folder" && is_within(&exe_n, &p.norm)) {
            return Some("Windows component".into());
        }
        None
    }

    pub fn is_protected_service(name: &str, display_name: &str) -> Option<&'static str> {
        let n = name.to_lowercase();
        if kl::contains(kl::SECURITY_SERVICES, &n) {
            return Some("Security service");
        }
        if kl::contains(kl::GAMING_SERVICES, &n)
            || kl::contains_keyword(kl::GAMING_SERVICE_KEYWORDS, &n)
            || kl::contains_keyword(kl::GAMING_SERVICE_KEYWORDS, display_name)
        {
            return Some("Gaming, launcher or anti-cheat service");
        }
        None
    }
}

pub fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

pub fn is_system_file(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    meta.file_attributes() & FILE_ATTRIBUTE_SYSTEM != 0
}

/// Cloud placeholders (OneDrive "online-only" files) must never be touched:
/// reading them triggers a download and deleting them deletes the cloud copy.
pub fn is_cloud_placeholder(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x40000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x400000;
    meta.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mgr() -> SafetyManager {
        SafetyManager::new(SafetyConfig {
            protected_paths: vec![
                (PathBuf::from(r"C:\Windows"), ProtectionKind::System, "Windows installation folder".into()),
                (PathBuf::from(r"C:\Windows\System32"), ProtectionKind::Security, "critical".into()),
                (PathBuf::from(r"C:\Users\u\AppData\Local"), ProtectionKind::ApplicationData, "appdata".into()),
                (PathBuf::from(r"C:\Users\u\Documents"), ProtectionKind::UserData, "docs".into()),
            ],
            soft_overrides: vec![PathBuf::from(r"C:\Windows\Temp"), PathBuf::from(r"C:\Users\u\AppData\Local\Temp")],
            game_dirs: vec![GameDirRule {
                game_id: "steam:1".into(),
                game_name: "Test Game".into(),
                dir: r"D:\Lib\steamapps\common\Test Game".into(),
                protected: true,
            }],
            launcher_dirs: vec![PathBuf::from(r"C:\Program Files (x86)\Steam")],
            excluded_process_names: vec!["MyTool.exe".into()],
            self_pid: 999_999,
        })
    }

    #[test]
    fn soft_rules_are_lifted_only_by_overrides() {
        let m = mgr();
        assert!(m.path_protection(Path::new(r"C:\Windows\Temp\a.tmp")).is_none());
        assert!(m.path_protection(Path::new(r"C:\Windows\explorer.exe")).is_some());
        assert!(m.path_protection(Path::new(r"C:\Users\u\AppData\Local\Temp\x.tmp")).is_none());
        assert!(m.path_protection(Path::new(r"C:\Users\u\AppData\Local\Google\x")).is_some());
    }

    #[test]
    fn hard_rules_always_win() {
        let m = mgr();
        assert!(m.path_protection(Path::new(r"C:\Windows\System32\kernel32.dll")).is_some());
        assert!(m.path_protection(Path::new(r"C:\Users\u\Documents\a.txt")).is_some());
        let r = m.path_protection(Path::new(r"d:\LIB\steamapps\common\test game\save.dat")).unwrap();
        assert_eq!(r.kind, ProtectionKind::Game);
    }

    #[test]
    fn game_data_components_are_protected_anywhere() {
        let m = mgr();
        assert!(m.path_protection(Path::new(r"C:\Users\u\AppData\Local\Temp\MyGame\Saves\slot1.dat")).is_some());
        assert!(m.path_protection(Path::new(r"E:\XboxGames\Halo\Content\x.bin")).is_some());
    }

    #[test]
    fn dot_dot_cannot_escape_into_protected_folders() {
        let m = mgr();
        let p = Path::new(r"C:\Windows\Temp\..\System32\drivers\x.sys");
        assert!(m.path_protection(p).is_some());
    }

    #[test]
    fn sensitive_names_and_extensions() {
        assert!(SafetyManager::sensitive_file_reason("Login Data").is_some());
        assert!(SafetyManager::sensitive_file_reason("slot.SAV").is_some());
        assert!(SafetyManager::sensitive_file_reason("appmanifest_10.acf").is_some());
        assert!(SafetyManager::sensitive_file_reason("setup.log").is_none());
    }

    #[test]
    fn process_rules() {
        let m = mgr();
        let mut f = ProcessFacts { pid: 1234, name: "csrss.exe".into(), exe_path: Some(r"C:\Windows\System32\csrss.exe".into()), session_id: Some(1), ..Default::default() };
        assert!(m.process_block_reason(&f).is_some());
        f.name = "MsMpEng.exe".into();
        assert!(m.process_block_reason(&f).is_some());
        f.name = "game.exe".into();
        f.exe_path = Some(r"D:\Lib\steamapps\common\Test Game\bin\game.exe".into());
        assert!(m.process_block_reason(&f).unwrap().contains("Test Game"));
        f.name = "notepad++.exe".into();
        f.exe_path = Some(r"C:\Tools\notepad++.exe".into());
        assert!(m.process_block_reason(&f).is_none());
        f.name = "mytool.exe".into();
        assert_eq!(m.process_block_reason(&f).unwrap(), "Excluded by you");
        f.name = "anything.exe".into();
        f.session_id = Some(0);
        assert!(m.process_block_reason(&f).is_some());
        f.session_id = Some(1);
        f.exe_path = None;
        assert!(m.process_block_reason(&f).is_some(), "unknown path must be protected");
        f.exe_path = Some(r"C:\Tools\x.exe".into());
        f.pid = 999_999;
        assert!(m.process_block_reason(&f).is_some(), "self must be protected");
    }

    #[test]
    fn launcher_processes_and_dirs_are_protected() {
        let m = mgr();
        let f = ProcessFacts { pid: 50, name: "steam.exe".into(), exe_path: Some(r"C:\Program Files (x86)\Steam\steam.exe".into()), session_id: Some(1), ..Default::default() };
        assert!(m.process_block_reason(&f).is_some());
        let f2 = ProcessFacts { pid: 51, name: "helper.exe".into(), exe_path: Some(r"C:\Program Files (x86)\Steam\bin\helper.exe".into()), session_id: Some(1), ..Default::default() };
        assert!(m.process_block_reason(&f2).is_some());
    }

    #[test]
    fn protected_services() {
        assert!(SafetyManager::is_protected_service("EasyAntiCheat_EOS", "").is_some());
        assert!(SafetyManager::is_protected_service("WinDefend", "Microsoft Defender Antivirus Service").is_some());
        assert!(SafetyManager::is_protected_service("XblGameSave", "Xbox Live Game Save").is_some());
        assert!(SafetyManager::is_protected_service("Spooler", "Print Spooler").is_none());
    }
}
