mod app;
mod info;
mod style;

use eframe::egui;

pub fn run() -> anyhow::Result<()> {
    // One window only: a second launch brings the first one forward.
    if !crate::win::claim_window() {
        crate::win::focus_window();
        return Ok(());
    }
    let app = app::App::new()?;
    let icon = egui::IconData { rgba: style::LOGO.to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("TetherLock")
            .with_icon(icon)
            .with_inner_size([1040.0, 720.0])
            .with_min_inner_size([820.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "TetherLock",
        options,
        Box::new(move |cc| {
            style::apply(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("The graphical interface is not available: {e}"))
}
