//! Where the game draws its own minimap, bottom right of the screen, so that the checks can be laid
//! on it at the same scale. The places come from the game's layout (`MapMenu_00`, a screen of
//! 3840 x 2160 units, origin in the middle, y up); they are then confirmed on the picture of the
//! game itself: the map must be found there, else nothing is shown.
use super::map_index as mi;
use crate::game::gamefs::GameFs;
use serde_json::{json, Map, Value};
use std::path::Path;

pub const SCREEN: (f64, f64) = (3840.0, 2160.0);
/// Middle of the minimap outside, before the shift of each zone; its side.
const FIELD: (f64, f64) = (1490.0, -644.0);
const FIELD_SIDE: f64 = 960.0;
/// Middle and side of the dungeons' window, and side of the map it shows a part of.
const DUNGEON: (f64, f64) = (1536.0, -690.0);
const DUNGEON_SIDE: f64 = 552.0;
const DUNGEON_MAP: f64 = 1300.0;

/// Zone → (shift x, shift y, scale). The game does not name the zones of its list: this order was
/// deduced (all the drawings then end in the same corner) and checked on a screen of the ranch.
const SHIFTS: [(&str, f64, f64, f64); 20] = [
    ("KokiriForest", -98.0, -130.0, 1.0), ("LostWood", 70.0, -70.0, 1.0), ("SacredForestMeadow", -130.0, 140.0, 1.0), ("HyruleField", 0.0, -80.0, 1.0),
    ("LonLonRanch", 0.0, -80.0, 1.0), ("Market", -10.0, -40.0, 1.0), ("HyruleCastle", 80.0, -50.0, 1.0), ("KakarikoVillage", 20.0, -54.0, 1.0),
    ("Graveyard", -110.0, -200.0, 1.0), ("DeathMountainTrail", 186.0, 70.0, 1.4), ("GoronCity", 50.0, -60.0, 1.0), ("DeathMountainCrater", 40.0, -40.0, 1.0),
    ("ZoraRiver", -120.0, -124.0, 1.0), ("ZoraDomain", -80.0, -40.0, 1.0), ("ZoraFountain", 30.0, -34.0, 1.0), ("LakeHylia", 0.0, -80.0, 1.0),
    ("GerudoValley", 10.0, -4.0, 1.0), ("GerudoFortress", -30.0, 0.0, 1.0), ("HountedWasteland", 70.0, -70.0, 1.0), ("DesertColossus", 0.0, -70.0, 1.0),
];

/// Zones with a second drawing (`…_01`), used by the game after some events.
const SECOND: [&str; 12] = ["DesertColossus_Adult", "DesertColossus_Child", "GanonCastle_Adult", "GerudoValley_Adult", "Graveyard_Adult", "Graveyard_Child",
    "KakarikoVillage_Adult", "KakarikoVillage_Child", "KokiriForest_Child", "LakeHylia_Adult", "ZoraDomain_Adult", "ZoraFountain_Adult"];

/// The minimap's own drawings of a zone, from its pause-menu picture.
pub fn field_members(picture: &str) -> Vec<String> {
    let Some((dir, file)) = picture.rsplit_once('/') else { return vec![] };
    let mut out = vec![format!("{dir}/Mini_{file}")];
    if let Some(base) = file.strip_suffix("_00.bntx.zs") { if SECOND.contains(&base) { out.push(format!("{dir}/Mini_{base}_01.bntx.zs")); } }
    out
}

// ------------------------------------------------------------------ rooms
const ROOMS: &str = "oot-remake-minimap/v1";

/// Rooms (dungeons) and parts (fortress, meadow) of the maps: map → [[x, z, zoom, hidden]].
pub fn rooms_of(params: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for (map, p) in params.as_object().into_iter().flatten() {
        let mut list = vec![];
        for part in p.as_object().into_iter().flatten().filter_map(|(_, v)| v.as_array()).flatten() {
            let Some(c) = part.get("CenterTrans").and_then(|c| c.as_array()) else { continue };
            let (Some(x), Some(z)) = (c.first().and_then(|v| v.as_f64()), c.last().and_then(|v| v.as_f64())) else { continue };
            let row = json!([x, z, part.get("ZoomScale").and_then(|v| v.as_f64()).unwrap_or(1.0), part.get("IsInvisibleMiniMap").and_then(|v| v.as_bool()).unwrap_or(false)]);
            if !list.contains(&row) { list.push(row); }
        }
        if !list.is_empty() { out.insert(mi::map_key(map), Value::Array(list)); }
    }
    out
}

/// `rooms_of` the player's game file, read once and kept in the state folder.
pub fn rooms(nup: &Path) -> anyhow::Result<Value> {
    let file = crate::paths::state_dir().join("minimap_rooms.json");
    let size = std::fs::metadata(nup)?.len();
    if let Some(v) = std::fs::read(&file).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()) {
        if v["format"] == ROOMS && v["size"].as_u64() == Some(size) { return Ok(v["rooms"].clone()); }
    }
    let game = GameFs::open(nup)?;
    let params = crate::pyv::node_value(&crate::formats::byml::root_of(&game.read_plain("Banc/BancBasedResource/MapParam.byml.zs")?)?);
    let rooms = Value::Object(rooms_of(&params));
    if let Some(d) = file.parent() { std::fs::create_dir_all(d)?; }
    std::fs::write(&file, serde_json::to_vec(&json!({"format": ROOMS, "size": size, "rooms": rooms}))?)?;
    Ok(rooms)
}

// ------------------------------------------------------------------ places
/// One way the map may be laid on the screen: the world point (wx, wz) at the layout point (x, y),
/// `k` units per metre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit { pub x: f64, pub y: f64, pub wx: f64, pub wz: f64, pub k: f64 }

impl Fit {
    pub fn to_screen(&self, wx: f64, wz: f64) -> (f64, f64) { (self.x + (wx - self.wx) * self.k, self.y - (wz - self.wz) * self.k) }
    fn to_world(self, x: f64, y: f64) -> (f64, f64) { (self.wx + (x - self.x) / self.k, self.wz - (y - self.y) / self.k) }
    /// The same scale and place with another world point in the middle of the window: how far apart (units).
    pub fn apart(&self, o: &Fit) -> f64 { let (a, b) = (self.to_screen(self.wx, self.wz), o.to_screen(self.wx, self.wz)); (a.0 - b.0).hypot(a.1 - b.1) }
}

/// Part of the screen where the map is drawn: (left, bottom, right, top) in layout units.
pub type Pane = [f64; 4];

/// What to look for on one map.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan { pub pane: Pane, pub fits: Vec<Fit>,
    /// World covered by the picture: (min x, min z, max x, max z).
    pub frame: [f64; 4],
    /// Scale not known from the game's files: a find must be clearer.
    pub guessed: bool }

fn pane(x: f64, y: f64, side: f64) -> Pane {
    let h = side / 2.0;
    [(x - h).max(-SCREEN.0 / 2.0), (y - h).max(-SCREEN.1 / 2.0), (x + h).min(SCREEN.0 / 2.0), (y + h).min(SCREEN.1 / 2.0)]
}

/// Room centres of a map: (x, z, zoom). Rooms where the game hides its minimap are left out.
fn parts(rooms: &Value, key: &str) -> Vec<(f64, f64, f64)> {
    rooms[key].as_array().into_iter().flatten().filter(|r| r[3] != true)
        .filter_map(|r| Some((r[0].as_f64()?, r[1].as_f64()?, r[2].as_f64().filter(|z| *z > 0.0)?))).collect()
}

/// The plan for a map outside; None when the game draws no minimap there.
pub fn field_plan(layout: &Value, key: &str, rooms: &Value) -> Option<Plan> {
    let (_, dx, dy, scale) = *SHIFTS.iter().find(|s| s.0 == mi::split_banc(key).0)?;
    let (cx, cz, height) = (layout["center"][0].as_f64()?, layout["center"][1].as_f64()?, layout["height"].as_f64().filter(|h| *h > 0.0)?);
    let (x, y, k) = (FIELD.0 + dx, FIELD.1 + dy, FIELD_SIDE / height * scale);
    let mut fits = vec![Fit { x, y, wx: cx, wz: cz, k }];
    // The fortress and the meadow show one part at a time, enlarged.
    for (wx, wz, zoom) in parts(rooms, key) { fits.push(Fit { x, y, wx, wz, k: k * zoom }); }
    Some(Plan { pane: pane(x, y, FIELD_SIDE * scale), fits, frame: [cx - height / 2.0, cz - height / 2.0, cx + height / 2.0, cz + height / 2.0], guessed: false })
}

/// The plan for a dungeon floor: the window is centred on a room near Link. The scale of each
/// dungeon is not in the files; `known` is the one found earlier (units per metre at zoom 1).
pub fn dungeon_plan(layout: &Value, key: &str, rooms: &Value, link: (f64, f64), known: Option<f64>) -> Option<Plan> {
    let width = layout["height"].as_f64().filter(|h| *h > 0.0)?;
    let mut near = parts(rooms, key);
    near.sort_by(|a, b| (a.0 - link.0).hypot(a.1 - link.1).total_cmp(&(b.0 - link.0).hypot(b.1 - link.1)));
    near.truncate(4);
    let scales: Vec<f64> = match known { Some(k) => vec![k], None => (0..44).map(|i| DUNGEON_MAP / width * 0.45 * 1.04f64.powi(i)).collect() };
    let mut fits = vec![];
    for (wx, wz, zoom) in near { for k in &scales { fits.push(Fit { x: DUNGEON.0, y: DUNGEON.1, wx, wz, k: k * zoom }); } }
    (!fits.is_empty()).then(|| Plan { pane: pane(DUNGEON.0, DUNGEON.1, DUNGEON_SIDE - 24.0), fits, frame: mi::frame(layout), guessed: known.is_none() })
}

/// Zoom of the room a fit is centred on.
pub fn zoom_at(rooms: &Value, key: &str, fit: &Fit) -> f64 { parts(rooms, key).iter().find(|p| p.0 == fit.wx && p.1 == fit.wz).map(|p| p.2).unwrap_or(1.0) }

// ------------------------------------------------------------------ pictures
/// Floating RGBA, premultiplied; `halves[n]` is 2^n times smaller.
pub struct Picture { halves: Vec<(usize, usize, Vec<[f32; 4]>)> }

impl Picture {
    pub fn new(img: &image::RgbaImage) -> Picture {
        let (mut w, mut h) = (img.width() as usize, img.height() as usize);
        let mut px: Vec<[f32; 4]> = img.pixels().map(|p| { let a = p[3] as f32 / 255.0; [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, a] }).collect();
        let mut halves = vec![];
        while w > 16 && h > 16 {
            let (nw, nh) = (w / 2, h / 2);
            let mut n = Vec::with_capacity(nw * nh);
            for y in 0..nh { for x in 0..nw { n.push(std::array::from_fn(|c| (px[2 * y * w + 2 * x][c] + px[2 * y * w + 2 * x + 1][c] + px[(2 * y + 1) * w + 2 * x][c] + px[(2 * y + 1) * w + 2 * x + 1][c]) / 4.0)); } }
            halves.push((w, h, std::mem::replace(&mut px, n)));
            (w, h) = (nw, nh);
        }
        halves.push((w, h, px));
        Picture { halves }
    }
    /// Colour at (u, v) in 0..1, averaged over `foot` pixels of the full picture.
    fn at(&self, u: f64, v: f64, foot: f64) -> Option<[f32; 4]> {
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) { return None; }
        let level = (foot.max(1.0).log2().round() as usize).min(self.halves.len() - 1);
        let (w, h, px) = &self.halves[level];
        Some(bilinear(px, *w, *h, u * *w as f64 - 0.5, v * *h as f64 - 0.5))
    }
}

fn bilinear(px: &[[f32; 4]], w: usize, h: usize, x: f64, y: f64) -> [f32; 4] {
    let (x, y) = (x.clamp(0.0, w as f64 - 1.0), y.clamp(0.0, h as f64 - 1.0));
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let (a, b, c, d) = (px[y0 * w + x0], px[y0 * w + x1], px[y1 * w + x0], px[y1 * w + x1]);
    std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
}

/// Units between two compared points: half the thickness of the map's lines at any resolution.
const STEP: f64 = 8.0;
/// Room kept around the pane, to look a little aside.
pub const AROUND: f64 = 48.0;

/// A piece of the game's screen, one value every STEP units.
pub struct Shot { left: f64, top: f64, w: usize, h: usize, px: Vec<[f32; 4]> }

/// The game's picture in a window of `w` x `h` pixels: (left, top, pixels per unit). 16:9, in the middle.
pub fn view_of(w: f64, h: f64) -> (f64, f64, f64) {
    let s = (w / SCREEN.0).min(h / SCREEN.1);
    ((w - SCREEN.0 * s) / 2.0, (h - SCREEN.1 * s) / 2.0, s)
}

/// Pixels of a window to read for a pane: (x, y, width, height).
pub fn area(pane: &Pane, w: i32, h: i32) -> Option<(i32, i32, i32, i32)> {
    let (l, t, s) = view_of(w as f64, h as f64);
    let x = |u: f64| l + (u + SCREEN.0 / 2.0) * s;
    let y = |u: f64| t + (SCREEN.1 / 2.0 - u) * s;
    let (x0, y0) = ((x(pane[0] - AROUND).floor() as i32).max(0), (y(pane[3] + AROUND).floor() as i32).max(0));
    let (x1, y1) = ((x(pane[2] + AROUND).ceil() as i32).min(w), (y(pane[1] - AROUND).ceil() as i32).min(h));
    (x1 - x0 > 40 && y1 - y0 > 40).then_some((x0, y0, x1 - x0, y1 - y0))
}

impl Shot {
    /// `px`: RGB rows of the area `at` (see `area`) of a window of `win` pixels.
    pub fn new(px: &[[u8; 3]], at: (i32, i32, i32, i32), win: (i32, i32)) -> Shot {
        let (l, t, s) = view_of(win.0 as f64, win.1 as f64);
        let left = (at.0 as f64 - l) / s - SCREEN.0 / 2.0;
        let top = SCREEN.1 / 2.0 - (at.1 as f64 - t) / s;
        let cell = STEP * s;
        let (w, h) = (((at.2 as f64 / cell) as usize).max(1), ((at.3 as f64 / cell) as usize).max(1));
        let mut sum = vec![([0f32; 3], 0f32); w * h];
        for y in 0..at.3 as usize {
            let cy = ((y as f64 + 0.5) / cell) as usize;
            if cy >= h { break; }
            for x in 0..at.2 as usize {
                let cx = ((x as f64 + 0.5) / cell) as usize;
                if cx >= w { break; }
                let (c, p) = (&mut sum[cy * w + cx], px[y * at.2 as usize + x]);
                for i in 0..3 { c.0[i] += p[i] as f32; }
                c.1 += 1.0;
            }
        }
        // In a very small window some cells hold no pixel: the closest one is read.
        let px = sum.iter().enumerate().map(|(i, (c, n))| if *n > 0.0 { [c[0] / n, c[1] / n, c[2] / n, 1.0] } else {
            let q = px[(((i / w) as f64 * cell) as usize).min(at.3 as usize - 1) * at.2 as usize + (((i % w) as f64 * cell) as usize).min(at.2 as usize - 1)];
            [q[0] as f32, q[1] as f32, q[2] as f32, 1.0]
        }).collect();
        Shot { left, top, w, h, px }
    }
    fn at(&self, x: f64, y: f64) -> Option<[f32; 4]> {
        let (cx, cy) = ((x - self.left) / STEP - 0.5, (self.top - y) / STEP - 0.5);
        if cx < 0.0 || cy < 0.0 || cx > self.w as f64 - 1.0 || cy > self.h as f64 - 1.0 { return None; }
        Some(bilinear(&self.px, self.w, self.h, cx, cy))
    }
}

/// The map as it should look with one fit: opaque points of the picture inside the pane.
struct Expected { points: Vec<(f64, f64, [f32; 3])> }

/// Discs to leave out of the comparison (the checks drawn by the Toolbox): x, y, radius in units.
pub type Hidden = [(f64, f64, f64)];

fn expected(pic: &Picture, plan: &Plan, fit: &Fit, hidden: &Hidden) -> Expected {
    let (fw, fh) = (plan.frame[2] - plan.frame[0], plan.frame[3] - plan.frame[1]);
    let foot = STEP / fit.k / fw * pic.halves[0].0 as f64;
    let mut points = vec![];
    let mut y = plan.pane[1] + STEP / 2.0;
    while y < plan.pane[3] {
        let mut x = plan.pane[0] + STEP / 2.0;
        while x < plan.pane[2] {
            let (wx, wz) = fit.to_world(x, y);
            if let Some(p) = pic.at((wx - plan.frame[0]) / fw, (wz - plan.frame[1]) / fh, foot).filter(|p| p[3] > 0.9) {
                if !hidden.iter().any(|d| (d.0 - x).hypot(d.1 - y) < d.2 + STEP) { points.push((x, y, [p[0] / p[3], p[1] / p[3], p[2] / p[3]])); }
            }
            x += STEP;
        }
        y += STEP;
    }
    Expected { points }
}

/// Fewer points than this say nothing.
const ENOUGH: usize = 220;

impl Expected {
    /// How well the screen follows the drawing, moved by (dx, dy): -1 to 1. Each colour is compared
    /// around its own mean, so that a wall of the same yellow is not taken for the map.
    fn score(&self, shot: &Shot, dx: f64, dy: f64) -> f64 {
        let (mut n, mut sa, mut sb, mut aa, mut bb, mut ab) = (0f64, [0f64; 3], [0f64; 3], 0f64, 0f64, 0f64);
        for (x, y, c) in &self.points {
            let Some(s) = shot.at(x + dx, y + dy) else { continue };
            n += 1.0;
            for i in 0..3 {
                let (a, b) = (c[i] as f64, s[i] as f64);
                sa[i] += a; sb[i] += b; aa += a * a; bb += b * b; ab += a * b;
            }
        }
        if n < ENOUGH as f64 { return 0.0; }
        for i in 0..3 { aa -= sa[i] * sa[i] / n; bb -= sb[i] * sb[i] / n; ab -= sa[i] * sb[i] / n; }
        // A plain drawing or a plain screen (black, loading) proves nothing.
        if aa / n < 30.0 || bb / n < 30.0 { return 0.0; }
        ab / (aa * bb).sqrt()
    }
}

/// The map found on the screen.
#[derive(Clone, Copy, Debug)]
pub struct Found { pub fit: Fit, pub score: f64,
    /// Best score a little aside: a true find stands out from it.
    pub beside: f64 }

impl Found {
    pub fn sure(&self, guessed: bool) -> bool { let (s, m) = if guessed { (0.62, 0.22) } else { (0.50, 0.15) }; self.score >= s && self.score - self.beside >= m }
}

/// The best place of the map on the screen, sure or not.
pub fn find(shot: &Shot, pic: &Picture, plan: &Plan) -> Option<Found> {
    let mut best: Option<(f64, Fit)> = None;
    let mut keep = |s: f64, f: Fit| if best.is_none_or(|b| s > b.0) { best = Some((s, f)); };
    let around: &[f64] = &[-16.0, -8.0, 0.0, 8.0, 16.0];
    for fit in &plan.fits {
        let e = expected(pic, plan, fit, &[]);
        if e.points.len() < ENOUGH { continue; }
        for dy in around { for dx in around { keep(e.score(shot, *dx, *dy), Fit { x: fit.x + dx, y: fit.y + dy, ..*fit }); } }
    }
    let (_, mut fit) = best?;
    // Closer: the scale (when it is a guess), then the place.
    let mut score = -1.0;
    for step in [4.0, 2.0, 1.0] {
        let zooms: Vec<f64> = if plan.guessed { [-1.0, -0.5, 0.0, 0.5, 1.0].iter().map(|z| 1.0 + z * 0.005 * step).collect() } else { vec![1.0] };
        let mut top = (-1.0, fit);
        for z in zooms {
            let f = Fit { k: fit.k * z, ..fit };
            let e = expected(pic, plan, &f, &[]);
            for dy in -2..=2 { for dx in -2..=2 {
                let (dx, dy) = (dx as f64 * step, dy as f64 * step);
                let s = e.score(shot, dx, dy);
                if s > top.0 { top = (s, Fit { x: f.x + dx, y: f.y + dy, ..f }); }
            } }
        }
        (score, fit) = top;
    }
    let e = expected(pic, plan, &fit, &[]);
    let beside = (0..8).map(|i| { let a = i as f64 * std::f64::consts::FRAC_PI_4; e.score(shot, 40.0 * a.cos(), 40.0 * a.sin()) }).fold(-1.0, f64::max);
    Some(Found { fit, score, beside })
}

/// Is the map still there? `hidden`: what the Toolbox itself draws over it.
pub fn still(shot: &Shot, pic: &Picture, plan: &Plan, fit: &Fit, hidden: &Hidden) -> f64 { expected(pic, plan, fit, hidden).score(shot, 0.0, 0.0) }

#[cfg(test)]
pub mod tests {
    use super::*;

    fn noise(x: f64, y: f64, seed: f64) -> f64 { let v = ((x * 12.9898 + y * 78.233 + seed).sin() * 43758.547).fract(); v.abs() }
    fn smooth(x: f64, y: f64, seed: f64) -> f64 {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let l = |a: f64, b: f64, t: f64| a + (b - a) * t;
        l(l(noise(x0, y0, seed), noise(x0 + 1.0, y0, seed), fx), l(noise(x0, y0 + 1.0, seed), noise(x0 + 1.0, y0 + 1.0, seed), fx), fy)
    }
    /// A made-up map: a yellow island with paths, clear outside.
    pub fn island(w: u32, h: u32, seed: f64) -> image::RgbaImage {
        image::RgbaImage::from_fn(w, h, |x, y| {
            let (u, v) = (x as f64 / w as f64, y as f64 / h as f64);
            let r = (u - 0.5).hypot(v - 0.5) + 0.12 * smooth(u * 6.0, v * 6.0, seed);
            if r > 0.45 { return image::Rgba([0, 0, 0, 0]); }
            let path = (smooth(u * 14.0, v * 14.0, seed + 5.0) - 0.5).abs() < 0.05;
            let d = 24.0 * smooth(u * 30.0, v * 30.0, seed + 9.0);
            image::Rgba(if path { [110, 70, 40, 255] } else { [(180.0 + d) as u8, (165.0 + d) as u8, (90.0 + d) as u8, 255] })
        })
    }
    /// The game's screen with (or without) the map laid on it by `fit`.
    pub fn screen(win: (i32, i32), plan: &Plan, map: Option<(&image::RgbaImage, Fit)>) -> Vec<[u8; 3]> {
        let (l, t, s) = view_of(win.0 as f64, win.1 as f64);
        let mut out = Vec::with_capacity((win.0 * win.1) as usize);
        for py in 0..win.1 { for px in 0..win.0 {
            let b = 60.0 + 120.0 * smooth(px as f64 / 23.0, py as f64 / 17.0, 3.0);
            let mut c = [(b * 1.1) as u8, b as u8, (b * 0.7) as u8];
            let (x, y) = ((px as f64 + 0.5 - l) / s - 1920.0, 1080.0 - (py as f64 + 0.5 - t) / s);
            if let Some((img, fit)) = map { if x > plan.pane[0] && x < plan.pane[2] && y > plan.pane[1] && y < plan.pane[3] {
                let (wx, wz) = fit.to_world(x, y);
                let (u, v) = ((wx - plan.frame[0]) / (plan.frame[2] - plan.frame[0]), (wz - plan.frame[1]) / (plan.frame[3] - plan.frame[1]));
                if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                    let q = img.get_pixel((u * img.width() as f64) as u32, (v * img.height() as f64) as u32);
                    if q[3] > 0 { c = [q[0], q[1], q[2]]; }
                }
            } }
            out.push(c);
        } }
        out
    }
    pub fn shoot(px: &[[u8; 3]], win: (i32, i32), plan: &Plan) -> Shot {
        let at = area(&plan.pane, win.0, win.1).unwrap();
        let cut: Vec<[u8; 3]> = (0..at.3).flat_map(|y| (0..at.2).map(move |x| (x, y))).map(|(x, y)| px[((at.1 + y) * win.0 + at.0 + x) as usize]).collect();
        Shot::new(&cut, at, win)
    }
    fn ranch() -> Value { json!({"center": [-86.0, 239.0], "height": 276.0, "aspect": 1.3888, "picture": "p", "floors": []}) }

    #[test]
    fn the_ranch_is_where_the_game_draws_it() {
        // Measured on a screen of the game: middle of the map at (1487, -724), 960 units wide.
        let p = field_plan(&ranch(), "LonLonRanch_Child", &json!({})).unwrap();
        let (x, y) = p.fits[0].to_screen(-86.0, 239.0);
        assert!((x - 1487.0).abs() < 4.0 && (y + 724.0).abs() < 4.0);
        assert!((p.fits[0].k * 276.0 - 960.0).abs() < 1e-9);
        assert!(p.fits[0].to_screen(-86.0, 200.0).1 > y, "north is up");
        assert!(field_plan(&ranch(), "GanonCastle", &json!({})).is_none(), "the game hides it there");
    }

    #[test]
    fn a_map_is_found_at_every_size_of_window() {
        let img = island(1067, 1067, 1.0);
        let pic = Picture::new(&img);
        let plan = field_plan(&ranch(), "LonLonRanch_Child", &json!({})).unwrap();
        for win in [(1280, 720), (1920, 1080), (2560, 1440), (1920, 1200)] {
            let real = Fit { x: plan.fits[0].x + 5.0, y: plan.fits[0].y - 7.0, ..plan.fits[0] };
            let shot = shoot(&screen(win, &plan, Some((&img, real))), win, &plan);
            let f = find(&shot, &pic, &plan).unwrap();
            assert!(f.sure(false), "{win:?} {f:?}");
            assert!(f.fit.apart(&real) < 3.0, "{win:?} {f:?}");
        }
    }

    #[test]
    fn nothing_is_said_without_the_map_or_with_another_one() {
        let (img, other) = (island(1067, 1067, 1.0), island(1067, 1067, 77.0));
        let (pic, plan) = (Picture::new(&img), field_plan(&ranch(), "LonLonRanch_Child", &json!({})).unwrap());
        let win = (1920, 1080);
        let none = shoot(&screen(win, &plan, None), win, &plan);
        let wrong = shoot(&screen(win, &plan, Some((&other, plan.fits[0]))), win, &plan);
        let black = shoot(&vec![[0; 3]; (win.0 * win.1) as usize], win, &plan);
        for (what, s) in [("no map", none), ("another map", wrong), ("black", black)] {
            assert!(!find(&s, &pic, &plan).is_some_and(|f| f.sure(false)), "{what}");
            assert!(still(&s, &pic, &plan, &plan.fits[0], &[]) < 0.35, "{what}");
        }
    }

    #[test]
    fn the_scale_of_a_dungeon_is_learnt() {
        let img = island(1400, 1008, 4.0);
        let pic = Picture::new(&img);
        let layout = json!({"center": [-36.0, 18.0], "height": 125.0, "aspect": mi::ASPECT, "floors": [{"label": "1F", "y": 93.5}]});
        let rooms = json!({"InsideTheDekuTree": [[-30.0, 15.0, 1.0, false], [-18.0, 2.0, 0.8, false], [900.0, 0.0, 1.0, true]]});
        let plan = dungeon_plan(&layout, "InsideTheDekuTree", &rooms, (-28.0, 14.0), None).unwrap();
        for k in [9.7, 12.48, 17.1] {
            let real = Fit { x: 1536.0, y: -690.0, wx: -18.0, wz: 2.0, k: k * 0.8 };
            let shot = shoot(&screen((1920, 1080), &plan, Some((&img, real))), (1920, 1080), &plan);
            let f = find(&shot, &pic, &plan).unwrap();
            assert!(f.sure(true), "{k} {f:?}");
            assert!((f.fit.k / real.k - 1.0).abs() < 0.012 && f.fit.apart(&real) < 5.0, "{k} {f:?}");
        }
        let shot = shoot(&screen((1920, 1080), &plan, None), (1920, 1080), &plan);
        assert!(!find(&shot, &pic, &plan).is_some_and(|f| f.sure(true)));
    }

    #[test]
    fn rooms_are_read_from_the_game() {
        let r = rooms_of(&json!({"FireTemple": {"Floor": [{"TransY": 1.0}], "Room": [{"CenterTrans": [1.0, 2.0, 3.0], "ZoomScale": 0.8}, {"Floor": [0]}]}, "Market_Child": {"MapMode": 0}}));
        assert_eq!(Value::Object(r), json!({"FireTemple": [[1.0, 3.0, 0.8, false]]}));
        assert_eq!(field_members("UI/CustomTex/Map/Field/KakarikoVillage_Child_00.bntx.zs"), ["UI/CustomTex/Map/Field/Mini_KakarikoVillage_Child_00.bntx.zs", "UI/CustomTex/Map/Field/Mini_KakarikoVillage_Child_01.bntx.zs"]);
    }
}
