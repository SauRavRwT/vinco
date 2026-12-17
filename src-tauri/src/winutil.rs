//! Thin, safe wrappers over the Win32 APIs used by the application.

use std::collections::{HashMap, HashSet};
use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::time::Duration;

use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, TerminateProcess, WaitForSingleObject,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::Shell::{
    SHEmptyRecycleBinW, SHFileOperationW, SHQueryRecycleBinW, ShellExecuteExW, FOF_ALLOWUNDO,
    SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHERB_NOCONFIRMATION,
    SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHFILEOPSTRUCTW, SHQUERYRBINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindow, GetWindowThreadProcessId, IsWindowVisible,
    PostMessageW, GW_OWNER, SW_SHOWNORMAL, WM_CLOSE,
};

pub fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn wide_str(s: &str) -> Vec<u16> {
    wide(OsStr::new(s))
}

/// Whether the current process runs with an elevated (administrator) token.
pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elev as *mut _ as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    }
}

/// A process started by [`relaunch_elevated`].
pub struct ElevatedChild(isize);

impl ElevatedChild {
    /// Block until the process exits.
    pub fn wait(&self) {
        unsafe {
            let _ = WaitForSingleObject(HANDLE(self.0 as *mut c_void), u32::MAX);
        }
    }
}

impl Drop for ElevatedChild {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(HANDLE(self.0 as *mut c_void));
        }
    }
}

/// Relaunch the current executable with the UAC "runas" verb. Returns an error
/// if the user declines the prompt.
pub fn relaunch_elevated(args: &str) -> Result<Option<ElevatedChild>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_w = wide(exe.as_os_str());
    let verb = wide_str("runas");
    let args_w = wide_str(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(exe_w.as_ptr()),
        lpParameters: PCWSTR(args_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.map_err(|_| "Elevation was cancelled or is not available".to_string())?;
    Ok((!info.hProcess.is_invalid()).then(|| ElevatedChild(info.hProcess.0 as isize)))
}

/// Whether a drive ("C:") is a connected, readable fixed drive.
pub fn is_fixed_drive(drive: &str) -> bool {
    const DRIVE_FIXED: u32 = 3;
    let root = format!("{drive}\\");
    let w = wide_str(&root);
    unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) == DRIVE_FIXED && Path::new(&root).exists() }
}

/// The user's Windows accent colour with its lighter and darker shades, from
/// lightest to darkest, as `#rrggbb`. This is the palette Windows itself uses.
pub fn accent_palette() -> Option<Vec<String>> {
    let k = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent")
        .ok()?;
    let v = k.get_raw_value("AccentPalette").ok()?;
    (v.bytes.len() >= 28).then(|| v.bytes.chunks_exact(4).take(7).map(|c| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])).collect())
}

pub fn session_id(pid: u32) -> Option<u32> {
    let mut sid = 0u32;
    unsafe { ProcessIdToSessionId(pid, &mut sid).ok().map(|_| sid) }
}

struct EnumCtx {
    want: Option<u32>,
    pids_with_windows: HashSet<u32>,
    windows: Vec<HWND>,
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumCtx);
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    // Only top-level, unowned windows represent an application's main window.
    if GetWindow(hwnd, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false) {
        return BOOL(1);
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != 0 {
        ctx.pids_with_windows.insert(pid);
        if ctx.want == Some(pid) {
            ctx.windows.push(hwnd);
        }
    }
    BOOL(1)
}

fn enumerate(want: Option<u32>) -> EnumCtx {
    let mut ctx = EnumCtx { want, pids_with_windows: HashSet::new(), windows: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut EnumCtx as isize));
    }
    ctx
}

/// PIDs that own at least one visible, top-level window.
pub fn pids_with_visible_windows() -> HashSet<u32> {
    enumerate(None).pids_with_windows
}

pub fn foreground_pid() -> Option<u32> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

/// Wait until a process exits. Returns `true` if it exited within `timeout`.
pub fn wait_for_exit(pid: u32, timeout: Duration) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            // Cannot open: the process most likely no longer exists.
            return true;
        };
        let r = WaitForSingleObject(h, timeout.as_millis().min(u32::MAX as u128) as u32);
        let _ = CloseHandle(h);
        r == WAIT_OBJECT_0
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum GracefulResult {
    Exited,
    StillRunning,
    NoWindow,
}

/// Ask an application to close by sending `WM_CLOSE` to its top-level windows
/// — the same as clicking the window's close button. The application can save
/// its work or show a "save changes?" prompt.
pub fn close_gracefully(pid: u32, timeout: Duration) -> GracefulResult {
    let ctx = enumerate(Some(pid));
    if ctx.windows.is_empty() {
        return GracefulResult::NoWindow;
    }
    for hwnd in &ctx.windows {
        unsafe {
            let _ = PostMessageW(Some(*hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    if wait_for_exit(pid, timeout) {
        return GracefulResult::Exited;
    }
    GracefulResult::StillRunning
}

/// Forcefully terminate a process. Only called after explicit user confirmation.
pub fn terminate(pid: u32) -> Result<(), String> {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid)
            .map_err(|e| format!("Access denied or process not found ({})", e.message()))?;
        let r = TerminateProcess(h, 1).map_err(|e| e.message().to_string());
        if r.is_ok() {
            let _ = WaitForSingleObject(h, 3000);
        }
        let _ = CloseHandle(h);
        r
    }
}

/// Check whether a file is in use: it is opened for `DELETE` access only (no
/// read, so antivirus content scanning is not triggered and nothing is
/// modified). The open fails with a sharing violation when another program
/// holds the file open without allowing deletion — i.e. it is in use.
pub fn is_file_locked(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;
    match std::fs::OpenOptions::new()
        .access_mode(DELETE)
        .share_mode(FILE_SHARE_ALL)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(_) => false,
        Err(e) => matches!(e.raw_os_error(), Some(ERROR_SHARING_VIOLATION) | Some(ERROR_LOCK_VIOLATION)),
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RecycleBinInfo {
    pub size: u64,
    pub items: u64,
}

pub fn query_recycle_bin() -> Option<RecycleBinInfo> {
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info).ok()? };
    Some(RecycleBinInfo { size: info.i64Size.max(0) as u64, items: info.i64NumItems.max(0) as u64 })
}

pub fn empty_recycle_bin() -> Result<(), String> {
    unsafe {
        SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND)
            .map_err(|e| e.message().to_string())
    }
}

/// Move files to the Recycle Bin (recoverable deletion).
pub fn recycle_files(paths: &[&Path]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut buf: Vec<u16> = Vec::new();
    for p in paths {
        buf.extend(p.as_os_str().encode_wide());
        buf.push(0);
    }
    buf.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(buf.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0 | FOF_NOERRORUI.0) as u16,
        ..Default::default()
    };
    let r = unsafe { SHFileOperationW(&mut op) };
    if r == 0 && !op.fAnyOperationsAborted.as_bool() {
        Ok(())
    } else {
        Err(format!("Windows could not move the files to the Recycle Bin (code {r:#x})"))
    }
}

/// Company name from an executable's version resource (best available
/// "publisher" without verifying Authenticode signatures).
pub fn file_company_name(path: &Path) -> Option<String> {
    let w = wide(path.as_os_str());
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(w.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(w.as_ptr()), None, size, data.as_mut_ptr() as *mut c_void).ok()?;

        // Read the first translation (language + code page).
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let trans_key = wide_str(r"\VarFileInfo\Translation");
        let mut candidates: Vec<String> = Vec::new();
        if VerQueryValueW(data.as_ptr() as *const c_void, PCWSTR(trans_key.as_ptr()), &mut ptr, &mut len).as_bool() && len >= 4 {
            let lang = *(ptr as *const u16);
            let cp = *((ptr as *const u16).add(1));
            candidates.push(format!(r"\StringFileInfo\{lang:04x}{cp:04x}\CompanyName"));
        }
        candidates.push(r"\StringFileInfo\040904b0\CompanyName".into());
        candidates.push(r"\StringFileInfo\040904e4\CompanyName".into());
        for key in candidates {
            let k = wide_str(&key);
            let mut p: *mut c_void = std::ptr::null_mut();
            let mut l = 0u32;
            if VerQueryValueW(data.as_ptr() as *const c_void, PCWSTR(k.as_ptr()), &mut p, &mut l).as_bool() && l > 0 {
                let slice = std::slice::from_raw_parts(p as *const u16, l as usize);
                let s = String::from_utf16_lossy(slice).trim_end_matches('\0').trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        None
    }
}

/// Cache for publisher lookups (reading version resources is comparatively slow).
#[derive(Default)]
pub struct PublisherCache {
    map: HashMap<String, Option<String>>,
}

impl PublisherCache {
    pub fn get(&mut self, path: &str) -> Option<String> {
        if let Some(v) = self.map.get(path) {
            return v.clone();
        }
        let v = file_company_name(Path::new(path));
        if self.map.len() > 4000 {
            self.map.clear();
        }
        self.map.insert(path.to_string(), v.clone());
        v
    }
}
