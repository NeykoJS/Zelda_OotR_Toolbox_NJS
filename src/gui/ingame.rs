//! In-game notifications: what they say, how a card is drawn, and how the cards follow one another.
//! The cards are painted with egui into a plain picture with an alpha channel; `ingame_window`
//! puts that picture over the game. Nothing here needs Windows, so `--dev overlay` can save it.
use crate::i18n::{self, plural};
use super::item_names::{Icon, Shape};
use super::style as st;
use egui::{epaint::Primitive, pos2, vec2, Align2, Color32, Mesh, Pos2, Rect, Stroke, TextureId, Vec2};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Sent, Received, Found, Unlocked, Fallen }

#[derive(Clone, PartialEq, Debug)]
pub struct Notice {
    pub kind: Kind,
    /// The item in French; empty when it is not known.
    pub item: String,
    pub icon: Icon,
    /// The other player (Sent: who gets it, Received: who found it).
    pub player: String,
    pub place: String,
    /// « 5 / 379 »
    pub count: String,
    /// Checks this item opened.
    pub opened: usize,
}

pub enum Msg { Show(Notice), Unlocked { item: String, icon: Icon, checks: usize }, Clear }



impl Notice {
    fn heading(&self) -> String {
        match self.kind {
            Kind::Sent => trf!("Envoyé à {}", "Sent to {}", self.player),
            Kind::Received if self.player.is_empty() => tr!("Reçu du serveur", "Received from the server").into(),
            Kind::Received => trf!("Reçu de {}", "Received from {}", self.player),
            Kind::Found if self.item.is_empty() => tr!("Check fait", "Check done").into(),
            Kind::Found => tr!("Trouvé", "Found").into(),
            Kind::Unlocked => tr!("Nouveaux checks", "New checks").into(),
            Kind::Fallen => "DeathLink".into(),
        }
    }
    fn color(&self) -> Color32 { match self.kind { Kind::Sent => st::GOLD, Kind::Received => st::GREEN, Kind::Found => st::GOLD_LIGHT, Kind::Unlocked => st::NIGHT, Kind::Fallen => st::hex(0xF0565E) } }
}

// ------------------------------------------------------------------ picture
/// Premultiplied RGBA.
#[derive(Clone, Default)]
pub struct Bitmap { pub w: usize, pub h: usize, pub px: Vec<[u8; 4]> }

impl Bitmap {
    pub fn new(w: usize, h: usize) -> Bitmap { Bitmap { w, h, px: vec![[0; 4]; w * h] } }
    /// Draw `other` over this picture, faded by `alpha`.
    pub fn blend(&mut self, other: &Bitmap, x: i32, y: i32, alpha: f32) {
        let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        if a == 0 { return; }
        for sy in 0..other.h as i32 {
            let dy = y + sy;
            if dy < 0 || dy >= self.h as i32 { continue; }
            for sx in 0..other.w as i32 {
                let dx = x + sx;
                if dx < 0 || dx >= self.w as i32 { continue; }
                let s = other.px[sy as usize * other.w + sx as usize];
                if s[3] == 0 { continue; }
                let d = &mut self.px[dy as usize * self.w + dx as usize];
                let sa = (s[3] as u32 * a) >> 8;
                for i in 0..4 { d[i] = (((s[i] as u32 * a) >> 8) + d[i] as u32 * (255 - sa) / 255).min(255) as u8; }
            }
        }
    }
    pub fn save_png(&self, path: &std::path::Path) -> anyhow::Result<()> {
        let mut img = image::RgbaImage::new(self.w as u32, self.h as u32);
        for (i, p) in self.px.iter().enumerate() {
            let c = Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3]).to_srgba_unmultiplied();
            img.put_pixel((i % self.w) as u32, (i / self.w) as u32, image::Rgba(c));
        }
        Ok(img.save(path)?)
    }
}

/// Paints egui shapes on the processor: no graphics driver decides whether the background is clear.
pub struct Painter { ctx: egui::Context, textures: HashMap<TextureId, egui::ColorImage>, icons: HashMap<(String, usize), egui::TextureHandle> }

/// Room around a card for its shadow.
pub const MARGIN: f32 = 14.0;
pub const CARD_W: f32 = 400.0;
const WELL: f32 = 60.0;

impl Painter {
    pub fn new() -> Painter {
        let ctx = egui::Context::default();
        st::install_fonts(&ctx);
        st::apply(&ctx);
        Painter { ctx, textures: HashMap::new(), icons: HashMap::new() }
    }

    pub fn paint(&mut self, size: Vec2, ppp: f32, mut f: impl FnMut(&egui::Context, &egui::Painter)) -> Bitmap {
        let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let out = self.ctx.run(input, |ctx| f(ctx, &ctx.layer_painter(egui::LayerId::background())));
        for (id, d) in &out.textures_delta.set {
            let egui::ImageData::Color(img) = &d.image;
            match d.pos {
                None => { self.textures.insert(*id, (**img).clone()); }
                Some([x, y]) => if let Some(t) = self.textures.get_mut(id) {
                    for row in 0..img.height() { let at = (y + row) * t.width() + x; t.pixels[at..at + img.width()].copy_from_slice(&img.pixels[row * img.width()..(row + 1) * img.width()]); }
                },
            }
        }
        let mut b = Bitmap::new((size.x * ppp).ceil() as usize, (size.y * ppp).ceil() as usize);
        for p in self.ctx.tessellate(out.shapes, out.pixels_per_point) {
            if let Primitive::Mesh(m) = &p.primitive { if let Some(t) = self.textures.get(&m.texture_id) { raster(&mut b, m, t, p.clip_rect, out.pixels_per_point); } }
        }
        for id in &out.textures_delta.free { self.textures.remove(id); }
        b
    }

    /// The card of a notice at `ppp` pixels per point.
    pub fn card(&mut self, n: &Notice, ppp: f32) -> Bitmap {
        let icon = self.icon_texture(&n.icon, ppp);
        let mut height = 0.0;
        let full = self.paint(vec2(CARD_W + 2.0 * MARGIN, 260.0), ppp, |_, p| height = draw_card(p, n, icon.as_ref()));
        let h = (((height + 2.0 * MARGIN) * ppp).ceil() as usize).min(full.h);
        Bitmap { w: full.w, h, px: full.px[..full.w * h].to_vec() }
    }

    /// The game's picture at its exact size on screen, so that it stays sharp.
    fn icon_texture(&mut self, icon: &Icon, ppp: f32) -> Option<egui::TextureHandle> {
        let target = (WELL * if *icon == Icon::Archipelago { 0.66 } else { 0.86 } * ppp).round().max(8.0) as usize;
        let key = (format!("{icon:?}"), target);
        if let Some(t) = self.icons.get(&key) { return Some(t.clone()); }
        let mut img = match icon {
            Icon::Game(name) => image::open(crate::tracker::icons::path(name)).ok()?.to_rgba8(),
            Icon::Rupee(_) => image::open(crate::tracker::icons::path("Obj_Rupee_Green")).ok()?.to_rgba8(),
            Icon::Archipelago => image::load_from_memory(include_bytes!("../../assets/ap_logo.png")).ok()?.to_rgba8(),
            Icon::Drawn(..) => return None,
        };
        if let Icon::Rupee(c) = icon { recolor(&mut img, *c); }
        // Premultiplied before resizing: no dark fringe around the picture.
        let mut pre = image::RgbaImage::from_fn(img.width(), img.height(), |x, y| { let q = img.get_pixel(x, y).0; let a = q[3] as u32; image::Rgba([(q[0] as u32 * a / 255) as u8, (q[1] as u32 * a / 255) as u8, (q[2] as u32 * a / 255) as u8, q[3]]) });
        let k = target as f32 / pre.width().max(pre.height()).max(1) as f32;
        pre = image::imageops::resize(&pre, ((pre.width() as f32 * k) as u32).max(1), ((pre.height() as f32 * k) as u32).max(1), image::imageops::FilterType::CatmullRom);
        let pixels = pre.pixels().map(|q| { let a = q[3]; Color32::from_rgba_premultiplied(q[0].min(a), q[1].min(a), q[2].min(a), a) }).collect();
        let t = self.ctx.load_texture("icon", egui::ColorImage::new([pre.width() as usize, pre.height() as usize], pixels), egui::TextureOptions::LINEAR);
        self.icons.insert(key, t.clone());
        Some(t)
    }
}

/// The green rupee in another colour: its light and its white glints are kept.
fn recolor(img: &mut image::RgbaImage, c: Color32) {
    for p in img.pixels_mut() {
        let (hi, lo) = (p[0].max(p[1]).max(p[2]) as f32 / 255.0, p[0].min(p[1]).min(p[2]) as f32 / 255.0);
        let sat = if hi > 0.0 { 1.0 - lo / hi } else { 0.0 };
        for (i, v) in [c.r(), c.g(), c.b()].into_iter().enumerate() { p[i] = (hi * (v as f32 * sat + 255.0 * (1.0 - sat))).min(255.0) as u8; }
    }
}

fn raster(b: &mut Bitmap, m: &Mesh, tex: &egui::ColorImage, clip: Rect, ppp: f32) {
    let (cx0, cy0) = ((clip.min.x * ppp).round().max(0.0) as i32, (clip.min.y * ppp).round().max(0.0) as i32);
    let (cx1, cy1) = (((clip.max.x * ppp).round() as i32).min(b.w as i32), ((clip.max.y * ppp).round() as i32).min(b.h as i32));
    let (tw, th) = (tex.width() as f32, tex.height() as f32);
    for t in m.indices.chunks_exact(3) {
        let mut v = [&m.vertices[t[0] as usize], &m.vertices[t[1] as usize], &m.vertices[t[2] as usize]];
        let p = |i: usize, v: &[&egui::epaint::Vertex; 3]| v[i].pos.to_vec2() * ppp;
        let cross = |a: Vec2, b: Vec2, x: f32, y: f32| (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x);
        let mut area = cross(p(0, &v), p(1, &v), p(2, &v).x, p(2, &v).y);
        if area == 0.0 { continue; }
        if area < 0.0 { v.swap(1, 2); area = -area; }
        let q = [p(0, &v), p(1, &v), p(2, &v)];
        // Edge i faces vertex i. A pixel on a shared edge belongs to one of the two triangles.
        let edges = [(q[1], q[2]), (q[2], q[0]), (q[0], q[1])];
        let owns = edges.map(|(a, b)| (a.y == b.y && b.x > a.x) || b.y < a.y);
        let (x0, x1) = ((q[0].x.min(q[1].x).min(q[2].x).floor() as i32).max(cx0), (q[0].x.max(q[1].x).max(q[2].x).ceil() as i32).min(cx1));
        let (y0, y1) = ((q[0].y.min(q[1].y).min(q[2].y).floor() as i32).max(cy0), (q[0].y.max(q[1].y).max(q[2].y).ceil() as i32).min(cy1));
        for y in y0..y1 {
            for x in x0..x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let w = edges.map(|(a, b)| cross(a, b, fx, fy));
                if (0..3).any(|i| w[i] < 0.0 || (w[i] == 0.0 && !owns[i])) { continue; }
                let w = w.map(|e| e / area);
                let uv = v[0].uv.to_vec2() * w[0] + v[1].uv.to_vec2() * w[1] + v[2].uv.to_vec2() * w[2];
                let s = sample(tex, uv.x * tw - 0.5, uv.y * th - 0.5);
                let c = |i: usize| (0..3).map(|k| v[k].color.to_array()[i] as f32 * w[k]).sum::<f32>() * s[i] / 255.0;
                let src = [c(0), c(1), c(2), c(3)];
                if src[3] <= 0.0 && src[0] + src[1] + src[2] <= 0.0 { continue; }
                let d = &mut b.px[y as usize * b.w + x as usize];
                for i in 0..4 { d[i] = (src[i] + d[i] as f32 * (1.0 - src[3] / 255.0) + 0.5).min(255.0) as u8; }
            }
        }
    }
}

fn sample(t: &egui::ColorImage, x: f32, y: f32) -> [f32; 4] {
    let (w, h) = (t.width() as i32, t.height() as i32);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |x: i32, y: i32| t.pixels[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize].to_array();
    let (a, b, c, d) = (at(x0 as i32, y0 as i32), at(x0 as i32 + 1, y0 as i32), at(x0 as i32, y0 as i32 + 1), at(x0 as i32 + 1, y0 as i32 + 1));
    std::array::from_fn(|i| (a[i] as f32 * (1.0 - fx) + b[i] as f32 * fx) * (1.0 - fy) + (c[i] as f32 * (1.0 - fx) + d[i] as f32 * fx) * fy)
}

// ------------------------------------------------------------------ card
/// Draw the card at the top left (after the margin); its height.
fn draw_card(p: &egui::Painter, n: &Notice, icon: Option<&egui::TextureHandle>) -> f32 {
    let color = n.color();
    let (left, right) = (92.0, 18.0);
    let width = CARD_W - left - right;
    let count = p.layout_no_wrap(n.count.clone(), st::text(12.5), st::MUTED);
    let head_w = width - if n.count.is_empty() { 0.0 } else { count.size().x + 12.0 };
    let head = p.layout(n.heading(), st::extra(13.5), color, head_w);
    let title = if !n.item.is_empty() { n.item.clone() } else { n.place.clone() };
    let place = if n.item.is_empty() { String::new() } else { n.place.clone() };
    let mut rows = vec![(p.layout(title, st::title(20.0), st::TEXT, width), 1.0)];
    if !place.is_empty() { rows.push((p.layout(place, st::text(13.5), st::MUTED, width), 3.0)); }
    if n.opened > 0 { rows.push((p.layout(plural(n.opened, tr!("check débloqué", "check unlocked"), tr!("checks débloqués", "checks unlocked")), st::semi(13.5), st::GREEN, width), 4.0)); }
    let text_h = head.size().y + rows.iter().map(|(g, gap)| g.size().y + gap).sum::<f32>();
    let height = (text_h + 26.0).max(WELL + 24.0);
    let r = Rect::from_min_size(pos2(MARGIN, MARGIN), vec2(CARD_W, height));

    p.add(egui::Shadow { offset: [0, 3], blur: 12, spread: 0, color: Color32::from_black_alpha(110) }.as_shape(r, 20.0));
    p.rect(r, 20.0, st::alpha(st::BG, 0.93), Stroke::new(1.2, st::alpha(color, 0.5)), egui::StrokeKind::Inside);

    let well = Rect::from_center_size(pos2(r.left() + 14.0 + WELL / 2.0, r.center().y), Vec2::splat(WELL));
    p.rect(well, 15.0, st::LAND, Stroke::new(1.0, st::EDGE), egui::StrokeKind::Inside);
    st::halo(p, well.center(), WELL * 0.5, st::alpha(color, 0.30));
    match (icon, &n.icon) {
        (Some(t), _) => { p.image(t.id(), Rect::from_center_size(well.center(), t.size_vec2() / p.ctx().pixels_per_point()), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE); }
        (None, Icon::Drawn(shape, c)) => draw_shape(p, *shape, well.center(), WELL * 0.62, *c),
        (None, Icon::Rupee(c)) => draw_shape(p, Shape::Stone, well.center(), WELL * 0.62, *c),
        (None, _) => draw_shape(p, Shape::Chest, well.center(), WELL * 0.62, st::GOLD),
    }
    badge(p, n.kind, well.right_bottom() + vec2(-6.0, -4.0), color);

    let x = r.left() + left;
    let mut y = r.center().y - text_h / 2.0;
    if !n.count.is_empty() { p.galley(pos2(r.right() - right - count.size().x, y + (st_row(&head) - count.size().y) / 2.0), count, st::MUTED); }
    let head_h = head.size().y;
    p.galley(pos2(x, y), head, color);
    y += head_h;
    for (g, gap) in rows { y += gap; let h = g.size().y; p.galley(pos2(x, y), g, st::TEXT); y += h; }
    height
}

fn st_row(g: &egui::Galley) -> f32 { g.rows.first().map(|r| r.rect().height()).unwrap_or(0.0) }

/// Which way the item goes: out (up right), in (down), or a tick for this world.
fn badge(p: &egui::Painter, kind: Kind, c: Pos2, color: Color32) {
    p.circle(c, 11.0, color, Stroke::new(2.5, st::BG));
    let s = Stroke::new(2.0, st::GOLD_INK);
    let line = |pts: &[(f32, f32)]| { p.add(egui::Shape::line(pts.iter().map(|(x, y)| c + vec2(*x, *y)).collect(), s)); };
    match kind {
        Kind::Sent => { line(&[(-3.6, 3.6), (3.4, -3.4)]); line(&[(-2.2, -3.6), (3.6, -3.6), (3.6, 2.2)]); }
        Kind::Received => { line(&[(0.0, -4.8), (0.0, 4.0)]); line(&[(-4.0, 0.6), (0.0, 4.6), (4.0, 0.6)]); }
        Kind::Found => st::check(p, c, 14.0, 2.0, st::GOLD_INK),
        Kind::Unlocked => { line(&[(-4.4, 0.0), (4.4, 0.0)]); line(&[(0.0, -4.4), (0.0, 4.4)]); }
        Kind::Fallen => { line(&[(-3.4, -3.4), (3.4, 3.4)]); line(&[(-3.4, 3.4), (3.4, -3.4)]); }
    }
}

fn draw_shape(p: &egui::Painter, shape: Shape, c: Pos2, w: f32, color: Color32) {
    let k = w / 40.0;
    let q = |x: f32, y: f32| c + vec2(x, y) * k;
    let (light, dark) = (color.lerp_to_gamma(Color32::WHITE, 0.45), color.lerp_to_gamma(Color32::BLACK, 0.45));
    let edge = Stroke::new(1.6 * k, light);
    // Any outline seen whole from the centre, shaded from light (top) to dark, with a clean edge.
    let blob = |pts: Vec<Pos2>, edge: Stroke| {
        let mut m = Mesh::default();
        m.colored_vertex(c, color);
        for v in &pts { m.colored_vertex(*v, light.lerp_to_gamma(dark, ((v.y - c.y) / w + 0.5).clamp(0.0, 1.0))); }
        let n = pts.len() as u32;
        for i in 0..n { m.add_triangle(0, 1 + i, 1 + (i + 1) % n); }
        p.add(egui::Shape::mesh(m));
        p.add(egui::Shape::closed_line(pts, edge));
    };
    match shape {
        Shape::Heart => {
            let pts: Vec<Pos2> = (0..=48).map(|i| { let t = i as f32 / 48.0 * std::f32::consts::TAU;
                q(1.15 * 16.0 * t.sin().powi(3), -1.15 * (13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos()) - 2.0) }).collect();
            blob(pts[..48].to_vec(), Stroke::NONE);
            // One line per half: a single one would grow a spike at both tips.
            for half in [&pts[1..=23], &pts[25..=47]] { p.add(egui::Shape::line(half.to_vec(), edge)); }
        }
        Shape::Note => {
            let s = Stroke::new(3.4 * k, color);
            p.line_segment([q(-7.0, 12.0), q(-7.0, -13.0)], s);
            p.line_segment([q(13.0, 8.0), q(13.0, -17.0)], s);
            p.add(egui::Shape::convex_polygon(vec![q(-8.7, -14.0), q(14.7, -18.5), q(14.7, -11.0), q(-8.7, -6.5)], color, Stroke::NONE));
            for (x, y) in [(-12.0, 13.0), (8.0, 9.0)] { p.circle(q(x, y), 6.4 * k, color, edge); }
        }
        Shape::Stone => { blob(vec![q(0.0, -19.0), q(14.0, -7.0), q(14.0, 7.0), q(0.0, 19.0), q(-14.0, 7.0), q(-14.0, -7.0)], edge);
            p.add(egui::Shape::closed_line(vec![q(0.0, -10.0), q(7.0, -4.0), q(7.0, 4.0), q(0.0, 10.0), q(-7.0, 4.0), q(-7.0, -4.0)], Stroke::new(1.2 * k, st::alpha(light, 0.8)))); }
        Shape::Medal => { p.circle(c, 18.0 * k, dark, Stroke::new(3.0 * k, light)); p.circle_filled(c, 12.5 * k, color); st::triforce(p, c - vec2(0.0, 1.0) * k, 14.0 * k, light, None); }
        Shape::Key => {
            let s = Stroke::new(4.4 * k, color);
            p.circle_stroke(q(-8.0, -8.0), 7.5 * k, s);
            for l in [[(-2.5, -2.5), (15.0, 15.0)], [(9.0, 9.0), (14.0, 4.0)], [(14.0, 14.0), (18.5, 9.5)]] { p.line_segment([q(l[0].0, l[0].1), q(l[1].0, l[1].1)], s); }
        }
        Shape::Scroll => {
            p.rect(Rect::from_min_max(q(-14.0, -17.0), q(14.0, 17.0)), 3.0 * k, color, edge, egui::StrokeKind::Middle);
            for (y, x) in [(-9.0, 8.0), (-3.0, 8.0), (3.0, 8.0), (9.0, 2.0)] { p.line_segment([q(-8.0, y), q(x, y)], Stroke::new(1.8 * k, dark)); }
        }
        Shape::Soul => { blob((0..40).map(|i| { let t = i as f32 / 40.0 * std::f32::consts::TAU; let up = (-t.cos()).max(0.0); q(12.0 * t.sin() * (1.0 - 0.75 * (t.cos()).max(0.0).powi(2)), if up > 0.0 { 5.0 + 12.0 * up } else { 5.0 - 24.0 * t.cos() }) }).collect(), edge);
            for x in [-4.5, 4.5] { p.circle_filled(q(x, 6.0), 2.4 * k, st::BG); } }
        Shape::Ice => for i in 0..6 {
            let a = i as f32 / 6.0 * std::f32::consts::TAU;
            let (d, s) = (vec2(a.sin(), -a.cos()), Stroke::new(2.6 * k, color));
            p.line_segment([c, c + d * 18.0 * k], s);
            for side in [-1.0, 1.0f32] { let b = a + side * 0.9; p.line_segment([c + d * 10.0 * k, c + d * 10.0 * k + vec2(b.sin(), -b.cos()) * 6.5 * k], s); }
        },
        Shape::Leaf => { blob((0..40).map(|i| { let t = i as f32 / 40.0; let (y, side) = if t < 0.5 { (t * 2.0, 1.0) } else { (2.0 - t * 2.0, -1.0) };
                q(side * 13.0 * (y * std::f32::consts::PI).sin().powf(0.8), -19.0 + 36.0 * y) }).collect(), edge);
            p.line_segment([q(0.0, -11.0), q(0.0, 20.0)], Stroke::new(1.8 * k, dark)); }
        Shape::Chest => {
            let wood = Color32::from_rgb(0x8A, 0x55, 0x2C);
            p.rect(Rect::from_min_max(q(-18.0, -14.0), q(18.0, 14.0)), 5.0 * k, wood, Stroke::new(2.4 * k, color), egui::StrokeKind::Middle);
            p.line_segment([q(-18.0, -2.0), q(18.0, -2.0)], Stroke::new(2.4 * k, color));
            p.rect(Rect::from_min_max(q(-4.5, -6.0), q(4.5, 4.0)), 2.0 * k, light, Stroke::NONE, egui::StrokeKind::Inside);
        }
    }
}

// ------------------------------------------------------------------ order of the cards
const ENTER: f64 = 0.35;
const LEAVE: f64 = 0.30;
/// Seconds a card stays; less when others wait.
const STAY: f64 = 7.0;
const STAY_BUSY: f64 = 3.5;
/// Past this many waiting cards, they are told in one line (a player who releases a whole world).
const CROWD: usize = 8;
/// A found item's card comes a moment after the checks it opened (the server answers first).
const HOLD: f64 = 2.5;

struct Card { notice: Notice, picture: Option<Bitmap>, since: f64, leaving: Option<f64>, y: f32 }

/// The cards on screen and those waiting. `now` is a clock the window stops while the game is minimized.
#[derive(Default)]
pub struct Stack { cards: Vec<Card>, waiting: VecDeque<Notice>, held: Vec<(f64, String, Icon, usize)>, scale: f32, last: f64 }

/// What to put over the game: the picture and whether it will still move.
pub struct Frame { pub picture: Bitmap, pub moving: bool }

impl Stack {
    pub fn is_empty(&self) -> bool { self.cards.is_empty() && self.waiting.is_empty() && self.held.is_empty() }

    pub fn handle(&mut self, msg: Msg, now: f64) {
        match msg {
            Msg::Clear => { self.cards.clear(); self.waiting.clear(); self.held.clear(); }
            Msg::Show(mut n) => {
                if let Some(i) = self.held.iter().position(|h| h.1 == n.item && !n.item.is_empty() && n.kind != Kind::Sent) { n.opened = self.held.remove(i).3; }
                self.waiting.push_back(n);
                if self.waiting.len() > CROWD { self.gather(); }
            }
            Msg::Unlocked { item, icon, checks } => {
                let same = |n: &Notice| n.item == item && n.kind != Kind::Sent && n.opened == 0;
                if let Some(n) = self.waiting.iter_mut().rev().find(|n| same(n)) { n.opened = checks; return; }
                if let Some(c) = self.cards.iter_mut().rev().find(|c| c.leaving.is_none() && same(&c.notice)) {
                    c.notice.opened = checks;
                    c.picture = None;
                    c.since = c.since.max(now - ENTER - 2.0);
                    return;
                }
                self.held.push((now + HOLD, item, icon, checks));
            }
        }
    }

    /// One card per direction instead of a long queue.
    fn gather(&mut self) {
        let (deaths, all): (Vec<Notice>, Vec<Notice>) = self.waiting.drain(..).partition(|n| n.kind == Kind::Fallen);
        self.waiting.extend(deaths);
        for kind in [Kind::Received, Kind::Sent, Kind::Found, Kind::Unlocked] {
            let same: Vec<&Notice> = all.iter().filter(|n| n.kind == kind).collect();
            // A gathered card already counts for several.
            let n: usize = same.iter().map(|n| [" objets", " items"].iter().find_map(|s| n.item.strip_suffix(s)).and_then(|c| c.parse().ok()).unwrap_or(1)).sum();
            if same.len() < 2 { self.waiting.extend(same.into_iter().cloned()); continue; }
            let one = same.iter().all(|x| x.player == same[0].player);
            let last = same.last().unwrap();
            self.waiting.push_back(Notice { kind, item: trf!("{n} objets", "{n} items"), icon: if matches!(kind, Kind::Found | Kind::Unlocked) { Icon::Drawn(Shape::Chest, st::GOLD) } else { Icon::Archipelago },
                player: if one { last.player.clone() } else { tr!("plusieurs joueurs", "several players").into() }, place: String::new(), count: last.count.clone(), opened: same.iter().map(|x| x.opened).sum() });
        }
    }

    /// The picture at `now`, `ppp` pixels per point, at most `max_h` pixels high. None: nothing to show.
    pub fn frame(&mut self, painter: &mut Painter, now: f64, ppp: f32, max_h: usize) -> Option<Frame> {
        let dt = (now - self.last).clamp(0.0, 0.1) as f32;
        self.last = now;
        if self.scale != ppp { self.scale = ppp; for c in &mut self.cards { c.picture = None; } }
        for i in (0..self.held.len()).rev() {
            if now >= self.held[i].0 {
                let (_, item, icon, checks) = self.held.remove(i);
                self.waiting.push_back(Notice { kind: Kind::Unlocked, item, icon, player: String::new(), place: String::new(), count: String::new(), opened: checks });
            }
        }
        let stay = if self.waiting.is_empty() { STAY } else { STAY_BUSY };
        for c in &mut self.cards { if c.leaving.is_none() && now - c.since > stay { c.leaving = Some(now); } }
        self.cards.retain(|c| c.leaving.is_none_or(|t| now - t < LEAVE));
        let gap = 2.0 * MARGIN - 10.0;   // the shadows of two cards overlap
        for c in &mut self.cards { if c.picture.is_none() { c.picture = Some(painter.card(&c.notice, ppp)); } }
        let step = |c: &Card| c.picture.as_ref().map(|b| b.h as f32).unwrap_or(0.0) - (gap * ppp).round();
        let mut bottom: f32 = self.cards.iter().map(step).sum();
        while let Some(n) = self.waiting.front() {
            let b = painter.card(n, ppp);
            if !self.cards.is_empty() && bottom + b.h as f32 > max_h as f32 { break; }
            let card = Card { notice: self.waiting.pop_front().unwrap(), picture: Some(b), since: now, leaving: None, y: bottom };
            bottom += step(&card);
            self.cards.push(card);
        }
        if self.cards.is_empty() { return None; }
        let mut moving = false;
        let mut target = 0.0;
        for c in &mut self.cards {
            if (c.y - target).abs() > 0.5 { c.y += (target - c.y) * (1.0 - (-dt * 14.0).exp()); moving = true; } else { c.y = target; }
            // A card that leaves gives its place at once: the next ones slide up under it.
            if c.leaving.is_none() { target += step(c); }
        }
        let w = self.cards.iter().filter_map(|c| c.picture.as_ref()).map(|b| b.w).max().unwrap_or(1);
        let h = self.cards.iter().map(|c| c.y as usize + c.picture.as_ref().map(|b| b.h).unwrap_or(0) + 1).max().unwrap_or(1);
        let mut picture = Bitmap::new(w, h);
        for c in &self.cards {
            let a = ((now - c.since) / ENTER).clamp(0.0, 1.0) as f32;
            let ease = 1.0 - (1.0 - a).powi(3);
            let out = c.leaving.map(|t| ((now - t) / LEAVE).clamp(0.0, 1.0) as f32).unwrap_or(0.0);
            if a < 1.0 || c.leaving.is_some() { moving = true; }
            if let Some(b) = &c.picture { picture.blend(b, ((1.0 - ease) * 36.0 * ppp) as i32, c.y.round() as i32, ease * (1.0 - out)); }
        }
        Some(Frame { picture, moving })
    }
}

/// Where the cards go in a game window of `w` x `h` pixels: (pixels per point, x, y, highest stack).
/// Top right, under the corner where Longshot writes its frame rate; None when there is no room.
pub fn layout(w: i32, h: i32) -> Option<(f32, i32, i32, usize)> {
    let card = CARD_W + 2.0 * MARGIN;
    let ppp = (h as f32 / 1000.0).clamp(0.9, 2.4).min((w as f32 - 8.0) / card);
    if ppp < 0.5 || h < 200 { return None; }
    let y = (h as f32 * 0.085) as i32;
    Some((ppp, w - (card * ppp).ceil() as i32 - (4.0 * ppp) as i32, y, ((h - y) as f32 * 0.75) as usize))
}

/// Cards of every kind, for the preview and the trial over the game.
pub fn samples() -> Vec<Notice> {
    use super::item_names::{icon, name, place};
    let n = |kind, item: &str, player: &str, at: &str, count: &str, opened| Notice { kind, item: name(item), icon: icon(item), player: player.into(), place: place(at), count: count.into(), opened };
    vec![
        n(Kind::Sent, "Gold Skulltula Token", "Link", "KF Kokiri Sword Chest", "5 / 379", 0),
        n(Kind::Received, "Progressive Hookshot", "Link", "LLR Tower Chest", "", 12),
        n(Kind::Found, "Rupees (20)", "", "KF Mido House Chest 1", "6 / 379", 0),
        Notice { kind: Kind::Sent, item: "Progressive Sword".into(), icon: Icon::Archipelago, player: "Ami".into(), place: place("Kak Man on Roof"), count: "7 / 379".into(), opened: 0 },
        n(Kind::Found, "Zeldas Lullaby", "", "HC GS Storms Grotto", "8 / 379", 3),
        n(Kind::Received, "Small Key Ring (Gerudo Training Ground)", "Neyko", "FiT Boss Key Chest", "", 0),
        n(Kind::Found, "Piece of Heart", "", "Kak Windmill Freestanding PoH", "9 / 379", 0),
        n(Kind::Received, "Forest Medallion", "Link", "ZR Frogs in the Rain", "", 0),
        super::prefs::death_notice(crate::archipelago::deathlink::News::Followed(crate::archipelago::deathlink::Death { source: "Ami".into(), cause: String::new() })).unwrap(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(item: &str, kind: Kind) -> Notice { Notice { kind, item: item.into(), icon: Icon::Archipelago, player: "Ami".into(), place: "Forêt Kokiri".into(), count: String::new(), opened: 0 } }

    #[test]
    fn the_background_is_clear() {
        let mut p = Painter::new();
        let b = p.card(&notice("Grappin", Kind::Sent), 1.0);
        for (x, y) in [(0, 0), (b.w - 1, 0), (0, b.h - 1), (b.w - 1, b.h - 1)] { assert_eq!(b.px[y * b.w + x][3], 0, "corner {x},{y}"); }
        assert!(b.px[b.h / 2 * b.w + b.w / 2][3] > 220, "the card itself is readable");
        assert!(b.px.iter().all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]), "premultiplied");
    }

    #[test]
    fn long_texts_make_a_taller_card() {
        let mut p = Painter::new();
        let short = p.card(&notice("Arc", Kind::Sent), 1.0).h;
        let long = p.card(&notice("Trousseau de clés (Gymnase Gerudo) avec un nom vraiment très long", Kind::Sent), 1.0).h;
        assert!(long > short + 15, "{long} {short}");
    }

    #[test]
    fn cards_come_and_go() {
        let (mut p, mut s) = (Painter::new(), Stack::default());
        assert!(s.frame(&mut p, 0.0, 1.0, 600).is_none());
        s.handle(Msg::Show(notice("Arc", Kind::Received)), 0.0);
        s.handle(Msg::Unlocked { item: "Arc".into(), icon: Icon::Archipelago, checks: 4 }, 0.0);
        assert_eq!(s.waiting[0].opened, 4);
        assert!(s.frame(&mut p, 0.0, 1.0, 600).unwrap().moving);
        assert!(!s.frame(&mut p, 2.0, 1.0, 600).unwrap().moving);
        s.frame(&mut p, 7.5, 1.0, 600);
        assert!(s.frame(&mut p, 8.0, 1.0, 600).is_none());
        assert!(s.is_empty());
    }

    #[test]
    fn checks_opened_wait_for_their_item() {
        let (mut p, mut s) = (Painter::new(), Stack::default());
        s.handle(Msg::Unlocked { item: "Arc".into(), icon: Icon::Archipelago, checks: 2 }, 0.0);
        s.handle(Msg::Show(notice("Arc", Kind::Found)), 1.0);
        assert_eq!((s.held.len(), s.waiting[0].opened), (0, 2));
        s.handle(Msg::Clear, 1.0);
        s.handle(Msg::Unlocked { item: "Arc".into(), icon: Icon::Archipelago, checks: 2 }, 1.0);
        assert!(s.frame(&mut p, 2.0, 1.0, 600).is_none());
        assert!(s.frame(&mut p, 4.0, 1.0, 600).is_some());
        assert_eq!(s.cards[0].notice.kind, Kind::Unlocked);
    }

    #[test]
    fn a_crowd_is_gathered() {
        let mut s = Stack::default();
        for _ in 0..30 { s.handle(Msg::Show(notice("Arc", Kind::Received)), 0.0); }
        assert!(s.waiting.len() <= CROWD);
        let told: usize = s.waiting.iter().map(|n| [" objets", " items"].iter().find_map(|s| n.item.strip_suffix(s)).and_then(|c| c.parse().ok()).unwrap_or(1)).sum();
        assert_eq!(told, 30);
    }

    #[test]
    fn the_cards_stay_in_the_window() {
        for (w, h) in [(1280, 720), (2560, 1440), (3840, 2160), (640, 480), (400, 300), (1920, 1080)] {
            let (ppp, x, y, max) = layout(w, h).unwrap_or_else(|| panic!("{w}x{h}"));
            assert!(x >= 0 && x + ((CARD_W + 2.0 * MARGIN) * ppp) as i32 <= w && y + max as i32 <= h, "{w}x{h}");
        }
        assert!(layout(160, 28).is_none());
    }
}
