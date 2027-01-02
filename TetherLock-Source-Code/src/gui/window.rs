//! The window: winit for input, egui for layout, softbuffer to show the pixels.
use super::app::App;
use super::raster::Painter;
use super::style;
use super::titlebar;
use std::hash::{Hash, Hasher};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Icon, Theme, Window, WindowId};

struct View {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    input: egui_winit::State,
    info: egui::ViewportInfo,
}

struct Shell {
    app: App,
    ctx: egui::Context,
    painter: Painter,
    view: Option<View>,
    /// Fingerprint of the frame on screen: unchanged frames are not redrawn.
    shown: u64,
    wake: Option<Instant>,
    error: Option<anyhow::Error>,
}

pub fn run(app: App) -> anyhow::Result<()> {
    let ctx = egui::Context::default();
    style::apply(&ctx, app.light_theme());
    let mut shell = Shell { app, ctx, painter: Painter::default(), view: None, shown: 0, wake: None, error: None };
    EventLoop::new()?.run_app(&mut shell)?;
    match shell.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

impl Shell {
    fn open(&self, events: &ActiveEventLoop) -> anyhow::Result<View> {
        let attributes = Window::default_attributes()
            .with_title("TetherLock")
            .with_decorations(!titlebar::CUSTOM)
            .with_window_icon(Icon::from_rgba(style::LOGO.to_vec(), 64, 64).ok())
            .with_theme(Some(if style::is_light() { Theme::Light } else { Theme::Dark }))
            .with_inner_size(LogicalSize::new(1040.0, 720.0))
            .with_min_inner_size(LogicalSize::new(820.0, 560.0));
        // Windows drops the shadow of a frameless window unless asked to keep it.
        #[cfg(windows)]
        let attributes = winit::platform::windows::WindowAttributesExtWindows::with_undecorated_shadow(attributes, true);
        // So the taskbar and app menu can match this window to an installed
        // tetherlock.desktop and show its icon (X11 WM_CLASS / Wayland app_id).
        #[cfg(target_os = "linux")]
        let attributes = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;
            let attributes = WindowAttributesExtX11::with_name(attributes, "TetherLock", "TetherLock");
            WindowAttributesExtWayland::with_name(attributes, "TetherLock", "TetherLock")
        };
        let window = Rc::new(events.create_window(attributes)?);
        let context = softbuffer::Context::new(window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        let surface = softbuffer::Surface::new(&context, window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        let input = egui_winit::State::new(
            self.ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(2048),
        );
        Ok(View { window, surface, input, info: Default::default() })
    }

    fn draw(&mut self, events: &ActiveEventLoop) -> anyhow::Result<()> {
        let Some(view) = self.view.as_mut() else { return Ok(()) };
        egui_winit::update_viewport_info(&mut view.info, &self.ctx, &view.window, false);
        let mut input = view.input.take_egui_input(&view.window);
        input.viewports.insert(egui::ViewportId::ROOT, view.info.clone());
        let output = self.ctx.run(input, |ctx| self.app.frame(ctx));
        view.input.handle_platform_output(&view.window, output.platform_output);

        let viewport = output.viewport_output.get(&egui::ViewportId::ROOT);
        if viewport.is_some_and(|v| v.commands.contains(&egui::ViewportCommand::Close)) {
            events.exit();
            return Ok(());
        }
        for command in viewport.map_or(&[][..], |v| &v.commands) {
            match command {
                egui::ViewportCommand::SetTheme(theme) => {
                    view.window.set_theme(Some(if *theme == egui::SystemTheme::Light { Theme::Light } else { Theme::Dark }));
                }
                egui::ViewportCommand::Minimized(on) => view.window.set_minimized(*on),
                egui::ViewportCommand::Maximized(on) => view.window.set_maximized(*on),
                // Refusals only mean the system cannot move the window right now.
                egui::ViewportCommand::StartDrag => {
                    let _ = view.window.drag_window();
                }
                egui::ViewportCommand::BeginResize(direction) => {
                    let _ = view.window.drag_resize_window(resize_direction(*direction));
                }
                _ => {}
            }
        }
        self.wake = viewport.and_then(|v| Instant::now().checked_add(v.repaint_delay));

        let textures_changed = !output.textures_delta.set.is_empty();
        for (id, delta) in output.textures_delta.set {
            self.painter.set_texture(id, &delta);
        }
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);

        let size = view.window.inner_size();
        if let (Some(width), Some(height)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            let fingerprint = fingerprint(&primitives, size.width, size.height);
            if textures_changed || fingerprint != self.shown {
                view.surface.resize(width, height).map_err(|e| anyhow::anyhow!("{e}"))?;
                let mut buffer = view.surface.buffer_mut().map_err(|e| anyhow::anyhow!("{e}"))?;
                self.painter.paint(&mut buffer, size.width, size.height, output.pixels_per_point, style::bg(), &primitives);
                buffer.present().map_err(|e| anyhow::anyhow!("{e}"))?;
                self.shown = fingerprint;
            }
        }
        for id in output.textures_delta.free {
            self.painter.free_texture(id);
        }
        Ok(())
    }
}

fn resize_direction(d: egui::viewport::ResizeDirection) -> winit::window::ResizeDirection {
    use egui::viewport::ResizeDirection as E;
    use winit::window::ResizeDirection as W;
    match d {
        E::North => W::North,
        E::South => W::South,
        E::East => W::East,
        E::West => W::West,
        E::NorthEast => W::NorthEast,
        E::SouthEast => W::SouthEast,
        E::NorthWest => W::NorthWest,
        E::SouthWest => W::SouthWest,
    }
}

fn fingerprint(primitives: &[egui::ClippedPrimitive], width: u32, height: u32) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (width, height).hash(&mut h);
    for p in primitives {
        let egui::epaint::Primitive::Mesh(mesh) = &p.primitive else { continue };
        for f in [p.clip_rect.min.x, p.clip_rect.min.y, p.clip_rect.max.x, p.clip_rect.max.y] {
            f.to_bits().hash(&mut h);
        }
        mesh.texture_id.hash(&mut h);
        mesh.indices.hash(&mut h);
        for v in &mesh.vertices {
            (v.pos.x.to_bits(), v.pos.y.to_bits(), v.uv.x.to_bits(), v.uv.y.to_bits(), v.color).hash(&mut h);
        }
    }
    h.finish()
}

impl ApplicationHandler for Shell {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        match self.open(events) {
            Ok(view) => {
                view.window.request_redraw();
                self.view = Some(view);
            }
            Err(e) => {
                self.error = Some(e);
                events.exit();
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(view) = self.view.as_mut() else { return };
        let response = view.input.on_window_event(&view.window, &event);
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::RedrawRequested => {
                // The system may have discarded the window contents.
                if let Err(e) = self.draw(events) {
                    self.error = Some(e);
                    events.exit();
                }
            }
            WindowEvent::Occluded(false) | WindowEvent::Focused(true) => {
                self.shown = 0;
                view.window.request_redraw();
            }
            _ if response.repaint => view.window.request_redraw(),
            _ => {}
        }
    }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if let (StartCause::ResumeTimeReached { .. }, Some(view)) = (cause, &self.view) {
            view.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        events.set_control_flow(self.wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}
