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
    /// Registered but currently missing their registration file, recomputed
    /// each tick; forgotten only once the removal action has actually fired.
    tampered_now: Vec<String>,
    /// First time (ms) each key's registration file was seen missing while
    /// the key stayed mounted, so a brief remount race is never mistaken for
    /// tampering. Cleared as soon as the file is seen again.
    tampered_since: std::collections::HashMap<String, u64>,
}

/// How long a mounted key's registration file must stay missing before it
/// counts as tampering rather than the drive still settling after a remount.
const TAMPER_DEBOUNCE_MS: u64 = 3000;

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
            tampered_now: Vec::new(),
            tampered_since: Default::default(),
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

    fn presence(&mut self, host: &dyn Host, now: u64) -> Presence {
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
        // Hardware matched, but the registration file was deleted from the
        // key: it no longer proves the key's identity. Kept in `watched` so
        // it still counts as missing below, exactly like a physical removal,
        // and unregistered afterwards so it must be set up again. A key that
        // just came back stays mounted for a moment before its volumes show
        // up, so this only fires once the file has stayed missing for a
        // while on a key that IS mounted, never on a single glancing check.
        let mut tampered = Vec::new();
        for reg in &self.registrations {
            let has_token = |d: &UsbDevice| d.volumes.iter().any(|v| crate::usbfiles::find_folder(v.root.as_ref(), &reg.token).is_some());
            let found = list.iter().find(|d| reg.matches(d, require, has_token));
            if let Some(d) = found {
                self.watched.retain(|(token, _)| token != &reg.token);
                self.watched.push((reg.token.clone(), d.clone()));
                if reg.device.strong_identity() && !require {
                    if d.volumes.is_empty() {
                        // Not mounted yet this tick: inconclusive, leave any running timer alone.
                    } else if has_token(d) {
                        self.tampered_since.remove(&reg.token);
                    } else {
                        let first = *self.tampered_since.entry(reg.token.clone()).or_insert(now);
                        if now.saturating_sub(first) >= TAMPER_DEBOUNCE_MS {
                            tampered.push(reg.token.clone());
                        }
                    }
                }
            }
        }
        let mut states: Vec<Presence> = self
            .watched
            .iter()
            .map(|(_, d)| match host.node_state(&d.instance_id) {
                Node::Present => Presence::Present,
                Node::Ejected => Presence::Ejected,
                Node::Gone => Presence::Absent,
                Node::Error => Presence::Unknown,
            })
            .collect();
        for (state, (token, _)) in states.iter_mut().zip(&self.watched) {
            if tampered.contains(token) {
                *state = Presence::Absent;
            }
        }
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
                // Tells the user right away, not just in the event log, as soon as a
                // registered key is recognised (plugged in, or back after a removal).
                if *state == Presence::Present {
                    let _ = self.store.set_string("notice", &format!("Key connected: {name}"));
                }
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
        self.tampered_now = tampered;
        combine(&states)
    }

    /// A registered key matched by hardware but its registration file is
    /// gone: unregisters it and leaves a notice for the window to show.
    fn forget_tampered(&mut self, host: &dyn Host, tokens: &[String]) {
        let mut names = Vec::new();
        for token in tokens {
            if let Some(reg) = self.registrations.iter().find(|r| &r.token == token) {
                names.push(reg.label());
            }
            self.tampered_since.remove(token);
        }
        self.registrations.retain(|r| !tokens.contains(&r.token));
        if let Err(e) = self.store.set_registrations(&self.registrations) {
            self.log(host, "Error", &format!("Could not unregister the tampered key: {e:#}"));
            return;
        }
        for name in &names {
            self.log(host, "Alert", &format!("Registration file missing from \"{name}\": treated as removed, the key was unregistered"));
        }
        let joined = names.join(", ");
        let notice = format!("Registration file missing from \"{joined}\". The key no longer counts as registered: plug it in and register it again.");
        let _ = self.store.set_string("notice", &notice);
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

        let presence = self.presence(host, now);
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
        // Only forgotten once the removal has actually run: while counting
        // down, the registration must stay in place so the delay can finish.
        if self.engine.state == State::Triggered && !self.tampered_now.is_empty() {
            let batch = std::mem::take(&mut self.tampered_now);
            self.forget_tampered(host, &batch);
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
