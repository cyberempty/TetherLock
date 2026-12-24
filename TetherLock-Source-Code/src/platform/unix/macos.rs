//! What differs on macOS: text shown to the user, autostart, notifications.
use anyhow::{Context, Result};
use std::path::PathBuf;
use std::process::Command;
use tetherlock_core::dispatch::Names;
use tetherlock_core::model::Action;

pub const OS_NAME: &str = "macOS";
pub const LOCK_NOTE: &str = "Locks the screen";
pub const RESTART_NOTE: &str = "Restarts the Mac";
pub const SHELL_NOTE: &str = "Runs with /bin/sh and your permissions. Only authorize commands you know.";
pub const SIGN_IN_LABEL: &str = "Start monitoring when I log in";
pub const AUTOSTART_NOTE: &str = "Writes one file in ~/Library/LaunchAgents. Turn it off before deleting the folder.";
pub const SLEEP_HINT: Option<&str> = None;
pub const FORCE_LABEL: &str = "Force programs to close (not available on macOS: ignored)";
pub const HIBERNATE_OFF: &str = "Hibernation is not available on macOS.";
pub const NO_VOLUME: &str = "The key has no mounted volume";
pub const NAMES: Names = Names {
    lock: "SACLockScreenImmediate",
    sleep: "pmset sleepnow",
    hibernate: "(no hibernation)",
    restart: "System Events restart(",
    power_off: "System Events shut down(",
    hibernate_help: "macOS has no command for it",
};

pub fn supports(action: Action) -> bool {
    action != Action::Hibernate
}

/// The only write outside the portable folder, and only if the user asks.
pub fn set_autostart(enabled: bool) -> Result<()> {
    let file: PathBuf = super::home()?.join("Library/LaunchAgents/com.tetherlock.monitor.plist");
    if !enabled {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    let exe = std::env::current_exe()?.display().to_string().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    std::fs::create_dir_all(file.parent().context("Invalid path")?)?;
    std::fs::write(
        &file,
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>com.tetherlock.monitor</string>\n\
             <key>ProgramArguments</key><array><string>{exe}</string><string>--monitor</string></array>\n<key>RunAtLoad</key><true/>\n</dict></plist>\n"
        ),
    )?;
    Ok(())
}

/// Text is passed as arguments, never inside the script.
fn osascript(line: &str, title: &str, text: &str) {
    let _ = super::detach(Command::new("osascript").args(["-e", "on run argv", "-e", line, "-e", "end run", title, text]));
}

pub fn notification(title: &str, text: &str) {
    osascript("display notification (item 2 of argv) with title (item 1 of argv)", title, text);
}

pub fn message_box(title: &str, text: &str) {
    eprintln!("{title}: {text}");
    osascript("display alert (item 1 of argv) message (item 2 of argv)", title, text);
}
