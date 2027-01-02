//! Chooses the system calls for the configured removal action. No system
//! access here, so every branch is testable on any platform.
use crate::model::{Action, Config};
use anyhow::{bail, Result};

/// The operating system as seen by the dispatcher.
pub trait System {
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
                Ok(()) => sys.record("Action", &format!("{action:?} failed: LockWorkStation called to protect the session")),
                Err(e) => sys.record("Error", &format!("{e:#}")),
            }
        }
    }
}

fn perform(c: &Config, sys: &dyn System) -> Result<()> {
    let action = c.action;
    let calling = |api: &str| sys.record("Action", &format!("{action:?}: calling {api}"));
    match action {
        Action::Lock => {
            calling("LockWorkStation");
            sys.lock()?;
        }
        Action::Sleep | Action::Hibernate => {
            let hibernate = action == Action::Hibernate;
            if hibernate && !sys.hibernate_available() {
                bail!("hibernation is not enabled on this computer (run \"powercfg /hibernate on\" as administrator)");
            }
            // So that waking the computer asks for the password.
            calling("LockWorkStation");
            if let Err(e) = sys.lock() {
                sys.record("Error", &format!("{e:#}"));
            }
            sys.settle_after_lock();
            calling(if hibernate { "SetSuspendState(hibernate=true)" } else { "SetSuspendState(hibernate=false)" });
            sys.suspend(hibernate)?;
        }
        Action::Shutdown | Action::Restart => {
            // No lock first: on a locked session Windows may not complete an
            // unforced shutdown.
            let restart = action == Action::Restart;
            let force = if c.force_shutdown { ", forced" } else { "" };
            calling(&format!("ExitWindowsEx({}{force})", if restart { "restart" } else { "power off" }));
            sys.power_off(restart, c.force_shutdown)?;
            if !sys.shutdown_started() {
                bail!("Windows accepted the request but did not start it: a program or a policy is blocking it (see \"Force programs to close\")");
            }
        }
        Action::Command => {
            calling("custom command");
            sys.command(c)?;
        }
    }
    Ok(())
}
