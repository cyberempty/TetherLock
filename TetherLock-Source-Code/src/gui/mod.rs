mod app;
mod info;
mod raster;
mod style;
mod titlebar;
mod window;

pub fn run() -> anyhow::Result<()> {
    // One window only: a second launch brings the first one forward.
    if !crate::sys::claim_window() {
        crate::sys::focus_window();
        return Ok(());
    }
    window::run(app::App::new()?).map_err(|e| anyhow::anyhow!("The graphical interface is not available: {e}"))
}
