//! What the background monitor decides, shared by every platform. The system
//! is reached only through `Host`.
use crate::engine::{combine, indicator, Engine, Event, Indicator, Presence, Settings, State};
use crate::model::{Config, MonitorStatus, Registration, UsbDevice};
use crate::store::Store;
use anyhow::Result;

/// State of a physical USB device.
pub enum Node {
    Present,
    Ejected,
    Gone,
    Error,
}

pub trait Host {
    fn devices(&self) -> Result<Vec<UsbDevice>>;
    fn node_state(&self, instance_id: &str) -> Node;
    fn program_is_on(&self, device: &UsbDevice) -> bool;
    fn now_string(&self) -> String;
    /// Runs the removal action without blocking the monitor.
    fn run_action(&self, config: Config);
}

pub struct Watcher {
    pub store: Store,
    pub engine: Engine,
    pub config: Config,
    pub registrations: Vec<Registration>,
    /// Registered keys seen connected, with their token.
    watched: Vec<(String, UsbDevice)>,
    pub suspended: bool,
    /// Last known state of each key, for the event log.
    seen: std::collections::HashMap<String, Presence>,
    /// Names of the keys behind the latest removal.
    removed: String,
    /// Times (ms) at which to look again.
    pub settle: Vec<u64>,
    last_status: String,
    pub error: String,
}

impl Watcher {
    pub fn new(store: Store, config: Config) -> Watcher {
        Watcher {
            store,
            engine: Engine::default(),
            config,
            registrations: Vec::new(),
            watched: Vec::new(),
            suspended: false,
            seen: Default::default(),
            removed: String::new(),
            settle: Vec::new(),
            last_status: String::new(),
            error: String::new(),
        }
    }

    pub fn log(&self, host: &dyn Host, kind: &str, detail: &str) {
        self.store.log(&host.now_string(), kind, detail);
    }

    fn set_error(&mut self, host: &dyn Host, e: String) {
        if self.error != e {
            if !e.is_empty() {
                self.log(host, "Error", &e);
            }
            self.error = e;
        }
    }

    fn presence(&mut self, host: &dyn Host) -> Presence {
        // Keys that left are forgotten while disarmed, or once their removal was handled.
        if !self.config.armed || self.engine.state == State::Triggered {
            let mut left = Vec::new();
            for (token, d) in &self.watched {
                if matches!(host.node_state(&d.instance_id), Node::Gone) && self.seen.get(token) != Some(&Presence::Absent) {
                    left.extend(self.registrations.iter().find(|r| &r.token == token).map(Registration::label));
                }
            }
            for name in left {
                self.log(host, "USB", &format!("Disconnected: {name}"));
            }
            self.watched.retain(|(_, d)| !matches!(host.node_state(&d.instance_id), Node::Gone));
        }
        let list = match host.devices() {
            Ok(l) => l,
            Err(e) => {
                self.set_error(host, format!("{e:#}"));
                return Presence::Unknown;
            }
        };
        let require = self.config.require_token;
        for reg in &self.registrations {
            let found = list.iter().find(|d| {
                reg.matches(d, require, |d| d.volumes.iter().any(|v| crate::usbfiles::find_folder(v.root.as_ref(), &reg.token).is_some()))
            });
            if let Some(d) = found {
                self.watched.retain(|(token, _)| token != &reg.token);
                self.watched.push((reg.token.clone(), d.clone()));
            }
        }
        let states: Vec<Presence> = self
            .watched
            .iter()
            .map(|(_, d)| match host.node_state(&d.instance_id) {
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
            self.log(host, "USB", &change);
        }
        if !gone.is_empty() {
            self.removed = gone.join(", ");
        }
        // Forgotten keys must be logged again when they come back.
        let watched = &self.watched;
        self.seen.retain(|t, _| watched.iter().any(|(w, _)| w == t));
        combine(&states)
    }

    pub fn indicator(&self) -> Indicator {
        let interrupted = self.suspended || !self.error.is_empty();
        indicator(!self.registrations.is_empty(), self.config.armed, self.engine.state, interrupted)
    }

    pub fn tick(&mut self, host: &dyn Host, now: u64) {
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

        let presence = self.presence(host);
                let on_key = self.watched.iter().any(|(_, d)| host.program_is_on(d));
        if on_key {
            problem = "The program is on the registered key: move it to the computer".into();
        }
        if !problem.is_empty() || presence != Presence::Unknown {
            self.set_error(host, problem);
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
                Event::Armed => self.log(host, "Protection", "Armed"),
                Event::Disarmed => self.log(host, "Protection", "Disarmed"),
                Event::Rearmed => self.log(host, "Protection", "Re-armed on reconnection"),
                Event::KeyRemoved => self.log(host, "Alert", &format!("Key physically removed: {}", self.removed)),
                Event::Cancelled => self.log(host, "Alert", "Cancelled: key reconnected in time"),
                Event::RequireManualRearm => {
                    let _ = self.store.update_config(|c| c.armed = false);
                    self.log(host, "Protection", "Key returned: manual re-arm required");
                }
                Event::Trigger => {
                    self.log(host, "Action", &format!("Triggered: {:?} \"{}\" ({})", c.action, c.action.label(), self.removed));
                    // Look again so that any other connected key is re-armed.
                    self.settle.push(now + 500);
                    let c = c.clone();
                    host.run_action(c);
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
