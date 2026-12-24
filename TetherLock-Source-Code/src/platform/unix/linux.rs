//! What differs on Linux: text shown to the user, autostart, notifications.
use anyhow::{Context, Result};
use std::path::PathBuf;
use tetherlock_core::dispatch::Names;
use tetherlock_core::model::Action;

pub const OS_NAME: &str = "Linux";
pub const LOCK_NOTE: &str = "Locks your desktop session";
pub const RESTART_NOTE: &str = "Restarts the computer";
pub const SHELL_NOTE: &str = "Runs with /bin/sh and your permissions. Only authorize commands you know.";
pub const SIGN_IN_LABEL: &str = "Start monitoring when I sign in";
pub const AUTOSTART_NOTE: &str = "Writes one file in ~/.config/autostart. Turn it off before deleting the folder.";
pub const SLEEP_HINT: Option<&str> = None;
pub const FORCE_LABEL: &str = "Ignore programs that ask to delay it (unsaved work is lost)";
pub const HIBERNATE_OFF: &str = "Hibernation is not available on this computer: the action would fail and the session would be locked.";
pub const NO_VOLUME: &str = "The key has no mounted volume: open it in the file manager, then try again";
pub const NAMES: Names = Names {
    lock: "loginctl lock-session",
    sleep: "systemctl suspend",
    hibernate: "systemctl hibernate",
    restart: "systemctl reboot(",
    power_off: "systemctl poweroff(",
    hibernate_help: "it needs a swap area large enough and support from the distribution",
};

pub fn supports(_: Action) -> bool {
    true
}

fn autostart_file() -> Result<PathBuf> {
    let config = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => super::home()?.join(".config"),
    };
    Ok(config.join("autostart/tetherlock.desktop"))
}

/// The only write outside the portable folder, and only if the user asks.
pub fn set_autostart(enabled: bool) -> Result<()> {
    let file = autostart_file()?;
    if !enabled {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    // Quoting rules of the Desktop Entry specification.
    let exe = std::env::current_exe()?.display().to_string();
    let mut quoted = String::new();
    for c in exe.chars() {
        match c {
            '"' | '`' | '$' => quoted.extend(['\\', '\\', c]),
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    std::fs::create_dir_all(file.parent().context("Invalid path")?)?;
    std::fs::write(&file, format!("[Desktop Entry]\nType=Application\nName=TetherLock\nExec=\"{quoted}\" --monitor\nTerminal=false\n"))?;
    Ok(())
}

pub fn notification(title: &str, text: &str) {
    let _ = super::detach(std::process::Command::new("notify-send").args(["--urgency=critical", "--app-name=TetherLock", "--", title, text]));
}

pub fn message_box(title: &str, text: &str) {
    eprintln!("{title}: {text}");
    notification(title, text);
}
