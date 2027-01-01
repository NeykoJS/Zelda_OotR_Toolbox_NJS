//! « Forêt vivante » (maquette finale H, validée le 21/12/2026): night-forest palette, Triforce gold,
//! Fraunces titles, Manrope text, opaque panels (no blur in egui), animations via ctx.animate_*.
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Response, RichText, Sense, Stroke, Ui, Vec2};

pub const fn hex(v: u32) -> Color32 { Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }

pub const BG: Color32 = hex(0x0A1410);
pub const GOLD: Color32 = hex(0xF2C14E);
pub const GOLD_LIGHT: Color32 = hex(0xFFF4C9);
pub const GOLD_INK: Color32 = hex(0x1E1704);
pub const GREEN: Color32 = hex(0x7BD88F);
pub const TEXT: Color32 = hex(0xEEF3E8);
pub const MUTED: Color32 = hex(0xA7BAAB);
pub const LINE: Color32 = hex(0x24402F);
pub const EDGE: Color32 = hex(0x2E4D3B);
pub const SURFACE: Color32 = hex(0x12221B);
pub const ROW: Color32 = Color32::from_rgba_premultiplied(16, 29, 21, 200);
pub const FIELD: Color32 = hex(0x0D1914);
pub const LAND: Color32 = hex(0x13261D);
pub const DONE: Color32 = hex(0x6D8574);
pub const LOCKED: Color32 = hex(0x2D4236);
pub const NIGHT: Color32 = hex(0x9DB8F0);
pub const RED: Color32 = hex(0xE58A6F);
pub const AMBER: Color32 = hex(0xE8B04B);

pub fn alpha(c: Color32, a: f32) -> Color32 { Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8) }

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let add = |f: &mut egui::FontDefinitions, name: &str, data: &'static [u8]| {
        f.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_static(data)));
    };
    add(&mut fonts, "manrope", include_bytes!("../../assets/fonts/Manrope-Regular.ttf"));
    add(&mut fonts, "manrope_semi", include_bytes!("../../assets/fonts/Manrope-SemiBold.ttf"));
    add(&mut fonts, "manrope_extra", include_bytes!("../../assets/fonts/Manrope-Bold.ttf"));
    // Fraunces is drawn for its size (optical size axis): one cut per use, as the browser does.
    add(&mut fonts, "fraunces", include_bytes!("../../assets/fonts/Fraunces-Small.ttf"));
    add(&mut fonts, "fraunces_head", include_bytes!("../../assets/fonts/Fraunces-Head.ttf"));
    add(&mut fonts, "fraunces_hero", include_bytes!("../../assets/fonts/Fraunces-Hero.ttf"));
    add(&mut fonts, "fraunces_map", include_bytes!("../../assets/fonts/Fraunces-Map.ttf"));
    add(&mut fonts, "dejavu", include_bytes!("../../assets/fonts/DejaVuSans.ttf"));
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let symbol = std::fs::read(format!("{windir}\\Fonts\\seguisym.ttf")).ok();
    if let Some(d) = symbol { fonts.font_data.insert("symbol".into(), std::sync::Arc::new(egui::FontData::from_owned(d))); }
    let fallback = |first: &str, has_symbol: bool| -> Vec<String> {
        let mut v = vec![first.to_string(), "dejavu".into()];
        if has_symbol { v.push("symbol".into()); }
        v
    };
    let hs = fonts.font_data.contains_key("symbol");
    fonts.families.insert(FontFamily::Proportional, fallback("manrope", hs));
    fonts.families.insert(FontFamily::Name("semi".into()), fallback("manrope_semi", hs));
    fonts.families.insert(FontFamily::Name("extra".into()), fallback("manrope_extra", hs));
    fonts.families.insert(FontFamily::Name("title".into()), fallback("fraunces", hs));
    fonts.families.insert(FontFamily::Name("title_head".into()), fallback("fraunces_head", hs));
    fonts.families.insert(FontFamily::Name("title_hero".into()), fallback("fraunces_hero", hs));
    fonts.families.insert(FontFamily::Name("title_map".into()), fallback("fraunces_map", hs));
    ctx.set_fonts(fonts);
}

pub fn text(size: f32) -> FontId { FontId::proportional(size) }
pub fn semi(size: f32) -> FontId { FontId::new(size, FontFamily::Name("semi".into())) }
pub fn extra(size: f32) -> FontId { FontId::new(size, FontFamily::Name("extra".into())) }
pub fn title(size: f32) -> FontId {
    let family = if size >= 54.0 { "title_hero" } else if size >= 30.0 { "title_head" } else { "title" };
    FontId::new(size, FontFamily::Name(family.into()))
}
pub fn title_map(size: f32) -> FontId { FontId::new(size, FontFamily::Name("title_map".into())) }

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(22);
    v.extreme_bg_color = FIELD;
    v.faint_bg_color = SURFACE;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = GOLD;
    v.selection.bg_fill = alpha(GOLD, 0.35);
    v.selection.stroke = Stroke::new(1.0, GOLD);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(14);
        w.fg_stroke = Stroke::new(1.0, TEXT);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.inactive.bg_fill = SURFACE;
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.hovered.bg_fill = hex(0x1A3027);
    v.widgets.hovered.weak_bg_fill = hex(0x1A3027);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, EDGE);
    v.widgets.active.bg_fill = hex(0x22402F);
    v.widgets.active.weak_bg_fill = hex(0x22402F);
    v.text_edit_bg_color = Some(FIELD);
    v.text_alpha_from_coverage = egui::epaint::AlphaFromCoverage::Gamma(0.75);
    v.popup_shadow = egui::Shadow { offset: [0, 12], blur: 30, spread: 0, color: Color32::from_black_alpha(100) };
    v.window_shadow = egui::Shadow { offset: [0, 16], blur: 40, spread: 0, color: Color32::from_black_alpha(110) };
    v.menu_corner_radius = CornerRadius::same(16);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.interact_size.y = 30.0;
        // A thin bar laid over the content, seen only while the pointer is in the list.
        s.spacing.scroll = egui::style::ScrollStyle {
            floating: true, bar_width: 6.0, floating_width: 4.0, floating_allocated_width: 0.0, foreground_color: false,
            dormant_background_opacity: 0.0, active_background_opacity: 0.0, interact_background_opacity: 0.0,
            dormant_handle_opacity: 0.0, active_handle_opacity: 0.45, interact_handle_opacity: 0.8,
            bar_inner_margin: 2.0, bar_outer_margin: 2.0, handle_min_length: 28.0, ..egui::style::ScrollStyle::floating()
        };
        s.text_styles.insert(egui::TextStyle::Body, text(14.0));
        s.text_styles.insert(egui::TextStyle::Button, semi(13.0));
        s.text_styles.insert(egui::TextStyle::Small, text(12.0));
        s.text_styles.insert(egui::TextStyle::Heading, title(22.0));
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    });
}

// ------------------------------------------------------------------ drawing
pub fn triforce(painter: &egui::Painter, center: Pos2, size: f32, fill: Color32, stroke: Option<Stroke>) {
    let h = size * 0.893;
    let top = center + Vec2::new(0.0, -h / 2.0);
    let l = center + Vec2::new(-size / 2.0, h / 2.0);
    let r = center + Vec2::new(size / 2.0, h / 2.0);
    let ml = top.lerp(l, 0.5);
    let mr = top.lerp(r, 0.5);
    let mb = l.lerp(r, 0.5);
    for tri in [[top, mr, ml], [ml, mb, l], [mr, r, mb]] {
        painter.add(egui::Shape::convex_polygon(tri.to_vec(), fill, stroke.unwrap_or(Stroke::NONE)));
    }
}

/// Fireflies drifting over the background, repainting at a calm pace.
pub fn fireflies(ui: &Ui, rect: Rect) {
    // (left, top, size, period, phase) of the maquette's 16 fireflies, on a 1280×800 window.
    const F: [(f32, f32, f32, f32, f32); 16] = [
        (503., 400., 3., 5.5, 2.4), (204., 158., 4., 5.1, 3.3), (140., 317., 3., 7.6, 2.2), (237., 358., 5., 6.1, 5.6),
        (553., 368., 5., 6.0, 1.9), (782., 178., 4., 9.2, 2.0), (1056., 344., 3., 5.9, 2.8), (1141., 397., 5., 5.0, 1.8),
        (658., 610., 4., 6.0, 2.5), (902., 552., 3., 5.8, 1.8), (186., 137., 5., 7.3, 6.0), (1114., 753., 5., 7.4, 2.1),
        (420., 158., 5., 7.1, 1.2), (923., 372., 5., 5.9, 2.6), (676., 739., 3., 7.8, 5.4), (146., 324., 3., 6.4, 3.5)];
    let t = ui.input(|i| i.time) as f32;
    let p = ui.painter_at(rect);
    let k = Vec2::new(rect.width() / 1280.0, rect.height() / 800.0);
    let c = hex(0xF7E08A);
    for (x, y, d, period, phase) in F {
        let e = 0.5 - 0.5 * ((t + phase) / period * std::f32::consts::TAU).cos();
        let at = rect.min + Vec2::new(x * k.x + d / 2.0 + 18.0 * e, y * k.y + d / 2.0 - 26.0 * e);
        let a = 0.25 + 0.75 * e;
        halo(&p, at, d / 2.0 + 13.0, alpha(c, a * 0.32));
        p.circle_filled(at, d / 2.0, alpha(c, a));
    }
    animate(ui.ctx(), 50);
}

/// Next picture of an ornament. Slower while another window (the game) is in front, and almost
/// still while the Toolbox is minimized.
pub fn animate(ctx: &egui::Context, every: u64) {
    let (minimized, focused) = ctx.input(|i| (i.viewport().minimized == Some(true), i.viewport().focused != Some(false)));
    let ms = if minimized { 1000 } else if focused { every } else { every.max(100) };
    ctx.request_repaint_after(std::time::Duration::from_millis(ms));
}

/// Soft round light: full colour in the middle, fading to nothing at `r`.
pub fn halo(painter: &egui::Painter, c: Pos2, r: f32, color: Color32) {
    const N: u32 = 24;
    let mut m = egui::Mesh::default();
    m.colored_vertex(c, color);
    for (f, a) in [(0.35f32, 0.55f32), (0.65, 0.18), (1.0, 0.0)] {
        for i in 0..N {
            let (sin, cos) = (i as f32 / N as f32 * std::f32::consts::TAU).sin_cos();
            m.colored_vertex(c + Vec2::new(cos, sin) * r * f, color.gamma_multiply(a));
        }
    }
    for i in 0..N {
        let j = (i + 1) % N;
        m.add_triangle(0, 1 + i, 1 + j);
        for ring in 0..2 {
            let (a, b) = (1 + ring * N, 1 + (ring + 1) * N);
            m.add_triangle(a + i, b + i, b + j);
            m.add_triangle(a + i, b + j, a + j);
        }
    }
    painter.add(egui::Shape::mesh(m));
}

pub fn glow_dot(painter: &egui::Painter, c: Pos2, r: f32, color: Color32) {
    halo(painter, c, r + 7.0, alpha(color, 0.55));
    painter.circle_filled(c, r, color);
}

// ------------------------------------------------------------------ containers
pub fn shadow() -> egui::Shadow { egui::Shadow { offset: [0, 16], blur: 40, spread: 0, color: Color32::from_black_alpha(89) } }
pub fn panel() -> egui::Frame {
    egui::Frame::new().fill(alpha(SURFACE, 0.9)).stroke(Stroke::new(1.0, LINE)).corner_radius(24).inner_margin(24).shadow(shadow())
}
/// Tinted row of a card (rgba(36,64,47,.4) in the maquette).
pub fn tinted(radius: u8, x: i8, y: i8) -> egui::Frame { egui::Frame::new().fill(alpha(LINE, 0.4)).corner_radius(radius).inner_margin(egui::Margin::symmetric(x, y)) }
/// A line of text, wrapped at the width left.
pub fn line(ui: &mut Ui, s: impl Into<String>, font: FontId, color: Color32) -> Response { ui.add(egui::Label::new(RichText::new(s).font(font).color(color)).wrap()) }
/// Same, cut with « … » when it is too long.
pub fn cut(ui: &mut Ui, s: impl Into<String>, font: FontId, color: Color32) -> Response { ui.add(egui::Label::new(RichText::new(s).font(font).color(color)).truncate()) }
/// The page's own rectangle: 72 px on each side, 104 on top, 32 below (what is left of it).
pub fn page_rect(ui: &Ui) -> Rect {
    let c = ui.ctx().content_rect();
    Rect::from_min_max(ui.max_rect().min.max(Pos2::new(c.left() + 72.0, c.top() + 104.0)), Pos2::new(c.right() - 72.0, c.bottom() - 32.0))
}
/// Height left under the cursor before the bottom margin of the page.
pub fn rest(ui: &Ui) -> f32 { ui.ctx().content_rect().bottom() - 32.0 - ui.cursor().top() }
pub fn soft(fill: Color32, line: Color32) -> egui::Frame {
    egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, line)).corner_radius(14).inner_margin(egui::Margin::symmetric(12, 8))
}
pub fn row_frame() -> egui::Frame { egui::Frame::new().fill(hex(0x172B21)).corner_radius(14).inner_margin(egui::Margin::symmetric(14, 7)) }

pub fn h1(ui: &mut Ui, s: &str, size: f32) { ui.label(RichText::new(s).font(title(size)).color(TEXT)); }
pub fn h2(ui: &mut Ui, s: &str) { ui.label(RichText::new(s).font(title(22.0)).color(TEXT)); }
pub fn kicker(ui: &mut Ui, s: &str) { ui.label(RichText::new(s).font(semi(14.0)).color(GREEN)); }
pub fn muted(ui: &mut Ui, s: &str) { ui.add(egui::Label::new(RichText::new(s).font(text(13.0)).color(MUTED)).wrap()); }
pub fn body(ui: &mut Ui, s: &str) { ui.add(egui::Label::new(RichText::new(s).font(text(14.0)).color(TEXT)).wrap()); }
pub fn small(ui: &mut Ui, s: &str) { ui.add(egui::Label::new(RichText::new(s).font(text(12.0)).color(MUTED)).wrap()); }

/// Page head: green kicker, Fraunces title, optional muted line.
pub fn head(ui: &mut Ui, kick: &str, t: &str, sub: &str) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        kicker(ui, kick);
        ui.add_space(6.0);
        ui.label(RichText::new(t).font(title(40.0)).color(TEXT).extra_letter_spacing(-0.8));
        if !sub.is_empty() { ui.add_space(6.0); line(ui, sub, text(15.0), MUTED); }
    });
}

/// Page head with its controls at the right, resting on the last line of the head.
pub fn head_with(ui: &mut Ui, kick: &str, t: &str, sub: &str, right: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    let r = ui.scope(|ui| { ui.set_width(w); head(ui, kick, t, sub); }).response.rect;
    let area = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 50.0), Pos2::new(r.left() + w, r.bottom()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::right_to_left(egui::Align::Max)), right);
    ui.advance_cursor_after_rect(r);
}

// ------------------------------------------------------------------ controls
#[derive(Clone, Copy, PartialEq)]
pub enum Btn { Gold, Ghost, Panel, Quiet, Danger }

/// Rounded pill button.
pub fn pill(ui: &mut Ui, kind: Btn, label: &str, enabled: bool) -> Response { pill_sized(ui, kind, label, enabled, 36.0, 13.0) }

pub fn pill_sized(ui: &mut Ui, kind: Btn, label: &str, enabled: bool, height: f32, size: f32) -> Response {
    let pad = if height >= 58.0 { 27.0 } else if height >= 46.0 { if kind == Btn::Gold { 22.0 } else { 21.0 } } else if height >= 36.0 { 17.0 } else if height >= 32.0 { 14.0 } else { 11.0 };
    pill_pad(ui, kind, label, enabled, height, size, pad)
}

/// Pill with its side padding; a label too long for the place left is cut with « … ».
pub fn pill_pad(ui: &mut Ui, kind: Btn, label: &str, enabled: bool, height: f32, size: f32, pad: f32) -> Response {
    let font = if kind == Btn::Gold || height < 36.0 { extra(size) } else { semi(size) };
    let w = ui.painter().layout_no_wrap(label.to_string(), font.clone(), TEXT).size().x + pad * 2.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w.ceil(), height), if enabled { Sense::click() } else { Sense::hover() });
    pill_paint(ui, rect, &resp, kind, label, enabled, font);
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Tinted pill (« Active » on the chosen game).
pub fn soft_pill(ui: &mut Ui, label: &str, color: Color32) -> Response {
    let g = ui.painter().layout_no_wrap(label.to_string(), extra(13.0), color);
    let (r, resp) = ui.allocate_exact_size(Vec2::new((g.size().x + 28.0).ceil(), 32.0), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.15);
    ui.painter().rect_filled(r, 16.0, alpha(color, 0.15 + 0.1 * t));
    ui.painter().galley(r.center() - g.size() / 2.0, g, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Round « ⋯ » button, its three dots drawn.
pub fn more_button(ui: &mut Ui) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.15);
    ui.painter().circle(r.center(), 15.5, alpha(hex(0x1C3429), t), Stroke::new(1.0, LINE.lerp_to_gamma(hex(0x4A6B57), t)));
    for dx in [-4.5, 0.0, 4.5] { ui.painter().circle_filled(r.center() + Vec2::new(dx, 0.0), 1.2, MUTED.lerp_to_gamma(TEXT, t)); }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn pill_paint(ui: &Ui, rect: Rect, resp: &Response, kind: Btn, label: &str, enabled: bool, font: FontId) {
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && enabled, 0.15);
    let down = resp.is_pointer_button_down_on() && enabled;
    let (fill, fg, line) = match kind {
        Btn::Gold => (GOLD.lerp_to_gamma(hex(0xF8DA8F), t), GOLD_INK, Color32::TRANSPARENT),
        Btn::Ghost => (hex(0x0C1711).lerp_to_gamma(hex(0x1C3429), t), TEXT, LINE.lerp_to_gamma(hex(0x4A6B57), t)),
        Btn::Panel => (hex(0x11211A).lerp_to_gamma(hex(0x1C3429), t), TEXT, LINE.lerp_to_gamma(hex(0x4A6B57), t)),
        Btn::Quiet => (alpha(SURFACE, 0.0).lerp_to_gamma(hex(0x1C3429), t), MUTED.lerp_to_gamma(TEXT, t), Color32::TRANSPARENT),
        Btn::Danger => (alpha(RED, 0.10 + 0.12 * t), RED, alpha(RED, 0.5)),
    };
    let fill = if down { fill.lerp_to_gamma(BG, 0.15) } else { fill };
    let (fill, fg, line) = if enabled { (fill, fg, line) } else if kind == Btn::Gold { (LOCKED, DONE, Color32::TRANSPARENT) } else { (alpha(fill, 0.5), alpha(MUTED, 0.6), LINE) };
    ui.painter().rect(rect, rect.height() / 2.0, fill, Stroke::new(1.0, line), egui::StrokeKind::Inside);
    if resp.has_focus() { ui.painter().rect_stroke(rect.expand(2.0), rect.height() / 2.0 + 2.0, Stroke::new(1.5, GOLD_LIGHT), egui::StrokeKind::Outside); }
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
}

/// « Lancer le jeu »: 58 px high, a halo spreading from it and a light passing over it.
pub fn hero_button(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let w = (ui.painter().layout_no_wrap(label.to_string(), extra(18.0), TEXT).size().x + 68.0).ceil();
    cta(ui, label, enabled, Vec2::new(w, 58.0), 18.0, true)
}

/// The gold call to action of a card, as wide as it (52 px high).
pub fn wide_button(ui: &mut Ui, label: &str, enabled: bool) -> Response { wide_button_h(ui, label, enabled, 52.0) }
/// The same, lower when its card is full.
pub fn wide_button_h(ui: &mut Ui, label: &str, enabled: bool, h: f32) -> Response { let w = ui.available_width(); cta(ui, label, enabled, Vec2::new(w, h), 16.0, false) }

fn cta(ui: &mut Ui, label: &str, enabled: bool, size: Vec2, font: f32, shine: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let r = rect.height() / 2.0;
    if enabled {
        let t = ui.input(|i| i.time) as f32;
        let clip = ui.clip_rect().expand(16.0);
        let p = ui.painter().with_clip_rect(clip);
        p.add(egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: alpha(GOLD, 0.22) }.as_shape(rect, r));
        let k = ((t % 2.4) / 2.4 / 0.6).min(1.0);
        let e = k * k * (3.0 - 2.0 * k);
        if e < 1.0 { p.rect_filled(rect.expand(14.0 * e), r + 14.0 * e, alpha(GOLD, 0.45 * (1.0 - e))); }
    }
    pill_paint(ui, rect, &resp, Btn::Gold, "", enabled, extra(font));
    if enabled && shine {
        // A slanted band of light, cut to the pill's own outline line by line.
        let k = ((ui.input(|i| i.time) as f32 % 3.0) / 3.0 / 0.6).min(1.0);
        let e = k * k * (3.0 - 2.0 * k);
        let x0 = rect.left() - 120.0 + 440.0 * e;
        let mut m = egui::Mesh::default();
        let n = rect.height() as u32;
        let c = Color32::from_rgba_unmultiplied(255, 255, 255, 89);
        for i in 0..=n {
            let y = i as f32 / n as f32 * rect.height();
            let dy = (y - r).abs().min(r);
            let inset = r - (r * r - dy * dy).sqrt();
            let slant = (rect.height() / 2.0 - y) * 0.364;
            let (lo, hi) = (rect.left() + inset, rect.right() - inset);
            m.colored_vertex(Pos2::new((x0 + slant).clamp(lo, hi), rect.top() + y), c);
            m.colored_vertex(Pos2::new((x0 + 60.0 + slant).clamp(lo, hi), rect.top() + y), c);
            if i > 0 { let b = i * 2; m.add_triangle(b - 2, b - 1, b); m.add_triangle(b - 1, b, b + 1); }
        }
        if e < 1.0 { ui.painter().add(egui::Shape::mesh(m)); }
    }
    let fg = if enabled { GOLD_INK } else { DONE };
    let g = ui.painter().layout_no_wrap(label.to_string(), extra(font), fg);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, fg);
    if enabled { animate(ui.ctx(), 33); }
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Small rounded tag.
pub fn chip(ui: &mut Ui, s: &str, color: Color32) {
    let g = ui.painter().layout_no_wrap(s.to_string(), extra(12.0), color);
    let (r, _) = ui.allocate_exact_size(g.size() + Vec2::new(20.0, 8.0), Sense::hover());
    ui.painter().rect_filled(r, 10.0, Color32::from_black_alpha(77));
    ui.painter().galley(r.center() - g.size() / 2.0, g, color);
}

/// Outlined mini tag (☾ Nuit, Enfant…).
pub fn tag(ui: &mut Ui, s: &str, color: Color32) {
    let g = ui.painter().layout_no_wrap(s.to_string(), extra(10.0), alpha(color, 0.9));
    let (r, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 14.0, 16.0), Sense::hover());
    ui.painter().rect_stroke(r, 8.0, Stroke::new(1.0, alpha(color, 0.9)), egui::StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, color);
}

/// A settings row with its switch; returns true when flipped.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str, sub: &str) -> bool { toggle_row(ui, on, label, sub, true) }

/// Row of a settings card: a line above, the label at left, the switch at right.
pub fn toggle_row(ui: &mut Ui, on: &mut bool, label: &str, sub: &str, enabled: bool) -> bool {
    let w = ui.available_width();
    let x = ui.max_rect().left();
    ui.painter().hline(x..=x + w, ui.cursor().top() + 0.5, Stroke::new(1.0, LINE));
    let mut flipped = false;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(9.0);
        let top = ui.cursor().top();
        let r = ui.allocate_ui_with_layout(Vec2::new(w - 62.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(w - 62.0);
            line(ui, label, semi(15.0), TEXT);
            if !sub.is_empty() { ui.add_space(2.0); line(ui, sub, text(13.0), MUTED); }
        }).response.rect;
        let sw = Rect::from_min_size(Pos2::new(x + w - 48.0, (top + r.bottom()) / 2.0 - 14.0), Vec2::new(48.0, 28.0));
        // The whole row takes the click, not only its switch.
        let row = Rect::from_min_max(Pos2::new(x, top - 8.0), Pos2::new(x + w, r.bottom() + 8.0));
        flipped = switch_in(ui, row, sw, on, label, enabled);
        ui.add_space(8.0);
    });
    flipped
}

/// The 48×28 switch at a given place; returns true when flipped.
pub fn switch_at(ui: &mut Ui, rect: Rect, on: &mut bool, id: &str, enabled: bool) -> bool { switch_in(ui, rect, rect, on, id, enabled) }

/// A switch drawn at `rect` and flipped by a click anywhere in `around`.
fn switch_in(ui: &mut Ui, around: Rect, rect: Rect, on: &mut bool, id: &str, enabled: bool) -> bool {
    let resp = ui.interact(around, ui.id().with(("switch", id)), if enabled { Sense::click() } else { Sense::hover() });
    let hit = resp.clicked();
    if hit { *on = !*on; }
    super::clicks::name(ui, &resp, id);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *on, id));
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.25);
    let dim = if enabled { 1.0 } else { 0.45 };
    ui.painter().rect_filled(rect, 14.0, alpha(hex(0x2D4236).lerp_to_gamma(GREEN, t), dim));
    ui.painter().circle_filled(Pos2::new(rect.left() + 14.0 + 20.0 * t, rect.center().y), 11.0, Color32::WHITE.gamma_multiply(if enabled || *on { 1.0 } else { 0.5 }));
    if resp.has_focus() { ui.painter().rect_stroke(rect.expand(2.0), 16.0, Stroke::new(1.5, GOLD_LIGHT), egui::StrokeKind::Outside); }
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand); }
    hit
}

/// Segmented control (Checks / Inventaire / Clés…); returns the new index.
pub fn segmented(ui: &mut Ui, items: &[&str], selected: usize, height: f32) -> usize {
    let mut out = selected;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height + 8.0), Sense::hover());
    ui.painter().rect(rect, 14.0, alpha(BG, 0.6), Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
    let inner = rect.shrink(4.0);
    let w = (inner.width() - 4.0 * (items.len() as f32 - 1.0)) / items.len() as f32;
    for (i, it) in items.iter().enumerate() {
        let r = Rect::from_min_size(inner.min + Vec2::new(i as f32 * (w + 4.0), 0.0), Vec2::new(w, height));
        let resp = ui.interact(r, ui.id().with(("seg", i, *it)), Sense::click());
        let on = i == selected;
        if on { ui.painter().rect_filled(r, 11.0, GOLD); } else if resp.hovered() { ui.painter().rect_filled(r, 11.0, alpha(GOLD, 0.08)); }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *it, extra(12.0), if on { GOLD_INK } else { MUTED });
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { out = i; }
    }
    out
}

/// Single-line field in the style of the mockup.
pub fn field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response { field_sized(ui, value, hint, Vec2::new(width, 46.0), 14.0, 14.0, false) }

/// Field with its size, corner radius and text size.
pub fn field_sized(ui: &mut Ui, value: &mut String, hint: &str, size: Vec2, radius: f32, font: f32, password: bool) -> Response {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let pad = if size.y >= 46.0 && radius > 20.0 { 19.0 } else { 15.0 };
    let bg = ui.painter().add(egui::Shape::Noop);
    let row = ui.fonts_mut(|f| f.row_height(&text(font)));
    let inner = Rect::from_center_size(rect.center(), Vec2::new(rect.width() - 2.0 * pad, row));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    let resp = child.add(egui::TextEdit::singleline(value).hint_text(RichText::new(hint).color(hex(0x7C8780))).password(password)
        .desired_width(inner.width()).margin(egui::Margin::ZERO).frame(false).vertical_align(egui::Align::Center).font(text(font)));
    let on = resp.has_focus();
    ui.painter().set(bg, egui::epaint::RectShape::new(rect, radius, alpha(BG, 0.7), Stroke::new(if on { 1.5 } else { 1.0 }, if on { GOLD } else { LINE }), egui::StrokeKind::Inside));
    // The whole field takes the click, not only its line of text.
    if ui.interact(rect, resp.id.with("around"), Sense::click()).clicked() && !on { resp.request_focus(); }
    resp
}

/// Progress bar (8 px, gold on line).
pub fn progress(ui: &mut Ui, frac: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 8.0), Sense::hover());
    ui.painter().rect_filled(rect, 4.0, LINE);
    let f = ui.ctx().animate_value_with_time(egui::Id::new(("progress", rect.min.x as i32, rect.min.y as i32)), frac.clamp(0.0, 1.0), 0.8);
    let mut r = rect;
    r.set_width(rect.width() * f);
    if f > 0.0 { ui.painter().rect_filled(r, 4.0, GOLD); }
}

/// State dot of a check: available (glowing green), done (ring), locked (dim), manual (✓).
pub fn state_dot(painter: &egui::Painter, c: Pos2, state: &str, manual: bool) {
    if manual { return check(painter, c, 11.0, 2.0, DONE); }
    match state {
        "done" => { painter.circle_stroke(c, 5.0, Stroke::new(2.0, DONE)); }
        "available" => glow_dot(painter, c, 5.5, GREEN),
        "partial" => glow_dot(painter, c, 5.0, AMBER),
        "blocked" => { painter.circle_filled(c, 5.5, LOCKED); }
        _ => { painter.circle_filled(c, 5.0, hex(0x3A5446)); }
    }
}

/// The name of a small picture, shown as soon as the mouse is over it. egui's own tooltips wait for
/// a perfectly still mouse and stay hidden while a press is not seen released.
pub fn hover_name(ui: &Ui, rect: Rect, name: &str) {
    if !ui.rect_contains_pointer(rect) { return; }
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("hover-name")));
    let g = p.layout(name.to_string(), semi(13.0), TEXT, 300.0);
    let room = ui.ctx().content_rect().shrink(6.0);
    let size = g.size() + Vec2::new(20.0, 12.0);
    let mut tip = Rect::from_min_size(Pos2::new(rect.center().x - size.x / 2.0, rect.top() - size.y - 6.0), size);
    if tip.top() < room.top() { tip = tip.translate(Vec2::new(0.0, rect.bottom() + 6.0 - tip.top())); }
    tip = tip.translate(Vec2::new((room.left() - tip.left()).max(0.0) - (tip.right() - room.right()).max(0.0), 0.0));
    p.rect(tip, 9.0, alpha(BG, 0.97), Stroke::new(1.0, alpha(GOLD, 0.55)), egui::StrokeKind::Inside);
    p.galley(tip.min + Vec2::new(10.0, 6.0), g, TEXT);
}

/// Drawn tick (24×24 icon scaled to `w`).
pub fn check(p: &egui::Painter, c: Pos2, w: f32, stroke: f32, color: Color32) {
    let k = w / 24.0;
    let q = |x: f32, y: f32| c + Vec2::new(x - 12.0, y - 12.0) * k;
    let s = Stroke::new(stroke, color);
    p.add(egui::Shape::line(vec![q(5.0, 12.0), q(10.0, 17.0), q(19.0, 7.0)], s));
    for e in [q(5.0, 12.0), q(19.0, 7.0)] { p.circle_filled(e, stroke / 2.0, color); }
}

/// Rounded dashed frame, regular all around the corners.
pub fn dashed_rect(p: &egui::Painter, r: Rect, radius: f32, fill: Color32, stroke: Stroke, dash: f32) {
    p.rect_filled(r, radius, fill);
    let r = r.shrink(stroke.width / 2.0);
    let k = radius - stroke.width / 2.0;
    let mut pts = vec![];
    for (c, a0) in [(Pos2::new(r.right() - k, r.top() + k), -90.0f32), (Pos2::new(r.right() - k, r.bottom() - k), 0.0), (Pos2::new(r.left() + k, r.bottom() - k), 90.0), (Pos2::new(r.left() + k, r.top() + k), 180.0)] {
        for i in 0..=12 { let a = (a0 + i as f32 * 7.5).to_radians(); pts.push(c + Vec2::new(a.cos(), a.sin()) * k); }
    }
    pts.push(pts[0]);
    let total: f32 = pts.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    let n = (total / (dash * 2.0)).round().max(1.0);
    let step = total / n;
    p.extend(egui::Shape::dashed_line(&pts, stroke, step / 2.0, step / 2.0));
}

/// Seconds between two showings of a card that comes back (home and tracker).
const CARD_EVERY: f64 = 120.0;

/// A card that comes back: the news it tells (rank and text), and when it was last shown.
#[derive(Default)]
pub struct LoopCard(Option<(Option<(usize, String)>, f64)>);

impl LoopCard {
    /// (opacity, vertical offset) now: shown at once for new news, then every two minutes.
    pub fn at(&mut self, now: f64, news: Option<(usize, String)>) -> (f32, f32) {
        card_once(match &self.0 {
            Some((seen, at)) if *seen == news && (0.0..CARD_EVERY).contains(&(now - at)) => (now - at) as f32,
            _ => { self.0 = Some((news, now)); 0.0 }
        })
    }
}

/// One showing of that card, `since` seconds after it started: it stays about 7 s.
fn card_once(since: f32) -> (f32, f32) {
    let p = since / 9.0;
    let e = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
    if p < 0.06 { let k = e(p / 0.06); (k, -16.0 * (1.0 - k)) }
    else if p < 0.80 { (1.0, 0.0) }
    else if p < 0.88 { let k = e((p - 0.80) / 0.08); (1.0 - k, -16.0 * k) }
    else { (0.0, -16.0) }
}

/// Pill-shaped tag on a dark panel (bottom bar of the tracker).
pub fn bar_pill(ui: &mut Ui, label: &str, color: Color32, dot: Option<Color32>, clickable: bool) -> Response {
    let g = ui.painter().layout_no_wrap(label.to_string(), text(13.0), color);
    let extra_w = if dot.is_some() { 17.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new((g.size().x + 30.0 + extra_w).ceil(), 36.0), if clickable { Sense::click() } else { Sense::hover() });
    let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && clickable, 0.15);
    ui.painter().rect(rect, 18.0, alpha(SURFACE, 0.9).lerp_to_gamma(hex(0x1C3429), h), Stroke::new(1.0, LINE.lerp_to_gamma(hex(0x4A6B57), h)), egui::StrokeKind::Inside);
    let mut x = rect.left() + 15.0;
    if let Some(c) = dot { glow_dot(ui.painter(), Pos2::new(x + 4.5, rect.center().y), 4.5, c); x += 17.0; }
    ui.painter().galley(Pos2::new(x, rect.center().y - g.size().y / 2.0), g, color);
    if clickable { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// One of the tracker's view buttons: gold when it is the view on screen.
pub fn view_pill(ui: &mut Ui, label: &str, on: bool) -> Response {
    let c = if on { GOLD_INK } else { TEXT };
    let g = ui.painter().layout_no_wrap(label.to_string(), extra(13.0), c);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new((g.size().x + 32.0).ceil(), 36.0), Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.15);
    let fill = if on { GOLD } else { alpha(SURFACE, 0.92).lerp_to_gamma(hex(0x1C3429), h) };
    ui.painter().rect(rect, 18.0, fill, Stroke::new(1.0, if on { GOLD } else { alpha(GOLD, 0.35 + 0.3 * h) }), egui::StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, c);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Moving dashes along the outline of a triforce (the maquette's « shine »).
pub fn triforce_shine(painter: &egui::Painter, center: Pos2, size: f32, stroke: Stroke, t: f32) {
    let h = size * 0.893;
    let top = center + Vec2::new(0.0, -h / 2.0);
    let l = center + Vec2::new(-size / 2.0, h / 2.0);
    let r = center + Vec2::new(size / 2.0, h / 2.0);
    let (ml, mr, mb) = (top.lerp(l, 0.5), top.lerp(r, 0.5), l.lerp(r, 0.5));
    // Same path order as the SVG: top triangle, left, right; dash 60/180 on a 300-wide drawing.
    let unit = size / 280.0;
    let (dash, gap) = (60.0 * unit, 180.0 * unit);
    let offset = (1.0 - (t / 3.2).fract()) * (dash + gap);
    for tri in [[top, mr, ml, top], [ml, mb, l, ml], [mr, r, mb, mr]] {
        let mut s = offset;
        for w in tri.windows(2) {
            let len = (w[1] - w[0]).length();
            let mut u = 0.0;
            while u < len {
                let c = (u - s).rem_euclid(dash + gap);
                let step = if c < dash { dash - c } else { dash + gap - c }.min(len - u).max(0.01);
                if c < dash { painter.line_segment([w[0] + (w[1] - w[0]) * (u / len), w[0] + (w[1] - w[0]) * ((u + step) / len)], stroke); }
                u += step;
            }
            s -= len;
        }
    }
}

fn cubic(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, n: usize) -> Vec<Pos2> {
    (0..=n).map(|i| {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        (p0.to_vec2() * u * u * u + p1.to_vec2() * 3.0 * u * u * t + p2.to_vec2() * 3.0 * u * t * t + p3.to_vec2() * t * t * t).to_pos2()
    }).collect()
}

/// The maquette's « Tout mélangé » icon (two crossing arrows), drawn in a 38×34 box scaled to `w`.
pub fn icon_shuffle(p: &egui::Painter, center: Pos2, w: f32, color: Color32) {
    let k = w / 38.0;
    let o = center - Vec2::new(19.0, 17.0) * k;
    let q = |x: f32, y: f32| o + Vec2::new(x, y) * k;
    let s = Stroke::new(2.7 * k, color);
    let mut a = vec![q(3.0, 9.0), q(10.0, 9.0)];
    a.extend(cubic(q(10.0, 9.0), q(17.0, 9.0), q(20.0, 25.0), q(27.0, 25.0), 16));
    a.push(q(34.0, 25.0));
    p.add(egui::Shape::line(a, s));
    let mut b = vec![q(3.0, 25.0)];
    b.extend(cubic(q(10.0, 25.0), q(13.5, 25.0), q(15.5, 21.0), q(17.5, 17.0), 8));
    p.add(egui::Shape::line(b, s));
    let mut c = cubic(q(21.0, 13.0), q(23.0, 10.5), q(24.5, 9.0), q(27.0, 9.0), 8);
    c.push(q(34.0, 9.0));
    p.add(egui::Shape::line(c, s));
    p.add(egui::Shape::line(vec![q(30.0, 4.5), q(34.5, 9.0), q(30.0, 13.5)], s));
    p.add(egui::Shape::line(vec![q(30.0, 20.5), q(34.5, 25.0), q(30.0, 29.5)], s));
}

/// The Archipelago logo (from the maquette), as a texture.
pub fn ap_logo(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new("ap-logo-tex");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) { return t; }
    let img = image::load_from_memory(include_bytes!("../../assets/ap_logo.png")).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1));
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    let t = ctx.load_texture("ap-logo", ci, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// Icon of a game kind: triforce (Standard), crossing arrows (Randomizer), AP logo (Archipelago).
pub fn kind_icon(ui: &Ui, p: &egui::Painter, kind: &str, center: Pos2, w: f32) {
    match kind {
        "Standard" => triforce(p, center, w, GOLD, Some(Stroke::new(0.8, hex(0xFFE3A0)))),
        "Archipelago" => { let t = ap_logo(ui.ctx()); p.image(t.id(), Rect::from_center_size(center, Vec2::splat(w * 1.05)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE); }
        _ => icon_shuffle(p, center, w, GOLD),
    }
}

/// Logo of a seed's preset: 0 Par défaut, 1 100 %+, 2 Tout mélangé, 3 Archipelago, 4 Archipelago+, 5 100 %.
pub fn seed_icon(ui: &Ui, p: &egui::Painter, preset: usize, center: Pos2, w: f32) {
    match preset {
        0 => triforce(p, center, w, GOLD, Some(Stroke::new(0.8, hex(0xFFE3A0)))),
        1 => { icon_star(p, center, w, GOLD); plus_mark(p, center, w); }
        2 => icon_shuffle(p, center, w, GOLD),
        4 => { kind_icon(ui, p, "Archipelago", center, w); plus_mark(p, center, w); }
        5 => icon_star(p, center, w, GOLD),
        _ => kind_icon(ui, p, "Archipelago", center, w),
    }
}

/// Small gold « + » at the top right of a logo: the same seed with more places.
fn plus_mark(p: &egui::Painter, center: Pos2, w: f32) {
    let c = center + Vec2::new(w * 0.5, -w * 0.32);
    let r = w * 0.2;
    p.circle_filled(c, r, GOLD);
    let s = Stroke::new(w * 0.07, GOLD_INK);
    p.line_segment([c - Vec2::new(r * 0.55, 0.0), c + Vec2::new(r * 0.55, 0.0)], s);
    p.line_segment([c - Vec2::new(0.0, r * 0.55), c + Vec2::new(0.0, r * 0.55)], s);
}

/// Outlined five-point star (100 %).
fn icon_star(p: &egui::Painter, center: Pos2, w: f32, color: Color32) {
    let k = w / 38.0;
    let pts: Vec<Pos2> = (0..10).map(|i| {
        let (a, r) = (std::f32::consts::PI * (i as f32 / 5.0 - 0.5), if i % 2 == 0 { 18.0 } else { 8.0 });
        center + Vec2::new(a.cos() * r, a.sin() * r + 1.5) * k
    }).collect();
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center + Vec2::new(0.0, 1.5 * k), alpha(color, 0.16));
    for v in &pts { mesh.colored_vertex(*v, alpha(color, 0.16)); }
    for i in 0..10 { mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 10); }
    p.add(egui::Shape::mesh(mesh));
    p.add(egui::Shape::closed_line(pts, Stroke::new(2.4 * k, color)));
}

/// A bare on/off switch (no label); returns the response, `changed()` when flipped.
pub fn switch(ui: &mut Ui, on: &mut bool) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(48.0, 28.0), Sense::hover());
    let enabled = ui.is_enabled();
    let key = format!("{:?}", resp.id);
    if switch_at(ui, rect, on, &key, enabled) { resp.mark_changed(); }
    resp
}

/// A game item icon (state_dir/icons/<name>.png) as a texture; greyed when `owned` is false.
pub fn item_icon(ctx: &egui::Context, name: &str, owned: bool) -> Option<egui::TextureHandle> {
    let id = egui::Id::new(("item-icon", name, owned));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) { return t; }
    let path = crate::tracker::icons::path(name);
    if !path.is_file() { return None; }   // not decoded yet: ask again next frame
    let t = image::open(&path).ok().map(|i| {
        let mut img = i.to_rgba8();
        if !owned { for p in img.pixels_mut() { let g = ((p[0] as u32 * 30 + p[1] as u32 * 59 + p[2] as u32 * 11) / 200) as u8; *p = image::Rgba([g, g, g, (p[3] as u32 * 36 / 100) as u8]); } }
        ctx.load_texture(format!("icon-{name}-{owned}"), egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()), egui::TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}
