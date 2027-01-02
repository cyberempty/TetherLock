//! Monitor process: independent of the window, lives in the system tray.
//! Event driven: it sleeps until Windows reports a change (no polling).
use super::devices;
use super::*;
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use tetherlock_core::dispatch;
use tetherlock_core::engine::{Indicator, State, RESUME_GRACE_MS};
use tetherlock_core::monitor::{Host, Watcher};
use tetherlock_core::model::{Config, UsbDevice};
use tetherlock_core::store::Store;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const CMD_OPEN: usize = 1;
const CMD_ARM: usize = 2;
const CMD_DISARM: usize = 3;
const CMD_EXIT: usize = 4;
const CMD_QUIT: usize = 5;
/// Extra checks after a device event, while Windows finishes (ms).
const SETTLE_MS: [u64; 3] = [300, 1500, 4000];

struct Windows;

impl Host for Windows {
    fn devices(&self) -> Result<Vec<UsbDevice>> {
        devices::list()
    }
    fn node_state(&self, instance_id: &str) -> devices::Node {
        devices::node_state(instance_id)
    }
    fn program_is_on(&self, device: &UsbDevice) -> bool {
        program_is_on(device)
    }
    fn now_string(&self) -> String {
        now_string()
    }
    fn run_action(&self, config: Config) {
        // In a thread: sleep blocks the call until resume.
        std::thread::spawn(move || dispatch::execute(&config, &actions::Windows));
    }
}

struct Monitor {
    core: Watcher,
    tray_text: String,
}

thread_local! {
    static MONITOR: RefCell<Option<Monitor>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Monitor) -> R) -> Option<R> {
    MONITOR.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

impl Monitor {
    fn tick(&mut self) {
        self.core.tick(&Windows, unsafe { GetTickCount64() });
    }
    fn log(&self, kind: &str, detail: &str) {
        self.core.log(&Windows, kind, detail);
    }
}

fn notify_data(hwnd: HWND, state: Indicator, text: &str) -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = unsafe { zeroed() };
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = hwnd;
    n.uID = 1;
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.uCallbackMessage = WM_TRAY;
    // Icon resources from assets/tetherlock.rc.
    let icon: usize = match state {
        Indicator::Standby => 1,
        Indicator::Armed => 2,
        Indicator::Disarmed => 3,
        Indicator::Pending => 4,
    };
    n.hIcon = unsafe { LoadIconW(GetModuleHandleW(null()), icon as *const u16) };
    for (dst, src) in n.szTip.iter_mut().zip(wide(text).into_iter().take(127)) {
        *dst = src;
    }
    n
}

/// Notification from the tray icon. Callable from any thread.
pub fn balloon(title: &str, text: &str) {
    unsafe {
        let hwnd = FindWindowW(wide(MONITOR_CLASS).as_ptr(), null());
        if hwnd.is_null() {
            return;
        }
        let mut n: NOTIFYICONDATAW = zeroed();
        n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = hwnd;
        n.uID = 1;
        n.uFlags = NIF_INFO;
        n.dwInfoFlags = NIIF_ERROR;
        for (dst, src) in n.szInfoTitle.iter_mut().zip(wide(title).into_iter().take(63)) {
            *dst = src;
        }
        for (dst, src) in n.szInfo.iter_mut().zip(wide(text).into_iter().take(255)) {
            *dst = src;
        }
        Shell_NotifyIconW(NIM_MODIFY, &n);
    }
}

fn refresh_tray(hwnd: HWND, force: bool) {
    let change = with(|m| {
        let state = m.core.indicator();
        let text = format!("TetherLock — {state:?}");
        if !force && text == m.tray_text {
            return None;
        }
        m.tray_text = text.clone();
        Some((m.core.indicator(), text))
    })
    .flatten();
    if let Some((state, text)) = change {
        let n = notify_data(hwnd, state, &text);
        unsafe {
            if force || Shell_NotifyIconW(NIM_MODIFY, &n) == 0 {
                Shell_NotifyIconW(NIM_ADD, &n);
            }
        }
    }
}

fn exit_cleanly(hwnd: HWND, reason: &str) {
    with(|m| {
        let _ = m.core.store.set_flag("clean_exit", true);
        m.log("Monitor", reason);
    });
    unsafe { DestroyWindow(hwnd) };
}

/// The menu runs its own message loop: no borrow is held, timers keep firing.
/// Arms a one-shot wake-up only when something is pending; otherwise no timer.
fn schedule(hwnd: HWND) {
    let next = with(|m| {
        let now = unsafe { GetTickCount64() };
        m.core.settle.retain(|&t| t > now);
        let mut wait = m.core.settle.iter().map(|t| t - now).min();
        let mut sooner = |v: u64| wait = Some(wait.map_or(v, |w| w.min(v)));
        if let State::Countdown { deadline_ms } = m.core.engine.state {
            sooner(deadline_ms.saturating_sub(now).min(1000));
        }
        if !m.core.error.is_empty() {
            sooner(5000);
        }
        // Test builds have no real device events.
        if cfg!(feature = "simulate") {
            sooner(250);
        }
        wait
    })
    .flatten();
    unsafe {
        match next {
            Some(ms) => {
                SetTimer(hwnd, 1, ms.max(50) as u32, None);
            }
            None => {
                KillTimer(hwnd, 1);
            }
        }
    }
}

fn show_menu(hwnd: HWND) {
    let (armed, pin) = with(|m| (m.core.config.armed, !m.core.config.pin_hash.is_empty())).unwrap_or_default();
    // With a PIN set, anything that weakens an armed protection asks for it.
    let locked = armed && pin;
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, CMD_OPEN, wide("Open TetherLock").as_ptr());
        let (id, label) = if armed { (CMD_DISARM, "Disarm protection") } else { (CMD_ARM, "Arm protection") };
        AppendMenuW(menu, MF_STRING, id, wide(label).as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, CMD_EXIT, wide("Stop monitoring").as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_QUIT, wide("Exit").as_ptr());
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, null()) as usize;
        DestroyMenu(menu);
        match choice {
            CMD_OPEN => open_ui(),
            CMD_DISARM if locked => ask_pin(REQUEST_DISARM),
            CMD_EXIT if locked => ask_pin(REQUEST_STOP),
            CMD_QUIT if locked => ask_pin(REQUEST_EXIT),
            CMD_ARM | CMD_DISARM => {
                with(|m| {
                    if !m.core.registrations.is_empty() || choice == CMD_DISARM {
                        let _ = m.core.store.update_config(|c| c.armed = choice == CMD_ARM);
                    } else {
                        open_ui();
                    }
                });
                PostMessageW(hwnd, WM_RELOAD, 0, 0);
            }
            CMD_EXIT => exit_cleanly(hwnd, "Stopped by the user"),
            CMD_QUIT => {
                // A window may be open even without a PIN: have it close itself too.
                with(|m| {
                    let _ = m.core.store.set_flag("exit_requested", true);
                });
                exit_cleanly(hwnd, "Stopped by the user (Exit)");
            }
            _ => {}
        }
    }
}

/// The PIN is typed in the main window: leave a request and show that window.
fn ask_pin(request: u64) {
    with(|m| {
        let _ = m.core.store.set_number("pin_request", request);
    });
    if !focus_window() {
        open_ui();
    }
}

fn open_ui() {
    let _ = spawn_self(&[]);
}

static TASKBAR_CREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER | WM_RELOAD => {
            let stop = with(|m| {
                if m.core.store.flag("stop_requested") {
                    return true;
                }
                m.tick();
                false
            })
            .unwrap_or(false);
            if stop {
                exit_cleanly(hwnd, "Stopped from the window");
            } else {
                refresh_tray(hwnd, false);
                schedule(hwnd);
            }
            0
        }
        WM_DEVICECHANGE => {
            with(|m| {
                let now = GetTickCount64();
                m.core.settle = SETTLE_MS.iter().map(|d| now + d).collect();
                m.tick();
            });
            refresh_tray(hwnd, false);
            schedule(hwnd);
            1
        }
        WM_POWERBROADCAST => {
            with(|m| {
                let now = GetTickCount64();
                if wparam as u32 == PBT_APMSUSPEND {
                    m.core.engine.suspend();
                    m.core.suspended = true;
                } else if wparam as u32 == PBT_APMRESUMEAUTOMATIC {
                    m.core.engine.resume(now);
                    m.core.suspended = false;
                    m.core.settle = vec![now + 2000, now + RESUME_GRACE_MS + 100];
                }
            });
            refresh_tray(hwnd, false);
            schedule(hwnd);
            1
        }
        WM_TRAY => {
            match lparam as u32 {
                WM_LBUTTONDBLCLK => open_ui(),
                WM_RBUTTONUP => show_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_ENDSESSION if wparam != 0 => {
            with(|m| {
                let _ = m.core.store.set_flag("clean_exit", true);
                m.log("Monitor", "Windows session ending");
            });
            0
        }
        WM_DESTROY => {
            let n = notify_data(hwnd, Indicator::Standby, "");
            Shell_NotifyIconW(NIM_DELETE, &n);
            PostQuitMessage(0);
            0
        }
        m if m != 0 && m == TASKBAR_CREATED.load(std::sync::atomic::Ordering::Relaxed) => {
            refresh_tray(hwnd, true);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run() -> Result<()> {
    if !claim_monitor() {
        return Ok(());
    }
    let store = Store::open(&data_dir()?).context("Cannot open the database in the program folder")?;
    let unclean = !store.flag("clean_exit") && store.status()?.pid != 0;
    store.set_flag("clean_exit", false)?;
    store.set_flag("stop_requested", false)?;
    let config = store.config()?;
    let monitor = Monitor { core: Watcher::new(store, config), tray_text: String::new() };
    monitor.log("Monitor", "Started");
    if unclean {
        monitor.log("Error", "The previous monitor session ended unexpectedly");
    }
    if monitor.core.config.autostart {
        let _ = set_autostart(true); // refreshes the path if the folder was moved
    }
    MONITOR.with(|m| *m.borrow_mut() = Some(monitor));

    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide(MONITOR_CLASS);
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // Hidden top-level window, so it receives WM_DEVICECHANGE and power events.
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), instance, null());
        anyhow::ensure!(!hwnd.is_null(), "Could not create the monitor window");
        TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), std::sync::atomic::Ordering::Relaxed);
        with(Monitor::tick);
        refresh_tray(hwnd, true);
        schedule(hwnd);
        let _ = spawn_self(&["--watchdog", &std::process::id().to_string()]);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

/// Warns if the monitor ends without having been stopped.
pub fn watchdog(pid: u32) -> Result<()> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, INFINITE};
    const SYNCHRONIZE: u32 = 0x0010_0000;
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return Ok(());
        }
        WaitForSingleObject(h, INFINITE);
        CloseHandle(h);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        if GetSystemMetrics(SM_SHUTTINGDOWN) != 0 {
            return Ok(());
        }
    }
    let store = Store::open(&data_dir()?)?;
    if !store.flag("clean_exit") && !monitor_running() {
        store.log(&now_string(), "Error", "The monitor stopped unexpectedly: protection is NOT active");
        message_box("TetherLock", "Monitoring stopped unexpectedly.\n\nProtection is NOT active: open TetherLock to restart it.");
    }
    Ok(())
}
