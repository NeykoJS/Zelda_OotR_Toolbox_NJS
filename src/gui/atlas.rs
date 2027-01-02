//! « Tout Hyrule »: every map of the game on one board, laid out roughly as the land is, with all
//! the checks at their places. Drag, zoom with the wheel, click a check to aim at it or a map to open it.
use super::app::App;
use super::{gamemap, hints};
use super::style as st;
use super::tracker::{CheckRow, View};
use crate::tracker::map_index as mi;
use crate::tracker::places::picture_zone;
use egui::{Align2, Color32, Pos2, Rect, Stroke, Vec2};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};

/// Zones on the board, row by row; the last row takes those the list does not know.
const BOARD: [[&str; 7]; 5] = [
    ["SpiritTemple", "GerudoTrainingGround", "InsideGanonCastle", "GanonCastle", "FireTemple", "DeathMountainCrater", "IceCavern"],
    ["DesertColossus", "GerudoFortress", "HyruleCastle", "DodongoCavern", "DeathMountainTrail", "GoronCity", "ZoraFountain"],
    ["HountedWasteland", "GerudoValley", "Market", "KakarikoVillage", "Graveyard", "ZoraDomain", "InsideJabuJabuBelly"],
    ["WaterTemple", "LonLonRanch", "HyruleField", "BottomOfTheWell", "ShadowTemple", "ZoraRiver", "ForestTemple"],
    ["LakeHylia", "DreamWorld", "InsideTheDekuTree", "KokiriForest", "LostWood", "SacredForestMeadow", ""],
];
const TILE: Vec2 = Vec2::new(300.0, 216.0);
/// Room above each map for its name, and between two maps.
const NAME: f32 = 46.0;
const GAP: f32 = 24.0;

/// A check on a map: its place in the map's picture, 0..1 both ways.
struct Dot { row: usize, at: Vec2, floor: Option<String> }
struct Tile { zone: String, cell: (usize, usize), key: Option<String>, picture: Option<(String, Option<String>)>, plan: Vec<Rect>, dots: Vec<Dot>, open: usize, left: usize, total: usize }

/// The board, kept until the tracker's next turn, and the camera over it.
#[derive(Default)]
pub struct State { made_for: Option<(u64, usize, bool, Option<&'static str>)>, tiles: Arc<Vec<Tile>>, centre: Vec2, zoom: f32, goal: Option<(Vec2, f32)> }

fn origin(cell: (usize, usize)) -> Vec2 { Vec2::new(cell.0 as f32 * (TILE.x + GAP), cell.1 as f32 * (TILE.y + NAME + GAP) + NAME) }
fn board_size(rows: usize) -> Vec2 { Vec2::new(7.0 * (TILE.x + GAP) - GAP, rows as f32 * (TILE.y + NAME + GAP) - GAP) }

/// Dots without a place on a picture: in lines from the bottom, or filling a map that has none.
fn in_lines(n: usize, whole: bool) -> Vec<Vec2> {
    let per = if whole { ((n as f32 * TILE.x / TILE.y).sqrt().ceil() as usize).max(1) } else { 16 };
    let lines = n.div_ceil(per);
    (0..n).map(|i| {
        let (c, l) = (i % per, i / per);
        let in_line = if l + 1 == lines { n - l * per } else { per };
        let x = 0.5 + (c as f32 - (in_line as f32 - 1.0) / 2.0) * if whole { 0.84 / per as f32 } else { 0.056 };
        let y = if whole { 0.5 + (l as f32 - (lines as f32 - 1.0) / 2.0) * 0.84 / lines.max(3) as f32 } else { 0.94 - l as f32 * 0.075 };
        Vec2::new(x, y)
    }).collect()
}

fn make(app: &App, v: &View, index: Option<&Value>) -> Vec<Tile> {
    let mut cells: Vec<(String, (usize, usize))> = BOARD.iter().enumerate().flat_map(|(y, l)| l.iter().enumerate().filter(|(_, z)| !z.is_empty()).map(move |(x, z)| (z.to_string(), (x, y)))).collect();
    for r in &v.rows {
        let z = picture_zone(&r.zone);
        if !cells.iter().any(|c| c.0 == z) { let n = cells.iter().filter(|c| c.1 .1 >= BOARD.len()).count(); cells.push((z.to_string(), (n % 7, BOARD.len() + n / 7))); }
    }
    let number: HashMap<&str, usize> = v.rows.iter().enumerate().map(|(i, r)| (r.id.as_str(), i)).collect();
    cells.into_iter().filter_map(|(zone, cell)| {
        let mine: Vec<usize> = v.rows.iter().enumerate().filter(|(_, r)| picture_zone(&r.zone) == zone).map(|(i, _)| i).collect();
        if mine.is_empty() { return None; }
        let keys = index.map(|i| gamemap::zone_keys(i, &zone, v.age)).unwrap_or_default();
        let mut dots = vec![];
        let mut placed: HashSet<usize> = HashSet::new();
        let mut picture = None;
        let mut plan = vec![];
        // Both ages: what only the other one sees is on the board too.
        for (n, key) in keys.iter().enumerate() {
            let Some(index) = index else { break };
            let m = gamemap::build(app, v, index, key);
            if n == 0 { picture = m.picture.clone(); }
            let Some(f) = m.frame else { continue };
            let within = |x: f64, z: f64| Pos2::new(((x - f[0]) / (f[2] - f[0])) as f32, ((z - f[1]) / (f[3] - f[1])) as f32);
            if n == 0 { plan = gamemap::plan(m.layout.as_ref(), None).iter().map(|p| Rect::from_min_max(within(p[0], p[1]), within(p[2], p[3]))).collect(); }
            for p in &m.points {
                let Some(&row) = number.get(p.row.id.as_str()) else { continue };
                if picture_zone(&p.row.zone) != zone || !placed.insert(row) { continue; }
                let at = within(p.x, p.z).to_vec2();
                let floor = if m.floors.len() > 1 { m.layout.as_ref().and_then(|l| mi::floor_at(l, Some(p.y))) } else { None };
                dots.push(Dot { row, at: at.clamp(Vec2::splat(0.02), Vec2::splat(0.98)), floor });
            }
        }
        let loose: Vec<usize> = mine.iter().copied().filter(|i| !placed.contains(i)).collect();
        for (row, at) in loose.iter().zip(in_lines(loose.len(), dots.is_empty())) { dots.push(Dot { row: *row, at, floor: None }); }
        // Open checks are drawn last, over the others.
        dots.sort_by_key(|d| match v.rows[d.row].state { "done" => 0, "available" | "partial" => 2, _ => 1 });
        let count = |f: &dyn Fn(&CheckRow) -> bool| mine.iter().filter(|i| f(&v.rows[**i])).count();
        Some(Tile { open: count(&|r| matches!(r.state, "available" | "partial")), left: count(&|r| r.state != "done"), total: mine.len(), zone, cell, key: keys.into_iter().next(), picture, plan, dots })
    }).collect()
}

pub fn draw(app: &mut App, ui: &mut egui::Ui, full: Rect, v: &View, a: f32, area_right: f32) {
    let ctx = ui.ctx().clone();
    let area = Rect::from_min_max(Pos2::new(full.left(), full.top() + 90.0), Pos2::new(area_right, full.bottom()));
    // Left free by the title and the buttons.
    let room = Rect::from_min_max(area.min + Vec2::new(36.0, 66.0), area.max - Vec2::new(12.0, 124.0));
    let index = app.tracker.as_ref().and_then(|t| t.index());
    let made_for = Some((v.turn, v.rows.len(), index.is_some(), v.age));
    if app.tracker_page.atlas.made_for != made_for {
        let tiles = Arc::new(make(app, v, index.as_deref()));
        app.tracker_page.atlas.tiles = tiles;
        app.tracker_page.atlas.made_for = made_for;
    }
    let tiles = app.tracker_page.atlas.tiles.clone();
    let size = board_size(tiles.iter().map(|t| t.cell.1 + 1).max().unwrap_or(BOARD.len()));
    let fit = (room.width() / size.x).min(room.height() / size.y);
    let look = app.tracker_page.look_at.take();
    let state = &mut app.tracker_page.atlas;
    if state.zoom <= 0.0 { state.zoom = 1.0; state.centre = size / 2.0; }
    if let Some((t, d)) = look.and_then(|id| tiles.iter().find_map(|t| t.dots.iter().find(|d| v.rows[d.row].id == id).map(|d| (t, d)))) {
        state.goal = Some((origin(t.cell) + d.at * TILE, state.zoom.max(2.6)));
    }

    // Camera: the wheel zooms on the mouse, a chosen check is flown to.
    let resp = ui.interact(area, egui::Id::new("atlas"), egui::Sense::click_and_drag());
    let mouse = if resp.contains_pointer() { ctx.pointer_hover_pos() } else { None };
    if resp.dragged() { state.centre -= resp.drag_delta() / (fit * state.zoom); state.goal = None; }
    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
    if let (Some(m), true) = (mouse, scroll != 0.0) {
        let before = (m - room.center()) / (fit * state.zoom);
        state.zoom = (state.zoom * (1.0 + scroll * 0.003).clamp(0.5, 2.0)).clamp(1.0, 9.0);
        state.centre += before - (m - room.center()) / (fit * state.zoom);
        state.goal = None;
    }
    if resp.double_clicked() { state.goal = Some((size / 2.0, 1.0)); }
    if let Some((c, z)) = state.goal {
        let k = 1.0 - (-ui.input(|i| i.stable_dt).min(0.1) * 9.0).exp();
        state.centre += (c - state.centre) * k;
        state.zoom += (z - state.zoom) * k;
        if (c - state.centre).length() * fit * state.zoom < 0.5 && (z - state.zoom).abs() < 0.005 { state.goal = None; }
        ctx.request_repaint();
    }
    // The board always fills its room, or stays in the middle of it.
    let half = room.size() / 2.0 / (fit * state.zoom);
    for i in 0..2 { state.centre[i] = if half[i] * 2.0 >= size[i] { size[i] / 2.0 } else { state.centre[i].clamp(half[i].min(size[i] / 2.0), size[i] - half[i]) }; }
    let (k, centre, zoom) = (fit * state.zoom, state.centre, state.zoom);
    let to_screen = |b: Vec2| room.center() + (b - centre) * k;

    let painter = ui.painter_at(area);
    let t = ui.input(|i| i.time) as f32;
    let target = super::tracker::target(app, v).map(|r| r.id.clone());
    let pointed = app.tracker_page.pointed.clone();
    let hinted = hints::all(app);
    let link_zone = v.zone.as_deref().filter(|_| v.game_running).map(picture_zone);
    let radius = (2.4 + 1.5 * zoom).min(8.0);
    let mut nearest: Option<(f32, &Dot, Pos2)> = None;
    let mut under: Option<&Tile> = None;
    for tile in tiles.iter() {
        let r = Rect::from_min_size(to_screen(origin(tile.cell)), TILE * k);
        let whole = Rect::from_min_max(r.min - Vec2::new(0.0, NAME * k), r.max);
        if !area.intersects(whole) { continue; }
        let over = mouse.is_some_and(|m| whole.contains(m));
        if over { under = Some(tile); }
        let here = link_zone == Some(tile.zone.as_str());
        painter.rect_filled(r, 14.0 * k.min(1.0), st::alpha(st::LAND, a));
        if let Some(tex) = tile.picture.as_ref().and_then(|p| picture(app, &ctx, p, r.width() * ctx.pixels_per_point())) {
            painter.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_gray(165).gamma_multiply(a));
        }
        for p in &tile.plan {
            painter.rect_stroke(Rect::from_min_max(r.min + p.min.to_vec2() * r.size(), r.min + p.max.to_vec2() * r.size()), 3.0, Stroke::new(1.0, st::alpha(st::EDGE, 0.8 * a)), egui::StrokeKind::Inside);
        }
        let line = if here { Stroke::new(2.0, st::alpha(st::GOLD, a)) } else if over { Stroke::new(1.5, st::alpha(st::GOLD, 0.6 * a)) } else { Stroke::new(1.0, st::alpha(st::EDGE, a)) };
        painter.rect_stroke(r, 14.0 * k.min(1.0), line, egui::StrokeKind::Outside);
        // Name on the left, open checks on the right.
        let font = (28.0 * k).clamp(9.5, 17.0);
        let count = painter.layout_no_wrap(if tile.left == 0 { "fait".into() } else if r.width() > 190.0 { format!("{} / {}", tile.open, tile.total) } else if tile.open > 0 { tile.open.to_string() } else { String::new() }, st::extra(font), st::alpha(if tile.open > 0 { st::GREEN } else { st::MUTED }, a));
        let mut job = egui::text::LayoutJob::simple_singleline(super::labels::zone(&tile.zone), st::extra(font), st::alpha(if here { st::GOLD } else { st::TEXT }, a));
        job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - count.size().x - 6.0).max(10.0));
        let name = painter.layout_job(job);
        let base = r.top() - 3.0;
        painter.galley(Pos2::new(r.left() + 1.0, base - name.size().y), name, st::TEXT);
        painter.galley(Pos2::new(r.right() - 1.0 - count.size().x, base - count.size().y), count, st::GREEN);
        for d in tile.dots.iter().filter(|d| hints::shines(&hinted, &v.rows[d.row])) { hints::glow(&painter, r.min + d.at * r.size(), radius.max(4.0), t, a); }
        for d in &tile.dots {
            let row = &v.rows[d.row];
            let c = r.min + d.at * r.size();
            if !area.expand(12.0).contains(c) { continue; }
            match row.state {
                "available" | "partial" => {
                    let col = if row.state == "partial" { st::AMBER } else { st::GREEN };
                    if zoom > 1.6 { painter.circle_filled(c, radius * 1.9, st::alpha(col, 0.14 * a)); }
                    painter.circle(c, radius, st::alpha(col, a), Stroke::new(1.2, st::alpha(st::BG, a)));
                }
                "done" => { painter.circle(c, radius * 0.8, st::alpha(st::BG, 0.5 * a), Stroke::new(1.4, st::alpha(st::DONE.lerp_to_gamma(Color32::WHITE, 0.25), a))); }
                _ => { painter.circle(c, radius * 0.85, st::alpha(st::LOCKED, a), Stroke::new(1.0, st::alpha(st::BG, a))); }
            }
            if row.night && row.state != "done" { painter.circle_stroke(c, radius + 2.5, Stroke::new(1.0, st::alpha(st::NIGHT, 0.8 * a))); }
            if target.as_ref() == Some(&row.id) { painter.circle_stroke(c, radius + 6.0 + (t * 4.0).sin(), Stroke::new(2.0, st::alpha(st::GOLD, a))); }
            else if pointed.as_ref() == Some(&row.id) { painter.circle_stroke(c, radius + 6.0 + (t * 4.0).sin(), Stroke::new(1.5, st::alpha(st::TEXT, a))); }
            if let Some(m) = mouse {
                let far = m.distance(c);
                if far < radius + 5.0 && nearest.as_ref().is_none_or(|n| far <= n.0) { nearest = Some((far, d, c)); }
            }
        }
    }
    if resp.dragged() { return; }
    let mut aim = None;
    if let Some((_, d, c)) = nearest {
        let row = &v.rows[d.row];
        let mut lines = vec![(row.zone_fr.clone() + &d.floor.as_ref().map(|f| format!(" · {}", mi::floor_fr(f))).unwrap_or_default(), st::MUTED)];
        lines.extend(gamemap::about(app, v, row));
        if row.state != "done" { lines.push((tr!("Clique pour en faire ton objectif", "Click to make it your goal").into(), st::MUTED)); }
        gamemap::tip(&ctx, egui::Id::new("atlas-tip"), area, c, row.name.clone(), lines);
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        if resp.clicked() { aim = Some(row.clone()); }
    } else if let (Some(tile), Some(m)) = (under, mouse) {
        let lines = vec![(trf!(("{} disponible{} · {} à faire sur {}", tile.open, if tile.open > 1 { "s" } else { "" }, tile.left, tile.total), ("{} available · {} left out of {}", tile.open, tile.left, tile.total)), if tile.open > 0 { st::GREEN } else { st::MUTED }),
            (if tile.key.is_some() { tr!("Clique pour ouvrir cette carte", "Click to open this map") } else { tr!("Le jeu n'a pas de carte de ce lieu", "The game has no map of this place") }.into(), st::MUTED)];
        gamemap::tip(&ctx, egui::Id::new("atlas-tip"), area, m, super::labels::zone(&tile.zone), lines);
        if tile.key.is_some() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            if resp.clicked() { app.tracker_page.open_zone(&tile.zone); }
        }
    }
    if let Some(r) = aim { app.tracker_page.tab = 0; super::tracker::aim_at(app, v, &r); }
}

/// A map's picture at the size asked: small on the board, the real one once it is zoomed in.
/// The pictures not made yet are asked two at a time, so that a zone opened meanwhile does not wait.
fn picture(app: &mut App, ctx: &egui::Context, p: &(String, Option<String>), width: f32) -> Option<egui::TextureHandle> {
    let service = app.tracker.as_ref()?;
    let path = service.picture_ready(&p.0, p.1.as_deref()).or_else(|| if service.pictures_pending() < 2 { service.picture(&p.0, p.1.as_deref()) } else { None })?;
    if width > THUMB as f32 * 1.4 { return gamemap::texture(app, ctx, &path); }
    app.ext.map_thumbs.get(ctx, &path)
}

const THUMB: u32 = 640;
type Made = Arc<Mutex<HashMap<PathBuf, Option<egui::TextureHandle>>>>;

/// Reduced map pictures, read on a thread of their own.
#[derive(Default)]
pub struct Thumbs { made: Made, tx: Option<mpsc::Sender<PathBuf>> }

impl Thumbs {
    fn get(&mut self, ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
        let mut made = self.made.lock().ok()?;
        if let Some(t) = made.get(path) { return t.clone(); }
        made.insert(path.to_path_buf(), None);
        drop(made);
        let tx = self.tx.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel::<PathBuf>();
            let (made, ctx) = (self.made.clone(), ctx.clone());
            std::thread::spawn(move || while let Ok(path) = rx.recv() {
                let Ok(img) = image::open(&path) else { continue };
                let img = img.thumbnail(THUMB, THUMB).to_rgba8();
                let tex = ctx.load_texture(format!("thumb-{}", path.display()), egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()), egui::TextureOptions::LINEAR);
                if let Ok(mut m) = made.lock() { m.insert(path, Some(tex)); }
                ctx.request_repaint();
            });
            tx
        });
        let _ = tx.send(path.to_path_buf());
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_zone_of_the_game_has_its_map() {
        let cat: Value = serde_json::from_str(crate::gui::tracker::BUNDLED_CATALOGUE).unwrap();
        let known: HashSet<&str> = BOARD.iter().flatten().copied().filter(|z| !z.is_empty()).collect();
        assert_eq!(known.len(), BOARD.iter().flatten().filter(|z| !z.is_empty()).count(), "a zone is there twice");
        for c in cat["checks"].as_array().unwrap() {
            let zone = crate::tracker::places::zone_of(c["name"].as_str().unwrap(), c["zone"].as_str().unwrap());
            assert!(known.contains(picture_zone(&zone)), "{zone}");
        }
    }
    #[test]
    fn every_arrow_leads_to_its_own_map() {
        for z in BOARD.iter().flatten().filter(|z| !z.is_empty()) {
            let label = format!("Vers {}", crate::gui::labels::zone(z));
            assert_eq!(crate::gui::labels::zone_of_arrow(&label).map(picture_zone), Some(*z), "{label}");
        }
    }
    #[test]
    fn loose_checks_stay_in_their_map() {
        for n in [1, 7, 16, 29, 60] {
            for whole in [false, true] {
                let v = in_lines(n, whole);
                assert_eq!(v.len(), n);
                assert!(v.iter().all(|p| (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y)), "{n} {whole}: {v:?}");
            }
        }
    }
}
