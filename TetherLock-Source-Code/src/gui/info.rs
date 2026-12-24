use super::style::*;
use crate::sys;
use eframe::egui::{self, RichText};

fn bullets(ui: &mut egui::Ui, title: &str, items: &[&str]) {
    card(ui, title, |ui| {
        for item in items {
            ui.horizontal_top(|ui| {
                ui.label(RichText::new("•").color(MUTED));
                ui.add(egui::Label::new(*item).wrap());
            });
        }
    });
}

pub fn show(ui: &mut egui::Ui) {
    bullets(ui, "What TetherLock does", &[
        "Turns one or more USB flash drives into physical security keys for this computer.",
        if cfg!(windows) { "Watches for hardware changes using Windows Plug and Play events, without constant polling." } else { "Checks the USB drives in the background, about once or twice a second." },
        "When any connected registered key is unplugged, it locks, sleeps, hibernates, shuts down, restarts or runs your own command, immediately or after a delay.",
        "Keys can be given names and an optional PIN protects disarming.",
        if cfg!(target_os = "macos") { "There is no menu bar icon yet: use this window to control the monitor." } else { "Tray dot: green means Armed, red means Disarmed or interrupted, no dot means Standby." },
        "Runs as a portable program, with no installation, and keeps monitoring after the window is closed.",
    ]);
    bullets(ui, "What TetherLock does not do", &[
        "It is not an antivirus or a firewall.",
        "It does not lock the BIOS/UEFI.",
        "It cannot stop anyone from pulling out the drive or forcing a restart or power-off.",
        "It does not encrypt anything. Your files are not protected if the system disk is not encrypted (for example with BitLocker, LUKS or FileVault).",
        "Someone using an already unlocked PC can disarm it or close it. Common USB drives can be cloned or imitated.",
    ]);
    bullets(ui, "Security and privacy", &[
        "The key is identified by USB vendor ID, product ID, capacity and serial number, not by its drive letter. Drives without a serial also need the registration file, which anyone can copy.",
        "Settings, database and event log stay in the “data” folder next to the program. There is no telemetry and no network communication.",
        if cfg!(windows) { "Two things live outside that folder: a small registration folder on the USB key and, only if you enable autostart, one Windows Registry entry." } else { "Outside that folder there are: a small registration folder on the USB key, the autostart file if you enable it, and a private key file if you authorize a custom command." },
        "The optional PIN is stored only as an Argon2id hash. It deters casual use; someone who can end the process or delete the data folder can bypass it.",
        "A custom command is authorized for this user and computer only. Only authorize commands you understand.",
    ]);
    card(ui, "Portability", |ui| {
        let data = sys::data_dir().map(|d| d.join("tetherlock.db").display().to_string()).unwrap_or_default();
        egui::Grid::new("portability").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
            for (k, v) in [
                ("Built with", "Rust, egui, SQLite"),
                ("Database and settings", data.as_str()),
                ("System", sys::OS_NAME),
            ] {
                ui.label(RichText::new(k).color(MUTED));
                ui.add(egui::Label::new(v).wrap());
                ui.end_row();
            }
        });
    });
}
