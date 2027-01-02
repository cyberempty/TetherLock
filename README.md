# TetherLock

**Turn a USB stick into a physical security key for your computer.**

Unplug the stick and TetherLock locks, suspends, hibernates, shuts down or restarts the computer, or runs a command of your choice.

![TetherLock dashboard](images/dashboard.png)

## Contents

- [Screenshots](#screenshots)
- [Package contents](#package-contents)
- [System requirements](#system-requirements)
- [Installation](#installation)
- [Tutorial](#tutorial)
- [Removal actions](#removal-actions)
- [Options](#options)
- [Logs](#logs)
- [Troubleshooting](#troubleshooting)
- [Security and limitations](#security-and-limitations)
- [Building from source](#building-from-source)
- [Project status](#project-status)
- [Third-party components](#third-party-components)

## Screenshots

The whole window takes the colour of the current state.

**Green: protected** (shown at the top of this page).

**Red: not protected.**

![Dashboard with protection off](images/dashboard-off.png)

**Orange: in between,** for example waiting for the key or counting down.

![Dashboard waiting for the key](images/dashboard-waiting.png)

**Light mode:** the button at the bottom of the menu switches between dark and light, and the choice is remembered.

![Dashboard in light mode](images/dashboard-light.png)

## Package contents

| Folder | Contents |
|---|---|
| `TetherLock-Portable-Windows` | Program for Windows (64-bit) |
| `TetherLock-Portable-Linux` | Program for Linux (x86-64) |
| `TetherLock-Source-Code` | Complete source code |
| `images` | Screenshots used in this document (taken on Linux with a simulated key) |

## System requirements

**Windows:** Windows 10 or 11, 64-bit.

**Linux:**
- x86-64 with systemd (`loginctl`, `systemctl`, `busctl`)
- glibc 2.39 or later (for example Ubuntu 24.04)
- an X11 or Wayland desktop
- for notifications, `notify-send` (package `libnotify-bin`)
- for the tray icon on GNOME, the AppIndicator extension

**macOS:** no ready-made program is included. See [Building from source](#building-from-source).

## Installation

TetherLock is portable: there is no installer. **Keep it on the computer, not on the USB stick.**

### Windows

1. Unzip the package.
2. Copy the `TetherLock-Portable-Windows` folder to a place you will keep, for example `Documents`.
3. Double-click `TetherLock.exe`. The program is not code-signed: if SmartScreen appears, check that the file is the one you expect, then choose **More info > Run anyway**.

### Linux

1. Unzip the package and copy the `TetherLock-Portable-Linux` folder to your home folder.
2. Open a terminal in that folder and run:

```sh
chmod +x TetherLock
./TetherLock
```

3. Optional: to show the TetherLock icon in your app menu and taskbar, run `./install-menu-icon.sh` once. Being portable, TetherLock is not installed anywhere, so Linux has no icon to show until this is done; nothing outside your own user folders is changed, and moving the folder just means running it again.

### Upgrading

Open **Settings**, choose **Stop monitoring**, replace only the program file and keep the `data` folder: it holds your keys and settings.

### Uninstalling

Turn off **Start monitoring when I sign in**, choose **Stop monitoring**, then delete the folder.

## Tutorial

Save your work before the first test.

### 1. Register a USB stick

Plug in the stick and open **Add a key** (on Linux it must be mounted). Press **Select**, type a name if you like, keep or change the folder name and press **Register**. A small folder is created on the stick; your files are not touched.

![Add a key page](images/add-key.png)

### 2. Check your keys

**My keys** lists the registered sticks. You can rename one (**Save name**), check it (**Verify**) or **Remove** it. You can register more than one.

![My keys page](images/my-keys.png)

### 3. Choose what happens

In **Removal action** pick one action; start with **Lock the computer**. Below you can set a delay (a preset or **Custom**, up to 600 seconds), cancel the action if the key is plugged back in during the delay, and re-arm automatically when the key returns.

![Removal action page](images/removal-action.png)

### 4. Arm and test

On the **Dashboard** press **Arm protection**. The window turns green and shows **Protected**. Unplug the stick: the chosen action runs. Press **Disarm protection** to switch it off.

![Protected dashboard](images/dashboard.png)

You can close the window: monitoring continues in the background. Start TetherLock again to reopen it.

### 5. Settings

- **PIN (optional):** 4 to 64 characters, asked before disarming.
- **Startup:** start monitoring when you sign in.
- **Recognition:** also require the registration file on the key.
- **Background monitoring:** stop TetherLock completely.

![Settings page](images/settings.png)

### 6. Event log

**Event log** shows what happened. **Export CSV** saves it and **Clear log** empties it.

### The window

There is no separate title bar: drag the top edge to move the window, double-click it to maximise, and use the three buttons at the top right.

## Removal actions

| Action | What it does | Notes |
|---|---|---|
| Lock the computer | Locks the session | Recommended for the first test |
| Sleep | Locks, then suspends | Check the result on PCs with Modern Standby |
| Hibernate | Locks, then hibernates | Must be enabled on the system; not available on macOS |
| Shut down | Powers off | |
| Restart | Reboots | |
| Custom command | Runs your command | Must be approved with **Authorize this command** |

If an action fails, the error is logged, a notification is shown and the session is locked as a precaution. Shut down and restart count as failed if they have not started within 30 seconds.

## Options

| Option | Effect |
|---|---|
| Delay | Waits before acting |
| Cancel if the key is plugged back in | Reinserting the key during the delay stops the action |
| Re-arm automatically | Protection resumes when the key returns |
| Force programs to close | Applies to shut down and restart; unsaved work is lost |
| PIN | Required to disarm, stop the monitor or remove a key while armed |
| Start monitoring when I sign in | Starts TetherLock with your session |

You can register several keys; unplugging a connected one triggers the action.

On Windows and Linux the tray icon shows the state: green for protected; red for disarmed, suspended or error; no dot while waiting for a key.

## Logs

The **Event log** page shows what happened and can be exported to CSV. Actions are also written to the system log:
- Windows: *Event Viewer > Windows Logs > Application*, source `TetherLock`
- Linux: `journalctl -t TetherLock`

## Troubleshooting

| Problem | Solution |
|---|---|
| The USB stick is not listed | Press **Refresh list**. On Linux the stick must be mounted to be registered. For diagnosis, start the program with `--list-devices` and read `data/devices.json`. |
| The program folder was moved | Stop monitoring first, then start from the new location. Turn **Start monitoring when I sign in** off and on again. |
| The tray icon is missing | Windows: look among the hidden icons. GNOME: install the AppIndicator extension. |
| Hibernate fails | Windows: run `powercfg /hibernate on` as administrator. Linux: make sure there is enough swap space. |
| Shut down or restart does not start | A program or policy is blocking it; see **Force programs to close**. |
| The computer does something other than the chosen action | Export the event log to CSV to see which call was made. |
| Forgotten PIN | Close TetherLock, including the background process, and delete `data/tetherlock.db`. Settings, keys and log are lost. |
| Linux "Safely remove" triggers the action | Some file managers power off the USB port, which counts as removal. |

## Security and limitations

TetherLock recognizes a key by vendor, model, capacity and serial number, not by drive letter. A stick without a serial number is also identified by a registration file, which can be copied.

TetherLock is a convenience and deterrence tool:
- It is not an antivirus or firewall and does not protect the BIOS/UEFI.
- It does not encrypt files. Use BitLocker, LUKS or FileVault for that.
- It cannot stop anyone from unplugging the key, forcing a restart or cutting the power.
- Someone using an unlocked session can switch it off, especially without a PIN.
- Many ordinary USB sticks can be cloned or imitated.
- Anyone who can write to the program folder can change its settings.

**Privacy:** there is no telemetry and no network communication. Settings and logs stay in the `data` folder next to the program. Outside it, TetherLock only creates the registration folder on the stick, the autostart entry if enabled, and, on Linux and macOS, a private key file if you authorize a custom command. The PIN is stored only as an Argon2id hash, with a 30-second block after 5 wrong attempts.

## Building from source

TetherLock is written in Rust, with egui for the interface, drawn in software so that no graphics driver is loaded and SQLite for storage.

Install Rust from https://rustup.rs. Windows also needs the Visual Studio C++ Build Tools with the Windows SDK; macOS needs the Xcode command line tools (`xcode-select --install`).

```sh
cd TetherLock-Source-Code
cargo test
cargo build --release
```

The program is written to `target/release/`. The included programs were built on Linux (the Windows one with the `x86_64-pc-windows-gnu` target; an MSVC build has not been tried).

**macOS:** the code has only been type-checked, never built or run. The resulting app is not notarized (`xattr -d com.apple.quarantine TetherLock` removes the download flag), has no menu bar icon and no hibernate, locks the screen with an unofficial Apple function, and asks for permission before the first shut down or restart.

### Source layout

```
TetherLock-Source-Code/
├── src/
│   ├── main.rs           entry point: window, monitor or watchdog
│   ├── core/             shared logic: states, actions, database, PIN, detection
│   ├── gui/              the window and its software renderer, identical on every system
│   └── platform/
│       ├── windows/      Windows APIs
│       └── unix/         Linux and macOS
├── assets/               icons and Windows resources (`generate-icons.py` rebuilds the icons)
├── tests/                automated tests
├── scripts/              end-to-end tests
└── Cargo.toml            project definition
```

One executable runs in three modes: the window, the background monitor (`--monitor`) and a watchdog (`--watchdog`). They share state through `data/tetherlock.db`.

### End-to-end tests

These need a program built with `--features simulate`, which reads keys from `data/sim.json`. Never distribute such a build.

| Script | Runs on | Checks |
|---|---|---|
| `scripts/test-protection-states-windows.sh <exe>` | Linux with Wine | Protection states |
| `scripts/test-removal-actions-windows.sh <exe>` | Linux with Wine | Windows calls made by each action |
| `scripts/test-removal-actions-linux.sh <binary>` | Linux | Commands used by each action |

## Project status

| System | Status |
|---|---|
| Windows | Removal actions verified only under Wine with a simulated key; the new interface has been built but not yet run on Windows |
| Linux | Tested with a simulated key and stand-in system commands; not yet on real hardware |
| macOS | Source code only; never built or run |

Test each action on your own computer before relying on it.

## Third-party components

Each program folder contains `THIRD-PARTY-LICENSES.txt`, listing the open source components used and their license texts. Keep it with the program when you share it.
