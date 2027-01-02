pub mod actions;
pub mod devices;
pub mod monitor;

use anyhow::{bail, Result};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, SYSTEMTIME};

pub const OS_NAME: &str = "Windows";
pub const LOCK_NOTE: &str = "Locks the Windows session";
pub const RESTART_NOTE: &str = "Restarts Windows";
pub const SHELL_NOTE: &str = "Runs with cmd.exe and your permissions. Only authorize commands you know.";
pub const SIGN_IN_LABEL: &str = "Start monitoring when I sign in to Windows";
pub const AUTOSTART_NOTE: &str = "Writes one Windows Registry entry. Turn it off before deleting the folder.";
pub const SLEEP_HINT: Option<&str> = Some("On some laptops (Modern Standby) Windows may behave differently: test it.");
pub const FORCE_LABEL: &str = "Force programs to close (unsaved work is lost)";
pub const HIBERNATE_OFF: &str = "Hibernation is not enabled on this PC: the action would fail and the PC would be locked.";
pub const NO_VOLUME: &str = "The key has no volume with a drive letter, so it cannot be written to";

pub fn supports(_: tetherlock_core::model::Action) -> bool {
    true
}

pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

pub fn from_wide(b: &[u16]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..end])
}

/// Folder containing the executable: everything is saved inside it.
pub fn base_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")))
}

pub fn data_dir() -> Result<PathBuf> {
    Ok(base_dir()?.join("data"))
}

pub fn now_string() -> String {
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Values of the "pin_request" entry: what the tray asks the window to confirm.
pub const REQUEST_DISARM: u64 = 1;
pub const REQUEST_STOP: u64 = 2;
/// Like REQUEST_STOP, but also closes the window if one is open.
pub const REQUEST_EXIT: u64 = 3;

/// False if a window is already open. The handle stays open for the process lifetime.
pub fn claim_window() -> bool {
    use windows_sys::Win32::System::Threading::CreateMutexW;
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, wide("Local\\TetherLock-window").as_ptr());
        !h.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Brings the open window to the front. False if there is none.
pub fn focus_window() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        // "Window Class" is the class name used by winit.
        let h = FindWindowW(wide("Window Class").as_ptr(), wide("TetherLock").as_ptr());
        if h.is_null() {
            return false;
        }
        ShowWindow(h, SW_RESTORE);
        SetForegroundWindow(h);
        true
    }
}

pub fn epoch_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn message_box(title: &str, text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(title).as_ptr(), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND) };
}

pub const MONITOR_CLASS: &str = "TetherLockMonitor";
pub const WM_RELOAD: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 2;

/// Wakes the monitor after a settings change (it does not poll).
pub fn notify_monitor() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
    unsafe {
        let h = FindWindowW(wide(MONITOR_CLASS).as_ptr(), std::ptr::null());
        if !h.is_null() {
            PostMessageW(h, WM_RELOAD, 0, 0);
        }
    }
}

pub fn quiet_disk_errors() {
    use windows_sys::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS};
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS) };
}

const MONITOR_MUTEX: &str = "Local\\TetherLock-monitor";

/// Returns false if another monitor is already running. The handle stays open.
pub fn claim_monitor() -> bool {
    use windows_sys::Win32::System::Threading::CreateMutexW;
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, wide(MONITOR_MUTEX).as_ptr());
        !h.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

pub fn monitor_running() -> bool {
    use windows_sys::Win32::System::Threading::OpenMutexW;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    unsafe {
        let h = OpenMutexW(SYNCHRONIZE, 0, wide(MONITOR_MUTEX).as_ptr());
        if h.is_null() {
            return false;
        }
        CloseHandle(h);
        true
    }
}

/// Starts another instance of this executable, independent of the window.
pub fn spawn_self(args: &[&str]) -> Result<()> {
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const NEW_GROUP: u32 = 0x0000_0200;
    std::process::Command::new(std::env::current_exe()?)
        .args(args)
        .current_dir(base_dir()?)
        .creation_flags(DETACHED_PROCESS | NEW_GROUP)
        .spawn()?;
    Ok(())
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "TetherLock";

/// The only write outside the portable folder, and only if the user asks.
pub fn set_autostart(enabled: bool) -> Result<()> {
    use windows_sys::Win32::System::Registry::*;
    let key = wide(RUN_KEY);
    let value = wide(RUN_VALUE);
    let code = if enabled {
        let data = wide(format!("\"{}\" --monitor", std::env::current_exe()?.display()));
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) }
    } else {
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) } {
            2 => 0, // did not exist
            c => c,
        }
    };
    if code != 0 {
        bail!("Could not change the Windows Registry (error {code})");
    }
    Ok(())
}

/// True if the program is located on one of the device volumes.
pub fn program_is_on(device: &tetherlock_core::model::UsbDevice) -> bool {
    let Ok(base) = base_dir() else { return false };
    let base = base.to_string_lossy().to_ascii_uppercase();
    device.volumes.iter().any(|v| base.starts_with(&v.root.to_ascii_uppercase()))
}
