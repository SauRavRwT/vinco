//! Persistent application settings (JSON in `%APPDATA%\SmartOptimizer`).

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
    pub fn detect() -> Self {
        let config_dir = dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("SmartOptimizer");
        let data_dir = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("SmartOptimizer");
        AppPaths { logs_dir: data_dir.join("logs"), config_dir, data_dir }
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
        assert!(!s.automatic_cleanup);
    }
}
