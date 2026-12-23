# TetherLock

TetherLock is a portable Windows program that turns a USB flash drive into a physical security key. When the registered drive is unplugged, the computer reacts.

## Features
- Optional PIN (Argon2id hash, 30 s lockout after 5 wrong tries). While armed it is required to disarm, stop monitoring, or remove a key, and settings are locked until unlocked with the PIN. The PIN is always typed inside the main window, including for requests from the tray menu.
- Named keys (for example “Keychain” or “Backup”), shown in the Dashboard, device list, notifications and event log.
- Several USB keys can be registered. Unplugging any connected one runs the action; other connected keys then re-arm if automatic re-arming is on.
- Tray indicator and tooltip: green dot `TetherLock — Armed`; red dot `TetherLock — Disarmed` (disarmed, sleeping or monitor error); no dot `TetherLock — Standby` (no registered key, or waiting for one). Stopping the monitor removes the icon.
- USB hardware detection by vendor ID, product ID, capacity and serial number, not drive letter.
- Removal actions: lock, sleep, hibernate, shut down, restart or a custom command, with optional delay and cancel on reconnect.
- Event-driven background monitor (Windows Plug and Play notifications, `WM_DEVICECHANGE`): a timer runs only while something is pending. Closing or minimizing the window exits the window process and leaves the tray monitor.
- Portable: no installation, no administrator rights, no telemetry.
- Event log with CSV export.

## Requirements and stack
Windows 10 or 11, 64-bit. Rust, egui/eframe, Windows API (`windows-sys`), SQLite (bundled). TetherLock does not use Tauri, so WebView2 is not needed.

## When an action fails
Each action uses only its own Windows call. A failure is written to the app's Event log and to the Windows Application log (source `TetherLock`), and a tray notification is shown. Sleep is never used in its place; the session is locked as a precaution. Shut down and Restart count as failed if Windows has not started them within 30 seconds.

## Folder layout
    TetherLock/
      README.md
      code/                     source (src/, tests/, assets/)
      TetherLock - portable/    TetherLock.exe, README.txt, licenses
The program creates a `data` folder next to the executable for `tetherlock.db`.

## Build from source
1. Install Rust from https://rustup.rs and the Visual Studio C++ Build Tools (with the Windows SDK).
2. Open a terminal in `code/`.
3. Run `cargo test`, then `cargo build --release`.
4. Copy `target\release\TetherLock.exe` into the portable folder.

The shipped executable was cross-compiled on Linux for `x86_64-pc-windows-gnu`. An MSVC build has not been tried. `tests/e2e_wine.sh` runs the monitor under Wine with a simulated key and needs an exe built with `--features simulate`. `tests/e2e_wine_actions.sh` removes a simulated key once per action and lists the Windows calls made. `python assets/logo.py` regenerates the icons.

## Using the portable version
1. Copy `TetherLock - portable` to the computer, not to the key drive.
2. Run `TetherLock.exe`.
3. In **USB Devices**, select the drive and register it. Name it there or later in **Registered Keys**.
4. In **Removal action**, choose what happens and the delay.
5. In **Dashboard**, arm protection.

First test with **Lock the computer** and your work saved. Then check that “Safely Remove Hardware” does not trigger, and that physically unplugging does.

## Security notes and limitations
- TetherLock is not an antivirus or firewall, does not lock the BIOS/UEFI, and does not encrypt files. Use BitLocker to protect data at rest.
- It cannot prevent physical removal, a forced restart or power-off.
- Someone using an unlocked session can disarm it. Common USB drives can be cloned.
- Anyone who can write to the program folder can change its settings. A custom command is additionally protected with Windows DPAPI.
- The only writes outside the folder are the registration folder on the USB key and the optional autostart Registry entry.

## Troubleshooting
Forgot the PIN? End TetherLock in Task Manager and delete `data\tetherlock.db`. This resets all settings, keys and the log.

| Problem | What to do |
| --- | --- |
| Drive not listed | Click **Refresh list**, or run `TetherLock.exe --list-devices` and read `data\devices.json`. |
| SmartScreen warning | The executable is not code-signed. |
| Moved the folder | Stop monitoring first, then open the program from the new location. |
| No tray icon | Check the hidden icons area, or open TetherLock and click **Start monitoring**. |
| Hibernate fails and locks | Hibernation is disabled in Windows: run `powercfg /hibernate on` as administrator. |
| Restart or shut down waits | Programs have unsaved work; see the force option. |
