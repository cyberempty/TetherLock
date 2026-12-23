//! Monitor process: independent of the window, lives in the system tray.
//! Event driven: it sleeps until Windows reports a change (no polling).
use super::devices::{self, Node};
use super::*;
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use tetherlock_core::dispatch;
use tetherlock_core::engine::{combine, indicator, Engine, Event, Indicator, Presence, Settings, State, RESUME_GRACE_MS};
use tetherlock_core::model::{Config, MonitorStatus, Registration, UsbDevice};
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
/// Extra checks after a device event, while Windows finishes (ms).
const SETTLE_MS: [u64; 3] = [300, 1500, 4000];

struct Monitor {
    store: Store,
    engine: Engine,
    config: Config,
    registrations: Vec<Registration>,
    /// Registered keys seen connected, with their token.
    watched: Vec<(String, UsbDevice)>,
    suspended: bool,
    /// Last known state of each key, for the event log.
    seen: std::collections::HashMap<String, Presence>,
    /// Names of the keys behind the latest removal.
    removed: String,
    settle: Vec<u64>,
    last_presence: Presence,
    last_status: String,
    error: String,
    tray_text: String,
}

thread_local! {
    static MONITOR: RefCell<Option<Monitor>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Monitor) -> R) -> Option<R> {
    MONITOR.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

impl Monitor {
    fn log(&self, kind: &str, detail: &str) {
        self.store.log(&now_string(), kind, detail);
    }

    fn set_error(&mut self, e: String) {
        if self.error != e {
            if !e.is_empty() {
                self.log("Error", &e);
            }
            self.error = e;
        }
    }

    fn presence(&mut self) -> Presence {
        // Keys that left are forgotten while disarmed, or once their removal was handled.
        if !self.config.armed || self.engine.state == State::Triggered {
            let mut left = Vec::new();
            for (token, d) in &self.watched {
                if matches!(devices::node_state(&d.instance_id), Node::Gone) && self.seen.get(token) != Some(&Presence::Absent) {
                    left.extend(self.registrations.iter().find(|r| &r.token == token).map(Registration::label));
                }
            }
            for name in left {
                self.log("USB", &format!("Disconnected: {name}"));
            }
            self.watched.retain(|(_, d)| !matches!(devices::node_state(&d.instance_id), Node::Gone));
        }
        let list = match devices::list() {
            Ok(l) => l,
            Err(e) => {
                self.set_error(format!("{e:#}"));
                return Presence::Unknown;
            }
        };
        let require = self.config.require_token;
        for reg in &self.registrations {
            let found = list.iter().find(|d| {
                reg.matches(d, require, |d| d.volumes.iter().any(|v| tetherlock_core::usbfiles::find_folder(v.root.as_ref(), &reg.token).is_some()))
            });
            if let Some(d) = found {
                self.watched.retain(|(token, _)| token != &reg.token);
                self.watched.push((reg.token.clone(), d.clone()));
            }
        }
        let states: Vec<Presence> = self
            .watched
            .iter()
            .map(|(_, d)| match devices::node_state(&d.instance_id) {
                Node::Present => Presence::Present,
                Node::Ejected => Presence::Ejected,
                Node::Gone => Presence::Absent,
                Node::Error => Presence::Unknown,
            })
            .collect();
        let mut gone = Vec::new();
        let mut changes = Vec::new();
        for ((token, _), state) in self.watched.iter().zip(&states) {
            let name = self.registrations.iter().find(|r| &r.token == token).map(Registration::label).unwrap_or_default();
            if *state == Presence::Absent {
                gone.push(name.clone());
            }
            if self.seen.insert(token.clone(), *state) != Some(*state) {
                let what = match state {
                    Presence::Present => "Connected",
                    Presence::Ejected => "Ejected but still inserted",
                    Presence::Absent => "Disconnected",
                    Presence::Unknown => "State unknown",
                };
                changes.push(format!("{what}: {name}"));
            }
        }
        for change in changes {
            self.log("USB", &change);
        }
        if !gone.is_empty() {
            self.removed = gone.join(", ");
        }
        // Forgotten keys must be logged again when they come back.
        let watched = &self.watched;
        self.seen.retain(|t, _| watched.iter().any(|(w, _)| w == t));
        combine(&states)
    }

    fn indicator(&self) -> Indicator {
        let interrupted = self.suspended || !self.error.is_empty();
        indicator(!self.registrations.is_empty(), self.config.armed, self.engine.state, interrupted)
    }

    fn tick(&mut self) {
        let now = unsafe { GetTickCount64() };
        let mut problem = String::new();
        match self.store.config() {
            Ok(c) => self.config = c,
            Err(e) => problem = format!("Configuration unreadable, using the last valid one: {e}"),
        }
        match self.store.registrations() {
            Ok(list) => {
                let kept = |t: &str| list.iter().any(|r| r.token == t);
                if self.registrations.iter().any(|r| !kept(&r.token)) {
                    self.engine = Engine::default();
                }
                self.watched.retain(|(t, _)| kept(t));
                self.registrations = list;
            }
            Err(e) => problem = format!("Registrations unreadable: {e}"),
        }

        let presence = self.presence();
        self.last_presence = presence;

        let on_key = self.watched.iter().any(|(_, d)| program_is_on(d));
        if on_key {
            problem = "The program is on the registered key: move it to the computer".into();
        }
        if !problem.is_empty() || presence != Presence::Unknown {
            self.set_error(problem);
        }

        let c = self.config.clone();
        let settings = Settings {
            armed: c.armed && !self.registrations.is_empty() && !on_key,
            delay_ms: u64::from(c.delay_secs) * 1000,
            cancel_on_reconnect: c.cancel_on_reconnect,
            auto_rearm: c.auto_rearm,
        };
        for event in self.engine.tick(now, presence, settings) {
            match event {
                Event::Armed => self.log("Protection", "Armed"),
                Event::Disarmed => self.log("Protection", "Disarmed"),
                Event::Rearmed => self.log("Protection", "Re-armed on reconnection"),
                Event::KeyRemoved => self.log("Alert", &format!("Key physically removed: {}", self.removed)),
                Event::Cancelled => self.log("Alert", "Cancelled: key reconnected in time"),
                Event::RequireManualRearm => {
                    let _ = self.store.update_config(|c| c.armed = false);
                    self.log("Protection", "Key returned: manual re-arm required");
                }
                Event::Trigger => {
                    self.log("Action", &format!("Triggered: {:?} \"{}\" ({})", c.action, c.action.label(), self.removed));
                    // Look again so that any other connected key is re-armed.
                    self.settle.push(now + 500);
                    let c = c.clone();
                    // In a thread: sleep blocks the call until resume.
                    std::thread::spawn(move || dispatch::execute(&c, &actions::Windows));
                }
            }
        }
        self.publish(now, presence);
    }

    fn state_name(&self) -> &'static str {
        match self.engine.state {
            State::Disarmed => "Disarmed",
            State::WaitingKey => "Waiting for key",
            State::Protected => "Protected",
            State::Countdown { .. } => "Countdown",
            State::Triggered => "Action executed",
        }
    }

    fn publish(&mut self, now: u64, presence: Presence) {
        let name = self.state_name().to_string();
        let countdown = match self.engine.state {
            State::Countdown { deadline_ms } => deadline_ms.saturating_sub(now).div_ceil(1000) as u32,
            _ => 0,
        };
        let status = MonitorStatus {
            pid: std::process::id(),
            state: name,
            presence: match presence {
                Presence::Present => "Connected",
                Presence::Ejected => "Ejected, still inserted",
                Presence::Absent => "Not connected",
                Presence::Unknown => "Unknown",
            }
            .into(),
            countdown_secs: countdown,
            error: self.error.clone(),
        };
        // Write only when something changed.
        let snapshot = serde_json::to_string(&status).unwrap_or_default();
        if snapshot != self.last_status && self.store.set_status(&status).is_ok() {
            self.last_status = snapshot;
        }
    }
}

fn notify_data(hwnd: HWND, state: Indicator, text: &str) -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = unsafe { zeroed() };
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = hwnd;
    n.uID = 1;
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.uCallbackMessage = WM_TRAY;
    // Icon resources from assets/app.rc.
    let icon: usize = match state {
        Indicator::Standby => 1,
        Indicator::Armed => 2,
        Indicator::Disarmed => 3,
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
        let state = m.indicator();
        let text = format!("TetherLock — {state:?}");
        if !force && text == m.tray_text {
            return None;
        }
        m.tray_text = text.clone();
        Some((m.indicator(), text))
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
        let _ = m.store.set_flag("clean_exit", true);
        m.log("Monitor", reason);
    });
    unsafe { DestroyWindow(hwnd) };
}

/// The menu runs its own message loop: no borrow is held, timers keep firing.
/// Arms a one-shot wake-up only when something is pending; otherwise no timer.
fn schedule(hwnd: HWND) {
    let next = with(|m| {
        let now = unsafe { GetTickCount64() };
        m.settle.retain(|&t| t > now);
        let mut wait = m.settle.iter().map(|t| t - now).min();
        let mut sooner = |v: u64| wait = Some(wait.map_or(v, |w| w.min(v)));
        if let State::Countdown { deadline_ms } = m.engine.state {
            sooner(deadline_ms.saturating_sub(now).min(1000));
        }
        if !m.error.is_empty() {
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
    let (armed, pin) = with(|m| (m.config.armed, !m.config.pin_hash.is_empty())).unwrap_or_default();
    // With a PIN set, anything that weakens an armed protection asks for it.
    let locked = armed && pin;
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, CMD_OPEN, wide("Open TetherLock").as_ptr());
        let (id, label) = if armed { (CMD_DISARM, "Disarm protection") } else { (CMD_ARM, "Arm protection") };
        AppendMenuW(menu, MF_STRING, id, wide(label).as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, CMD_EXIT, wide("Stop monitoring").as_ptr());
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, null()) as usize;
        DestroyMenu(menu);
        match choice {
            CMD_OPEN => open_ui(),
            CMD_DISARM if locked => ask_pin(REQUEST_DISARM),
            CMD_EXIT if locked => ask_pin(REQUEST_STOP),
            CMD_ARM | CMD_DISARM => {
                with(|m| {
                    if !m.registrations.is_empty() || choice == CMD_DISARM {
                        let _ = m.store.update_config(|c| c.armed = choice == CMD_ARM);
                    } else {
                        open_ui();
                    }
                });
                PostMessageW(hwnd, WM_RELOAD, 0, 0);
            }
            CMD_EXIT => exit_cleanly(hwnd, "Stopped by the user"),
            _ => {}
        }
    }
}

/// The PIN is typed in the main window: leave a request and show that window.
fn ask_pin(request: u64) {
    with(|m| {
        let _ = m.store.set_number("pin_request", request);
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
                if m.store.flag("stop_requested") {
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
                m.settle = SETTLE_MS.iter().map(|d| now + d).collect();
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
                    m.engine.suspend();
                    m.suspended = true;
                } else if wparam as u32 == PBT_APMRESUMEAUTOMATIC {
                    m.engine.resume(now);
                    m.suspended = false;
                    m.settle = vec![now + 2000, now + RESUME_GRACE_MS + 100];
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
                let _ = m.store.set_flag("clean_exit", true);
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
    let monitor = Monitor {
        store,
        engine: Engine::default(),
        config,
        registrations: Vec::new(),
        watched: Vec::new(),
        suspended: false,
        seen: Default::default(),
        removed: String::new(),
        settle: Vec::new(),
        last_presence: Presence::Unknown,
        last_status: String::new(),
        error: String::new(),
        tray_text: String::new(),
    };
    monitor.log("Monitor", "Started");
    if unclean {
        monitor.log("Error", "The previous monitor session ended unexpectedly");
    }
    if monitor.config.autostart {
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
