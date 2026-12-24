#![cfg_attr(windows, windows_subsystem = "windows")]

mod gui;
#[cfg(windows)]
#[path = "platform/windows/mod.rs"]
mod sys;
#[cfg(unix)]
#[path = "platform/unix/mod.rs"]
mod sys;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    sys::quiet_disk_errors();
    let result = match args.first().map(String::as_str) {
        Some("--monitor") => sys::monitor::run(),
        #[cfg(windows)]
        Some("--watchdog") => sys::monitor::watchdog(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0)),
        #[cfg(unix)]
        Some("--watchdog") => sys::monitor::watchdog(),
        // Diagnostics: writes what is detected to data/devices.json.
        Some("--list-devices") => sys::devices::dump(),
        _ => gui::run(),
    };
    if let Err(e) = result {
        sys::message_box("TetherLock", &format!("Error: {e:#}"));
        std::process::exit(1);
    }
}
