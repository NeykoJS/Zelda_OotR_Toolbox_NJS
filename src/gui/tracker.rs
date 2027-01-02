//! Tracker: a background thread follows the running game (memory, every second) and the
//! newest save, the page shows the checks in French. Never what a location holds, except what an
//! Archipelago hint already told.
use crate::i18n::plural;
use crate::logic::rules::Watched;
use super::app::App;
use super::labels;
use super::style::{self as st, Btn};
use crate::tracker::auto_tracker::TrackerSession;
use crate::tracker::live_memory::{split_banc, LiveGameData};
use egui::{RichText, Vec2};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct CheckRow {
    pub id: String,
    pub name: String,
    pub en: String,
    pub zone: String,
    pub zone_fr: String,
    pub age: Option<&'static str>,
    pub state: &'static str,
    pub manual: bool,
    pub night: bool,
    pub minigame: bool,
    /// The seed put something else here (always false in a standard game).
    pub mixed: bool,
    /// French name of the item that would open this check (when one alone does).
    pub need: Option<String>,
}

/// A found item that opened checks: (French item, checks opened, their zones).
#[derive(Clone, Default)]
pub struct Unlocked { pub item: String, pub zones: Vec<String> }

/// No shuffled check can be done any more, and Ganon cannot be beaten yet.
#[derive(Clone, PartialEq, Debug)]
pub struct Stuck {
    /// The item that would open the most checks (shown name) and how many; None when it takes several.
    pub item: Option<(String, usize)>,
    /// Checks the tracker cannot judge.
    pub unsure: usize,
}

/// Past this many checks it cannot judge, the tracker does not say that Link is stuck.
const TOO_UNSURE: usize = 10;

#[derive(Clone, Default)]
pub struct View {
    pub ready: bool,
    pub error: String,
    pub status: String,
    pub live: bool,
    pub game_running: bool,
    pub rows: Vec<CheckRow>,
    pub zone: Option<String>,
    pub age: Option<&'static str>,
    pub inventory: Vec<(String, bool)>,
    pub keys: Vec<(String, String, String)>,
    pub updated: String,
    pub newly_done: Vec<String>,
    /// Every completed check (automatic and manual) and the goal, for the Archipelago client.
    pub completed: HashSet<String>,
    pub goal: bool,
    /// Missing items and what they open: (French item, checks, zones of those checks).
    pub blockers: Vec<(String, usize, Vec<String>)>,
    /// The same, counting the shuffled checks only.
    pub blockers_mixed: Vec<(String, usize, Vec<String>)>,
    /// Places of the seed that are not shuffled (0 in a standard game), and those left out of `rows`.
    pub plain: usize,
    pub hidden: Vec<CheckRow>,
    /// Last items found that opened checks, newest last.
    pub unlocked: Vec<Unlocked>,
    /// The zone Link was in before this one.
    pub prev_zone: Option<String>,
    /// Link's map (`KakarikoVillage_Child`), position (metres) and facing (radians, x→z).
    pub banc: Option<String>,
    pub pos: Option<[f32; 3]>,
    pub heading: Option<f64>,
    pub card: Option<crate::tracker::auto_tracker::SaveCard>,
    /// Where each check is drawn, interiors included (once the game's maps are read).
    pub places: Option<Arc<crate::tracker::places::Places>>,
    /// What the asked blocked checks still need (French); empty when items alone do not open them.
    pub needs: Arc<HashMap<String, Vec<String>>>,
    pub stuck: Option<Stuck>,
    /// Counts the tracker's turns: what is worked out from the checks is kept until it changes.
    pub turn: u64,
}

/// The check positions and map pictures, made in the background from the game file.
#[derive(Default)]
pub struct MapShared {
    pub index: Option<Arc<Value>>,
    pub error: String,
    pub status: String,
    pub pictures: HashMap<String, PathBuf>,
    pub failed: HashSet<String>,
    asked: HashSet<String>,
}

pub fn picture_key(member: &str, back: Option<&str>) -> String { format!("{member}|{}", back.unwrap_or("")) }

impl View {
    pub fn done(&self) -> usize { self.rows.iter().filter(|r| r.state == "done").count() }
    /// Keep the shuffled checks only; the others go to `hidden`. No effect without a seed.
    pub fn only_mixed(&mut self) {
        if self.plain == 0 { return; }
        let (rows, hidden) = std::mem::take(&mut self.rows).into_iter().partition(|r| r.mixed);
        self.rows = rows;
        self.hidden = hidden;
        self.blockers = std::mem::take(&mut self.blockers_mixed);
    }
}

/// Places of the original game a seed lists although the remake has none there, or lists them under
/// a name of its own (every chest of the remake has its own line).
const GHOSTS: [&str; 23] = ["Gerudo Training Ground Freestanding Key", "Ice Cavern Freestanding PoH", "GV Crate Freestanding PoH",
    "DMC Volcano Freestanding PoH", "DMC Wall Freestanding PoH", "DMC Deku Scrub",
    // Sellers of the original game: no Deku Scrub stands there on the remake's maps.
    "GC Deku Scrub Grotto Left", "GC Deku Scrub Grotto Center", "GC Deku Scrub Grotto Right",
    "DMC Deku Scrub Grotto Left", "DMC Deku Scrub Grotto Center", "DMC Deku Scrub Grotto Right",
    "ZR Deku Scrub Grotto Front", "ZR Deku Scrub Grotto Rear", "GV Deku Scrub Grotto Front", "GV Deku Scrub Grotto Rear",
    "Dodongos Cavern Deku Scrub Lobby", "Dodongos Cavern Deku Scrub Near Bomb Bag Left", "Dodongos Cavern Deku Scrub Near Bomb Bag Right",
    "Ganons Castle Deku Scrub Left", "Ganons Castle Deku Scrub Center-Left", "Ganons Castle Deku Scrub Center-Right", "Ganons Castle Deku Scrub Right"];

/// `chests`: the seed lists the remake's chests, so the original ones are repeats.
fn is_ghost(check: &Value, chests: bool) -> bool {
    check["randomized"].as_bool() != Some(true) && check["id"].as_str().is_some_and(|i| i.starts_with("ap#"))
        && ((chests && check["category"] == "vanilla_chest") || check["name"].as_str().is_some_and(|n| GHOSTS.contains(&n)))
}

pub fn ghosts(checks: &[Value]) -> HashSet<String> {
    let chests = checks.iter().any(|c| c["category"] == "full_chests");
    checks.iter().filter(|c| is_ghost(c, chests)).filter_map(|c| c["id"].as_str().map(String::from)).collect()
}

/// Places that are not shuffled, or 0 when nothing is (a standard game).
fn plain_count(mixed: &HashSet<String>, total: usize) -> usize { if mixed.is_empty() { 0 } else { total - mixed.len() } }

/// Missing items and what they open, most useful first, among the checks kept by `keep`.
fn blockers_of(unlocks: &[(String, Vec<String>)], zone_of: &HashMap<String, String>, keep: impl Fn(&str) -> bool) -> Vec<(String, usize, Vec<String>)> {
    let mut out: Vec<(String, usize, Vec<String>)> = unlocks.iter().filter_map(|(item, gids)| {
        let kept: Vec<&String> = gids.iter().filter(|g| keep(g)).collect();
        if kept.is_empty() { return None; }
        let mut zones: Vec<String> = kept.iter().filter_map(|g| zone_of.get(*g).cloned()).collect();
        zones.sort(); zones.dedup();
        Some((super::item_names::name(item), kept.len(), zones))
    }).collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.1));
    out.truncate(12);
    out
}

/// The shuffled checks left, when the tracker shows none of them as open.
fn none_open(rows: &[CheckRow]) -> Vec<&str> {
    let left: Vec<&CheckRow> = rows.iter().filter(|r| r.mixed && r.state != "done").collect();
    if left.iter().any(|r| matches!(r.state, "available" | "partial")) { vec![] } else { left.iter().map(|r| r.id.as_str()).collect() }
}

/// Every item the Archipelago server gave; None while that list is not sure.
type Owned = Arc<Mutex<Option<HashMap<String, usize>>>>;

enum Cmd { Tick(String, bool), Needs(String), Opens(Vec<String>, Sender<usize>), Stop }

pub struct Service { pub key: String, pub view: Arc<Mutex<Watched<View>>>, shown: Mutex<Option<Shown>>, tx: Sender<Cmd>, pub maps: Arc<Mutex<MapShared>>, map_tx: Sender<(String, Option<String>)>,
    pub live: Arc<Mutex<LivePos>>, live_stop: Arc<std::sync::atomic::AtomicBool>,
    /// Show the places the seed did not shuffle too.
    pub show_all: Arc<std::sync::atomic::AtomicBool>,
    /// What the Archipelago server gave.
    owned: Owned,
    /// Checks whose needs were asked, and when.
    needs_asked: Mutex<HashMap<String, Instant>> }

/// The view as last shown, and what it was made from: every page asks for it several times per frame.
struct Shown { changes: u64, all: bool, live: LivePos, index: bool, view: Arc<View> }

impl Drop for Service { fn drop(&mut self) { let _ = self.tx.send(Cmd::Stop); self.live_stop.store(true, std::sync::atomic::Ordering::Relaxed); } }

/// Where Link is, read from the running game about 120 times a second (its own thread, apart
/// from the save and logic work of the tracker).
#[derive(Clone, Default, PartialEq)]
pub struct LivePos { pub running: bool, pub banc: Option<String>, pub map_key: Option<String>, pub zone: Option<String>, pub age: Option<&'static str>, pub pos: Option<[f32; 3]>, pub heading: Option<f64> }

fn position_worker(live: Arc<Mutex<LivePos>>, stop: Arc<std::sync::atomic::AtomicBool>, ctx: egui::Context) {
    let mut locator = LiveGameData::new();
    let mut heading = crate::tracker::map_index::Heading::default();
    let mut last_check = Instant::now() - Duration::from_secs(10);
    let mut running = false;
    // Developer aid for screenshots (OOT_TOOLBOX_FAKELINK=HyruleField_Child,x,y,z): Link stands there.
    // With « @file », he stands where that file says, read again and again.
    if let Ok(place) = std::env::var("OOT_TOOLBOX_FAKELINK") {
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            let text = place.strip_prefix('@').map(|f| std::fs::read_to_string(f).unwrap_or_default());
            if let Some((b, p)) = text.as_deref().unwrap_or(&place).trim().split_once(',') {
                let p: Vec<f32> = p.split(',').filter_map(|n| n.trim().parse().ok()).collect();
                let (zone, age) = split_banc(b);
                if let (Ok(mut l), &[x, y, z]) = (live.lock(), &p[..]) {
                    *l = LivePos { banc: Some(b.into()), map_key: Some(crate::tracker::map_index::map_key(b)), zone: Some(zone), age, pos: Some([x, y, z]), heading: Some(0.6), running: true };
                }
                ctx.request_repaint();
            }
            if text.is_none() { return; }
            std::thread::sleep(Duration::from_millis(200));
        }
        return;
    }
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        if !running {
            if last_check.elapsed() < Duration::from_millis(1000) { std::thread::sleep(Duration::from_millis(100)); continue; }
            last_check = Instant::now();
            running = locator.game_running();
            if !running { if let Ok(mut l) = live.lock() { if l.running { *l = LivePos::default(); ctx.request_repaint(); } } continue; }
        }
        match locator.location() {
            Ok((banc, pos)) => {
                let h = heading.update(pos);
                let mut changed = false;
                if let Ok(mut l) = live.lock() {
                    if l.banc != banc {
                        let (z, a) = match &banc { Some(b) => { let (z, a) = split_banc(b); (Some(z), a) } None => (None, None) };
                        l.map_key = banc.as_deref().map(crate::tracker::map_index::map_key);
                        l.zone = z; l.age = a; l.banc = banc; changed = true;
                    }
                    if l.pos != pos || l.heading != h || !l.running { l.pos = pos; l.heading = h; l.running = true; changed = true; }
                }
                // Read 120 times a second, drawn 60 times at most.
                if changed { ctx.request_repaint_after(Duration::from_millis(16)); }
                std::thread::sleep(Duration::from_millis(8));
            }
            Err(_) => { running = locator.game_running(); last_check = Instant::now(); std::thread::sleep(Duration::from_millis(50)); }
        }
    }
}

/// What the tracker follows: a seed folder, or the vanilla catalogue of a standard game.
#[derive(Clone)]
pub enum Source { Seed(PathBuf), Vanilla(PathBuf) }

pub fn catalogue_path() -> PathBuf { crate::paths::state_dir().join("vanilla_catalogue.json") }

/// The checks of a standard 100 % game: names, zones and save flags, no game asset.
pub const BUNDLED_CATALOGUE: &str = include_str!("../../assets/vanilla_catalogue.json");

/// The catalogue file, written from the tool's own copy when it is missing or different.
pub fn ensure_catalogue() {
    let p = catalogue_path();
    // The file of an older version stays when only the exe is replaced: it must follow the exe.
    if std::fs::read(&p).is_ok_and(|old| old == BUNDLED_CATALOGUE.as_bytes()) { return; }
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    if let Err(e) = std::fs::write(&p, BUNDLED_CATALOGUE) { crate::paths::write_error_log(&format!("catalogue: {e}")); }
}

pub fn source_of(app: &App) -> Option<Source> {
    if let Some(dir) = &app.ext.artifact { return Some(Source::Seed(dir.clone())); }
    let standard = app.party_context.as_ref().map(|p| p.is_standard()).unwrap_or(true);
    if standard && catalogue_path().is_file() { return Some(Source::Vanilla(catalogue_path())); }
    None
}

impl Service {
    pub fn start(source: Source, slot: String, mods: String, nup: String, show_all: bool, ctx: egui::Context) -> Service {
        let key = match &source { Source::Seed(p) | Source::Vanilla(p) => format!("{}|{slot}|{mods}|{}", p.display(), crate::i18n::en()) };
        let view = Arc::new(Mutex::new(Watched::<View>::default()));
        if let Ok(mut v) = view.lock() { v.status = tr!("Démarrage du tracker…", "Starting the tracker…").into(); }
        let (tx, rx) = channel();
        let v2 = view.clone();
        let c2 = ctx.clone();
        let maps = Arc::new(Mutex::new(MapShared { status: tr!("Lecture des cartes du jeu…", "Reading the game's maps…").into(), ..Default::default() }));
        let (map_tx, map_rx) = channel();
        let m2 = maps.clone();
        let c3 = ctx.clone();
        let _ = std::thread::Builder::new().stack_size(64 << 20).spawn(move || map_worker(nup, m2, map_rx, ctx));
        let live = Arc::new(Mutex::new(LivePos::default()));
        let live_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (l2, s2) = (live.clone(), live_stop.clone());
        std::thread::spawn(move || position_worker(l2, s2, c3));
        let l3 = live.clone();
        let m3 = maps.clone();
        let show_all = Arc::new(std::sync::atomic::AtomicBool::new(show_all));
        let a2 = show_all.clone();
        let owned = Owned::default();
        let o2 = owned.clone();
        std::thread::spawn(move || run(source, slot, mods, v2, rx, c2, l3, m3, a2, o2));
        Service { key, view, shown: Default::default(), tx, maps, map_tx, live, live_stop, show_all, owned, needs_asked: Default::default() }
    }
    /// The decoded picture of a map, or None while it is being made (asked once).
    pub fn picture(&self, member: &str, back: Option<&str>) -> Option<PathBuf> {
        let k = picture_key(member, back);
        let mut m = self.maps.lock().ok()?;
        if let Some(p) = m.pictures.get(&k) { return Some(p.clone()); }
        if !m.failed.contains(&k) && m.asked.insert(k) { let _ = self.map_tx.send((member.to_string(), back.map(String::from))); }
        None
    }
    /// Map pictures asked and not made yet.
    pub fn pictures_pending(&self) -> usize { self.maps.lock().map(|m| m.asked.iter().filter(|k| !m.pictures.contains_key(*k) && !m.failed.contains(*k)).count()).unwrap_or(0) }
    /// The picture of a map if it is already made.
    pub fn picture_ready(&self, member: &str, back: Option<&str>) -> Option<PathBuf> { self.maps.lock().ok()?.pictures.get(&picture_key(member, back)).cloned() }
    /// What a blocked check still needs; worked out by the tracker's thread, None meanwhile.
    pub fn needs(&self, v: &View, r: &CheckRow) -> Option<Vec<String>> {
        if matches!(r.state, "done" | "available") { return None; }
        if let Some(n) = v.needs.get(&r.id) { return Some(n.clone()); }
        let mut asked = self.needs_asked.lock().ok()?;
        if asked.get(&r.id).map(|t| t.elapsed() > Duration::from_secs(5)).unwrap_or(true) {
            asked.insert(r.id.clone(), Instant::now());
            let _ = self.tx.send(Cmd::Needs(r.id.clone()));
        }
        None
    }
    /// How many checks these items would open together; the tracker's thread answers.
    pub fn opens(&self, items: Vec<String>) -> Receiver<usize> {
        let (tx, rx) = channel();
        let _ = self.tx.send(Cmd::Opens(items, tx));
        rx
    }
    pub fn index(&self) -> Option<Arc<Value>> { self.maps.lock().ok().and_then(|m| m.index.clone()) }
    /// What the Archipelago server gave so far (None: not connected, or items still on their way to the game).
    pub fn set_owned(&self, items: Option<HashMap<String, usize>>) { if let Ok(mut o) = self.owned.lock() { *o = items; } }
    pub fn tick(&self, id: &str, value: bool) { let _ = self.tx.send(Cmd::Tick(id.to_string(), value)); }
    /// The tracker's view with Link's latest position (read far more often than the rest).
    pub fn snapshot(&self) -> Arc<View> {
        let (Ok(view), Ok(mut shown)) = (self.view.lock(), self.shown.lock()) else { return Default::default() };
        let live = self.live.lock().map(|l| l.clone()).unwrap_or_default();
        let (changes, all) = (view.changes(), self.show_all.load(std::sync::atomic::Ordering::Relaxed));
        let index = self.index();
        if let Some(s) = shown.as_ref().filter(|s| s.changes == changes && s.all == all && s.index == index.is_some() && s.live == live) { return s.view.clone(); }
        let known = index.is_some();
        let v = Arc::new(self.compose((**view).clone(), all, &live, index));
        *shown = Some(Shown { changes, all, live, index: known, view: v.clone() });
        v
    }
    fn compose(&self, mut v: View, all: bool, l: &LivePos, index: Option<Arc<Value>>) -> View {
        if !all { v.only_mixed(); }
        if l.running {
            v.game_running = true;
            v.pos = l.pos; v.heading = l.heading;
            if l.banc.is_some() { v.banc = l.map_key.clone(); v.zone = l.zone.clone(); v.age = l.age; }
        }
        // The lake and the ranch are part of the plain's map, with a picture of their own.
        if let (Some(b), Some(i)) = (&v.banc, index) {
            if let Some((zone, map)) = crate::tracker::places::zone_inside(&i, b, v.pos) { v.zone = Some(zone); v.banc = Some(map); }
        }
        v
    }
}

fn map_worker(nup: String, maps: Arc<Mutex<MapShared>>, rx: Receiver<(String, Option<String>)>, ctx: egui::Context) {
    use crate::tracker::map_index as mi;
    let nup = PathBuf::from(nup);
    let set = |f: &dyn Fn(&mut MapShared)| { if let Ok(mut m) = maps.lock() { f(&mut m); } ctx.request_repaint(); };
    match mi::load_cached(Some(&nup)).map(Ok).unwrap_or_else(|| mi::ensure_index(&nup, &|_| {})) {
        Ok(i) => { let i = Arc::new(i); set(&|m| { m.index = Some(i.clone()); m.status.clear(); }); }
        Err(e) => { let e = e.to_string(); set(&|m| { m.error = e.clone(); m.status.clear(); }); }
    }
    if !crate::tracker::icons::all_ready() { let _ = crate::tracker::icons::extract(&nup); ctx.request_repaint(); }
    let mut game: Option<crate::game::gamefs::GameFs> = None;
    while let Ok((member, back)) = rx.recv() {
        let k = picture_key(&member, back.as_deref());
        let result = match mi::picture_path(&member, back.as_deref()) {
            Some(p) => Ok(p),
            None => (|| -> anyhow::Result<PathBuf> {
                if game.is_none() { game = Some(crate::game::gamefs::GameFs::open(&nup)?); }
                mi::make_picture(game.as_ref().unwrap(), &member, back.as_deref())
            })(),
        };
        match result {
            Ok(p) => set(&|m| { m.pictures.insert(k.clone(), p.clone()); }),
            Err(e) => { crate::paths::write_error_log(&format!("map picture {member}: {e:?}")); set(&|m| { m.failed.insert(k.clone()); }) }
        }
    }
}

fn newest_slot_save(mods: &str) -> Option<PathBuf> {
    let m = Path::new(mods);
    if mods.is_empty() { return None; }
    let root = if crate::fsutil::name_of(m).to_lowercase() == "mods" { m.parent() } else { None };
    crate::tracker::save_locations::newest_save(root, None, Some(m))
}

#[allow(clippy::too_many_arguments)]
fn run(source: Source, slot: String, mods: String, view: Arc<Mutex<Watched<View>>>, rx: Receiver<Cmd>, ctx: egui::Context, livepos: Arc<Mutex<LivePos>>, maps: Arc<Mutex<MapShared>>, show_all: Arc<std::sync::atomic::AtomicBool>, owned: Owned) {
    let set_error = |e: String| { if let Ok(mut v) = view.lock() { v.error = e; v.ready = false; } ctx.request_repaint(); };
    let (dir, vanilla) = match &source {
        Source::Seed(d) => (d.clone(), None),
        Source::Vanilla(c) => match crate::pyjson::read(c) {
            Ok(v) => (crate::paths::state_dir(), Some(v)),
            Err(e) => return set_error(trf!("Catalogue du 100 % illisible : {e}", "100% catalogue unreadable: {e}")),
        },
    };
    let live: Box<dyn crate::tracker::auto_tracker::LiveSource> = Box::new(LiveGameData::new());
    let mut session = match TrackerSession::new(&dir, &slot, "", Some(live), None, vanilla.as_ref()) {
        Ok(s) => s,
        Err(e) => return set_error(trf!("Tracker indisponible : {e}", "Tracker unavailable: {e}")),
    };
    session.ghosts = ghosts(&session.checks);
    let names: Vec<(String, String, String)> = session.checks.iter().filter(|c| !session.ghosts.contains(c["id"].as_str().unwrap_or(""))).map(|c| (
        c["id"].as_str().unwrap_or("").to_string(), c["name"].as_str().unwrap_or("").to_string(),
        crate::tracker::places::zone_of(c["name"].as_str().unwrap_or(""), c["zone"].as_str().unwrap_or("")))).collect();
    let mixed: HashSet<String> = session.checks.iter().filter(|c| c["randomized"].as_bool() == Some(true)).filter_map(|c| c["id"].as_str().map(String::from)).collect();
    let plain = plain_count(&mixed, names.len());
    let inv_rules: Vec<String> = session.metadata.as_ref().and_then(|m| m.get("inventory")).and_then(|v| v.as_array())
        .map(|a| { let mut seen = vec![]; for r in a { let i = r["item"].as_str().unwrap_or("").to_string(); if !seen.contains(&i) { seen.push(i); } } seen }).unwrap_or_default();
    let mut locator = LiveGameData::new();
    let mut last_save_lookup = Instant::now() - Duration::from_secs(60);
    let mut previous_done: Option<HashSet<String>> = None;
    let mut previous_open: Option<(HashSet<String>, HashSet<String>)> = None;
    let mut unlocked: Vec<Unlocked> = vec![];
    let mut last_zone: Option<String> = None;
    let mut prev_zone: Option<String> = None;
    let zone_of: HashMap<String, String> = names.iter().map(|(id, _, z)| (id.clone(), z.clone())).collect();
    let hash_of: HashMap<String, String> = session.metadata.as_ref().and_then(|m| m["checks"].as_object()).into_iter().flatten()
        .filter_map(|(id, r)| Some((id.clone(), r["collection"]["hash"].as_str()?.to_string()))).collect();
    // Seeds made with the night Skulltulas out by day have none to wait for.
    let always_out = session.manifest["settings"]["skulltulas_always_present"].as_bool().unwrap_or(false);
    let mut places: Option<Arc<crate::tracker::places::Places>> = None;
    let mut night_hashes: Option<HashSet<String>> = None;
    let mut needs: HashMap<String, Vec<String>> = HashMap::new();
    let mut needs_for: Option<(HashMap<String, i64>, usize)> = None;
    let mut stuck: Option<Stuck> = None;
    let mut stuck_for = None;
    let ap = !session.manifest["settings"]["archipelago"].is_null();
    let mut wanted: Vec<String> = vec![];
    let mut opens: Vec<(Vec<String>, Sender<usize>)> = vec![];
    let mut turn = 0u64;
    loop {
        let mut stop = false;
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                Cmd::Stop => stop = true,
                Cmd::Tick(id, value) => { let _ = session.set_completed(&id, value); session_force(&mut session); }
                Cmd::Needs(id) => wanted.push(id),
                Cmd::Opens(items, answer) => opens.push((items, answer)),
            }
        }
        if stop { return; }
        if last_save_lookup.elapsed() > Duration::from_secs(5) {
            last_save_lookup = Instant::now();
            session.save_path = newest_slot_save(&mods).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        }
        let summary = session.refresh();
        let lp = livepos.lock().map(|l| l.clone()).unwrap_or_default();
        let running = lp.running || locator.game_running();
        let (banc, pos, heading) = (lp.map_key.clone(), lp.pos, lp.heading);
        let (mut zone, age) = (lp.zone.clone(), lp.age);
        if let Some(i) = maps.lock().ok().and_then(|m| m.index.clone()) {
            if places.is_none() {
                let rows: Vec<crate::tracker::places::Row> = names.iter().map(|(id, name, zone)| crate::tracker::places::Row {
                    id, name, zone, hash: hash_of.get(id).map(|h| h.as_str()).unwrap_or("") }).collect();
                places = Some(Arc::new(crate::tracker::places::build(&i, &rows)));
                night_hashes = i["night"].as_array().filter(|a| !a.is_empty()).map(|a| a.iter().filter_map(|h| h.as_str().map(String::from)).collect());
            }
            if let Some((z, _)) = banc.as_deref().and_then(|b| crate::tracker::places::zone_inside(&i, b, pos)) { zone = Some(z); }
        }
        let night = |id: &str| !always_out && match (&night_hashes, hash_of.get(id)) {
            (Some(n), Some(h)) => n.contains(h),
            _ => session.is_night(id),
        };
        if zone.is_some() && zone != last_zone {
            if last_zone.is_some() { prev_zone = last_zone.clone(); }
            last_zone = zone.clone();
        }
        // What is told on every page follows the list: shuffled checks, or every place.
        let all = plain == 0 || show_all.load(std::sync::atomic::Ordering::Relaxed);
        let told = |id: &str| all || mixed.contains(id);
        let count = |session: &TrackerSession, items: &[String]| session.opened_by(items).map(|o| o.iter().filter(|g| zone_of.contains_key(*g) && told(g)).count()).unwrap_or(0);
        for (items, answer) in std::mem::take(&mut opens) { let _ = answer.send(count(&session, &items)); }
        let auto: HashSet<String> = names.iter().filter(|(id, _, _)| session.check_state(id).source == "save").map(|(id, _, _)| id.clone()).collect();
        let unlocks = session.unlocks();
        let mut need: HashMap<&str, &str> = HashMap::new();
        for (item, gids) in &unlocks { for g in gids { need.entry(g.as_str()).or_insert(item.as_str()); } }
        let rows: Vec<CheckRow> = names.iter().map(|(id, name, zone)| {
            let s = session.check_state(id);
            let (fr, age) = labels::check(name);
            let state = if s.completed { "done" } else { match s.access.as_str() { "available" => "available", "blocked" => "blocked", "partial" => "partial", _ => "unknown" } };
            CheckRow { id: id.clone(), name: fr, en: name.clone(), zone: zone.clone(), zone_fr: labels::zone(zone), age, state, manual: s.source == "manual",
                night: night(id), minigame: is_minigame(name), mixed: mixed.contains(id),
                need: if state == "done" || state == "available" { None } else { need.get(id.as_str()).map(|i| super::item_names::name(i)) } }
        }).collect();
        let blockers = blockers_of(&unlocks, &zone_of, |g| zone_of.contains_key(g));
        let blockers_mixed = blockers_of(&unlocks, &zone_of, |g| mixed.contains(g));
        let (counts, _, _) = session.inventory();
        // What a check needs is worked out again once an item or a check has changed.
        let now = (counts.clone(), rows.iter().filter(|r| r.state == "available" || r.state == "done").count());
        if needs_for.as_ref() != Some(&now) { needs.clear(); needs_for = Some(now.clone()); }
        // In Archipelago only the server knows everything Link has: nothing is said without it.
        let have = owned.lock().ok().and_then(|o| o.clone());
        let left = if ap && have.is_none() { vec![] } else { none_open(&rows) };
        let key = (now, left.len(), have);
        if stuck_for.as_ref() != Some(&key) {
            let have = &key.2;
            let server = have.as_ref().filter(|_| ap);
            stuck = session.dead_end(&left, server).filter(|unsure| *unsure <= TOO_UNSURE)
                .map(|unsure| Stuck { item: session.best_missing(&left, server).map(|(i, level, n)| (super::item_names::level_name(&i, level), n)), unsure });
            stuck_for = Some(key);
        }
        for id in std::mem::take(&mut wanted) { if !needs.contains_key(&id) { let n = needs_of(&session, &id); needs.insert(id, n); } }
        turn += 1;
        // An item found that opened checks: remembered for the tracker's message.
        let owned: HashSet<String> = counts.iter().filter(|(_, n)| **n > 0).map(|(i, _)| i.clone()).collect();
        let open: HashSet<String> = rows.iter().filter(|r| r.state == "available" || r.state == "partial").map(|r| r.id.clone()).collect();
        if let Some((prev_owned, prev_open)) = &previous_open {
            let gained: Vec<&String> = owned.iter().filter(|i| !prev_owned.contains(*i)).collect();
            let opened: Vec<String> = open.iter().filter(|g| !prev_open.contains(*g) && told(g)).filter_map(|g| zone_of.get(g).cloned()).collect();
            if let (Some(item), false) = (gained.first(), opened.is_empty()) {
                unlocked.push(Unlocked { item: super::item_names::name(item), zones: opened });
                if unlocked.len() > 5 { unlocked.remove(0); }
            }
        }
        previous_open = Some((owned, open));
        let inventory = inv_rules.iter().map(|i| (labels::item(i), counts.get(i).copied().unwrap_or(0) > 0)).collect();
        let keys = session.keys().into_iter().map(|(d, small, boss)| (
            labels::dungeon(&d),
            small.map(|(f, t)| format!("{f} / {t}")).unwrap_or_else(|| "—".into()),
            match boss { Some(true) => tr!("Clé du boss", "Boss Key").into(), Some(false) => "–".into(), None => tr!("Pas de boss", "No boss").into() })).collect();
        let newly: Vec<String> = match &previous_done {
            Some(prev) => rows.iter().filter(|r| auto.contains(&r.id) && !prev.contains(&r.id) && told(&r.id)).map(|r| r.name.clone()).collect(),
            None => vec![],
        };
        previous_done = Some(auto);
        if let Ok(mut v) = view.lock() {
            let mut newly_done = std::mem::take(&mut v.newly_done);
            newly_done.extend(newly);
            **v = View {
                ready: true, error: String::new(), status: status_text(&summary.status), live: summary.status.starts_with("Real time"),
                game_running: running, rows, zone, age, inventory, keys, updated: summary.updated_at.clone(), newly_done,
                completed: session.completed(), goal: session.goal_reached(), blockers, blockers_mixed, plain, hidden: vec![], unlocked: unlocked.clone(), prev_zone: prev_zone.clone(), banc, pos, heading, card: session.card.clone().or_else(fake_card), places: places.clone(),
                needs: Arc::new(needs.clone()), stuck: stuck.clone(), turn,
            };
        }
        ctx.request_repaint();
        // A second between two turns; a question about a check is answered at once.
        let next = Instant::now() + Duration::from_millis(1000);
        while let Ok(cmd) = rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
            match cmd {
                Cmd::Stop => return,
                Cmd::Tick(id, value) => { let _ = session.set_completed(&id, value); session_force(&mut session); break; }
                Cmd::Opens(items, answer) => { let _ = answer.send(count(&session, &items)); }
                Cmd::Needs(id) => if !needs.contains_key(&id) {
                    let n = needs_of(&session, &id);
                    needs.insert(id, n);
                    if let Ok(mut v) = view.lock() { v.needs = Arc::new(needs.clone()); }
                    ctx.request_repaint();
                },
            }
        }
    }
}

fn needs_of(session: &TrackerSession, id: &str) -> Vec<String> {
    session.requirements(id).unwrap_or_default().into_iter().map(|(i, n)| session.asked_as(&i, n)).map(|(i, n)| if n > 1 { format!("{} ×{n}", super::item_names::name(&i)) } else { super::item_names::name(&i) }).collect()
}

fn is_minigame(name: &str) -> bool {
    ["Shooting Gallery", "Bombchu Bowling", "Archery", "Diving", "Fishing", "Treasure Chest Game", "Dampe Race", "Horseback", "Frogs", "Ocarina Memory", "Marathon"]
        .iter().any(|k| name.contains(k))
}

/// A manual tick changes the done set without a new save: drop the cached fingerprint.
fn session_force(_s: &mut TrackerSession) {}

fn status_text(s: &str) -> String {
    let mut out = s.to_string();
    if crate::i18n::en() {
        for (a, b) in [("No save found yet and the game is not running. Start the game, or choose progress.sav.", "Launch the game and load a save: the tracker follows on its own."),
            ("Choose the progress.sav file of the game to track.", "No save found yet.")] { out = out.replace(a, b); }
        return out;
    }
    for (a, b) in [
        ("Real time (game memory)", "En direct (mémoire du jeu)"),
        ("Synced with the latest save", "À jour avec la dernière sauvegarde"),
        (" • chests at the latest save", " • coffres à la dernière sauvegarde"),
        (" • real time unavailable: ", " • direct indisponible : "),
        (" • accessibility unavailable: ", " • accessibilité indisponible : "),
        (" • accessibility not available for this seed", " • accessibilité non disponible pour cette seed"),
        (" • last state kept", " • dernier état gardé"),
        ("No save found yet and the game is not running. Start the game, or choose progress.sav.", "Lance le jeu et charge une sauvegarde : le tracker suit tout seul."),
        ("the running game is not the followed save (title screen or another slot)", "écran titre ou autre emplacement"),
        ("flags of the running game not readable", "drapeaux du jeu illisibles"),
        ("the running game is not this seed's", "le jeu lancé n'est pas cette seed"),
        ("This save is not linked to this seed. Start a new game with this seed.", "Cette sauvegarde n'est pas de cette seed : commence une nouvelle partie avec elle."),
        ("Choose the progress.sav file of the game to track.", "Aucune sauvegarde trouvée pour l'instant."),
        ("Seed generated with another logic version: regenerate it to filter accessibility.", "seed d'une autre version de la logique"),
    ] { out = out.replace(a, b); }
    out
}

// ------------------------------------------------------------------ page state
#[derive(Default)]
pub struct PageState { pub tab: usize, pub filter: usize, pub query: String, pub zone_pick: Option<String>, pub floor: Option<(String, String)>,
    /// « Tout Hyrule »: every map at once instead of one zone.
    pub global: bool,
    /// The check the player chose as next objective, in the game followed as `target_key`.
    pub target: Option<String>,
    pub target_key: String,
    /// Where Link was last seen: his zone, and his floor in a dungeon.
    seen: (Option<String>, Option<(String, String)>),
    /// A floor he may just be passing by, and since when.
    passing: Option<((String, String), Instant)>,
    /// The check last pointed at from the list, ringed on the map.
    pub pointed: Option<String>,
    /// Bring this check into view at the next drawing of the map.
    pub look_at: Option<String>,
    /// The green card, and the unlock it tells.
    card: st::LoopCard,
    pub atlas: super::atlas::State }

impl PageState {
    /// Back to the live map, on Link.
    pub fn follow(&mut self) { self.global = false; self.zone_pick = None; self.floor = None; self.pointed = None; self.look_at = None; }
    pub fn open_zone(&mut self, zone: &str) { self.global = false; self.zone_pick = Some(crate::tracker::places::picture_zone(zone).to_string()); self.floor = None; }
    /// Link walked into another zone, or took a stair: the map goes back to where he is.
    fn link_is_at(&mut self, now: Instant, zone: Option<&String>, floor: Option<(String, String)>) {
        if zone.is_some() && zone != self.seen.0.as_ref() {
            if !self.global { self.follow(); }
            self.seen.0 = zone.cloned();
        }
        let Some(floor) = floor else { self.passing = None; self.seen.1 = None; return };
        if Some(&floor) == self.seen.1.as_ref() { self.passing = None; return; }
        // Half a second on the new floor: a landing between two rooms does not turn the map back and forth.
        let same_map = self.seen.1.as_ref().is_some_and(|s| s.0 == floor.0);
        if same_map && self.passing.as_ref().filter(|p| p.0 == floor).is_none_or(|p| now - p.1 < Duration::from_millis(500)) {
            if self.passing.as_ref().is_none_or(|p| p.0 != floor) { self.passing = Some((floor, now)); }
            return;
        }
        self.floor = None;
        self.passing = None;
        self.seen.1 = Some(floor);
    }
    /// The floor of the map `key` Link is on.
    pub fn link_floor(&self, key: &str) -> Option<String> { self.seen.1.as_ref().filter(|s| s.0 == key).map(|s| s.1.clone()) }
}

/// The objective chosen by the player, while it is still to do.
pub fn target<'a>(app: &App, v: &'a View) -> Option<&'a CheckRow> {
    let id = app.tracker_page.target.as_ref()?;
    v.rows.iter().chain(&v.hidden).find(|r| r.id == *id && r.state != "done")
}

/// Show a check on the map: its zone and floor, or its place on the map of all Hyrule.
pub fn show_check(app: &mut App, v: &View, r: &CheckRow) {
    app.tracker_page.pointed = Some(r.id.clone());
    app.tracker_page.look_at = Some(r.id.clone());
    if app.tracker_page.global { return; }
    let Some(index) = app.tracker.as_ref().and_then(|t| t.index()) else { app.tracker_page.zone_pick = Some(r.zone.clone()); return; };
    let spots = v.places.as_ref().and_then(|p| p.get(&r.id)).cloned().unwrap_or_default();
    let shown = super::gamemap::shown_key(app, v, &index);
    // Already on the map on screen (Link's own, most often): stay there.
    if !shown.as_ref().is_some_and(|k| spots.iter().any(|p| p.map == *k)) && !shown.as_ref().is_some_and(|k| on_zone(k, &r.zone)) {
        app.tracker_page.open_zone(&r.zone);
    }
    let Some(key) = super::gamemap::shown_key(app, v, &index) else { return };
    if let Some(p) = spots.iter().find(|p| p.map == key) {
        if let Some(f) = crate::tracker::map_index::floor_at(&index["layouts"][&key], Some(p.y)) { app.tracker_page.floor = Some((key, f)); }
    }
}

fn on_zone(key: &str, zone: &str) -> bool { crate::tracker::map_index::split_banc(key).0 == crate::tracker::places::picture_zone(zone) }

/// Make a check the next objective and show where it is. A check already done is only shown.
pub fn aim_at(app: &mut App, v: &View, r: &CheckRow) {
    if r.state != "done" {
        app.tracker_page.target = Some(r.id.clone());
        app.tracker_page.target_key = app.tracker.as_ref().map(|t| t.key.clone()).unwrap_or_default();
    }
    show_check(app, v, r);
}

/// The objective is dropped once done, or when another game is followed.
fn follow_target(app: &mut App) {
    let Some(id) = app.tracker_page.target.clone() else { return };
    let done = match &app.tracker {
        Some(t) => t.key != app.tracker_page.target_key || t.view.lock().map(|v| v.ready && v.rows.iter().any(|r| r.id == id && r.state == "done")).unwrap_or(false),
        None => false,
    };
    if done { app.tracker_page.target = None; }
}

/// Ticking by hand is asked first: in an Archipelago game the server is told at once.
fn ask_tick(app: &mut App, r: &CheckRow) {
    let id = r.id.clone();
    let mut text = trf!("« {} » ({}) sera compté comme fait, sans que le jeu l'ait confirmé.", "“{}” ({}) will count as done, without the game having confirmed it.", r.name, r.zone_fr);
    if app.ext.ap_client.is_some() { text += tr!(" Il part aussi tout de suite au serveur Archipelago, et cet envoi ne s'annule pas.", " It also goes straight to the Archipelago server, and that cannot be undone."); }
    app.dialog = Some(super::app::Dialog::Confirm { title: tr!("Cocher ce check à la main ?", "Tick this check by hand?").into(), text, ok: tr!("Oui, le cocher", "Yes, tick it").into(),
        on_ok: Some(Box::new(move |app: &mut App| if let Some(t) = &app.tracker { t.tick(&id, true); })) });
}

/// Keep the service in line with the active game; called every frame.
pub fn ensure_service(app: &mut App) {
    let Some(source) = source_of(app) else { app.tracker = None; return; };
    let slot = app.party_context.as_ref().map(|p| p.id()).unwrap_or_else(|| "standard".into());
    let mods = app.mods.trim().to_string();
    let key = match &source { Source::Seed(p) | Source::Vanilla(p) => format!("{}|{slot}|{mods}|{}", p.display(), crate::i18n::en()) };
    if app.ext.party_job_paused { app.tracker = None; return; }
    if app.tracker.as_ref().map(|t| t.key != key).unwrap_or(true) {
        app.tracker = Some(Service::start(source, slot, mods, app.nup.clone(), app.pref(SHOW_ALL, false), app.ctx.clone()));
    }
}

/// Preference: list the places the seed did not shuffle too.
pub const SHOW_ALL: &str = "pref_tracker_all";

/// Switch between the shuffled checks and every place of the seed, and remember it.
fn set_show_all(app: &mut App, all: bool) {
    let done = |app: &App| app.tracker.as_ref().map(|t| t.snapshot().done()).unwrap_or(0);
    let before = done(app);
    if let Some(t) = &app.tracker { t.show_all.store(all, std::sync::atomic::Ordering::Relaxed); }
    // The session counts what is found while playing, not what the switch adds or removes.
    let after = done(app);
    if let Some((_, at)) = &mut app.ext.session { *at = (*at + after).saturating_sub(before); }
    app.write_state(SHOW_ALL, all.into());
}

/// Unlocked checks become toasts on every page.
pub fn drain_events(app: &mut App) {
    follow_target(app);
    let Some(t) = &app.tracker else { return };
    let v = t.snapshot();
    if v.game_running {
        let floor = t.index().and_then(|i| super::gamemap::floor_of_link(&i, &v));
        app.tracker_page.link_is_at(Instant::now(), v.zone.as_ref(), floor);
        if app.tracker_page.passing.is_some() { app.ctx.request_repaint_after(Duration::from_millis(100)); }
    }
    let news: Vec<String> = t.view.lock().map(|mut v| if v.newly_done.is_empty() { vec![] } else { std::mem::take(&mut v.newly_done) }).unwrap_or_default();
    if let Some(last) = news.last() {
        let text = if news.len() == 1 { trf!("Check fait : {last}", "Check done: {last}") } else { trf!("{} checks faits, dont {last}", "{} checks done, including {last}", news.len()) };
        app.notify(text);
    }
}

/// Window rect from the page rect (pages sit 64/100/48/24 px inside the window).
fn window_of(page: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(page.min - Vec2::new(64.0, 100.0), page.max + Vec2::new(48.0, 24.0))
}



pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let Some(service) = &app.tracker else {
        st::head(ui, "Tracker", tr!("Rien à suivre pour l'instant", "Nothing to track yet"), "");
        st::panel().show(ui, |ui| {
            ui.set_width(ui.available_width().min(620.0));
            let msg = if app.party_context.as_ref().map(|p| p.is_standard()).unwrap_or(true) && !catalogue_path().is_file() {
                trf!("Le catalogue du 100 % manque : place vanilla_catalogue.json dans {}.", "The 100% catalogue is missing: put vanilla_catalogue.json in {}.", crate::paths::state_dir().display())
            } else { tr!("Choisis une partie dans Parties : le tracker la suit tout seul dès que le jeu tourne.", "Choose a playthrough in Playthroughs: the tracker follows it on its own as soon as the game runs.").into() };
            st::body(ui, &msg);
        });
        return;
    };
    let v = service.snapshot();
    if !v.error.is_empty() {
        st::head(ui, "Tracker", tr!("Le tracker n'a pas pu démarrer", "The tracker could not start"), "");
        st::panel().show(ui, |ui| st::body(ui, &v.error));
        return;
    }
    let win = window_of(ui.max_rect());
    let t = ui.input(|i| i.time) as f32;
    let mut untick: Option<String> = None;
    let mut tick: Option<CheckRow> = None;
    let mut aim: Option<CheckRow> = None;
    let mut show: Option<CheckRow> = None;
    let total = v.rows.len();
    let done = v.done();
    let global = app.tracker_page.global;
    let model = if global { None } else { super::map::game_model(app, Some(&v)) };
    let here = if global { None } else { model.as_ref().map(|m| app.tracker_page.zone_pick.clone().unwrap_or_else(|| crate::tracker::map_index::split_banc(&m.key).0))
        .or_else(|| super::map::focus_zone(app, &v)) };
    let ap = app.ext.ap_client.is_some();
    let hinted = super::hints::all(app);
    if let Some(m) = &model { super::gamemap::floor_bar(app, ui, &v, m, egui::pos2(win.right() - 426.0, win.top() + 160.0)); }
    if let Some(s) = app.tracker.as_ref().map(|s| s.maps.lock().map(|m| (m.status.clone(), m.error.clone())).unwrap_or_default()) {
        let msg = if !s.0.is_empty() { s.0 } else if !s.1.is_empty() { trf!("Carte du jeu indisponible : {}", "Game map unavailable: {}", s.1) } else { String::new() };
        if !msg.is_empty() { ui.painter().text(egui::pos2(win.left() + 56.0, win.bottom() - 126.0), egui::Align2::LEFT_BOTTOM, msg, st::text(12.0), st::MUTED); }
    }

    // ---- top left: where Link comes from, where he is
    {
        let p = ui.painter().with_clip_rect(win);
        let from = if global { tr!("Carte globale", "World map").to_string() }
            else if app.tracker_page.zone_pick.is_some() { tr!("Zone choisie", "Chosen zone").to_string() }
            else if let Some(z) = v.prev_zone.as_ref().filter(|p| Some(*p) != here.as_ref()) { labels::zone(z) }
            else if let Some(r) = here.as_deref().and_then(super::map::region_name) { r.to_string() }
            else if v.game_running { tr!("Jeu lancé", "Game running").into() } else { tr!("Jeu fermé", "Game closed").into() };
        let y = win.top() + 128.0;
        let g = p.layout_no_wrap(from, st::text(14.0), st::MUTED);
        let mut x = win.left() + 56.0;
        p.galley(egui::pos2(x, y - g.size().y / 2.0), g.clone(), st::MUTED);
        x += g.size().x + 14.0;
        let (l, r) = (x, x + 56.0);
        let mut d = l - 8.0 + (t / 1.6).fract() * 8.0;
        while d < r {
            let (a, b) = (d.max(l), (d + 4.0).min(r));
            if b > a { p.line_segment([egui::pos2(a, y), egui::pos2(b, y)], egui::Stroke::new(2.0, st::GOLD)); }
            d += 8.0;
        }
        let name = here.as_ref().map(|z| labels::zone(z)).unwrap_or_else(|| tr!("Tout Hyrule", "All of Hyrule").into());
        let size = (38.0f32).min(38.0 * (win.right() - 430.0 - r - 14.0) / p.layout_no_wrap(name.clone(), st::title(38.0), st::TEXT).size().x);
        let g = p.layout_no_wrap(name, st::title(size), st::TEXT);
        let at = egui::pos2(r + 14.0, y - g.size().y / 2.0);
        for (dy, al) in [(3.0, 0.35), (5.0, 0.2)] { p.galley_with_override_text_color(at + Vec2::new(0.0, dy), g.clone(), st::alpha(egui::Color32::BLACK, al)); }
        p.galley(at, g, st::TEXT);
    }

    // ---- the green card that comes back every two minutes: what the last item opened
    let in_here = |z: &String| here.as_ref().map(|h| super::gamemap::on_map(h, z)).unwrap_or(false);
    let (title, sub) = match v.unlocked.last() {
        Some(u) => (trf!("{} trouvé : {}", "{} found: {}", u.item, plural(u.zones.len(), tr!("check débloqué", "check unlocked"), tr!("checks débloqués", "checks unlocked"))),
                    if global { tr!("Dans tout Hyrule", "Across Hyrule").into() } else { trf!("Dont {} dans cette zone", "{} of them in this zone", u.zones.iter().filter(|z| in_here(z)).count()) }),
        None => {
            let open = v.rows.iter().filter(|r| r.state == "available").count();
            let local = v.rows.iter().filter(|r| r.state == "available" && in_here(&r.zone)).count();
            (plural(open, tr!("check accessible", "check available"), tr!("checks accessibles", "checks available")), if global { tr!("Dans tout Hyrule", "Across Hyrule").into() } else { trf!("Dont {local} dans cette zone", "{local} of them in this zone") })
        }
    };
    let last = v.unlocked.last().map(|u| (v.unlocked.len(), u.item.clone()));
    let (op, dy) = app.tracker_page.card.at(ui.input(|i| i.time), last);
    if op > 0.01 {
        egui::Area::new(egui::Id::new("tracker-loop")).order(egui::Order::Middle).fixed_pos(win.min + Vec2::new(56.0, 160.0 + dy)).show(ui.ctx(), |ui| {
            ui.set_opacity(op);
            egui::Frame::new().fill(st::alpha(st::SURFACE, 0.92)).stroke(egui::Stroke::new(1.0, st::alpha(st::GREEN, 0.5))).corner_radius(16)
                .inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 14.0, st::alpha(st::GREEN, 0.18));
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "+", st::extra(15.0), st::GREEN);
                    let (a, b) = (ui.painter().layout_no_wrap(title.clone(), st::extra(14.0), st::TEXT), ui.painter().layout_no_wrap(sub.clone(), st::text(12.0), st::MUTED));
                    let (r, _) = ui.allocate_exact_size(Vec2::new(a.size().x.max(b.size().x), 35.0), egui::Sense::hover());
                    ui.painter().galley(egui::pos2(r.left(), r.top() + 9.5 - a.size().y / 2.0), a, st::TEXT);
                    ui.painter().galley(egui::pos2(r.left(), r.bottom() - 8.0 - b.size().y / 2.0), b, st::MUTED);
                });
            });
        });
    }
    st::animate(ui.ctx(), 40);

    // ---- bottom left: which map, then the pills
    let mut views = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(egui::pos2(win.left() + 56.0, win.bottom() - 116.0), Vec2::new(win.width() - 470.0, 36.0))));
    views.set_clip_rect(win);
    views.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let live = !global && app.tracker_page.zone_pick.is_none();
        if st::view_pill(ui, tr!("Suivre Link", "Follow Link"), live).clicked() { app.tracker_page.follow(); }
        if st::view_pill(ui, tr!("Tout Hyrule", "All of Hyrule"), global).clicked() { app.tracker_page.global = true; app.tracker_page.look_at = None; }
        let n = super::hints::count(&hinted, &v);
        if n > 0 { st::bar_pill(ui, &format!("✦ {}", plural(n, tr!("indice", "hint"), tr!("indices", "hints"))), super::hints::COLOR, None, false)
            .on_hover_text(tr!("Ces checks brillent sur la carte : un indice Archipelago dit ce qu'ils contiennent", "These checks shine on the map: an Archipelago hint says what they hold")); }
    });
    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(egui::pos2(win.left() + 56.0, win.bottom() - 72.0), Vec2::new(win.width() - 470.0, 36.0))));
    bar.set_clip_rect(win);
    let mut spoiler = false;
    bar.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        // The legend leaves its place to the buttons in a small window.
        if ui.available_width() > 700.0 {
            st::bar_pill(ui, tr!("Accessible", "Available"), st::TEXT, Some(st::GREEN), false);
            st::bar_pill(ui, tr!("☾ Nuit seulement", "☾ Night only"), st::NIGHT, None, false);
        }
        st::bar_pill(ui, &format!("{done} / {total}"), st::MUTED, None, false);
        if let Some(a) = v.age { st::bar_pill(ui, if a == "child" { tr!("Link : enfant", "Link: child") } else { tr!("Link : adulte", "Link: adult") }, st::TEXT, None, false); }
        let sound = app.ext.sound.unwrap_or_else(|| app.pref("pref_sound", true));
        if st::bar_pill(ui, if sound { tr!("♪ Son activé", "♪ Sound on") } else { tr!("♪ Son coupé", "♪ Sound off") }, if sound { st::TEXT } else { st::MUTED }, None, true).clicked() {
            app.ext.sound = Some(!sound);
        }
        if st::bar_pill(ui, if app.ext.map_window { tr!("Rattacher la carte", "Attach the map") } else { tr!("Détacher la carte", "Detach the map") }, st::TEXT, None, true).clicked() { app.ext.map_window = !app.ext.map_window; }
        if app.ext.artifact.as_ref().map(|d| d.join("spoiler.txt").is_file()).unwrap_or(false) && st::bar_pill(ui, "Spoiler…", st::MUTED, None, true).clicked() { spoiler = true; }
    });
    if spoiler {
        if let Some(path) = app.ext.artifact.as_ref().map(|d| d.join("spoiler.txt")) {
            app.dialog = Some(super::app::Dialog::Confirm { title: tr!("Ouvrir le spoiler ?", "Open the spoiler?").into(),
                text: tr!("Le spoiler dit ce que contient chaque endroit de la seed. Il gâche la surprise : à n'ouvrir que si tu es bloqué.", "The spoiler says what every place in the seed holds. It ruins the surprise: only open it if you are stuck.").into(),
                ok: tr!("Ouvrir le spoiler", "Open the spoiler").into(), on_ok: Some(Box::new(move |app: &mut App| app.open_path(&path))) });
        }
    }

    // ---- right panel
    let right = egui::Rect::from_min_max(egui::pos2(win.right() - 406.0, win.top() + 100.0), egui::pos2(win.right() - 36.0, win.bottom() - 36.0));
    let mut right_ui = ui.new_child(egui::UiBuilder::new().max_rect(right));
    right_ui.set_clip_rect(win);
    right_ui.painter().rect(right, 26.0, st::alpha(st::SURFACE, 0.92), egui::Stroke::new(1.0, st::LINE), egui::StrokeKind::Inside);
    let mut inner = right_ui.new_child(egui::UiBuilder::new().max_rect(right.shrink(20.0)));
    let ui = &mut inner;
    ui.spacing_mut().item_spacing.y = 8.0;
    let in_zone: Vec<&CheckRow> = v.rows.iter().filter(|r| here.as_ref().map(|z| super::gamemap::on_map(z, &r.zone)).unwrap_or(true)).collect();
    let hidden_here = v.hidden.iter().filter(|r| here.as_ref().map(|z| super::gamemap::on_map(z, &r.zone)).unwrap_or(true)).count();
    let mut switch: Option<bool> = None;
    {
        let (head, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 31.0), egui::Sense::hover());
        let d = in_zone.iter().filter(|r| r.state == "done").count();
        let p = ui.painter().clone();
        let base = head.top() + 15.0;
        let label = p.text(egui::pos2(head.left() + 4.0, base + 3.5), egui::Align2::LEFT_CENTER, if here.is_some() { tr!("Dans cette zone", "In this zone") } else { tr!("Dans tout Hyrule", "Across Hyrule") }, st::text(14.0), st::MUTED);
        let all = p.text(egui::pos2(head.right() - 4.0, base), egui::Align2::RIGHT_CENTER, format!(" / {}", in_zone.len()), st::title(24.0), st::TEXT);
        p.text(egui::pos2(all.left(), base), egui::Align2::RIGHT_CENTER, d.to_string(), st::title(24.0), st::GOLD);
        if app.tracker_page.zone_pick.is_some() || global {
            let r = egui::Rect::from_min_size(egui::pos2(label.right() + 10.0, label.center().y - 12.0), Vec2::new(88.0, 24.0));
            let resp = ui.interact(r, egui::Id::new("follow-link"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            p.rect(r, 12.0, st::alpha(st::GOLD, if resp.hovered() { 0.18 } else { 0.08 }), egui::Stroke::new(1.0, st::alpha(st::GOLD, 0.4)), egui::StrokeKind::Inside);
            p.text(r.center(), egui::Align2::CENTER_CENTER, tr!("Suivre Link", "Follow Link"), st::extra(11.0), st::GOLD);
            if resp.clicked() { app.tracker_page.follow(); }
        }
    }
    app.tracker_page.tab = st::segmented(ui, &["Checks", tr!("Inventaire", "Inventory"), tr!("Clés", "Keys")], app.tracker_page.tab, 28.0);
    match app.tracker_page.tab {
        0 => {
            let night: Vec<&&CheckRow> = in_zone.iter().filter(|r| r.night && r.state != "done").collect();
            if !night.is_empty() && here.is_some() {
                egui::Frame::new().fill(st::alpha(st::NIGHT, 0.1)).stroke(egui::Stroke::new(1.0, st::alpha(st::NIGHT, 0.35))).corner_radius(14)
                    .inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("☾").font(st::text(16.0)).color(st::NIGHT));
                        ui.add(egui::Label::new(RichText::new(trf!(("{} d'ici n'apparai{} que la nuit. Attends la nuit, ou joue le Chant du soleil.", plural(night.len(), "Skulltula", "Skulltulas"), if night.len() > 1 { "ssent" } else { "t" }),
                            ("{} here only at night. Wait for the night, or play the Sun's Song.", plural(night.len(), "Skulltula", "Skulltulas")))).font(st::text(12.0))).wrap());
                    });
                });
            }
            let target = target(app, &v).cloned();
            let near = if target.is_some() { None } else { model.as_ref().and_then(|m| super::gamemap::nearest(m).map(|(p, d)| (p.row.clone(), d))) };
            let next = target.as_ref().or(near.as_ref().map(|n| &n.0)).or_else(|| super::map::next_check(&v, v.zone.as_deref().or(here.as_deref())));
            if let Some(next) = next {
                let far = target.as_ref().and_then(|t| model.as_ref().and_then(|m| super::gamemap::distance_to(m, &t.id))).or(near.as_ref().map(|n| n.1));
                let place = if let Some(d) = far { trf!("à {} m", "{} m away", d.round()) } else if !global && in_here(&next.zone) { tr!("dans cette zone", "in this zone").to_string() } else { trf!("à {}", "in {}", next.zone_fr) };
                let needs = if target.is_some() { app.tracker.as_ref().and_then(|t| t.needs(&v, next)).filter(|n| !n.is_empty()) } else { None };
                let needs = needs.map(|n| ui.painter().layout(trf!("Il te faut : {}", "You need: {}", n.join(" + ")), st::text(12.0), st::GOLD, ui.available_width() - 88.0));
                let h_needs = needs.as_ref().map(|g| g.size().y + 5.0).unwrap_or(0.0);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0 + h_needs), egui::Sense::click());
                let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.15);
                ui.painter().rect(rect, 14.0, st::alpha(st::GOLD, 0.1 + 0.06 * h), egui::Stroke::new(1.0, st::alpha(st::GOLD, 0.4)), egui::StrokeKind::Inside);
                let c = egui::pos2(rect.left() + 25.0, rect.top() + 24.0);
                ui.painter().circle_filled(c, 13.0, st::GOLD);
                ui.painter().text(c, egui::Align2::CENTER_CENTER, "➜", st::extra(13.0), st::GOLD_INK);
                let one = |s: String, f: egui::FontId, col: egui::Color32| {
                    let mut job = egui::text::LayoutJob::simple_singleline(s, f, col);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - if target.is_some() { 84.0 } else { 58.0 });
                    ui.painter().layout_job(job)
                };
                ui.painter().galley(egui::pos2(rect.left() + 48.0, rect.top() + 9.0), one(format!("{} · {place}", if target.is_some() { tr!("Ton objectif", "Your goal") } else { tr!("Prochain check conseillé", "Suggested next check") }), st::extra(11.0), st::GOLD), st::GOLD);
                ui.painter().galley(egui::pos2(rect.left() + 48.0, rect.top() + 25.0), one(next.name.clone(), st::extra(13.0), st::TEXT), st::TEXT);
                if let Some(g) = needs { ui.painter().galley(egui::pos2(rect.left() + 48.0, rect.top() + 45.0), g, st::GOLD); }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { show = Some(next.clone()); }
                if target.is_some() {
                    let x = egui::Rect::from_center_size(egui::pos2(rect.right() - 18.0, rect.top() + 24.0), Vec2::splat(26.0));
                    let resp = ui.interact(x, egui::Id::new("target-off"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter().text(x.center(), egui::Align2::CENTER_CENTER, "✕", st::extra(12.0), if resp.hovered() { st::TEXT } else { st::MUTED });
                    if resp.on_hover_text(tr!("Revenir au check conseillé", "Back to the suggested check")).clicked() { app.tracker_page.target = None; }
                }
            }
            st::field_sized(ui, &mut app.tracker_page.query, tr!("Chercher un check…", "Search a check…"), Vec2::new(ui.available_width(), 30.0), 15.0, 12.0, false);
            let filters: [(&str, fn(&CheckRow) -> bool); 4] = [
                (tr!("Tous", "All"), |_| true), (tr!("Accessibles", "Available"), |r| r.state == "available" || r.state == "partial"),
                (tr!("Bloqués", "Blocked"), |r| r.state == "blocked" || r.state == "unknown"), (tr!("Faits", "Done"), |r| r.state == "done")];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let w = (ui.available_width() - 18.0) / 4.0;
                for (i, (name, f)) in filters.iter().enumerate() {
                    let n = in_zone.iter().filter(|r| f(r)).count();
                    let on = app.tracker_page.filter == i;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), egui::Sense::click());
                    ui.painter().rect(rect, 14.0, if on { st::alpha(st::GOLD, 0.14) } else { egui::Color32::TRANSPARENT },
                        egui::Stroke::new(1.0, if on { st::alpha(st::GOLD, 0.45) } else { st::LINE }), egui::StrokeKind::Inside);
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, format!("{name} {n}"), st::extra(11.0), if on { st::GOLD } else { st::MUTED });
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { app.tracker_page.filter = i; }
                }
            });
            // With a seed: the places left as in the standard game, shown on demand.
            if v.plain > 0 {
                let all = v.hidden.is_empty();
                let n = if all { in_zone.iter().filter(|r| !r.mixed).count() } else { hidden_here };
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), egui::Sense::click());
                let label = if all { tr!("Tous les lieux sont affichés", "All places are shown").to_string() } else if n == 0 { tr!("Checks mélangés seulement", "Shuffled checks only").into() } else { trf!("Checks mélangés seulement · {}", "Shuffled checks only · {}", plural(n, tr!("autre ici", "other here"), tr!("autres ici", "others here"))) };
                ui.painter().text(rect.left_center() + Vec2::new(4.0, 0.0), egui::Align2::LEFT_CENTER, label, st::text(12.0), st::MUTED);
                ui.painter().text(rect.right_center() - Vec2::new(4.0, 0.0), egui::Align2::RIGHT_CENTER, if all { tr!("Masquer les autres", "Hide the others") } else { tr!("Tout afficher", "Show all") }, st::extra(12.0), if resp.hovered() { st::GOLD } else { st::TEXT });
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr!("Les autres lieux gardent leur objet du jeu normal", "The other places keep the item of the normal game")).clicked() { switch = Some(!all); }
            }
            let q = crate::paths::casefold(app.tracker_page.query.trim());
            let f = filters[app.tracker_page.filter].1;
            let mut shown: Vec<&&CheckRow> = in_zone.iter().filter(|r| f(r) && (q.is_empty() || crate::paths::casefold(&r.name).contains(&q) || crate::paths::casefold(&r.zone_fr).contains(&q))).collect();
            let order = |s: &str| match s { "available" => 0, "partial" => 1, "unknown" => 2, "blocked" => 3, _ => 4 };
            shown.sort_by_key(|r| order(r.state));
            let blockers: Vec<&(String, usize, Vec<String>)> = {
                let mut b: Vec<&(String, usize, Vec<String>)> = v.blockers.iter().collect();
                if let Some(h) = &here { b.sort_by_key(|x| !x.2.contains(h)); }
                b.into_iter().take(3).collect()
            };
            // In a low window the list keeps the room.
            let mut blockers = blockers;
            let room = ui.available_height() - 50.0 - 190.0;
            blockers.truncate((room / 27.0).max(0.0) as usize);
            let box_h = if blockers.is_empty() { 0.0 } else { 50.0 + 27.0 * blockers.len() as f32 };
            let list_h = (ui.available_height() - box_h).max(80.0);
            egui::ScrollArea::vertical().id_salt("checks").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if shown.is_empty() { st::small(ui, if in_zone.is_empty() && hidden_here > 0 { tr!("Aucun check mélangé ici.", "No shuffled check here.") } else { tr!("Aucun check ici avec ce filtre.", "No check here with this filter.") }); }
                for r in shown {
                    let row_id = egui::Id::new(("check-row", &r.id));
                    let row_h: f32 = ui.ctx().data(|d| d.get_temp(row_id)).unwrap_or(37.0);
                    // Rows out of sight only keep their place: the whole game is over a thousand checks.
                    let seen = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), row_h + 14.0));
                    if !ui.is_rect_visible(seen) && ui.ctx().data(|d| d.get_temp::<f32>(row_id)).is_some() { ui.allocate_space(seen.size()); continue; }
                    let chosen = app.tracker_page.target.as_deref() == Some(r.id.as_str());
                    let row = egui::Frame::new().fill(if chosen { st::alpha(st::GOLD, 0.12) } else { st::alpha(st::LINE, 0.45) }).corner_radius(14).inner_margin(egui::Margin::symmetric(14, 7)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().interact_size.y = 0.0;
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let (slot, _) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), egui::Sense::hover());
                            let dot = egui::Rect::from_center_size(egui::pos2(slot.center().x, ui.min_rect().top() + row_h / 2.0), Vec2::splat(22.0));
                            let resp = ui.interact(dot, row_id.with("dot"), egui::Sense::click());
                            st::state_dot(ui.painter(), dot.center(), r.state, r.manual);
                            let tip = if r.manual { tr!("Décocher", "Untick") } else if r.state == "done" { tr!("Fait (lu dans le jeu)", "Done (read in the game)") } else { tr!("Cocher à la main", "Tick by hand") };
                            if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                if r.manual { untick = Some(r.id.clone()); } else if r.state != "done" { tick = Some((**r).clone()); }
                            }
                            let badge = ap && r.state == "done";
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width() - if badge { 24.0 } else { 0.0 });
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let color = if r.state == "done" { st::DONE } else { st::TEXT };
                                let g = ui.painter().layout(r.name.clone(), st::semi(14.0), egui::Color32::PLACEHOLDER, ui.available_width());
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), g.size().y), egui::Sense::click());
                                ui.painter().galley(rect.min, g, if resp.hovered() || chosen { st::GOLD } else { color });
                                let tip = if r.state == "done" { tr!("Voir sur la carte", "See on the map") } else { tr!("En faire le prochain objectif et le voir sur la carte", "Make it the next goal and see it on the map") };
                                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() { aim = Some((**r).clone()); }
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let (txt, c) = if r.manual { (tr!("Coché à la main", "Ticked by hand").to_string(), st::MUTED) }
                                        else if r.state == "done" { (tr!("Fait", "Done").to_string(), st::MUTED) }
                                        else if let Some(n) = &r.need { (trf!("Il te faut : {n}", "You need: {n}"), st::GOLD) }
                                        // Several items missing: worked out for the rows on screen only.
                                        else if let Some(n) = if r.state == "blocked" { app.tracker.as_ref().and_then(|t| t.needs(&v, r)) } else { None } {
                                            if n.is_empty() { (tr!("Pas encore accessible · condition non connue", "Not available yet · unknown condition").to_string(), st::MUTED) } else { (trf!("Il te faut : {}", "You need: {}", n.join(" + ")), st::GOLD) }
                                        }
                                        else { (match r.state { "available" => tr!("Accessible", "Available"), "partial" => tr!("En partie accessible", "Partly available"), "blocked" => tr!("Pas encore accessible", "Not available yet"), _ => tr!("Accès inconnu", "Access unknown") }.to_string(),
                                            match r.state { "available" | "partial" => st::GREEN, _ => st::MUTED }) };
                                    ui.label(RichText::new(txt).font(if c == st::GREEN { st::semi(12.0) } else { st::text(12.0) }).color(c));
                                    if r.night { st::tag(ui, tr!("☾ Nuit", "☾ Night"), st::NIGHT); }
                                    if let Some(a) = r.age { st::tag(ui, a, st::MUTED); }
                                    if r.minigame { st::tag(ui, tr!("Mini-jeu", "Minigame"), st::GOLD); }
                                });
                                if let Some(h) = super::hints::text(&hinted, r) { ui.label(RichText::new(h).font(st::semi(12.0)).color(super::hints::COLOR)); }
                                if here.is_none() { ui.label(RichText::new(&r.zone_fr).font(st::text(11.0)).color(st::MUTED)); }
                                if r.state != "done" && v.places.as_ref().map(|p| !p.contains_key(&r.id)).unwrap_or(false) && !model.as_ref().map(|m| m.points.iter().any(|p| p.row.id == r.id)).unwrap_or(false) {
                                    ui.label(RichText::new(tr!("Pas de point précis sur la carte", "No exact point on the map")).font(st::text(11.0)).color(st::MUTED));
                                }
                                if r.night && r.state != "done" { ui.label(RichText::new(tr!("Visible seulement la nuit", "Only visible at night")).font(st::text(11.0)).color(st::NIGHT)); }
                            });
                            if badge { ui.label(RichText::new("AP").font(st::extra(11.0)).color(st::GOLD)).on_hover_text(tr!("Envoyé au serveur Archipelago", "Sent to the Archipelago server")); }
                        });
                    });
                    ui.ctx().data_mut(|d| d.insert_temp(row_id, row.response.rect.height() - 14.0));
                }
            });
            if !blockers.is_empty() {
                egui::Frame::new().fill(st::alpha(st::GOLD, 0.08)).stroke(egui::Stroke::new(1.0, st::alpha(st::GOLD, 0.3))).corner_radius(18)
                    .inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), egui::Sense::hover());
                    ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, tr!("Ce qui te bloque", "What blocks you"), st::extra(13.0), st::GOLD);
                    for (item, n, _) in blockers {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 19.0), egui::Sense::hover());
                        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, item, st::extra(14.0), st::TEXT);
                        ui.painter().text(r.right_center(), egui::Align2::RIGHT_CENTER, n.to_string(), st::extra(14.0), st::GOLD);
                        ui.painter().text(r.right_center() - Vec2::new(40.0, 0.0), egui::Align2::RIGHT_CENTER, tr!("débloque", "unlocks"), st::text(12.0), st::MUTED);
                    }
                });
            }
        }
        1 if v.card.is_some() => {
            st::small(ui, tr!("Lu dans ta sauvegarde, rien à cocher", "Read from your save, nothing to tick"));
            egui::ScrollArea::vertical().id_salt("inv").auto_shrink([false, false]).show(ui, |ui| {
                let cell = ((ui.available_width() - 32.0) / 9.0).floor();
                super::savecard::grid(ui, v.card.as_ref(), cell);
                ui.add_space(10.0);
                super::savecard::quest(ui, v.card.as_ref(), ui.available_width());
                if let Some(c) = &v.card {
                    ui.add_space(6.0);
                    super::savecard::counters(ui, c);
                }
            });
        }
        1 => {
            st::small(ui, tr!("Lu dans ta sauvegarde, rien à cocher", "Read from your save, nothing to tick"));
            egui::ScrollArea::vertical().id_salt("inv").auto_shrink([false, false]).show(ui, |ui| {
                let w = (ui.available_width() - 18.0) / 4.0;
                for chunk in v.inventory.chunks(4) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (name, has) in chunk {
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 58.0), egui::Sense::hover());
                            let a = if *has { 1.0 } else { 0.4 };
                            let (bg, bd) = if *has { (st::alpha(st::LINE, 0.9), st::alpha(st::GREEN, 0.35)) } else { (st::alpha(st::BG, 0.5), st::LINE) };
                            ui.painter().rect(rect, 12.0, bg, egui::Stroke::new(1.0, bd), egui::StrokeKind::Inside);
                            let icon = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 17.0), Vec2::splat(18.0));
                            ui.painter().rect_filled(icon, 9.0, st::alpha(if *has { st::GOLD } else { st::LOCKED }, a));
                            let g = ui.painter().layout(name.clone(), st::extra(9.5), st::alpha(st::TEXT, a), w - 6.0);
                            ui.painter().galley(egui::pos2(rect.center().x - g.size().x / 2.0, rect.top() + 30.0), g, st::TEXT);
                            resp.on_hover_text(name.as_str());
                        }
                    });
                    ui.add_space(6.0);
                }
            });
        }
        _ => {
            st::small(ui, tr!("Petites clés en main, total trouvé, clé du boss", "Small keys in hand, total found, boss key"));
            egui::ScrollArea::vertical().id_salt("keys").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for (d, k, b) in &v.keys {
                    egui::Frame::new().fill(st::alpha(st::LINE, 0.45)).corner_radius(12).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(d).font(st::semi(13.0)));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_sized([62.0, 16.0], egui::Label::new(RichText::new(b).font(st::extra(12.0)).color(if b == tr!("Clé du boss", "Boss Key") { st::GREEN } else { st::DONE })));
                                ui.label(RichText::new(k).font(st::text(12.0)).color(st::MUTED));
                            });
                        });
                    });
                }
            });
        }
    }
    if let (Some(t), Some(id)) = (&app.tracker, untick) { t.tick(&id, false); }
    if let Some(r) = tick { ask_tick(app, &r); }
    if let Some(r) = aim { aim_at(app, &v, &r); }
    if let Some(r) = show { show_check(app, &v, &r); }
    if let Some(all) = switch { set_show_all(app, all); }
}

/// Developer aid for screenshots (OOT_TOOLBOX_FAKECARD=1): a sample save card.
pub fn fake_card() -> Option<crate::tracker::auto_tracker::SaveCard> {
    std::env::var("OOT_TOOLBOX_FAKECARD").ok()?;
    let mut counts = HashMap::new();
    for (k, v) in [("Kokiri Sword", 1), ("Deku Shield", 1), ("Hylian Shield", 1), ("Progressive Strength Upgrade", 2), ("Slingshot", 2), ("Bow", 1), ("Bomb Bag", 1),
        ("Progressive Hookshot", 2), ("Boomerang", 1), ("Ocarina", 2), ("Bottle", 2), ("Magic Meter", 1), ("Dins Fire", 1), ("Kokiri Emerald", 1), ("Goron Ruby", 1),
        ("Forest Medallion", 1), ("Zeldas Lullaby", 1), ("Sarias Song", 1), ("Song of Time", 1), ("Minuet of Forest", 1), ("Eponas Song", 1)] { counts.insert(k.to_string(), v); }
    Some(crate::tracker::auto_tracker::SaveCard { counts, hearts: 7, skulltulas: 14, rupees: Some(87), slot: "1".into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, mixed: bool, state: &'static str) -> CheckRow {
        CheckRow { id: id.into(), name: id.into(), en: id.into(), zone: "Z".into(), zone_fr: "Z".into(), age: None, state, manual: false, night: false, minigame: false, mixed, need: None }
    }

    fn view(rows: Vec<CheckRow>) -> View {
        let mixed: HashSet<String> = rows.iter().filter(|r| r.mixed).map(|r| r.id.clone()).collect();
        View { plain: plain_count(&mixed, rows.len()), completed: rows.iter().filter(|r| r.state == "done").map(|r| r.id.clone()).collect(), rows, ..Default::default() }
    }

    #[test]
    fn the_green_card_comes_back_every_two_minutes() {
        let mut card = st::LoopCard::default();
        let (bow, hook) = (Some((1, "Arc".to_string())), Some((2, "Grappin".to_string())));
        let mut shown = |now: f64, last: &Option<(usize, String)>| card.at(now, last.clone()).0 > 0.01;
        assert!(shown(50.0, &bow) | shown(51.0, &bow));
        for now in [59.0, 68.0, 100.0, 169.0] { assert!(!shown(now, &bow), "{now}"); }
        shown(170.5, &bow);
        assert!(shown(171.5, &bow) && !shown(200.0, &bow));
        // A new item does not wait for the two minutes, then starts them again.
        shown(210.0, &hook);
        assert!(shown(211.0, &hook) && !shown(291.0, &hook));
        shown(330.0, &hook);
        assert!(shown(331.0, &hook));
    }

    #[test]
    fn the_map_goes_back_to_link_when_he_moves_on() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let on = |f: &str| Some(("InsideTheDekuTree".to_string(), f.to_string()));
        let (deku, forest) = ("InsideTheDekuTree".to_string(), "KokiriForest".to_string());
        let mut page = PageState::default();
        page.open_zone("WaterTemple");
        page.link_is_at(at(0), Some(&deku), on("1F"));
        assert_eq!((page.zone_pick.clone(), page.link_floor("InsideTheDekuTree")), (None, Some("1F".into())));
        // A floor or a zone picked by hand stays while he does.
        page.floor = on("3F");
        page.link_is_at(at(1000), Some(&deku), on("1F"));
        assert!(page.floor.is_some());
        page.link_is_at(at(2000), Some(&deku), on("2F"));
        page.link_is_at(at(2300), Some(&deku), on("1F"));
        page.link_is_at(at(2600), Some(&deku), on("2F"));
        assert_eq!((page.floor.is_some(), page.link_floor("InsideTheDekuTree")), (true, Some("1F".into())));
        page.link_is_at(at(3200), Some(&deku), on("2F"));
        assert_eq!((page.floor.clone(), page.link_floor("InsideTheDekuTree")), (None, Some("2F".into())));
        // Out of the dungeon; the map of all Hyrule is left alone.
        page.global = true;
        page.link_is_at(at(4000), Some(&forest), None);
        assert!(page.global && page.link_floor("InsideTheDekuTree").is_none());
    }
    #[test]
    fn seed_lists_shuffled_checks_only() {
        let mut v = view(vec![row("a", true, "done"), row("b", false, "done"), row("c", true, "blocked"), row("d", false, "available")]);
        v.only_mixed();
        assert_eq!(v.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!((v.done(), v.hidden.len()), (1, 2));
        // The Archipelago client still gets every completed check.
        assert_eq!(v.completed.len(), 2);
    }

    #[test]
    fn stuck_when_every_shuffled_check_is_closed() {
        let closed = |rows: &[(&str, bool, &'static str)]| none_open(&rows.iter().map(|(i, m, s)| row(i, *m, s)).collect::<Vec<_>>()).len();
        assert_eq!(closed(&[("a", true, "done"), ("b", false, "available"), ("c", true, "blocked"), ("d", true, "unknown")]), 2);
        for open in ["available", "partial"] { assert_eq!(closed(&[("a", true, "blocked"), ("b", true, open)]), 0, "{open}"); }
        // Everything done, or a standard game.
        assert_eq!(closed(&[("a", true, "done")]), 0);
        assert_eq!(closed(&[("a", false, "blocked")]), 0);
    }

    #[test]
    fn places_the_remake_lacks_are_left_out() {
        let c = |id: &str, cat: &str, name: &str, mixed: bool| serde_json::json!({"id": id, "category": cat, "name": name, "randomized": mixed});
        assert!(is_ghost(&c("ap#x", "vanilla_chest", "x", false), true));
        assert!(!is_ghost(&c("ap#x", "vanilla_chest", "x", false), false));
        assert!(is_ghost(&c("ap#DMC Deku Scrub", "vanilla_scrub", "DMC Deku Scrub", false), true));
        assert!(is_ghost(&c("ap#GC Deku Scrub Grotto Left", "vanilla_scrub", "GC Deku Scrub Grotto Left", false), true));
        assert!(!is_ghost(&c("ap#LW Deku Scrub Grotto Rear", "vanilla_scrub", "LW Deku Scrub Grotto Rear", false), true));
        assert!(!is_ghost(&c("scrub#DMC Deku Scrub", "full_scrub", "DMC Deku Scrub", true), true));
        assert!(!is_ghost(&c("ap#GC Medigoron", "vanilla_npc", "GC Medigoron", false), true));
        assert!(!is_ghost(&c("A#1", "full_chests", "y", false), true));
    }

    #[test]
    fn standard_game_lists_everything() {
        let mut v = view(vec![row("a", false, "done"), row("b", false, "blocked")]);
        v.only_mixed();
        assert_eq!((v.rows.len(), v.hidden.len()), (2, 0));
    }

    #[test]
    fn blockers_count_shuffled_checks() {
        let zones = [("a", "Z1"), ("b", "Z2"), ("c", "Z2")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let unlocks = vec![("Bow".to_string(), vec!["b".to_string(), "c".into()]), ("Bomb Bag".to_string(), vec!["a".into()])];
        let all = blockers_of(&unlocks, &zones, |_| true);
        assert_eq!(all.iter().map(|b| b.1).collect::<Vec<_>>(), [2, 1]);
        let kept = blockers_of(&unlocks, &zones, |g| g == "a");
        assert_eq!(kept.len(), 1);
        assert_eq!((kept[0].1, kept[0].2.clone()), (1, vec!["Z1".to_string()]));
    }
}
