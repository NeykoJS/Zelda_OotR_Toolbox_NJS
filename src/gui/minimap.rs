//! The checks on the game's own minimap: small dots laid over it at its scale, with no window and
//! no background. A thread of its own looks for the minimap on the game's screen (`tracker::minimap`)
//! and draws only while it sees it: menus, scenes, hidden minimap or doubt, nothing is shown.
use super::app::App;
use super::gamemap;
use super::ingame::{Bitmap, Painter};
use super::style as st;
use super::tracker::{LivePos, View};
use crate::tracker::map_index as mi;
use crate::tracker::minimap::{self as mm, Fit, Pane};
use egui::{pos2, vec2, Color32, Stroke};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look { Open, Partial, Blocked }

/// A check still to do, at its place in the world.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Dot { pub x: f64, pub z: f64, pub look: Look, pub night: bool, pub next: bool }

/// One map the game may be showing.
#[derive(Clone)]
pub struct Sheet { pub key: String, pub floor: Option<String>, pub pictures: Vec<PathBuf>, pub dots: Vec<Dot> }

/// What the thread follows; no sheet: nothing to show.
#[derive(Clone, Default)]
pub struct Scene { pub sheets: Vec<Sheet>, pub index: Option<Arc<Value>>, pub nup: PathBuf, pub live: Arc<Mutex<LivePos>> }

#[derive(Default)]
pub struct Minimap { scene: Arc<Mutex<Scene>>, started: bool, made: Option<Instant> }

/// Every turn of the Toolbox: tell the thread what to draw.
pub fn tick(app: &mut App, view: Option<&View>) {
    let on = app.ext.game_running && app.pref("pref_minimap", true);
    let m = &app.ext.prefs.minimap;
    if !on && !m.started { return; }
    if on && m.made.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) { return; }
    let scene = if on { view.filter(|v| v.ready).and_then(|v| scene_of(app, v)).unwrap_or_default() } else { Scene::default() };
    let m = &mut app.ext.prefs.minimap;
    m.made = Some(Instant::now());
    let any = !scene.sheets.is_empty();
    if let Ok(mut s) = m.scene.lock() { *s = scene; }
    if any && !m.started && cfg!(windows) {
        #[cfg(windows)]
        { let shared = m.scene.clone(); m.started = std::thread::Builder::new().name("ingame-minimap".into()).stack_size(8 << 20).spawn(move || win::run(shared, None)).is_ok(); }
    }
}

/// The maps the game may show where Link is: his zone's, and around the ranch or the lake the
/// plain's too, since the game changes from one to the other at a border of its own.
fn keys(index: &Value, view: &View, raw: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = view.banc.iter().cloned().chain(raw.map(mi::map_key)).collect();
    if let Some(plain) = out.iter().find(|k| mi::split_banc(k).0 == "HyruleField").cloned() {
        for zone in ["LonLonRanch", "LakeHylia"] {
            let k = plain.replace("HyruleField", zone);
            let Some(p) = view.pos else { continue };
            if index["layouts"].get(&k).is_none() { continue; }
            let f = mi::frame(&index["layouts"][&k]);
            if f[0] < p[0] as f64 && (p[0] as f64) < f[2] && f[1] < p[2] as f64 && (p[2] as f64) < f[3] { out.push(k); }
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|k| index["layouts"].get(k).is_some() && seen.insert(k.clone()));
    out
}

fn scene_of(app: &App, view: &View) -> Option<Scene> {
    let service = app.tracker.as_ref()?;
    let index = service.index()?;
    let raw = service.live.lock().ok()?.banc.clone();
    let mut sheets = vec![];
    for key in keys(&index, view, raw.as_deref()) {
        let layout = &index["layouts"][&key];
        let dungeon = layout["floors"].as_array().is_some_and(|f| !f.is_empty());
        let floor = if dungeon { mi::floor_of(&index, &key, view.pos?.map(|v| v as f64)) } else { None };
        let pictures: Vec<PathBuf> = if dungeon {
            let f = layout["floors"].as_array()?.iter().find(|f| f["label"].as_str() == floor.as_deref())?;
            f["picture"].as_str().and_then(|p| service.picture(p, f["back"].as_str())).into_iter().collect()
        } else {
            layout["picture"].as_str().map(mm::field_members).unwrap_or_default().iter().filter_map(|p| service.picture(p, None)).collect()
        };
        if pictures.is_empty() { continue; }
        let model = gamemap::build(app, view, &index, &key);
        let range = floor.as_deref().map(|f| mi::floor_range(layout, f));
        sheets.push(Sheet { dots: dots(&model.points, range, view.pos), key, floor, pictures });
    }
    Some(Scene { sheets, index: Some(index), nup: PathBuf::from(&app.nup), live: service.live.clone() })
}

/// The checks still to do on Link's floor; the closest open one stands out.
fn dots(points: &[gamemap::Point], floor: Option<(f64, f64)>, link: Option<[f32; 3]>) -> Vec<Dot> {
    let here = |p: &&gamemap::Point| p.row.state != "done" && floor.is_none_or(|(low, high)| low <= p.y && p.y < high);
    let link = link.map(|l| l.map(|v| v as f64));
    let next = link.and_then(|l| points.iter().filter(here).filter(|p| p.row.state == "available").min_by(|a, b| a.distance(&l).total_cmp(&b.distance(&l)))).map(|p| p.row.id.clone());
    let mut out: Vec<Dot> = points.iter().filter(here).map(|p| Dot { x: p.x, z: p.z, night: p.row.night, next: next.as_ref() == Some(&p.row.id),
        look: match p.row.state { "available" => Look::Open, "partial" => Look::Partial, _ => Look::Blocked } }).collect();
    // The open ones on top of the others, the closest last.
    out.sort_by_key(|d| (d.next, match d.look { Look::Blocked => 0, Look::Partial => 1, Look::Open => 2 }));
    out
}

// ------------------------------------------------------------------ drawing
/// Half width of a dot with its rings, in units of the game's screen (2 units for 1 pixel in 1080p).
const REACH: f64 = 22.0;

/// Pixels of a window covered by the pane: (x, y, width, height, pixels per unit).
fn place(pane: &Pane, w: i32, h: i32) -> (i32, i32, i32, i32, f64) {
    let (l, t, s) = mm::view_of(w as f64, h as f64);
    let x = |u: f64| l + (u + mm::SCREEN.0 / 2.0) * s;
    let y = |u: f64| t + (mm::SCREEN.1 / 2.0 - u) * s;
    let (x0, y0) = (x(pane[0]).floor() as i32, y(pane[3]).floor() as i32);
    (x0, y0, x(pane[2]).ceil() as i32 - x0, y(pane[1]).ceil() as i32 - y0, s)
}

/// Where the dots fall in the pane, in units; those outside are left out.
fn laid(dots: &[Dot], pane: &Pane, fit: &Fit) -> Vec<(Dot, f64, f64)> {
    dots.iter().filter_map(|d| { let (x, y) = fit.to_screen(d.x, d.z); (x > pane[0] && x < pane[2] && y > pane[1] && y < pane[3]).then_some((*d, x, y)) }).collect()
}

/// The picture laid over the game's minimap: clear everywhere but under the dots.
pub fn paint(painter: &mut Painter, dots: &[Dot], pane: &Pane, fit: &Fit, w: i32, h: i32) -> (Bitmap, i32, i32) {
    let (px, py, pw, ph, s) = place(pane, w, h);
    // One point is one pixel of a 1080p screen.
    let ppp = (2.0 * s).max(0.4) as f32;
    let (l, t, _) = mm::view_of(w as f64, h as f64);
    let list: Vec<(Dot, egui::Pos2)> = laid(dots, pane, fit).into_iter().map(|(d, x, y)| {
        (d, pos2(((l + (x + mm::SCREEN.0 / 2.0) * s - px as f64) / ppp as f64) as f32, ((t + (mm::SCREEN.1 / 2.0 - y) * s - py as f64) / ppp as f64) as f32))
    }).collect();
    let b = painter.paint(vec2(pw as f32 / ppp, ph as f32 / ppp), ppp, |_, p| {
        for (d, c) in &list {
            let (r, color, a) = match d.look { Look::Open => (4.2, st::GREEN, 0.95), Look::Partial => (3.8, st::AMBER, 0.9), Look::Blocked => (2.8, Color32::from_rgb(0x5A, 0x62, 0x60), 0.75) };
            if d.look != Look::Blocked { p.circle_filled(*c, r + 3.0, st::alpha(color, 0.22)); }
            p.circle(*c, r, st::alpha(color, a), Stroke::new(1.3, st::alpha(st::BG, a)));
            if d.night { p.circle_stroke(*c, r + 2.0, Stroke::new(1.0, st::alpha(st::NIGHT, a))); }
            if d.next { p.circle_stroke(*c, r + 3.6, Stroke::new(1.8, st::GOLD)); }
        }
    });
    (b, px, py)
}

// ------------------------------------------------------------------ search
/// The map being shown.
pub struct Lock { key: String, floor: Option<String>, picture: usize, plan: mm::Plan, fit: Fit, base: f64, misses: u32 }

/// Pictures read, rooms of the dungeons.
#[derive(Default)]
struct Known { pictures: std::collections::HashMap<PathBuf, Arc<mm::Picture>>, rooms: Option<(PathBuf, Value)>, tries: u32 }

impl Known {
    fn picture(&mut self, path: &std::path::Path) -> Option<Arc<mm::Picture>> {
        if let Some(p) = self.pictures.get(path) { return Some(p.clone()); }
        // A few maps at a time are enough.
        if self.pictures.len() > 6 { self.pictures.clear(); }
        let p = Arc::new(mm::Picture::new(&image::open(path).ok()?.to_rgba8()));
        self.pictures.insert(path.to_path_buf(), p.clone());
        Some(p)
    }
    fn rooms(&mut self, nup: &std::path::Path) -> &Value {
        if self.rooms.as_ref().is_none_or(|r| r.0 != nup) {
            let v = mm::rooms(nup).unwrap_or_else(|e| { note(&format!("salles des donjons : {e}")); Value::Null });
            self.rooms = Some((nup.to_path_buf(), v));
        }
        &self.rooms.as_ref().unwrap().1
    }
    fn plan(&mut self, scene: &Scene, sheet: &Sheet) -> Option<mm::Plan> {
        let index = scene.index.clone()?;
        let layout = &index["layouts"][&sheet.key];
        if sheet.floor.is_none() { return mm::field_plan(layout, &sheet.key, self.rooms(&scene.nup)); }
        let pos = scene.live.lock().ok()?.pos?;
        mm::dungeon_plan(layout, &sheet.key, self.rooms(&scene.nup), (pos[0] as f64, pos[2] as f64))
    }
    /// The next other place to look at, once the zone's own has failed a few times.
    fn elsewhere(&mut self, scene: &Scene, sheet: &Sheet) -> Option<mm::Plan> {
        if sheet.floor.is_some() || self.tries < 6 { return None; }
        let (index, turn) = (scene.index.clone()?, self.tries as usize);
        mm::field_elsewhere(&index["layouts"][&sheet.key], &sheet.key, self.rooms(&scene.nup), turn)
    }
}

fn dir() -> PathBuf { crate::paths::state_dir().join("minimap") }

/// A short journal, to see afterwards which zones were recognised.
fn note(line: &str) {
    use std::io::Write;
    let file = dir().join("journal.txt");
    let _ = std::fs::create_dir_all(dir());
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > 200_000) { let _ = std::fs::remove_file(&file); }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) { let _ = writeln!(f, "{} {line}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S")); }
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::gui::ingame_window::win::{client, find_game, Layer};
    use std::collections::HashMap;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// Pixels of the screen, as shown.
    fn grab(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<[u8; 3]>> {
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            let mut out = None;
            if !dib.is_null() && !bits.is_null() {
                let old = SelectObject(dc, dib);
                if BitBlt(dc, 0, 0, w, h, screen, x, y, SRCCOPY) != 0 {
                    GdiFlush();
                    out = Some(std::slice::from_raw_parts(bits as *const [u8; 4], (w * h) as usize).iter().map(|p| [p[2], p[1], p[0]]).collect());
                }
                SelectObject(dc, old);
            }
            if !dib.is_null() { DeleteObject(dib); }
            DeleteDC(dc);
            ReleaseDC(std::ptr::null_mut(), screen);
            out
        }
    }

    /// What is on screen under a pane of the game at `c` (client area).
    fn shot(pane: &Pane, c: (i32, i32, i32, i32)) -> Option<mm::Shot> {
        let at = mm::area(pane, c.2, c.3)?;
        Some(mm::Shot::new(&grab(c.0 + at.0, c.1 + at.1, at.2, at.3)?, at, (c.2, c.3)))
    }

    /// Keep what the game showed where the minimap was not recognised, on this PC only: one picture per
    /// map, the one closest to a minimap (its score is in its name), since most of the time the game
    /// simply shows none (menu, dialogue, scene, loading).
    fn keep_sample(name: &str, score: f64, pane: &Pane, c: (i32, i32, i32, i32)) {
        let files: Vec<PathBuf> = std::fs::read_dir(dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "png")).collect();
        let old = files.iter().find_map(|p| Some((p, p.file_stem()?.to_str()?.strip_prefix(name)?.strip_prefix(' ')?.parse::<f64>().ok()?)));
        if match old { Some((_, s)) => score < s + 0.05, None => files.len() >= 60 } { return; }
        let Some(at) = mm::area(pane, c.2, c.3) else { return };
        let Some(px) = grab(c.0 + at.0, c.1 + at.1, at.2, at.3) else { return };
        let img = image::RgbImage::from_fn(at.2 as u32, at.3 as u32, |x, y| image::Rgb(px[(y as i32 * at.2 + x as i32) as usize]));
        let _ = std::fs::create_dir_all(dir());
        if img.save(dir().join(format!("{name} {score:.2}.png"))).is_ok() { if let Some((p, _)) = old { let _ = std::fs::remove_file(p); } }
    }

    fn search(scene: &Scene, known: &mut Known, c: (i32, i32, i32, i32), missed: &mut HashMap<String, (Instant, bool, f64)>, front: bool) -> Option<Lock> {
        let mut best: Option<(mm::Found, Lock)> = None;
        for sheet in &scene.sheets {
            let Some(own) = known.plan(scene, sheet) else { continue };
            let plans: Vec<mm::Plan> = [Some(own.clone()), known.elsewhere(scene, sheet)].into_iter().flatten().collect();
            let mut top = -1.0f64;
            for plan in &plans {
                // Another zone's place is only for a map not found at its own.
                if plan.guessed && best.is_some() { continue; }
                let Some(shot) = shot(&plan.pane, c) else { continue };
                for (i, path) in sheet.pictures.iter().enumerate() {
                    let Some(pic) = known.picture(path) else { continue };
                    let Some(f) = mm::find(&shot, &pic, plan) else { continue };
                    if !plan.guessed { top = top.max(f.score); }
                    if !f.sure(plan) || best.as_ref().is_some_and(|b| b.0.score >= f.score) { continue; }
                    best = Some((f, Lock { key: sheet.key.clone(), floor: sheet.floor.clone(), picture: i, plan: plan.clone(), fit: f.fit, base: f.score, misses: 0 }));
                }
            }
            let name = format!("{}{}", sheet.key, sheet.floor.as_ref().map(|f| format!("-{f}")).unwrap_or_default());
            let e = missed.entry(name.clone()).or_insert((Instant::now(), false, -1.0));
            e.2 = e.2.max(top);
            if best.is_none() && front && e.0.elapsed() > Duration::from_secs(20) && scene.sheets.len() == 1 {
                if !e.1 {
                    e.1 = true;
                    let what = if e.2 < 0.0 { "aucune minimap à l'écran".to_string() } else { format!("minimap non reconnue ou absente (meilleure ressemblance {:.2})", e.2) };
                    note(&format!("{name} : {what}, fenêtre {}x{}", c.2, c.3));
                }
                if top > 0.25 { keep_sample(&name, top, &own.pane, c); }
            }
        }
        let (f, lock) = best?;
        let name = format!("{}{}", lock.key, lock.floor.as_ref().map(|f| format!("-{f}")).unwrap_or_default());
        // One line per map and per run is enough.
        if missed.get(&name).is_none_or(|m| m.2 < 2.0) {
            note(&format!("{name} : minimap reconnue{}, ressemblance {:.2} (à côté {:.2}, autrement {:.2}), centre ({:.0}, {:.0}), {:.3} unités par mètre, fenêtre {}x{}", if lock.plan.guessed { " à la place d'une autre zone" } else { "" },
                f.score, f.beside, f.rival, f.fit.x, f.fit.y, f.fit.k, c.2, c.3));
            missed.insert(name, (Instant::now(), true, 2.0));
        }
        Some(lock)
    }

    /// Until the Toolbox closes. `title`: follow the window of that name instead of the game (trials).
    pub fn run(shared: Arc<Mutex<Scene>>, title: Option<String>) {
        let Some(mut layer) = Layer::new() else { return note("la fenêtre n'a pas pu être créée") };
        let mut painter = Painter::new();
        let mut known = Known::default();
        let mut game: Option<HWND> = None;
        let mut looked = Instant::now() - Duration::from_secs(10);
        let mut lock: Option<Lock> = None;
        let mut missed = HashMap::new();
        let mut drawn: Option<((i32, i32, i32, i32), Vec<Dot>)> = None;
        // Dots over the game right now, to leave out when looking at the screen.
        let mut over: Vec<(f64, f64, f64)> = vec![];
        loop {
            unsafe {
                let mut m: MSG = std::mem::zeroed();
                while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 { TranslateMessage(&m); DispatchMessageW(&m); }
            }
            if Arc::strong_count(&shared) == 1 { return; }
            let scene = shared.lock().map(|s| s.clone()).unwrap_or_default();
            if scene.sheets.is_empty() { layer.hide(); lock = None; drawn = None; over.clear(); std::thread::sleep(Duration::from_millis(250)); continue; }
            if game.is_some_and(|g| unsafe { IsWindow(g) } == 0) { game = None; }
            if looked.elapsed() > Duration::from_secs(if game.is_some() { 2 } else { 1 }) { looked = Instant::now(); game = find_game(title.as_deref()); }
            let place = game.filter(|g| unsafe { IsIconic(*g) == 0 && IsWindowVisible(*g) != 0 }).and_then(|g| client(g).map(|c| (g, c)));
            let Some((g, c)) = place else { layer.hide(); drawn = None; over.clear(); std::thread::sleep(Duration::from_millis(250)); continue };
            // The map shown is still the right one, and still on screen?
            if let Some(l) = &mut lock {
                let sheet = scene.sheets.iter().find(|s| s.key == l.key && s.floor == l.floor);
                let seen = sheet.and_then(|s| s.pictures.get(l.picture)).and_then(|p| known.picture(p)).zip(shot(&l.plan.pane, c))
                    .map(|(pic, shot)| mm::still(&shot, &pic, &l.plan, &l.fit, &over)).unwrap_or(-1.0);
                if seen >= (l.base * 0.6).max(0.35) { l.misses = 0; } else { l.misses += 1; }
                if sheet.is_none() || l.misses >= 2 { lock = None; layer.hide(); drawn = None; over.clear(); }
            }
            let waiting = lock.is_none();
            if waiting {
                let front = unsafe { GetForegroundWindow() } == g;
                lock = search(&scene, &mut known, c, &mut missed, front);
                known.tries = if lock.is_some() { 0 } else { known.tries + 1 };
            }
            if let Some(l) = &lock {
                let dots = scene.sheets.iter().find(|s| s.key == l.key && s.floor == l.floor).map(|s| s.dots.clone()).unwrap_or_default();
                if layer.restored() { drawn = None; }
                if drawn.as_ref().is_none_or(|d| d.0 != c || d.1 != dots) {
                    let (b, x, y) = paint(&mut painter, &dots, &l.plan.pane, &l.fit, c.2, c.3);
                    if layer.draw(&b, c.0 + x, c.1 + y) {
                        over = laid(&dots, &l.plan.pane, &l.fit).into_iter().map(|(_, x, y)| (x, y, REACH)).collect();
                        drawn = Some((c, dots));
                    }
                }
                layer.above(g);
            }
            std::thread::sleep(Duration::from_millis(if lock.is_some() { 120 } else if known.tries > 20 { 900 } else { 350 }));
        }
    }
}

// ------------------------------------------------------------------ trials
/// The layouts of a map index file, or of the game file itself.
fn layouts(path: &std::path::Path) -> anyhow::Result<Value> {
    if path.extension().is_some_and(|e| e == "json") { return Ok(crate::pyjson::read(path)?["layouts"].clone()); }
    Ok(Value::Object(mi::read_layouts(&crate::game::gamefs::GameFs::open(path)?)?))
}

/// A screen of the game cut out of `file`: x, y, width, height.
fn screen(file: &str, cut: &[String]) -> anyhow::Result<(Vec<[u8; 3]>, (i32, i32))> {
    let mut img = image::open(file)?.to_rgb8();
    if let [x, y, w, h] = cut.iter().filter_map(|v| v.parse::<u32>().ok()).collect::<Vec<_>>()[..] { img = image::imageops::crop_imm(&img, x, y, w, h).to_image(); }
    Ok((img.pixels().map(|p| p.0).collect(), (img.width() as i32, img.height() as i32)))
}

fn cut_shot(px: &[[u8; 3]], win: (i32, i32), pane: &Pane) -> Option<mm::Shot> {
    let at = mm::area(pane, win.0, win.1)?;
    let mut cut = Vec::with_capacity((at.2 * at.3) as usize);
    for y in 0..at.3 { for x in 0..at.2 { cut.push(px[((at.1 + y) * win.0 + at.0 + x) as usize]); } }
    Some(mm::Shot::new(&cut, at, win))
}

/// The checks of a map with made-up states.
fn trial_dots(index: &Value, key: &str) -> anyhow::Result<Vec<Dot>> {
    let cat: Value = serde_json::from_str(super::tracker::BUNDLED_CATALOGUE)?;
    let rows: Vec<(String, String, String)> = cat["checks"].as_array().into_iter().flatten().map(|c| { let n = c["name"].as_str().unwrap_or(""); (c["id"].as_str().unwrap_or("").to_string(), n.to_string(), crate::tracker::places::zone_of(n, c["zone"].as_str().unwrap_or(""))) }).collect();
    let list: Vec<crate::tracker::places::Row> = rows.iter().map(|r| crate::tracker::places::Row { id: &r.0, name: &r.1, zone: &r.2, hash: "" }).collect();
    let places = crate::tracker::places::build(&index, &list);
    let mut spots: Vec<(&String, f64, f64)> = places.iter().flat_map(|(id, l)| l.iter().filter(|p| p.map == key).map(move |p| (id, p.x, p.z))).collect();
    spots.sort_by(|a, b| a.0.cmp(b.0));
    Ok(spots.iter().enumerate().map(|(i, s)| Dot { x: s.1, z: s.2, look: if i % 3 == 0 { Look::Blocked } else { Look::Open }, night: i % 4 == 2, next: i == 1 }).collect())
}

/// `minimap check <game.nup> <screen.png> [x y w h]`: every map of the game looked for on that screen.
/// `minimap maps <game.nup> <screen.png> [x y w h]`: every map laid on that screen, then looked for.
/// `minimap preview <map_index.json> <map> <screen.png> <out.png> [x y w h]`: made-up states over a screen.
/// `minimap show <game.nup> <map_index.json> <map> <window title> [seconds]`: the real overlay over a window.
pub fn dev(args: &[String]) -> anyhow::Result<()> {
    let arg = |i: usize| args.get(i).map(|s| s.as_str()).unwrap_or("");
    match arg(1) {
        what @ ("check" | "maps") => {
            let nup = std::path::Path::new(arg(2));
            let game = crate::game::gamefs::GameFs::open(nup)?;
            let layouts = Value::Object(mi::read_layouts(&game)?);
            let rooms = mm::rooms(nup)?;
            let (px, win) = screen(arg(3), args.get(4..).unwrap_or(&[]))?;
            let open = |member: &str, back: Option<&str>| -> anyhow::Result<image::RgbaImage> { Ok(image::open(mi::picture_path(member, back).map(Ok).unwrap_or_else(|| mi::make_picture(&game, member, back))?)?.to_rgba8()) };
            for (key, layout) in layouts.as_object().into_iter().flatten() {
                let mut list: Vec<(String, mm::Plan, image::RgbaImage)> = vec![];
                let floors = layout["floors"].as_array().cloned().unwrap_or_default();
                if floors.is_empty() {
                    let Some(plan) = mm::field_plan(layout, key, &rooms) else { println!("{key}: pas de minimap"); continue };
                    for m in layout["picture"].as_str().map(mm::field_members).unwrap_or_default() { list.push((m.rsplit('/').next().unwrap_or("").to_string(), plan.clone(), open(&m, None)?)); }
                } else {
                    let Some(room) = rooms[key].as_array().and_then(|r| r.first()) else { println!("{key}: pas de salle"); continue };
                    let plan = mm::dungeon_plan(layout, key, &rooms, (room[0].as_f64().unwrap_or(0.0), room[1].as_f64().unwrap_or(0.0)));
                    for f in &floors { if let (Some(p), Some(plan)) = (f["picture"].as_str(), &plan) { list.push((format!("{key} {}", f["label"].as_str().unwrap_or("")), plan.clone(), open(p, f["back"].as_str())?)); } }
                }
                for (name, plan, img) in list {
                    let pic = mm::Picture::new(&img);
                    let real = if plan.paper { plan.fits[3] } else { Fit { x: plan.fits[0].x + 5.0, y: plan.fits[0].y - 6.0, ..plan.fits[0] } };
                    let laid_on = if what == "maps" { lay(&px, win, &plan, &img, &real) } else { px.clone() };
                    let t = Instant::now();
                    match cut_shot(&laid_on, win, &plan.pane).and_then(|s| mm::find(&s, &pic, &plan)) {
                        Some(f) => println!("{name}: {} {:.2} à côté {:.2}, {:.0} {:.0} k {:.3}{} ({} ms)", if f.sure(&plan) { "OUI" } else { "non" }, f.score, f.beside, f.fit.x, f.fit.y, f.fit.k,
                            if what == "maps" { format!(", écart {:.1} unités", f.fit.apart(&real)) } else { String::new() }, t.elapsed().as_millis()),
                        None => println!("{name}: rien"),
                    }
                }
            }
            Ok(())
        }
        "preview" => {
            let layouts = layouts(std::path::Path::new(arg(2)))?;
            let index = crate::pyjson::read(std::path::Path::new(arg(2)))?;
            let plan = mm::field_plan(&layouts[arg(3)], arg(3), &Value::Null).ok_or_else(|| anyhow::anyhow!("pas de minimap"))?;
            let (px, win) = screen(arg(4), args.get(6..).unwrap_or(&[]))?;
            let dots = trial_dots(&index, arg(3))?;
            let (b, x, y) = paint(&mut Painter::new(), &dots, &plan.pane, &plan.fits[0], win.0, win.1);
            let mut out = Bitmap { w: win.0 as usize, h: win.1 as usize, px: px.iter().map(|p| [p[0], p[1], p[2], 255]).collect() };
            out.blend(&b, x, y, 1.0);
            out.save_png(std::path::Path::new(arg(5)))?;
            println!("{} checks", dots.len());
            Ok(())
        }
        #[cfg(windows)]
        "show" => {
            let index = crate::pyjson::read(std::path::Path::new(arg(3)))?;
            let game = crate::game::gamefs::GameFs::open(std::path::Path::new(arg(2)))?;
            let mut pictures = vec![];
            for m in index["layouts"][arg(4)]["picture"].as_str().map(mm::field_members).unwrap_or_default() { pictures.push(mi::make_picture(&game, &m, None)?); }
            let sheet = Sheet { key: arg(4).into(), floor: None, pictures, dots: trial_dots(&index, arg(4))? };
            let shared = Arc::new(Mutex::new(Scene { sheets: vec![sheet], index: Some(Arc::new(index)), nup: PathBuf::from(arg(2)), live: Default::default() }));
            let (s2, title) = (shared.clone(), arg(5).to_string());
            let t = std::thread::spawn(move || win::run(s2, Some(title)));
            std::thread::sleep(Duration::from_secs(arg(6).parse().unwrap_or(20)));
            drop(shared);
            let _ = t.join();
            Ok(())
        }
        _ => anyhow::bail!("minimap check|maps <game.nup> <screen.png> [x y w h] | preview <map_index.json> <map> <screen.png> <out.png> [x y w h] | show <game.nup> <map_index.json> <map> <window title> [seconds]"),
    }
}

/// A map laid on a screen as the game would.
fn lay(px: &[[u8; 3]], win: (i32, i32), plan: &mm::Plan, img: &image::RgbaImage, fit: &Fit) -> Vec<[u8; 3]> {
    let (l, t, s) = mm::view_of(win.0 as f64, win.1 as f64);
    let mut out = px.to_vec();
    for (i, c) in out.iter_mut().enumerate() {
        let (x, y) = (((i as i32 % win.0) as f64 + 0.5 - l) / s - mm::SCREEN.0 / 2.0, mm::SCREEN.1 / 2.0 - ((i as i32 / win.0) as f64 + 0.5 - t) / s);
        if x < plan.pane[0] || x > plan.pane[2] || y < plan.pane[1] || y > plan.pane[3] { continue; }
        let (wx, wz) = (fit.wx + (x - fit.x) / fit.k, fit.wz - (y - fit.y) / fit.k);
        let (u, v) = ((wx - plan.frame[0]) / (plan.frame[2] - plan.frame[0]), (wz - plan.frame[1]) / (plan.frame[3] - plan.frame[1]));
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) { continue; }
        let q = img.get_pixel((u * img.width() as f64) as u32, (v * img.height() as f64) as u32);
        let a = q[3] as f32 / 255.0;
        for i in 0..3 { c[i] = (q[i] as f32 * a + c[i] as f32 * (1.0 - a)) as u8; }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracker::minimap::tests::{island, screen, shoot};
    use serde_json::json;

    fn row(id: &str, state: &'static str) -> super::super::tracker::CheckRow {
        super::super::tracker::CheckRow { id: id.into(), name: String::new(), en: String::new(), zone: "LonLonRanch".into(), zone_fr: String::new(), age: None, state, manual: false, night: false, minigame: false, mixed: true, need: None }
    }
    fn point(id: &str, state: &'static str, x: f64, y: f64) -> gamemap::Point { gamemap::Point { row: row(id, state), x, y, z: 239.0, floor: "same", shop: None, real: None } }

    #[test]
    fn only_what_is_left_on_this_floor() {
        let points = [point("a", "done", 0.0, 1.0), point("b", "available", 50.0, 1.0), point("c", "available", 5.0, 1.0), point("d", "blocked", 1.0, 1.0), point("e", "available", 0.0, 40.0)];
        let d = dots(&points, Some((0.0, 20.0)), Some([0.0, 1.0, 239.0]));
        assert_eq!(d.iter().map(|d| (d.x, d.look, d.next)).collect::<Vec<_>>(), [(1.0, Look::Blocked, false), (50.0, Look::Open, false), (5.0, Look::Open, true)]);
        assert_eq!(dots(&points, None, None).len(), 4);
    }

    #[test]
    fn dots_fall_on_their_place_and_nothing_else_is_covered() {
        let layout = json!({"center": [-86.0, 239.0], "height": 276.0, "aspect": 1.3888, "picture": "p", "floors": []});
        let plan = mm::field_plan(&layout, "LonLonRanch_Child", &json!({})).unwrap();
        let dot = |x, z| Dot { x, z, look: Look::Open, night: false, next: false };
        let dots = [dot(-86.0, 239.0), dot(-60.2, 180.5), dot(4000.0, 0.0)];
        for win in [(1280, 720), (2560, 1440), (1920, 1200)] {
            let (b, x, y) = paint(&mut Painter::new(), &dots, &plan.pane, &plan.fits[0], win.0, win.1);
            let s = win.0 as f64 / 3840.0;
            let top = (win.1 as f64 - 2160.0 * s) / 2.0;
            let clear = b.px.iter().filter(|p| p[3] == 0).count();
            assert!(clear * 100 > b.px.len() * 97, "{win:?}: the game stays visible");
            for (wx, wz) in [(-86.0, 239.0), (-60.2, 180.5)] {
                let (u, v) = plan.fits[0].to_screen(wx, wz);
                let (px, py) = ((u + 1920.0) * s, top + (1080.0 - v) * s);
                assert!(b.px[(py as i32 - y) as usize * b.w + (px as i32 - x) as usize][3] > 200, "{win:?} {wx}");
            }
        }
    }

    /// Our own dots do not make the minimap look gone.
    #[test]
    fn the_map_is_still_seen_under_the_dots() {
        let layout = json!({"center": [-86.0, 239.0], "height": 276.0, "aspect": 1.3888, "picture": "p", "floors": []});
        let plan = mm::field_plan(&layout, "LonLonRanch_Child", &json!({})).unwrap();
        let (img, win) = (island(1067, 1067, 1.0), (1920, 1080));
        let dots: Vec<Dot> = (0..60).map(|i| Dot { x: -150.0 + (i % 10) as f64 * 13.0, z: 190.0 + (i / 10) as f64 * 17.0, look: Look::Open, night: true, next: false }).collect();
        let px = screen(win, &plan, Some((&img, plan.fits[0])));
        let mut b = Bitmap { w: 1920, h: 1080, px: px.iter().map(|p| [p[0], p[1], p[2], 255]).collect() };
        let (over, x, y) = paint(&mut Painter::new(), &dots, &plan.pane, &plan.fits[0], win.0, win.1);
        b.blend(&over, x, y, 1.0);
        let px: Vec<[u8; 3]> = b.px.iter().map(|p| [p[0], p[1], p[2]]).collect();
        let hidden: Vec<(f64, f64, f64)> = laid(&dots, &plan.pane, &plan.fits[0]).into_iter().map(|(_, x, y)| (x, y, REACH)).collect();
        let s = mm::still(&shoot(&px, win, &plan), &mm::Picture::new(&img), &plan, &plan.fits[0], &hidden);
        assert!(s > 0.9, "{s}");
    }

    #[test]
    fn around_the_ranch_both_maps_are_looked_for() {
        let l = |x: f64, z: f64, h: f64| json!({"center": [x, z], "height": h, "aspect": mi::ASPECT, "floors": []});
        let index = json!({"layouts": {"HyruleField_Child": l(-23.0, 197.0, 736.0), "LonLonRanch_Child": l(-86.0, 239.0, 276.0), "LakeHylia_Child": l(-200.0, 490.0, 422.0)}});
        let at = |x: f32, z: f32| keys(&index, &View { banc: Some("HyruleField_Child".into()), pos: Some([x, 150.0, z]), ..Default::default() }, Some("HyruleField_Child"));
        assert_eq!(at(-60.0, 185.0), ["HyruleField_Child", "LonLonRanch_Child"]);
        assert_eq!(at(200.0, 0.0), ["HyruleField_Child"]);
    }
}
