use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Action {
    #[default]
    Lock,
    Sleep,
    Hibernate,
    Shutdown,
    Restart,
    Command,
}

impl Action {
    pub const ALL: [Action; 6] = [Action::Lock, Action::Sleep, Action::Hibernate, Action::Shutdown, Action::Restart, Action::Command];
    pub fn label(self) -> &'static str {
        match self {
            Action::Lock => "Lock the computer",
            Action::Sleep => "Sleep",
            Action::Hibernate => "Hibernate",
            Action::Shutdown => "Shut down",
            Action::Restart => "Restart",
            Action::Command => "Custom command",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// User intent: protection armed.
    pub armed: bool,
    pub action: Action,
    pub delay_secs: u32,
    /// Reconnecting the key during the delay cancels the action.
    pub cancel_on_reconnect: bool,
    /// After an action, re-arm when the key returns.
    pub auto_rearm: bool,
    pub autostart: bool,
    /// Shut down or restart even if programs have unsaved work.
    pub force_shutdown: bool,
    pub command: String,
    /// Command authorization sealed with Windows DPAPI (this user and PC only).
    pub command_auth: Vec<u8>,
    /// Also require the registration file on the key.
    pub require_token: bool,
    /// Argon2id hash of the optional PIN; empty when disabled.
    pub pin_hash: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            armed: false,
            action: Action::Lock,
            delay_secs: 0,
            cancel_on_reconnect: true,
            auto_rearm: true,
            autostart: false,
            force_shutdown: false,
            command: String::new(),
            command_auth: Vec::new(),
            require_token: false,
            pin_hash: String::new(),
        }
    }
}

/// A detected USB disk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UsbDevice {
    pub vendor: String,
    pub product: String,
    /// USB serial number; empty if the device has none.
    pub serial: String,
    pub vid: u16,
    pub pid: u16,
    pub capacity: u64,
    /// PnP ID of the physical USB device.
    pub instance_id: String,
    pub removable: bool,
    pub volumes: Vec<Volume>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Volume {
    /// Root, for example "E:\".
    pub root: String,
    pub label: String,
    pub filesystem: String,
}

impl UsbDevice {
    pub fn display_name(&self) -> String {
        let n = format!("{} {}", self.vendor.trim(), self.product.trim()).trim().to_string();
        if n.is_empty() { "USB device".into() } else { n }
    }
    pub fn strong_identity(&self) -> bool {
        !self.serial.is_empty()
    }
}

/// Extracts the serial from the ID "USB\VID_x&PID_y\SERIAL".
/// Windows generates a value with '&' in second position when there is no serial.
pub fn serial_from_instance_id(id: &str) -> String {
    let last = id.rsplit('\\').next().unwrap_or("");
    if last.chars().nth(1) == Some('&') { String::new() } else { last.to_string() }
}

pub fn parse_vid_pid(id: &str) -> Option<(u16, u16)> {
    let up = id.to_ascii_uppercase();
    let hex = |tag: &str| up.find(tag).and_then(|i| up.get(i + 4..i + 8)).and_then(|s| u16::from_str_radix(s, 16).ok());
    Some((hex("VID_")?, hex("PID_")?))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Registration {
    pub device: UsbDevice,
    /// Random ID also written to the key. It is not a secret.
    pub token: String,
    pub registered_at: String,
    /// Optional alias chosen by the user.
    #[serde(default)]
    pub name: String,
}

impl Registration {
    /// The alias, or the hardware name when there is none.
    pub fn label(&self) -> String {
        if self.name.trim().is_empty() { self.device.display_name() } else { self.name.trim().to_string() }
    }
    /// Hardware match. `token_present` is only called when needed.
    pub fn matches(&self, d: &UsbDevice, require_token: bool, token_present: impl FnOnce(&UsbDevice) -> bool) -> bool {
        let r = &self.device;
        if r.vid != d.vid || r.pid != d.pid {
            return false;
        }
        if r.capacity != 0 && d.capacity != 0 && r.capacity != d.capacity {
            return false;
        }
        if r.strong_identity() {
            r.serial.eq_ignore_ascii_case(&d.serial) && (!require_token || token_present(d))
        } else {
            // Weak identity: the registration file is mandatory.
            !d.strong_identity() && token_present(d)
        }
    }
}

/// Status published by the monitor, read by the window.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MonitorStatus {
    pub pid: u32,
    pub state: String,
    pub presence: String,
    pub countdown_secs: u32,
    pub error: String,
}
