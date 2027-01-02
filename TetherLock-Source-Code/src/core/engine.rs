//! Protection state machine. Pure: no system access.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Present,
    /// Ejected in software but still physically inserted.
    Ejected,
    Absent,
    /// Cannot be determined (error): never causes an action.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Disarmed,
    /// Armed, but the key has not been seen yet.
    WaitingKey,
    Protected,
    Countdown { deadline_ms: u64 },
    Triggered,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub armed: bool,
    pub delay_ms: u64,
    pub cancel_on_reconnect: bool,
    pub auto_rearm: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Armed,
    Disarmed,
    KeyRemoved,
    Cancelled,
    /// Run the configured action.
    Trigger,
    Rearmed,
    /// The key is back and re-arming is manual: save armed = false.
    RequireManualRearm,
}

/// Time given to Windows to restore devices after resume.
pub const RESUME_GRACE_MS: u64 = 6_000;

pub struct Engine {
    pub state: State,
    grace_until: u64,
}

impl Default for Engine {
    fn default() -> Self {
        Engine { state: State::Disarmed, grace_until: 0 }
    }
}

impl Engine {
    /// The computer is going to sleep: ignore removals until `resume`.
    pub fn suspend(&mut self) {
        self.grace_until = u64::MAX;
    }
    pub fn resume(&mut self, now: u64) {
        self.grace_until = now + RESUME_GRACE_MS;
    }

    pub fn tick(&mut self, now: u64, presence: Presence, s: Settings) -> Vec<Event> {
        let mut out = Vec::new();

        if !s.armed {
            if self.state != State::Disarmed {
                self.state = State::Disarmed;
                out.push(Event::Disarmed);
            }
            return out;
        }

        let inserted = matches!(presence, Presence::Present | Presence::Ejected);
        match self.state {
            State::Disarmed | State::WaitingKey => {
                if inserted {
                    self.state = State::Protected;
                    out.push(Event::Armed);
                } else {
                    self.state = State::WaitingKey;
                }
            }
            State::Protected => {
                if presence == Presence::Absent && now >= self.grace_until {
                    out.push(Event::KeyRemoved);
                    if s.delay_ms == 0 {
                        self.state = State::Triggered;
                        out.push(Event::Trigger);
                    } else {
                        self.state = State::Countdown { deadline_ms: now + s.delay_ms };
                    }
                }
            }
            State::Countdown { deadline_ms } => {
                if inserted && s.cancel_on_reconnect {
                    self.state = State::Protected;
                    out.push(Event::Cancelled);
                } else if now >= deadline_ms {
                    self.state = State::Triggered;
                    out.push(Event::Trigger);
                }
            }
            State::Triggered => {
                if presence == Presence::Present {
                    if s.auto_rearm {
                        self.state = State::Protected;
                        out.push(Event::Rearmed);
                    } else {
                        self.state = State::Disarmed;
                        out.push(Event::RequireManualRearm);
                    }
                }
            }
        }
        out
    }
}

/// Combines the keys being watched: one missing key is enough to count as removed.
pub fn combine(keys: &[Presence]) -> Presence {
    let has = |p| keys.contains(&p);
    if keys.is_empty() || has(Presence::Absent) {
        Presence::Absent
    } else if has(Presence::Unknown) {
        Presence::Unknown
    } else if has(Presence::Present) {
        Presence::Present
    } else {
        Presence::Ejected
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indicator {
    /// No dot: nothing registered yet.
    Standby,
    /// Green: protected.
    Armed,
    /// Red: not protected.
    Disarmed,
    /// Orange: in between, such as waiting for the key or counting down.
    Pending,
}

/// Tray indicator, matching the colour of the window. `interrupted` means
/// suspended or a monitor error.
pub fn indicator(registered: bool, armed: bool, state: State, interrupted: bool) -> Indicator {
    if interrupted {
        Indicator::Disarmed
    } else if !registered {
        Indicator::Standby
    } else if !armed {
        Indicator::Disarmed
    } else {
        match state {
            State::Protected => Indicator::Armed,
            State::WaitingKey | State::Countdown { .. } | State::Triggered => Indicator::Pending,
            State::Disarmed => Indicator::Disarmed,
        }
    }
}
