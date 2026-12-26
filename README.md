# vinco

A Windows 11 desktop utility (Rust + Tauri 2 + React/TypeScript) that monitors system resources, helps you close applications you don't need, and cleans Windows junk files **without ever touching installed games, saves, launchers, anti-cheat software, personal files or essential Windows components.**

> Guiding principle: performance optimization must never come at the cost of data loss, broken games or an unstable Windows installation.

---

## Features

| Area                       | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Dashboard**              | Live RAM / CPU / disk usage with history charts, process counts (total, background, applications, protected), junk summary, startup count, game-protection and optimization status.                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| **RAM Optimizer**          | Groups processes by application, suggests _eligible_ memory-heavy user/background apps per profile, closes them **gracefully** (`WM_CLOSE`) after confirmation and shows before/after memory. Windowless background apps are only ended with an additional explicit tick. With **automatic optimization** (Gaming, Performance, optional in Custom) it checks memory use every 20 s and, once the profile's limit is reached, asks the largest eligible _windowed_ apps to close — just enough to get back under the limit, never the foreground app, never forced, and not the same app again for 30 minutes. No working-set trimming or standby-list purging. |
| **Process Manager**        | Every process with PID, memory, CPU, publisher, path, hosted services and a 7-way classification (Windows System, Security, User Application, Gaming Application, Gaming Service, Background Application, Unknown). Close selected (graceful first, separate confirmation to end), permanent exclusions, read-only services view.                                                                                                                                                                                                                                                                                                                               |
| **Game Protection Center** | Detects games from Steam (`libraryfolders.vdf` + `appmanifest_*.acf`), Epic (`*.item` manifests), Xbox / Microsoft Store / Game Pass (`.GamingRoot`, `XboxGames`), GOG, EA, Ubisoft Connect, Rockstar (registry), Battle.net / EA / Riot / others (uninstall entries), Riot Client (`product_settings.yaml`) and common game folders. Shows launcher, folder, size, anti-cheat, services and processes. All games are **protected by default**; changing that requires explicit approval. Manual games can be added.                                                                                                                                            |
| **Junk Cleaner**           | Scan-only first. Scans user/Windows temp, crash dumps, Windows Error Reporting, thumbnail cache, old CBS/DISM logs, WinINet cache, Store-app `TempState`, browser caches (optional), Recycle Bin, Delivery Optimization (via Windows' own cmdlet) and component-store cleanup (via DISM). Also lists **empty folders**: in temp locations untouched for 24 hours (GREEN), directly in `AppData` untouched for 30 days with no matching installed program (YELLOW), and in your user folder (Documents, Desktop, Downloads, …) untouched for 7 days (YELLOW). One click on **Clean safe items** or **Remove empty folders** goes straight to the confirmation. Every item is GREEN / YELLOW / RED with a reason. Select all safe, per-group or per-file selection, clean selected, cancel. Files go to the **Recycle Bin by default**.                  |
| **Registry Cleaner**       | Read-only scan for **empty** vendor keys, **unused** entries (startup, App Paths, "Open with", uninstall, shared-file and cache entries whose program is gone) and **potentially harmful** settings (hijacked file types, debuggers on sign-in tools, lock-out policies). Nothing is pre-selected. A backup is saved first and can be restored from the same page. It removes clutter; it does not make Windows noticeably faster.                                                                                                                                                                                                                              |
| **Startup Manager**        | Lists HKCU/HKLM `Run` (64- and 32-bit) and both Startup folders. Enable/disable uses Task Manager's reversible `StartupApproved` flag — entries are never deleted. Security/driver/anti-cheat entries are locked. The app's own "Launch when Windows starts" toggle registers/removes only its own per-user sign-in task in Task Scheduler (`vinco (start at sign-in)`, run with highest privileges, because Windows does not start programs that require administrator rights from `Run` keys); a `Run` value from an earlier version is moved to the task.                                                                                                    |
| **Optimization Profiles**  | Balanced, Gaming, Performance, Custom. Profiles change _this app's_ behaviour (suggestion thresholds, automatic optimization — Gaming at 75 % memory use, Performance at 70 %, Custom configurable, Balanced off — pre-selection, quiet mode, pausing scans while gaming). They never disable Windows services, security, updates or drivers.                                                                                                                                                                                                                                                                                                                   |
| **Activity Logs**          | Every scan, cleanup, process action, exclusion, game detection/protection change, startup change and setting change, with time, action, target, result and errors. Paths are redacted (`%USERPROFILE%`); file contents are never logged.                                                                                                                                                                                                                                                                                                                                                                                                                        |
| **Settings**               | Launch on startup, start minimized, tray behaviour, auto-scan, automatic cleanup (off by default, GREEN-only), theme (system/light/dark), style, animations, low-resource mode, refresh interval, Recycle Bin mode, browser caches, notifications, protected apps, excluded folders, protected-location viewer, privileges, restore defaults.                                                                                                                                                                                                                                                                                                                   |

### Appearance

- **Theme**: System, Light or Dark in Settings, or the sun/moon button at the top of the sidebar.
- **Style**: _Default_ (solid), _System accent_ (your Windows accent colour, adjusted where needed so text stays readable), _Liquid glass_ and _Frosted glass_ (a see-through window over the Windows acrylic material). Glass becomes solid when transparency effects are off in Windows or in low-resource mode.
- **Motion**: animations (Motion) and smooth scrolling (Lenis) can be turned off, and follow the Windows "Animation effects" setting.

### Memory use and low-resource mode

Almost all of the app's memory belongs to the WebView that draws the window, so it is loaded only while it is needed:

- started minimized, the app waits in the notification area without loading the window;
- closed to the tray, the window is unloaded after two minutes (or as soon as a running scan or cleanup has finished);
- live numbers stop updating while the window is hidden, and each page is loaded when it is first opened.

**Low-resource mode** (Settings → Performance: Automatic, On, Off) also turns off animations, smooth scrolling and glass, refreshes live numbers every 5 seconds or slower, skips the scan and automatic cleanup at launch, and unloads the window as soon as it is closed to the tray. Automatic turns it on for PCs with about 6 GB of memory or less, or with two or fewer logical processors.

---

## Safety architecture

All system operations live in Rust. The UI can only call typed commands, and every destructive command requires an explicit `confirmed: true` that the UI sends only after a confirmation dialog.

**Protected directory registry** (`safety_manager.rs`)

- _Hard_ rules that can never be overridden: every known game folder (protected or not), launcher folders and libraries, `Saved Games`, `AppData\LocalLow`, GPU shader caches, Documents/Desktop/Downloads/Pictures/Videos/Music/OneDrive, security-software folders, `System32`, `SysWOW64`, `WinSxS`, drivers, `SoftwareDistribution` (Windows Update), credentials and browser cookie stores, user-excluded folders.
- _Soft_ rules cover broad roots (`C:\Windows`, Program Files, ProgramData, AppData). They are lifted **only** for the exact built-in junk locations (e.g. `C:\Windows\Temp`, `%TEMP%`, the specific browser cache sub-folders).
- Any path containing a game-related folder name (`Saves`, `steamapps`, `XboxGames`, `mods`, `shadercache`, `EasyAntiCheat`, …) and any sensitive file (`*.sav`, `*.vdf`, `*.acf`, `*.pak`, `Login Data`, `Cookies`, `key4.db`, …) is RED.

**Deletion pipeline** (`junk_cleaner.rs`) — the UI sends only candidate **IDs** from the last scan, never paths. Right before each deletion:

1. RED is never deleted; YELLOW requires approval; admin-only items are skipped when not elevated.
2. The file must be unchanged since the scan (size + modification time).
3. It must be inside its junk location both lexically **and after canonicalization** — so a junction inside `%TEMP%` cannot redirect a deletion into a game folder — and must not match any protection rule (rebuilt from the current game database right before cleaning).
4. Links, reparse points, system files and cloud (OneDrive) placeholders are never touched.
5. Files in use are skipped (a `DELETE`-access sharing check, which neither reads nor modifies the file).
6. Files are moved to the Recycle Bin (recoverable) unless you turn that off; failed recycling never falls back to permanent deletion.

**Empty folders** (`empty_folders.rs`) — a folder qualifies only when its whole tree contains no file, link, protected or unreadable item. Windows folders, Program Files, ProgramData, games and launchers are never searched. In the user folder, hidden folders, programs, development projects (anything with `.git`, `package.json`, …), cloud-synced folders (OneDrive, Dropbox, …) and excluded folders are left out, and nothing is ever removed without approval; files there stay protected. Right before removal the folder must still be empty and unchanged. Removal uses only the Windows call that fails for a folder with anything in it, so no file can be lost. Empty folders do not go to the Recycle Bin.

**Registry cleaning** (`registry_cleaner.rs`)

1. Scanning never writes. The UI sends only finding **IDs**, never registry paths, and removal is limited to a fixed list of locations. COM classes, type libraries, file extensions, services and drivers are out of scope.
2. "Unused" needs proof: the drive must be a connected fixed drive and Windows must answer _not found_. Access denied, network paths and unplugged drives count as unknown and are ignored.
3. Entries of games, launchers, anti-cheat, security and driver software are skipped.
4. The registry is scanned again right before removal; only entries with identical content are removed. YELLOW requires approval, and RED (the Windows sign-in settings) is only reported.
5. A backup is written to `%LOCALAPPDATA%\vinco\registry-backups` first, as JSON for the app and as a standard `.reg` file. No backup, no removal. Restoring never overwrites entries that exist again.

**Protected process registry** — Windows core processes, security products, drivers' helpers, anti-cheat, gaming services, launchers, processes in session 0, processes hosting Windows services, processes whose path cannot be read, this app itself, games marked as protected, and user exclusions. Closing re-verifies PID _and_ start time (PID-reuse protection).

**Protected service registry** — services are **read-only** in this app: it contains no code that stops, disables or reconfigures services.

**Game detection runs before any optimization or cleanup** (startup, and again lazily before every scan/clean/close if not yet done in this session).

**Administrator** — the release build requires administrator rights (`requireAdministrator` in `src-tauri/app.manifest`), so Windows shows the UAC prompt when it starts and Windows-wide locations, all-users startup entries and DISM work without a restart. Debug builds (`tauri dev`) keep the default `asInvoker` manifest, because an exe that requires elevation cannot be started from a normal terminal; "Restart as administrator" is still offered there.

---

## Project structure

```
├── src/                          React + TypeScript + Tailwind UI
│   ├── App.tsx, main.tsx, index.css
│   ├── components/               Sidebar, UI primitives, charts, toasts, appearance settings, smooth scrolling
│   ├── lib/                      typed API, types, hooks, formatting, app context, appearance
│   └── pages/                    Dashboard, RamOptimizer, ProcessManager, JunkCleaner, RegistryCleaner,
│                                 GameProtection, StartupManager, Profiles, ActivityLogs, Settings
└── src-tauri/                    Rust backend
    ├── Cargo.toml, tauri.conf.json, capabilities/, icons/
    ├── src/
    │   ├── lib.rs                app setup, tray, loading/unloading the window, startup tasks
    │   ├── commands.rs           Tauri commands (the only UI ↔ system interface)
    │   ├── state.rs              shared state, cached safety manager
    │   ├── system_monitor.rs     RAM/CPU/disk/process statistics
    │   ├── process_manager.rs    enumeration, classification, graceful close
    │   ├── ram_optimizer.rs      analysis + suggestions + before/after report
    │   ├── service_manager.rs    read-only service enumeration
    │   ├── game_detector.rs      launcher parsers (VDF, Epic, Riot, Xbox, registry)
    │   ├── game_protection.rs    game exclusion database (games.json)
    │   ├── junk_scanner.rs       scan + GREEN/YELLOW/RED classification
    │   ├── empty_folders.rs      finds and removes empty folders
    │   ├── junk_cleaner.rs       re-validated, cancellable cleanup
    │   ├── registry_cleaner.rs   registry scan, backup, removal, restore
    │   ├── startup_manager.rs    Run keys, Startup folders, StartupApproved, self-registration
    │   ├── optimization_engine.rs profiles
    │   ├── safety_manager.rs     protected directories / processes / services
    │   ├── settings.rs           settings.json (atomic writes, corrupt-file recovery)
    │   ├── activity_logger.rs    activity.jsonl (redacted)
    │   ├── known_lists.rs        built-in protection lists
    │   ├── paths.rs, winutil.rs, error.rs
    ├── tests/                    integration tests (mock launchers, junctions, dummy processes, registry)
    └── examples/diagnose.rs      read-only diagnostics of the current machine
```

---

## Using the prebuilt application

The release build produces:

- `src-tauri/target/release/vinco.exe` — standalone executable
- `src-tauri/target/release/bundle/nsis/vinco_1.0.0_x64-setup.exe` — per-user installer (no admin needed to install; the app itself asks for administrator rights when it starts)

Neither Rust nor Node.js is needed on the target PC. The UI uses Microsoft Edge WebView2, which ships with Windows 11 (the installer downloads it if missing).

Data locations:

- Settings and game database: `%APPDATA%\vinco\`
- Registry backups: `%LOCALAPPDATA%\vinco\registry-backups\`
- Activity and diagnostic logs: `%LOCALAPPDATA%\vinco\logs\`

For testing, set the environment variable `VINCO_DATA_DIR` to an absolute folder path: all of the above, including WebView data, then goes there, and the app can run next to an installed copy.

The executable is not code-signed, so Windows SmartScreen may show "Windows protected your PC" on first run → _More info_ → _Run anyway_.

---

## Building from source

### Prerequisites (Windows 11 x64)

1. **Rust** (stable, MSVC toolchain): <https://rustup.rs>
2. **Visual Studio 2022 Build Tools** with _Desktop development with C++_ (MSVC + Windows 11 SDK):
   `winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --quiet --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`
3. **Node.js** 20+ (LTS recommended)

### Commands

```powershell
npm install                 # frontend dependencies + Tauri CLI
npm run tauri dev           # run in development mode (hot reload)
npm run test:rust           # all Rust unit + integration tests
npm run typecheck           # TypeScript type check
npm run release             # = tauri build: optimized exe + NSIS installer
cargo run --manifest-path src-tauri/Cargo.toml --example diagnose   # read-only diagnostics
```

Release profile: `lto = true`, `codegen-units = 1`, `opt-level = "s"`, `strip = true`.

---

## Tests

`cargo test` runs **86 tests** (53 unit + 33 integration). Integration tests use real Windows behaviour in temporary folders:

- **Game detection** — mock Steam libraries and manifests, Epic manifests, Riot metadata, Xbox `.GamingRoot`, common folders; plus a read-only scan of the real machine.
- **Cleanup safety** — a fake temp folder containing ordinary junk, a recently modified file, a `Saves` folder, `.sav`, `Cookies` and `.acf` files, a file held open by another handle and an NTFS **junction pointing into a protected game folder**. A cleanup of _everything_ is requested; the test asserts only the three genuine junk files are removed and every game file survives. Forged candidates pointing into the game folder (directly, via a widened root, and via a junction) are refused. Changed-since-scan, unapproved YELLOW, wrong scan ID, cancellation and Recycle-Bin mode are covered.
- **Empty folders** — only old, unowned and really empty folders are offered; folders that received a file, are in use, are links or are protected stay.
- **Process safety** — copies of `PING.EXE` run as dummy processes: one inside a protected game folder cannot be closed even with force; another is refused on PID-reuse mismatch, left running in graceful mode (no window) and ended only with force. Real critical processes (csrss, lsass, svchost, explorer, …) are checked to be refused (nothing is ever closed).
- **Registry cleaning** — scan, backup, removal and restore against a throwaway `HKCU\Software\vincoTests` key: programs that still exist are kept, sign-in settings are never removed, entries changed since the scan are kept, nothing is removed when the backup cannot be written, and an edited backup cannot write elsewhere.
- **Startup registration** — registers/unregisters against a throwaway `HKCU\Software\vincoTests\<pid>` key and asserts other values are untouched.
- **Configuration persistence** — settings round-trip, sanitization, corrupt-file recovery; game database protection overrides persist.

---

## Known limitations

- **Startup impact** is shown as "Not measured": Windows does not expose Task Manager's startup-impact data through a public API.
- **Publisher** comes from the executable's version resource (CompanyName). Authenticode signatures are not verified.
- **Services are view-only by design**; the app never stops or disables services.
- **Battle.net and EA** games are found via registry and uninstall entries (Battle.net's `product.db` is not parsed). **Xbox** game names are the folder names. Games installed in unusual folders without registry entries can be added manually.
- **Registry Cleaner** reports a short list of well-known harmful settings. It is not an antivirus and does not remove the program behind such a setting.
- **Sizes** are known up front for Steam and Epic games; for others use "Calculate".
- Windows-wide locations (Windows Temp, Minidump, system WER, old CBS/DISM logs), **Delivery Optimization** cleanup and **component-store cleanup (DISM)** need administrator rights (always present in the release build). Their size is shown when readable; DISM's reclaimable size is determined by Windows and the operation can take several minutes.
- Emptying the Recycle Bin, Delivery Optimization and DISM cleanup cannot be undone (the UI warns). File cleanups are recoverable through the Recycle Bin while that option is on.
- "Not responding" process state is not detected; status shows _Running_.
- The executable is not code-signed.
