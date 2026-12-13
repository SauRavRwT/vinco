//! Activity log: every important action is recorded as a JSON line in
//! `%LOCALAPPDATA%\vinco\logs\activity.jsonl`.
//!
//! Entries never contain file contents. Paths are redacted so the Windows
//! account name is replaced by `%USERPROFILE%`.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::paths::redact;

const MAX_MEMORY_ENTRIES: usize = 3000;
const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LogCategory {
    RamOptimization,
    Process,
    Cleanup,
    Registry,
    Exclusion,
    GameDetection,
    GameProtection,
    Startup,
    Service,
    Settings,
    Profile,
    System,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LogResult {
    Success,
    Partial,
    Failed,
    Skipped,
    Info,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub id: u64,
    pub timestamp: String,
    pub category: LogCategory,
    pub action: String,
    pub target: String,
    pub result: LogResult,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub struct ActivityLogger {
    path: PathBuf,
    inner: Mutex<(u64, VecDeque<LogEntry>)>,
}

impl ActivityLogger {
    pub fn new(logs_dir: &Path) -> Self {
        let _ = std::fs::create_dir_all(logs_dir);
        let path = logs_dir.join("activity.jsonl");
        let mut entries = VecDeque::new();
        let mut next_id = 1;
        if let Ok(text) = std::fs::read_to_string(&path) {
            for line in text.lines() {
                if let Ok(e) = serde_json::from_str::<LogEntry>(line) {
                    next_id = next_id.max(e.id + 1);
                    entries.push_back(e);
                    if entries.len() > MAX_MEMORY_ENTRIES {
                        entries.pop_front();
                    }
                }
            }
        }
        ActivityLogger { path, inner: Mutex::new((next_id, entries)) }
    }

    pub fn log(
        &self,
        category: LogCategory,
        action: &str,
        target: &str,
        result: LogResult,
        details: Option<String>,
        error: Option<String>,
    ) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let entry = LogEntry {
            id: g.0,
            timestamp: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
            category,
            action: action.to_string(),
            target: redact(target),
            result,
            details: details.map(|d| redact(&d)),
            error: error.map(|e| redact(&e)),
        };
        g.0 += 1;
        tracing::info!(category = ?entry.category, action = %entry.action, target = %entry.target, result = ?entry.result, "activity");
        self.append_to_file(&entry);
        g.1.push_back(entry);
        if g.1.len() > MAX_MEMORY_ENTRIES {
            g.1.pop_front();
        }
    }

    pub fn ok(&self, category: LogCategory, action: &str, target: &str, details: Option<String>) {
        self.log(category, action, target, LogResult::Success, details, None);
    }

    pub fn info(&self, category: LogCategory, action: &str, target: &str, details: Option<String>) {
        self.log(category, action, target, LogResult::Info, details, None);
    }

    pub fn fail(&self, category: LogCategory, action: &str, target: &str, error: String) {
        self.log(category, action, target, LogResult::Failed, None, Some(error));
    }

    fn append_to_file(&self, entry: &LogEntry) {
        if let Ok(meta) = std::fs::metadata(&self.path) {
            if meta.len() > MAX_FILE_BYTES {
                let _ = std::fs::rename(&self.path, self.path.with_extension("jsonl.1"));
            }
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.path) {
            if let Ok(line) = serde_json::to_string(entry) {
                let _ = writeln!(f, "{line}");
            }
        }
    }

    /// Most recent entries first.
    pub fn entries(&self, limit: usize, category: Option<LogCategory>) -> Vec<LogEntry> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.1.iter()
            .rev()
            .filter(|e| category.is_none_or(|c| e.category == c))
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn clear(&self) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.1.clear();
            let _ = std::fs::remove_file(&self.path);
            let _ = std::fs::remove_file(self.path.with_extension("jsonl.1"));
        }
        self.info(LogCategory::System, "Activity log cleared", "Activity log", None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_and_reloads_entries() {
        let dir = tempfile::tempdir().unwrap();
        {
            let l = ActivityLogger::new(dir.path());
            l.ok(LogCategory::Cleanup, "Cleaned files", "User temp", Some("3 files".into()));
            l.fail(LogCategory::Process, "Close process", "x.exe", "denied".into());
        }
        let l = ActivityLogger::new(dir.path());
        let e = l.entries(10, None);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].action, "Close process");
        assert_eq!(e[0].result, LogResult::Failed);
        assert_eq!(l.entries(10, Some(LogCategory::Cleanup)).len(), 1);
        l.ok(LogCategory::System, "x", "y", None);
        assert!(l.entries(1, None)[0].id > e[0].id);
    }

    #[test]
    fn redacts_user_profile() {
        let dir = tempfile::tempdir().unwrap();
        let l = ActivityLogger::new(dir.path());
        let home = dirs::home_dir().unwrap();
        l.ok(LogCategory::Cleanup, "Delete", &home.join("AppData").to_string_lossy(), None);
        let e = &l.entries(1, None)[0];
        assert!(e.target.starts_with("%USERPROFILE%"), "{}", e.target);
    }
}
