//! Tracker: a background thread follows the running game (memory, every second) and the
//! newest save, the page shows the checks in French. Never what a location holds.
use super::app::App;
use super::labels;
use super::style::{self as st, Btn};
use crate::tracker::auto_tracker::TrackerSession;
use crate::tracker::live_memory::{split_banc, LiveGameData};
use egui::{RichText, Vec2};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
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
}

/// The check positions and map pictures, made in the background from the game file.
#[derive(Default)]
pub struct MapShared {
    pub index: Option<Arc<Value>>,
    pub error: String,
    pub status: String,
    pub pictures: std::collections::HashMap<String, PathBuf>,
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
const GHOSTS: [&str; 6] = ["Gerudo Training Ground Freestanding Key", "Ice Cavern Freestanding PoH", "GV Crate Freestanding PoH",
    "DMC Volcano Freestanding PoH", "DMC Wall Freestanding PoH", "DMC Deku Scrub"];

/// `chests`: the seed lists the remake's chests, so the original ones are repeats.
fn is_ghost(check: &Value, chests: bool) -> bool {
    check["randomized"].as_bool() != Some(true) && check["id"].as_str().is_some_and(|i| i.starts_with("ap#"))
        && ((chests && check["category"] == "vanilla_chest") || check["name"].as_str().is_some_and(|n| GHOSTS.contains(&n)))
}

/// Places that are not shuffled, or 0 when nothing is (a standard game).
fn plain_count(mixed: &HashSet<String>, total: usize) -> usize { if mixed.is_empty() { 0 } else { total - mixed.len() } }

/// Missing items and what they open, most useful first, among the checks kept by `keep`.
fn blockers_of(unlocks: &[(String, Vec<String>)], zone_of: &std::collections::HashMap<String, String>, keep: impl Fn(&str) -> bool) -> Vec<(String, usize, Vec<String>)> {
    let mut out: Vec<(String, usize, Vec<String>)> = unlocks.iter().filter_map(|(item, gids)| {
        let kept: Vec<&String> = gids.iter().filter(|g| keep(g)).collect();
        if kept.is_empty() { return None; }
        let mut zones: Vec<String> = kept.iter().filter_map(|g| zone_of.get(*g).cloned()).collect();
        zones.sort(); zones.dedup();
        Some((labels::item(item), kept.len(), zones))
    }).collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.1));
    out.truncate(12);
    out
}

enum Cmd { Tick(String, bool), Stop }

pub struct Service { pub key: String, pub view: Arc<Mutex<View>>, tx: Sender<Cmd>, pub maps: Arc<Mutex<MapShared>>, map_tx: Sender<(String, Option<String>)>,
    pub live: Arc<Mutex<LivePos>>, live_stop: Arc<std::sync::atomic::AtomicBool>,
    /// Show the places the seed did not shuffle too.
    pub show_all: Arc<std::sync::atomic::AtomicBool> }

impl Drop for Service { fn drop(&mut self) { let _ = self.tx.send(Cmd::Stop); self.live_stop.store(true, std::sync::atomic::Ordering::Relaxed); } }

/// Where Link is, read from the running game about 120 times a second (its own thread, apart
/// from the save and logic work of the tracker).
#[derive(Clone, Default)]
pub struct LivePos { pub running: bool, pub banc: Option<String>, pub map_key: Option<String>, pub zone: Option<String>, pub age: Option<&'static str>, pub pos: Option<[f32; 3]>, pub heading: Option<f64> }

fn position_worker(live: Arc<Mutex<LivePos>>, stop: Arc<std::sync::atomic::AtomicBool>, ctx: egui::Context) {
    let mut locator = LiveGameData::new();
    let mut heading = crate::tracker::map_index::Heading::default();
    let mut last_check = Instant::now() - Duration::from_secs(10);
    let mut running = false;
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
                if changed { ctx.request_repaint(); }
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

/// The catalogue file, written from the tool's own copy when the player has none.
pub fn ensure_catalogue() {
    let p = catalogue_path();
    if p.is_file() { return; }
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
        let key = match &source { Source::Seed(p) | Source::Vanilla(p) => format!("{}|{slot}|{mods}", p.display()) };
        let view = Arc::new(Mutex::new(View { status: "Démarrage du tracker…".into(), ..Default::default() }));
        let (tx, rx) = channel();
        let v2 = view.clone();
        let c2 = ctx.clone();
        let maps = Arc::new(Mutex::new(MapShared { status: "Lecture des cartes du jeu…".into(), ..Default::default() }));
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
        std::thread::spawn(move || run(source, slot, mods, v2, rx, c2, l3, m3, a2));
        Service { key, view, tx, maps, map_tx, live, live_stop, show_all }
    }
    /// The decoded picture of a map, or None while it is being made (asked once).
    pub fn picture(&self, member: &str, back: Option<&str>) -> Option<PathBuf> {
        let k = picture_key(member, back);
        let mut m = self.maps.lock().ok()?;
        if let Some(p) = m.pictures.get(&k) { return Some(p.clone()); }
        if !m.failed.contains(&k) && m.asked.insert(k) { let _ = self.map_tx.send((member.to_string(), back.map(String::from))); }
        None
    }
    pub fn index(&self) -> Option<Arc<Value>> { self.maps.lock().ok().and_then(|m| m.index.clone()) }
    pub fn tick(&self, id: &str, value: bool) { let _ = self.tx.send(Cmd::Tick(id.to_string(), value)); }
    /// The tracker's view with Link's latest position (read far more often than the rest).
    pub fn snapshot(&self) -> View {
        let mut v = self.view.lock().map(|v| v.clone()).unwrap_or_default();
        if !self.show_all.load(std::sync::atomic::Ordering::Relaxed) { v.only_mixed(); }
        if let Ok(l) = self.live.lock() {
            if l.running {
                v.game_running = true;
                v.pos = l.pos; v.heading = l.heading;
                if l.banc.is_some() { v.banc = l.map_key.clone(); v.zone = l.zone.clone(); v.age = l.age; }
            }
        }
        // The lake and the ranch are part of the plain's map, with a picture of their own.
        if let (Some(b), Some(i)) = (&v.banc, self.index()) {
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
fn run(source: Source, slot: String, mods: String, view: Arc<Mutex<View>>, rx: Receiver<Cmd>, ctx: egui::Context, livepos: Arc<Mutex<LivePos>>, maps: Arc<Mutex<MapShared>>, show_all: Arc<std::sync::atomic::AtomicBool>) {
    let set_error = |e: String| { if let Ok(mut v) = view.lock() { v.error = e; v.ready = false; } ctx.request_repaint(); };
    let (dir, vanilla) = match &source {
        Source::Seed(d) => (d.clone(), None),
        Source::Vanilla(c) => match crate::pyjson::read(c) {
            Ok(v) => (crate::paths::state_dir(), Some(v)),
            Err(e) => return set_error(format!("Catalogue du 100 % illisible : {e}")),
        },
    };
    let live: Box<dyn crate::tracker::auto_tracker::LiveSource> = Box::new(LiveGameData::new());
    let mut session = match TrackerSession::new(&dir, &slot, "", Some(live), None, vanilla.as_ref()) {
        Ok(s) => s,
        Err(e) => return set_error(format!("Tracker indisponible : {e}")),
    };
    let chests = session.checks.iter().any(|c| c["category"] == "full_chests");
    let names: Vec<(String, String, String)> = session.checks.iter().filter(|c| !is_ghost(c, chests)).map(|c| (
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
    let zone_of: std::collections::HashMap<String, String> = names.iter().map(|(id, _, z)| (id.clone(), z.clone())).collect();
    let hash_of: std::collections::HashMap<String, String> = session.metadata.as_ref().and_then(|m| m["checks"].as_object()).into_iter().flatten()
        .filter_map(|(id, r)| Some((id.clone(), r["collection"]["hash"].as_str()?.to_string()))).collect();
    // Seeds made with the night Skulltulas out by day have none to wait for.
    let always_out = session.manifest["settings"]["skulltulas_always_present"].as_bool().unwrap_or(false);
    let mut places: Option<Arc<crate::tracker::places::Places>> = None;
    let mut night_hashes: Option<HashSet<String>> = None;
    loop {
        let mut stop = false;
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                Cmd::Stop => stop = true,
                Cmd::Tick(id, value) => { let _ = session.set_completed(&id, value); session_force(&mut session); }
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
        let auto: HashSet<String> = names.iter().filter(|(id, _, _)| session.check_state(id).source == "save").map(|(id, _, _)| id.clone()).collect();
        let unlocks = session.unlocks();
        let mut need: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
        for (item, gids) in &unlocks { for g in gids { need.entry(g.as_str()).or_insert(item.as_str()); } }
        let rows: Vec<CheckRow> = names.iter().map(|(id, name, zone)| {
            let s = session.check_state(id);
            let (fr, age) = labels::check(name);
            let state = if s.completed { "done" } else { match s.access.as_str() { "available" => "available", "blocked" => "blocked", "partial" => "partial", _ => "unknown" } };
            CheckRow { id: id.clone(), name: fr, en: name.clone(), zone: zone.clone(), zone_fr: labels::zone(zone), age, state, manual: s.source == "manual",
                night: night(id), minigame: is_minigame(name), mixed: mixed.contains(id),
                need: if state == "done" || state == "available" { None } else { need.get(id.as_str()).map(|i| labels::item(i)) } }
        }).collect();
        let blockers = blockers_of(&unlocks, &zone_of, |g| zone_of.contains_key(g));
        let blockers_mixed = blockers_of(&unlocks, &zone_of, |g| mixed.contains(g));
        let (counts, _, _) = session.inventory();
        // An item found that opened checks: remembered for the tracker's message.
        let owned: HashSet<String> = counts.iter().filter(|(_, n)| **n > 0).map(|(i, _)| i.clone()).collect();
        let open: HashSet<String> = rows.iter().filter(|r| r.state == "available" || r.state == "partial").map(|r| r.id.clone()).collect();
        if let Some((prev_owned, prev_open)) = &previous_open {
            let gained: Vec<&String> = owned.iter().filter(|i| !prev_owned.contains(*i)).collect();
            let opened: Vec<String> = open.iter().filter(|g| !prev_open.contains(*g) && told(g)).filter_map(|g| zone_of.get(g).cloned()).collect();
            if let (Some(item), false) = (gained.first(), opened.is_empty()) {
                unlocked.push(Unlocked { item: labels::item(item), zones: opened });
                if unlocked.len() > 5 { unlocked.remove(0); }
            }
        }
        previous_open = Some((owned, open));
        let inventory = inv_rules.iter().map(|i| (labels::item(i), counts.get(i).copied().unwrap_or(0) > 0)).collect();
        let keys = session.keys().into_iter().map(|(d, small, boss)| (
            labels::dungeon(&d),
            small.map(|(f, t)| format!("{f} / {t}")).unwrap_or_else(|| "—".into()),
            match boss { Some(true) => "Clé du boss".into(), Some(false) => "–".into(), None => "Pas de boss".into() })).collect();
        let newly: Vec<String> = match &previous_done {
            Some(prev) => rows.iter().filter(|r| auto.contains(&r.id) && !prev.contains(&r.id) && told(&r.id)).map(|r| r.name.clone()).collect(),
            None => vec![],
        };
        previous_done = Some(auto);
        if let Ok(mut v) = view.lock() {
            let mut newly_done = std::mem::take(&mut v.newly_done);
            newly_done.extend(newly);
            *v = View {
                ready: true, error: String::new(), status: french_status(&summary.status), live: summary.status.starts_with("Real time"),
                game_running: running, rows, zone, age, inventory, keys, updated: summary.updated_at.clone(), newly_done,
                completed: session.completed(), goal: session.goal_reached(), blockers, blockers_mixed, plain, hidden: vec![], unlocked: unlocked.clone(), prev_zone: prev_zone.clone(), banc, pos, heading, card: session.card.clone().or_else(fake_card), places: places.clone(),
            };
        }
        ctx.request_repaint();
        std::thread::sleep(Duration::from_millis(1000));
    }
}

fn is_minigame(name: &str) -> bool {
    ["Shooting Gallery", "Bombchu Bowling", "Archery", "Diving", "Fishing", "Treasure Chest Game", "Dampe Race", "Horseback", "Frogs", "Ocarina Memory", "Marathon"]
        .iter().any(|k| name.contains(k))
}

/// A manual tick changes the done set without a new save: drop the cached fingerprint.
fn session_force(_s: &mut TrackerSession) {}

fn french_status(s: &str) -> String {
    let mut out = s.to_string();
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
pub struct PageState { pub tab: usize, pub filter: usize, pub query: String, pub zone_pick: Option<String>, pub floor: Option<(String, String)> }

/// Keep the service in line with the active game; called every frame.
pub fn ensure_service(app: &mut App) {
    let Some(source) = source_of(app) else { app.tracker = None; return; };
    let slot = app.party_context.as_ref().map(|p| p.id()).unwrap_or_else(|| "standard".into());
    let mods = app.mods.trim().to_string();
    let key = match &source { Source::Seed(p) | Source::Vanilla(p) => format!("{}|{slot}|{mods}", p.display()) };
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
    let Some(t) = &app.tracker else { return };
    let news: Vec<String> = t.view.lock().map(|mut v| std::mem::take(&mut v.newly_done)).unwrap_or_default();
    if let Some(last) = news.last() {
        let text = if news.len() == 1 { format!("Check fait : {last}") } else { format!("{} checks faits, dont {last}", news.len()) };
        app.notify(text);
    }
}

/// Window rect from the page rect (pages sit 64/100/48/24 px inside the window).
fn window_of(page: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(page.min - Vec2::new(64.0, 100.0), page.max + Vec2::new(48.0, 24.0))
}

fn plural(n: usize, one: &str, many: &str) -> String { format!("{n} {}", if n > 1 { many } else { one }) }

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let Some(service) = &app.tracker else {
        st::head(ui, "Tracker", "Rien à suivre pour l'instant", "");
        st::panel().show(ui, |ui| {
            ui.set_width(ui.available_width().min(620.0));
            let msg = if app.party_context.as_ref().map(|p| p.is_standard()).unwrap_or(true) && !catalogue_path().is_file() {
                format!("Le catalogue du 100 % manque : place vanilla_catalogue.json dans {}.", crate::paths::state_dir().display())
            } else { "Choisis une partie dans Parties : le tracker la suit tout seul dès que le jeu tourne.".into() };
            st::body(ui, &msg);
        });
        return;
    };
    let v = service.snapshot();
    if !v.error.is_empty() {
        st::head(ui, "Tracker", "Le tracker n'a pas pu démarrer", "");
        st::panel().show(ui, |ui| st::body(ui, &v.error));
        return;
    }
    let win = window_of(ui.max_rect());
    let t = ui.input(|i| i.time) as f32;
    let mut ticks: Vec<(String, bool)> = vec![];
    let total = v.rows.len();
    let done = v.done();
    let model = super::map::game_model(app, Some(&v));
    let here = model.as_ref().map(|m| app.tracker_page.zone_pick.clone().unwrap_or_else(|| crate::tracker::map_index::split_banc(&m.key).0))
        .or_else(|| super::map::focus_zone(app, &v));
    let ap = app.ext.ap_client.is_some();
    if let Some(m) = &model { super::gamemap::floor_bar(app, ui, m, egui::pos2(win.right() - 426.0, win.top() + 104.0)); }
    if let Some(s) = app.tracker.as_ref().map(|s| s.maps.lock().map(|m| (m.status.clone(), m.error.clone())).unwrap_or_default()) {
        let msg = if !s.0.is_empty() { s.0 } else if !s.1.is_empty() { format!("Carte du jeu indisponible : {}", s.1) } else { String::new() };
        if !msg.is_empty() { ui.painter().text(egui::pos2(win.left() + 56.0, win.bottom() - 84.0), egui::Align2::LEFT_BOTTOM, msg, st::text(12.0), st::MUTED); }
    }

    // ---- top left: where Link comes from, where he is
    {
        let p = ui.painter().with_clip_rect(win);
        let from = if app.tracker_page.zone_pick.is_some() { "Zone choisie".to_string() }
            else if let Some(z) = v.prev_zone.as_ref().filter(|p| Some(*p) != here.as_ref()) { labels::zone(z) }
            else if let Some(r) = here.as_deref().and_then(super::map::region_name) { r.to_string() }
            else if v.game_running { "Jeu lancé".into() } else { "Jeu fermé".into() };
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
        let name = here.as_ref().map(|z| labels::zone(z)).unwrap_or_else(|| "Tout Hyrule".into());
        let size = (38.0f32).min(38.0 * (win.right() - 430.0 - r - 14.0) / p.layout_no_wrap(name.clone(), st::title(38.0), st::TEXT).size().x);
        let g = p.layout_no_wrap(name, st::title(size), st::TEXT);
        let at = egui::pos2(r + 14.0, y - g.size().y / 2.0);
        for (dy, al) in [(3.0, 0.35), (5.0, 0.2)] { p.galley_with_override_text_color(at + Vec2::new(0.0, dy), g.clone(), st::alpha(egui::Color32::BLACK, al)); }
        p.galley(at, g, st::TEXT);
    }

    // ---- the green card that comes back every 9 s: what the last item opened
    let in_here = |z: &String| here.as_ref().map(|h| super::gamemap::on_map(h, z)).unwrap_or(false);
    let (title, sub) = match v.unlocked.last() {
        Some(u) => (format!("{} trouvé : {} débloqué{}", u.item, plural(u.zones.len(), "check", "checks"), if u.zones.len() > 1 { "s" } else { "" }),
                    format!("Dont {} dans cette zone", u.zones.iter().filter(|z| in_here(z)).count())),
        None => {
            let open = v.rows.iter().filter(|r| r.state == "available").count();
            let local = v.rows.iter().filter(|r| r.state == "available" && in_here(&r.zone)).count();
            (format!("{} accessible{}", plural(open, "check", "checks"), if open > 1 { "s" } else { "" }), format!("Dont {local} dans cette zone"))
        }
    };
    let (op, dy) = st::loop_card(t);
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
    ui.ctx().request_repaint_after(Duration::from_millis(40));

    // ---- bottom left pills
    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(egui::pos2(win.left() + 56.0, win.bottom() - 72.0), Vec2::new(win.width() - 470.0, 36.0))));
    bar.set_clip_rect(win);
    let mut spoiler = false;
    bar.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        st::bar_pill(ui, "Accessible", st::TEXT, Some(st::GREEN), false);
        st::bar_pill(ui, "☾ Nuit seulement", st::NIGHT, None, false);
        st::bar_pill(ui, &format!("{done} / {total}"), st::MUTED, None, false);
        if let Some(a) = v.age { st::bar_pill(ui, if a == "child" { "Link : enfant" } else { "Link : adulte" }, st::TEXT, None, false); }
        let sound = app.ext.sound.unwrap_or_else(|| app.pref("pref_sound", true));
        if st::bar_pill(ui, if sound { "♪ Son activé" } else { "♪ Son coupé" }, if sound { st::TEXT } else { st::MUTED }, None, true).clicked() {
            app.ext.sound = Some(!sound);
        }
        if st::bar_pill(ui, if app.ext.map_window { "Rattacher la carte" } else { "Détacher la carte" }, st::TEXT, None, true).clicked() { app.ext.map_window = !app.ext.map_window; }
        if app.ext.artifact.as_ref().map(|d| d.join("spoiler.txt").is_file()).unwrap_or(false) && st::bar_pill(ui, "Spoiler…", st::MUTED, None, true).clicked() { spoiler = true; }
    });
    if spoiler {
        if let Some(path) = app.ext.artifact.as_ref().map(|d| d.join("spoiler.txt")) {
            app.dialog = Some(super::app::Dialog::Confirm { title: "Ouvrir le spoiler ?".into(),
                text: "Le spoiler dit ce que contient chaque endroit de la seed. Il gâche la surprise : à n'ouvrir que si tu es bloqué.".into(),
                ok: "Ouvrir le spoiler".into(), on_ok: Some(Box::new(move |app: &mut App| app.open_path(&path))) });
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
        let label = p.text(egui::pos2(head.left() + 4.0, base + 3.5), egui::Align2::LEFT_CENTER, if here.is_some() { "Dans cette zone" } else { "Partout" }, st::text(14.0), st::MUTED);
        let all = p.text(egui::pos2(head.right() - 4.0, base), egui::Align2::RIGHT_CENTER, format!(" / {}", in_zone.len()), st::title(24.0), st::TEXT);
        p.text(egui::pos2(all.left(), base), egui::Align2::RIGHT_CENTER, d.to_string(), st::title(24.0), st::GOLD);
        if app.tracker_page.zone_pick.is_some() {
            let r = egui::Rect::from_min_size(egui::pos2(label.right() + 10.0, label.center().y - 12.0), Vec2::new(88.0, 24.0));
            let resp = ui.interact(r, egui::Id::new("follow-link"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            p.rect(r, 12.0, st::alpha(st::GOLD, if resp.hovered() { 0.18 } else { 0.08 }), egui::Stroke::new(1.0, st::alpha(st::GOLD, 0.4)), egui::StrokeKind::Inside);
            p.text(r.center(), egui::Align2::CENTER_CENTER, "Suivre Link", st::extra(11.0), st::GOLD);
            if resp.clicked() { app.tracker_page.zone_pick = None; }
        }
    }
    app.tracker_page.tab = st::segmented(ui, &["Checks", "Inventaire", "Clés"], app.tracker_page.tab, 28.0);
    match app.tracker_page.tab {
        0 => {
            let night: Vec<&&CheckRow> = in_zone.iter().filter(|r| r.night && r.state != "done").collect();
            if !night.is_empty() && here.is_some() {
                egui::Frame::new().fill(st::alpha(st::NIGHT, 0.1)).stroke(egui::Stroke::new(1.0, st::alpha(st::NIGHT, 0.35))).corner_radius(14)
                    .inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("☾").font(st::text(16.0)).color(st::NIGHT));
                        ui.add(egui::Label::new(RichText::new(format!("{} d'ici n'apparai{} que la nuit. Attends la nuit, ou joue le Chant du soleil.",
                            plural(night.len(), "Skulltula", "Skulltulas"), if night.len() > 1 { "ssent" } else { "t" })).font(st::text(12.0))).wrap());
                    });
                });
            }
            let near = model.as_ref().and_then(|m| super::gamemap::nearest(m).map(|(p, d)| (p.row.clone(), d)));
            let next = near.as_ref().map(|n| &n.0).or_else(|| super::map::next_check(&v, v.zone.as_deref().or(here.as_deref())));
            if let Some(next) = next {
                let place = if let Some((_, d)) = &near { format!("à {} m", d.round()) } else if v.zone.as_deref() == Some(next.zone.as_str()) { "dans cette zone".to_string() } else { format!("à {}", next.zone_fr) };
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), egui::Sense::click());
                let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.15);
                ui.painter().rect(rect, 14.0, st::alpha(st::GOLD, 0.1 + 0.06 * h), egui::Stroke::new(1.0, st::alpha(st::GOLD, 0.4)), egui::StrokeKind::Inside);
                let c = egui::pos2(rect.left() + 25.0, rect.center().y);
                ui.painter().circle_filled(c, 13.0, st::GOLD);
                ui.painter().text(c, egui::Align2::CENTER_CENTER, "➜", st::extra(13.0), st::GOLD_INK);
                ui.painter().text(egui::pos2(rect.left() + 48.0, rect.top() + 9.0), egui::Align2::LEFT_TOP, format!("Prochain check conseillé · {place}"), st::extra(11.0), st::GOLD);
                let name: String = next.name.chars().take(40).collect();
                ui.painter().text(egui::pos2(rect.left() + 48.0, rect.top() + 25.0), egui::Align2::LEFT_TOP, name, st::extra(13.0), st::TEXT);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    app.tracker_page.zone_pick = Some(next.zone.clone());
                    app.tracker_page.filter = 1;
                    app.tracker_page.query.clear();
                }
            }
            st::field_sized(ui, &mut app.tracker_page.query, "Chercher un check…", Vec2::new(ui.available_width(), 30.0), 15.0, 12.0, false);
            let filters: [(&str, fn(&CheckRow) -> bool); 4] = [
                ("Tous", |_| true), ("Accessibles", |r| r.state == "available" || r.state == "partial"),
                ("Bloqués", |r| r.state == "blocked" || r.state == "unknown"), ("Faits", |r| r.state == "done")];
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
                let label = if all { "Tous les lieux sont affichés".to_string() } else if n == 0 { "Checks mélangés seulement".into() } else { format!("Checks mélangés seulement · {}", plural(n, "autre ici", "autres ici")) };
                ui.painter().text(rect.left_center() + Vec2::new(4.0, 0.0), egui::Align2::LEFT_CENTER, label, st::text(12.0), st::MUTED);
                ui.painter().text(rect.right_center() - Vec2::new(4.0, 0.0), egui::Align2::RIGHT_CENTER, if all { "Masquer les autres" } else { "Tout afficher" }, st::extra(12.0), if resp.hovered() { st::GOLD } else { st::TEXT });
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Les autres lieux gardent leur objet du jeu normal").clicked() { switch = Some(!all); }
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
            let box_h = if blockers.is_empty() { 0.0 } else { 50.0 + 27.0 * blockers.len() as f32 };
            let list_h = (ui.available_height() - box_h).max(80.0);
            egui::ScrollArea::vertical().id_salt("checks").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                if shown.is_empty() { st::small(ui, if in_zone.is_empty() && hidden_here > 0 { "Aucun check mélangé ici." } else { "Aucun check ici avec ce filtre." }); }
                for r in shown {
                    let row_id = egui::Id::new(("check-row", &r.id));
                    let row_h: f32 = ui.ctx().data(|d| d.get_temp(row_id)).unwrap_or(37.0);
                    let row = egui::Frame::new().fill(st::alpha(st::LINE, 0.45)).corner_radius(14).inner_margin(egui::Margin::symmetric(14, 7)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().interact_size.y = 0.0;
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let (slot, _) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), egui::Sense::hover());
                            let dot = egui::Rect::from_center_size(egui::pos2(slot.center().x, ui.min_rect().top() + row_h / 2.0), Vec2::splat(22.0));
                            let resp = ui.interact(dot, row_id.with("dot"), egui::Sense::click());
                            st::state_dot(ui.painter(), dot.center(), r.state, r.manual);
                            let tip = if r.manual { "Décocher" } else if r.state == "done" { "Fait (lu dans le jeu)" } else { "Cocher à la main" };
                            if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                if r.manual { ticks.push((r.id.clone(), false)); } else if r.state != "done" { ticks.push((r.id.clone(), true)); }
                            }
                            let badge = ap && r.state == "done";
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width() - if badge { 24.0 } else { 0.0 });
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.add(egui::Label::new(RichText::new(&r.name).font(st::semi(14.0)).color(if r.state == "done" { st::DONE } else { st::TEXT })).wrap());
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let (txt, c) = if r.manual { ("Coché à la main".to_string(), st::MUTED) }
                                        else if r.state == "done" { ("Fait".to_string(), st::MUTED) }
                                        else if let Some(n) = &r.need { (format!("Il te faut : {n}"), st::GOLD) }
                                        else if here.is_some() { (match r.state { "available" => "Accessible", "partial" => "En partie accessible", "blocked" => "Pas encore accessible", _ => "Accès inconnu" }.to_string(),
                                            match r.state { "available" | "partial" => st::GREEN, _ => st::MUTED }) }
                                        else { (r.zone_fr.clone(), match r.state { "available" | "partial" => st::GREEN, _ => st::MUTED }) };
                                    ui.label(RichText::new(txt).font(if c == st::GREEN { st::semi(12.0) } else { st::text(12.0) }).color(c));
                                    if r.night { st::tag(ui, "☾ Nuit", st::NIGHT); }
                                    if let Some(a) = r.age { st::tag(ui, a, st::MUTED); }
                                    if r.minigame { st::tag(ui, "Mini-jeu", st::GOLD); }
                                });
                                if r.state != "done" && v.places.as_ref().map(|p| !p.contains_key(&r.id)).unwrap_or(false) && !model.as_ref().map(|m| m.points.iter().any(|p| p.row.id == r.id)).unwrap_or(false) {
                                    ui.label(RichText::new("Pas de point précis sur la carte").font(st::text(11.0)).color(st::MUTED));
                                }
                                if r.night && r.state != "done" { ui.label(RichText::new("Visible seulement la nuit").font(st::text(11.0)).color(st::NIGHT)); }
                            });
                            if badge { ui.label(RichText::new("AP").font(st::extra(11.0)).color(st::GOLD)).on_hover_text("Envoyé au serveur Archipelago"); }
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
                    ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, "Ce qui te bloque", st::extra(13.0), st::GOLD);
                    for (item, n, _) in blockers {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 19.0), egui::Sense::hover());
                        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, item, st::extra(14.0), st::TEXT);
                        ui.painter().text(r.right_center(), egui::Align2::RIGHT_CENTER, n.to_string(), st::extra(14.0), st::GOLD);
                        ui.painter().text(r.right_center() - Vec2::new(40.0, 0.0), egui::Align2::RIGHT_CENTER, "débloque", st::text(12.0), st::MUTED);
                    }
                });
            }
        }
        1 if v.card.is_some() => {
            st::small(ui, "Lu dans ta sauvegarde, rien à cocher");
            egui::ScrollArea::vertical().id_salt("inv").auto_shrink([false, false]).show(ui, |ui| {
                let cell = ((ui.available_width() - 32.0) / 9.0).floor();
                super::savecard::grid(ui, v.card.as_ref(), cell);
                ui.add_space(10.0);
                super::savecard::quest(ui, v.card.as_ref(), ui.available_width());
                if let Some(c) = &v.card {
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("{} cœurs · {} Skulltulas d'or", c.hearts, c.skulltulas)).font(st::semi(13.0)).color(st::MUTED));
                }
            });
        }
        1 => {
            st::small(ui, "Lu dans ta sauvegarde, rien à cocher");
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
            st::small(ui, "Petites clés en main, total trouvé, clé du boss");
            egui::ScrollArea::vertical().id_salt("keys").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for (d, k, b) in &v.keys {
                    egui::Frame::new().fill(st::alpha(st::LINE, 0.45)).corner_radius(12).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(d).font(st::semi(13.0)));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_sized([62.0, 16.0], egui::Label::new(RichText::new(b).font(st::extra(12.0)).color(if b == "Clé du boss" { st::GREEN } else { st::DONE })));
                                ui.label(RichText::new(k).font(st::text(12.0)).color(st::MUTED));
                            });
                        });
                    });
                }
            });
        }
    }
    if let Some(t) = &app.tracker { for (id, val) in ticks { t.tick(&id, val); } }
    if let Some(all) = switch { set_show_all(app, all); }
}

/// Developer aid for screenshots (OOT_TOOLBOX_FAKECARD=1): a sample save card.
pub fn fake_card() -> Option<crate::tracker::auto_tracker::SaveCard> {
    std::env::var("OOT_TOOLBOX_FAKECARD").ok()?;
    let mut counts = std::collections::HashMap::new();
    for (k, v) in [("Kokiri Sword", 1), ("Deku Shield", 1), ("Hylian Shield", 1), ("Progressive Strength Upgrade", 2), ("Slingshot", 2), ("Bow", 1), ("Bomb Bag", 1),
        ("Progressive Hookshot", 2), ("Boomerang", 1), ("Ocarina", 2), ("Bottle", 2), ("Magic Meter", 1), ("Dins Fire", 1), ("Kokiri Emerald", 1), ("Goron Ruby", 1),
        ("Forest Medallion", 1), ("Zeldas Lullaby", 1), ("Sarias Song", 1), ("Song of Time", 1), ("Minuet of Forest", 1), ("Eponas Song", 1)] { counts.insert(k.to_string(), v); }
    Some(crate::tracker::auto_tracker::SaveCard { counts, hearts: 7, skulltulas: 14, slot: "1".into() })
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
    fn seed_lists_shuffled_checks_only() {
        let mut v = view(vec![row("a", true, "done"), row("b", false, "done"), row("c", true, "blocked"), row("d", false, "available")]);
        v.only_mixed();
        assert_eq!(v.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!((v.done(), v.hidden.len()), (1, 2));
        // The Archipelago client still gets every completed check.
        assert_eq!(v.completed.len(), 2);
    }

    #[test]
    fn places_the_remake_lacks_are_left_out() {
        let c = |id: &str, cat: &str, name: &str, mixed: bool| serde_json::json!({"id": id, "category": cat, "name": name, "randomized": mixed});
        assert!(is_ghost(&c("ap#x", "vanilla_chest", "x", false), true));
        assert!(!is_ghost(&c("ap#x", "vanilla_chest", "x", false), false));
        assert!(is_ghost(&c("ap#DMC Deku Scrub", "vanilla_scrub", "DMC Deku Scrub", false), true));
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
