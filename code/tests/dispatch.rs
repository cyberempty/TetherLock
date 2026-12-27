//! Each configured action must reach its own system call and no other.
use anyhow::{bail, Result};
use std::cell::RefCell;
use tetherlock_core::dispatch::{execute, System};
use tetherlock_core::model::{Action, Config};
use tetherlock_core::store::Store;

#[derive(Default)]
struct Fake {
    calls: RefCell<Vec<String>>,
    errors: RefCell<Vec<String>>,
    notices: RefCell<Vec<String>>,
    fail: bool,
    no_hibernate: bool,
    shutdown_blocked: bool,
}

impl Fake {
    fn call(&self, what: &str) -> Result<()> {
        self.calls.borrow_mut().push(what.into());
        // Lock keeps working, so the precaution can be observed.
        if self.fail && what != "lock" {
            bail!("error 5");
        }
        Ok(())
    }
}

impl System for Fake {
    fn lock(&self) -> Result<()> {
        self.call("lock")
    }
    fn settle_after_lock(&self) {}
    fn hibernate_available(&self) -> bool {
        !self.no_hibernate
    }
    fn suspend(&self, hibernate: bool) -> Result<()> {
        self.call(if hibernate { "hibernate" } else { "sleep" })
    }
    fn power_off(&self, restart: bool, force: bool) -> Result<()> {
        self.call(&format!("{}{}", if restart { "restart" } else { "shutdown" }, if force { " forced" } else { "" }))
    }
    fn shutdown_started(&self) -> bool {
        !self.shutdown_blocked
    }
    fn command(&self, c: &Config) -> Result<()> {
        self.call(&format!("command {}", c.command))
    }
    fn record(&self, kind: &str, detail: &str) {
        if kind == "Error" {
            self.errors.borrow_mut().push(detail.into());
        }
    }
    fn notify(&self, text: &str) {
        self.notices.borrow_mut().push(text.into());
    }
}

fn config(action: Action) -> Config {
    Config { action, command: "script.cmd".into(), ..Default::default() }
}

fn run(action: Action, fake: Fake) -> (Vec<String>, usize, usize) {
    execute(&config(action), &fake);
    (fake.calls.into_inner(), fake.errors.into_inner().len(), fake.notices.into_inner().len())
}

const EXPECTED: [(Action, &str, &[&str]); 6] = [
    (Action::Lock, "Lock", &["lock"]),
    (Action::Sleep, "Sleep", &["lock", "sleep"]),
    (Action::Hibernate, "Hibernate", &["lock", "hibernate"]),
    (Action::Shutdown, "Shutdown", &["shutdown"]),
    (Action::Restart, "Restart", &["restart"]),
    (Action::Command, "Command", &["command script.cmd"]),
];

#[test]
fn every_action_survives_sqlite_and_runs_its_own_call() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    for (action, stored, calls) in EXPECTED {
        assert_eq!(serde_json::to_string(&action).unwrap(), format!("\"{stored}\""));
        store.update_config(|c| c.action = action).unwrap();
        let read = Store::open(dir.path()).unwrap().config().unwrap().action;
        assert_eq!(read, action);
        let (got, errors, notices) = run(read, Fake::default());
        assert_eq!(got, calls, "{stored}");
        assert_eq!((errors, notices), (0, 0), "{stored}");
    }
    assert_eq!(EXPECTED.map(|e| e.0), Action::ALL);
}

#[test]
fn failure_is_reported_and_never_replaced_by_sleep() {
    for (action, name, _) in EXPECTED {
        if action == Action::Lock {
            continue;
        }
        let (calls, errors, notices) = run(action, Fake { fail: true, ..Default::default() });
        assert_eq!((errors, notices), (1, 1), "{name}");
        assert_eq!(calls.last().unwrap(), "lock", "{name}");
        if action != Action::Sleep {
            assert!(!calls.iter().any(|c| c == "sleep"), "{name}: {calls:?}");
        }
    }
}

#[test]
fn blocked_shutdown_and_missing_hibernation_are_errors() {
    for action in [Action::Shutdown, Action::Restart] {
        let (calls, errors, notices) = run(action, Fake { shutdown_blocked: true, ..Default::default() });
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1], "lock");
        assert_eq!((errors, notices), (1, 1));
    }
    let (calls, errors, notices) = run(Action::Hibernate, Fake { no_hibernate: true, ..Default::default() });
    assert_eq!(calls, ["lock"]);
    assert_eq!((errors, notices), (1, 1));
}

#[test]
fn force_option_reaches_the_call() {
    let fake = Fake::default();
    execute(&Config { force_shutdown: true, ..config(Action::Shutdown) }, &fake);
    assert_eq!(fake.calls.into_inner(), ["shutdown forced"]);
}
