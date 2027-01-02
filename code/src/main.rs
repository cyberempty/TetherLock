#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod gui;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    win::quiet_disk_errors();
    let result = match args.first().map(String::as_str) {
        Some("--monitor") => win::monitor::run(),
        Some("--watchdog") => win::monitor::watchdog(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0)),
        // Diagnostics: writes what is detected to data\devices.json.
        Some("--list-devices") => win::devices::dump(),
        _ => gui::run(),
    };
    if let Err(e) = result {
        win::message_box("TetherLock", &format!("Error: {e:#}"));
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("TetherLock only runs on Windows.");
}
