//! Linux and macOS counterpart of `win`: same names, same behaviour where the
//! system allows it.
pub mod actions;
pub mod devices;
pub mod monitor;
#[cfg(target_os = "linux")]
mod tray;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod os;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod os;
pub use os::*;

use anyhow::{Context, Result};
use std::fs::File;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Folder containing the executable: everything is saved inside it.
pub fn base_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")))
}

pub fn data_dir() -> Result<PathBuf> {
    Ok(base_dir()?.join("data"))
}

/// Per-user folder outside the portable one (command authorization key).
pub fn home() -> Result<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).context("HOME is not set")
}

pub fn now_string() -> String {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut t);
        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec)
    }
}

pub fn epoch_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Values of the "pin_request" entry: what the tray asks the window to confirm.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub const REQUEST_DISARM: u64 = 1;
pub const REQUEST_STOP: u64 = 2;
/// Like REQUEST_STOP, but also closes the window if one is open.
pub const REQUEST_EXIT: u64 = 3;

/// The lock is released by the system when the process ends, however it ends.
fn claim(name: &str) -> bool {
    let Ok(dir) = data_dir() else { return false };
    let _ = std::fs::create_dir_all(&dir);
    let Ok(file) = File::create(dir.join(name)) else { return false };
    if file.try_lock().is_err() {
        return false;
    }
    std::mem::forget(file); // held for the process lifetime
    true
}

pub fn claim_window() -> bool {
    claim("window.lock")
}

/// Raising another process's window is not portable: a second launch just ends.
pub fn focus_window() -> bool {
    false
}

pub fn claim_monitor() -> bool {
    claim("monitor.lock")
}

pub fn monitor_running() -> bool {
    let Ok(file) = data_dir().and_then(|d| Ok(File::open(d.join("monitor.lock"))?)) else { return false };
    matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock))
}

/// The monitor reads the database on every cycle.
pub fn notify_monitor() {}

/// Starts a program without waiting for it, and reaps it when it ends.
fn detach(command: &mut Command) -> Result<()> {
    let mut child = command.process_group(0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Starts another instance of this executable, independent of the window.
pub fn spawn_self(args: &[&str]) -> Result<()> {
    detach(Command::new(std::env::current_exe()?).args(args).current_dir(base_dir()?))
}

/// True if the program is located on one of the device volumes.
pub fn program_is_on(device: &tetherlock_core::model::UsbDevice) -> bool {
    let Ok(base) = base_dir() else { return false };
    device.volumes.iter().any(|v| v.root != "/" && base.starts_with(&v.root))
}

/// Opens the window.
#[cfg(target_os = "linux")]
pub fn open_ui() {
    let _ = spawn_self(&[]);
}

/// Line in the system log, tag "TetherLock".
pub fn system_log(text: &str) {
    let _ = detach(Command::new("logger").args(["-t", "TetherLock", "--", text]));
}
