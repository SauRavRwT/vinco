//! Path normalization, containment checks and well-known Windows locations.
//!
//! All protection decisions compare *normalized* path strings: lower-case,
//! backslash separated, without verbatim prefixes, with `.`/`..` resolved
//! lexically and with the trailing dots/spaces that Windows silently strips
//! removed from each segment.

use std::path::{Path, PathBuf};

/// Normalize a path string for comparison purposes.
pub fn normalize_str(raw: &str) -> String {
    let mut s = raw.trim().replace('/', "\\");
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{rest}");
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    } else if let Some(rest) = s.strip_prefix(r"\??\") {
        s = rest.to_string();
    } else if let Some(rest) = s.strip_prefix(r"\\.\") {
        s = rest.to_string();
    }

    let unc = s.starts_with(r"\\");
    let body = if unc { &s[2..] } else { &s[..] };
    let mut parts: Vec<String> = Vec::new();
    for seg in body.split('\\') {
        match seg {
            "" | "." => continue,
            ".." => {
                let min = if unc {
                    2
                } else if parts.first().is_some_and(|p| p.ends_with(':')) {
                    1
                } else {
                    0
                };
                if parts.len() > min {
                    parts.pop();
                }
            }
            other => {
                // Windows ignores trailing dots and spaces in path segments.
                let trimmed = other.trim_end_matches(['.', ' ']);
                if trimmed.is_empty() {
                    continue;
                }
                parts.push(trimmed.to_lowercase());
            }
        }
    }
    let joined = parts.join("\\");
    if unc {
        format!(r"\\{joined}")
    } else {
        joined
    }
}

pub fn normalize(p: &Path) -> String {
    normalize_str(&p.to_string_lossy())
}

/// True when `child` equals `parent` or is located inside it. Both arguments must
/// already be normalized.
pub fn is_within(child: &str, parent: &str) -> bool {
    if parent.is_empty() {
        return false;
    }
    if child == parent {
        return true;
    }
    child.len() > parent.len()
        && child.starts_with(parent)
        && child.as_bytes()[parent.len()] == b'\\'
}

/// Canonicalize a path (resolving junctions, symlinks and 8.3 short names) and
/// strip the verbatim prefix. Returns `None` when the path does not exist.
pub fn canonical(p: &Path) -> Option<PathBuf> {
    let c = std::fs::canonicalize(p).ok()?;
    let s = c.to_string_lossy().to_string();
    let stripped = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s
    };
    Some(PathBuf::from(stripped))
}

/// Replace the user's profile directory with `%USERPROFILE%` so that log entries
/// never contain the account name.
pub fn redact(text: &str) -> String {
    let Some(home) = dirs::home_dir() else {
        return text.to_string();
    };
    let home = home.to_string_lossy().to_string();
    if home.len() < 4 {
        return text.to_string();
    }
    let lower_text = text.to_lowercase();
    let lower_home = home.to_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut idx = 0;
    while let Some(pos) = lower_text[idx..].find(&lower_home) {
        out.push_str(&text[idx..idx + pos]);
        out.push_str("%USERPROFILE%");
        idx += pos + lower_home.len();
    }
    out.push_str(&text[idx..]);
    out
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
}

/// Well-known folders of the current system and user.
#[derive(Debug, Clone)]
pub struct KnownDirs {
    pub windows: PathBuf,
    pub system_drive: PathBuf,
    pub program_files: PathBuf,
    pub program_files_x86: PathBuf,
    pub program_data: PathBuf,
    pub user_profile: PathBuf,
    pub local_app_data: PathBuf,
    pub roaming_app_data: PathBuf,
    pub local_low: PathBuf,
    pub temp: PathBuf,
    pub documents: Option<PathBuf>,
    pub desktop: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
    pub videos: Option<PathBuf>,
    pub music: Option<PathBuf>,
    pub public: Option<PathBuf>,
}

impl KnownDirs {
    pub fn detect() -> Self {
        let windows = env_path("SystemRoot")
            .or_else(|| env_path("windir"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let system_drive = env_path("SystemDrive")
            .map(|d| PathBuf::from(format!("{}\\", d.to_string_lossy())))
            .unwrap_or_else(|| PathBuf::from(r"C:\"));
        let user_profile = dirs::home_dir()
            .or_else(|| env_path("USERPROFILE"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Users\Default"));
        let local_app_data = dirs::data_local_dir()
            .or_else(|| env_path("LOCALAPPDATA"))
            .unwrap_or_else(|| user_profile.join(r"AppData\Local"));
        let roaming_app_data = dirs::data_dir()
            .or_else(|| env_path("APPDATA"))
            .unwrap_or_else(|| user_profile.join(r"AppData\Roaming"));
        let temp = std::env::temp_dir();
        KnownDirs {
            program_files: env_path("ProgramW6432")
                .or_else(|| env_path("ProgramFiles"))
                .unwrap_or_else(|| PathBuf::from(r"C:\Program Files")),
            program_files_x86: env_path("ProgramFiles(x86)")
                .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)")),
            program_data: env_path("ProgramData").unwrap_or_else(|| PathBuf::from(r"C:\ProgramData")),
            local_low: user_profile.join(r"AppData\LocalLow"),
            documents: dirs::document_dir(),
            desktop: dirs::desktop_dir(),
            downloads: dirs::download_dir(),
            pictures: dirs::picture_dir(),
            videos: dirs::video_dir(),
            music: dirs::audio_dir(),
            public: dirs::public_dir(),
            windows,
            system_drive,
            user_profile,
            local_app_data,
            roaming_app_data,
            temp,
        }
    }
}

/// Fixed drives (C:\, D:\, ...) that currently exist.
pub fn fixed_drive_roots() -> Vec<PathBuf> {
    (b'C'..=b'Z')
        .map(|c| PathBuf::from(format!("{}:\\", c as char)))
        .filter(|p| p.exists())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_case_separators_and_prefixes() {
        assert_eq!(normalize_str(r"C:/Games/Steam/"), r"c:\games\steam");
        assert_eq!(normalize_str(r"\\?\C:\Games"), r"c:\games");
        assert_eq!(normalize_str(r"\\?\UNC\server\share\x"), r"\\server\share\x");
    }

    #[test]
    fn resolves_dot_segments_lexically() {
        assert_eq!(normalize_str(r"C:\Temp\..\Games\.\X"), r"c:\games\x");
        assert_eq!(normalize_str(r"C:\..\..\Windows"), r"c:\windows");
    }

    #[test]
    fn strips_trailing_dots_and_spaces() {
        assert_eq!(normalize_str(r"C:\Games.\Steam \x"), r"c:\games\steam\x");
    }

    #[test]
    fn containment_requires_segment_boundary() {
        assert!(is_within(r"c:\games\x", r"c:\games"));
        assert!(is_within(r"c:\games", r"c:\games"));
        assert!(!is_within(r"c:\gamesx\y", r"c:\games"));
        assert!(is_within(r"c:\anything", "c:"));
        assert!(!is_within(r"c:\x", ""));
    }
}
