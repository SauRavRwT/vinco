//! Game Protection Center data: detected games, manual games and the user's
//! protection choices (the "game exclusion database").
//!
//! Rules:
//! * every detected game is **protected by default**;
//! * changing protection requires an explicit confirmation flag from the UI;
//! * the installation folder of every known game is *always* excluded from
//!   cleanup, whatever its protection status — protection status controls
//!   whether the game's own processes may be closed;
//! * launchers, anti-cheat and gaming services are always protected.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::game_detector::{self, DetectedGame, DetectionResult, Launcher, LauncherInfo};
use crate::paths::{self, normalize};
use crate::safety_manager::GameDirRule;
use crate::settings::write_json_atomic;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GameOverride {
    pub protected: bool,
    pub changed_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ManualGame {
    pub id: String,
    pub name: String,
    pub install_dir: String,
    pub added_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GameDbFile {
    pub version: u32,
    pub overrides: HashMap<String, GameOverride>,
    pub manual_games: Vec<ManualGame>,
    pub last_detection: Option<DetectionResult>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    #[serde(flatten)]
    pub game: DetectedGame,
    pub protected: bool,
    pub install_dir_protected: bool,
    pub protection_status: String,
    pub running_pids: Vec<u32>,
}

pub struct GameDb {
    path: PathBuf,
    data: GameDbFile,
    scanned_this_session: bool,
}

impl GameDb {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("games.json");
        let data = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<GameDbFile>(&t).ok())
            .unwrap_or_default();
        GameDb { path, data, scanned_this_session: false }
    }

    pub fn save(&self) -> AppResult<()> {
        write_json_atomic(&self.path, &self.data)
    }

    pub fn scanned_this_session(&self) -> bool {
        self.scanned_this_session
    }

    pub fn apply_detection(&mut self, result: DetectionResult) {
        self.data.last_detection = Some(result);
        self.scanned_this_session = true;
    }

    pub fn last_detection(&self) -> Option<&DetectionResult> {
        self.data.last_detection.as_ref()
    }

    pub fn launchers(&self) -> Vec<LauncherInfo> {
        self.data.last_detection.as_ref().map(|d| d.launchers.clone()).unwrap_or_default()
    }

    fn manual_as_detected(m: &ManualGame) -> DetectedGame {
        let mut g = DetectedGame::new(Launcher::Manual, &m.id, &m.name, Path::new(&m.install_dir), None, "Added manually");
        g.id = m.id.clone();
        g
    }

    /// All games: detected + manual.
    pub fn all_games(&self) -> Vec<DetectedGame> {
        let mut out: Vec<DetectedGame> = self.data.last_detection.as_ref().map(|d| d.games.clone()).unwrap_or_default();
        out.extend(self.data.manual_games.iter().map(Self::manual_as_detected));
        out
    }

    pub fn is_protected(&self, id: &str) -> bool {
        self.data.overrides.get(id).map(|o| o.protected).unwrap_or(true)
    }

    pub fn views(&self) -> Vec<GameView> {
        self.all_games()
            .into_iter()
            .map(|mut g| {
                if g.manual {
                    game_detector::enrich(&mut g);
                }
                let protected = self.is_protected(&g.id);
                GameView {
                    protection_status: if protected {
                        "Protected".into()
                    } else {
                        "Folder protected · processes not protected".into()
                    },
                    protected,
                    install_dir_protected: true,
                    running_pids: Vec::new(),
                    game: g,
                }
            })
            .collect()
    }

    /// Change protection. `confirmed` must be true: the UI shows an explicit
    /// confirmation dialog before calling this.
    pub fn set_protected(&mut self, id: &str, protected: bool, confirmed: bool) -> AppResult<String> {
        if !confirmed {
            return Err(AppError::ConfirmationRequired("changing a game's protection status needs your explicit approval".into()));
        }
        let name = self
            .all_games()
            .into_iter()
            .find(|g| g.id == id)
            .map(|g| g.name)
            .ok_or_else(|| AppError::msg("Game not found"))?;
        let now = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
        if protected {
            // Back to the default.
            self.data.overrides.remove(id);
        } else {
            self.data.overrides.insert(id.to_string(), GameOverride { protected, changed_at: now });
        }
        self.save()?;
        Ok(name)
    }

    pub fn add_manual(&mut self, name: &str, dir: &str) -> AppResult<DetectedGame> {
        let name = name.trim();
        if name.is_empty() || name.len() > 200 {
            return Err(AppError::msg("Please enter a game name"));
        }
        let p = PathBuf::from(dir.trim());
        if !p.is_absolute() || !p.is_dir() {
            return Err(AppError::msg("The installation folder does not exist"));
        }
        let n = normalize(&p);
        if n.len() <= 3 {
            return Err(AppError::msg("A whole drive cannot be registered as a game folder"));
        }
        let k = paths::KnownDirs::detect();
        if paths::is_within(&normalize(&k.windows), &n) || n == normalize(&k.user_profile) {
            return Err(AppError::msg("This folder is too broad to register as a game folder"));
        }
        if self.all_games().iter().any(|g| paths::normalize_str(&g.install_dir) == n) {
            return Err(AppError::msg("This folder is already registered"));
        }
        let id = format!("manual:{n}");
        let m = ManualGame {
            id: id.clone(),
            name: name.to_string(),
            install_dir: p.to_string_lossy().to_string(),
            added_at: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        };
        self.data.manual_games.push(m.clone());
        self.save()?;
        Ok(Self::manual_as_detected(&m))
    }

    pub fn remove_manual(&mut self, id: &str, confirmed: bool) -> AppResult<String> {
        if !confirmed {
            return Err(AppError::ConfirmationRequired("removing a game needs your explicit approval".into()));
        }
        let pos = self
            .data
            .manual_games
            .iter()
            .position(|m| m.id == id)
            .ok_or_else(|| AppError::msg("Only manually added games can be removed"))?;
        let m = self.data.manual_games.remove(pos);
        self.data.overrides.remove(id);
        self.save()?;
        Ok(m.name)
    }

    /// Rules for the safety manager: every game folder is protected from
    /// deletion; `protected` controls process protection.
    pub fn safety_rules(&self) -> (Vec<GameDirRule>, Vec<PathBuf>) {
        let games = self
            .all_games()
            .into_iter()
            .map(|g| GameDirRule { protected: self.is_protected(&g.id), game_id: g.id, game_name: g.name, dir: g.install_dir })
            .collect();
        let mut launcher_dirs = Vec::new();
        for l in self.launchers() {
            if let Some(d) = l.install_dir {
                launcher_dirs.push(PathBuf::from(d));
            }
            launcher_dirs.extend(l.data_dirs.into_iter().map(PathBuf::from));
        }
        (games, launcher_dirs)
    }

    #[cfg(test)]
    pub fn inject_detection_for_tests(&mut self, r: DetectionResult) {
        self.apply_detection(r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db_with_game(dir: &Path) -> (tempfile::TempDir, GameDb) {
        let cfg = tempfile::tempdir().unwrap();
        let mut db = GameDb::load(cfg.path());
        let g = DetectedGame::new(Launcher::Steam, "42", "Mock Game", dir, Some(10), "test");
        db.inject_detection_for_tests(DetectionResult { games: vec![g], ..Default::default() });
        (cfg, db)
    }

    #[test]
    fn games_are_protected_by_default() {
        let game_dir = tempfile::tempdir().unwrap();
        let (_c, db) = db_with_game(game_dir.path());
        let v = db.views();
        assert_eq!(v.len(), 1);
        assert!(v[0].protected);
        assert!(v[0].install_dir_protected);
    }

    #[test]
    fn unprotect_requires_confirmation_and_persists() {
        let game_dir = tempfile::tempdir().unwrap();
        let (cfg, mut db) = db_with_game(game_dir.path());
        assert!(db.set_protected("steam:42", false, false).is_err());
        assert!(db.is_protected("steam:42"));
        db.set_protected("steam:42", false, true).unwrap();
        assert!(!db.is_protected("steam:42"));
        let reloaded = GameDb::load(cfg.path());
        assert!(!reloaded.is_protected("steam:42"));
        // Folder stays protected even when the game is unprotected.
        let (rules, _) = db.safety_rules();
        assert_eq!(rules.len(), 1);
        assert!(!rules[0].protected);
    }

    #[test]
    fn manual_games_validation() {
        let cfg = tempfile::tempdir().unwrap();
        let mut db = GameDb::load(cfg.path());
        let game_dir = tempfile::tempdir().unwrap();
        assert!(db.add_manual("", &game_dir.path().to_string_lossy()).is_err());
        assert!(db.add_manual("X", r"Z:\does\not\exist").is_err());
        assert!(db.add_manual("X", r"C:\").is_err());
        let g = db.add_manual("My Game", &game_dir.path().to_string_lossy()).unwrap();
        assert!(db.is_protected(&g.id));
        assert!(db.add_manual("Dup", &game_dir.path().to_string_lossy()).is_err());
        assert!(db.remove_manual(&g.id, false).is_err());
        db.remove_manual(&g.id, true).unwrap();
        assert!(db.all_games().is_empty());
    }
}
