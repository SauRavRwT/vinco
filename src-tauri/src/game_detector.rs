//! Installed game detection.
//!
//! Sources: Steam (`libraryfolders.vdf` + `appmanifest_*.acf`), Epic Games
//! (`*.item` manifests), Xbox / Microsoft Store / Game Pass (`.GamingRoot` and
//! `XboxGames` folders), GOG Galaxy, EA App, Ubisoft Connect, Battle.net,
//! Rockstar (registry + uninstall entries), Riot Client (`*.product_settings.yaml`)
//! and common game installation directories.
//!
//! Every parser is a pure function over a root path so it can be tested with
//! mock directories. Detection only *reads*; it never modifies launcher data.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::paths::{self, is_within, normalize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum Launcher {
    Steam,
    Epic,
    Xbox,
    Gog,
    Ea,
    Ubisoft,
    BattleNet,
    Riot,
    Rockstar,
    Other,
    Manual,
}

impl Launcher {
    pub fn slug(self) -> &'static str {
        match self {
            Launcher::Steam => "steam",
            Launcher::Epic => "epic",
            Launcher::Xbox => "xbox",
            Launcher::Gog => "gog",
            Launcher::Ea => "ea",
            Launcher::Ubisoft => "ubisoft",
            Launcher::BattleNet => "battlenet",
            Launcher::Riot => "riot",
            Launcher::Rockstar => "rockstar",
            Launcher::Other => "other",
            Launcher::Manual => "manual",
        }
    }

    pub fn display(self) -> &'static str {
        match self {
            Launcher::Steam => "Steam",
            Launcher::Epic => "Epic Games",
            Launcher::Xbox => "Xbox / Microsoft Store",
            Launcher::Gog => "GOG Galaxy",
            Launcher::Ea => "EA App",
            Launcher::Ubisoft => "Ubisoft Connect",
            Launcher::BattleNet => "Battle.net",
            Launcher::Riot => "Riot Client",
            Launcher::Rockstar => "Rockstar Games Launcher",
            Launcher::Other => "Other",
            Launcher::Manual => "Added manually",
        }
    }

    /// Windows services that belong to the launcher.
    pub fn services(self) -> &'static [&'static str] {
        match self {
            Launcher::Steam => &["Steam Client Service"],
            Launcher::Epic => &["EpicOnlineServices"],
            Launcher::Xbox => &["GamingServices", "GamingServicesNet", "XblAuthManager", "XblGameSave", "XboxNetApiSvc", "XboxGipSvc"],
            Launcher::Gog => &["GalaxyClientService", "GalaxyCommunication"],
            Launcher::Ea => &["EABackgroundService"],
            Launcher::Ubisoft => &["UbisoftConnectService"],
            Launcher::BattleNet => &["Battle.net Update Helper Svc"],
            Launcher::Riot => &["vgc", "vgk"],
            Launcher::Rockstar => &["Rockstar Service"],
            Launcher::Other | Launcher::Manual => &[],
        }
    }

    /// Background processes that belong to the launcher.
    pub fn processes(self) -> &'static [&'static str] {
        match self {
            Launcher::Steam => &["steam.exe", "steamwebhelper.exe", "steamservice.exe", "gameoverlayui.exe"],
            Launcher::Epic => &["EpicGamesLauncher.exe", "EpicWebHelper.exe", "EpicOnlineServicesUserHelper.exe"],
            Launcher::Xbox => &["XboxPcApp.exe", "GamingServices.exe", "GamingServicesNet.exe", "GameBar.exe"],
            Launcher::Gog => &["GalaxyClient.exe", "GalaxyClient Helper.exe", "GalaxyCommunication.exe"],
            Launcher::Ea => &["EADesktop.exe", "EABackgroundService.exe", "EACefSubProcess.exe"],
            Launcher::Ubisoft => &["upc.exe", "UbisoftConnect.exe", "UplayWebCore.exe"],
            Launcher::BattleNet => &["Battle.net.exe", "Agent.exe"],
            Launcher::Riot => &["RiotClientServices.exe", "RiotClientUx.exe", "vgc.exe", "vgtray.exe"],
            Launcher::Rockstar => &["Launcher.exe", "RockstarService.exe", "SocialClubHelper.exe"],
            Launcher::Other | Launcher::Manual => &[],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DetectedGame {
    pub id: String,
    pub name: String,
    pub install_dir: String,
    pub launcher: Launcher,
    pub launcher_name: String,
    pub size_bytes: Option<u64>,
    pub executables: Vec<String>,
    pub anti_cheat: Vec<String>,
    pub services: Vec<String>,
    pub processes: Vec<String>,
    pub source: String,
    pub manual: bool,
}

impl DetectedGame {
    pub fn new(launcher: Launcher, key: &str, name: &str, dir: &Path, size: Option<u64>, source: &str) -> Self {
        DetectedGame {
            id: format!("{}:{}", launcher.slug(), key.to_lowercase()),
            name: name.trim().to_string(),
            install_dir: dir.to_string_lossy().trim_end_matches(['\\', '/']).replace('/', "\\"),
            launcher,
            launcher_name: launcher.display().to_string(),
            size_bytes: size,
            executables: Vec::new(),
            anti_cheat: Vec::new(),
            services: launcher.services().iter().map(|s| s.to_string()).collect(),
            processes: launcher.processes().iter().map(|s| s.to_string()).collect(),
            source: source.to_string(),
            manual: launcher == Launcher::Manual,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LauncherInfo {
    pub launcher: Launcher,
    pub name: String,
    pub install_dir: Option<String>,
    pub data_dirs: Vec<String>,
    pub services: Vec<String>,
    pub processes: Vec<String>,
}

impl LauncherInfo {
    fn new(l: Launcher, install: Option<PathBuf>, data: Vec<PathBuf>) -> Self {
        LauncherInfo {
            launcher: l,
            name: l.display().into(),
            install_dir: install.map(|p| p.to_string_lossy().replace('/', "\\")),
            data_dirs: data.into_iter().map(|p| p.to_string_lossy().replace('/', "\\")).collect(),
            services: l.services().iter().map(|s| s.to_string()).collect(),
            processes: l.processes().iter().map(|s| s.to_string()).collect(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct DetectionResult {
    pub games: Vec<DetectedGame>,
    pub launchers: Vec<LauncherInfo>,
    pub warnings: Vec<String>,
    pub scanned_at: String,
}

// VDF (Valve KeyValues) parser

#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Obj(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Vdf::Str(_) => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Vdf::Str(s) => Some(s),
            Vdf::Obj(_) => None,
        }
    }
    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Obj(items) => items,
            Vdf::Str(_) => &[],
        }
    }
}

enum Tok {
    Str(String),
    Open,
    Close,
}

fn tokenize(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => out.push(Tok::Open),
            '}' => out.push(Tok::Close),
            '"' => {
                let mut s = String::new();
                while let Some(ch) = chars.next() {
                    match ch {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(o) => s.push(o),
                            None => break,
                        },
                        o => s.push(o),
                    }
                }
                out.push(Tok::Str(s));
            }
            '/' if chars.peek() == Some(&'/') => {
                for ch in chars.by_ref() {
                    if ch == '\n' {
                        break;
                    }
                }
            }
            c if c.is_whitespace() => {}
            _ => {
                // Unquoted token.
                let mut s = String::from(c);
                while let Some(&ch) = chars.peek() {
                    if ch.is_whitespace() || ch == '{' || ch == '}' || ch == '"' {
                        break;
                    }
                    s.push(ch);
                    chars.next();
                }
                out.push(Tok::Str(s));
            }
        }
    }
    out
}

fn parse_obj(toks: &[Tok], pos: &mut usize, depth: usize) -> Vec<(String, Vdf)> {
    let mut items = Vec::new();
    while *pos < toks.len() {
        match &toks[*pos] {
            Tok::Close => {
                *pos += 1;
                return items;
            }
            Tok::Open => {
                // Stray brace: skip.
                *pos += 1;
            }
            Tok::Str(k) => {
                let key = k.clone();
                *pos += 1;
                match toks.get(*pos) {
                    Some(Tok::Str(v)) => {
                        items.push((key, Vdf::Str(v.clone())));
                        *pos += 1;
                    }
                    Some(Tok::Open) if depth < 64 => {
                        *pos += 1;
                        let child = parse_obj(toks, pos, depth + 1);
                        items.push((key, Vdf::Obj(child)));
                    }
                    _ => return items,
                }
            }
        }
    }
    items
}

pub fn parse_vdf(text: &str) -> Vdf {
    let toks = tokenize(text);
    let mut pos = 0;
    Vdf::Obj(parse_obj(&toks, &mut pos, 0))
}

// Steam

/// Library folder paths from `libraryfolders.vdf` (new and legacy formats).
pub fn parse_steam_libraryfolders(text: &str) -> Vec<PathBuf> {
    let root = parse_vdf(text);
    let lf = root.get("libraryfolders").or_else(|| root.get("LibraryFolders"));
    let mut out = Vec::new();
    if let Some(lf) = lf {
        for (k, v) in lf.entries() {
            if !k.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            match v {
                Vdf::Str(p) => out.push(PathBuf::from(p)),
                Vdf::Obj(_) => {
                    if let Some(p) = v.get("path").and_then(|p| p.as_str()) {
                        out.push(PathBuf::from(p));
                    }
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct SteamApp {
    pub appid: String,
    pub name: String,
    pub installdir: String,
    pub size: Option<u64>,
}

pub fn parse_steam_appmanifest(text: &str) -> Option<SteamApp> {
    let root = parse_vdf(text);
    let st = root.get("AppState")?;
    Some(SteamApp {
        appid: st.get("appid")?.as_str()?.to_string(),
        name: st.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        installdir: st.get("installdir")?.as_str()?.to_string(),
        size: st.get("SizeOnDisk").and_then(|v| v.as_str()).and_then(|s| s.parse().ok()),
    })
}

/// Scan a Steam installation: returns games and the library folders found.
pub fn scan_steam(steam_root: &Path) -> (Vec<DetectedGame>, Vec<PathBuf>) {
    let mut libraries = vec![steam_root.to_path_buf()];
    if let Ok(text) = std::fs::read_to_string(steam_root.join(r"steamapps\libraryfolders.vdf")) {
        libraries.extend(parse_steam_libraryfolders(&text));
    }
    let mut seen = HashSet::new();
    libraries.retain(|l| seen.insert(normalize(l)));

    let mut games = Vec::new();
    for lib in &libraries {
        let steamapps = lib.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&steamapps) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
            let Some(app) = parse_steam_appmanifest(&text) else { continue };
            let dir = steamapps.join("common").join(&app.installdir);
            let display = if app.name.is_empty() { app.installdir.clone() } else { app.name.clone() };
            games.push(DetectedGame::new(Launcher::Steam, &app.appid, &display, &dir, app.size, "Steam app manifest"));
        }
    }
    (games, libraries)
}

// Epic Games

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EpicItem {
    display_name: Option<String>,
    install_location: Option<String>,
    install_size: Option<u64>,
    app_name: Option<String>,
    #[serde(default)]
    b_is_incomplete_install: bool,
}

pub fn scan_epic_manifests(manifest_dir: &Path) -> Vec<DetectedGame> {
    let mut games = Vec::new();
    let Ok(rd) = std::fs::read_dir(manifest_dir) else { return games };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()).map(|x| x.eq_ignore_ascii_case("item")) != Some(true) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let Ok(item) = serde_json::from_str::<EpicItem>(&text) else { continue };
        let (Some(loc), Some(app)) = (item.install_location, item.app_name.clone()) else { continue };
        if loc.trim().is_empty() {
            continue;
        }
        let name = item.display_name.unwrap_or_else(|| app.clone());
        let mut g = DetectedGame::new(Launcher::Epic, &app, &name, Path::new(&loc), item.install_size, "Epic Games manifest");
        if item.b_is_incomplete_install {
            g.source = "Epic Games manifest (incomplete install)".into();
        }
        games.push(g);
    }
    games
}

// Riot Client

/// Parses `*.product_settings.yaml` files under `ProgramData\Riot Games\Metadata`.
pub fn scan_riot_metadata(metadata_dir: &Path) -> Vec<DetectedGame> {
    let mut games = Vec::new();
    for e in WalkDir::new(metadata_dir).max_depth(2).into_iter().flatten() {
        let fname = e.file_name().to_string_lossy().to_lowercase();
        if !fname.ends_with(".product_settings.yaml") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
        let Some(path) = text.lines().find_map(|l| {
            let l = l.trim();
            l.strip_prefix("product_install_full_path:")
                .map(|v| v.trim().trim_matches(['"', '\'']).to_string())
        }) else {
            continue;
        };
        let product = fname.trim_end_matches(".product_settings.yaml").to_string();
        let base = product.split('.').next().unwrap_or(&product);
        let name = match base {
            "valorant" => "VALORANT".to_string(),
            "league_of_legends" => "League of Legends".to_string(),
            "bacon" => "Legends of Runeterra".to_string(),
            "lion" => "2XKO".to_string(),
            "teamfighttactics" => "Teamfight Tactics".to_string(),
            other => other.replace('_', " "),
        };
        if base == "riot_client" {
            continue;
        }
        games.push(DetectedGame::new(Launcher::Riot, &product, &name, Path::new(&path), None, "Riot Client metadata"));
    }
    games
}

// Xbox / Microsoft Store / Game Pass

/// Parse a `.GamingRoot` file: an `RGBX` header followed by UTF-16 folder names
/// relative to the drive root.
pub fn parse_gaming_root(bytes: &[u8]) -> Vec<String> {
    if bytes.len() < 8 || &bytes[0..4] != b"RGBX" {
        return Vec::new();
    }
    let words: Vec<u16> = bytes[8..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    words
        .split(|w| *w == 0)
        .filter_map(|s| String::from_utf16(s).ok())
        .map(|s| s.trim().trim_start_matches(['\\', '/']).to_string())
        .filter(|s| !s.is_empty() && s.chars().all(|c| !c.is_control()))
        .collect()
}

/// Xbox game folders on a drive: names from `.GamingRoot` plus the default `XboxGames`.
pub fn scan_xbox_drive(drive_root: &Path) -> Vec<DetectedGame> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(bytes) = std::fs::read(drive_root.join(".GamingRoot")) {
        for rel in parse_gaming_root(&bytes) {
            roots.push(drive_root.join(rel));
        }
    }
    roots.push(drive_root.join("XboxGames"));
    let mut seen = HashSet::new();
    let mut games = Vec::new();
    for r in roots {
        if !seen.insert(normalize(&r)) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&r) else { continue };
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name.eq_ignore_ascii_case("GameSave") {
                continue;
            }
            games.push(DetectedGame::new(Launcher::Xbox, &normalize(&e.path()), &name, &e.path(), None, "Xbox games folder"));
        }
    }
    games
}

// Common directories

/// Sub-folders of well-known game library folders on a drive.
pub fn scan_common_dirs(drive_root: &Path) -> Vec<DetectedGame> {
    let candidates: &[(&str, Launcher)] = &[
        ("Games", Launcher::Other),
        (r"Program Files\Epic Games", Launcher::Epic),
        ("Epic Games", Launcher::Epic),
        ("Riot Games", Launcher::Riot),
        ("GOG Games", Launcher::Gog),
        (r"Program Files (x86)\GOG Galaxy\Games", Launcher::Gog),
        (r"Program Files\EA Games", Launcher::Ea),
        (r"Program Files (x86)\Origin Games", Launcher::Ea),
        (r"Program Files\Rockstar Games", Launcher::Rockstar),
        (r"Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games", Launcher::Ubisoft),
        (r"Program Files\Ubisoft\Ubisoft Game Launcher\games", Launcher::Ubisoft),
        ("SteamLibrary", Launcher::Steam),
    ];
    let skip = [
        "launcher", "riot client", "ea desktop", "directxredist", "steamworks shared", "social club",
        "steamapps", "_commonredist", "vcredist", "redist", "directx",
    ];
    let mut out = Vec::new();
    for (rel, launcher) in candidates {
        let dir = drive_root.join(rel);
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || skip.contains(&name.to_lowercase().as_str()) {
                continue;
            }
            out.push(DetectedGame::new(*launcher, &normalize(&e.path()), &name, &e.path(), None, "Common game folder"));
        }
    }
    out
}

// Enrichment

/// Look inside a game folder (shallowly) for executables and anti-cheat components.
pub fn enrich(game: &mut DetectedGame) {
    let dir = Path::new(&game.install_dir);
    let mut exes = Vec::new();
    let mut ac: Vec<String> = Vec::new();
    let mut seen = 0usize;
    for e in WalkDir::new(dir).max_depth(3).follow_links(false).into_iter().flatten() {
        seen += 1;
        if seen > 4000 {
            break;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let lower = name.to_lowercase();
        if lower.contains("easyanticheat") || lower == "eac" {
            ac.push("Easy Anti-Cheat".into());
        } else if lower.contains("battleye") || lower.starts_with("beservice") {
            ac.push("BattlEye".into());
        } else if lower.contains("punkbuster") || lower.starts_with("pnkbstr") {
            ac.push("PunkBuster".into());
        } else if lower.contains("xigncode") {
            ac.push("XIGNCODE3".into());
        } else if lower.contains("gameguard") {
            ac.push("nProtect GameGuard".into());
        } else if lower.contains("equ8") {
            ac.push("EQU8".into());
        }
        if e.file_type().is_file() && lower.ends_with(".exe") && e.depth() <= 2 && exes.len() < 12 {
            let skip = ["unins", "setup", "crash", "redist", "vc_redist", "dxsetup", "dotnet", "report", "installer"];
            if !skip.iter().any(|s| lower.contains(s)) {
                exes.push(name);
            }
        }
    }
    if game.launcher == Launcher::Riot {
        ac.push("Riot Vanguard".into());
    }
    ac.sort();
    ac.dedup();
    for a in &ac {
        let (svc, procs): (&[&str], &[&str]) = match a.as_str() {
            "Easy Anti-Cheat" => (&["EasyAntiCheat", "EasyAntiCheat_EOS"], &["EasyAntiCheat.exe", "EasyAntiCheat_EOS.exe"]),
            "BattlEye" => (&["BEService"], &["BEService.exe", "BEService_x64.exe"]),
            "PunkBuster" => (&["PnkBstrA", "PnkBstrB"], &["PnkBstrA.exe", "PnkBstrB.exe"]),
            "Riot Vanguard" => (&["vgc", "vgk"], &["vgc.exe", "vgtray.exe"]),
            _ => (&[], &[]),
        };
        for s in svc {
            if !game.services.iter().any(|x| x.eq_ignore_ascii_case(s)) {
                game.services.push(s.to_string());
            }
        }
        for p in procs {
            if !game.processes.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                game.processes.push(p.to_string());
            }
        }
    }
    for e in &exes {
        if !game.processes.iter().any(|x| x.eq_ignore_ascii_case(e)) {
            game.processes.push(e.clone());
        }
    }
    game.executables = exes;
    game.anti_cheat = ac;
}

/// Total size of a folder (does not follow links). Used on demand.
pub fn dir_size(dir: &Path) -> u64 {
    WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Remove duplicates and games nested inside another game's folder. Earlier
/// entries (more authoritative sources) win.
pub fn dedupe(games: Vec<DetectedGame>) -> Vec<DetectedGame> {
    let mut out: Vec<DetectedGame> = Vec::new();
    for g in games {
        let n = paths::normalize_str(&g.install_dir);
        if n.is_empty() || n.len() <= 3 {
            continue; // never treat a drive root as a game folder
        }
        // Heuristic sources (folder names, uninstall entries) are less precise
        // than launcher manifests: drop them when they overlap a known game in
        // either direction (e.g. "VALORANT" vs. manifest path "VALORANT\live").
        let weak = matches!(g.source.as_str(), "Common game folder" | "Windows uninstall entry");
        let dup = out.iter().any(|o| {
            let on = paths::normalize_str(&o.install_dir);
            o.id == g.id || is_within(&n, &on) || (weak && is_within(&on, &n))
        });
        if dup {
            continue;
        }
        out.push(g);
    }
    out
}

// Registry-based sources (Windows)

mod reg {
    use super::*;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    pub fn read_str(root: &RegKey, path: &str, value: &str) -> Option<String> {
        root.open_subkey(path).ok()?.get_value::<String, _>(value).ok().filter(|s| !s.trim().is_empty())
    }

    pub fn hklm() -> RegKey {
        RegKey::predef(HKEY_LOCAL_MACHINE)
    }
    pub fn hkcu() -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER)
    }

    pub fn steam_root() -> Option<PathBuf> {
        read_str(&hkcu(), r"Software\Valve\Steam", "SteamPath")
            .or_else(|| read_str(&hklm(), r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"))
            .or_else(|| read_str(&hklm(), r"SOFTWARE\Valve\Steam", "InstallPath"))
            .map(|s| PathBuf::from(s.replace('/', "\\")))
    }

    /// Subkeys of `path` with the given value names read.
    pub fn subkeys_with(root: &RegKey, path: &str, values: &[&str]) -> Vec<(String, Vec<Option<String>>)> {
        let Ok(k) = root.open_subkey(path) else { return Vec::new() };
        k.enum_keys()
            .flatten()
            .filter_map(|name| {
                let sk = k.open_subkey(&name).ok()?;
                let vals = values.iter().map(|v| sk.get_value::<String, _>(v).ok()).collect();
                Some((name, vals))
            })
            .collect()
    }

    pub fn gog_games() -> Vec<DetectedGame> {
        let mut out = Vec::new();
        for path in [r"SOFTWARE\WOW6432Node\GOG.com\Games", r"SOFTWARE\GOG.com\Games"] {
            for (id, v) in subkeys_with(&hklm(), path, &["gameName", "path"]) {
                if let (Some(name), Some(dir)) = (&v[0], &v[1]) {
                    out.push(DetectedGame::new(Launcher::Gog, &id, name, Path::new(dir), None, "GOG registry"));
                }
            }
        }
        out
    }

    pub fn ubisoft_games() -> Vec<DetectedGame> {
        let mut out = Vec::new();
        for (id, v) in subkeys_with(&hklm(), r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs", &["InstallDir"]) {
            if let Some(dir) = &v[0] {
                let p = PathBuf::from(dir.replace('/', "\\"));
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| format!("Ubisoft game {id}"));
                out.push(DetectedGame::new(Launcher::Ubisoft, &id, &name, &p, None, "Ubisoft Connect registry"));
            }
        }
        out
    }

    pub fn ea_games() -> Vec<DetectedGame> {
        let mut out = Vec::new();
        for path in [r"SOFTWARE\WOW6432Node\EA Games", r"SOFTWARE\WOW6432Node\Electronic Arts", r"SOFTWARE\EA Games"] {
            for (name, v) in subkeys_with(&hklm(), path, &["Install Dir", "InstallDir"]) {
                if let Some(dir) = v[0].clone().or_else(|| v[1].clone()) {
                    out.push(DetectedGame::new(Launcher::Ea, &name, &name, Path::new(&dir), None, "EA registry"));
                }
            }
        }
        out
    }

    pub fn rockstar_games() -> Vec<DetectedGame> {
        let mut out = Vec::new();
        for (name, v) in subkeys_with(&hklm(), r"SOFTWARE\WOW6432Node\Rockstar Games", &["InstallFolder"]) {
            if name.eq_ignore_ascii_case("Launcher") || name.eq_ignore_ascii_case("Rockstar Games Social Club") {
                continue;
            }
            if let Some(dir) = &v[0] {
                out.push(DetectedGame::new(Launcher::Rockstar, &name, &name, Path::new(dir), None, "Rockstar registry"));
            }
        }
        out
    }

    /// Uninstall entries published by well-known game publishers.
    pub fn uninstall_games() -> Vec<DetectedGame> {
        let publishers: &[(&str, Launcher)] = &[
            ("electronic arts", Launcher::Ea),
            ("ubisoft", Launcher::Ubisoft),
            ("blizzard", Launcher::BattleNet),
            ("riot games", Launcher::Riot),
            ("rockstar games", Launcher::Rockstar),
            ("gog.com", Launcher::Gog),
            ("bethesda", Launcher::Other),
            ("cd projekt", Launcher::Other),
            ("valve", Launcher::Steam),
            ("epic games", Launcher::Epic),
            ("mojang", Launcher::Other),
            ("square enix", Launcher::Other),
            ("bandai namco", Launcher::Other),
            ("capcom", Launcher::Other),
        ];
        let skip_names = ["launcher", "battle.net", "ea app", "origin", "ubisoft connect", "riot client", "redistributable", "social club", "anti-cheat", "vanguard", "directx", "epic online services", "uplay"];
        let mut out = Vec::new();
        let roots = [
            (hklm(), r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
            (hklm(), r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
            (hkcu(), r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        ];
        for (root, path) in roots.iter() {
            for (key, v) in subkeys_with(root, path, &["DisplayName", "InstallLocation", "Publisher"]) {
                let (Some(name), Some(loc)) = (&v[0], &v[1]) else { continue };
                if loc.trim().is_empty() {
                    continue;
                }
                let publisher = v[2].clone().unwrap_or_default().to_lowercase();
                let lname = name.to_lowercase();
                let launcher = if key.starts_with("Steam App ") {
                    Some(Launcher::Steam)
                } else {
                    publishers.iter().find(|(p, _)| publisher.contains(p)).map(|(_, l)| *l)
                };
                let Some(l) = launcher else { continue };
                if lname == "steam" || skip_names.iter().any(|s| lname.contains(s)) {
                    continue;
                }
                out.push(DetectedGame::new(l, &key, name, Path::new(loc.trim_matches('"')), None, "Windows uninstall entry"));
            }
        }
        out
    }

    pub fn launcher_dirs() -> Vec<(Launcher, Option<PathBuf>)> {
        let mut out = Vec::new();
        out.push((Launcher::Steam, steam_root()));
        out.push((
            Launcher::Gog,
            read_str(&hklm(), r"SOFTWARE\WOW6432Node\GOG.com\GalaxyClient\paths", "client").map(PathBuf::from),
        ));
        out.push((
            Launcher::Ubisoft,
            read_str(&hklm(), r"SOFTWARE\WOW6432Node\Ubisoft\Launcher", "InstallDir").map(|s| PathBuf::from(s.replace('/', "\\"))),
        ));
        out.push((
            Launcher::Rockstar,
            read_str(&hklm(), r"SOFTWARE\WOW6432Node\Rockstar Games\Launcher", "InstallFolder").map(PathBuf::from),
        ));
        out
    }
}

// Full detection

pub fn detect_all() -> DetectionResult {
    let k = paths::KnownDirs::detect();
    let mut warnings = Vec::new();
    let mut games: Vec<DetectedGame> = Vec::new();
    let mut launchers: Vec<LauncherInfo> = Vec::new();

    // Steam
    let steam_root = reg::steam_root().or_else(|| {
        let d = k.program_files_x86.join("Steam");
        d.exists().then_some(d)
    });
    if let Some(root) = &steam_root {
        let (g, libs) = scan_steam(root);
        games.extend(g);
        let data: Vec<PathBuf> = libs.iter().map(|l| l.join("steamapps")).collect();
        launchers.push(LauncherInfo::new(Launcher::Steam, Some(root.clone()), data));
    }

    // Epic
    let epic_manifests = k.program_data.join(r"Epic\EpicGamesLauncher\Data\Manifests");
    if epic_manifests.exists() {
        games.extend(scan_epic_manifests(&epic_manifests));
        let install = [k.program_files_x86.join(r"Epic Games\Launcher"), k.program_files.join(r"Epic Games\Launcher")]
            .into_iter()
            .find(|p| p.exists());
        launchers.push(LauncherInfo::new(
            Launcher::Epic,
            install,
            vec![k.program_data.join("Epic"), k.local_app_data.join("EpicGamesLauncher")],
        ));
    }

    // Riot
    let riot_meta = k.program_data.join(r"Riot Games\Metadata");
    if riot_meta.exists() {
        games.extend(scan_riot_metadata(&riot_meta));
        let install = std::fs::read_to_string(k.program_data.join(r"Riot Games\RiotClientInstalls.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v.get("rc_default").and_then(|x| x.as_str()).map(|s| s.to_string()))
            .and_then(|exe| PathBuf::from(exe.replace('/', "\\")).parent().map(|p| p.to_path_buf()));
        launchers.push(LauncherInfo::new(Launcher::Riot, install, vec![k.program_data.join("Riot Games")]));
    }

    // Registry-based launchers
    games.extend(reg::gog_games());
    games.extend(reg::ubisoft_games());
    games.extend(reg::ea_games());
    games.extend(reg::rockstar_games());

    for (l, dir) in reg::launcher_dirs() {
        if l == Launcher::Steam {
            continue;
        }
        if let Some(d) = dir.filter(|d| d.exists()) {
            launchers.push(LauncherInfo::new(l, Some(d), Vec::new()));
        }
    }
    for (l, dir, data) in [
        (Launcher::Ea, k.program_files.join(r"Electronic Arts\EA Desktop"), vec![k.program_data.join("EA Desktop"), k.local_app_data.join("Electronic Arts")]),
        (Launcher::BattleNet, k.program_files_x86.join("Battle.net"), vec![k.program_data.join("Battle.net"), k.roaming_app_data.join("Battle.net")]),
        (Launcher::Xbox, k.program_files.join("WindowsApps"), vec![k.program_files.join("ModifiableWindowsApps")]),
    ] {
        if dir.exists() && !launchers.iter().any(|x| x.launcher == l) {
            launchers.push(LauncherInfo::new(l, Some(dir), data));
        }
    }

    // Xbox and common folders on every fixed drive
    for drive in paths::fixed_drive_roots() {
        games.extend(scan_xbox_drive(&drive));
    }
    games.extend(reg::uninstall_games());
    for drive in paths::fixed_drive_roots() {
        games.extend(scan_common_dirs(&drive));
    }

    let mut games = dedupe(games);
    games.retain(|g| {
        let exists = Path::new(&g.install_dir).exists();
        if !exists {
            warnings.push(format!("{}: installation folder not found ({})", g.name, paths::redact(&g.install_dir)));
        }
        exists
    });
    for g in games.iter_mut() {
        enrich(g);
    }
    games.sort_by_key(|g| g.name.to_lowercase());

    DetectionResult {
        games,
        launchers,
        warnings,
        scanned_at: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARY_VDF: &str = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"apps"
		{
			"228980"		"171635628"
		}
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
}
"#;

    #[test]
    fn parses_library_folders_new_and_legacy() {
        let libs = parse_steam_libraryfolders(LIBRARY_VDF);
        assert_eq!(libs, vec![PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"D:\SteamLibrary")]);
        let legacy = "\"LibraryFolders\"\n{\n \"TimeNextStatsReport\" \"123\"\n \"1\" \"E:\\\\Games\\\\Steam\"\n}";
        assert_eq!(parse_steam_libraryfolders(legacy), vec![PathBuf::from(r"E:\Games\Steam")]);
    }

    #[test]
    fn parses_app_manifest() {
        let acf = r#""AppState" { "appid" "570" "name" "Dota 2" "installdir" "dota 2 beta" "SizeOnDisk" "123456" }"#;
        let app = parse_steam_appmanifest(acf).unwrap();
        assert_eq!(app.appid, "570");
        assert_eq!(app.name, "Dota 2");
        assert_eq!(app.installdir, "dota 2 beta");
        assert_eq!(app.size, Some(123456));
        assert!(parse_steam_appmanifest("garbage {").is_none());
    }

    #[test]
    fn vdf_handles_comments_and_escapes() {
        let v = parse_vdf("// comment\n\"a\" { \"b\" \"x\\\"y\" }");
        assert_eq!(v.get("a").unwrap().get("b").unwrap().as_str(), Some("x\"y"));
    }

    #[test]
    fn gaming_root_parsing() {
        let mut bytes = b"RGBX".to_vec();
        bytes.extend_from_slice(&1u32.to_le_bytes());
        for c in "XboxGames".encode_utf16() {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
        bytes.extend_from_slice(&[0, 0]);
        assert_eq!(parse_gaming_root(&bytes), vec!["XboxGames".to_string()]);
        assert!(parse_gaming_root(b"nope").is_empty());
    }

    #[test]
    fn dedupe_drops_nested_and_drive_roots() {
        let a = DetectedGame::new(Launcher::Steam, "1", "A", Path::new(r"D:\Lib\common\A"), None, "t");
        let nested = DetectedGame::new(Launcher::Other, "2", "A sub", Path::new(r"D:\Lib\common\A\Sub"), None, "t");
        let root = DetectedGame::new(Launcher::Other, "3", "Root", Path::new(r"D:\"), None, "t");
        let b = DetectedGame::new(Launcher::Epic, "4", "B", Path::new(r"D:\Epic\B"), None, "t");
        let out = dedupe(vec![a, nested, root, b]);
        assert_eq!(out.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), vec!["A", "B"]);
    }

    #[test]
    fn dedupe_drops_heuristic_parent_folders() {
        let manifest = DetectedGame::new(Launcher::Riot, "valorant.live", "VALORANT", Path::new(r"C:\Riot Games\VALORANT\live"), None, "Riot Client metadata");
        let folder = DetectedGame::new(Launcher::Riot, "x", "VALORANT", Path::new(r"C:\Riot Games\VALORANT"), None, "Common game folder");
        let out = dedupe(vec![manifest, folder]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].install_dir, r"C:\Riot Games\VALORANT\live");
    }
}
