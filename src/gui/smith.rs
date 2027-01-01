//! The mountain smith, over the whole window while another game is put in place (Parties) or while
//! the Archipelago files are made. He strikes until the work is done; the next blow frees the medal
//! of the game. The smith (an ibex), his forge and the medal are original designs (renders in
//! assets/smith, sources in tools/smith); blows, sparks and light are drawn here.
use crate::i18n;
use super::app::{App, NoticeKind};
use super::forge::{centred, halo, hash, light, picture, rays, real_time, shade, smooth, soft, FULL, WARM};
use super::style as st;
use egui::{pos2, vec2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2};
use std::f32::consts::{PI, TAU};

/// One blow every BEAT seconds; the first one comes sooner.
const BEAT: f32 = 1.05;
const EARLY: f32 = 0.40;
/// Blows seen at least, even when the work takes no time.
const BLOWS: u32 = 2;
/// A chosen game leaves by itself this long after the last blow.
const STAY: f32 = 2.7;
/// Where the hammer meets the anvil (scene units, ground at 0).
const HIT: (f32, f32) = (0.90, 1.65);
/// Size of the smith on an 800 px high window: pixels per unit; height of the ground.
const UNIT: f32 = 125.0;
const GROUND: f32 = 690.0;

/// Words that open a progress message -> what the scene says.
const STEPS: [(&str, &str); 9] = [
    ("Je range", "Le forgeron prépare ta partie…"), ("Installation du mod", "Installation du mod de confort…"), ("Mise à jour du profil", "Réglage de Longshot…"),
    ("Fabrication", "Le forgeron prépare tes fichiers…"), ("Lecture du jeu", "Lecture du jeu…"), ("Reading", "Exploration d'Hyrule…"),
    ("Essai de tes", "Essai de tes réglages…"), ("Catalogue", "Assemblage de l'apworld…"), ("Compress", "Installation du mod de confort…"),
];

#[derive(Clone)]
struct Art { cave: TextureHandle, body: TextureHandle, upper: TextureHandle, fore: TextureHandle, anvil: TextureHandle, medal: TextureHandle, soft: TextureHandle }

pub struct Smith {
    name: String,
    /// Icon struck on the medal: a game kind.
    kind: &'static str,
    /// The end screen waits for « Continuer » (files to send), or leaves by itself.
    waits: bool,
    step: &'static str,
    step_time: f32,
    done: Option<(String, String)>,
    ready: Option<f32>,
    leaving: bool,
    fade: f32,
    clock: f32,
    seen: Option<f64>,
}

fn start(app: &mut App, name: &str, kind: &'static str, waits: bool, step: &'static str) {
    if app.job.is_none() { return; }
    if let Some(id) = app.ctx.memory(|m| m.focused()) { app.ctx.memory_mut(|m| m.surrender_focus(id)); }
    app.ext.smith = Some(Smith { name: name.into(), kind, waits, step, step_time: 1.0, done: None, ready: None, leaving: false, fade: 0.0, clock: 0.0, seen: None });
}
pub fn start_party(app: &mut App, name: &str, kind: &'static str) { start(app, name, kind, false, STEPS[0].1); }
pub fn start_files(app: &mut App, name: &str) { start(app, name, "Archipelago", true, STEPS[3].1); }

/// The work is done. When the user has hidden the scene, the usual toast stays instead.
fn finished(app: &mut App, title: &str, text: String) {
    let Some(f) = &mut app.ext.smith else { return };
    if f.leaving { app.ext.smith = None; } else { f.done = Some((title.into(), text)); app.toast = None; }
}
pub fn party_ready(app: &mut App, name: &str) {
    // Something went wrong while opening it: the notice of the page speaks instead.
    if app.notices.iter().any(|n| n.kind == NoticeKind::Error) || app.dialog.is_some() { if let Some(f) = &mut app.ext.smith { f.failed(); } return; }
    finished(app, tr!("La partie est prête !", "The playthrough is ready!"), trf!("« {name} » est active. Tu peux lancer le jeu.", "“{name}” is active. You can launch the game."));
}
pub fn files_ready(app: &mut App, player: &str, folder: &std::path::Path, doubt: bool) {
    let mut text = trf!("Envoie {player}.yaml et oot_remake.apworld à l'hôte. Ils sont dans « Archipelago games\\{} ».\nUne fois la partie en ligne, télécharge ton patch (.aprmk) sur sa page et ajoute-le ici.", "Send {player}.yaml and oot_remake.apworld to the host. They are in “Archipelago games\\{}”.\nOnce the room is online, download your patch (.aprmk) from its page and add it here.", crate::fsutil::name_of(folder));
    if doubt { text.push_str(tr!("\nAttention : lis d'abord l'avertissement affiché dans Parties.", "\nWarning: first read the message shown in Playthroughs.")); }
    finished(app, tr!("Les fichiers sont prêts !", "The files are ready!"), text);
}

impl Smith {
    pub fn covers(&self) -> bool { !self.leaving && self.fade >= 1.0 }
    pub fn step(&mut self, message: &str) {
        if let Some((_, say)) = STEPS.iter().find(|(w, _)| message.starts_with(w)) { if *say != self.step { self.step = say; self.step_time = 0.0; } }
    }
    pub fn failed(&mut self) { if self.done.is_none() { self.leaving = true; } }

    /// (blows given, seconds since the last one or before the first: how far in the beat).
    fn beat(&self) -> (u32, f32) { let t = self.clock + BEAT - EARLY - 0.35; let n = (t / BEAT).floor(); (n.max(0.0) as u32, t - n * BEAT) }

    fn advance(&mut self, dt: f32) {
        let before = self.beat().0;
        self.clock += dt;
        self.step_time += dt;
        self.fade = if self.leaving { self.fade - dt / 0.3 } else { (self.fade + dt / 0.35).min(1.0) };
        let now = self.beat().0;
        match &mut self.ready {
            Some(r) => { *r += dt; if !self.waits && *r > STAY { self.leaving = true; } }
            None => if self.done.is_some() && now > before && now >= BLOWS { self.ready = Some(0.0); }
        }
    }

    /// 0 = hammer on the anvil, 1 = raised; for the upper arm, then the forearm that follows it.
    fn swing(&self) -> (f32, f32) {
        if let Some(r) = self.ready { return (smooth(0.15, 1.1, r), smooth(0.25, 1.2, r)); }
        let t = self.beat().1;
        let hit = BEAT - 0.17;
        if t < hit { (smooth(0.07, 0.70, t), smooth(0.05, 0.76, t)) } else { let u = (t - hit) / 0.17; (1.0 - u * u, 1.0 - u * u * u) }
    }
}

fn art(ctx: &egui::Context) -> Art {
    let id = egui::Id::new("smith-art");
    if let Some(a) = ctx.data(|d| d.get_temp::<Art>(id)) { return a; }
    let a = Art {
        cave: picture(ctx, "smith-cave", include_bytes!("../../assets/smith/cave.jpg")),
        body: picture(ctx, "smith-body", include_bytes!("../../assets/smith/body.png")),
        upper: picture(ctx, "smith-upper", include_bytes!("../../assets/smith/upper.png")),
        fore: picture(ctx, "smith-fore", include_bytes!("../../assets/smith/fore.png")),
        anvil: picture(ctx, "smith-anvil", include_bytes!("../../assets/smith/anvil.png")),
        medal: picture(ctx, "smith-medal", include_bytes!("../../assets/smith/medal.png")),
        soft: soft(ctx),
    };
    ctx.data_mut(|d| d.insert_temp(id, a.clone()));
    a
}

pub fn ui(app: &mut App, ctx: &egui::Context) {
    let Some(f) = &mut app.ext.smith else { return };
    let dt = real_time(ctx, &mut f.seen);
    f.advance(dt);
    if f.leaving && f.fade <= 0.0 {
        f.fade = 0.0;
        if app.job.is_none() { app.ext.smith = None; }
        return;
    }
    ctx.request_repaint();
    let full = ctx.content_rect();
    let art = art(ctx);
    let mut close = false;
    egui::Area::new(egui::Id::new("smith")).order(egui::Order::Foreground).fixed_pos(full.min).constrain(false).show(ctx, |ui| {
        ui.set_opacity(smooth(0.0, 1.0, f.fade));
        let anywhere = ui.allocate_rect(full, egui::Sense::click_and_drag());
        scene(f, &art, ui, full);
        // Nothing to read twice on a chosen game: any click goes on.
        close = words(f, ui, full) || (f.ready.is_some() && !f.waits && anywhere.clicked());
    });
    if close || (f.fade > 0.5 && ctx.input(|i| i.key_pressed(egui::Key::Escape))) { f.leaving = true; }
}

fn turn(x: f32, z: f32, a: f32) -> (f32, f32) { (x * a.cos() - z * a.sin(), x * a.sin() + z * a.cos()) }

/// Directions (degrees) of the upper arm and of the forearm with its hammer. The elbow rises in front
/// of him and stays half bent: the forearm never folds back through the arm.
fn arm(up: f32, up2: f32) -> (f32, f32) { (-67.8 + 68.0 * up, -4.6 + 77.0 * up2) }

fn scene(f: &Smith, art: &Art, ui: &egui::Ui, full: Rect) {
    let p = ui.painter();
    let k = full.height() / 800.0;
    let t = f.clock;
    let r = f.ready.unwrap_or(0.0);
    let (blows, since) = f.beat();
    let since = if blows == 0 { 9.0 } else if f.ready.is_some() { r } else { since };
    let shock = (-since * 7.0).exp();
    let quake = vec2(0.0, 2.2 * shock * (since * 60.0).cos()) * k;
    let base = pos2(full.center().x + 20.0 * k, full.top() + GROUND * k) + quake;
    let at = |x: f32, z: f32| base + vec2(x, -z) * UNIT * k;

    p.rect_filled(full, 0.0, st::BG);
    let ground = pos2(full.center().x, full.top() + GROUND * k) + quake;
    p.image(art.cave.id(), Rect::from_min_max(ground + vec2(-960.0, -770.0) * k, ground + vec2(960.0, 110.0) * k), FULL, Color32::WHITE);
    p.rect_filled(Rect::from_min_max(pos2(full.left(), full.bottom() - 3.0 * k), full.max), 0.0, st::BG);
    let half = 960.0 * k;
    if full.width() / 2.0 > half - 1.0 { for sg in [-1.0f32, 1.0] {
        let (a, b) = (ground.x + sg * half * 0.7, ground.x + sg * (half + 1.0));
        shade(p, [pos2(a, full.top()), pos2(b, full.top()), pos2(a, full.bottom()), pos2(b, full.bottom())], [st::alpha(st::BG, 0.0), st::BG, st::alpha(st::BG, 0.0), st::BG]);
        p.rect_filled(Rect::from_x_y_ranges(egui::Rangef::new((ground.x + sg * half).min(if sg > 0.0 { full.right() } else { full.left() }), (ground.x + sg * half).max(if sg > 0.0 { full.right() } else { full.left() })), full.y_range()), 0.0, st::BG);
    } }

    // The hearth breathes, a few embers fly up its mouth.
    let hearth = ground + vec2(446.0, -128.0) * k;
    let breath = 0.75 + 0.14 * (t * 6.1).sin() + 0.11 * (t * 9.7 + 1.3).sin();
    halo(p, &art.soft, hearth, vec2(210.0, 170.0) * k, light([1.0, 0.42, 0.10], 0.42 * breath));
    halo(p, &art.soft, hearth, vec2(620.0, 420.0) * k, light([1.0, 0.45, 0.14], 0.13 * breath));
    for i in 0..16 {
        let life = 1.1 + 1.3 * hash(i, 21);
        let u = (t / life + hash(i, 22)).fract();
        let pos = hearth + vec2((hash(i, 23) - 0.5) * 120.0 + 14.0 * (t * 3.0 + i as f32).sin(), 26.0 - 120.0 * u) * k;
        let a = (u * PI).sin() * 0.9;
        halo(p, &art.soft, pos, Vec2::splat(7.0 * k), light([1.0, 0.5, 0.15], a));
        p.circle_filled(pos, 1.1 * k, light([1.0, 0.8, 0.5], a));
    }

    // Shadows on the slabs.
    for (x, w) in [(-1.30, 1.05), (0.85, 1.15)] {
        let mut m = Mesh::default();
        let c = at(x - 0.12, 0.02);
        m.colored_vertex(c, Color32::from_black_alpha(190));
        for i in 0..=40 { let a = i as f32 / 40.0 * TAU; m.colored_vertex(c + vec2(a.cos() * w, a.sin() * 0.17) * UNIT * k, Color32::TRANSPARENT); if i > 0 { m.add_triangle(0, i, i + 1); } }
        p.add(Shape::mesh(m));
    }

    // The smith leans back with the hammer; hinge at his feet, then shoulder, then elbow.
    let (up, up2) = f.swing();
    let lean = 0.075 * up;
    let part = |tex: &TextureHandle, hinge: (f32, f32), angle: f32, (x0, x1, z0, z1): (f32, f32, f32, f32)| {
        let mut m = Mesh::with_texture(tex.id());
        for (x, z, u, v) in [(x0, z1, 0.0, 0.0), (x1, z1, 1.0, 0.0), (x0, z0, 0.0, 1.0), (x1, z0, 1.0, 1.0)] {
            let (a, b) = turn(x, z, angle);
            m.vertices.push(egui::epaint::Vertex { pos: at(hinge.0 + a, hinge.1 + b), uv: pos2(u, v), color: Color32::WHITE });
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 2, 3);
        p.add(Shape::mesh(m));
    };
    let foot = (-1.25, 0.0);
    part(&art.body, foot, lean, (-2.2 - foot.0, 1.2 - foot.0, -0.05, 4.35));
    part(&art.anvil, (0.0, 0.0), 0.0, (-0.2, 2.35, -0.05, 1.75));

    // The hot metal spreads under the blows.
    let shaped = 1.0 - 0.80f32.powi(blows as i32);
    let hot = at(HIT.0, HIT.1 + 0.02);
    let gone = smooth(0.0, 0.25, r);
    if gone < 1.0 {
        let heat = (0.72 + 0.28 * shock) * (1.0 - gone);
        halo(p, &art.soft, hot, vec2(170.0, 120.0) * k, light([1.0, 0.45, 0.12], 0.55 * heat));
        let (a, b) = ((0.17 + 0.15 * shaped) * UNIT * k, (0.085 - 0.035 * shaped) * UNIT * k);
        let mut m = Mesh::default();
        m.colored_vertex(hot, st::alpha(Color32::from_rgb(255, 240, 180), 1.0 - gone));
        for i in 0..=32 { let q = i as f32 / 32.0 * TAU; m.colored_vertex(hot + vec2(q.cos() * a, q.sin() * b), st::alpha(Color32::from_rgb(255, 122, 24), 1.0 - gone)); if i > 0 { m.add_triangle(0, i, i + 1); } }
        p.add(Shape::mesh(m));
    }

    let deg = PI / 180.0;
    let (sx, sz) = turn(-0.95 - foot.0, 2.75, lean);
    let shoulder = (foot.0 + sx, sz);
    let (a1, a2) = arm(up, up2);
    let (a1, a2) = (a1 * deg, a2 * deg);
    let elbow = (shoulder.0 + 0.8 * a1.cos(), shoulder.1 + 0.8 * a1.sin());
    part(&art.fore, elbow, a2, (-0.4, 1.9, -0.5, 0.5));
    part(&art.upper, shoulder, a1, (-0.5, 1.2, -0.5, 0.5));

    // The blow: flash on the smith, sparks that fall in arcs.
    if since < 1.2 {
        let big = if f.ready.is_some() { 1.5 } else { 1.0 };
        halo(p, &art.soft, hot, vec2(120.0, 90.0) * k * big, light([1.0, 0.86, 0.55], shock));
        halo(p, &art.soft, hot, vec2(520.0, 420.0) * k * big, light([1.0, 0.52, 0.18], 0.40 * shock));
        for i in 0..(if f.ready.is_some() { 90 } else { 46 }) {
            let h = |n: u32| hash(i, blows.wrapping_mul(31) + n);
            let life = 0.35 + 0.70 * h(1);
            if since > life { continue; }
            let a = PI * (0.03 + 0.94 * h(2));
            let v = vec2(a.cos() * 1.25, -a.sin()) * (190.0 + 520.0 * h(3) * h(4)) * big.sqrt();
            let place = |s: f32| hot + (v * s + vec2(0.0, 520.0 * s * s)) * k;
            let q = 1.0 - since / life;
            let tail = Stroke::new((1.0 + 1.3 * h(5)) * k, light([1.0, 0.55 + 0.35 * q, 0.20 + 0.45 * q], q));
            p.line_segment([place((since - 0.028).max(0.0)), place(since)], tail);
            halo(p, &art.soft, place(since), Vec2::splat(9.0 * k), light([1.0, 0.5, 0.15], 0.6 * q));
        }
    }

    if f.ready.is_some() { medal(f, art, ui, hot, base, k, r, t); }
}

/// The finished medal leaves the anvil, turns to face us and shines.
fn medal(f: &Smith, art: &Art, ui: &egui::Ui, from: Pos2, base: Pos2, k: f32, r: f32, t: f32) {
    let p = ui.painter();
    let e = 1.0 - (1.0 - (r / 1.05).clamp(0.0, 1.0)).powi(3);
    let to = base + vec2(150.0, -405.0 + 4.0 * (t * 1.6).sin()) * k;
    let c = from + (to - from) * e;
    let size = (34.0 + 76.0 * e) * k;
    let face = ((1.0 - e) * (TAU + 1.4)).cos().abs().max(0.05);
    let lit = smooth(0.55, 1.2, r);
    rays(p, c, k * 0.72, t, lit);
    halo(p, &art.soft, c, Vec2::splat(300.0 * k), light(WARM, 0.25 + 0.30 * lit));
    p.image(art.medal.id(), Rect::from_center_size(c, vec2(size, size * face) * 2.0 * 1.1), FULL, Color32::WHITE);
    // Still red from the fire, it cools as it rises.
    let red = 1.0 - smooth(0.2, 1.2, r);
    if red > 0.0 { halo(p, &art.soft, c, vec2(size, size * face) * 1.6, light([1.0, 0.42, 0.10], 0.9 * red)); }
    let icon = smooth(0.80, 1.15, r);
    if icon > 0.0 {
        let w = size * 0.98;
        p.circle_filled(c, size * 0.64, Color32::from_black_alpha((95.0 * icon) as u8));
        match f.kind {
            "Archipelago" => { let l = st::ap_logo(ui.ctx()); p.image(l.id(), Rect::from_center_size(c, Vec2::splat(w)), FULL, Color32::WHITE.gamma_multiply(icon)); }
            "Standard" => {
                // A mountain star.
                let q = |i: usize| { let a = i as f32 / 16.0 * TAU - PI / 2.0; let l = if i % 2 == 1 { 0.15 } else if i % 4 == 0 { 0.50 } else { 0.29 }; c + vec2(a.cos(), a.sin()) * w * l };
                for i in 0..16 { p.add(Shape::convex_polygon(vec![c, q(i), q((i + 1) % 16)], st::alpha(if i % 2 == 0 { Color32::from_rgb(255, 232, 160) } else { Color32::from_rgb(240, 186, 82) }, icon), Stroke::NONE)); }
            }
            _ => st::icon_shuffle(p, c, w * 0.80, st::alpha(st::GOLD_LIGHT, icon)),
        }
    }
    let flash = (1.0 - (r - 0.85).abs() / 0.35).clamp(0.0, 1.0).powi(2);
    halo(p, &art.soft, c, Vec2::splat(420.0 * k), light([1.0, 0.90, 0.62], 0.75 * flash));
}

/// Texts and buttons; true when the user leaves the scene.
fn words(f: &Smith, ui: &mut egui::Ui, full: Rect) -> bool {
    let k = full.height() / 800.0;
    let x = full.center().x;
    let y = |v: f32| full.top() + v * k;
    let r = f.ready.unwrap_or(0.0);
    let night = Color32::from_rgb(12, 9, 12);
    let work = 1.0 - smooth(0.0, 0.4, r);
    if work > 0.0 {
        let p = ui.painter();
        shade(p, [full.left_top(), full.right_top(), pos2(full.left(), y(170.0)), pos2(full.right(), y(170.0))], [st::alpha(night, 0.8 * work), st::alpha(night, 0.8 * work), Color32::TRANSPARENT, Color32::TRANSPARENT]);
        let new = smooth(0.0, 0.4, f.step_time);
        centred(p, pos2(x, y(44.0)), &f.name, st::semi(14.0 * k), st::MUTED, work);
        centred(p, pos2(x, y(78.0) + 8.0 * (1.0 - new)), i18n::t(f.step), st::title(29.0 * k), st::TEXT, work * new);
    }
    let shown = smooth(0.75, 1.25, r);
    if shown > 0.0 {
        let Some((title, text)) = &f.done else { return false };
        let p = ui.painter();
        let (a, b) = if f.waits { (430.0, 560.0) } else { (500.0, 620.0) };
        shade(p, [pos2(full.left(), y(a)), pos2(full.right(), y(a)), pos2(full.left(), y(b)), pos2(full.right(), y(b))], [Color32::TRANSPARENT, Color32::TRANSPARENT, st::alpha(night, 0.9 * shown), st::alpha(night, 0.9 * shown)]);
        p.rect_filled(Rect::from_min_max(pos2(full.left(), y(b)), full.max), 0.0, st::alpha(night, 0.9 * shown));
        let top = if f.waits { 548.0 } else { 640.0 };
        centred(p, pos2(x, y(top) + 14.0 * (1.0 - shown)), title, st::title(46.0 * k), st::GOLD_LIGHT, shown);
        let lines: Vec<&str> = text.lines().collect();
        for (i, l) in lines.iter().enumerate() { centred(p, pos2(x, y(top + 56.0 + 25.0 * i as f32)), l, st::text(15.0 * k), if l.starts_with("Attention") || l.starts_with("Warning") { st::AMBER } else { st::TEXT }, shown); }
        if f.waits {
            let b = Rect::from_center_size(pos2(x, y(728.0)), vec2(220.0, 52.0));
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(b).layout(egui::Layout::top_down(egui::Align::Center)));
            u.set_opacity(ui.opacity() * shown);
            return st::wide_button_h(&mut u, tr!("Continuer", "Continue"), true, 52.0).clicked();
        }
        return false;
    }
    if f.done.is_none() {
        let b = Rect::from_min_max(full.right_bottom() - vec2(130.0, 62.0), full.right_bottom() - vec2(28.0, 26.0));
        let mut u = ui.new_child(egui::UiBuilder::new().max_rect(b).layout(egui::Layout::right_to_left(egui::Align::Center)));
        return st::pill(&mut u, st::Btn::Ghost, tr!("Masquer", "Hide"), true).on_hover_text(tr!("Le travail continue, tu peux te servir de la Toolbox en attendant", "The work goes on, you can use the Toolbox in the meantime")).clicked();
    }
    false
}

/// Developer aid (OOT_TOOLBOX_SMITH=party, solo, standard or files): the scene over a made-up job.
pub fn rehearse(app: &mut App, what: &str) {
    let files = what == "files";
    app.run_job(move |pr| {
        let wait = |s: f32| std::thread::sleep(std::time::Duration::from_secs_f32(s));
        if files { for m in [tr!("Fabrication de l'apworld OoT Remake depuis ton jeu…", "Making the OoT Remake apworld from your game…"), tr!("Lecture du jeu…", "Reading the game…"), tr!("Essai de tes réglages…", "Trying your settings…"), "Catalogue : jeu d'options 1/16"] { pr.report(m); wait(1.6); } }
        else { pr.report("Je range la partie actuelle et j'installe celle choisie…"); wait(0.6); pr.report("Mise à jour du profil Longshot…"); wait(0.4); }
        Ok(())
    }, move |app, _| if files { files_ready(app, "Link", std::path::Path::new("Archipelago Link"), false) } else { party_ready(app, tr!("Partie d'essai", "Trial playthrough")) });
    if files { start_files(app, "Archipelago Link") } else { start_party(app, tr!("Partie d'essai", "Trial playthrough"), match what { "standard" => "Standard", "solo" => "Randomizer", _ => "Archipelago" }) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn smith(waits: bool) -> Smith { Smith { name: String::new(), kind: "Standard", waits, step: "", step_time: 0.0, done: None, ready: None, leaving: false, fade: 0.0, clock: 0.0, seen: None } }
    fn run(f: &mut Smith, seconds: f32) { for _ in 0..(seconds * 60.0) as usize { f.advance(1.0 / 60.0); } }

    #[test]
    fn short_work_stays_short_and_long_work_never_says_ready() {
        let mut f = smith(false);
        f.done = Some(Default::default());
        run(&mut f, 1.0);
        assert!(f.ready.is_none(), "a couple of blows first");
        run(&mut f, 1.2);
        assert!(f.ready.is_some());
        run(&mut f, STAY + 0.5);
        assert!(f.leaving && f.fade <= 0.0, "leaves by itself");

        let mut f = smith(true);
        run(&mut f, 120.0);
        assert!(f.ready.is_none() && !f.leaving);
        f.done = Some(Default::default());
        run(&mut f, 60.0);
        assert!(f.ready.is_some() && !f.leaving, "files wait for the user");
    }

    #[test]
    fn hammer_lands_on_the_metal_without_jumps() {
        let mut f = smith(false);
        let mut last = f.swing().0;
        for _ in 0..600 { f.advance(1.0 / 120.0); let u = f.swing().0; assert!((u - last).abs() < 0.13, "jump {last} -> {u}"); last = u; }
        // At the blow the arm is stretched to the anvil.
        let elbow = (-0.95 + 0.8 * (-67.8f32).to_radians().cos(), 2.75 + 0.8 * (-67.8f32).to_radians().sin());
        let (dx, dz) = turn(1.55, -0.27, (-4.6f32).to_radians());
        assert!((elbow.0 + dx - HIT.0).abs() < 0.06 && (elbow.1 + dz - HIT.1).abs() < 0.08, "{} {}", elbow.0 + dx, elbow.1 + dz);
    }

    #[test]
    fn elbow_bends_the_right_way_all_along() {
        let check = |f: &Smith| { let (up, up2) = f.swing(); let (a, b) = arm(up, up2); let bend = b - a; assert!((35.0..=110.0).contains(&bend), "elbow at {bend} degrees, arm {up} forearm {up2}"); };
        let mut f = smith(false);
        for _ in 0..600 { f.advance(1.0 / 120.0); check(&f); }
        f.done = Some(Default::default());
        for _ in 0..600 { f.advance(1.0 / 120.0); check(&f); }
        assert!(f.ready.is_some());
    }
}
