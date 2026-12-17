//! Optimization profiles.
//!
//! Profiles change how *this application* behaves: which applications it
//! suggests (and, with automatic optimization, closes), whether safe junk is
//! pre-selected, and whether it stays quiet while you play. **No profile modifies Windows services, security
//! settings, power settings, drivers or Windows Update.** Game, launcher and
//! anti-cheat protection is identical in every profile.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ProfileKind {
    #[default]
    Balanced,
    Gaming,
    Performance,
    Custom,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfileConfig {
    /// Offer suggestions of applications that could be closed.
    pub suggest_process_closing: bool,
    /// Only suggest applications using at least this much memory.
    pub memory_threshold_mb: u64,
    /// Also suggest windowless background applications (never services).
    pub include_background_apps: bool,
    /// Pre-select GREEN (safe) junk after a scan.
    pub preselect_safe_files: bool,
    /// Suppress this app's notifications.
    pub quiet_notifications: bool,
    /// Skip automatic scans while a detected game is running.
    pub pause_scans_while_gaming: bool,
    /// Close suggested applications automatically (gracefully, never forced)
    /// when memory use reaches `auto_optimize_at_percent`.
    pub auto_optimize: bool,
    /// Memory use (percent) at which automatic optimization runs.
    pub auto_optimize_at_percent: u8,
}

impl Default for ProfileConfig {
    fn default() -> Self {
        ProfileConfig::custom_default()
    }
}

impl ProfileConfig {
    pub fn custom_default() -> Self {
        ProfileConfig {
            suggest_process_closing: true,
            memory_threshold_mb: 300,
            include_background_apps: false,
            preselect_safe_files: false,
            quiet_notifications: false,
            pause_scans_while_gaming: true,
            auto_optimize: false,
            auto_optimize_at_percent: 80,
        }
    }

    pub fn sanitized(mut self) -> Self {
        self.memory_threshold_mb = self.memory_threshold_mb.clamp(50, 16_384);
        self.auto_optimize_at_percent = self.auto_optimize_at_percent.clamp(MIN_AUTO_PERCENT, MAX_AUTO_PERCENT);
        self
    }
}

pub const MIN_AUTO_PERCENT: u8 = 50;
pub const MAX_AUTO_PERCENT: u8 = 95;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    pub kind: ProfileKind,
    pub name: String,
    pub description: String,
    pub config: ProfileConfig,
    pub behaviours: Vec<String>,
}

pub fn profile_config(kind: ProfileKind, custom: &ProfileConfig) -> ProfileConfig {
    match kind {
        ProfileKind::Balanced => ProfileConfig {
            suggest_process_closing: true,
            memory_threshold_mb: 1024,
            include_background_apps: false,
            preselect_safe_files: false,
            quiet_notifications: false,
            pause_scans_while_gaming: true,
            auto_optimize: false,
            auto_optimize_at_percent: 90,
        },
        ProfileKind::Gaming => ProfileConfig {
            suggest_process_closing: true,
            memory_threshold_mb: 400,
            include_background_apps: true,
            preselect_safe_files: false,
            quiet_notifications: true,
            pause_scans_while_gaming: true,
            auto_optimize: true,
            auto_optimize_at_percent: 75,
        },
        ProfileKind::Performance => ProfileConfig {
            suggest_process_closing: true,
            memory_threshold_mb: 150,
            include_background_apps: true,
            preselect_safe_files: true,
            quiet_notifications: false,
            pause_scans_while_gaming: true,
            auto_optimize: true,
            auto_optimize_at_percent: 70,
        },
        ProfileKind::Custom => custom.clone().sanitized(),
    }
}

pub fn all_profiles(custom: &ProfileConfig) -> Vec<ProfileInfo> {
    let common = "Games, launchers, anti-cheat and Windows services stay protected";
    vec![
        ProfileInfo {
            kind: ProfileKind::Balanced,
            name: "Balanced".into(),
            description: "Normal Windows operation. Only very large applications (1 GB+) are mentioned, and nothing is closed for you.".into(),
            config: profile_config(ProfileKind::Balanced, custom),
            behaviours: vec![
                "No background process management".into(),
                "Suggestions only for applications above 1 GB".into(),
                common.into(),
            ],
        },
        ProfileInfo {
            kind: ProfileKind::Gaming,
            name: "Gaming".into(),
            description: "Frees memory for your games: other applications are closed automatically when memory runs low, while every game, launcher and anti-cheat system stays untouched.".into(),
            config: profile_config(ProfileKind::Gaming, custom),
            behaviours: vec![
                "All games, launchers and anti-cheat preserved".into(),
                "Automatically closes non-game apps above 400 MB when memory use reaches 75%".into(),
                "This app's notifications are silenced".into(),
                "Automatic scans pause while a game is running".into(),
                "Never changes Windows security or services".into(),
            ],
        },
        ProfileInfo {
            kind: ProfileKind::Performance,
            name: "Performance".into(),
            description: "Keeps memory free: applications you are not using are closed automatically when memory runs low, and safe temporary files are pre-selected for cleanup.".into(),
            config: profile_config(ProfileKind::Performance, custom),
            behaviours: vec![
                "Automatically closes apps above 150 MB when memory use reaches 70%".into(),
                "Suggests background apps too (ended only with your confirmation)".into(),
                "Pre-selects GREEN (safe) junk files after a scan".into(),
                common.into(),
            ],
        },
        ProfileInfo {
            kind: ProfileKind::Custom,
            name: "Custom".into(),
            description: "Your own thresholds and preferences.".into(),
            config: profile_config(ProfileKind::Custom, custom),
            behaviours: vec![
                "Configured by you".into(),
                if custom.auto_optimize {
                    format!("Automatically closes apps above {} MB when memory use reaches {}%", custom.memory_threshold_mb, custom.auto_optimize_at_percent)
                } else {
                    "Nothing is closed automatically".into()
                },
                common.into(),
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balanced_is_least_aggressive() {
        let c = ProfileConfig::custom_default();
        let b = profile_config(ProfileKind::Balanced, &c);
        let p = profile_config(ProfileKind::Performance, &c);
        assert!(b.memory_threshold_mb > p.memory_threshold_mb);
        assert!(!b.include_background_apps);
        assert!(!b.preselect_safe_files);
        assert!(!b.auto_optimize, "Balanced never closes anything by itself");
    }

    #[test]
    fn gaming_and_performance_optimize_automatically() {
        let c = ProfileConfig::custom_default();
        assert!(!c.auto_optimize, "Custom starts with automatic optimization off");
        for kind in [ProfileKind::Gaming, ProfileKind::Performance] {
            let p = profile_config(kind, &c);
            assert!(p.auto_optimize && p.suggest_process_closing);
            assert!((MIN_AUTO_PERCENT..=MAX_AUTO_PERCENT).contains(&p.auto_optimize_at_percent));
        }
    }

    #[test]
    fn custom_is_sanitized() {
        let mut c = ProfileConfig::custom_default();
        c.memory_threshold_mb = 1;
        c.auto_optimize_at_percent = 100;
        let p = profile_config(ProfileKind::Custom, &c);
        assert_eq!(p.memory_threshold_mb, 50);
        assert_eq!(p.auto_optimize_at_percent, MAX_AUTO_PERCENT);
    }

    #[test]
    fn gaming_mode_is_quiet() {
        let g = profile_config(ProfileKind::Gaming, &ProfileConfig::custom_default());
        assert!(g.quiet_notifications && g.pause_scans_while_gaming);
    }
}
