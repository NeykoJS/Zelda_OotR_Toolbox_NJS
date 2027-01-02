//! The Tracker's map: the game's own pause-menu picture of Link's map, the checks at their real
//! places (atlas_model.py), Link live with his facing, the next advised check and what blocks the
//! others. Never what a location holds, except what an Archipelago hint already told.
use crate::i18n;
use super::app::App;
use super::hints;
use super::style as st;
use super::tracker::{CheckRow, View};
use crate::tracker::map_index as mi;
use egui::{Align2, Color32, Pos2, Rect, Shape, Stroke, Vec2};
use serde_json::Value;
use std::collections::HashMap;

/// A check placed on the shown map.
#[derive(Clone)]
pub struct Point { pub row: CheckRow, pub x: f64, pub y: f64, pub z: f64, pub floor: &'static str, pub shop: Option<String>,
    /// Where the game has it, when it is drawn at its door.
    pub real: Option<(f64, f64)> }

impl Point {
    /// Metres from Link, to the closer of the door and the real spot.
    pub fn distance(&self, link: &[f64; 3]) -> f64 {
        let d = |x: f64, z: f64| ((x - link[0]).powi(2) + (z - link[2]).powi(2)).sqrt();
        self.real.map(|r| d(r.0, r.1)).unwrap_or(f64::INFINITY).min(d(self.x, self.z))
    }
}

/// Is a check of `zone` shown when `here` is the zone on screen? (The Temple of Time is in town.)
pub fn on_map(here: &str, zone: &str) -> bool { here == zone || crate::tracker::places::picture_zone(zone) == here }

pub struct Model {
    pub key: String,
    pub layout: Option<Value>,
    pub picture: Option<(String, Option<String>)>,
    pub frame: Option<[f64; 4]>,
    /// The part of a dungeon's frame its rooms take, all floors together: [min x, min z, max x, max z].
    pub extent: Option<[f64; 4]>,
    pub points: Vec<Point>,
    pub markers: Vec<Value>,
    pub floors: Vec<String>,
    pub floor: Option<String>,
    /// For each floor: (open checks, checks left to do).
    pub left: Vec<(usize, usize)>,
    /// The floor Link is on, when this is his map.
    pub link_floor: Option<String>,
    pub link: Option<[f64; 3]>,
}

impl Model {
    fn link_elsewhere(&self) -> bool { self.link_floor.is_some() && self.link_floor != self.floor }
    fn spot(&self, id: &str) -> Option<&Point> { self.points.iter().find(|p| p.row.id == id) }
}

/// The floor of Link on the map `key`, as the game sees it: that of the room he is in.
pub fn floor_of_link(index: &Value, v: &View) -> Option<(String, String)> {
    let key = v.banc.clone()?;
    let at = v.pos?.map(|x| x as f64);
    let floor = mi::floor_of(index, &key, mi::boss_door(index, &index["layouts"][&key], &key, at).unwrap_or(at))?;
    Some((key, floor))
}

fn known_key(index: &Value, key: &str) -> bool {
    index["layouts"].get(key).is_some() || index["maps"].get(key).is_some()
}

fn folder_of(index: &Value, key: &str) -> String { index["maps"].get(key).and_then(|f| f.as_str()).map(String::from).unwrap_or_else(|| mi::split_banc(key).0) }

/// The maps of a zone, the one of Link's age first.
pub fn zone_keys(index: &Value, zone: &str, age: Option<&str>) -> Vec<String> {
    let mut keys: Vec<String> = index["layouts"].as_object().into_iter().flatten().map(|(k, _)| k).filter(|k| folder_of(index, k) == zone && mi::split_banc(k).2.is_empty()).cloned().collect();
    let first = match age { Some("adult") => "_Adult", _ => "_Child" };
    keys.sort_by_key(|k| (!k.ends_with(first), k.clone()));
    keys
}

/// The map to show: the picked zone's (for Link's age), else Link's own.
pub fn shown_key(app: &App, v: &View, index: &Value) -> Option<String> {
    let link_key = v.banc.as_ref().map(|b| {
        if known_key(index, b) { return b.clone(); }
        let (base, age, _) = mi::split_banc(b);
        let plain = mi::map_key(&format!("{base}{}", age.map(|a| if a == "child" { "_Child" } else { "_Adult" }).unwrap_or("")));
        if known_key(index, &plain) { plain } else { b.clone() }
    });
    if let Some(zone) = app.tracker_page.zone_pick.as_deref().map(crate::tracker::places::picture_zone) {
        if let Some(k) = &link_key { if folder_of(index, k) == zone && index["layouts"].get(k).is_some() { return Some(k.clone()); } }
        return zone_keys(index, zone, v.age).into_iter().next();
    }
    link_key.filter(|k| index["layouts"].get(k).is_some())
}

pub fn build(app: &App, v: &View, index: &Value, key: &str) -> Model {
    let layout = index["layouts"].get(key).cloned();
    let folder = index["maps"].get(key).and_then(|f| f.as_str()).map(String::from).unwrap_or_else(|| mi::split_banc(key).0);
    let rows: HashMap<&str, &CheckRow> = v.rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut points = vec![];
    let mut placed = std::collections::HashSet::new();
    let mut anywhere = std::collections::HashSet::new();
    for (gid, spots) in v.places.iter().flat_map(|p| p.iter()) {
        anywhere.insert(gid.as_str());
        let Some(row) = rows.get(gid.as_str()) else { continue };
        for p in spots.iter().filter(|p| p.map == key) {
            placed.insert(gid.as_str());
            points.push(Point { row: (*row).clone(), x: p.x, y: p.y, z: p.z, floor: "same", shop: None, real: p.real });
        }
    }
    points.sort_by(|a, b| a.row.id.cmp(&b.row.id));
    let here = v.banc.as_deref() == Some(key) || v.banc.as_ref().map(|b| { let (bb, ba, _) = mi::split_banc(b); let (kb, ka, _) = mi::split_banc(key); bb == kb && ba == ka }).unwrap_or(false);
    let link = if here { v.pos.map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]) } else { None };
    // The boss's room is far off the picture: Link is shown at its door, like the boss itself.
    let link = link.map(|p| layout.as_ref().and_then(|l| mi::boss_door(index, l, key, p)).unwrap_or(p));
    let mut floors: Vec<String> = vec![];
    let mut floor = None;
    let (mut left, mut link_floor) = (vec![], None);
    if let Some(l) = &layout {
        let mut fl: Vec<&Value> = l["floors"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
        fl.sort_by(|a, b| a["y"].as_f64().unwrap_or(0.0).total_cmp(&b["y"].as_f64().unwrap_or(0.0)));
        floors = fl.iter().filter_map(|f| f["label"].as_str().map(String::from)).collect();
        if !floors.is_empty() {
            let picked = app.tracker_page.floor.as_ref().filter(|(k, f)| k == key && floors.contains(f)).map(|(_, f)| f.clone());
            // Link's own floor, as the game sees it: that of the room he is in.
            let of_link = link.and_then(|p| app.tracker_page.link_floor(key).or_else(|| mi::floor_of(index, key, p)));
            let shown = picked.or_else(|| of_link.clone()).or_else(|| mi::floor_at(l, None)).unwrap_or_else(|| floors[0].clone());
            let (low, high) = mi::floor_range(l, &shown);
            left = floors.iter().map(|f| {
                let (low, high) = mi::floor_range(l, f);
                let on = || points.iter().filter(|p| low <= p.y && p.y < high && p.row.state != "done");
                (on().filter(|p| matches!(p.row.state, "available" | "partial")).count(), on().count())
            }).collect();
            for p in &mut points { p.floor = if low <= p.y && p.y < high { "same" } else if p.y >= high { "above" } else { "below" }; }
            link_floor = of_link;
            floor = Some(shown);
        }
    }
    let markers: Vec<Value> = layout.as_ref().and_then(|l| l["markers"].as_array()).map(|a| crate::tracker::places::signposts(key, a).into_iter()
        .filter(|m| floors.is_empty() || m["floor"].as_str() == floor.as_deref()).collect()).unwrap_or_default();
    let frame = layout.as_ref().map(mi::frame);
    // Checks sold or won at a shop of the map, in a ring around its marker.
    let spacing = frame.map(|f| (f[3] - f[1]) * 0.018).unwrap_or(2.5);
    let unplaced: Vec<&CheckRow> = v.rows.iter().filter(|r| on_map(&folder, &r.zone) && !placed.contains(r.id.as_str()) && !anywhere.contains(r.id.as_str())).collect();
    let mut taken = std::collections::HashSet::new();
    for m in &markers {
        let Some(prefix) = m["shop"].as_str() else { continue };
        let here: Vec<&&CheckRow> = unplaced.iter().filter(|u| !taken.contains(u.id.as_str()) && (u.en == prefix || u.en.starts_with(&format!("{prefix} ")))).collect();
        let n = here.len();
        for (i, u) in here.iter().enumerate() {
            let a = std::f64::consts::TAU * i as f64 / n.max(1) as f64 - std::f64::consts::FRAC_PI_2;
            let r = if n > 1 { spacing * (1.0 + 0.35 * (n.saturating_sub(6)) as f64 / 2.0) } else { 0.0 };
            points.push(Point { row: (**u).clone(), x: m["x"].as_f64().unwrap_or(0.0) + r * a.cos(), y: m["y"].as_f64().unwrap_or(0.0),
                z: m["z"].as_f64().unwrap_or(0.0) + r * a.sin(), floor: "same", shop: m["label"].as_str().map(String::from), real: None });
            taken.insert(u.id.as_str());
        }
    }
    spread(&mut points, spacing);
    let picture = layout.as_ref().and_then(|l| {
        if let Some(f) = &floor {
            l["floors"].as_array()?.iter().find(|x| x["label"].as_str() == Some(f.as_str())).and_then(|x| x["picture"].as_str().map(|p| (p.to_string(), x["back"].as_str().map(String::from))))
        } else { l["picture"].as_str().map(|p| (p.to_string(), None)) }
    });
    let extent = frame.filter(|_| !floors.is_empty()).map(|f| extent(index, key, f));
    Model { key: key.to_string(), layout, picture, frame, extent, points, markers, floors, floor, left, link_floor, link }
}

/// Where the objects of a dungeon lie, inside the frame of its pictures.
fn extent(index: &Value, key: &str, f: [f64; 4]) -> [f64; 4] {
    let mut e = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in index["rooms"][key]["points"].as_array().into_iter().flatten() {
        let (Some(x), Some(z)) = (p[0].as_f64(), p[2].as_f64()) else { continue };
        if f[0] <= x && x <= f[2] && f[1] <= z && z <= f[3] { e = [e[0].min(x), e[1].min(z), e[2].max(x), e[3].max(z)]; }
    }
    if e[2] - e[0] < 10.0 || e[3] - e[1] < 10.0 { return f; }
    [(e[0] - 4.0).max(f[0]), (e[1] - 4.0).max(f[1]), (e[2] + 4.0).min(f[2]), (e[3] + 4.0).min(f[3])]
}

/// The rooms of a floor, for the dungeons the game has no map of: [min x, min z, max x, max z].
pub fn plan(layout: Option<&Value>, floor: Option<&str>) -> Vec<[f64; 4]> {
    layout.and_then(|l| l["plan"].as_array()).into_iter().flatten()
        .filter(|r| floor.is_none_or(|f| r[0].as_array().is_some_and(|on| on.iter().any(|l| l == f))))
        .filter_map(|r| Some([r[1].as_f64()?, r[2].as_f64()?, r[3].as_f64()?, r[4].as_f64()?])).collect()
}

/// Checks at one spot (the five rewards of the Skulltula house, a shop's shelf): in a small ring
/// around it, so that each can be seen and clicked.
fn spread(points: &mut [Point], spacing: f64) {
    let mut taken = vec![false; points.len()];
    for i in 0..points.len() {
        if taken[i] || points[i].shop.is_some() { continue; }
        let (x, z, f) = (points[i].x, points[i].z, points[i].floor);
        let same: Vec<usize> = (i..points.len()).filter(|&j| !taken[j] && points[j].shop.is_none() && points[j].floor == f && (points[j].x - x).hypot(points[j].z - z) < spacing * 0.35).collect();
        for &j in &same { taken[j] = true; }
        if same.len() < 2 { continue; }
        let r = spacing * (0.65f64).max(0.18 * same.len() as f64);
        for (n, &j) in same.iter().enumerate() {
            let a = std::f64::consts::TAU * n as f64 / same.len() as f64 - std::f64::consts::FRAC_PI_2;
            points[j].x = x + r * a.cos();
            points[j].z = z + r * a.sin();
        }
    }
}

/// The nearest open check to Link on this map (same floor first), with its distance in metres.
pub fn nearest(model: &Model) -> Option<(&Point, f64)> {
    let link = model.link?;
    model.points.iter().filter(|p| p.row.state == "available" && p.floor == "same")
        .map(|p| (p, p.distance(&link)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Metres from Link to a check of this map.
pub fn distance_to(model: &Model, id: &str) -> Option<f64> {
    let link = model.link?;
    model.points.iter().filter(|p| p.row.id == id).map(|p| p.distance(&link)).min_by(f64::total_cmp)
}

/// The checks behind an arrow of the map: (zone, open checks, checks left to do). Open checks are
/// None while no save tells what Link has.
pub fn beyond(v: &View, label: &str) -> Option<(&'static str, Option<usize>, usize)> {
    let zone = super::labels::zone_of_arrow(label)?;
    let there = || v.rows.iter().filter(|r| r.zone == zone || crate::tracker::places::picture_zone(&r.zone) == zone);
    there().next()?;
    let open = there().filter(|r| matches!(r.state, "available" | "partial")).count();
    let known = open > 0 || there().all(|r| matches!(r.state, "done" | "blocked"));
    Some((zone, known.then_some(open), there().filter(|r| r.state != "done").count()))
}

/// « (4 checks disponibles) » under an arrow of the map.
pub fn beyond_text(open: Option<usize>, left: usize) -> String {
    let s = |n: usize| if n > 1 { "s" } else { "" };
    match open {
        _ if left == 0 => tr!("(tout est fait)", "(all done)").into(),
        None => trf!("({left} check{} à faire)", "({left} check{} left)", i18n::s(left)),
        Some(0) => tr!("(aucun check disponible)", "(no check available)").into(),
        Some(n) => trf!(("({n} check{} disponible{})", s(n), s(n)), ("({n} check{} available)", i18n::s(n))),
    }
}

/// What the mouse over a check says of it, under its name: state, hint received, needs, age, night… never what it holds otherwise.
pub fn about(app: &App, v: &View, r: &CheckRow) -> Vec<(String, Color32)> {
    let mut out = vec![(state_text(r), state_color(r))];
    if let Some(h) = hints::text(&hints::all(app), r) { out.push((h, hints::COLOR)); }
    if !matches!(r.state, "done" | "available") {
        match app.tracker.as_ref().and_then(|t| t.needs(v, r)) {
            Some(n) if !n.is_empty() => out.push((trf!("Il te faut : {}", "You need: {}", n.join(" + ")), st::GOLD)),
            Some(_) => out.push(match &r.need { Some(n) => (trf!("Il te faut : {n}", "You need: {n}"), st::GOLD), None => (tr!("Condition non connue", "Unknown condition").into(), st::MUTED) }),
            None => out.push((r.need.as_ref().map(|n| trf!("Il te faut : {n}", "You need: {n}")).unwrap_or_else(|| tr!("Prérequis : calcul en cours…", "Requirements: working them out…").into()), st::GOLD)),
        }
    }
    if let Some(a) = r.age { out.push((trf!("Pour Link {}", "For {} Link", a.to_lowercase()), st::MUTED)); }
    if r.minigame { out.push((tr!("Mini-jeu", "Minigame").into(), st::MUTED)); }
    if r.night && r.state != "done" { out.push((tr!("☾ Visible seulement la nuit", "☾ Only visible at night").into(), st::NIGHT)); }
    out
}

/// A small card beside a point of the map.
pub fn tip(ctx: &egui::Context, id: egui::Id, full: Rect, at: Pos2, title: String, lines: Vec<(String, Color32)>) {
    let tp = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, id));
    let mut gs = vec![tp.layout(title, st::extra(13.0), st::TEXT, 320.0)];
    for (l, col) in lines { gs.push(tp.layout(l, st::semi(12.0), col, 320.0)); }
    let w = gs.iter().map(|g| g.size().x).fold(0.0, f32::max) + 24.0;
    let h = gs.iter().map(|g| g.size().y + 2.0).sum::<f32>() + 16.0;
    let mut tip = Rect::from_min_size(at + Vec2::new(18.0, -h / 2.0), Vec2::new(w, h));
    if tip.right() > full.right() - 8.0 { tip = tip.translate(Vec2::new(-w - 36.0, 0.0)); }
    tip = tip.translate(Vec2::new(0.0, (full.top() + 8.0 - tip.top()).max(0.0) - (tip.bottom() - full.bottom() + 8.0).max(0.0)));
    tp.rect(tip, 10.0, st::alpha(st::BG, 0.96), Stroke::new(1.0, st::alpha(st::NIGHT, 0.6)), egui::StrokeKind::Inside);
    let mut y = tip.top() + 8.0;
    for g in gs { let hh = g.size().y; tp.galley(Pos2::new(tip.left() + 12.0, y), g, st::TEXT); y += hh + 2.0; }
}

pub fn texture(app: &mut App, ctx: &egui::Context, path: &std::path::Path) -> Option<egui::TextureHandle> {
    if let Some(t) = app.ext.map_textures.get(path) { return Some(t.clone()); }
    let img = image::open(path).ok()?.to_rgba8();
    app.ext.map_drawn.insert(path.to_path_buf(), drawn(&img));
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    let t = ctx.load_texture(path.to_string_lossy(), ci, egui::TextureOptions::LINEAR);
    app.ext.map_textures.insert(path.to_path_buf(), t.clone());
    Some(t)
}

/// The part of a picture that is not see-through, as fractions of its sides.
fn drawn(img: &image::RgbaImage) -> [f64; 4] {
    let (w, h) = img.dimensions();
    let mut e = [w, h, 0, 0];
    for (x, y, p) in img.enumerate_pixels() { if p.0[3] > 40 { e = [e[0].min(x), e[1].min(y), e[2].max(x + 1), e[3].max(y + 1)]; } }
    if e[0] >= e[2] { return [0.0, 0.0, 1.0, 1.0]; }
    [e[0] as f64 / w as f64, e[1] as f64 / h as f64, e[2] as f64 / w as f64, e[3] as f64 / h as f64]
}

/// The world all the floors of a dungeon take on their pictures, once these are made.
fn drawn_extent(app: &mut App, ctx: &egui::Context, model: &Model, frame: [f64; 4]) -> Option<[f64; 4]> {
    let floors = model.layout.as_ref()?["floors"].as_array()?;
    let mut paths = vec![];
    for f in floors {
        let Some(member) = f["picture"].as_str() else { continue };
        // Asked for all of them at once: the next floor is ready when Link gets there.
        paths.push(app.tracker.as_ref()?.picture(member, f["back"].as_str()));
    }
    let mut e = [1.0f64, 1.0, 0.0, 0.0];
    for p in paths.into_iter().collect::<Option<Vec<_>>>().filter(|p| !p.is_empty())? {
        let _ = texture(app, ctx, &p)?;
        let d = app.ext.map_drawn.get(&p)?;
        e = [e[0].min(d[0]), e[1].min(d[1]), e[2].max(d[2]), e[3].max(d[3])];
    }
    let (w, h) = (frame[2] - frame[0], frame[3] - frame[1]);
    Some([frame[0] + e[0] * w, frame[1] + e[1] * h, frame[0] + e[2] * w, frame[1] + e[3] * h])
}

#[derive(Clone, Default)]
pub struct Cam { pub pan: Vec2, pub zoom: f32, pub key: String }

/// Draw the game map in `full` (the window, or the detached map). `progress` 0..1 is the fade-in.
#[allow(clippy::too_many_arguments)]
pub fn draw(app: &mut App, ui: &mut egui::Ui, full: Rect, v: &View, model: &Model, progress: f32, area_right: f32, main: bool) {
    let ctx = ui.ctx().clone();
    let painter = ui.painter_at(full);
    let t = ui.input(|i| i.time) as f32;
    let a = progress.clamp(0.0, 1.0);
    let id = egui::Id::new(("gamemap-cam", main));
    let mut cam: Cam = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    if cam.key != model.key { cam = Cam { key: model.key.clone(), ..Default::default() }; }
    let Some(frame) = model.frame else { return };
    let fh = frame[3] - frame[1];
    let user_zoom = if cam.zoom > 0.0 { cam.zoom } else { 1.0 };
    // A dungeon is seen whole, at the same size on every floor, clear of the title and of the buttons.
    let dungeon = model.extent.is_some();
    let seen = if dungeon { drawn_extent(app, &ctx, model, frame).or(model.extent) } else { None }.unwrap_or(frame);
    let clear = if main { Rect::from_min_max(full.min + Vec2::new(24.0, 212.0), Pos2::new(area_right - 12.0, full.bottom() - 150.0)) } else { Rect::from_min_max(full.min + Vec2::new(12.0, 66.0), full.max - Vec2::splat(16.0)) };
    let whole = (clear.height().max(80.0) as f64 / (seen[3] - seen[1])).min(clear.width().max(80.0) as f64 / (seen[2] - seen[0])) as f32;
    let s = if dungeon { whole } else { (full.height() as f64 * 1.05 / fh) as f32 } * user_zoom * (0.85 + 0.15 * a);
    let centre_w = model.link.filter(|_| !dungeon || (user_zoom > 1.0 && !model.link_elsewhere())).map(|l| (l[0], l[2])).unwrap_or(((seen[0] + seen[2]) / 2.0, (seen[1] + seen[3]) / 2.0));
    // The camera stays on Link with no delay; it only glides over a big jump (warp, door).
    let cid = egui::Id::new(("gm-centre", main, &model.key));
    let target = (centre_w.0 as f32, centre_w.1 as f32);
    let prev: (f32, f32) = ctx.data(|d| d.get_temp(cid)).unwrap_or(target);
    let jump = ((target.0 - prev.0).powi(2) + (target.1 - prev.1).powi(2)).sqrt();
    let (cx, cz) = if jump * s > 120.0 {
        let k = (ui.input(|i| i.stable_dt) / 0.12).clamp(0.0, 1.0);
        ctx.request_repaint();
        (prev.0 + (target.0 - prev.0) * k, prev.1 + (target.1 - prev.1) * k)
    } else { target };
    ctx.data_mut(|d| d.insert_temp(cid, (cx, cz)));
    let middle = if dungeon { clear.center() } else { Pos2::new(full.left() + (area_right - full.left()) / 2.0, full.top() + full.height() * if main { 0.54 } else { 0.5 }) };
    // Drag, wheel, double-click to recentre. Taken before the checks, which lie over it.
    let area = Rect::from_min_max(Pos2::new(full.left(), full.top() + if main { 90.0 } else { 0.0 }), Pos2::new(area_right, full.bottom()));
    let resp = ui.interact(area, egui::Id::new(("gm-drag", main)), egui::Sense::click_and_drag());
    if resp.dragged() { cam.pan += resp.drag_delta(); }
    if resp.contains_pointer() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 { cam.zoom = (user_zoom * (1.0 + scroll * 0.002)).clamp(0.4, 4.0); }
    }
    if resp.double_clicked() { cam.pan = Vec2::ZERO; cam.zoom = 0.0; }
    // A check picked in the list comes into view.
    if main && app.tracker_page.look_at.is_some() {
        if let Some(p) = model.points.iter().find(|p| Some(&p.row.id) == app.tracker_page.look_at.as_ref()) {
            app.tracker_page.look_at = None;
            let from_middle = Vec2::new((p.x as f32 - cx) * s, (p.z as f32 - cz) * s);
            if !area.shrink2(Vec2::new(70.0, 130.0)).contains(middle + cam.pan + from_middle) { cam.pan = -from_middle; }
        }
    }
    let goal = middle + cam.pan;
    let to_screen = |x: f64, z: f64| -> Pos2 { goal + Vec2::new((x as f32 - cx) * s, (z as f32 - cz) * s) };
    // The picture.
    let pic_rect = Rect::from_min_max(to_screen(frame[0], frame[1]), to_screen(frame[2], frame[3]));
    let picture = model.picture.as_ref().and_then(|(m, b)| app.tracker.as_ref().and_then(|svc| svc.picture(m, b.as_deref())));
    match picture.and_then(|p| texture(app, &ctx, &p)) {
        Some(tex) => { painter.image(tex.id(), pic_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_gray((205.0 * a) as u8).gamma_multiply(a)); }
        None if !plan(model.layout.as_ref(), model.floor.as_deref()).is_empty() => {
            // The game has no map of this dungeon: its rooms, as a plain plan.
            for r in plan(model.layout.as_ref(), model.floor.as_deref()) {
                let room = Rect::from_min_max(to_screen(r[0], r[1]), to_screen(r[2], r[3]));
                painter.rect(room, 6.0, st::alpha(st::LAND, a), Stroke::new(1.5, st::alpha(st::EDGE, a)), egui::StrokeKind::Inside);
            }
        }
        None => {
            painter.rect(pic_rect, 18.0, st::alpha(st::LAND, a), Stroke::new(1.0, st::alpha(st::EDGE, a)), egui::StrokeKind::Inside);
            if model.picture.is_some() { painter.text(pic_rect.center(), Align2::CENTER_CENTER, tr!("Carte du jeu en préparation…", "Preparing the game map…"), st::semi(14.0), st::alpha(st::MUTED, a)); }
        }
    }
    // Words step aside for one another, and as far as they can for the dots.
    let dots: Vec<Rect> = model.points.iter().filter(|p| p.floor == "same").map(|p| Rect::from_center_size(to_screen(p.x, p.z), Vec2::splat(17.0)))
        .chain(model.markers.iter().map(|m| Rect::from_center_size(to_screen(m["x"].as_f64().unwrap_or(0.0), m["z"].as_f64().unwrap_or(0.0)), Vec2::splat(17.0)))).collect();
    let view = Rect::from_min_max(full.min, Pos2::new(area_right.max(full.left() + 1.0), full.bottom()));
    let mut words: Vec<Rect> = vec![];
    // Markers: exits and places of the game's map.
    let mut hovered: Option<(String, Vec<(String, Color32)>, Pos2)> = None;
    let mut go: Option<&'static str> = None;
    for m in &model.markers {
        let p = to_screen(m["x"].as_f64().unwrap_or(0.0), m["z"].as_f64().unwrap_or(0.0));
        if !full.contains(p) { continue; }
        let marker = m["label"].as_str().unwrap_or("");
        let label = super::labels::marker(marker);
        match m["kind"].as_str() {
            Some("exit") | Some("dungeon") => {
                // The game turns its arrows to the left.
                let rot = -(m["rotate"].as_f64().unwrap_or(0.0) as f32).to_radians();
                let dir = Vec2::angled(rot - std::f32::consts::FRAC_PI_2);
                let pts = vec![p + dir * 10.0, p + dir.rot90() * 6.0 - dir * 4.0, p - dir.rot90() * 6.0 - dir * 4.0];
                painter.add(Shape::convex_polygon(pts, st::alpha(if m["kind"] == "dungeon" { st::GOLD } else { st::TEXT }, a), Stroke::new(1.5, st::alpha(st::BG, a))));
                let behind = beyond(v, marker);
                let c = if behind.is_some_and(|(_, open, _)| open.is_some_and(|n| n > 0)) { st::GREEN } else { st::MUTED };
                let mut hit = Rect::from_center_size(p, Vec2::splat(22.0));
                // A dead end keeps its words for the mouse.
                if m["quiet"] != true {
                    let (name, count) = (painter.layout_no_wrap(label.clone(), st::extra(11.0), st::TEXT).size(), behind.map(|(_, open, left)| beyond_text(open, left)));
                    let wide = count.as_ref().map(|t| painter.layout_no_wrap(t.clone(), st::extra(10.5), c).size().x).unwrap_or(0.0).max(name.x);
                    let size = Vec2::new(wide + 4.0, if count.is_some() { 27.0 } else { 14.0 });
                    // The words stay whole beside the edges of the map.
                    let room = (view.right() - size.x / 2.0 - 4.0).max(view.left() + size.x / 2.0 + 4.0);
                    let spots: Vec<Rect> = around(p, size, 8.0, true).into_iter().map(|r| Rect::from_center_size(Pos2::new(r.center().x.clamp(view.left() + size.x / 2.0 + 4.0, room), r.center().y), size)).collect();
                    let r = free_spot(&spots, &words, &dots, view);
                    words.push(r);
                    hit = hit.union(r);
                    shadow_text(&painter, Pos2::new(r.center().x, r.top() + 7.0), &label, st::extra(11.0), st::alpha(st::TEXT, a));
                    if let Some(t) = count { shadow_text(&painter, Pos2::new(r.center().x, r.top() + 20.0), &t, st::extra(10.5), st::alpha(c, a)); }
                }
                // What waits behind it; a click opens that zone's map.
                if let Some((zone, open, left)) = behind {
                    if main && area.contains(p) {
                        let resp = ui.interact(hit.intersect(area), egui::Id::new(("gm-exit", &label, m["x"].as_f64().map(f64::to_bits), m["z"].as_f64().map(f64::to_bits))), egui::Sense::click());
                        if resp.hovered() { hovered = Some((label.clone(), vec![(open.map(|n| trf!(("{n} disponible{} · ", if n > 1 { "s" } else { "" }), ("{n} available · "))).unwrap_or_default() + &trf!("{left} à faire", "{left} left"), c), (tr!("Clique pour voir cette carte", "Click to see this map").into(), st::MUTED)], p)); }
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { go = Some(zone); }
                        continue;
                    }
                }
            }
            _ => {
                painter.circle(p, 7.0, st::alpha(Color32::from_rgb(0x6F, 0xB7, 0xD8), a), Stroke::new(1.5, st::alpha(st::BG, a)));
                painter.circle_filled(p, 2.5, st::alpha(Color32::WHITE, a));
            }
        }
        if ui.rect_contains_pointer(Rect::from_center_size(p, Vec2::splat(18.0))) { hovered = Some((label, vec![], p)); }
    }
    // Next advised check: dashed path from Link.
    // The objective the player chose comes first; in another zone, the arrow that leads there.
    let target = super::tracker::target(app, v);
    let end = match target {
        // On another floor, its button stands out instead.
        Some(t) if model.spot(&t.id).is_some_and(|p| p.floor != "same") => None,
        Some(t) => model.spot(&t.id).map(|p| (p.x, p.z)).or_else(|| model.markers.iter()
            .find(|m| m["label"].as_str().and_then(super::labels::zone_of_arrow) == Some(crate::tracker::places::picture_zone(&t.zone)))
            .and_then(|m| Some((m["x"].as_f64()?, m["z"].as_f64()?)))),
        None => nearest(model).map(|(p, _)| (p.x, p.z)),
    };
    if let (None, Some(_), Some(e)) = (model.link, target, end) {
        painter.circle_stroke(to_screen(e.0, e.1), 15.0, Stroke::new(2.0, st::alpha(st::GOLD, a)));
    }
    if let (Some(link), Some(e)) = (model.link, end) {
        let p0 = to_screen(link[0], link[2]);
        let p1 = to_screen(e.0, e.1);
        if (p1 - p0).length() > 6.0 {
            let ctrl = p0.lerp(p1, 0.5) + (p1 - p0).rot90().normalized() * (p1 - p0).length() * 0.2;
            let pts: Vec<Pos2> = (0..=24).map(|i| { let u = i as f32 / 24.0; p0.lerp(ctrl, u).lerp(ctrl.lerp(p1, u), u) }).collect();
            marching(&painter, &pts, Stroke::new(2.5, st::alpha(st::GOLD, a)), 6.0, (t / 1.6).fract() * 12.0);
        }
        painter.circle_stroke(p1, 15.0, Stroke::new(2.0, st::alpha(st::GOLD, a)));
    }
    // Checks.
    let mut clicked: Option<CheckRow> = None;
    let mut pills: Vec<(Pos2, String)> = vec![];
    let hinted = hints::all(app);
    let order = |p: &&Point| match p.row.state { "done" => 0, "blocked" | "unknown" => 1, _ => 2 };
    // A dungeon's other floors keep their checks: they would fall beside this one's rooms.
    let mut sorted: Vec<&Point> = model.points.iter().filter(|p| p.floor == "same").collect();
    sorted.sort_by_key(order);
    // The light of a hint stays under every check, its neighbours included.
    for p in sorted.iter().filter(|p| hints::shines(&hinted, &p.row)) { hints::glow(&painter, to_screen(p.x, p.z), 8.0, t, a); }
    for (n, p) in sorted.iter().enumerate() {
        let c = to_screen(p.x, p.z);
        if !full.expand(20.0).contains(c) { continue; }
        let al = a;
        match p.row.state {
            "available" | "partial" => {
                let tw = 0.725 + 0.275 * ((t / 2.8 + n as f32 * 0.21) * std::f32::consts::TAU).cos();
                let col = if p.row.state == "partial" { st::AMBER } else { st::GREEN };
                painter.circle_filled(c, 16.0, st::alpha(col, 0.16 * al * tw));
                painter.circle(c, 8.0, st::alpha(col, al * tw), Stroke::new(2.5, st::alpha(st::BG, al)));
            }
            "done" => { painter.circle(c, 6.5, st::alpha(st::BG, 0.5 * al), Stroke::new(2.5, st::alpha(st::DONE.lerp_to_gamma(Color32::WHITE, 0.25), al))); }
            _ => {
                painter.circle(c, 6.5, st::alpha(st::LOCKED, al), Stroke::new(2.0, st::alpha(st::BG, al)));
                if let Some(need) = &p.row.need { pills.push((c, need.clone())); }
            }
        }
        if p.row.night && p.row.state != "done" {
            dashed_circle(&painter, c, 13.0, Stroke::new(1.5, st::alpha(st::NIGHT, al)), 3.0);
            painter.text(c + Vec2::new(-13.0, -12.0), Align2::CENTER_CENTER, "☾", st::text(12.0), st::alpha(st::NIGHT, al));
        }
        let r = Rect::from_center_size(c, Vec2::splat(20.0));
        if c.x < area_right && c.y > full.top() + if main { 90.0 } else { 0.0 } {
            if app.tracker_page.pointed.as_ref() == Some(&p.row.id) { painter.circle_stroke(c, 18.0 + 2.0 * (t * 4.0).sin(), Stroke::new(1.5, st::alpha(st::TEXT, a))); }
            let resp = ui.interact(r, egui::Id::new(("gm-pt", main, &p.row.id, n)), egui::Sense::click());
            if resp.hovered() {
                let mut lines = about(app, v, &p.row);
                if let Some(sh) = &p.shop { lines.push((i18n::t(sh).to_string(), st::MUTED)); }
                if let Some(l) = model.link { lines.push((trf!("À {} m de Link", "{} m from Link", p.distance(&l).round()), st::MUTED)); }
                hovered = Some((p.row.name.clone(), lines, c));
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { clicked = Some(p.row.clone()); }
        }
    }
    // What blocks the closest checks: gold pills (at most 6, nearest to Link or the centre first).
    let centre = model.link.map(|l| to_screen(l[0], l[2])).unwrap_or(goal);
    pills.sort_by(|x, y| x.0.distance(centre).total_cmp(&y.0.distance(centre)));
    pills.truncate(6);
    // Placed from the left to the right of the map, whoever is closest: they do not jump as Link walks.
    pills.sort_by(|x, y| x.0.x.total_cmp(&y.0.x));
    for (c, need) in pills {
        let g = painter.layout_no_wrap(need, st::extra(11.0), st::alpha(st::GOLD, a));
        let size = Vec2::new(g.size().x + 16.0, 20.0);
        let pill = free_spot(&around(c, size, 11.0, false), &words, &dots, view);
        words.push(pill);
        // Too far from its check to be read as its own: a line ties them.
        let near = pill.clamp(c);
        if near.distance(c) > 14.0 { painter.line_segment([c + (near - c).normalized() * 8.0, near], Stroke::new(1.5, st::alpha(st::GOLD, 0.8 * a))); }
        painter.rect(pill, 10.0, st::alpha(st::BG, 0.92 * a), Stroke::new(1.0, st::alpha(st::GOLD, a)), egui::StrokeKind::Inside);
        painter.galley(pill.center() - g.size() / 2.0, g, st::GOLD);
    }
    // Link.
    if let Some(l) = model.link {
        let c = to_screen(l[0], l[2]);
        let ph = (t / 2.0).fract();
        let la = if model.link_elsewhere() { a * 0.35 } else { a };
        painter.circle_filled(c, 26.0 * (0.6 + 1.8 * ph) * 0.5, st::alpha(st::GOLD, la * 0.25 * (1.0 - ph)));
        let ang = v.heading.map(|h| h as f32 + std::f32::consts::FRAC_PI_2).unwrap_or(0.0);
        // Turn the short way round, quickly.
        let rid = egui::Id::new(("gm-link-rot", main));
        let last: f32 = ctx.data(|d| d.get_temp(rid)).unwrap_or(ang);
        let mut goal_a = ang;
        while goal_a - last > std::f32::consts::PI { goal_a -= std::f32::consts::TAU; }
        while last - goal_a > std::f32::consts::PI { goal_a += std::f32::consts::TAU; }
        let k = (ui.input(|i| i.stable_dt) / 0.06).clamp(0.0, 1.0);
        let ang = last + (goal_a - last) * k;
        if (goal_a - ang).abs() > 0.01 { ctx.request_repaint(); }
        ctx.data_mut(|d| d.insert_temp(rid, ang));
        let rot = |d: Vec2| { let (sn, cs) = ang.sin_cos(); c + Vec2::new(d.x * cs - d.y * sn, d.x * sn + d.y * cs) * 1.5 };
        let arrow = [rot(Vec2::new(0.0, -12.0)), rot(Vec2::new(9.0, 8.0)), rot(Vec2::new(0.0, 3.0)), rot(Vec2::new(-9.0, 8.0))];
        painter.add(Shape::convex_polygon(vec![arrow[0], arrow[1], arrow[2]], st::alpha(st::GOLD, la), Stroke::NONE));
        painter.add(Shape::convex_polygon(vec![arrow[0], arrow[2], arrow[3]], st::alpha(st::GOLD, la), Stroke::NONE));
        let mut o = arrow.to_vec(); o.push(arrow[0]);
        painter.add(Shape::line(o, Stroke::new(2.0, st::alpha(st::BG, la))));
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
    // Tooltip.
    if let Some((title, lines, c)) = hovered { tip(&ctx, egui::Id::new(("gm-tip", main)), full, c, title, lines); }
    ctx.data_mut(|d| d.insert_temp(id, cam));
    if let Some(r) = clicked {
        app.tracker_page.tab = 0;
        super::tracker::aim_at(app, v, &r);
    } else if let Some(z) = go { app.tracker_page.open_zone(z); }
}

/// Floor buttons of a dungeon map (right of the map area, under the title, which can be long): the
/// checks left on each floor, a ring around Link's own, a gold dot where the objective is.
pub fn floor_bar(app: &mut App, ui: &mut egui::Ui, v: &View, model: &Model, at: Pos2) {
    if model.floors.len() < 2 { return; }
    let target = super::tracker::target(app, v).and_then(|t| model.spot(&t.id)).map(|p| p.y);
    let hinted = hints::all(app);
    let mut x = at.x;
    for (n, f) in model.floors.iter().enumerate().rev() {
        let on = model.floor.as_deref() == Some(f.as_str());
        let r = Rect::from_min_size(Pos2::new(x - 44.0, at.y), Vec2::new(44.0, 32.0));
        let resp = ui.interact(r, egui::Id::new(("floor", f)), egui::Sense::click());
        let link = model.link_floor.as_ref() == Some(f);
        ui.painter().rect(r, 16.0, if on { st::GOLD } else { st::alpha(st::SURFACE, 0.92) }, Stroke::new(if link { 2.0 } else { 1.0 }, if link { st::GOLD } else { st::LINE }), egui::StrokeKind::Inside);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, mi::floor_fr(f), st::extra(12.0), if on { st::GOLD_INK } else { st::TEXT });
        let (open, left) = model.left.get(n).copied().unwrap_or_default();
        let c = Pos2::new(r.center().x, r.bottom() + 11.0);
        if left > 0 { shadow_text(ui.painter(), c, &if open > 0 { open } else { left }.to_string(), st::extra(11.0), if open > 0 { st::GREEN } else { st::MUTED }); }
        let range = model.layout.as_ref().map(|l| mi::floor_range(l, f));
        if target.zip(range).is_some_and(|(y, (low, high))| low <= y && y < high) { ui.painter().circle(Pos2::new(r.right() - 5.0, r.top() + 4.0), 5.0, st::GOLD, Stroke::new(2.0, st::BG)); }
        if range.is_some_and(|(low, high)| model.points.iter().any(|p| low <= p.y && p.y < high && hints::shines(&hinted, &p.row))) { hints::star(ui.painter(), Pos2::new(r.left() + 5.0, r.top() + 4.0), 8.0, hints::COLOR); }
        let s = |n: usize| if n > 1 { "s" } else { "" };
        let mut words = if left == 0 { tr!("Tout est fait à cet étage", "Everything is done on this floor").to_string() } else { trf!(("{left} check{} à faire, dont {open} accessible{}", s(left), s(open)), ("{left} check{} left, {open} available", i18n::s(left))) };
        if link { words.insert_str(0, tr!("Link est ici. ", "Link is here. ")); }
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(words).clicked() {
            app.tracker_page.floor = Some((model.key.clone(), f.clone()));
        }
        x -= 50.0;
    }
}

pub fn state_text(r: &CheckRow) -> String {
    if r.manual { return tr!("Coché à la main", "Ticked by hand").into(); }
    match r.state { "done" => tr!("Fait", "Done"), "available" => tr!("Accessible", "Available"), "partial" => tr!("En partie accessible", "Partly available"), "blocked" => tr!("Pas encore accessible", "Not available yet"), _ => tr!("Accès inconnu", "Access unknown") }.into()
}
pub fn state_color(r: &CheckRow) -> Color32 {
    match r.state { "available" => st::GREEN, "partial" => st::AMBER, "done" => st::DONE, _ => st::MUTED }
}

/// Where words can stand around a point, the best place first: an exit's under its arrow, a check's
/// at its right. Further rings come after.
fn around(c: Pos2, size: Vec2, gap: f32, under: bool) -> Vec<Rect> {
    let (w, h) = (size.x / 2.0, size.y / 2.0);
    let at = |x: f32, y: f32| Rect::from_center_size(c + Vec2::new(x, y), size);
    let mut out = vec![];
    for g in [gap, gap + 14.0, gap + 30.0, gap + 50.0] {
        let (right, left, below, above) = (at(g + w, 0.0), at(-g - w, 0.0), at(0.0, g + h), at(0.0, -g - h));
        out.extend(if under { [below, above, right, left] } else { [right, left, below, above] });
        let (x, y) = (w + g * 0.4, g + h);
        out.extend([at(x, y), at(x, -y), at(-x, y), at(-x, -y)]);
    }
    out
}

/// The first of `spots` clear of the other words, of the dots and of the edges; else the one that hides least.
fn free_spot(spots: &[Rect], words: &[Rect], dots: &[Rect], view: Rect) -> Rect {
    let common = |a: &Rect, b: &Rect| { let i = a.intersect(*b); if i.is_positive() { i.area() } else { 0.0 } };
    let cost = |n: usize, r: &Rect| words.iter().map(|w| common(&r.expand(2.0), w)).sum::<f32>() * 10.0 + dots.iter().map(|d| common(r, d)).sum::<f32>()
        + (r.area() - common(r, &view)) * 2.0 + n as f32 * 4.0;
    spots.iter().enumerate().map(|(n, r)| (cost(n, r), r)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| *x.1).unwrap_or(Rect::NOTHING)
}

fn shadow_text(p: &egui::Painter, at: Pos2, s: &str, font: egui::FontId, c: Color32) {
    p.text(at + Vec2::new(1.0, 1.0), Align2::CENTER_CENTER, s, font.clone(), st::alpha(Color32::BLACK, c.a() as f32 / 255.0 * 0.85));
    p.text(at, Align2::CENTER_CENTER, s, font, c);
}

fn dashed_circle(p: &egui::Painter, c: Pos2, r: f32, stroke: Stroke, dash: f32) {
    let n = ((std::f32::consts::TAU * r) / dash).max(8.0) as usize;
    for i in (0..n).step_by(2) {
        let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
        p.line_segment([c + Vec2::angled(a0) * r, c + Vec2::angled(a1) * r], stroke);
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    fn row(zone: &str, state: &'static str) -> CheckRow {
        CheckRow { id: format!("{zone}{state}"), name: String::new(), en: String::new(), zone: zone.into(), zone_fr: String::new(), age: None, state, manual: false, night: false, minigame: false, mixed: true, need: None }
    }
    #[test]
    fn words_step_aside() {
        let view = Rect::from_min_max(Pos2::ZERO, Pos2::new(1200.0, 700.0));
        // The plain: two songs wait at one spot, a third stands on the arrow of the village.
        let (gate, song) = (Pos2::new(1135.0, 68.0), Pos2::new(1052.0, 89.0));
        let checks = [Pos2::new(752.0, 127.0), Pos2::new(760.0, 127.0), song, Pos2::new(1040.0, 100.0), Pos2::new(1050.0, 75.0)];
        let dots: Vec<Rect> = checks.iter().chain([&gate]).map(|c| Rect::from_center_size(*c, Vec2::splat(17.0))).collect();
        let mut words = vec![free_spot(&around(gate, Vec2::new(125.0, 27.0), 8.0, true), &[], &dots, view)];
        for c in checks { let r = free_spot(&around(c, Vec2::new(115.0, 20.0), 11.0, false), &words, &dots, view); words.push(r); }
        for (i, a) in words.iter().enumerate() {
            assert!(view.contains_rect(*a), "{a:?}");
            assert!(words[..i].iter().all(|b| !a.intersect(*b).is_positive()), "{i} {words:?}");
        }
        // Alone, they stay where they always were: under the arrow, at the right of the check.
        assert_eq!(free_spot(&around(song, Vec2::new(100.0, 20.0), 11.0, false), &[], &[], view).left(), song.x + 11.0);
        assert_eq!(free_spot(&around(song, Vec2::new(100.0, 27.0), 8.0, true), &[], &[], view).top(), song.y + 8.0);
    }
    #[test]
    fn arrows_count_what_is_behind_them() {
        let v = View { rows: vec![row("KokiriForest", "available"), row("KokiriForest", "partial"), row("KokiriForest", "blocked"), row("KokiriForest", "done"), row("TempleOfTime", "available"), row("Market", "done")], ..Default::default() };
        assert_eq!(beyond(&v, "Vers Forêt Kokiri"), Some(("KokiriForest", Some(2), 3)));
        // The Temple of Time is on the town's map.
        assert_eq!(beyond(&v, "Vers Bourg d'Hyrule"), Some(("Market", Some(1), 1)));
        assert_eq!(beyond(&v, "Vers Lac Hylia"), None);
        assert_eq!(beyond(&v, "Sortie"), None);
        assert_eq!([beyond_text(Some(4), 9), beyond_text(Some(1), 1), beyond_text(Some(0), 3), beyond_text(None, 3), beyond_text(Some(0), 0)],
            ["(4 checks disponibles)", "(1 check disponible)", "(aucun check disponible)", "(3 checks à faire)", "(tout est fait)"]);
        let v = View { rows: vec![row("KokiriForest", "unknown"), row("KokiriForest", "done")], ..Default::default() };
        assert_eq!(beyond(&v, "Vers Forêt Kokiri"), Some(("KokiriForest", None, 1)));
    }
}
