//! Visual language: flat graphite surfaces, one light blue accent.
use eframe::egui::{self, vec2, Color32, FontFamily, FontId, Pos2, RichText, Rounding, Stroke, TextStyle};

pub const LOGO: &[u8] = include_bytes!("../../assets/tetherlock-logo-64.rgba");
pub const BG: Color32 = Color32::from_rgb(15, 17, 21);
pub const SIDEBAR: Color32 = Color32::from_rgb(19, 22, 28);
pub const SURFACE: Color32 = Color32::from_rgb(25, 29, 36);
pub const RAISED: Color32 = Color32::from_rgb(33, 38, 47);
pub const BORDER: Color32 = Color32::from_rgb(41, 47, 58);
pub const TEXT: Color32 = Color32::from_rgb(236, 238, 242);
pub const MUTED: Color32 = Color32::from_rgb(139, 147, 163);
pub const ACCENT: Color32 = Color32::from_rgb(76, 184, 255);
pub const GREEN: Color32 = Color32::from_rgb(74, 214, 143);
pub const RED: Color32 = Color32::from_rgb(244, 109, 109);

pub fn apply(ctx: &egui::Context) {
    // Use the Windows system font when available.
    let mut fonts = egui::FontDefinitions::default();
    let dir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()) + "\\Fonts\\";
    if let Ok(bytes) = std::fs::read(dir + "segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), egui::FontData::from_owned(bytes));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.extreme_bg_color = BG;
    v.faint_bg_color = RAISED;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = Color32::from_rgb(30, 70, 104);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.rounding = Rounding::same(9.0);
        w.weak_bg_fill = RAISED;
        w.bg_fill = RAISED;
        w.bg_stroke = Stroke::new(1.0_f32, BORDER);
        w.expansion = 0.0;
    }
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(43, 49, 61);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, MUTED);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(v);

    let mut s = (*ctx.style()).clone();
    s.spacing.item_spacing = egui::vec2(10.0, 10.0);
    s.spacing.button_padding = egui::vec2(14.0, 7.0);
    s.spacing.interact_size.y = 32.0;
    s.spacing.icon_width = 18.0;
    for (style, size) in [(TextStyle::Body, 15.0), (TextStyle::Button, 14.5), (TextStyle::Small, 12.5), (TextStyle::Heading, 24.0)] {
        s.text_styles.insert(style, FontId::new(size, FontFamily::Proportional));
    }
    ctx.set_style(s);
}

fn surface() -> egui::Frame {
    egui::Frame::none().fill(SURFACE).rounding(14.0).inner_margin(20.0)
}

pub fn card(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    surface().show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !title.is_empty() {
            ui.label(RichText::new(title).size(16.0).strong());
            ui.add_space(4.0);
        }
        add(ui);
    });
    ui.add_space(6.0);
}

pub fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(BG).strong()).fill(ACCENT).stroke(Stroke::NONE).rounding(10.0).min_size(egui::vec2(160.0, 40.0))
}

pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).color(MUTED).size(13.0));
}

/// Small coloured status label.
pub fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::none().fill(color.gamma_multiply(0.14)).rounding(20.0).inner_margin(egui::Margin::symmetric(10.0, 3.0)).show(ui, |ui| {
        ui.label(RichText::new(text).size(12.5).color(color));
    });
}

/// On/off switch with its label; both are clickable.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    let font = TextStyle::Body.resolve(ui.style());
    let wrap = (ui.available_width() - 48.0).max(60.0);
    let galley = ui.painter().layout(label.to_owned(), font, TEXT, wrap);
    let size = egui::vec2(48.0 + galley.size().x, galley.size().y.max(24.0));
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *on, label));
    let how_on = ui.ctx().animate_bool(resp.id, *on);
    let track = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.center().y - 10.0), egui::vec2(36.0, 20.0));
    let p = ui.painter();
    p.rect_filled(track, 10.0, if *on { ACCENT } else { BORDER });
    if resp.has_focus() || resp.hovered() {
        p.rect_stroke(track.expand(2.0), 12.0, Stroke::new(1.0_f32, MUTED));
    }
    p.circle_filled(egui::pos2(egui::lerp(track.left() + 10.0..=track.right() - 10.0, how_on), track.center().y), 7.0, if *on { BG } else { TEXT });
    p.galley(egui::pos2(rect.left() + 48.0, rect.center().y - galley.size().y / 2.0), galley, TEXT);
    resp
}

/// Large selectable or clickable block: icon, small caption and title.
pub fn tile(ui: &mut egui::Ui, icon: Icon, title: &str, note: &str, selected: bool, note_first: bool) -> egui::Response {
    let width = ui.available_width();
    let text_width = (width - 70.0).max(40.0);
    let layout = |ui: &egui::Ui, text: &str, size: f32, color: Color32| ui.painter().layout(text.to_owned(), FontId::proportional(size), color, text_width);
    let title_text = layout(ui, title, 15.5, TEXT);
    let note_text = layout(ui, note, 12.5, MUTED);
    let height = (title_text.size().y + note_text.size().y + 30.0).max(68.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, enabled, selected, format!("{title}. {note}")));
    let hot = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    let fill = if selected { ACCENT.gamma_multiply(0.11) } else if hot { RAISED } else { SURFACE };
    p.rect_filled(rect, 14.0, fill);
    if selected || hot {
        p.rect_stroke(rect.shrink(0.5), 14.0, Stroke::new(1.0_f32, if selected { ACCENT } else { BORDER }));
    }
    icon.paint(p, egui::pos2(rect.left() + 30.0, rect.center().y), if selected { ACCENT } else { MUTED });
    let (first, second) = if note_first { (note_text, title_text) } else { (title_text, note_text) };
    let top = rect.center().y - (first.size().y + second.size().y + 2.0) / 2.0;
    let below = top + first.size().y + 2.0;
    p.galley(egui::pos2(rect.left() + 56.0, top), first, TEXT);
    p.galley(egui::pos2(rect.left() + 56.0, below), second, TEXT);
    resp
}

/// Line icons drawn by the program, so no icon font is needed.
#[derive(Clone, Copy)]
pub enum Icon {
    Home,
    Key,
    Usb,
    Bolt,
    Sliders,
    List,
    Info,
    Lock,
    Unlock,
    Moon,
    Snow,
    Power,
    Restart,
    Terminal,
    Clock,
}

impl Icon {
    /// Draws on a 20 x 20 grid around `c`.
    pub fn paint(self, p: &egui::Painter, c: Pos2, color: Color32) {
        self.paint_scaled(p, c, color, 1.0);
    }

    pub fn paint_scaled(self, p: &egui::Painter, c: Pos2, color: Color32, k: f32) {
        let s = Stroke::new(1.6 * k, color);
        let at = |x: f32, y: f32| c + vec2(x, y) * k;
        let line = |points: &[(f32, f32)]| {
            p.add(egui::Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), s));
        };
        let ring = |x: f32, y: f32, r: f32| {
            p.circle_stroke(at(x, y), r * k, s);
        };
        let dot = |x: f32, y: f32, r: f32| {
            p.circle_filled(at(x, y), r * k, color);
        };
        let boxed = |x: f32, y: f32, w: f32, h: f32| {
            p.rect_stroke(egui::Rect::from_min_size(at(x, y), vec2(w, h) * k), 2.0 * k, s);
        };
        // Arc in degrees, clockwise from three o'clock.
        let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| {
            let points: Vec<(f32, f32)> = (0..=24).map(|i| {
                let a = (from + (to - from) * i as f32 / 24.0).to_radians();
                (x + r * a.cos(), y + r * a.sin())
            }).collect();
            line(&points);
        };
        match self {
            Icon::Home => {
                for (x, y) in [(-8.0, -8.0), (1.5, -8.0), (-8.0, 1.5), (1.5, 1.5)] {
                    boxed(x, y, 6.5, 6.5);
                }
            }
            Icon::Key => {
                ring(-4.0, 3.0, 4.5);
                line(&[(-0.8, -0.2), (7.5, -8.5)]);
                line(&[(4.0, -5.0), (7.0, -2.0)]);
            }
            Icon::Usb => {
                // Flash drive lying at an angle: body, metal plug, two contacts.
                line(&[(-9.0, 3.5), (1.0, -6.5), (6.5, -1.0), (-3.5, 9.0), (-9.0, 3.5)]);
                line(&[(2.0, -5.5), (5.5, -9.0), (9.0, -5.5), (5.5, -2.0)]);
                dot(5.5, -5.5, 1.0);
            }
            Icon::Bolt => line(&[(2.0, -9.0), (-5.0, 1.5), (0.0, 1.5), (-2.0, 9.0), (5.0, -1.5), (0.0, -1.5), (2.0, -9.0)]),
            Icon::Sliders => {
                for (y, x) in [(-6.0, 3.0), (0.0, -4.0), (6.0, 1.0)] {
                    line(&[(-8.0, y), (8.0, y)]);
                    dot(x, y, 2.6);
                }
            }
            Icon::List => {
                for y in [-6.0, 0.0, 6.0] {
                    dot(-7.0, y, 1.4);
                    line(&[(-3.0, y), (8.0, y)]);
                }
            }
            Icon::Info => {
                ring(0.0, 0.0, 8.5);
                line(&[(0.0, -0.5), (0.0, 4.5)]);
                dot(0.0, -4.0, 1.3);
            }
            Icon::Lock | Icon::Unlock => {
                boxed(-7.0, -1.0, 14.0, 10.0);
                let lift = if matches!(self, Icon::Unlock) { -2.0 } else { 0.0 };
                arc(0.0, -4.0 + lift, 4.5, 180.0, 360.0);
                line(&[(-4.5, -4.0 + lift), (-4.5, -1.0)]);
                line(&[(4.5, -4.0 + lift), (4.5, if lift == 0.0 { -1.0 } else { -4.0 })]);
                dot(0.0, 4.0, 1.6);
            }
            Icon::Moon => {
                arc(0.0, 0.0, 8.0, 0.0, 270.0);
                line(&[(0.0, -8.0), (-0.5, -3.0), (3.0, 0.5), (8.0, 0.0)]);
            }
            Icon::Snow => {
                for a in [90.0_f32, 30.0, 150.0] {
                    let (x, y) = (8.5 * a.to_radians().cos(), 8.5 * a.to_radians().sin());
                    line(&[(-x, -y), (x, y)]);
                }
            }
            Icon::Power => {
                arc(0.0, 0.5, 7.5, -55.0, 235.0);
                line(&[(0.0, -9.0), (0.0, -0.5)]);
            }
            Icon::Restart => {
                arc(0.0, 0.0, 7.5, 0.0, 300.0);
                line(&[(0.0, -8.5), (4.0, -6.3), (1.2, -2.8)]);
            }
            Icon::Terminal => {
                boxed(-9.0, -8.0, 18.0, 16.0);
                line(&[(-5.0, -3.0), (-2.0, 0.0), (-5.0, 3.0)]);
                line(&[(0.0, 4.0), (5.0, 4.0)]);
            }
            Icon::Clock => {
                ring(0.0, 0.0, 8.5);
                line(&[(0.0, -5.0), (0.0, 0.0), (3.5, 2.0)]);
            }
        }
    }
}
