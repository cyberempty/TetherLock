//! Background monitor. It looks at the USB drives a few times a second.
use super::*;
use super::{actions, devices};
use anyhow::{Context, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};
use tetherlock_core::dispatch;
use tetherlock_core::model::{Config, UsbDevice};
use tetherlock_core::monitor::{Host, Watcher};
use tetherlock_core::store::Store;

/// Listing drives on macOS starts two programs, so it is done less often.
const INTERVAL: Duration = Duration::from_millis(if cfg!(target_os = "macos") { 1000 } else { 500 });

static TERMINATE: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    TERMINATE.store(true, Ordering::Relaxed);
}

struct Unix;

impl Host for Unix {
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
        std::thread::spawn(move || dispatch::execute(&config, &actions::Desktop));
    }
}

#[cfg(target_os = "linux")]
use super::tray::Tray;

/// macOS has no menu bar icon yet: the window controls the monitor.
#[cfg(target_os = "macos")]
struct Tray;
#[cfg(target_os = "macos")]
impl Tray {
    fn start() -> Result<Tray> {
        Ok(Tray)
    }
    fn update(&self, _: &Watcher) {}
    fn requests(&self, _: &Watcher) -> bool {
        false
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
    let mut watcher = Watcher::new(store, config);
    watcher.log(&Unix, "Monitor", "Started");
    if unclean {
        watcher.log(&Unix, "Error", "The previous monitor session ended unexpectedly");
    }
    if watcher.config.autostart {
        let _ = set_autostart(true); // refreshes the path if the folder was moved
    }
    // Signing out ends the monitor with a signal: that is a normal exit.
    unsafe {
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::signal(signal, on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t);
        }
    }
    let tray = match Tray::start() {
        Ok(t) => Some(t),
        Err(e) => {
            watcher.log(&Unix, "Error", &format!("No tray icon ({e:#}): monitoring works, use the window to control it"));
            None
        }
    };
    let _ = spawn_self(&["--watchdog"]);

    let start = Instant::now();
    let mut wall = SystemTime::now();
    let reason = loop {
        if TERMINATE.load(Ordering::Relaxed) {
            break "Session ending or process terminated";
        }
        if watcher.store.flag("stop_requested") {
            break "Stopped by the user";
        }
        let now = start.elapsed().as_millis() as u64;
        // A jump of the clock means the computer slept: give drives time to return.
        if wall.elapsed().is_ok_and(|gap| gap > Duration::from_secs(5)) {
            watcher.engine.resume(now);
        }
        wall = SystemTime::now();
        watcher.tick(&Unix, now);
        if let Some(t) = &tray {
            if t.requests(&watcher) {
                break "Stopped by the user";
            }
            t.update(&watcher);
        }
        std::thread::sleep(INTERVAL);
    };
    watcher.store.set_flag("clean_exit", true)?;
    watcher.log(&Unix, "Monitor", reason);
    Ok(())
}

/// Warns if the monitor ends without having been stopped.
pub fn watchdog() -> Result<()> {
    // The monitor holds its lock for as long as it lives.
    std::thread::sleep(Duration::from_millis(500));
    while monitor_running() {
        std::thread::sleep(Duration::from_secs(1));
    }
    std::thread::sleep(Duration::from_millis(1500));
    let store = Store::open(&data_dir()?)?;
    if !store.flag("clean_exit") && !monitor_running() {
        store.log(&now_string(), "Error", "The monitor stopped unexpectedly: protection is NOT active");
        message_box("TetherLock", "Monitoring stopped unexpectedly. Protection is NOT active: open TetherLock to restart it.");
    }
    Ok(())
}
