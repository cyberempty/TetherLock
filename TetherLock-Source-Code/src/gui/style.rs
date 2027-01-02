//! Visual language: flat side menu, rounded cards, and one colour for the whole
//! window that follows the protection state: green, orange or red. Dark or light.
use egui::{self, vec2, Color32, FontFamily, FontId, Pos2, RichText, Rounding, Stroke, TextStyle};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

pub const LOGO: &[u8] = include_bytes!("../../assets/tetherlock-logo-64.rgba");

static LIGHT: AtomicBool = AtomicBool::new(false);

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

/// What the colour of the window says about the computer.
#[derive(Clone, Copy, PartialEq)]
pub enum Mood {
    /// Green: protected.
    Safe,
    /// Red: not protected.
    Exposed,
    /// Orange: anything in between, such as waiting for the key.
    Pending,
}

static MOOD: AtomicU8 = AtomicU8::new(Mood::Exposed as u8);

pub fn mood() -> Mood {
    match MOOD.load(Ordering::Relaxed) {
        0 => Mood::Safe,
        1 => Mood::Exposed,
        _ => Mood::Pending,
    }
}

/// Repaints the whole theme, only when the colour actually changes.
pub fn set_mood(ctx: &egui::Context, new: Mood) {
    if MOOD.swap(new as u8, Ordering::Relaxed) != new as u8 {
        set_theme(ctx, is_light());
        ctx.request_repaint();
    }
}

/// One colour per role. Order: green, red, orange; first dark, then light.
struct Palette {
    bg: u32,
    side: u32,
    surface: u32,
    border: u32,
    muted: u32,
    text: u32,
    accent: u32,
    on_accent: u32,
    panel: u32,
    soft: u32,
}

macro_rules! p {
    ($($v:literal)*) => {{
        let [bg, side, surface, border, muted, text, accent, on_accent, panel, soft] = [$($v),*];
        Palette { bg, side, surface, border, muted, text, accent, on_accent, panel, soft }
    }};
}

const DARK: [Palette; 3] = [
    p!(0x07120d 0x0c1d15 0x11261c 0x2c5440 0xa9c4b6 0xf2f7f4 0x5ee6a0 0x062014 0x10201a 0x1d3a2c),
    p!(0x140808 0x200d0e 0x2a1213 0x5c2c2e 0xd0adad 0xf7f2f2 0xff6b6b 0x240606 0x221213 0x402022),
    p!(0x140e06 0x21170a 0x2b1f0e 0x5e4420 0xd2bfa0 0xf7f5f2 0xffa94d 0x241302 0x231a10 0x43301a),
];
const LIGHT_SET: [Palette; 3] = [
    p!(0xf3f7f5 0xffffff 0xffffff 0xc5d6cc 0x4d5f55 0x10201a 0x0f6b44 0xffffff 0xe1f3e9 0xd8f0e3),
    p!(0xf8f3f3 0xffffff 0xffffff 0xdcc5c4 0x6a5150 0x221414 0xb3261e 0xffffff 0xfbe5e4 0xf8dcda),
    p!(0xf8f5f1 0xffffff 0xffffff 0xdbcfbd 0x655844 0x221a10 0x8a4b00 0xffffff 0xfaebd8 0xf7e2c6),
];

fn palette() -> &'static Palette {
    let set = if is_light() { &LIGHT_SET } else { &DARK };
    &set[MOOD.load(Ordering::Relaxed) as usize % 3]
}

fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

macro_rules! roles {
    ($($name:ident: $field:ident;)*) => {$(
        pub fn $name() -> Color32 {
            rgb(palette().$field)
        }
    )*};
}
roles! {
    bg: bg;
    side_color: side;
    surface_color: surface;
    border: border;
    muted: muted;
    text_color: text;
    accent: accent;
    on_accent: on_accent;
    panel_color: panel;
    soft: soft;
}

/// Status labels keep their meaning whatever the theme colour is.
pub fn green() -> Color32 {
    rgb(if is_light() { 0x0f6b44 } else { 0x5ee6a0 })
}

pub fn red() -> Color32 {
    rgb(if is_light() { 0xb3261e } else { 0xff6b6b })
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
        s.text_styles.insert(TextStyle::Heading, bold(26.0));
    });
}

pub fn set_theme(ctx: &egui::Context, light: bool) {
    LIGHT.store(light, Ordering::Relaxed);
    let (theme, mut v) = if light { (egui::Theme::Light, egui::Visuals::light()) } else { (egui::Theme::Dark, egui::Visuals::dark()) };
    v.panel_fill = bg();
    v.window_fill = surface_color();
    v.extreme_bg_color = bg();
    v.faint_bg_color = soft();
    v.override_text_color = Some(text_color());
    v.selection.bg_fill = soft();
    v.selection.stroke = Stroke::new(1.0_f32, accent());
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.rounding = Rounding::same(17.0);
        w.weak_bg_fill = soft();
        w.bg_fill = soft();
        w.bg_stroke = Stroke::new(1.0_f32, border());
        w.expansion = 0.0;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, muted());
    // Pressed: a touch darker, so clicking any of these buttons gives visible feedback.
    v.widgets.active.weak_bg_fill = soft().gamma_multiply(0.8);
    v.widgets.active.bg_fill = soft().gamma_multiply(0.8);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, muted());
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border());
    ctx.set_theme(theme);
    ctx.set_visuals(v);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if light { egui::SystemTheme::Light } else { egui::SystemTheme::Dark }));
}

fn surface() -> egui::Frame {
    egui::Frame::none().fill(surface_color()).rounding(16.0).inner_margin(egui::Margin::symmetric(20.0, 16.0))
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

/// A solid accent button: rounded, sized to its text, and a little darker
/// while hovered or pressed so clicking it gives clear feedback.
fn solid_button(ui: &mut egui::Ui, text: &str, font: FontId, min: egui::Vec2, pad: f32) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, on_accent());
    let size = egui::vec2((galley.size().x + pad).max(min.x), galley.size().y.max(min.y));
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, text));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let shade = if resp.is_pointer_button_down_on() { 0.8 } else if resp.hovered() || resp.has_focus() { 0.9 } else { 1.0 };
    ui.painter().rect_filled(rect, size.y / 2.0, accent().gamma_multiply(shade));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, on_accent());
    resp
}

/// Large accent button, for a dashboard's main action.
pub fn primary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    solid_button(ui, text, bold(15.0), egui::vec2(170.0, 46.0), 40.0)
}

/// Accent button sized to its text, for the main action of a card.
pub fn accented(ui: &mut egui::Ui, text: &str) -> egui::Response {
    solid_button(ui, text, bold(14.5), egui::vec2(0.0, 36.0), 28.0)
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
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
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

/// Large selectable block: icon, title and short note.
pub fn tile(ui: &mut egui::Ui, icon: Icon, title: &str, note: &str, selected: bool) -> egui::Response {
    let width = ui.available_width();
    let text_width = (width - 70.0).max(40.0);
    let title_text = ui.painter().layout(title.to_owned(), bold(15.5), text_color(), text_width);
    let note_text = ui.painter().layout(note.to_owned(), FontId::proportional(13.0), muted(), text_width);
    let height = (title_text.size().y + note_text.size().y + 30.0).max(68.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, enabled, selected, format!("{title}. {note}")));
    let hot = resp.hovered() || resp.has_focus();
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let p = ui.painter();
    let fill = if selected { panel_color() } else if hot { soft() } else { surface_color() };
    p.rect_filled(rect, 16.0, fill);
    if selected || hot {
        p.rect_stroke(rect.shrink(1.0), 15.0, Stroke::new(2.0_f32, if selected { accent() } else { border() }));
    }
    icon.paint(p, egui::pos2(rect.left() + 30.0, rect.center().y), if selected { accent() } else { muted() });
    let top = rect.center().y - (title_text.size().y + note_text.size().y + 2.0) / 2.0;
    let below = top + title_text.size().y + 2.0;
    p.galley(egui::pos2(rect.left() + 56.0, top), title_text, text_color());
    p.galley(egui::pos2(rect.left() + 56.0, below), note_text, muted());
    resp
}

/// Dashboard summary: caption and value.
pub fn summary(ui: &mut egui::Ui, caption: &str, value: &str) -> egui::Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, SUMMARY_HEIGHT), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{caption}: {value}")));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let p = ui.painter();
    p.rect_filled(rect, 16.0, if resp.hovered() || resp.has_focus() { soft() } else { surface_color() });
    let wrap = (width - 36.0).max(40.0);
    let head = p.layout(caption.to_owned(), FontId::proportional(13.0), muted(), wrap);
    // Long key names wrap instead of being cut off.
    let body = p.layout(value.to_owned(), bold(17.0), text_color(), wrap);
    let top = rect.center().y - (head.size().y + body.size().y + 8.0) / 2.0;
    let below = top + head.size().y + 8.0;
    let clip = p.with_clip_rect(rect.shrink(6.0));
    clip.galley(egui::pos2(rect.left() + 20.0, top), head, muted());
    clip.galley(egui::pos2(rect.left() + 20.0, below), body, text_color());
    resp
}

pub const SUMMARY_HEIGHT: f32 = 112.0;

/// Diameter of the status emblem at full size.
pub const EMBLEM_SIZE: f32 = 284.0;

/// Double ring with a shield: check when safe, cross when exposed, else "!".
pub fn emblem(p: &egui::Painter, c: Pos2, k: f32) {
    let color = accent();
    p.circle_stroke(c, 141.0 * k, Stroke::new(2.0 * k, color.gamma_multiply(0.35)));
    p.circle_filled(c, 122.0 * k, panel_color());
    p.circle_stroke(c, 101.0 * k, Stroke::new(8.0 * k, color));
    // Shield and mark on a 100 x 112 grid.
    let at = |x: f32, y: f32| c + vec2(x - 50.0, y - 56.0) * (0.94 * k);
    let s = Stroke::new(5.6 * k, color);
    let line = |points: &[(f32, f32)]| {
        p.add(egui::Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), s));
    };
    let curve = |a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)| {
        (1..=16).map(move |i| {
            let t = i as f32 / 16.0;
            let u = 1.0 - t;
            let mix = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
            (mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1))
        })
    };
    let mut shield = vec![(50.0, 4.0), (94.0, 20.0), (94.0, 54.0)];
    shield.extend(curve((94.0, 54.0), (94.0, 82.0), (75.0, 99.0), (50.0, 108.0)));
    shield.extend(curve((50.0, 108.0), (25.0, 99.0), (6.0, 82.0), (6.0, 54.0)));
    shield.push((6.0, 20.0));
    p.add(egui::Shape::closed_line(shield.iter().map(|&(x, y)| at(x, y)).collect(), s));
    match mood() {
        Mood::Safe => line(&[(33.0, 56.0), (45.0, 68.0), (68.0, 43.0)]),
        Mood::Exposed => {
            line(&[(36.0, 42.0), (64.0, 70.0)]);
            line(&[(64.0, 42.0), (36.0, 70.0)]);
        }
        Mood::Pending => {
            line(&[(50.0, 34.0), (50.0, 66.0)]);
            p.circle_filled(at(50.0, 80.0), 3.6 * k, color);
        }
    }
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
    Moon,
    Snow,
    Power,
    Restart,
    Terminal,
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
            Icon::Lock => {
                boxed(-7.0, -1.0, 14.0, 10.0);
                arc(0.0, -4.0, 4.5, 180.0, 360.0);
                line(&[(-4.5, -4.0), (-4.5, -1.0)]);
                line(&[(4.5, -4.0), (4.5, -1.0)]);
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
        }
    }
}
