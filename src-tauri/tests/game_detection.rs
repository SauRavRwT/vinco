//! Game detection against mock launcher directories.

use std::fs;
use std::path::Path;

use vinco_lib::game_detector::*;

fn write(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

#[test]
fn steam_libraries_and_manifests() {
    let root = tempfile::tempdir().unwrap();
    let steam = root.path().join("Steam");
    let lib2 = root.path().join("SteamLibrary");
    let vdf = format!(
        "\"libraryfolders\"\n{{\n \"0\" {{ \"path\" \"{}\" }}\n \"1\" {{ \"path\" \"{}\" }}\n}}",
        steam.to_string_lossy().replace('\\', "\\\\"),
        lib2.to_string_lossy().replace('\\', "\\\\")
    );
    write(&steam.join(r"steamapps\libraryfolders.vdf"), &vdf);
    write(&steam.join(r"steamapps\appmanifest_10.acf"), r#""AppState" { "appid" "10" "name" "Counter-Strike" "installdir" "Half-Life" "SizeOnDisk" "500" }"#);
    write(&lib2.join(r"steamapps\appmanifest_20.acf"), r#""AppState" { "appid" "20" "name" "Mock Shooter" "installdir" "Mock Shooter" "SizeOnDisk" "900" }"#);
    write(&steam.join(r"steamapps\common\Half-Life\hl.exe"), "x");
    write(&lib2.join(r"steamapps\common\Mock Shooter\shooter.exe"), "x");
    write(&lib2.join(r"steamapps\common\Mock Shooter\EasyAntiCheat\EasyAntiCheat_EOS_Setup.exe"), "x");

    let (mut games, libs) = scan_steam(&steam);
    assert_eq!(libs.len(), 2, "both library folders found");
    games.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(games.len(), 2);
    assert_eq!(games[0].name, "Counter-Strike");
    assert_eq!(games[0].id, "steam:10");
    assert_eq!(games[0].size_bytes, Some(500));
    assert!(games[1].install_dir.ends_with(r"steamapps\common\Mock Shooter"));

    let mut shooter = games[1].clone();
    enrich(&mut shooter);
    assert!(shooter.anti_cheat.contains(&"Easy Anti-Cheat".to_string()));
    assert!(shooter.services.iter().any(|s| s == "EasyAntiCheat_EOS"));
    assert!(shooter.services.iter().any(|s| s == "Steam Client Service"));
    assert!(shooter.executables.iter().any(|e| e == "shooter.exe"));
}

#[test]
fn epic_manifests() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("Fortnite");
    fs::create_dir_all(&game).unwrap();
    write(
        &dir.path().join(r"Manifests\ABC.item"),
        &serde_json::json!({
            "DisplayName": "Fortnite",
            "InstallLocation": game.to_string_lossy(),
            "InstallSize": 1234u64,
            "AppName": "Fortnite"
        })
        .to_string(),
    );
    write(&dir.path().join(r"Manifests\broken.item"), "{ nope");
    let games = scan_epic_manifests(&dir.path().join("Manifests"));
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].name, "Fortnite");
    assert_eq!(games[0].launcher, Launcher::Epic);
    assert_eq!(games[0].size_bytes, Some(1234));
}

#[test]
fn riot_metadata() {
    let dir = tempfile::tempdir().unwrap();
    write(
        &dir.path().join(r"valorant.live\valorant.live.product_settings.yaml"),
        "product_install_full_path: \"C:/Riot Games/VALORANT/live\"\nproduct_install_root: \"C:/Riot Games\"\n",
    );
    write(&dir.path().join(r"riot_client\riot_client.product_settings.yaml"), "product_install_full_path: \"C:/Riot Games/Riot Client\"\n");
    let games = scan_riot_metadata(dir.path());
    assert_eq!(games.len(), 1, "the Riot Client itself is not a game");
    assert_eq!(games[0].name, "VALORANT");
    assert_eq!(games[0].install_dir, r"C:\Riot Games\VALORANT\live");
}

#[test]
fn xbox_gaming_root_and_folders() {
    let drive = tempfile::tempdir().unwrap();
    let mut bytes = b"RGBX".to_vec();
    bytes.extend_from_slice(&1u32.to_le_bytes());
    for c in "MyXbox".encode_utf16() {
        bytes.extend_from_slice(&c.to_le_bytes());
    }
    bytes.extend_from_slice(&[0, 0]);
    fs::write(drive.path().join(".GamingRoot"), bytes).unwrap();
    fs::create_dir_all(drive.path().join(r"MyXbox\Halo Infinite\Content")).unwrap();
    fs::create_dir_all(drive.path().join(r"XboxGames\Forza Horizon 5\Content")).unwrap();
    let mut names: Vec<String> = scan_xbox_drive(drive.path()).into_iter().map(|g| g.name).collect();
    names.sort();
    assert_eq!(names, vec!["Forza Horizon 5".to_string(), "Halo Infinite".to_string()]);
}

#[test]
fn common_directories() {
    let drive = tempfile::tempdir().unwrap();
    fs::create_dir_all(drive.path().join(r"Games\Indie Game")).unwrap();
    fs::create_dir_all(drive.path().join(r"Riot Games\League of Legends")).unwrap();
    fs::create_dir_all(drive.path().join(r"Riot Games\Riot Client")).unwrap();
    let games = scan_common_dirs(drive.path());
    let names: Vec<&str> = games.iter().map(|g| g.name.as_str()).collect();
    assert!(names.contains(&"Indie Game"));
    assert!(names.contains(&"League of Legends"));
    assert!(!names.contains(&"Riot Client"), "launchers are not games");
}

#[test]
fn real_system_detection_runs_without_errors() {
    // Read-only scan of this machine; must never panic.
    let r = detect_all();
    for g in &r.games {
        assert!(Path::new(&g.install_dir).exists());
        assert!(g.install_dir.len() > 3, "a drive root must never be a game folder");
    }
}
