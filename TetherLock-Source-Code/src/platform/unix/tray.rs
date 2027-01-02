//! Tray icon through the StatusNotifierItem protocol (KDE, and GNOME with the
//! AppIndicator extension).
use super::{open_ui, REQUEST_DISARM, REQUEST_EXIT, REQUEST_STOP};
use anyhow::{anyhow, Result};
use ksni::blocking::TrayMethods;
use ksni::menu::StandardItem;
use std::sync::mpsc::{channel, Receiver, Sender};
use tetherlock_core::engine::Indicator;
use tetherlock_core::monitor::Watcher;

enum Choice {
    Open,
    Toggle,
    Stop,
    Exit,
}

struct Icon {
    state: Indicator,
    armed: bool,
    send: Sender<Choice>,
}

/// The program logo (RGBA) as ARGB, with the status dot of the Windows icons.
fn pixmap(state: Indicator) -> ksni::Icon {
    let mut data = include_bytes!("../../../assets/tetherlock-logo-64.rgba").to_vec();
    let dot = match state {
        Indicator::Standby => None,
        Indicator::Armed => Some([47, 224, 122, 255]),
        Indicator::Disarmed => Some([255, 77, 77, 255]),
        Indicator::Pending => Some([255, 169, 77, 255]),
    };
    for (i, px) in data.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % 64) as i32 - 51, (i / 64) as i32 - 51);
        if let Some(dot) = dot.filter(|_| x * x + y * y <= 13 * 13) {
            px.copy_from_slice(&dot);
        }
        px.rotate_right(1);
    }
    ksni::Icon { width: 64, height: 64, data }
}

impl ksni::Tray for Icon {
    fn id(&self) -> String {
        "tetherlock".into()
    }
    fn title(&self) -> String {
        format!("TetherLock: {:?}", self.state)
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![pixmap(self.state)]
    }
    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.send.send(Choice::Open);
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let item = |label: &str, choice: fn() -> Choice| {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |icon: &mut Self| {
                    let _ = icon.send.send(choice());
                }),
                ..Default::default()
            }
            .into()
        };
        vec![
            item("Open TetherLock", || Choice::Open),
            item(if self.armed { "Disarm protection" } else { "Arm protection" }, || Choice::Toggle),
            ksni::MenuItem::Separator,
            item("Stop monitoring", || Choice::Stop),
            item("Exit", || Choice::Exit),
        ]
    }
}

pub struct Tray {
    handle: ksni::blocking::Handle<Icon>,
    choices: Receiver<Choice>,
    shown: std::cell::Cell<Option<(Indicator, bool)>>,
}

impl Tray {
    pub fn start() -> Result<Tray> {
        let (send, choices) = channel();
        let handle = Icon { state: Indicator::Standby, armed: false, send }.spawn().map_err(|e| anyhow!("{e}"))?;
        Ok(Tray { handle, choices, shown: Default::default() })
    }

    pub fn update(&self, w: &Watcher) {
        let now = (w.indicator(), w.config.armed);
        if self.shown.replace(Some(now)) != Some(now) {
            self.handle.update(|icon| (icon.state, icon.armed) = now);
        }
    }

    /// Applies what was chosen in the menu. True to stop the monitor.
    pub fn requests(&self, w: &Watcher) -> bool {
        // With a PIN set, anything that weakens an armed protection asks for it
        // in the window.
        let locked = w.config.armed && !w.config.pin_hash.is_empty();
        let ask = |request| {
            let _ = w.store.set_number("pin_request", request);
            open_ui();
        };
        for choice in self.choices.try_iter() {
            match choice {
                Choice::Open => open_ui(),
                Choice::Toggle if locked => ask(REQUEST_DISARM),
                Choice::Stop if locked => ask(REQUEST_STOP),
                Choice::Exit if locked => ask(REQUEST_EXIT),
                Choice::Toggle if !w.config.armed && w.registrations.is_empty() => open_ui(),
                Choice::Toggle => {
                    let armed = !w.config.armed;
                    let _ = w.store.update_config(|c| c.armed = armed);
                }
                Choice::Stop => return true,
                Choice::Exit => {
                    // A window may be open even without a PIN: have it close itself too.
                    let _ = w.store.set_flag("exit_requested", true);
                    return true;
                }
            }
        }
        false
    }
}
