//! The scene laid over the whole window while a seed is made: the sword of the glade leaves its
//! stump as the generation goes on, then a flower of light opens: « La seed est prête ».
//! Sword, glade and flower are original designs (renders in assets/forge, sources in tools/forge);
//! light, sparks and flower are drawn here.
use crate::i18n;
use super::app::App;
use super::style as st;
use egui::{pos2, vec2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2};
use std::f32::consts::{PI, TAU};

/// Steps of a generation: (words that open a progress message, caption, usual seconds).
const STAGES: [(&[&str], &str, f32); 7] = [
    (&["Lecture du jeu", "Vérification du jeu"], "Lecture du jeu…", 0.6),
    (&["Reading"], "Exploration d'Hyrule…", 1.0),
    (&["Glitchless", "Applying the Archipelago", "Beatable", "Archipelago placements"], "Les trésors changent de cachette…", 0.5),
    (&["Composition", "Building", "Event"], "Hyrule se transforme…", 4.5),
    (&["Opening the way", "Save Warp"], "Dernières retouches…", 4.0),
    (&["Compress"], "Écriture de la seed…", 3.0),
    (&["Création de la partie", "Installation de la partie", "Mise à jour du profil", "Seed créée"], "Installation dans Longshot…", 5.0),
];
const N: usize = STAGES.len();

/// Scene units are pixels of an 800 px high window; the slot of the stump is the origin.
const SLOT_Y: f32 = 640.0;
/// How deep the blade starts in the stump, and how high the sword and the view go at the end.
const DEPTH: f32 = 255.0;
const LIFT: f32 = 400.0;
const TILT: f32 = 260.0;

const MAGIC: [f32; 3] = [0.46, 1.0, 0.62];
pub(super) const WARM: [f32; 3] = [1.0, 0.78, 0.34];

#[derive(Clone)]
struct Art { glade: TextureHandle, sword: TextureHandle, aura: TextureHandle, soft: TextureHandle }

pub struct Forge {
    name: String,
    stage: usize,
    /// Known share of the step under way (« 12/40 » messages); None: guessed from the time spent.
    share: Option<f32>,
    stage_time: f32,
    times: [f32; N],
    usual: [f32; N],
    eased: f32,
    shown: f32,
    /// Work done: the text under « La seed est prête ».
    done: Option<String>,
    /// Time since the blade left the stump, at the pace of the end scene.
    ready: Option<f32>,
    leaving: bool,
    fade: f32,
    clock: f32,
    /// Time of the last picture.
    seen: Option<f64>,
}

/// Show the scene for the job that has just been started.
pub fn start(app: &mut App, name: &str) {
    let mut usual = [0.0; N];
    let known = app.state.get("forge_times").and_then(|v| v.as_array()).filter(|a| a.len() == N).cloned();
    for i in 0..N { usual[i] = known.as_ref().and_then(|a| a[i].as_f64()).map(|x| x as f32).filter(|x| x.is_finite()).unwrap_or(STAGES[i].2).clamp(0.3, 600.0); }
    if let Some(id) = app.ctx.memory(|m| m.focused()) { app.ctx.memory_mut(|m| m.surrender_focus(id)); }
    app.ext.forge = Some(Forge { name: name.into(), stage: 0, share: None, stage_time: 0.0, times: [0.0; N], usual, eased: 0.0, shown: 0.0,
        done: None, ready: None, leaving: false, fade: 0.0, clock: 0.0, seen: None });
}

/// The seed is made: the sword finishes its way out, then the end screen shows `text`. When the
/// user has hidden the scene, the usual toast stays instead.
pub fn finished(app: &mut App, text: String) {
    let Some(f) = &mut app.ext.forge else { return };
    let times: Vec<f32> = f.times.iter().map(|t| (t * 100.0).round() / 100.0).collect();
    if f.leaving { app.ext.forge = None; } else { f.done = Some(text); app.toast = None; }
    app.write_state("forge_times", serde_json::json!(times));
}

/// Seconds since the last picture: a scene follows the clock, however late the pictures come.
pub(super) fn real_time(ctx: &egui::Context, seen: &mut Option<f64>) -> f32 {
    let now = ctx.input(|i| i.time);
    (now - seen.replace(now).unwrap_or(now)).max(0.0) as f32
}

impl Forge {
    /// Nothing of the page is seen under the scene.
    pub fn covers(&self) -> bool { !self.leaving && self.fade >= 1.0 }

    /// A progress message of the job.
    pub fn step(&mut self, message: &str) {
        let Some(s) = STAGES.iter().position(|(words, _, _)| words.iter().any(|w| message.starts_with(w))) else { return };
        if s > self.stage { self.stage = s; self.stage_time = 0.0; self.share = None; }
        if s == self.stage { if let Some(x) = share_of(message) { self.share = Some(self.share.unwrap_or(0.0).max(x)); } }
    }
    /// The job failed: the scene goes away, the notice of the page says why.
    pub fn failed(&mut self) { if self.done.is_none() { self.leaving = true; } }

    /// Share of the whole work behind us; never says it is over before the job does.
    fn target(&self) -> f32 {
        if self.done.is_some() { return 1.0; }
        let within = self.share.unwrap_or_else(|| 0.9 * (1.0 - (-1.6 * self.stage_time / self.usual[self.stage]).exp()));
        let before: f32 = self.usual[..self.stage].iter().sum();
        0.96 * (before + self.usual[self.stage] * within.clamp(0.0, 1.0)) / self.usual.iter().sum::<f32>()
    }

    fn advance(&mut self, dt: f32) {
        self.clock += dt;
        if self.done.is_none() { self.stage_time += dt; self.times[self.stage] += dt; }
        self.fade = if self.leaving { self.fade - dt / 0.35 } else { (self.fade + dt / 0.6).min(1.0) };
        // Two filters in a row: neither the place nor the speed of the sword ever jumps.
        let rate = if self.done.is_some() { 6.0 } else { 1.6 };
        let k = 1.0 - (-dt * rate).exp();
        self.eased += (self.target() - self.eased) * k;
        self.shown += (self.eased - self.shown) * k;
        match &mut self.ready { Some(r) => *r += dt * PACE, None => if self.done.is_some() && self.shown > 0.985 { self.ready = Some(0.0) } }
    }
}

/// « Reading maps: 21/90 » -> 0.23.
fn share_of(message: &str) -> Option<f32> {
    let (a, b) = message.rsplit_once('/')?;
    let n: f32 = b.trim().parse().ok()?;
    let i: f32 = a.rsplit(' ').next()?.parse().ok()?;
    (n > 0.0).then(|| (i / n).clamp(0.0, 1.0))
}

// ------------------------------------------------------------------ drawing helpers
/// A light: adds to what is under it (alpha 0 in premultiplied colours).
pub(super) fn light(c: [f32; 3], a: f32) -> Color32 {
    let v = |x: f32| (x * a.clamp(0.0, 1.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(v(c[0]), v(c[1]), v(c[2]), 0)
}
pub(super) fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
pub(super) fn hash(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    x = (x ^ (x >> 15)).wrapping_mul(0x2C1B_3C6D);
    x = (x ^ (x >> 12)).wrapping_mul(0x297A_2D39);
    ((x ^ (x >> 15)) & 0xFFFF) as f32 / 65535.0
}
pub(super) const FULL: Rect = Rect { min: Pos2::ZERO, max: Pos2 { x: 1.0, y: 1.0 } };
fn glow(p: &Painter, art: &Art, c: Pos2, half: Vec2, color: Color32) { halo(p, &art.soft, c, half, color); }
pub(super) fn halo(p: &Painter, soft: &TextureHandle, c: Pos2, half: Vec2, color: Color32) { p.image(soft.id(), Rect::from_center_size(c, half * 2.0), FULL, color); }

pub(super) fn picture(ctx: &egui::Context, name: &str, data: &[u8]) -> TextureHandle {
    let img = image::load_from_memory(data).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1));
    ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()), egui::TextureOptions::LINEAR)
}

/// A round soft light, white on black.
pub(super) fn soft(ctx: &egui::Context) -> TextureHandle {
    let id = egui::Id::new("forge-soft");
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) { return t; }
    const S: usize = 128;
    let mut soft = egui::ColorImage::filled([S, S], Color32::BLACK);
    for y in 0..S { for x in 0..S {
        let (u, v) = ((x as f32 + 0.5) / S as f32 * 2.0 - 1.0, (y as f32 + 0.5) / S as f32 * 2.0 - 1.0);
        let r = (u * u + v * v).sqrt().min(1.0);
        let g = ((-4.5 * r * r).exp() * (1.0 - r * r) * 255.0) as u8;
        soft.pixels[y * S + x] = Color32::from_rgb(g, g, g);
    } }
    let t = ctx.load_texture("forge-soft", soft, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

fn art(ctx: &egui::Context) -> Art {
    let id = egui::Id::new("forge-art");
    if let Some(a) = ctx.data(|d| d.get_temp::<Art>(id)) { return a; }
    let a = Art {
        glade: picture(ctx, "forge-glade", include_bytes!("../../assets/forge/glade.jpg")),
        sword: picture(ctx, "forge-sword", include_bytes!("../../assets/forge/sword.png")),
        aura: picture(ctx, "forge-aura", include_bytes!("../../assets/forge/aura.png")),
        soft: soft(ctx),
    };
    ctx.data_mut(|d| d.insert_temp(id, a.clone()));
    a
}

/// Where the camera of the picture sees a point (1 unit = 100 px in the plane of the sword).
fn seen(x: f32, y: f32, z: f32) -> Vec2 { let s = 16.0 / (16.0 + y); vec2(x * s, -((z - 5.0) * s + 5.0)) * 100.0 }

/// A petal of light: a leaf from `root`, pointing along `dir` (radians), `open` = how far it is unfolded.
fn petal(p: &Painter, root: Pos2, dir: f32, long: f32, wide: f32, open: f32, tones: [[f32; 3]; 3], a: f32) {
    let (d, n) = (vec2(dir.cos(), dir.sin()), vec2(-dir.sin(), dir.cos()));
    let tone = |c: [f32; 3], a: f32| Color32::from_rgba_unmultiplied((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, (a * 255.0) as u8);
    const M: usize = 18;
    let edge = |u: f32| wide * open * (u.powf(0.75) * PI).sin().max(0.0).powf(0.9);
    let mut m = Mesh::default();
    for i in 0..=M {
        let u = i as f32 / M as f32;
        let c = root + d * long * u;
        // Lit half, shaded half, bright at the heart.
        for (side, t) in [(-1.0, tones[1]), (0.0, tones[0]), (0.0, tones[0]), (1.0, tones[2])] { m.colored_vertex(c + n * edge(u) * side, tone(t, a * (0.98 - 0.25 * u))); }
        if i > 0 { let b = i as u32 * 4; for s in [0, 2] { m.add_triangle(b - 4 + s, b - 3 + s, b + s); m.add_triangle(b - 3 + s, b + s, b + 1 + s); } }
    }
    p.add(Shape::mesh(m));
    let mut line: Vec<Pos2> = (0..=M).map(|i| { let u = i as f32 / M as f32; root + d * long * u + n * edge(u) }).collect();
    line.extend((0..M).rev().map(|i| { let u = i as f32 / M as f32; root + d * long * u - n * edge(u) }));
    p.add(Shape::closed_line(line, Stroke::new((long * 0.011).max(1.0), tone([1.0, 0.97, 0.80], 0.8 * a))));
    p.line_segment([root + d * long * 0.12, root + d * long * 0.86], Stroke::new((long * 0.009).max(1.0), tone([1.0, 0.97, 0.80], 0.55 * a)));
}

// ------------------------------------------------------------------ the scene
pub fn ui(app: &mut App, ctx: &egui::Context) {
    let Some(f) = &mut app.ext.forge else { return };
    let dt = real_time(ctx, &mut f.seen);
    f.advance(dt);
    if f.leaving && f.fade <= 0.0 {
        // Hidden during the work: kept silent until the job ends, for the usual times.
        f.fade = 0.0;
        if app.job.is_none() { app.ext.forge = None; }
        return;
    }
    ctx.request_repaint();
    let full = ctx.content_rect();
    let art = art(ctx);
    let mut close = false;
    egui::Area::new(egui::Id::new("forge")).order(egui::Order::Foreground).fixed_pos(full.min).constrain(false).show(ctx, |ui| {
        ui.set_opacity(smooth(0.0, 1.0, f.fade));
        let anywhere = ui.allocate_rect(full, egui::Sense::click_and_drag());
        scene(f, &art, ui.painter(), full);
        // The seed is there: a click anywhere or Enter goes on, without waiting for the end of the scene.
        let over = f.ready.is_some() && (anywhere.clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)));
        close = words(f, ui, full) || over;
    });
    if close || (f.fade > 0.5 && ctx.input(|i| i.key_pressed(egui::Key::Escape))) { f.leaving = true; }
}

fn scene(f: &Forge, art: &Art, p: &Painter, full: Rect) {
    let k = full.height() / 800.0;
    let t = f.clock;
    let r = f.ready.unwrap_or(0.0);
    let free = f.ready.is_some();
    let end = smooth(0.25, 2.3, r);
    let rise = f.shown.clamp(0.0, 1.0);
    let slot = pos2(full.center().x, full.top() + (SLOT_Y + TILT * end) * k);
    let at = |v: Vec2| slot + v * k;

    p.rect_filled(full, 0.0, st::BG);
    p.image(art.glade.id(), Rect::from_min_max(at(vec2(-960.0, -940.0)), at(vec2(960.0, 160.0))), FULL, Color32::WHITE);
    // Very wide windows: the picture melts into the night.
    let half = 960.0 * k;
    if full.width() / 2.0 > half - 1.0 { for sg in [-1.0f32, 1.0] {
        let (a, b) = (slot.x + sg * half * 0.6, slot.x + sg * (half + 1.0));
        shade(p, [pos2(a, full.top()), pos2(b, full.top()), pos2(a, full.bottom()), pos2(b, full.bottom())], [st::alpha(st::BG, 0.0), st::BG, st::alpha(st::BG, 0.0), st::BG]);
    } }

    let power = 0.25 + 0.75 * rise;
    let beat = 0.88 + 0.12 * (t * 1.9).sin();
    // Light on the stump, then the ring of the terrace that fills up on both sides.
    glow(p, art, at(vec2(0.0, 20.0)), vec2(330.0, 110.0) * k, light(MAGIC, 0.30 * power * beat));
    let point = |u: f32, sg: f32| { let a = u * PI; at(seen(sg * a.sin() * 2.56, -a.cos() * 2.56, -0.632)) };
    let lit = rise.max(0.004);
    for sg in [-1.0f32, 1.0] {
        let n = 72;
        for i in 0..n {
            let (u, v) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
            // Behind the stump.
            if u > 0.5 && (u * PI).sin() * 2.56 < 1.32 { continue; }
            // Not reached yet: the metal stays dark.
            if v > lit { p.line_segment([point(u.max(lit), sg), point(v, sg)], Stroke::new(13.0 * k, Color32::from_black_alpha(125))); }
            if u >= lit { continue; }
            let (a, b) = (point(u, sg), point(v.min(lit), sg));
            for (w, s) in [(16.0, 0.09), (8.0, 0.18), (2.6, 0.9)] { p.line_segment([a, b], Stroke::new(w * k, light(MAGIC, s * beat))); }
        }
        if lit < 0.80 { glow(p, art, point(lit, sg), vec2(26.0, 20.0) * k, light([0.85, 1.0, 0.85], 0.9)); }
    }

    // Shaft of light out of the slot.
    let tall = (240.0 + 330.0 * rise) * k;
    for (w0, w1, s) in [(26.0, 150.0, 0.20), (20.0, 74.0, 0.26)] {
        let a = s * power * beat * (1.0 - 0.6 * end);
        let (x, y) = (slot.x, slot.y);
        for sg in [-1.0f32, 1.0] {
            shade(p, [pos2(x, y), pos2(x + sg * w0 * k, y), pos2(x, y - tall), pos2(x + sg * w1 * k, y - tall)], [light(MAGIC, a), light(MAGIC, 0.0), light(MAGIC, 0.0), light(MAGIC, 0.0)]);
        }
    }

    // Rays and flower behind the sword.
    let heart = pos2(full.center().x, full.top() + 262.0 * k);
    if free { flower(p, art, heart, k, r, t); }

    // The sword: held by the wood, then free and floating.
    let bob = 5.0 * (t * 1.3).sin() * smooth(1.8, 3.2, r);
    let tip = slot.y + (DEPTH * (1.0 - rise) * if free { 1.0 - smooth(0.0, 0.8, r) } else { 1.0 } - LIFT * end + bob) * k;
    let body = Rect::from_min_max(pos2(slot.x - 130.0 * k, tip - 470.0 * k), pos2(slot.x + 130.0 * k, tip + 10.0 * k));
    let stone = if free { full.bottom() } else { slot.y + k };
    aura(p, art, body.expand2(vec2(60.0, 60.0) * k), if free { full.bottom() + 90.0 * k } else { slot.y }, k, light(MAGIC, (0.35 + 0.55 * rise) * beat * (1.0 - 0.35 * end)));
    let cut = Rect::from_min_max(full.min, pos2(full.right(), stone)).intersect(p.clip_rect());
    let blade = p.with_clip_rect(cut);
    blade.image(art.sword.id(), body, FULL, Color32::WHITE);
    // A gleam runs along the steel from time to time.
    let g = (t / 3.4).fract() * 1.9;
    if g < 1.0 {
        let y = tip - (20.0 + 270.0 * g) * k;
        let a = (g * PI).sin() * 0.85;
        let (w, h, tilt) = (12.0 * k, 26.0 * k, 7.0 * k);
        shade(&blade, [pos2(slot.x - w, y + tilt - h), pos2(slot.x + w, y - tilt - h), pos2(slot.x - w, y + tilt), pos2(slot.x + w, y - tilt)], [light([1.0; 3], 0.0), light([1.0; 3], 0.0), light([1.0; 3], a), light([1.0; 3], a)]);
        shade(&blade, [pos2(slot.x - w, y + tilt), pos2(slot.x + w, y - tilt), pos2(slot.x - w, y + tilt + h), pos2(slot.x + w, y - tilt + h)], [light([1.0; 3], a), light([1.0; 3], a), light([1.0; 3], 0.0), light([1.0; 3], 0.0)]);
    }
    // Where steel meets wood.
    if !free { glow(p, art, slot, vec2(70.0, 16.0) * k, light([0.8, 1.0, 0.85], 0.75 * beat * power)); }

    // Sparks winding up around the blade.
    let count = 34 + (56.0 * rise) as u32;
    for i in 0..count {
        let life = 3.2 + 3.6 * hash(i, 1);
        let u = (t / life + hash(i, 2)).fract();
        let turn = TAU * (hash(i, 3) + u * (0.5 + 0.7 * hash(i, 4)));
        let wide = (24.0 + 170.0 * hash(i, 5)) * (0.45 + 0.55 * u);
        let pos = at(vec2(turn.cos() * wide, 26.0 * turn.sin() * (1.0 - u) - (30.0 + 430.0 * hash(i, 6)) * u.powf(0.85)));
        let a = (u * PI).sin() * (0.55 + 0.45 * (t * (3.0 + 4.0 * hash(i, 7)) + i as f32).sin()) * (0.65 + 0.35 * turn.sin());
        let size = (1.1 + 1.9 * hash(i, 8)) * k;
        let c = if i % 4 == 0 { WARM } else { MAGIC };
        glow(p, art, pos, Vec2::splat(size * 5.5), light(c, a * 0.75));
        p.circle_filled(pos, size * 0.62, light([0.95, 1.0, 0.92], a));
    }

    // The blade comes out: a flash and two rings on the floor.
    if free && r < 1.6 {
        for (late, s) in [(0.0, 1.0), (0.18, 0.6)] {
            let u = ((r - late) / 1.2).clamp(0.0, 1.0);
            if u <= 0.0 || u >= 1.0 { continue; }
            let q = 1.0 - (1.0 - u).powi(3);
            let pts: Vec<Pos2> = (0..=80).map(|i| { let a = i as f32 / 80.0 * TAU; at(seen(a.cos() * (0.4 + 6.5 * q), a.sin() * (0.4 + 6.5 * q), 0.0)) }).collect();
            for (w, l) in [(20.0, 0.12), (5.0, 0.5)] { p.add(Shape::line(pts.clone(), Stroke::new(w * k * (1.0 - 0.6 * u), light(MAGIC, l * s * (1.0 - u))))); }
        }
        let flash = (1.0 - r / 0.9).clamp(0.0, 1.0).powi(2);
        glow(p, art, slot - vec2(0.0, 120.0 * k), vec2(900.0, 700.0) * k, light([0.85, 1.0, 0.85], 0.9 * flash));
    }
}

pub(super) fn shade(p: &Painter, q: [Pos2; 4], c: [Color32; 4]) {
    let mut m = Mesh::default();
    for i in 0..4 { m.colored_vertex(q[i], c[i]); }
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 2, 3);
    p.add(Shape::mesh(m));
}

/// The blurred shape of the sword as light; it dies away towards the stump at `floor`.
fn aura(p: &Painter, art: &Art, r: Rect, floor: f32, k: f32, color: Color32) {
    let mut m = Mesh::with_texture(art.aura.id());
    let n = 24;
    for i in 0..=n {
        let v = i as f32 / n as f32;
        let y = r.top() + r.height() * v;
        let c = color.gamma_multiply(((floor + 8.0 * k - y) / (80.0 * k)).clamp(0.0, 1.0));
        for (x, u) in [(r.left(), 0.0), (r.right(), 1.0)] { m.vertices.push(egui::epaint::Vertex { pos: pos2(x, y), uv: pos2(u, v), color: c }); }
        if i > 0 { let b = i as u32 * 2; m.add_triangle(b - 2, b - 1, b); m.add_triangle(b - 1, b, b + 1); }
    }
    p.add(Shape::mesh(m));
}

/// Rays of warm light turning slowly around `c`.
pub(super) fn rays(p: &Painter, c: Pos2, k: f32, t: f32, joined: f32) {
    let mut m = Mesh::default();
    let n = 14;
    for i in 0..n {
        let a = i as f32 / n as f32 * TAU + t * 0.09;
        let w = 0.075 + 0.05 * (t * 0.7 + i as f32 * 2.1).sin();
        let long = (560.0 + 130.0 * (t * 0.5 + i as f32 * 1.7).sin()) * k * (0.5 + 0.5 * joined);
        let b = m.vertices.len() as u32;
        m.colored_vertex(c, light(WARM, 0.34 * joined));
        for d in [-w, 0.0, w] { m.colored_vertex(c + vec2((a + d).cos(), (a + d).sin()) * if d == 0.0 { long } else { long * 0.92 }, light(WARM, 0.0)); }
        m.add_triangle(b, b + 1, b + 2);
        m.add_triangle(b, b + 2, b + 3);
    }
    p.add(Shape::mesh(m));
}

/// The end scene is told in its own seconds, this many for a real one: the player waits for nothing any more.
const PACE: f32 = 1.5;
/// When the button comes, long before the flower is whole.
const BUTTON: f32 = 0.3;
/// Seconds after the blade is out when the petals meet.
const MEET: f32 = 2.35;

fn flower(p: &Painter, art: &Art, c: Pos2, k: f32, r: f32, t: f32) {
    let joined = smooth(MEET - 0.1, MEET + 0.5, r);
    if joined > 0.0 {
        rays(p, c, k, t, joined);
        glow(p, art, c, vec2(430.0, 400.0) * k, light(WARM, (0.48 + 0.06 * (t * 1.6).sin()) * joined));
    }
    // Two rounds of petals spin in from the forest and close on the heart.
    for (round, count, long, wide, tones) in [
        (0, 8, 176.0, 34.0, [[0.99, 0.84, 0.42], [0.90, 0.62, 0.20], [0.66, 0.40, 0.10]]),
        (1, 8, 112.0, 24.0, [[0.86, 0.98, 0.66], [0.46, 0.80, 0.46], [0.22, 0.54, 0.32]]),
    ] {
        for i in 0..count {
            let u = ((r - 0.70 - 0.05 * i as f32 - 0.16 * round as f32) / (MEET - 1.21)).clamp(0.0, 1.0);
            if u <= 0.0 { continue; }
            let e = 1.0 - (1.0 - u).powi(3);
            let turn = (i as f32 + 0.5 * round as f32) / count as f32 * TAU - PI / 2.0 + t * 0.05 * if round == 0 { 1.0 } else { -1.0 };
            let far = (1.0 - e) * 640.0 * k;
            let way = turn - (1.0 - e) * 2.4;
            let root = c + vec2(way.cos(), way.sin()) * (far + 16.0 * k);
            let breath = 1.0 + 0.025 * (t * 1.4 + i as f32 * 0.8).sin();
            if u < 1.0 { glow(p, art, root, Vec2::splat(90.0 * k), light(WARM, 0.35 * (u * PI).sin())); }
            petal(p, root, turn - (1.0 - e) * 3.4, long * k * breath, wide * k, 0.25 + 0.75 * e, tones, smooth(0.0, 0.35, u));
        }
    }
    let flash = if r > MEET { (1.0 - (r - MEET) / 0.9).clamp(0.0, 1.0).powi(2) } else { smooth(MEET - 0.12, MEET, r) };
    if flash > 0.0 { glow(p, art, c, vec2(900.0, 760.0) * k, light([1.0, 0.93, 0.72], flash)); }
}

pub(super) fn centred(p: &Painter, at: Pos2, text: &str, font: egui::FontId, color: Color32, a: f32) {
    let g = p.layout(text.into(), font, Color32::PLACEHOLDER, p.clip_rect().width() * 0.9);
    let o = at - g.size() / 2.0;
    p.galley(o + vec2(0.0, 2.0), g.clone(), Color32::from_black_alpha((170.0 * a) as u8));
    p.galley(o, g, st::alpha(color, a));
}

/// Texts and button; true when the user leaves the scene.
fn words(f: &Forge, ui: &mut egui::Ui, full: Rect) -> bool {
    let k = full.height() / 800.0;
    let x = full.center().x;
    let y = |v: f32| full.top() + v * k;
    let r = f.ready.unwrap_or(0.0);
    let work = 1.0 - smooth(0.0, 0.5, r);
    if work > 0.0 {
        let p = ui.painter();
        shade(p, [full.left_top(), full.right_top(), pos2(full.left(), y(190.0)), pos2(full.right(), y(190.0))], [st::alpha(st::BG, 0.85 * work), st::alpha(st::BG, 0.85 * work), Color32::TRANSPARENT, Color32::TRANSPARENT]);
        let new = if f.stage == 0 { 1.0 } else { smooth(0.0, 0.5, f.stage_time) };
        centred(p, pos2(x, y(52.0)), &f.name, st::semi(14.0 * k), st::MUTED, work);
        centred(p, pos2(x, y(88.0) + 8.0 * (1.0 - new)), i18n::t(STAGES[f.stage].1), st::title(29.0 * k), st::TEXT, work * new);
    }
    let shown = smooth(BUTTON, BUTTON + 0.6, r);
    if shown > 0.0 {
        let p = ui.painter();
        shade(p, [pos2(full.left(), y(430.0)), pos2(full.right(), y(430.0)), pos2(full.left(), y(640.0)), pos2(full.right(), y(640.0))], [Color32::TRANSPARENT, Color32::TRANSPARENT, st::alpha(st::BG, 0.86 * shown), st::alpha(st::BG, 0.86 * shown)]);
        p.rect_filled(Rect::from_min_max(pos2(full.left(), y(640.0)), full.max), 0.0, st::alpha(st::BG, 0.86 * shown));
        centred(p, pos2(x, y(574.0) + 16.0 * (1.0 - shown)), tr!("La seed est prête, bon jeu !", "The seed is ready, have fun!"), st::title(46.0 * k), st::GOLD_LIGHT, shown);
        let later = shown;
        centred(p, pos2(x, y(630.0)), f.done.as_deref().unwrap_or(""), st::text(15.0 * k), st::TEXT, later);
        if later > 0.0 {
            let b = Rect::from_center_size(pos2(x, y(696.0)), vec2(220.0, 52.0));
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(b).layout(egui::Layout::top_down(egui::Align::Center)));
            u.set_opacity(ui.opacity() * later);
            return st::wide_button_h(&mut u, tr!("Continuer", "Continue"), true, 52.0).clicked();
        }
        return false;
    }
    if f.done.is_none() {
        let b = Rect::from_min_max(full.right_bottom() - vec2(130.0, 62.0), full.right_bottom() - vec2(28.0, 26.0));
        let mut u = ui.new_child(egui::UiBuilder::new().max_rect(b).layout(egui::Layout::right_to_left(egui::Align::Center)));
        return st::pill(&mut u, st::Btn::Ghost, tr!("Masquer", "Hide"), true).on_hover_text(tr!("La création continue, tu peux te servir de la Toolbox en attendant", "The work goes on, you can use the Toolbox in the meantime")).clicked();
    }
    false
}

/// Developer aid (OOT_TOOLBOX_FORGE=<seconds>): the scene over a made-up job with the messages of a real one.
pub fn rehearse(app: &mut App, seconds: f32) {
    app.run_job(move |pr| {
        let wait = |s: f32| std::thread::sleep(std::time::Duration::from_secs_f32(s * seconds));
        pr.report("Lecture du jeu…"); wait(0.03);
        pr.report("Reading the remake logic…");
        for i in 1..=10 { pr.report(&format!("Reading maps: {}/200", i * 20)); wait(0.015); }
        pr.report("Glitchless placement and independent check…"); wait(0.15);
        for i in 0..20 { pr.report(&format!("Composition : {i}")); wait(0.01); }
        pr.report("Save Warp button in the pause menu…"); wait(0.07);
        for i in 1..=40 { pr.report(&format!("Compression des fichiers : {}/800", i * 20)); wait(0.0095); }
        pr.report("Création de la partie…"); wait(0.02);
        Ok(())
    }, |app, _| finished(app, installed_text(tr!("Seed d'essai", "Trial seed"))));
    start(app, tr!("Seed d'essai", "Trial seed"));
}

pub fn installed_text(name: &str) -> String { trf!("« {name} » est installée. Commence une nouvelle sauvegarde dans le jeu.", "“{name}” is installed. Start a new save in the game.") }

#[cfg(test)]
mod tests {
    use super::*;
    fn forge() -> Forge {
        let mut usual = [0.0; N];
        for i in 0..N { usual[i] = STAGES[i].2; }
        Forge { name: String::new(), stage: 0, share: None, stage_time: 0.0, times: [0.0; N], usual, eased: 0.0, shown: 0.0, done: None, ready: None, leaving: false, fade: 0.0, clock: 0.0, seen: None }
    }

    #[test]
    fn sword_only_goes_up_and_never_announces_too_early() {
        let mut f = forge();
        let (mut last, mut speed) = (0.0f32, 0.0f32);
        let mut run = |f: &mut Forge, seconds: f32| for _ in 0..(seconds * 60.0) as usize {
            f.advance(1.0 / 60.0);
            assert!(f.shown >= last - 1e-6, "the sword went down: {last} -> {}", f.shown);
            assert!((f.shown - last - speed).abs() < 0.002, "jump at {}", f.shown);
            speed = f.shown - last;
            last = f.shown;
        };
        // Messages out of order (« Building … » comes back late) and a step far longer than usual.
        for m in ["Lecture du jeu…", "Reading maps: 21/90", "Reading maps: 81/90", "Glitchless placement and independent check…", "Beatable seed found (attempt 1, 12 spheres).",
            "Composition : A", "Opening the way to Hyrule and fixing collision…", "Building souls: items, tables, flags and texts…", "Compression des fichiers : 10/400"] { f.step(m); run(&mut f, 1.5); }
        assert_eq!(f.stage, 5);
        run(&mut f, 300.0);
        assert!(f.ready.is_none() && f.shown < 0.97);
        f.step("Création de la partie…");
        run(&mut f, 300.0);
        assert!(f.ready.is_none() && f.shown < 0.97, "ready before the job said so");
        f.done = Some(String::new());
        run(&mut f, 4.0);
        assert!(f.ready.is_some());
    }

    #[test]
    fn shares_are_read_from_messages() {
        assert_eq!(share_of("Reading maps: 45/90"), Some(0.5));
        assert_eq!(share_of("Compression des fichiers : 3/12"), Some(0.25));
        assert_eq!(share_of("Composition : a/b"), None);
        assert_eq!(share_of("Lecture du jeu…"), None);
    }
}
