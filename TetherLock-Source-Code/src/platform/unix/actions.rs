//! The real system calls behind `tetherlock_core::dispatch`.
use anyhow::{bail, Context, Result};
use argon2::Argon2;
use rand::RngCore;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::process::Command;
use std::time::Duration;
use tetherlock_core::dispatch::{Names, System};
use tetherlock_core::model::Config;
use tetherlock_core::store::Store;

/// Random key of this user on this computer, kept outside the portable folder.
fn user_key(create: bool) -> Result<[u8; 32]> {
    let dir = super::home()?.join(if cfg!(target_os = "macos") { "Library/Application Support/tetherlock" } else { ".config/tetherlock" });
    let file = dir.join("command.key");
    let mut key = [0u8; 32];
    if create && !file.exists() {
        std::fs::create_dir_all(&dir)?;
        rand::rngs::OsRng.fill_bytes(&mut key);
        std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&file)?.write_all(&key)?;
    }
    std::fs::File::open(&file)?.read_exact(&mut key)?;
    Ok(key)
}

fn seal(command: &str, key: &[u8; 32]) -> Option<Vec<u8>> {
    let mut out = vec![0u8; 32];
    Argon2::default().hash_password_into(command.as_bytes(), key, &mut out).ok()?;
    Some(out)
}

pub fn authorize_command(command: &str) -> Result<Vec<u8>> {
    let key = user_key(true).context("Authorization failed")?;
    seal(command, &key).context("Authorization failed")
}

/// The command is valid only if authorized by this user on this computer.
pub fn command_authorized(c: &Config) -> bool {
    // Checked on every frame of the window: remember the last answer.
    thread_local!(static LAST: std::cell::RefCell<(String, Vec<u8>, bool)> = Default::default());
    if c.command.trim().is_empty() || c.command_auth.is_empty() {
        return false;
    }
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        if last.0 != c.command || last.1 != c.command_auth {
            let ok = user_key(false).ok().and_then(|k| seal(&c.command, &k)).is_some_and(|s| s == c.command_auth);
            *last = (c.command.clone(), c.command_auth.clone(), ok);
        }
        last.2
    })
}

/// Runs a program and turns a failure into an error with its message.
fn run(program: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(program).args(args).output().with_context(|| format!("cannot run {program}"))?;
    if !out.status.success() {
        bail!("{program} {} ended with {}: {}", args.join(" "), out.status, String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(target_os = "linux")]
pub fn hibernate_available() -> bool {
    // Asked at most every few seconds: the window calls this on every frame.
    thread_local!(static LAST: std::cell::Cell<Option<(std::time::Instant, bool)>> = Default::default());
    if let Some((at, answer)) = LAST.get() {
        if at.elapsed() < Duration::from_secs(5) {
            return answer;
        }
    }
    let answer = run("busctl", &["call", "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "CanHibernate"])
        .is_ok_and(|s| s.contains("\"yes\"") || s.contains("\"challenge\""));
    LAST.set(Some((std::time::Instant::now(), answer)));
    answer
}

#[cfg(target_os = "macos")]
pub fn hibernate_available() -> bool {
    false
}

#[cfg(target_os = "linux")]
fn lock_screen() -> Result<()> {
    match std::env::var("XDG_SESSION_ID") {
        Ok(id) if !id.is_empty() => run("loginctl", &["lock-session", &id])?,
        _ => run("loginctl", &["lock-session"])?,
    };
    Ok(())
}

#[cfg(target_os = "macos")]
fn lock_screen() -> Result<()> {
    // There is no public API to lock immediately; this is the call behind the
    // "Lock Screen" menu item.
    unsafe {
        let library = libc::dlopen(c"/System/Library/PrivateFrameworks/login.framework/Versions/Current/login".as_ptr(), libc::RTLD_NOW);
        if library.is_null() {
            bail!("the login framework is not available");
        }
        let symbol = libc::dlsym(library, c"SACLockScreenImmediate".as_ptr());
        if symbol.is_null() {
            bail!("SACLockScreenImmediate is not available on this version of macOS");
        }
        let lock: extern "C" fn() -> i32 = std::mem::transmute(symbol);
        let code = lock();
        if code != 0 {
            bail!("SACLockScreenImmediate failed (error {code})");
        }
    }
    Ok(())
}

pub struct Desktop;

impl System for Desktop {
    fn names(&self) -> Names {
        super::NAMES
    }

    fn lock(&self) -> Result<()> {
        lock_screen()
    }

    fn settle_after_lock(&self) {
        std::thread::sleep(Duration::from_millis(700));
    }

    fn hibernate_available(&self) -> bool {
        hibernate_available()
    }

    #[cfg(target_os = "linux")]
    fn suspend(&self, hibernate: bool) -> Result<()> {
        run("systemctl", &["--no-ask-password", if hibernate { "hibernate" } else { "suspend" }]).map(drop)
    }

    #[cfg(target_os = "macos")]
    fn suspend(&self, hibernate: bool) -> Result<()> {
        if hibernate {
            bail!("macOS has no hibernation command");
        }
        run("/usr/bin/pmset", &["sleepnow"]).map(drop)
    }

    #[cfg(target_os = "linux")]
    fn power_off(&self, restart: bool, force: bool) -> Result<()> {
        let mut args = vec!["--no-ask-password"];
        if force {
            args.push("--check-inhibitors=no");
        }
        args.push(if restart { "reboot" } else { "poweroff" });
        run("systemctl", &args).map(drop)
    }

    #[cfg(target_os = "macos")]
    fn power_off(&self, restart: bool, _force: bool) -> Result<()> {
        let verb = if restart { "restart" } else { "shut down" };
        run("/usr/bin/osascript", &["-e", &format!("tell application \"System Events\" to {verb}")]).map(drop)
    }

    fn shutdown_started(&self) -> bool {
        std::thread::sleep(Duration::from_secs(30));
        // On Linux systemd says so. On macOS still running means not started.
        cfg!(target_os = "linux")
            && Command::new("systemctl").arg("is-system-running").output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "stopping")
    }

    fn command(&self, c: &Config) -> Result<()> {
        if !command_authorized(c) {
            bail!("command not authorized on this computer");
        }
        let status = Command::new("/bin/sh").arg("-c").arg(&c.command).current_dir(super::base_dir()?).status()?;
        if !status.success() {
            bail!("the command ended with {status}");
        }
        Ok(())
    }

    fn record(&self, kind: &str, detail: &str) {
        super::system_log(&format!("{kind}: {detail}"));
        if let Ok(s) = super::data_dir().and_then(|d| Store::open(&d)) {
            s.log(&super::now_string(), kind, detail);
        }
    }

    fn notify(&self, text: &str) {
        super::notification("TetherLock: action failed", text);
    }
}
