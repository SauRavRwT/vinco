//! Built-in protection lists. All names are lower-case and compared
//! case-insensitively. These lists are deliberately conservative: anything on
//! them can never be closed, stopped, disabled or deleted by this application.

/// Core Windows processes. Terminating any of these can crash or destabilize Windows.
pub const WINDOWS_SYSTEM_PROCESSES: &[&str] = &[
    "system", "system idle process", "idle", "registry", "secure system", "memory compression",
    "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe",
    "lsaiso.exe", "svchost.exe", "fontdrvhost.exe", "dwm.exe", "explorer.exe", "sihost.exe",
    "taskhostw.exe", "ctfmon.exe", "runtimebroker.exe", "searchhost.exe", "searchindexer.exe",
    "searchprotocolhost.exe", "searchfilterhost.exe", "startmenuexperiencehost.exe",
    "shellexperiencehost.exe", "shellhost.exe", "textinputhost.exe", "conhost.exe", "dllhost.exe",
    "spoolsv.exe", "audiodg.exe", "wmiprvse.exe", "wudfhost.exe", "dashost.exe",
    "applicationframehost.exe", "systemsettings.exe", "lockapp.exe", "logonui.exe", "userinit.exe",
    "vinco.exe", "wlanext.exe", "unsecapp.exe", "msdtc.exe", "sgrmbroker.exe",
    "trustedinstaller.exe", "tiworker.exe", "musnotification.exe", "musnotifyicon.exe",
    "usocoreworker.exe", "wuauclt.exe", "mousocoreworker.exe", "backgroundtaskhost.exe",
    "widgets.exe", "widgetservice.exe", "crossdeviceresume.exe", "phoneexperiencehost.exe",
    "useroobebroker.exe", "securityhealthsystray.exe", "consent.exe", "werfault.exe",
    "wermgr.exe", "compattelrunner.exe", "taskmgr.exe", "mpcopyaccelerator.exe",
    "aggregatorhost.exe", "midisrv.exe", "vmmem", "vmmemws", "vmcompute.exe",
];

/// Windows security components and well-known third-party security products.
pub const SECURITY_PROCESSES: &[&str] = &[
    "msmpeng.exe", "nissrv.exe", "mpdefendercoreservice.exe", "securityhealthservice.exe",
    "securityhealthsystray.exe", "securityhealthhost.exe", "mssense.exe", "sensecncproxy.exe",
    "senseir.exe", "sensendr.exe", "mpdlpservice.exe", "vinco.exe", "msseces.exe",
    "avp.exe", "avpui.exe", "ksde.exe", "ksdeui.exe", "avastsvc.exe", "avastui.exe", "avgsvc.exe",
    "avgui.exe", "ns.exe", "nortonsecurity.exe", "norton360.exe", "ccsvchst.exe", "mcshield.exe",
    "mfemms.exe", "mfevtps.exe", "modulecoreservice.exe", "bdagent.exe", "bdservicehost.exe",
    "vsserv.exe", "ekrn.exe", "egui.exe", "mbam.exe", "mbamservice.exe", "mbamtray.exe",
    "savservice.exe", "sophosui.exe", "sophoshealth.exe", "csfalconservice.exe",
    "csfalconcontainer.exe", "sentinelagent.exe", "sentinelservicehost.exe", "pccntmon.exe",
    "tmbmsrv.exe", "wrsa.exe", "zonealarm.exe", "fsorsp64.exe", "fshoster32.exe", "f-secure.exe",
    "cylancesvc.exe", "cb.exe", "repmgr.exe", "aswidsagent.exe", "hitmanpro.exe",
];

/// Substrings that identify security software by executable name or install path.
pub const SECURITY_KEYWORDS: &[&str] = &[
    "windows defender", "microsoft defender", "\\kaspersky", "\\avast", "\\avg\\", "\\norton",
    "\\mcafee", "\\bitdefender", "\\eset\\", "\\malwarebytes", "\\sophos", "\\crowdstrike",
    "\\sentinelone", "\\trend micro", "\\webroot", "\\f-secure", "\\panda security",
    "\\gdata", "\\g data", "\\comodo", "\\emsisoft", "\\zonealarm", "\\cylance", "\\carbon black",
];

/// Hardware driver helper processes. Closing them can break audio, graphics or input.
pub const DRIVER_PROCESSES: &[&str] = &[
    "nvdisplay.container.exe", "nvcontainer.exe", "nvsphelper64.exe", "nvidia web helper.exe",
    "nvidia share.exe", "nvidia overlay.exe", "nvbroadcast.container.exe", "nvcplui.exe",
    "amdrsserv.exe", "amdrssrcext.exe", "atiesrxx.exe", "atieclxx.exe", "radeonsoftware.exe",
    "amdow.exe", "amdfendrsr.exe", "igfxem.exe", "igfxcui.exe", "igfxtray.exe", "igfxhk.exe",
    "igfxext.exe", "intelcphdcpsvc.exe", "intelcphecisvc.exe", "igcc.exe", "igcctray.exe",
    "rtkaudioservice64.exe", "rtkauduservice64.exe", "rthdvcpl.exe", "ravbg64.exe",
    "nahimicsvc64.exe", "nahimicsvc32.exe", "wavessvc64.exe", "waveslib.exe", "dax3api.exe",
    "synaptics.exe", "syntpenh.exe", "etdctrl.exe", "esif_uf.exe", "jhi_service.exe",
    "lms.exe", "ipf_uf.exe", "dptf_helper.exe", "ibtsiva.exe", "btagservice.exe",
    "logioptionsplus_agent.exe", "lghub_agent.exe", "lghub_updater.exe",
    "icue.exe", "razer synapse service.exe", "rzsdkservice.exe", "armourycrate.service.exe",
    "asus_framework.exe", "lenovovantageservice.exe", "dellsupportassistremedation.exe",
    "hpcommrecovery.exe", "displaylinkmanager.exe",
];

/// Driver vendors that ship critical helper services, matched against install paths.
pub const DRIVER_PATH_KEYWORDS: &[&str] = &[
    "\\windows\\system32\\driverstore\\", "\\nvidia corporation\\display.nvcontainer",
    "\\realtek\\audio", "\\intel\\intel(r) management engine",
];

/// Anti-cheat, game-platform background services and helpers (always protected).
pub const GAMING_SERVICE_PROCESSES: &[&str] = &[
    "easyanticheat.exe", "easyanticheat_eos.exe", "easyanticheat_setup.exe", "beservice.exe",
    "beservice_x64.exe", "bedaisy.exe", "vgc.exe", "vgtray.exe", "vgm.exe", "faceit.exe",
    "faceitservice.exe", "faceitclient.exe", "pnkbstra.exe", "pnkbstrb.exe", "xigncode.exe",
    "nprotect.exe", "gameguard.exe", "mhyprot2.exe", "eac_launcher.exe", "steamservice.exe",
    "gamingservices.exe", "gamingservicesnet.exe", "gamebarpresencewriter.exe",
    "gameinputsvc.exe", "xboxgamebarwidgets.exe", "gamebar.exe", "gamebarftserver.exe",
    "xblauthmanager.exe", "eabackgroundservice.exe", "eaconnect_microsoft.exe",
    "origin web helper service.exe", "originwebhelperservice.exe", "ubisoftextension.exe",
    "uplayservice.exe", "rockstarservice.exe", "socialclubhelper.exe", "agent.exe",
    "blizzard update agent.exe", "riotclientcrashhandler.exe", "epiconlineservices.exe",
    "epiconlineservicesuserhelper.exe", "eosoverlayrenderer-win64-shipping.exe",
    "galaxycommunication.exe", "galaxyclientservice.exe", "steamwebhelper.exe",
    "gamemanagerservice.exe", "gamemanagerservice3.exe",
];

/// Game launchers and their client processes (always protected).
pub const LAUNCHER_PROCESSES: &[&str] = &[
    "steam.exe", "steamwebhelper.exe", "steamservice.exe", "gameoverlayui.exe",
    "gameoverlayui64.exe", "epicgameslauncher.exe", "epicwebhelper.exe", "unrealcefsubprocess.exe",
    "eadesktop.exe", "eacefsubprocess.exe", "ealauncher.exe", "origin.exe", "upc.exe",
    "ubisoftconnect.exe", "uplaywebcore.exe", "ubisoftgamelauncher.exe", "ubisoftgamelauncher64.exe",
    "battle.net.exe", "battle.net helper.exe", "blizzard battle.net.exe", "riotclientservices.exe",
    "riotclientux.exe", "riotclientuxrender.exe", "riot client.exe", "leagueclient.exe",
    "leagueclientux.exe", "leagueclientuxrender.exe", "galaxyclient.exe",
    "galaxyclient helper.exe", "gog galaxy notifications renderer.exe", "xboxpcapp.exe",
    "xboxapp.exe", "xboxpcapphost.exe", "playnite.desktopapp.exe", "playnite.fullscreenapp.exe",
    "launcher.exe", "rockstarlauncher.exe", "playgtav.exe", "amazon games ui.exe",
    "itch.exe", "heroicgameslauncher.exe", "gog galaxy.exe",
];

/// Windows service names that belong to games, launchers or anti-cheat systems.
pub const GAMING_SERVICES: &[&str] = &[
    "easyanticheat", "easyanticheat_eos", "beservice", "vgc", "vgk", "steam client service",
    "gamingservices", "gamingservicesnet", "gameinputsvc", "xblauthmanager", "xblgamesave",
    "xboxnetapisvc", "xboxgipsvc", "bcastdvruserservice", "eabackgroundservice",
    "origin client service", "origin web helper service", "ubisoftconnectservice",
    "uplay_service", "rockstar service", "faceit", "faceitservice", "pnkbstra", "pnkbstrb",
    "npggsvc", "xhunter1", "battle.net update helper svc", "galaxyclientservice",
    "gogcommunicationservice", "epiconlineservices", "riotclientservices", "mhyprot2",
    "gamemanagerservice", "nvcontainerlocalsystem",
];

/// Substrings identifying gaming services by name or display name.
pub const GAMING_SERVICE_KEYWORDS: &[&str] = &[
    "anticheat", "anti-cheat", "battleye", "vanguard", "steam", "xbox", "gaming services",
    "ubisoft", "rockstar", "electronic arts", "ea app", "riot", "blizzard", "battle.net", "gog",
    "epic online", "faceit", "punkbuster",
];

/// Game publishers and studios whose registry keys are left alone.
pub const GAME_PUBLISHER_KEYWORDS: &[&str] = &[
    "activision", "cd projekt", "bethesda", "valve", "square enix", "bandai namco", "capcom", "sega", "konami",
    "2k games", "take-two", "fromsoftware", "bioware", "mojang", "larian", "gearbox", "wargaming", "gaijin",
    "hoyoverse", "cognosphere", "krafton", "bungie", "respawn", "codemasters", "thq", "warner bros", "paradox interactive",
];

/// Windows service names that belong to security software (never touched).
pub const SECURITY_SERVICES: &[&str] = &[
    "windefend", "wdnissvc", "wdboot", "wdfilter", "wdnisdrv", "sense", "securityhealthservice",
    "wscsvc", "mpssvc", "bfe", "mdcoresvc", "samss", "keyiso", "vaultsvc", "efs", "wbiosrvc",
    "appidsvc", "sgrmbroker", "webthreatdefsvc", "webthreatdefusersvc",
];

/// Startup entry names that must never be disabled (security / driver components).
pub const PROTECTED_STARTUP_KEYWORDS: &[&str] = &[
    "securityhealth", "windows defender", "windowsdefender", "msmpeng", "realtek", "rtkaud",
    "rthdvcpl", "igfx", "intel", "nvidia", "nvbackend", "amd", "radeon", "synaptics", "etd",
    "vanguard", "vgtray", "easyanticheat", "battleye", "faceit", "avast", "avg", "kaspersky",
    "norton", "mcafee", "bitdefender", "eset", "malwarebytes", "sophos", "waves", "dolby",
    "nahimic", "onedrive",
];

/// Folder-name components that indicate game data, saves, mods or shader caches.
/// Any candidate path containing one of these components is never deleted.
pub const GAME_DATA_COMPONENTS: &[&str] = &[
    "saved games", "my games", "savegames", "savegame", "saves", "save", "steamapps", "steam",
    "steamlibrary", "epic games", "epicgameslauncher", "xboxgames", "windowsapps", "shadercache",
    "d3dscache", "dxcache", "glcache", "nv_cache", "easyanticheat", "battleye", "riot games",
    "riot vanguard", "mods", "workshop", "gog galaxy", "gog games", "ubisoft", "ubisoft game launcher",
    "battle.net", "blizzard entertainment", "ea games", "ea desktop", "origin games",
    "rockstar games", "unreal engine", "unity", "gamingapp",
];

/// File names that are sensitive (credentials, cookies, browser profiles, game metadata).
pub const SENSITIVE_FILE_NAMES: &[&str] = &[
    "cookies", "cookies-journal", "login data", "login data-journal", "web data", "local state",
    "preferences", "secure preferences", "bookmarks", "history", "logins.json", "key4.db",
    "key3.db", "cert9.db", "places.sqlite", "cookies.sqlite", "formhistory.sqlite",
    "libraryfolders.vdf", "loginusers.vdf", "config.vdf", "localconfig.vdf", "ntuser.dat",
    "usrclass.dat", "desktop.ini",
];

/// File extensions that indicate saves, mods, game assets, launcher manifests,
/// drivers or credentials. Never deleted.
pub const SENSITIVE_EXTENSIONS: &[&str] = &[
    "sav", "save", "savegame", "sl2", "ess", "vdf", "acf", "item", "manifest", "pak", "ucas",
    "utoc", "esp", "esm", "esl", "bsa", "ba2", "vpk", "forge", "sys", "inf", "cat", "pfx", "p12",
    "pem", "key", "kdbx", "wallet", "ldb", "sqlite", "db-wal", "db-shm",
];

pub fn contains(list: &[&str], value: &str) -> bool {
    let v = value.to_lowercase();
    list.iter().any(|x| *x == v)
}

pub fn contains_keyword(list: &[&str], haystack: &str) -> bool {
    let h = haystack.to_lowercase();
    list.iter().any(|k| h.contains(k))
}
