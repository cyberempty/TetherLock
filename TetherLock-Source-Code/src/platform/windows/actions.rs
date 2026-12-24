use super::wide;
use anyhow::{bail, Context, Result};
use std::os::windows::process::CommandExt;
use std::ptr::{null, null_mut};
use std::time::Duration;
use tetherlock_core::dispatch::System;
use tetherlock_core::model::Config;
use tetherlock_core::store::Store;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, LocalFree, LUID};
use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::EventLog::*;
use windows_sys::Win32::System::Power::{IsPwrHibernateAllowed, SetSuspendState};
use windows_sys::Win32::System::Shutdown::*;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

fn dpapi(input: &[u8], protect: bool) -> Option<Vec<u8>> {
    let inp = CRYPT_INTEGER_BLOB { cbData: input.len() as u32, pbData: input.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    unsafe {
        let ok = if protect {
            CryptProtectData(&inp, null(), null(), null(), null(), 1, &mut out)
        } else {
            CryptUnprotectData(&inp, null_mut(), null(), null(), null(), 1, &mut out)
        };
        if ok == 0 {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Some(v)
    }
}

pub fn authorize_command(command: &str) -> Result<Vec<u8>> {
    dpapi(command.as_bytes(), true).context("Authorization failed")
}

/// The command is valid only if authorized by this user on this PC.
pub fn command_authorized(c: &Config) -> bool {
    !c.command.trim().is_empty() && !c.command_auth.is_empty() && dpapi(&c.command_auth, false).as_deref() == Some(c.command.as_bytes())
}

pub fn hibernate_available() -> bool {
    unsafe { IsPwrHibernateAllowed() != 0 }
}

fn enable_shutdown_privilege() -> Result<()> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
            bail!("OpenProcessToken: error {}", GetLastError());
        }
        let mut luid = LUID { LowPart: 0, HighPart: 0 };
        if LookupPrivilegeValueW(null(), wide("SeShutdownPrivilege").as_ptr(), &mut luid) == 0 {
            let err = GetLastError();
            CloseHandle(token);
            bail!("LookupPrivilegeValue: error {err}");
        }
        let tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
        let ok = AdjustTokenPrivileges(token, 0, &tp, 0, null_mut(), null_mut());
        // Success with a non-zero last error means the privilege was not granted.
        let err = GetLastError();
        CloseHandle(token);
        if ok == 0 || err != 0 {
            bail!("SeShutdownPrivilege not available (error {err})");
        }
    }
    Ok(())
}

/// The real Windows calls behind `tetherlock_core::dispatch`.
pub struct Windows;

impl System for Windows {
    fn lock(&self) -> Result<()> {
        if unsafe { LockWorkStation() } == 0 {
            bail!("LockWorkStation failed (error {})", unsafe { GetLastError() });
        }
        Ok(())
    }

    fn settle_after_lock(&self) {
        std::thread::sleep(Duration::from_millis(700));
    }

    fn hibernate_available(&self) -> bool {
        hibernate_available()
    }

    fn suspend(&self, hibernate: bool) -> Result<()> {
        enable_shutdown_privilege()?;
        if unsafe { SetSuspendState(hibernate as u8, 0, 0) } == 0 {
            bail!("SetSuspendState failed (error {})", unsafe { GetLastError() });
        }
        Ok(())
    }

    fn power_off(&self, restart: bool, force: bool) -> Result<()> {
        enable_shutdown_privilege()?;
        let mut flags = if restart { EWX_REBOOT } else { EWX_SHUTDOWN | EWX_POWEROFF };
        // Hung programs must not hold the computer on.
        flags |= if force { EWX_FORCE } else { EWX_FORCEIFHUNG };
        if unsafe { ExitWindowsEx(flags, SHTDN_REASON_FLAG_PLANNED) } == 0 {
            bail!("ExitWindowsEx failed (error {})", unsafe { GetLastError() });
        }
        Ok(())
    }

    fn shutdown_started(&self) -> bool {
        std::thread::sleep(Duration::from_secs(30));
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }

    fn command(&self, c: &Config) -> Result<()> {
        if !command_authorized(c) {
            bail!("command not authorized on this computer");
        }
        let shell = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32\\cmd.exe");
        let status = std::process::Command::new(shell)
            .raw_arg(format!("/D /S /C \"{}\"", c.command))
            .current_dir(super::base_dir()?)
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status()?;
        if !status.success() {
            bail!("the command ended with {status}");
        }
        Ok(())
    }

    fn record(&self, kind: &str, detail: &str) {
        windows_event(kind == "Error", &format!("{kind}: {detail}"));
        if let Ok(s) = super::data_dir().and_then(|d| Store::open(&d)) {
            s.log(&super::now_string(), kind, detail);
        }
    }

    fn notify(&self, text: &str) {
        super::monitor::balloon("TetherLock: action failed", text);
    }
}

/// Entry in the Windows "Application" log, source "TetherLock".
fn windows_event(error: bool, text: &str) {
    unsafe {
        let source = RegisterEventSourceW(null(), wide("TetherLock").as_ptr());
        if source.is_null() {
            return;
        }
        let message = wide(text);
        let strings = [message.as_ptr()];
        let kind = if error { EVENTLOG_ERROR_TYPE } else { EVENTLOG_INFORMATION_TYPE };
        ReportEventW(source, kind, 0, 1, null_mut(), 1, 0, strings.as_ptr(), null());
        DeregisterEventSource(source);
    }
}

#[link(name = "user32")]
extern "system" {
    fn LockWorkStation() -> i32;
}
