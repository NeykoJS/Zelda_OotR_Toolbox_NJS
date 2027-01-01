//! The map of Hyrule behind every page (maquette H): invisible on Accueil, it fades in and the
//! camera flies to Link's zone on the Tracker. One dot per zone, colored by its checks; never
//! what a location holds. Drag to move the map, wheel to zoom, click a dot to pick its zone.
use crate::i18n;
use super::app::{App, Page};
use super::style as st;
use super::tracker::View;
use egui::{Align2, Color32, Pos2, Rect, Shape, Stroke, Vec2};

const W: f32 = 760.0;
const H: f32 = 520.0;

pub struct Region { pub name: &'static str, pub poly: &'static [(f32, f32)], pub label: (f32, f32) }

pub const REGIONS: [Region; 11] = [
    Region { name: "Désert hanté", poly: &[(0., 0.), (150., 0.), (140., 200.), (0., 220.)], label: (70., 110.) },
    Region { name: "Vallée Gerudo", poly: &[(150., 0.), (270., 0.), (280., 170.), (230., 260.), (140., 200.)], label: (208., 110.) },
    Region { name: "Château", poly: &[(270., 0.), (470., 0.), (460., 120.), (280., 170.)], label: (370., 75.) },
    Region { name: "Mont du Péril", poly: &[(470., 0.), (760., 0.), (760., 110.), (600., 140.), (460., 120.)], label: (610., 75.) },
    Region { name: "Cocorico", poly: &[(460., 120.), (600., 140.), (610., 250.), (480., 260.)], label: (538., 205.) },
    Region { name: "Domaine Zora", poly: &[(600., 140.), (760., 110.), (760., 330.), (640., 320.), (610., 250.)], label: (690., 235.) },
    Region { name: "Plaine d'Hyrule", poly: &[(280., 170.), (460., 120.), (480., 260.), (610., 250.), (640., 320.), (560., 380.), (300., 380.), (230., 260.)], label: (380., 210.) },
    Region { name: "Ranch Lon Lon", poly: &[(340., 250.), (440., 250.), (440., 330.), (340., 330.)], label: (390., 300.) },
    Region { name: "Forêt Kokiri", poly: &[(560., 380.), (640., 320.), (760., 330.), (760., 520.), (540., 520.)], label: (655., 440.) },
    Region { name: "Lac Hylia", poly: &[(150., 400.), (300., 380.), (560., 380.), (540., 520.), (120., 520.)], label: (340., 455.) },
    Region { name: "Forteresse Gerudo", poly: &[(0., 220.), (140., 200.), (230., 260.), (300., 380.), (150., 400.), (120., 520.), (0., 520.)], label: (95., 350.) },
];

/// (zone code, region index, dot position on the map).
const ANCHORS: &[(&str, usize, f32, f32)] = &[
    ("HountedWasteland", 0, 50., 60.), ("HauntedWasteland", 0, 50., 60.), ("DesertColossus", 0, 90., 165.), ("SpiritTemple", 0, 38., 150.),
    ("GerudoValley", 1, 220., 150.),
    ("Market", 2, 420., 95.), ("TempleOfTime", 2, 330., 40.), ("HyruleCastle", 2, 375., 40.), ("GanonCastle", 2, 310., 110.), ("InsideGanonCastle", 2, 350., 125.),
    ("DeathMountainTrail", 3, 620., 105.), ("GoronCity", 3, 540., 40.), ("DeathMountainCrater", 3, 690., 50.), ("DodongoCavern", 3, 560., 100.), ("FireTemple", 3, 730., 85.),
    ("KakarikoVillage", 4, 495., 155.), ("Graveyard", 4, 585., 232.), ("BottomOfTheWell", 4, 500., 238.), ("ShadowTemple", 4, 578., 160.),
    ("ZoraRiver", 5, 640., 190.), ("ZoraDomain", 5, 700., 175.), ("ZoraFountain", 5, 735., 140.), ("InsideJabuJabuBelly", 5, 725., 290.), ("IceCavern", 5, 680., 295.),
    ("HyruleField", 6, 470., 330.),
    ("LonLonRanch", 7, 422., 272.),
    ("KokiriForest", 8, 640., 485.), ("LostWood", 8, 600., 410.), ("SacredForestMeadow", 8, 705., 385.), ("InsideTheDekuTree", 8, 725., 480.), ("ForestTemple", 8, 740., 425.),
    ("LakeHylia", 9, 440., 490.), ("WaterTemple", 9, 240., 470.),
    ("GerudoFortress", 10, 55., 290.), ("GerudoTrainingGround", 10, 70., 465.),
];

pub fn anchor(zone: &str) -> Option<(usize, Pos2)> { ANCHORS.iter().find(|a| a.0 == zone).map(|a| (a.1, Pos2::new(a.2, a.3))) }
pub fn region_name(zone: &str) -> Option<&'static str> { anchor(zone).map(|(r, _)| i18n::t(REGIONS[r].name)) }

fn centroid(poly: &[(f32, f32)]) -> Pos2 {
    let n = poly.len() as f32;
    Pos2::new(poly.iter().map(|p| p.0).sum::<f32>() / n, poly.iter().map(|p| p.1).sum::<f32>() / n)
}

/// Ear-clipping triangulation (some regions are not convex).
fn ears(poly: &[(f32, f32)]) -> Vec<[u32; 3]> {
    let area: f32 = (0..poly.len()).map(|i| { let (a, b) = (poly[i], poly[(i + 1) % poly.len()]); a.0 * b.1 - b.0 * a.1 }).sum();
    let mut idx: Vec<usize> = (0..poly.len()).collect();
    if area < 0.0 { idx.reverse(); }
    let cross = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let mut out = vec![];
    let mut guard = 0;
    while idx.len() > 3 && guard < 200 {
        guard += 1;
        let n = idx.len();
        let mut cut = None;
        for i in 0..n {
            let (ia, ib, ic) = (idx[(i + n - 1) % n], idx[i], idx[(i + 1) % n]);
            let (a, b, c) = (poly[ia], poly[ib], poly[ic]);
            if cross(a, b, c) <= 0.0 { continue; }
            let blocked = idx.iter().any(|&j| j != ia && j != ib && j != ic && {
                let p = poly[j];
                cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
            });
            if !blocked { cut = Some(i); out.push([ia as u32, ib as u32, ic as u32]); break; }
        }
        match cut { Some(i) => { idx.remove(i); } None => break }
    }
    if idx.len() == 3 { out.push([idx[0] as u32, idx[1] as u32, idx[2] as u32]); }
    out
}

fn inside(poly: &[(f32, f32)], p: Pos2) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a.1 > p.y) != (b.1 > p.y) && p.x < (b.0 - a.0) * (p.y - a.1) / (b.1 - a.1) + a.0 { c = !c; }
    }
    c
}

// ------------------------------------------------------------------ camera
#[derive(Clone, Copy)]
struct Cam { from: [f32; 5], target: [f32; 5], t0: f64 }

fn ease(t: f32) -> f32 { 1.0 - (1.0 - t).powi(4) }

/// The map's place on screen: svg point → screen point.
#[derive(Clone, Copy)]
pub struct Proj { pub base: f32, pub off: Vec2, pub zoom: f32, pub t: Vec2, pub min: Pos2 }
impl Proj {
    pub fn to_screen(&self, p: Pos2) -> Pos2 { self.min + (p.to_vec2() * self.base + self.off) * self.zoom + self.t }
    pub fn to_map(&self, s: Pos2) -> Pos2 { (((s - self.min - self.t) / self.zoom - self.off) / self.base).to_pos2() }
    pub fn k(&self) -> f32 { self.base * self.zoom }
}

fn base_of(rect: Rect) -> (f32, Vec2) {
    let b = (rect.width() / W).max(rect.height() / H);
    (b, Vec2::new((rect.width() - W * b) / 2.0, (rect.height() - H * b) / 2.0))
}

/// Translate that puts `focus` (map point) at `target` (screen offset), kept inside the map.
fn aim(rect: Rect, focus: Pos2, target: Vec2, zoom: f32) -> Vec2 {
    let (b, off) = base_of(rect);
    let f = focus.to_vec2() * b + off;
    let mut t = target - f * zoom;
    t.x = t.x.clamp(rect.width() - zoom * (off.x + W * b), -zoom * off.x);
    t.y = t.y.clamp(rect.height() - zoom * (off.y + H * b), -zoom * off.y);
    t
}

#[derive(Clone, Default)]
pub struct MapState { pub pan: Vec2, pub zoom: f32, pub focus_key: String }

/// Where the map should be for this page: [tx, ty, zoom, opacity, veil].
fn target(app: &App, rect: Rect, focus: Option<Pos2>, user: &MapState) -> [f32; 5] {
    if app.page != Page::Tracker { return [0.0, 0.0, 1.0, 0.0, 1.0]; }
    let zoom = (1.6 * if user.zoom > 0.0 { user.zoom } else { 1.0 }).clamp(1.0, 4.0);
    let focus = focus.unwrap_or(Pos2::new(470.0, 300.0));
    let goal = Vec2::new((rect.width() - 406.0) / 2.0, rect.height() * 0.54);
    let t = aim(rect, focus, goal + user.pan, zoom);
    [t.x, t.y, zoom, 1.0, 0.0]
}

// ------------------------------------------------------------------ zones
#[derive(Clone, Default)]
pub struct ZoneDot { pub code: String, pub total: usize, pub done: usize, pub open: usize, pub blocked: usize, pub night_open: usize, pub need: Option<String> }

impl ZoneDot {
    pub fn state(&self) -> &'static str {
        if self.open > 0 { "available" } else if self.done == self.total { "done" } else { "blocked" }
    }
}

pub fn zone_dots(v: &View) -> Vec<ZoneDot> {
    let mut out: Vec<ZoneDot> = vec![];
    for r in &v.rows {
        let i = match out.iter().position(|z| z.code == r.zone) { Some(i) => i, None => { out.push(ZoneDot { code: r.zone.clone(), ..Default::default() }); out.len() - 1 } };
        let z = &mut out[i];
        z.total += 1;
        match r.state {
            "done" => z.done += 1,
            "available" | "partial" => { z.open += 1; if r.night { z.night_open += 1; } }
            _ => { z.blocked += 1; if z.need.is_none() { z.need = r.need.clone(); } }
        }
    }
    out
}

/// The zone Link is in (or the one picked), and the zone of the next advised check.
pub fn focus_zone(app: &App, v: &View) -> Option<String> {
    app.tracker_page.zone_pick.clone().or_else(|| v.zone.clone().filter(|z| anchor(z).is_some()))
}

pub fn next_check<'a>(v: &'a View, here: Option<&str>) -> Option<&'a super::tracker::CheckRow> {
    let open = |r: &&super::tracker::CheckRow| r.state == "available";
    if let Some(h) = here {
        if let Some(r) = v.rows.iter().filter(open).find(|r| r.zone == h) { return Some(r); }
        if let Some((reg, _)) = anchor(h) {
            if let Some(r) = v.rows.iter().filter(open).find(|r| anchor(&r.zone).map(|a| a.0) == Some(reg)) { return Some(r); }
        }
    }
    v.rows.iter().find(open)
}

// ------------------------------------------------------------------ drawing
/// Background map for the main window. Returns nothing; picks zones on click (Tracker only).
pub fn background(app: &mut App, ui: &mut egui::Ui, full: Rect) {
    let view = app.tracker.as_ref().map(|t| t.snapshot());
    let focus = view.as_ref().and_then(|v| focus_zone(app, v)).and_then(|z| anchor(&z)).map(|a| a.1);
    let id = egui::Id::new("map-state");
    let mut user: MapState = ui.ctx().data(|d| d.get_temp(id)).unwrap_or_default();
    let key = format!("{:?}{:?}", app.page.key(), focus.map(|f| (f.x as i32, f.y as i32)));
    if user.focus_key != key { user = MapState { focus_key: key, ..Default::default() }; }
    let goal = target(app, full, focus, &user);
    let now = ui.input(|i| i.time);
    let cid = egui::Id::new("map-cam");
    let mut cam: Cam = ui.ctx().data(|d| d.get_temp(cid)).unwrap_or(Cam { from: goal, target: goal, t0: now });
    let current = |c: &Cam| -> [f32; 5] {
        let k = ease((((now - c.t0) / 1.0) as f32).clamp(0.0, 1.0));
        let mut o = [0.0; 5];
        for i in 0..5 { o[i] = c.from[i] + (c.target[i] - c.from[i]) * k; }
        o
    };
    if (0..5).any(|i| (cam.target[i] - goal[i]).abs() > 0.5) {
        let dragging = ui.ctx().dragged_id() == Some(egui::Id::new(("map-drag", true))) || ui.input(|i| i.smooth_scroll_delta != Vec2::ZERO);
        cam = if dragging { let mut c = cam; c.from = goal; c.target = goal; c } else { Cam { from: current(&cam), target: goal, t0: now } };
    }
    let c = current(&cam);
    if now - cam.t0 < 1.0 { ui.ctx().request_repaint(); }
    ui.ctx().data_mut(|d| d.insert_temp(cid, cam));
    let (base, off) = base_of(full);
    let proj = Proj { base, off, zoom: c[2], t: Vec2::new(c[0], c[1]), min: full.min };
    let opacity = c[3];
    if opacity > 0.01 {
        let global = app.tracker_page.global;
        let game = if global { None } else { game_model(app, view.as_deref()) };
        match (&view, game) {
            (Some(v), _) if global => super::atlas::draw(app, ui, full, v, opacity, full.right() - 420.0),
            (Some(v), Some(m)) => super::gamemap::draw(app, ui, full, v, &m, opacity, full.right() - 420.0, true),
            (Some(v), None) => draw(app, ui, full, &proj, v, opacity, app.page == Page::Tracker && opacity > 0.9, &mut user, true),
            _ => draw_land(ui.painter(), &proj, None, opacity),
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, user));
    veil(ui.painter(), full, c[4]);
    vignette(ui.painter(), full);
}

/// The game-map model of the shown map, when the check positions are read.
pub fn game_model(app: &App, view: Option<&View>) -> Option<super::gamemap::Model> {
    let v = view?;
    let index = app.tracker.as_ref()?.index()?;
    let key = super::gamemap::shown_key(app, v, &index)?;
    Some(super::gamemap::build(app, v, &index, &key))
}

fn draw_land(p: &egui::Painter, proj: &Proj, lit: Option<usize>, a: f32) {
    let k = proj.k();
    for (i, r) in REGIONS.iter().enumerate() {
        let pts: Vec<Pos2> = r.poly.iter().map(|q| proj.to_screen(Pos2::new(q.0, q.1))).collect();
        let on = lit == Some(i);
        let fill = if on { Color32::from_rgb(0x33, 0x42, 0x1F) } else { st::LAND };
        let stroke = if on { Stroke::new(2.5 * k, st::alpha(st::GOLD, a)) } else { Stroke::new(1.2 * k, st::alpha(st::EDGE, a)) };
        let mut mesh = egui::Mesh::default();
        let col = st::alpha(fill, a);
        for q in &pts { mesh.colored_vertex(*q, col); }
        for [i0, i1, i2] in ears(r.poly) { mesh.add_triangle(i0, i1, i2); }
        p.add(Shape::mesh(mesh));
        let mut closed = pts.clone();
        closed.push(pts[0]);
        p.add(Shape::line(closed, stroke));
    }
    for r in REGIONS.iter() {
        p.text(proj.to_screen(Pos2::new(r.label.0, r.label.1 - 4.0)), Align2::CENTER_CENTER, i18n::t(r.name), st::title_map(12.0 * k), st::alpha(Color32::from_rgb(0xA9, 0xBF, 0xAE), a));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw(app: &mut App, ui: &mut egui::Ui, full: Rect, proj: &Proj, v: &View, a: f32, interactive: bool, user: &mut MapState, main: bool) {
    let painter = ui.painter_at(full);
    let k = proj.k();
    let t = ui.input(|i| i.time) as f32;
    let here = focus_zone(app, v);
    let lit = here.as_deref().and_then(anchor).map(|x| x.0);
    draw_land(&painter, proj, lit, a);
    let dots = zone_dots(v);
    let link_zone = v.zone.clone().filter(|z| anchor(z).is_some());
    // The map itself is taken before the dots, which lie over it.
    let ground = interactive.then(|| {
        let area = Rect::from_min_max(Pos2::new(full.left(), full.top() + 90.0), Pos2::new(if main { full.right() - 420.0 } else { full.right() }, full.bottom()));
        ui.interact(area, egui::Id::new(("map-drag", main)), egui::Sense::click_and_drag())
    });
    // Dots, then the gold pills naming what blocks the lit region's zones.
    let mut hovered: Option<(ZoneDot, Pos2)> = None;
    let mut clicked: Option<String> = None;
    for (n, z) in dots.iter().enumerate() {
        let Some((reg, at)) = anchor(&z.code) else { continue };
        let s = proj.to_screen(at);
        if !full.expand(40.0).contains(s) { continue; }
        match z.state() {
            "available" => {
                let tw = 0.725 + 0.275 * ((t / 2.8 + n as f32 * 0.17) * std::f32::consts::TAU).cos();
                painter.circle(s, 6.0 * k, st::alpha(st::GREEN, a * tw), Stroke::new(2.0 * k, st::alpha(st::BG, a)));
            }
            "done" => { painter.circle_stroke(s, 5.0 * k, Stroke::new(2.0 * k, st::alpha(st::DONE, a))); }
            _ => { painter.circle_filled(s, 4.5 * k, st::alpha(st::LOCKED, a)); }
        }
        if here.as_deref() == Some(z.code.as_str()) {
            painter.circle_stroke(s, 10.0 * k, Stroke::new(1.5 * k, st::alpha(st::GOLD, a)));
        }
        if z.night_open > 0 {
            dashed_circle(&painter, s, 9.0 * k, Stroke::new(1.2 * k, st::alpha(st::NIGHT, a)), 2.0 * k);
            painter.text(s + Vec2::new(-9.0, -8.0) * k, Align2::CENTER_CENTER, "☾", st::text(8.0 * k), st::alpha(st::NIGHT, a));
        }
        if z.state() == "blocked" && Some(reg) == lit {
            if let Some(item) = &z.need {
                let font = st::extra(6.5 * k);
                let g = painter.layout_no_wrap(item.clone(), font, st::alpha(st::GOLD, a));
                let pill = Rect::from_min_size(s + Vec2::new(7.0 * k, -6.0 * k), Vec2::new(g.size().x + 10.0 * k, 12.0 * k));
                painter.rect(pill, 6.0 * k, st::alpha(st::BG, 0.92 * a), Stroke::new(0.8 * k, st::alpha(st::GOLD, a)), egui::StrokeKind::Inside);
                painter.galley(pill.center() - g.size() / 2.0, g, st::GOLD);
            }
        }
        if interactive && (!main || (s.x < full.right() - 420.0 && s.y > full.top() + 90.0)) {
            let r = Rect::from_center_size(s, Vec2::splat((14.0 * k).max(16.0)));
            let resp = ui.interact(r, egui::Id::new(("map-dot", main, &z.code)), egui::Sense::click());
            if resp.hovered() { hovered = Some((z.clone(), s)); }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { clicked = Some(z.code.clone()); }
        }
    }
    // Next advised check: a dashed path from Link, and a ring.
    let next = super::tracker::target(app, v).or_else(|| next_check(v, link_zone.as_deref().or(here.as_deref())));
    if let (Some(lz), Some(nx)) = (link_zone.as_deref(), next) {
        if let (Some((_, a0)), Some((_, a1))) = (anchor(lz), anchor(&nx.zone)) {
            let p0 = proj.to_screen(link_point(a0));
            let p1 = proj.to_screen(a1);
            if (p1 - p0).length() > 4.0 {
                let ctrl = p0.lerp(p1, 0.5) + (p1 - p0).rot90().normalized() * (p1 - p0).length() * 0.25;
                let pts: Vec<Pos2> = (0..=24).map(|i| { let u = i as f32 / 24.0; let q = p0.lerp(ctrl, u); q.lerp(ctrl.lerp(p1, u), u) }).collect();
                let phase = (t / 1.6).fract() * 8.0 * k;
                marching(&painter, &pts, Stroke::new(2.0 * k, st::alpha(st::GOLD, a)), 4.0 * k, phase);
                painter.circle_stroke(p1, 10.0 * k, Stroke::new(1.5 * k, st::alpha(st::GOLD, a)));
            }
        }
    }
    // Link: a gold arrow and a soft pulse.
    if let Some((_, at)) = link_zone.as_deref().and_then(anchor) {
        let s = proj.to_screen(link_point(at));
        let ph = (t / 2.0).fract();
        painter.circle_filled(s, 16.0 * k * (0.6 + 1.8 * ph) * 0.45, st::alpha(st::GOLD, a * 0.25 * (1.0 - ph)));
        let arrow = [Vec2::new(0.0, -12.0), Vec2::new(9.0, 8.0), Vec2::new(0.0, 3.0), Vec2::new(-9.0, 8.0)].map(|d| s + d * k);
        painter.add(Shape::convex_polygon(vec![arrow[0], arrow[1], arrow[2]], st::alpha(st::GOLD, a), Stroke::NONE));
        painter.add(Shape::convex_polygon(vec![arrow[0], arrow[2], arrow[3]], st::alpha(st::GOLD, a), Stroke::NONE));
        let mut outline = arrow.to_vec(); outline.push(arrow[0]);
        painter.add(Shape::line(outline, Stroke::new(1.5 * k, st::alpha(st::BG, a))));
        st::animate(ui.ctx(), 40);
    }
    if let Some((z, s)) = hovered {
        let name = super::labels::zone(&z.code);
        let line2 = trf!(("{} accessible{} · {} / {} faits", z.open, if z.open > 1 { "s" } else { "" }, z.done, z.total), ("{} available · {} / {} done", z.open, z.done, z.total));
        let line3 = if z.night_open > 0 { trf!("☾ {} seulement la nuit", "☾ {} only at night", z.night_open) } else if let Some(n) = &z.need { trf!("Il te faut : {n}", "You need: {n}") } else { String::new() };
        let lines: Vec<(String, egui::FontId, Color32)> = [(name, st::extra(13.0), st::TEXT), (line2, st::semi(12.0), st::GREEN), (line3, st::text(12.0), st::MUTED)]
            .into_iter().filter(|l| !l.0.is_empty()).collect();
        let gs: Vec<_> = lines.into_iter().map(|(s, f, c)| painter.layout_no_wrap(s, f, c)).collect();
        let w = gs.iter().map(|g| g.size().x).fold(0.0, f32::max) + 24.0;
        let h = gs.iter().map(|g| g.size().y + 2.0).sum::<f32>() + 16.0;
        let tip = Rect::from_min_size(s + Vec2::new(16.0, -h / 2.0), Vec2::new(w, h));
        let tp = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("map-tip")));
        tp.rect(tip, 10.0, st::alpha(st::BG, 0.96), Stroke::new(1.0, st::NIGHT.lerp_to_gamma(st::LINE, 0.5)), egui::StrokeKind::Inside);
        let mut y = tip.top() + 8.0;
        for g in gs { let hgt = g.size().y; tp.galley(Pos2::new(tip.left() + 12.0, y), g, st::TEXT); y += hgt + 2.0; }
    }
    if let Some(resp) = ground {
        // Drag moves the map, the wheel zooms, a click on a region picks its main zone.
        if resp.dragged() { user.pan += resp.drag_delta(); }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 { user.zoom = ((if user.zoom > 0.0 { user.zoom } else { 1.0 }) * (1.0 + scroll * 0.002)).clamp(0.62, 2.5); }
        }
        if resp.clicked() && clicked.is_none() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let m = proj.to_map(pos);
                if let Some(ri) = REGIONS.iter().position(|r| inside(r.poly, m)) {
                    let best = dots.iter().filter(|z| anchor(&z.code).map(|x| x.0) == Some(ri))
                        .min_by(|a, b| anchor(&a.code).unwrap().1.distance(m).total_cmp(&anchor(&b.code).unwrap().1.distance(m)));
                    if let Some(z) = best { clicked = Some(z.code.clone()); }
                }
            }
        }
        if resp.double_clicked() { *user = MapState { focus_key: user.focus_key.clone(), ..Default::default() }; }
    }
    if let Some(code) = clicked {
        app.tracker_page.zone_pick = if app.tracker_page.zone_pick.as_deref() == Some(code.as_str()) { None } else { Some(code) };
    }
}

fn link_point(at: Pos2) -> Pos2 { at + Vec2::new(16.0, 13.0) }

fn dashed_circle(p: &egui::Painter, c: Pos2, r: f32, stroke: Stroke, dash: f32) {
    let n = ((std::f32::consts::TAU * r) / dash).max(8.0) as usize;
    for i in (0..n).step_by(2) {
        let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
        p.line_segment([c + Vec2::angled(a0) * r, c + Vec2::angled(a1) * r], stroke);
    }
}

/// Dashed polyline whose dashes march along it.
fn marching(p: &egui::Painter, pts: &[Pos2], stroke: Stroke, dash: f32, phase: f32) {
    let mut s = -phase;
    for w in pts.windows(2) {
        let len = (w[1] - w[0]).length();
        let mut u = 0.0;
        while u < len {
            let cycle = (s + u).rem_euclid(2.0 * dash);
            let step = if cycle < dash { dash - cycle } else { 2.0 * dash - cycle }.min(len - u).max(0.01);
            if cycle < dash { p.line_segment([w[0] + (w[1] - w[0]) * (u / len), w[0] + (w[1] - w[0]) * ((u + step) / len)], stroke); }
            u += step;
        }
        s += len;
    }
}

/// Left veil (maquette: 95 % → 55 % at 45 % → 0 at 75 %), times `amount`.
fn veil(p: &egui::Painter, r: Rect, amount: f32) {
    if amount < 0.01 { return; }
    let stops = [(0.0, 0.95), (0.45, 0.55), (0.75, 0.0)];
    let mut mesh = egui::Mesh::default();
    for (x, al) in stops {
        let c = st::alpha(st::BG, al * amount);
        mesh.colored_vertex(Pos2::new(r.left() + r.width() * x, r.top()), c);
        mesh.colored_vertex(Pos2::new(r.left() + r.width() * x, r.bottom()), c);
    }
    for i in 0..2u32 { let b = i * 2; mesh.add_triangle(b, b + 1, b + 2); mesh.add_triangle(b + 1, b + 3, b + 2); }
    p.add(Shape::mesh(mesh));
}

/// Radial vignette: clear inside 45 %, 90 % dark at the corners.
fn vignette(p: &egui::Painter, r: Rect) {
    let (nx, ny) = (24u32, 16u32);
    let mut mesh = egui::Mesh::default();
    let (rx, ry) = (r.width() / 2.0 * std::f32::consts::SQRT_2, r.height() / 2.0 * std::f32::consts::SQRT_2);
    for j in 0..=ny {
        for i in 0..=nx {
            let pos = Pos2::new(r.left() + r.width() * i as f32 / nx as f32, r.top() + r.height() * j as f32 / ny as f32);
            let d = (((pos.x - r.center().x) / rx).powi(2) + ((pos.y - r.center().y) / ry).powi(2)).sqrt();
            let al = ((d - 0.45) / 0.55).clamp(0.0, 1.0) * 0.9;
            mesh.colored_vertex(pos, st::alpha(st::BG, al));
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            let a = j * (nx + 1) + i;
            mesh.add_triangle(a, a + 1, a + nx + 1);
            mesh.add_triangle(a + 1, a + nx + 2, a + nx + 1);
        }
    }
    p.add(Shape::mesh(mesh));
}

// ------------------------------------------------------------------ detached map
/// The map in its own window (« Détacher la carte »), following Link.
pub fn detached(app: &mut App, ctx: &egui::Context) {
    if !app.ext.map_window { return; }
    let on_top = app.pref("pref_map_on_top", true);
    let builder = egui::ViewportBuilder::default().with_title(tr!("Carte · Toolbox", "Map · Toolbox")).with_inner_size([560.0, 400.0])
        .with_window_level(if on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal });
    let mut close = false;
    ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("map-window"), builder, |ctx, _| {
        if ctx.input(|i| i.viewport().close_requested()) { close = true; }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(st::BG)).show(ctx, |ui| {
            let full = ui.max_rect();
            let Some(v) = app.tracker.as_ref().map(|t| t.snapshot()) else {
                ui.centered_and_justified(|ui| st::muted(ui, tr!("Choisis une partie : la carte suit Link dès que le jeu tourne.", "Choose a playthrough: the map follows Link as soon as the game runs.")));
                return;
            };
            if let Some(m) = game_model(app, Some(&v)) {
                super::gamemap::draw(app, ui, full, &v, &m, 1.0, full.right(), false);
                vignette(ui.painter(), full);
                let here = super::labels::zone(&mi_folder(&m.key));
                ui.painter().text(full.min + Vec2::new(16.0, 14.0), Align2::LEFT_TOP, here, st::title(20.0), st::TEXT);
                ui.painter().text(full.min + Vec2::new(16.0, 42.0), Align2::LEFT_TOP, format!("{} / {}", v.done(), v.rows.len()), st::extra(13.0), st::MUTED);
                return;
            }
            let id = egui::Id::new("map-window-state");
            let mut user: MapState = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
            let focus = focus_zone(app, &v).and_then(|z| anchor(&z)).map(|a| a.1).unwrap_or(Pos2::new(470.0, 300.0));
            let zoom = (1.6 * if user.zoom > 0.0 { user.zoom } else { 1.0 }).clamp(1.0, 4.0);
            let goal = Vec2::new(full.width() / 2.0, full.height() / 2.0) + user.pan;
            let t = aim(full, focus, goal, zoom);
            let (base, off) = base_of(full);
            let proj = Proj { base, off, zoom, t, min: full.min };
            draw(app, ui, full, &proj, &v, 1.0, true, &mut user, false);
            ctx.data_mut(|d| d.insert_temp(id, user));
            vignette(ui.painter(), full);
            let here = focus_zone(app, &v).map(|z| super::labels::zone(&z)).unwrap_or_else(|| "Hyrule".into());
            ui.painter().text(full.min + Vec2::new(16.0, 14.0), Align2::LEFT_TOP, here, st::title(20.0), st::TEXT);
            ui.painter().text(full.min + Vec2::new(16.0, 42.0), Align2::LEFT_TOP, format!("{} / {}", v.done(), v.rows.len()), st::extra(13.0), st::MUTED);
        });
    });
    if close { app.ext.map_window = false; }
}

fn mi_folder(key: &str) -> String { crate::tracker::map_index::split_banc(key).0 }