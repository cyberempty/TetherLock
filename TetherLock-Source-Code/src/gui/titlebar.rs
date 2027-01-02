//! The window has no system title bar: the theme reaches the top edge, and the
//! program draws minimise, maximise and close itself. macOS keeps its own bar.
use super::style::{muted, soft, text_color};
use egui::viewport::ResizeDirection;
use egui::{pos2, vec2, Color32, CursorIcon, Rect, Sense, Stroke, ViewportCommand};

pub const CUSTOM: bool = !cfg!(target_os = "macos");
/// Height of the strip that drags the window.
pub const HEIGHT: f32 = 32.0;
const BUTTON: f32 = 46.0;
const EDGE: f32 = 5.0;

pub fn show(ctx: &egui::Context) {
    if !CUSTOM {
        return;
    }
    let screen = ctx.screen_rect();
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    egui::Area::new(egui::Id::new("titlebar")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        ui.set_clip_rect(screen);
        let strip = Rect::from_min_size(screen.min, vec2(screen.width() - 3.0 * BUTTON, HEIGHT));
        let drag = ui.interact(strip, ui.id().with("drag"), Sense::click_and_drag());
        if drag.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        for (n, name) in ["Minimise", "Maximise", "Close"].into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(screen.right() - (3 - n) as f32 * BUTTON, screen.top()), vec2(BUTTON, HEIGHT));
            let resp = ui.interact(rect, ui.id().with(name), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            let hot = resp.hovered() || resp.has_focus();
            let pressed = resp.is_pointer_button_down_on();
            if hot {
                let fill = if n == 2 { Color32::from_rgb(0xc4, 0x2b, 0x1c) } else { soft() };
                ui.painter().rect_filled(rect, 0.0, if pressed { fill.gamma_multiply(0.8) } else { fill });
            }
            let color = match (hot, n) {
                (true, 2) => Color32::WHITE,
                (true, _) => text_color(),
                _ => muted(),
            };
            let line = Stroke::new(1.2_f32, color);
            let c = rect.center();
            let p = ui.painter();
            match n {
                0 => {
                    p.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], line);
                }
                1 if maximized => {
                    p.rect_stroke(Rect::from_min_size(c + vec2(-5.0, -2.0), vec2(8.0, 8.0)), 1.0, line);
                    p.add(egui::Shape::line(vec![c + vec2(-2.0, -5.0), c + vec2(6.0, -5.0), c + vec2(6.0, 3.0)], line));
                }
                1 => {
                    p.rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), 1.0, line);
                }
                _ => {
                    p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], line);
                    p.line_segment([c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)], line);
                }
            }
            if resp.clicked() {
                ctx.send_viewport_cmd(match n {
                    0 => ViewportCommand::Minimized(true),
                    1 => ViewportCommand::Maximized(!maximized),
                    _ => ViewportCommand::Close,
                });
            }
        }
    });
    if !maximized {
        resize(ctx, screen);
    }
}

/// Without a system frame the edges have to start the resize themselves.
fn resize(ctx: &egui::Context, screen: Rect) {
    use ResizeDirection::*;
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let (left, right) = (p.x < screen.left() + EDGE, p.x > screen.right() - EDGE);
    let (top, bottom) = (p.y < screen.top() + EDGE, p.y > screen.bottom() - EDGE);
    let (direction, cursor) = match (left, right, top, bottom) {
        (true, _, true, _) => (NorthWest, CursorIcon::ResizeNorthWest),
        (_, true, true, _) => (NorthEast, CursorIcon::ResizeNorthEast),
        (true, _, _, true) => (SouthWest, CursorIcon::ResizeSouthWest),
        (_, true, _, true) => (SouthEast, CursorIcon::ResizeSouthEast),
        (true, ..) => (West, CursorIcon::ResizeWest),
        (_, true, ..) => (East, CursorIcon::ResizeEast),
        (_, _, true, _) => (North, CursorIcon::ResizeNorth),
        (.., true) => (South, CursorIcon::ResizeSouth),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}
