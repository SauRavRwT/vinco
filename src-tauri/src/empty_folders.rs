//! Empty folders.
//!
//! A folder counts as empty when its whole tree holds nothing but folders.
//! Three places are searched:
//!
//! * **temporary locations** — untouched for a day: GREEN;
//! * **AppData** (only the folders directly below `Local`, `Local\Programs` and
//!   `Roaming`) — untouched for a month and not named like any installed
//!   program: YELLOW, because some programs expect their folder to exist;
//! * **the user folder** (Documents, Desktop, Downloads, Pictures, Videos, Music
//!   and other folders of the profile) — untouched for a week: YELLOW, because
//!   only the user knows whether a folder is still wanted. Hidden folders,
//!   programs, development projects and cloud-synced folders are left out.
//!
//! Anything that cannot be read, is a link or is protected counts as content.
//! Removal uses `RemoveDirectory` only, which Windows refuses for a folder that
//! holds anything, so a file created at the last moment is never lost.

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

use crate::known_lists as kl;
use crate::paths::{self, KnownDirs};
use crate::registry_cleaner::protected_name;
use crate::safety_manager::{is_cloud_placeholder, is_reparse_point, is_system_file, SafetyManager};

pub const TEMP_MIN_AGE: Duration = Duration::from_secs(24 * 3600);
pub const APP_MIN_AGE: Duration = Duration::from_secs(30 * 86_400);
pub const USER_MIN_AGE: Duration = Duration::from_secs(7 * 86_400);

const MAX_DEPTH: usize = 32;
const MAX_DIRS: usize = 2000;
const SHARING_VIOLATION: i32 = 32;
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;

/// Folders in AppData that Windows or shared components create and expect.
const RESERVED_APP_FOLDERS: &[&str] = &[
    "microsoft", "packages", "programs", "common", "temp", "tmp", "low", "history", "temporary internet files",
    "application data", "virtualstore", "crashdumps", "dbg", "connecteddevicesplatform", "comms", "publishers",
    "placeholdertilelogofolder", "peerdistrepub", "diagnostics", "elevateddiagnostics", "tiledatalayer",
    "identities", "media center programs", "package cache", "assembly", "deployment", "apps", "speech", "network",
    "windows", "windowsapps", "identitynexusintegration", "toastnotificationmanagercompat", "grouppolicy",
    "fonts", "backup", "sandbox",
];

/// Low-integrity temp folder that Windows creates once per user.
const RESERVED_TEMP_FOLDERS: &[&str] = &["low"];

/// Folders in the user folder that Windows and common programs create and expect.
const RESERVED_USER_FOLDERS: &[&str] = &[
    "appdata", "camera roll", "saved pictures", "screenshots", "screen recordings", "captures", "playlists", "sound recordings",
    "custom office templates", "outlook files", "onenote notebooks", "powershell", "windowspowershell",
    "fax", "scanned documents", "my data sources", "intelgraphicsprofiles", "microsoftedgebackups",
    "node_modules", "scoop", "go", "miniconda3", "anaconda3", "miniforge3",
];

/// Cloud folders: removing a folder there also removes it on other devices.
const SYNCED_FOLDER_PREFIXES: &[&str] =
    &["onedrive", "dropbox", "google drive", "googledrive", "my drive", "icloud", "nextcloud", "owncloud", "syncthing", "megasync", "box sync", "pcloud", "proton drive"];
const SYNCED_FOLDERS: &[&str] = &["box", "mega", "sync"];

/// Entries that show that a folder is a program or a development project, where
/// an empty folder may well have a purpose.
const PROJECT_ENTRIES: &[&str] = &[
    "package.json", "cargo.toml", "go.mod", "pyproject.toml", "setup.py", "requirements.txt", "pyvenv.cfg", "conda-meta",
    "cmakelists.txt", "makefile", "dockerfile", "pom.xml", "build.gradle", "build.gradle.kts", "composer.json", "gemfile",
    "pubspec.yaml", "node_modules",
];
const PROJECT_EXTENSIONS: &[&str] = &["exe", "dll", "sln", "slnx", "csproj", "vcxproj", "uproject"];

/// Words that say nothing about which program a folder belongs to.
const GENERIC_WORDS: &[&str] = &[
    "corporation", "corp", "software", "technologies", "technology", "limited", "gmbh", "company", "inc", "ltd", "llc",
    "the", "for", "and", "with", "tools", "tool", "studio", "app", "apps", "data", "cache", "update", "updater",
    "client", "desktop", "windows", "microsoft", "version", "service", "services", "runtime", "edition", "user",
    "common", "files", "program", "programs", "x64", "x86", "64bit", "32bit", "bit",
];

#[derive(Clone, Debug)]
pub struct TempRoot {
    pub path: PathBuf,
    pub requires_admin: bool,
}

/// Where to look. Built for the real machine by [`Sources::system`] and by hand in tests.
#[derive(Clone, Debug, Default)]
pub struct Sources {
    pub temp_roots: Vec<TempRoot>,
    pub app_roots: Vec<PathBuf>,
    /// Personal folders such as Documents.
    pub user_roots: Vec<PathBuf>,
    /// The profile folder; searched for folders outside the personal ones.
    pub profile: Option<PathBuf>,
    /// Names of installed programs. When empty, AppData is not searched: without
    /// them nothing can be said about who owns a folder.
    pub installed: Vec<String>,
}

impl Sources {
    pub fn system(k: &KnownDirs) -> Self {
        let mut temp_roots = vec![
            TempRoot { path: k.temp.clone(), requires_admin: false },
            TempRoot { path: k.windows.join("Temp"), requires_admin: true },
        ];
        temp_roots.extend(crate::junk_scanner::uwp_temp_dirs(k).into_iter().map(|path| TempRoot { path, requires_admin: false }));
        Sources {
            temp_roots,
            app_roots: vec![k.local_app_data.clone(), k.local_app_data.join("Programs"), k.roaming_app_data.clone()],
            user_roots: user_roots(k),
            profile: Some(k.user_profile.clone()),
            installed: installed_names(k),
        }
    }
}

/// The personal folders, wherever the user moved them. Synced folders are left
/// out, and so is a location that is a whole drive or holds the profile or Windows.
fn user_roots(k: &KnownDirs) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for dir in [&k.documents, &k.desktop, &k.downloads, &k.pictures, &k.videos, &k.music].into_iter().flatten() {
        let norm = paths::normalize(dir);
        let too_broad = dir.parent().is_none()
            || [&k.user_profile, &k.windows, &k.program_files, &k.program_files_x86, &k.program_data]
                .iter()
                .any(|p| paths::is_within(&paths::normalize(p), &norm));
        if !too_broad && !norm.split('\\').any(is_synced) && !out.iter().any(|o| paths::normalize(o) == norm) {
            out.push(dir.clone());
        }
    }
    out
}

/// `name` must be lower-case.
fn is_synced(name: &str) -> bool {
    SYNCED_FOLDERS.contains(&name) || SYNCED_FOLDER_PREFIXES.iter().any(|p| name.starts_with(p))
}

/// Folders of the user folder that are not looked into.
fn skip_user_folder(dir: &Path, meta: &std::fs::Metadata) -> bool {
    let name = name_of(dir).to_lowercase();
    name.starts_with('.')
        || meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
        || RESERVED_USER_FOLDERS.contains(&name.as_str())
        || is_synced(&name)
        || protected_name(&name)
}

/// Whether an entry shows that its folder is a program or a project.
fn marks_project(entry: &std::fs::DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy().to_lowercase();
    // ".git", ".vscode", ".venv", ".editorconfig", …
    name.starts_with('.')
        || PROJECT_ENTRIES.contains(&name.as_str())
        || Path::new(&name).extension().and_then(|e| e.to_str()).is_some_and(|e| PROJECT_EXTENSIONS.contains(&e))
}

/// Where an empty folder was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Temp,
    AppData,
    User,
}

#[derive(Clone, Debug)]
pub struct EmptyFolder {
    pub path: PathBuf,
    pub root: PathBuf,
    /// Newest modification time of the folder and the folders inside it.
    pub newest: SystemTime,
    pub place: Place,
    pub requires_admin: bool,
}

/// An empty tree: its folders (inner ones first) and the newest modification time.
pub struct EmptyTree {
    dirs: Vec<PathBuf>,
    pub newest: SystemTime,
}

/// Names of installed programs, their publishers and their folders.
fn installed_names(k: &KnownDirs) -> Vec<String> {
    let mut out = Vec::new();
    for (hive, path) in [
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        let Ok(list) = RegKey::predef(hive).open_subkey(path) else { continue };
        for id in list.enum_keys().flatten() {
            let Ok(app) = list.open_subkey(&id) else { continue };
            if !id.starts_with('{') {
                out.push(id);
            }
            out.extend(["DisplayName", "Publisher"].iter().filter_map(|v| app.get_value::<String, _>(v).ok()));
            if let Ok(dir) = app.get_value::<String, _>("InstallLocation") {
                out.extend(Path::new(dir.trim_matches('"')).file_name().map(|n| n.to_string_lossy().to_string()));
            }
        }
    }
    if out.is_empty() {
        return out;
    }
    for dir in [k.program_files.clone(), k.program_files_x86.clone(), k.local_app_data.join("Packages")] {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        out.extend(rd.flatten().map(|e| e.file_name().to_string_lossy().split('_').next().unwrap_or_default().to_string()));
    }
    out
}

fn words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && !GENERIC_WORDS.contains(w))
        .map(String::from)
        .collect()
}

fn squash(name: &str) -> String {
    name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Whether a folder may belong to an installed program. Errs on the side of yes.
fn may_be_installed(folder: &str, installed: &[String]) -> bool {
    let whole = squash(folder);
    if whole.chars().count() < 3 {
        return true;
    }
    let parts = words(folder);
    installed.iter().any(|name| {
        let other = squash(name);
        let other_words = words(name);
        other.contains(&whole)
            || (other.chars().count() >= 4 && whole.contains(&other))
            || parts.iter().any(|w| other_words.contains(w))
            || other_words.iter().any(|w| w.chars().count() >= 5 && whole.contains(w.as_str()))
    })
}

/// A folder that can be looked into: not a link, a system folder or a cloud placeholder.
fn plain_dir(meta: &std::fs::Metadata) -> bool {
    meta.is_dir() && !is_reparse_point(meta) && !is_system_file(meta) && !is_cloud_placeholder(meta)
}

/// Returns the tree below `dir` when it is empty. Otherwise `None`; the largest
/// empty trees inside it are then added to `found`, when wanted. `user` applies
/// the stricter rules for the user folder.
fn visit(dir: &Path, root: &Path, depth: usize, user: bool, safety: &SafetyManager, cancel: &AtomicBool, found: &mut Option<&mut Vec<EmptyTree>>) -> Option<EmptyTree> {
    if cancel.load(Ordering::Relaxed) || depth > MAX_DEPTH {
        return None;
    }
    let meta = std::fs::symlink_metadata(dir).ok()?;
    // Checked for the contents of a root only; the root itself is never offered.
    if !plain_dir(&meta) || (user && depth > 0 && skip_user_folder(dir, &meta)) || (depth > 0 && safety.empty_folder_block(dir, root).is_some()) {
        return None;
    }
    let mut newest = meta.modified().ok()?;
    let mut inner: Vec<EmptyTree> = Vec::new();
    let mut empty = true;
    let mut entries: Box<dyn Iterator<Item = std::io::Result<std::fs::DirEntry>>> = Box::new(std::fs::read_dir(dir).ok()?);
    if user && depth > 0 {
        let all: Vec<_> = entries.collect();
        if all.iter().flatten().any(marks_project) {
            return None;
        }
        entries = Box::new(all.into_iter());
    }
    for entry in entries {
        let child = match entry {
            Ok(e) if e.file_type().is_ok_and(|t| t.is_dir()) => visit(&e.path(), root, depth + 1, user, safety, cancel, found),
            _ => None,
        };
        match child {
            Some(t) => {
                newest = newest.max(t.newest);
                inner.push(t);
            }
            None => {
                empty = false;
                if found.is_none() {
                    return None;
                }
            }
        }
    }
    if empty && depth > 0 && inner.iter().map(|t| t.dirs.len()).sum::<usize>() < MAX_DIRS {
        let mut dirs: Vec<PathBuf> = inner.into_iter().flat_map(|t| t.dirs).collect();
        dirs.push(dir.to_path_buf());
        return Some(EmptyTree { dirs, newest });
    }
    if let Some(f) = found {
        f.extend(inner);
    }
    None
}

/// The empty tree at `path`, or `None` when it holds anything or is protected.
pub fn inspect(path: &Path, root: &Path, safety: &SafetyManager) -> Option<EmptyTree> {
    visit(path, root, 1, false, safety, &AtomicBool::new(false), &mut None)
}

fn untouched_for(t: SystemTime, min: Duration) -> bool {
    SystemTime::now().duration_since(t).is_ok_and(|age| age >= min)
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// Find empty folders in temporary locations and AppData. Reads only.
pub fn find(src: &Sources, safety: &SafetyManager, elevated: bool, cancel: &AtomicBool) -> Vec<EmptyFolder> {
    let mut out: Vec<EmptyFolder> = Vec::new();
    for r in &src.temp_roots {
        if r.requires_admin && !elevated {
            continue;
        }
        let mut trees = Vec::new();
        visit(&r.path, &r.path, 0, false, safety, cancel, &mut Some(&mut trees));
        for t in trees {
            let Some(path) = t.dirs.last().cloned() else { continue };
            if kl::contains(RESERVED_TEMP_FOLDERS, &name_of(&path).to_lowercase()) || !untouched_for(t.newest, TEMP_MIN_AGE) {
                continue;
            }
            out.push(EmptyFolder { path, root: r.path.clone(), newest: t.newest, place: Place::Temp, requires_admin: r.requires_admin });
        }
    }
    if src.installed.is_empty() {
        return out;
    }
    for root in &src.app_roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        for e in rd.flatten() {
            if cancel.load(Ordering::Relaxed) {
                return out;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if kl::contains(RESERVED_APP_FOLDERS, &name.to_lowercase()) || protected_name(&name) {
                continue;
            }
            let Some(t) = inspect(&e.path(), root, safety) else { continue };
            if untouched_for(t.newest, APP_MIN_AGE) && !may_be_installed(&name, &src.installed) {
                out.push(EmptyFolder { path: e.path(), root: root.clone(), newest: t.newest, place: Place::AppData, requires_admin: false });
            }
        }
    }
    out
}

/// Find empty folders in the user folder. Reads only.
pub fn find_in_user_folder(src: &Sources, safety: &SafetyManager, cancel: &AtomicBool) -> Vec<EmptyFolder> {
    let mut out = Vec::new();
    // Without a list of programs nothing can be said about folders directly in the profile.
    let profile = src.profile.as_ref().filter(|_| !src.installed.is_empty());
    for (root, is_profile) in src.user_roots.iter().map(|r| (r, false)).chain(profile.map(|p| (p, true))) {
        let mut trees = Vec::new();
        visit(root, root, 0, true, safety, cancel, &mut Some(&mut trees));
        for t in trees {
            let Some(path) = t.dirs.last().cloned() else { continue };
            if !untouched_for(t.newest, USER_MIN_AGE) {
                continue;
            }
            let top = path.strip_prefix(root).ok().and_then(|p| p.components().next()).map(|c| c.as_os_str().to_string_lossy().to_string());
            if is_profile && top.is_none_or(|n| may_be_installed(&n, &src.installed)) {
                continue;
            }
            out.push(EmptyFolder { path, root: root.clone(), newest: t.newest, place: Place::User, requires_admin: false });
        }
    }
    out
}

/// Remove an empty folder that a scan found. `newest` must be unchanged.
pub fn remove(path: &Path, root: &Path, newest: Option<i64>, safety: &SafetyManager) -> Result<(), String> {
    safety.validate_empty_folder(path, root)?;
    let tree = inspect(path, root, safety).ok_or("No longer empty")?;
    if crate::junk_scanner::unix(Some(tree.newest)) != newest {
        return Err("Changed since the scan".into());
    }
    for dir in &tree.dirs {
        // Fails when the folder holds anything, so this can never delete a file.
        std::fs::remove_dir(dir).map_err(|e| match e.raw_os_error() {
            Some(SHARING_VIOLATION) => "In use by a running program".to_string(),
            _ => format!("Windows did not remove it: {e}"),
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_of_installed_programs_are_recognized() {
        let installed: Vec<String> =
            ["Mozilla Firefox (x64 en-US)", "Mozilla Corporation", "7-Zip 24.08 (x64)", "Visual Studio Code", "Notepad++", "JetBrains s.r.o."].map(String::from).to_vec();
        for f in ["Mozilla", "firefox", "7-Zip", "JetBrains", "notepad++", "VisualStudio", "Firefox-updater", "VS"] {
            assert!(may_be_installed(f, &installed), "{f}");
        }
        for f in ["OldTool", "Contoso Software", "snyk-ls"] {
            assert!(!may_be_installed(f, &installed), "{f}");
        }
    }
}
