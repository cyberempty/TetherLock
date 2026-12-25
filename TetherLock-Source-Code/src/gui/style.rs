//! Visual language: floating rounded panels, one light blue accent, dark or light.
use egui::{self, vec2, Color32, FontFamily, FontId, Pos2, RichText, Rounding, Stroke, TextStyle};
use std::sync::atomic::{AtomicBool, Ordering};

pub const LOGO: &[u8] = include_bytes!("../../assets/tetherlock-logo-64.rgba");

static LIGHT: AtomicBool = AtomicBool::new(false);

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

/// One colour per role, as (dark, light) hexadecimal values.
macro_rules! palette {
    ($($name:ident: $dark:literal, $light:literal;)*) => {$(
        pub fn $name() -> Color32 {
            let v: u32 = if is_light() { $light } else { $dark };
            Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
        }
    )*};
}
palette! {
    bg: 0x0b0d11, 0xe9edf2;
    surface_color: 0x171a21, 0xffffff;
    raised: 0x222732, 0xeef1f5;
    border: 0x272b35, 0xd6dce5;
    text_color: 0xeef0f4, 0x151a22;
    muted: 0x9ca3b2, 0x4f5a6b;
    accent: 0x4cb8ff, 0x005a9e;
    on_accent: 0x06121f, 0xffffff;
    soft: 0x18304a, 0xe3f0fb;
    green: 0x4ad68f, 0x17723f;
    red: 0xf46d6d, 0xb3261e;
}

/// Font family for titles: semibold where the system provides it.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn apply(ctx: &egui::Context, light: bool) {
    // Use the Windows system font when available.
    let mut fonts = egui::FontDefinitions::default();
    let dir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()) + "\\Fonts\\";
    if let Ok(bytes) = std::fs::read(dir.clone() + "segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), egui::FontData::from_owned(bytes));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    let mut titles = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Ok(bytes) = std::fs::read(dir + "seguisb.ttf") {
        fonts.font_data.insert("segoe-bold".into(), egui::FontData::from_owned(bytes));
        titles.insert(0, "segoe-bold".into());
    }
    fonts.families.insert(FontFamily::Name("bold".into()), titles);
    ctx.set_fonts(fonts);
    set_theme(ctx, light);

    // egui keeps one style for the dark theme and one for the light theme.
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(10.0, 10.0);
        s.spacing.button_padding = egui::vec2(16.0, 7.0);
        s.spacing.interact_size.y = 34.0;
        s.spacing.icon_width = 18.0;
        for (style, size) in [(TextStyle::Body, 15.0), (TextStyle::Button, 14.5), (TextStyle::Small, 12.5)] {
            s.text_styles.insert(style, FontId::new(size, FontFamily::Proportional));
        }
        s.text_styles.insert(TextStyle::Heading, bold(24.0));
    });
}

pub fn set_theme(ctx: &egui::Context, light: bool) {
    LIGHT.store(light, Ordering::Relaxed);
    let (theme, mut v) = if light { (egui::Theme::Light, egui::Visuals::light()) } else { (egui::Theme::Dark, egui::Visuals::dark()) };
    v.panel_fill = bg();
    v.window_fill = surface_color();
    v.extreme_bg_color = bg();
    v.faint_bg_color = raised();
    v.override_text_color = Some(text_color());
    v.selection.bg_fill = soft();
    v.selection.stroke = Stroke::new(1.0_f32, accent());
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.rounding = Rounding::same(17.0);
        w.weak_bg_fill = raised();
        w.bg_fill = raised();
        w.bg_stroke = Stroke::new(1.0_f32, border());
        w.expansion = 0.0;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, muted());
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border());
    ctx.set_theme(theme);
    ctx.set_visuals(v);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if light { egui::SystemTheme::Light } else { egui::SystemTheme::Dark }));
}

fn surface() -> egui::Frame {
    egui::Frame::none().fill(surface_color()).rounding(22.0).inner_margin(22.0)
}

pub fn card(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    surface().show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !title.is_empty() {
            ui.label(RichText::new(title).font(bold(16.0)));
            ui.add_space(4.0);
        }
        add(ui);
    });
    ui.add_space(6.0);
}

pub fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).font(bold(15.0)).color(on_accent())).fill(accent()).stroke(Stroke::NONE).rounding(23.0).min_size(egui::vec2(170.0, 46.0))
}

pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).color(muted()).size(13.0));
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
    let galley = ui.painter().layout(label.to_owned(), font, text_color(), wrap);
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
    p.rect_filled(track, 10.0, if *on { accent() } else { border() });
    if resp.has_focus() || resp.hovered() {
        p.rect_stroke(track.expand(2.0), 12.0, Stroke::new(1.0_f32, muted()));
    }
    p.circle_filled(egui::pos2(egui::lerp(track.left() + 10.0..=track.right() - 10.0, how_on), track.center().y), 7.0, if *on { on_accent() } else { text_color() });
    p.galley(egui::pos2(rect.left() + 48.0, rect.center().y - galley.size().y / 2.0), galley, text_color());
    resp
}

/// Large selectable or clickable block: icon, small caption and title.
pub fn tile(ui: &mut egui::Ui, icon: Icon, title: &str, note: &str, selected: bool, note_first: bool) -> egui::Response {
    let width = ui.available_width();
    let text_width = (width - 70.0).max(40.0);
    let layout = |ui: &egui::Ui, text: &str, size: f32, color: Color32| ui.painter().layout(text.to_owned(), FontId::proportional(size), color, text_width);
    let title_text = layout(ui, title, 15.5, text_color());
    let note_text = layout(ui, note, 12.5, muted());
    let height = (title_text.size().y + note_text.size().y + 30.0).max(68.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, enabled, selected, format!("{title}. {note}")));
    let hot = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    let fill = if selected { soft() } else if hot { raised() } else { surface_color() };
    p.rect_filled(rect, 18.0, fill);
    if selected || hot {
        p.rect_stroke(rect.shrink(0.5), 18.0, Stroke::new(1.0_f32, if selected { accent() } else { border() }));
    }
    icon.paint(p, egui::pos2(rect.left() + 30.0, rect.center().y), if selected { accent() } else { muted() });
    let (first, second) = if note_first { (note_text, title_text) } else { (title_text, note_text) };
    let top = rect.center().y - (first.size().y + second.size().y + 2.0) / 2.0;
    let below = top + first.size().y + 2.0;
    p.galley(egui::pos2(rect.left() + 56.0, top), first, text_color());
    p.galley(egui::pos2(rect.left() + 56.0, below), second, text_color());
    resp
}

/// Dashboard summary: icon on top, then caption and value.
pub fn summary(ui: &mut egui::Ui, icon: Icon, caption: &str, value: &str) -> egui::Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, SUMMARY_HEIGHT), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{caption}: {value}")));
    let p = ui.painter();
    p.rect_filled(rect, 22.0, if resp.hovered() || resp.has_focus() { raised() } else { surface_color() });
    icon.paint(p, rect.left_top() + vec2(29.0, 28.0), accent());
    let clip = p.with_clip_rect(rect.shrink2(vec2(14.0, 0.0)));
    clip.text(rect.left_top() + vec2(20.0, 52.0), egui::Align2::LEFT_TOP, caption, FontId::proportional(13.0), muted());
    clip.text(rect.left_top() + vec2(20.0, 72.0), egui::Align2::LEFT_TOP, value, bold(17.0), text_color());
    resp
}

pub const SUMMARY_HEIGHT: f32 = 108.0;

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
