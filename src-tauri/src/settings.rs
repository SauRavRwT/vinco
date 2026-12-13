//! Persistent application settings (JSON in `%APPDATA%\vinco`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::optimization_engine::{ProfileConfig, ProfileKind};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

/// Look of the app, independent of light/dark.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Style {
    #[default]
    Default,
    /// Colours follow the Windows accent colour.
    Accent,
    LiquidGlass,
    FrostedGlass,
}

/// Low-resource mode: no animations or glass effects, slower refresh, no work
/// at launch, and the UI is unloaded whenever the window is closed to the tray.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum LowResourceMode {
    /// On for PCs with little memory or few processor cores.
    #[default]
    Auto,
    On,
    Off,
}

/// At most this much memory (6 GB, with room for hardware-reserved memory) or
/// this many logical cores makes a PC "low-end" for [`LowResourceMode::Auto`].
const LOW_END_MEMORY: u64 = 6 * 1024 * 1024 * 1024 + 256 * 1024 * 1024;
const LOW_END_CORES: usize = 2;

pub fn is_low_end_device(total_memory: u64, logical_cores: usize) -> bool {
    (total_memory > 0 && total_memory <= LOW_END_MEMORY) || (logical_cores > 0 && logical_cores <= LOW_END_CORES)
}

impl LowResourceMode {
    pub fn is_active(self, low_end_device: bool) -> bool {
        match self {
            LowResourceMode::Auto => low_end_device,
            LowResourceMode::On => true,
            LowResourceMode::Off => false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct NotificationSettings {
    pub enabled: bool,
    pub on_scan_complete: bool,
    pub on_cleanup_complete: bool,
    pub suppress_while_gaming: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        NotificationSettings { enabled: true, on_scan_complete: false, on_cleanup_complete: true, suppress_while_gaming: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub version: u32,
    /// Mirrors this app's own `HKCU\...\Run` registration.
    pub launch_on_startup: bool,
    pub start_minimized: bool,
    pub minimize_to_tray: bool,
    pub auto_scan_on_launch: bool,
    /// Off by default. When on, only GREEN (safe) items found by the launch
    /// scan are cleaned, and they go to the Recycle Bin when that option is on.
    pub automatic_cleanup: bool,
    pub theme: Theme,
    pub style: Style,
    pub animations: bool,
    pub low_resource_mode: LowResourceMode,
    pub refresh_interval_secs: u32,
    /// Process names that are never closed or suggested (lower-case).
    pub protected_apps: Vec<String>,
    /// Folders that are never scanned or cleaned.
    pub excluded_dirs: Vec<String>,
    pub notifications: NotificationSettings,
    /// Move cleaned files to the Recycle Bin instead of deleting permanently.
    pub use_recycle_bin: bool,
    pub include_browser_caches: bool,
    pub active_profile: ProfileKind,
    pub custom_profile: ProfileConfig,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: 1,
            launch_on_startup: false,
            start_minimized: false,
            minimize_to_tray: true,
            auto_scan_on_launch: true,
            automatic_cleanup: false,
            theme: Theme::System,
            style: Style::Default,
            animations: true,
            low_resource_mode: LowResourceMode::Auto,
            refresh_interval_secs: 2,
            protected_apps: Vec::new(),
            excluded_dirs: Vec::new(),
            notifications: NotificationSettings::default(),
            use_recycle_bin: true,
            include_browser_caches: false,
            active_profile: ProfileKind::Balanced,
            custom_profile: ProfileConfig::custom_default(),
        }
    }
}

impl Settings {
    /// Clamp and clean values coming from the UI or from disk.
    pub fn sanitized(mut self) -> Self {
        self.refresh_interval_secs = self.refresh_interval_secs.clamp(1, 60);
        let mut apps: Vec<String> = self
            .protected_apps
            .iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty() && s.len() < 260)
            .collect();
        apps.sort();
        apps.dedup();
        self.protected_apps = apps;
        let mut dirs: Vec<String> = self
            .excluded_dirs
            .iter()
            .map(|s| s.trim().trim_end_matches(['\\', '/']).to_string())
            .filter(|s| Path::new(s).is_absolute())
            .collect();
        dirs.sort_by_key(|d| d.to_lowercase());
        dirs.dedup_by_key(|d| d.to_lowercase());
        self.excluded_dirs = dirs;
        self.custom_profile = self.custom_profile.sanitized();
        self
    }
}

/// Loads and saves settings atomically.
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(dir: &Path) -> Self {
        SettingsStore { path: dir.join("settings.json") }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Load settings. A corrupt file is backed up and replaced by defaults so
    /// the application always starts.
    pub fn load(&self) -> Settings {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => match serde_json::from_str::<Settings>(&text) {
                Ok(s) => s.sanitized(),
                Err(e) => {
                    tracing::warn!("settings file is invalid ({e}); restoring defaults");
                    let _ = std::fs::copy(&self.path, self.path.with_extension("json.corrupt"));
                    Settings::default()
                }
            },
            Err(_) => Settings::default(),
        }
    }

    pub fn save(&self, s: &Settings) -> AppResult<()> {
        write_json_atomic(&self.path, s)
    }
}

pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> AppResult<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let text = serde_json::to_string_pretty(value)?;
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path).map_err(AppError::from)
}

/// Application data folders.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl AppPaths {
    /// `VINCO_DATA_DIR` keeps everything in one folder instead (portable use and
    /// tests); see [`AppPaths::custom_root`].
    pub fn detect() -> Self {
        if let Some(root) = Self::custom_root() {
            return Self::at(&root);
        }
        let config_dir = dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("vinco");
        let data_dir = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("vinco");
        AppPaths { logs_dir: data_dir.join("logs"), config_dir, data_dir }
    }

    pub fn custom_root() -> Option<PathBuf> {
        std::env::var_os("VINCO_DATA_DIR").map(PathBuf::from).filter(|p| p.is_absolute())
    }

    pub fn registry_backups(&self) -> PathBuf {
        self.data_dir.join("registry-backups")
    }

    pub fn at(root: &Path) -> Self {
        AppPaths { config_dir: root.join("config"), data_dir: root.join("data"), logs_dir: root.join("data").join("logs") }
    }

    pub fn ensure(&self) {
        let _ = std::fs::create_dir_all(&self.config_dir);
        let _ = std::fs::create_dir_all(&self.logs_dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_sanitize() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(dir.path());
        let mut s = Settings::default();
        s.refresh_interval_secs = 500;
        s.protected_apps = vec!["  Foo.EXE ".into(), "foo.exe".into(), "".into()];
        s.excluded_dirs = vec![r"D:\Keep\".into(), "relative".into()];
        let s = s.sanitized();
        store.save(&s).unwrap();
        let loaded = store.load();
        assert_eq!(loaded.refresh_interval_secs, 60);
        assert_eq!(loaded.protected_apps, vec!["foo.exe".to_string()]);
        assert_eq!(loaded.excluded_dirs, vec![r"D:\Keep".to_string()]);
        assert_eq!(loaded, s);
    }

    #[test]
    fn corrupt_file_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(dir.path());
        std::fs::write(store.path(), "{ not json").unwrap();
        let s = store.load();
        assert_eq!(s, Settings::default());
        assert!(dir.path().join("settings.json.corrupt").exists());
    }

    #[test]
    fn safe_defaults() {
        let s = Settings::default();
        assert!(!s.automatic_cleanup, "automatic cleanup must be off by default");
        assert!(!s.launch_on_startup);
        assert!(s.use_recycle_bin);
        assert!(!s.include_browser_caches);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(s.theme, Theme::Dark);
        assert_eq!(s.style, Style::Default);
        assert!(s.animations);
        assert!(!s.automatic_cleanup);
    }

    #[test]
    fn low_resource_mode_follows_the_device_unless_set() {
        const GB: u64 = 1024 * 1024 * 1024;
        assert!(is_low_end_device(4 * GB, 8));
        assert!(is_low_end_device(16 * GB, 2));
        assert!(!is_low_end_device(8 * GB, 4));
        assert!(!is_low_end_device(0, 0), "unknown hardware is not low-end");
        assert!(LowResourceMode::Auto.is_active(true) && !LowResourceMode::Auto.is_active(false));
        assert!(LowResourceMode::On.is_active(false) && !LowResourceMode::Off.is_active(true));
    }
}
