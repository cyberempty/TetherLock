//! Chooses the system calls for the configured removal action. No system
//! access here, so every branch is testable on any platform.
use crate::model::{Action, Config};
use anyhow::{bail, Result};

/// What each system calls its operations, for the event log.
pub struct Names {
    pub lock: &'static str,
    pub sleep: &'static str,
    pub hibernate: &'static str,
    pub restart: &'static str,
    pub power_off: &'static str,
    pub hibernate_help: &'static str,
}

pub const WINDOWS_NAMES: Names = Names {
    lock: "LockWorkStation",
    sleep: "SetSuspendState(hibernate=false)",
    hibernate: "SetSuspendState(hibernate=true)",
    restart: "ExitWindowsEx(restart",
    power_off: "ExitWindowsEx(power off",
    hibernate_help: "run \"powercfg /hibernate on\" as administrator",
};

/// The operating system as seen by the dispatcher.
pub trait System {
    fn names(&self) -> Names {
        WINDOWS_NAMES
    }
    fn lock(&self) -> Result<()>;
    /// Gives the asynchronous lock time to complete.
    fn settle_after_lock(&self);
    fn hibernate_available(&self) -> bool;
    fn suspend(&self, hibernate: bool) -> Result<()>;
    fn power_off(&self, restart: bool, force: bool) -> Result<()>;
    /// Blocks for a while; true if Windows really is shutting down.
    fn shutdown_started(&self) -> bool;
    fn command(&self, c: &Config) -> Result<()>;
    /// Writes to the event logs.
    fn record(&self, kind: &str, detail: &str);
    /// Shows a notification to the user.
    fn notify(&self, text: &str);
}

/// Runs exactly the configured action. A failure is recorded and notified;
/// another power state is never used instead. The only fallback is locking the
/// session, so that a failed action does not leave the computer open.
pub fn execute(c: &Config, sys: &dyn System) {
    let action = c.action;
    if let Err(e) = perform(c, sys) {
        let message = format!("{action:?} failed: {e:#}");
        sys.record("Error", &message);
        sys.notify(&message);
        if action != Action::Lock {
            match sys.lock() {
                Ok(()) => sys.record("Action", &format!("{action:?} failed: {} called to protect the session", sys.names().lock)),
                Err(e) => sys.record("Error", &format!("{e:#}")),
            }
        }
    }
}

fn perform(c: &Config, sys: &dyn System) -> Result<()> {
    let action = c.action;
    let names = sys.names();
    let calling = |api: &str| sys.record("Action", &format!("{action:?}: calling {api}"));
    match action {
        Action::Lock => {
            calling(names.lock);
            sys.lock()?;
        }
        Action::Sleep | Action::Hibernate => {
            let hibernate = action == Action::Hibernate;
            if hibernate && !sys.hibernate_available() {
                bail!("hibernation is not available on this computer ({})", names.hibernate_help);
            }
            // So that waking the computer asks for the password.
            calling(names.lock);
            if let Err(e) = sys.lock() {
                sys.record("Error", &format!("{e:#}"));
            }
            sys.settle_after_lock();
            calling(if hibernate { names.hibernate } else { names.sleep });
            sys.suspend(hibernate)?;
        }
        Action::Shutdown | Action::Restart => {
            // No lock first: on a locked session Windows may not complete an
            // unforced shutdown.
            let restart = action == Action::Restart;
            let force = if c.force_shutdown { ", forced" } else { "" };
            calling(&format!("{}{force})", if restart { names.restart } else { names.power_off }));
            sys.power_off(restart, c.force_shutdown)?;
            if !sys.shutdown_started() {
                bail!("the system accepted the request but did not start it: a program or a policy is blocking it (see \"Force programs to close\")");
            }
        }
        Action::Command => {
            calling("custom command");
            sys.command(c)?;
        }
    }
    Ok(())
}
