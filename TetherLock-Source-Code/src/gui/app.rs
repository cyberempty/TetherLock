use super::info;
use super::titlebar;
use super::style::*;
use crate::sys::{self, actions, devices};
use anyhow::{Context as _, Result};
use egui::{self, RichText};
use std::time::{Duration, Instant};
use tetherlock_core::model::*;
use tetherlock_core::pin;
use tetherlock_core::store::{LogEntry, Store};
use tetherlock_core::usbfiles;

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Dashboard,
    Keys,
    Devices,
    Protection,
    Settings,
    Events,
    Information,
}

/// An operation that may need the PIN first.
#[derive(Clone)]
enum Guarded {
    Disarm,
    Stop,
    /// Stops monitoring and also closes this window, same as the tray's "Exit".
    Exit,
    Remove(String),
    /// Edit settings while protection stays armed.
    Unlock,
}

#[derive(PartialEq)]
enum FolderName {
    Default,
    Custom,
    Random,
}

const TABS: [(Tab, &str, Icon); 7] = [
    (Tab::Dashboard, "Dashboard", Icon::Home),
    (Tab::Keys, "My keys", Icon::Key),
    (Tab::Devices, "Add a key", Icon::Usb),
    (Tab::Protection, "Removal action", Icon::Bolt),
    (Tab::Settings, "Settings", Icon::Sliders),
    (Tab::Events, "Event log", Icon::List),
    (Tab::Information, "Information", Icon::Info),
];

fn action_look(a: Action) -> (Icon, &'static str) {
    match a {
        Action::Lock => (Icon::Lock, sys::LOCK_NOTE),
        Action::Sleep => (Icon::Moon, "Low power, quick resume"),
        Action::Hibernate => (Icon::Snow, "Saves to disk, then powers off"),
        Action::Shutdown => (Icon::Power, "Turns the computer off"),
        Action::Restart => (Icon::Restart, sys::RESTART_NOTE),
        Action::Command => (Icon::Terminal, "Runs your own script"),
    }
}

pub struct App {
    store: Store,
    tab: Tab,
    config: Config,
    registrations: Vec<Registration>,
    status: MonitorStatus,
    running: bool,
    devices: Vec<UsbDevice>,
    events: Vec<LogEntry>,
    refreshed: Option<Instant>,
    monitor_started: Instant,
    selected: Option<String>,
    volume: usize,
    folder_choice: FolderName,
    folder_custom: String,
    message: Option<(bool, String)>,
    /// When the current message appeared: it disappears on its own after a while.
    message_at: Instant,
    /// Token of the key awaiting removal confirmation.
    confirm_unregister: Option<String>,
    pending: Option<Guarded>,
    pin_entry: String,
    pin_error: String,
    unlocked: bool,
    /// Settings fields: current, new, repeated.
    pin_fields: [String; 3],
    new_name: String,
    names: std::collections::HashMap<String, String>,
    /// Computed on refresh, not on every frame.
    /// Connected registered keys, with their token.
    keys: Vec<(String, UsbDevice)>,
}

fn size_text(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

impl App {
    pub fn new() -> Result<App> {
        let store = Store::open(&sys::data_dir()?)
            .context("Cannot write to the program folder. Move it to a folder where you can save files")?;
        let mut app = App {
            config: store.config()?,
            store,
            tab: Tab::Dashboard,
            registrations: Vec::new(),
            status: MonitorStatus::default(),
            running: false,
            devices: Vec::new(),
            events: Vec::new(),
            refreshed: None,
            monitor_started: Instant::now(),
            selected: None,
            volume: 0,
            folder_choice: FolderName::Default,
            folder_custom: String::new(),
            message: None,
            message_at: Instant::now(),
            confirm_unregister: None,
            pending: None,
            pin_entry: String::new(),
            pin_error: String::new(),
            unlocked: false,
            pin_fields: Default::default(),
            new_name: String::new(),
            names: Default::default(),
            keys: Vec::new(),
        };
        if app.config.autostart {
            let _ = sys::set_autostart(true);
        }
        app.start_monitor();
        app.refresh();
        Ok(app)
    }

    pub fn light_theme(&self) -> bool {
        self.store.flag("light_theme")
    }

    fn log(&self, kind: &str, detail: &str) {
        self.store.log(&sys::now_string(), kind, detail);
    }

    fn report(&mut self, result: Result<String>) {
        match result {
            Ok(m) => self.notify(true, m),
            Err(e) => {
                self.log("Error", &format!("{e:#}"));
                self.notify(false, format!("{e:#}"));
            }
        }
    }

    /// Shows a message as a toast; it clears itself after a few seconds.
    fn notify(&mut self, ok: bool, text: String) {
        self.message = Some((ok, text));
        self.message_at = Instant::now();
    }

    fn start_monitor(&mut self) {
        if !sys::monitor_running() {
            let r = self.store.set_flag("stop_requested", false).and_then(|_| sys::spawn_self(&["--monitor"]));
            if let Err(e) = r {
                self.report(Err(e));
            }
            self.monitor_started = Instant::now();
        }
    }

    fn refresh(&mut self) {
        match (self.store.config(), self.store.registrations()) {
            (Ok(c), Ok(r)) => {
                // Do not overwrite the command while it is being edited.
                let command = std::mem::take(&mut self.config.command);
                let editing = command != c.command && self.tab == Tab::Protection;
                self.config = c;
                if editing {
                    self.config.command = command;
                }
                self.registrations = r;
            }
            (c, r) => {
                let e = c.err().or(r.err()).map(|e| e.to_string()).unwrap_or_default();
                self.notify(false, format!("Database unreadable: {e}"));
            }
        }
        self.status = self.store.status().unwrap_or_default();
        self.running = sys::monitor_running();
        match devices::list() {
            Ok(d) => self.devices = d,
            Err(e) => self.notify(false, e.to_string()),
        }
        if self.tab == Tab::Events {
            self.events = self.store.events(500).unwrap_or_default();
        }
        self.keys = self.find_keys();
        self.refreshed = Some(Instant::now());
    }

    fn find_keys(&self) -> Vec<(String, UsbDevice)> {
        let require = self.config.require_token;
        self.registrations
            .iter()
            .filter_map(|reg| {
                let d = self.devices.iter().find(|d| {
                    reg.matches(d, require, |d| d.volumes.iter().any(|v| usbfiles::find_folder(v.root.as_ref(), &reg.token).is_some()))
                })?;
                Some((reg.token.clone(), d.clone()))
            })
            .collect()
    }

    fn token_of(&self, d: &UsbDevice) -> Option<String> {
        self.keys.iter().find(|(_, k)| k.instance_id == d.instance_id).map(|(t, _)| t.clone())
    }

    fn save(&mut self, f: impl FnOnce(&mut Config)) {
        match self.store.update_config(f) {
            Ok(c) => {
                let command = std::mem::take(&mut self.config.command);
                self.config = c;
                self.config.command = command;
                self.log("Settings", &format!("Settings changed (removal action: {:?})", self.config.action));
                sys::notify_monitor();
            }
            Err(e) => self.report(Err(e)),
        }
    }

    fn healthy(&self) -> bool {
        self.running && self.status.pid != 0
    }

    /// A tiny round "x": dismisses a notice. Drawn with lines, not a glyph,
    /// so it always renders the same whatever font is installed.
    fn close_button(ui: &mut egui::Ui) -> bool {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter().circle_filled(rect.center(), 10.0, soft());
        }
        let color = if resp.hovered() { text_color() } else { muted() };
        let line = egui::Stroke::new(1.3_f32, color);
        let c = rect.center();
        ui.painter().line_segment([c + egui::vec2(-4.0, -4.0), c + egui::vec2(4.0, 4.0)], line);
        ui.painter().line_segment([c + egui::vec2(4.0, -4.0), c + egui::vec2(-4.0, 4.0)], line);
        resp.clicked()
    }

    /// A small floating notice over the top right corner, like an app
    /// notification: it never pushes the page content down.
    fn toast(&mut self, ctx: &egui::Context) {
        if self.message.is_some() && self.message_at.elapsed() >= Duration::from_secs(3) {
            self.message = None;
        }
        let Some((ok, text)) = self.message.clone() else { return };
        let color = if ok { green() } else { red() };
        let mut open = true;
        egui::Area::new(egui::Id::new("toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-18.0, titlebar::HEIGHT + 14.0))
            .show(ctx, |ui| {
                ui.set_max_width(320.0);
                egui::Frame::none()
                    .fill(panel_color())
                    .stroke(egui::Stroke::new(1.0_f32, color.gamma_multiply(0.5)))
                    .rounding(14.0)
                    .inner_margin(egui::Margin::symmetric(14.0, 11.0))
                    .shadow(egui::epaint::Shadow { offset: egui::vec2(0.0, 6.0), blur: 18.0, spread: 0.0, color: egui::Color32::from_black_alpha(60) })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(RichText::new(&text).color(color).size(13.5)).wrap());
                            if Self::close_button(ui) {
                                open = false;
                            }
                        });
                    });
            });
        if !open {
            self.message = None;
        }
    }

    /// Colour of the whole window for the current state.
    fn mood(&self) -> Mood {
        if !self.healthy() {
            return if self.monitor_started.elapsed() < Duration::from_secs(4) { Mood::Pending } else { Mood::Exposed };
        }
        if !self.status.error.is_empty() {
            return Mood::Exposed;
        }
        match self.status.state.as_str() {
            "Protected" => Mood::Safe,
            "Countdown" | "Action executed" | "Waiting for key" => Mood::Pending,
            _ => Mood::Exposed,
        }
    }

    fn arm(&mut self, on: bool) {
        if on {
            if self.keys.iter().any(|(_, d)| sys::program_is_on(d)) {
                return self.report(Err(anyhow::anyhow!("Move the program to the computer first: it is on the registered key")));
            }
            self.start_monitor();
        }
        self.save(|c| c.armed = on);
    }

    fn has_pin(&self) -> bool {
        !self.config.pin_hash.is_empty()
    }

    fn locked(&self) -> bool {
        self.config.armed && self.has_pin()
    }

    fn request(&mut self, what: Guarded) {
        // Read again: the tray may have armed protection since the last refresh.
        if let Ok(c) = self.store.config() {
            self.config.armed = c.armed;
            self.config.pin_hash = c.pin_hash;
        }
        if self.locked() {
            self.pending = Some(what);
            self.pin_entry.clear();
            self.pin_error.clear();
        } else {
            self.perform(what);
        }
    }

    fn perform(&mut self, what: Guarded) {
        match what {
            Guarded::Disarm => self.arm(false),
            Guarded::Unlock => self.unlocked = true,
            Guarded::Stop => {
                let r = self.store.set_flag("stop_requested", true).map(|_| "Stop requested: protection is no longer active.".to_string());
                sys::notify_monitor();
                self.report(r);
            }
            Guarded::Exit => {
                let r = self.store.set_flag("stop_requested", true).and_then(|_| self.store.set_flag("exit_requested", true));
                sys::notify_monitor();
                if let Err(e) = r {
                    self.report(Err(e));
                }
            }
            Guarded::Remove(token) => {
                let r = self.unregister(&token);
                self.report(r);
                self.refresh();
            }
        }
    }

    /// Closes this window if the tray's "Exit" was chosen without a PIN, and
    /// shows a notice the monitor may have left (such as a tampered key).
    fn poll_background(&mut self, ctx: &egui::Context) {
        if self.store.flag("exit_requested") {
            let _ = self.store.set_flag("exit_requested", false);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let notice = self.store.string("notice");
        if !notice.is_empty() {
            let _ = self.store.set_string("notice", "");
            self.notify(false, notice);
        }
    }

    /// Picks up a PIN request made from the tray menu.
    fn tray_request(&mut self) {
        let request = self.store.number("pin_request");
        if request == 0 {
            return;
        }
        let _ = self.store.set_number("pin_request", 0);
        let Ok(c) = self.store.config() else { return };
        self.config.armed = c.armed;
        self.config.pin_hash = c.pin_hash;
        // Never act without the PIN screen: a stale request is ignored.
        if self.locked() {
            self.request(match request {
                r if r == sys::REQUEST_STOP => Guarded::Stop,
                r if r == sys::REQUEST_EXIT => Guarded::Exit,
                _ => Guarded::Disarm,
            });
        }
    }

    /// PIN entry shown in place of the page, inside the main window.
    fn unlock_view(&mut self, ui: &mut egui::Ui) {
        let Some(what) = self.pending.clone() else { return };
        let reason = match what {
            Guarded::Disarm => "Enter your PIN to disarm protection.",
            Guarded::Stop => "Enter your PIN to stop monitoring.",
            Guarded::Exit => "Enter your PIN to exit TetherLock.",
            Guarded::Remove(_) => "Enter your PIN to remove this key.",
            Guarded::Unlock => "Enter your PIN to change settings.",
        };
        ui.add_space((ui.available_height() * 0.28).max(20.0));
        ui.vertical_centered(|ui| {
            ui.set_max_width(380.0);
            egui::Frame::none().fill(surface_color()).stroke(egui::Stroke::new(1.0_f32, accent())).rounding(16.0).inner_margin(20.0).show(ui, |ui| {
                ui.label(RichText::new("PIN required").font(bold(16.0)));
                ui.label(reason);
                let field = ui.add(egui::TextEdit::singleline(&mut self.pin_entry).password(true).hint_text("PIN").desired_width(f32::INFINITY));
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.memory(|m| m.focused().is_none()) {
                    field.request_focus();
                }
                ui.colored_label(red(), &self.pin_error);
                let mut confirm = enter;
                let mut cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                ui.horizontal(|ui| {
                    confirm |= primary(ui, "Confirm").clicked();
                    cancel |= ui.button("Cancel").clicked();
                });
                if cancel {
                    self.pending = None;
                } else if confirm {
                    match pin::check(&self.store, &self.pin_entry, sys::epoch_secs()) {
                        Ok(()) => {
                            self.pending = None;
                            self.perform(what.clone());
                        }
                        Err(e) => self.pin_error = e.to_string(),
                    }
                    self.pin_entry.clear();
                }
            });
        });
    }

    /// Sets, changes or (with `remove`) removes the PIN.
    fn change_pin(&mut self, remove: bool) -> Result<String> {
        let [current, new, again] = std::mem::take(&mut self.pin_fields);
        pin::check(&self.store, &current, sys::epoch_secs())?;
        let hash = if remove {
            String::new()
        } else {
            anyhow::ensure!(new == again, "The two new PINs do not match");
            pin::hash(&new)?
        };
        self.config = self.store.update_config(|c| c.pin_hash = hash)?;
        sys::notify_monitor();
        let done = if remove { "PIN removed" } else { "PIN saved" };
        self.log("Settings", done);
        Ok(done.into())
    }

    fn rename(&mut self, token: &str, name: &str) -> Result<String> {
        let mut list = self.store.registrations()?;
        let reg = list.iter_mut().find(|r| r.token == token).context("No registration")?;
        let old = reg.label();
        reg.name = name.trim().chars().take(32).collect();
        let new = reg.label();
        self.store.set_registrations(&list)?;
        sys::notify_monitor();
        self.log("Registration", &format!("Renamed {old} to {new}"));
        self.refresh();
        Ok(format!("Name saved: {new}"))
    }

    fn dashboard(&mut self, ui: &mut egui::Ui) {
        let (title, note) = if !self.healthy() {
            if self.monitor_started.elapsed() < Duration::from_secs(4) {
                ("Starting the monitor…", String::new())
            } else {
                ("Monitoring is off", "This computer is not protected.".into())
            }
        } else if !self.status.error.is_empty() {
            ("Monitor error", self.status.error.clone())
        } else {
            match self.status.state.as_str() {
                "Protected" => ("Protected", "Unplugging the key runs the action below.".into()),
                "Countdown" => ("Countdown", format!("Action in {} s", self.status.countdown_secs)),
                "Action executed" => ("Action executed", "Plug the key back in.".into()),
                "Waiting for key" => ("Waiting for your key", "Protection starts when you plug it in.".into()),
                _ => ("Protection is off", "Arm it when you are ready.".into()),
            }
        };
        let gap = 16.0;
        let height = (ui.available_height() - SUMMARY_HEIGHT - gap).max(300.0);
        let width = ui.available_width();
        let (panel, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        // The emblem shrinks in small windows.
        let below = if self.running { 156.0 } else { 200.0 };
        let k = ((height - below) / EMBLEM_SIZE).clamp(0.4, 1.0);
        let top = panel.top() + ((height - below - EMBLEM_SIZE * k) / 2.0).max(0.0);
        let area = egui::Rect::from_min_max(egui::pos2(panel.left(), top), panel.max);
        // A child that takes no space of its own: the panel is already allocated.
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(area));
        {
            let ui = &mut inside;
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(EMBLEM_SIZE * k), egui::Sense::hover());
                emblem(ui.painter(), r.center(), k);
                ui.add_space(6.0);
                ui.label(RichText::new(title).font(bold(36.0)));
                ui.label(RichText::new(note).color(muted()).size(16.0));
                ui.add_space(8.0);
                if self.registrations.is_empty() {
                    if primary(ui, "Register a USB key").clicked() {
                        self.tab = Tab::Devices;
                    }
                } else if self.config.armed {
                    if primary(ui, "Disarm protection").clicked() {
                        self.request(Guarded::Disarm);
                    }
                } else if primary(ui, "Arm protection").clicked() {
                    self.arm(true);
                }
                if !self.running && ui.button("Start monitoring").clicked() {
                    self.start_monitor();
                }
            });
        }
        ui.add_space(gap - ui.spacing().item_spacing.y);
        let connected = self.registrations.iter().filter(|r| self.keys.iter().any(|(t, _)| t == &r.token)).count();
        let key = match self.registrations.as_slice() {
            [] => "None".to_string(),
            [one] => format!("{}, {}", one.label(), if connected == 1 { "connected" } else { "not connected" }),
            all => format!("{} keys, {connected} connected", all.len()),
        };
        let delay = if self.config.delay_secs == 0 { "Immediate".into() } else { format!("{} s", self.config.delay_secs) };
        let mut go = None;
        ui.spacing_mut().item_spacing.x = gap;
        ui.columns(3, |columns| {
            if summary(&mut columns[0], "When removed", self.config.action.label()).clicked() {
                go = Some(Tab::Protection);
            }
            if summary(&mut columns[1], "Registered key", &key).clicked() {
                go = Some(Tab::Keys);
            }
            if summary(&mut columns[2], "Delay", &delay).clicked() {
                go = Some(Tab::Protection);
            }
        });
        if let Some(tab) = go {
            self.tab = tab;
            self.refreshed = None;
        }
    }

    fn register(&mut self, device: &UsbDevice) -> Result<String> {
        let volume = device.volumes.get(self.volume).or(device.volumes.first()).context(sys::NO_VOLUME)?;
        anyhow::ensure!(!sys::program_is_on(device), "The program is on this key: move it to the computer first");
        let folder_name = match self.folder_choice {
            FolderName::Default => usbfiles::DEFAULT_FOLDER.to_string(),
            FolderName::Custom => self.folder_custom.clone(),
            FolderName::Random => format!("tl-{}", usbfiles::random_hex(4)),
        };
        // A key registered before keeps its token and is updated in place.
        let existing = self.token_of(device);
        let token = existing.clone().unwrap_or_else(|| usbfiles::random_hex(16));
        let typed: String = self.new_name.trim().chars().take(32).collect();
        let name = if typed.is_empty() {
            self.registrations.iter().find(|r| r.token == token).map(|r| r.name.clone()).unwrap_or_default()
        } else {
            typed
        };
        let reg = Registration { device: device.clone(), token, registered_at: sys::now_string(), name };
        let label = reg.label();
        let folder = match usbfiles::find_folder(volume.root.as_ref(), &reg.token) {
            Some(existing) => {
                let n = existing.file_name().context("Invalid folder")?.to_string_lossy().into_owned();
                usbfiles::create(volume.root.as_ref(), &n, &reg)?
            }
            None => usbfiles::create(volume.root.as_ref(), &folder_name, &reg)?,
        };
        let mut list = self.store.registrations()?;
        list.retain(|r| r.token != reg.token);
        list.push(reg);
        self.store.set_registrations(&list)?;
        sys::notify_monitor();
        self.log("Registration", &format!("Registered {label}"));
        Ok(format!("Key registered. Folder: {}. You can register more keys.", folder.display()))
    }

    fn unregister(&mut self, token: &str) -> Result<String> {
        let label = self.registrations.iter().find(|r| r.token == token).map(Registration::label).unwrap_or_default();
        self.store.update_config(|c| c.armed = false)?;
        if let Some((_, d)) = self.keys.iter().find(|(t, _)| t == token) {
            if let Some(f) = d.volumes.iter().find_map(|v| usbfiles::find_folder(v.root.as_ref(), token)) {
                usbfiles::remove(&f)?;
            }
        }
        let mut list = self.store.registrations()?;
        list.retain(|r| r.token != token);
        self.store.set_registrations(&list)?;
        sys::notify_monitor();
        self.log("Registration", &format!("Removed {label}"));
        Ok("Registration removed. Protection is now disarmed.".into())
    }

    fn verify(&self, token: &str) -> Result<String> {
        let reg = self.registrations.iter().find(|r| r.token == token).context("No registration")?;
        let (_, d) = self.keys.iter().find(|(t, _)| t == token).context("This key is not connected")?;
        let mut last = anyhow::anyhow!("No readable volume");
        for v in &d.volumes {
            match usbfiles::verify(v.root.as_ref(), reg) {
                Ok(p) => return Ok(format!("Hardware and registration files match ({})", p.display())),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn registered_keys(&mut self, ui: &mut egui::Ui) {
        if self.registrations.is_empty() {
            card(ui, "", |ui| {
                hint(ui, "No key yet.");
                if primary(ui, "Register a USB key").clicked() {
                    self.tab = Tab::Devices;
                }
            });
        }
        for reg in self.registrations.clone() {
            let connected = self.keys.iter().any(|(t, _)| t == &reg.token);
            card(ui, "", |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
                    Icon::Key.paint(ui.painter(), r.center(), accent());
                    ui.label(RichText::new(reg.label()).size(17.0).strong());
                    if connected {
                        pill(ui, "Connected", green());
                    } else {
                        pill(ui, "Not connected", muted());
                    }
                });
                hint(ui, &format!("{}  {}", reg.device.display_name(), reg.device.serial));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let edit = self.names.entry(reg.token.clone()).or_insert_with(|| reg.name.clone());
                    ui.add(egui::TextEdit::singleline(edit).hint_text(reg.device.display_name()).char_limit(32).desired_width(200.0).margin(egui::vec2(10.0, 7.0)));
                    let name = edit.clone();
                    if ui.add_enabled(name.trim() != reg.name, egui::Button::new("Save name")).clicked() {
                        let r = self.rename(&reg.token, &name);
                        self.report(r);
                    }
                    if accented(ui, "Verify").clicked() {
                        let r = self.verify(&reg.token);
                        self.report(r);
                    }
                    let confirming = self.confirm_unregister.as_ref() == Some(&reg.token);
                    let text = RichText::new(if confirming { "Confirm removal" } else { "Remove" }).color(red());
                    if ui.button(text).clicked() {
                        if confirming {
                            self.confirm_unregister = None;
                            self.request(Guarded::Remove(reg.token.clone()));
                        } else {
                            self.confirm_unregister = Some(reg.token.clone());
                        }
                    }
                });
            });
        }
    }

    fn devices_tab(&mut self, ui: &mut egui::Ui) {
        if ui.button("Refresh list").clicked() {
            self.refresh();
        }
        if self.devices.is_empty() {
            ui.label("No USB drive detected. Plug one in.");
        }
        for d in self.devices.clone() {
            let registered = self.token_of(&d).is_some();
            let title = self.token_of(&d).and_then(|t| self.registrations.iter().find(|r| r.token == t)).map_or_else(|| d.display_name(), Registration::label);
            card(ui, &title, |ui| {
                if registered {
                    ui.horizontal(|ui| pill(ui, "Registered key", green()));
                }
                let serial = if d.serial.is_empty() { "not available" } else { &d.serial };
                ui.label(format!("Serial: {serial}    VID:PID {:04X}:{:04X}    Capacity: {}", d.vid, d.pid, size_text(d.capacity)));
                ui.label(format!("Connection: USB, {}", if d.removable { "removable media" } else { "external fixed disk" }));
                for v in &d.volumes {
                    ui.label(format!("Volume {}  {}  ({})", v.root, v.label, v.filesystem));
                }
                ui.label(RichText::new(&d.instance_id).weak().small());
                if !d.strong_identity() {
                    ui.colored_label(accent(), "Weak identification: with no serial number the registration file is also used, and anyone can copy it.");
                }
                let chosen = self.selected.as_deref() == Some(&d.instance_id);
                if ui.add(egui::Button::new(if chosen { "Selected" } else { "Select" }).selected(chosen).rounding(17.0)).clicked() {
                    self.selected = Some(d.instance_id.clone());
                    self.volume = 0;
                }
            });
        }
        if let Some(d) = self.devices.iter().find(|d| Some(&d.instance_id) == self.selected.as_ref()).cloned() {
            card(ui, &format!("Register {}", d.display_name()), |ui| {
                if d.volumes.len() > 1 {
                    for (i, v) in d.volumes.iter().enumerate() {
                        ui.radio_value(&mut self.volume, i, format!("{} {}", v.root, v.label)).on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                }
                ui.horizontal(|ui| {
                    ui.label("Name (optional):");
                    ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text("Keychain, Backup…").char_limit(32));
                });
                ui.label("Folder name on the key:");
                ui.radio_value(&mut self.folder_choice, FolderName::Default, usbfiles::DEFAULT_FOLDER).on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.folder_choice, FolderName::Custom, "Custom").on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.add_enabled(self.folder_choice == FolderName::Custom, egui::TextEdit::singleline(&mut self.folder_custom));
                });
                ui.radio_value(&mut self.folder_choice, FolderName::Random, "Random").on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.label("No existing file is deleted and the drive is not formatted.");
                hint(ui, "Other registered keys are kept. Unplugging any connected registered key runs the action.");
                if accented(ui, "Register").clicked() {
                    let r = self.register(&d);
                    self.report(r);
                    self.new_name.clear();
                    self.names.clear();
                    self.refresh();
                }
            });
        }
    }

    fn unlock_button(&mut self, ui: &mut egui::Ui) {
        hint(ui, "These settings are locked while protection is armed.");
        if ui.button("Unlock with PIN").clicked() {
            self.request(Guarded::Unlock);
        }
    }

    fn protection_tab(&mut self, ui: &mut egui::Ui) {
        if self.locked() && !self.unlocked {
            self.unlock_button(ui);
            ui.disable();
        }
        let mut c = self.config.clone();
        let mut changed = false;
        ui.label(RichText::new("When the key is unplugged").size(16.0).strong());
        let offered: Vec<Action> = Action::ALL.into_iter().filter(|&a| sys::supports(a)).collect();
        for pair in offered.chunks(2) {
            ui.columns(2, |columns| {
                for (column, &a) in columns.iter_mut().zip(pair) {
                    let (icon, note) = action_look(a);
                    if tile(column, icon, a.label(), note, c.action == a).clicked() && c.action != a {
                        c.action = a;
                        changed = true;
                    }
                }
            });
        }
        if c.action == Action::Hibernate && !actions::hibernate_available() {
            ui.colored_label(accent(), sys::HIBERNATE_OFF);
        }
        if let (Action::Sleep, Some(note)) = (c.action, sys::SLEEP_HINT) {
            hint(ui, note);
        }
        if matches!(c.action, Action::Shutdown | Action::Restart) {
            changed |= toggle(ui, &mut c.force_shutdown, sys::FORCE_LABEL).changed();
        }
        ui.add_space(6.0);
        if c.action == Action::Command {
            card(ui, "Custom command", |ui| {
                ui.label(sys::SHELL_NOTE);
                ui.add(egui::TextEdit::singleline(&mut c.command).desired_width(f32::INFINITY).char_limit(2000));
                if actions::command_authorized(&c) {
                    ui.colored_label(green(), "Command authorized on this PC");
                } else {
                    ui.colored_label(accent(), "Not authorized: on removal the PC would only be locked.");
                }
                if ui.button("Authorize this command").clicked() && !c.command.trim().is_empty() {
                    match actions::authorize_command(&c.command) {
                        Ok(auth) => {
                            c.command_auth = auth;
                            changed = true;
                        }
                        Err(e) => self.notify(false, e.to_string()),
                    }
                }
            });
        }
        card(ui, "Delay and re-arming", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (s, label) in [(0, "Immediate"), (1, "1 s"), (3, "3 s"), (5, "5 s"), (10, "10 s"), (30, "30 s")] {
                    changed |= ui.selectable_value(&mut c.delay_secs, s, label).changed();
                }
                ui.label("Custom:");
                changed |= ui.add(egui::DragValue::new(&mut c.delay_secs).range(0..=600).suffix(" s")).changed();
            });
            changed |= toggle(ui, &mut c.cancel_on_reconnect, "Cancel if the key is plugged back in during the delay").changed();
            changed |= toggle(ui, &mut c.auto_rearm, "Re-arm automatically when the key returns").changed();
            ui.label(RichText::new("Without automatic re-arming you have to press “Arm protection”.").color(muted()));
        });
        if changed {
            let new = c.clone();
            self.save(move |cfg| {
                let armed = cfg.armed;
                let pin_hash = std::mem::take(&mut cfg.pin_hash);
                *cfg = new;
                cfg.armed = armed;
                cfg.pin_hash = pin_hash;
            });
        }
        self.config.command = c.command;
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        card(ui, "PIN (optional)", |ui| {
            let set = self.has_pin();
            hint(ui, if set { "A PIN is required to disarm, stop monitoring, or remove a key while armed." } else { "No PIN: disarming is immediate." });
            let labels = ["Current PIN", "New PIN", "Repeat new PIN"];
            for (i, label) in labels.iter().enumerate().skip(if set { 0 } else { 1 }) {
                ui.add(egui::TextEdit::singleline(&mut self.pin_fields[i]).password(true).hint_text(*label).margin(egui::vec2(10.0, 7.0)));
            }
            ui.horizontal(|ui| {
                if accented(ui, if set { "Change PIN" } else { "Set PIN" }).clicked() {
                    let r = self.change_pin(false);
                    self.report(r);
                }
                if set && ui.button("Remove PIN").clicked() {
                    let r = self.change_pin(true);
                    self.report(r);
                }
            });
        });
        let locked = self.locked() && !self.unlocked;
        if locked {
            self.unlock_button(ui);
        }
        card(ui, "Startup", |ui| {
            if locked {
                ui.disable();
            }
            let mut auto = self.config.autostart;
            if toggle(ui, &mut auto, sys::SIGN_IN_LABEL).changed() {
                match sys::set_autostart(auto) {
                    Ok(()) => self.save(|c| c.autostart = auto),
                    Err(e) => self.report(Err(e)),
                }
            }
            hint(ui, sys::AUTOSTART_NOTE);
            hint(ui, "If protection was armed, it resumes as soon as the key is detected.");
        });
        card(ui, "Recognition", |ui| {
            if locked {
                ui.disable();
            }
            let mut t = self.config.require_token;
            if toggle(ui, &mut t, "Also require the registration file on the key").changed() {
                self.save(|c| c.require_token = t);
            }
        });
        card(ui, "Background monitoring", |ui| {
            if self.running {
                if ui.button("Stop monitoring").on_hover_text("Protection stays off until you start it again").clicked() {
                    self.request(Guarded::Stop);
                }
            } else if ui.button("Start monitoring").clicked() {
                self.start_monitor();
            }
        });
    }

    fn events_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if accented(ui, "Export CSV").clicked() {
                if let Some(path) = rfd::FileDialog::new().set_file_name("event-log.csv").save_file() {
                    let quote = |s: &str| {
                        let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_string() };
                        format!("\"{}\"", s.replace('"', "\"\""))
                    };
                    let mut out = String::from("\u{feff}date;type;detail\r\n");
                    for e in self.store.events(5000).unwrap_or_default() {
                        out.push_str(&format!("{};{};{}\r\n", quote(&e.when), quote(&e.kind), quote(&e.detail)));
                    }
                    let r = std::fs::write(&path, out).map(|_| "Log exported".to_string()).map_err(Into::into);
                    self.report(r);
                }
            }
            if ui.button("Clear log").clicked() {
                let r = self.store.clear_events().map(|_| "Log cleared".to_string());
                self.report(r);
                self.events.clear();
            }
        });
        card(ui, "", |ui| {
            if self.events.is_empty() {
                hint(ui, "No events yet. Removals, arming and errors appear here.");
            }
            egui::Grid::new("events").num_columns(3).spacing([16.0, 8.0]).show(ui, |ui| {
                for e in &self.events {
                    ui.label(RichText::new(&e.when).color(muted()).size(13.0));
                    let color = match e.kind.as_str() {
                        "Error" | "Alert" => red(),
                        "Action" => accent(),
                        _ => muted(),
                    };
                    ui.horizontal(|ui| pill(ui, &e.kind, color));
                    ui.add(egui::Label::new(&e.detail).wrap());
                    ui.end_row();
                }
            });
        });
    }
}

impl App {
    /// Builds one frame of the window.
    pub fn frame(&mut self, ctx: &egui::Context) {
        // Minimizing releases the whole window process; the tray monitor stays.
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.refreshed.is_none_or(|t| t.elapsed() > Duration::from_millis(1000)) {
            self.refresh();
        }
        self.tray_request();
        self.poll_background(ctx);
        ctx.request_repaint_after(Duration::from_millis(300));
        set_mood(ctx, self.mood());
        titlebar::show(ctx);

        let nav = egui::Frame::none().fill(side_color()).inner_margin(egui::Margin::symmetric(14.0, 24.0));
        let healthy = self.healthy();
        let mut switch_theme = false;
        egui::SidePanel::left("nav").show_separator_line(false).resizable(false).exact_width(220.0).frame(nav).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(RichText::new("TetherLock").font(bold(20.0)));
            });
            ui.add_space(20.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            for (tab, label, icon) in TABS {
                let on = self.tab == tab;
                let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 44.0), egui::Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, label));
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if on || resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(r, 22.0, if on { soft() } else { surface_color() });
                }
                let color = if on { accent() } else { muted() };
                icon.paint_scaled(ui.painter(), r.left_center() + egui::vec2(23.0, 0.0), color, 0.9);
                let font = if on { bold(14.5) } else { egui::FontId::proportional(14.5) };
                ui.painter().text(r.left_center() + egui::vec2(46.0, 0.0), egui::Align2::LEFT_CENTER, label, font, color);
                if resp.clicked() {
                    self.tab = tab;
                    self.message = None;
                    self.confirm_unregister = None;
                    self.pending = None;
                    self.unlocked = false;
                    self.refreshed = None;
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                let label = if is_light() { "Dark mode" } else { "Light mode" };
                let button = egui::Button::new(label)
                    .fill(egui::Color32::TRANSPARENT)
                    .stroke(egui::Stroke::new(1.0_f32, border()))
                    .rounding(22.0)
                    .min_size(egui::vec2(150.0, 44.0));
                switch_theme = ui.add(button).clicked();
                if !healthy {
                    ui.label(RichText::new("Monitoring is off").color(red()).size(13.0));
                }
            });
        });
        if switch_theme {
            let light = !is_light();
            set_theme(ctx, light);
            if let Err(e) = self.store.set_flag("light_theme", light) {
                self.report(Err(e));
            }
            ctx.request_repaint();
        }
        self.toast(ctx);
        let page = egui::Frame::none().fill(bg()).inner_margin(egui::Margin { left: 32.0, right: 32.0, top: titlebar::HEIGHT + 8.0, bottom: 28.0 });
        egui::CentralPanel::default().frame(page).show(ctx, |ui| {
            if self.pending.is_some() {
                self.unlock_view(ui);
                return;
            }
            if self.tab != Tab::Dashboard {
                ui.heading(TABS.iter().find(|t| t.0 == self.tab).map_or("", |t| t.1));
                ui.add_space(8.0);
            }
            egui::ScrollArea::vertical().id_salt(self.tab as u8).auto_shrink(false).show(ui, |ui| {
                if self.tab != Tab::Dashboard {
                    ui.set_max_width(ui.available_width().min(860.0));
                }
                ui.spacing_mut().scroll.bar_width = 6.0;
                match self.tab {
                    Tab::Dashboard => self.dashboard(ui),
                    Tab::Keys => self.registered_keys(ui),
                    Tab::Devices => self.devices_tab(ui),
                    Tab::Protection => self.protection_tab(ui),
                    Tab::Settings => self.settings_tab(ui),
                    Tab::Events => self.events_tab(ui),
                    Tab::Information => info::show(ui),
                }
            });
        });
    }
}
