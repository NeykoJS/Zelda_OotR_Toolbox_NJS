//! Simulated games, without the game: `--dev sim options|room <catalog.json>`. The catalogue is the
//! one shipped in an apworld: the real chests, characters and enemies of the remake.
//! `options`: a complete seed for every value of every option of the page, one change at a time.
//! `room`: an Archipelago game of several worlds, filled then played to the end through the real
//! client, a local server that drops connections, and a game that sometimes misses an item.
use crate::archipelago::{bridge, client::{ArchipelagoClient, GameMemory, LiveDelivery}};
use crate::game::{extra_sources::Entries, remake_world::Groups};
use crate::logic::{rando_options as ro, world::WORLD};
use crate::randomizer::full_randomizer::{plan_within, prepare, DetRandom, FillContext};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{atomic::{AtomicUsize, Ordering}, Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Scan { groups: Groups, enemies: Vec<Value>, extra: Entries, ids: BTreeMap<String, String>, items: Vec<String> }

pub fn load(path: &str) -> Result<Scan> {
    let c = crate::pyjson::read(std::path::Path::new(path))?;
    if c["world"].as_str() != Some(WORLD.fingerprint().as_str()) { bail!("the logic of this build is not the catalogue's"); }
    let obj = |k: &str| c[k].as_object().cloned().unwrap_or_default();
    let mut s = Scan { groups: obj("groups").into_iter().map(|(k, v)| (k, v.as_array().cloned().unwrap_or_default())).collect(),
        enemies: c["enemies"].as_array().cloned().unwrap_or_default(), extra: obj("extra").into_iter().collect(),
        ids: obj("locations").into_iter().map(|(k, v)| (k, v.as_str().unwrap_or("").to_string())).collect(),
        items: c["items"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect() };
    // A catalogue made before 0.20.0 lacks Malon's egg: add it as the scan of the game does.
    const EGG: &str = "npc#HC Malon Egg";
    if !s.extra.contains_key(EGG) {
        s.extra.insert(EGG.into(), json!({"id": EGG, "source": "npc", "form": "event", "folder": "Npc", "hash": "", "actor": "Item_WeirdEgg", "before": "Item_WeirdEgg",
            "vanilla": "Weird Egg", "variants": [{"resource": "Event/EventFlow/Goto_HyruleCastle.bfevfl.zs", "event": "Event35", "param": "ActorName", "before": "Item_WeirdEgg"}],
            "event": null, "dungeon": null, "kind": "exact", "ap": ["HC Malon Egg"], "guards": [], "reason": null, "actors": ["Item_WeirdEgg"]}));
        let made = crate::archipelago::apworld::build_catalog(&WORLD, &s.groups, &s.enemies, &s.extra, "simulated", &|_| {})?;
        s.ids = made["locations"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect();
        s.items = made["items"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        println!("Malon's egg added to an older catalogue");
    }
    let scan = bridge::scan_fingerprint(&s.groups, &s.enemies, &s.extra);
    println!("catalogue: {} locations, same logic, scan {}", s.ids.len(), if c["scan"] == json!(scan) { "identical" } else { "DIFFERENT" });
    Ok(s)
}

pub fn run(args: &[String]) -> Result<()> {
    let scan = load(&args[2])?;
    match args[1].as_str() {
        "options" => options(&scan, &args[3..]),
        // [players] [seed] [preset of the first two players]
        "room" => room(&scan, args.get(5).and_then(|n| n.parse().ok()).unwrap_or(3), args.get(3).and_then(|n| n.parse().ok()).unwrap_or(2), args.get(4).map(|s| s.as_str()).unwrap_or("a")),
        // <catalog> <folder>: the apworld and one YAML per Archipelago card, for a real Archipelago.
        "make" => make(&scan, std::path::Path::new(&args[3])),
        // <catalog> <patch>…: the patches of a real Archipelago, imported as the Toolbox does.
        "import" => { for p in &args[3..] { import(&scan, p)?; } Ok(()) }
        // <catalog> <address> <patch>…: these players, played to the end on a real server.
        "play" => play(&scan, &args[3], &args[4..]),
        o => bail!("unknown simulation {o}"),
    }
}

fn options(scan: &Scan, only: &[String]) -> Result<()> {
    let mut jobs: Vec<(String, Map<String, Value>, bool)> = vec![];
    // `sim options <catalogue> "ap;shopsanity=4;…" …`: only these.
    for spec in only.iter().filter(|s| *s != "presets") {
        let mut parts = spec.split(';');
        let (mut v, x) = crate::gui::newseed::preset_pick(if parts.next() == Some("ap") { 3 } else { 0 });
        for p in parts { let (k, t) = p.split_once('=').ok_or_else(|| anyhow!("name=value expected: {p}"))?; v.insert(k.into(), serde_json::from_str(t).unwrap_or_else(|_| json!(t))); }
        jobs.push((spec.clone(), v, x.open_forest));
    }
    if only.is_empty() || only == ["presets"] {
    for (i, n) in ["default", "hundred+", "everything", "archipelago", "archipelago+", "hundred"].iter().enumerate() {
        let (v, x) = crate::gui::newseed::preset_pick(i);
        for s in 0..3 { jobs.push((format!("{n}#{s}"), v.clone(), x.open_forest)); }
        // The same card in Archipelago: without the choices its generator does not know.
        if (2..=4).contains(&i) {
            let mut v = v.clone();
            for k in ro::LOCAL_ONLY { v.remove(k); }
            for s in 0..3 { jobs.push((format!("ap {n}#{s}"), v.clone(), x.open_forest)); }
        }
    }
    for i in if only.is_empty() { vec![0, 3] } else { vec![] } {
        let (base, x) = crate::gui::newseed::preset_pick(i);
        let tag = if i == 0 { "solo" } else { "ap" };
        jobs.push((format!("{tag}: forest switched"), base.clone(), !x.open_forest));
        for o in ro::options() {
            let values: Vec<Value> = if o.kind == "int" { o.supported_ints.iter().map(|n| json!(n)).collect() } else { o.allowed().into_iter().filter(|v| o.supported(v)).collect() };
            if o.kind == "items" || o.kind == "list" { continue; }
            for v in values {
                if ro::py_eq(&v, &base[&o.name]) { continue; }
                let mut m = base.clone();
                m.insert(o.name.clone(), v.clone());
                jobs.push((format!("{tag}: {} = {}", o.name, v), m, x.open_forest));
            }
        }
    }
    }
    let next = AtomicUsize::new(0);
    let out = Mutex::new(vec![]);
    std::thread::scope(|s| for _ in 0..4 { s.spawn(|| loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some((name, v, forest)) = jobs.get(i) else { break };
        let t = Instant::now();
        let r = ro::validate(v, true).and_then(|v| plan_within(15, &WORLD, &v, &scan.groups, &scan.enemies, name, *forest, Some(&scan.extra), &|_| {}));
        let warned = crate::gui::newseed::warnings(v);
        // OOT_SIM_DUMP: the whole plans, to compare two versions.
        if let (Ok(p), Ok(dir)) = (&r, std::env::var("OOT_SIM_DUMP")) { let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{i}.json")), crate::pyjson::dumps(p, Default::default())); }
        out.lock().unwrap().push((i, match r {
            Ok(p) => format!("ok\t{name}\t{}\tattempts {}\t{} checks\t{:.1}s", &format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(crate::pyjson::dumps(&p, Default::default()).as_bytes()))[..12], p["attempts"], p["placements"].as_array().map(|a| a.len()).unwrap_or(0), t.elapsed().as_secs_f32()),
            Err(e) => format!("FAIL\t{name}\t{e}\twarned: {warned:?}"),
        }));
    }); });
    let mut out = out.into_inner().unwrap();
    out.sort();
    for (_, l) in &out { println!("{l}"); }
    println!("{} seeds, {} failed", out.len(), out.iter().filter(|(_, l)| l.starts_with("FAIL")).count());
    Ok(())
}

// ------------------------------------------------------------------ an Archipelago room
type Counts = HashMap<String, i64>;
#[derive(Clone, Debug)]
struct Placed { item: String, owner: usize, advancement: bool }
/// One player: a remake (context, names, pool) or the last one, another game: 60 places, one more
/// row of ten per « Clef » found.
struct Player<'a> { name: String, c: Option<FillContext<'a>>, seed_key: String, options: Map<String, Value>, forest: bool, names: BTreeMap<String, String>, progression: HashSet<String> }
const OTHER_GAME: &str = "Other Game";

impl Player<'_> {
    /// Places in reach with these items, and victory.
    fn reach(&self, counts: &Counts) -> (HashSet<String>, bool) {
        match &self.c {
            Some(c) => {
                let (state, collected, _) = c.sweep(&HashMap::new(), Some(counts), false);
                (c.shuffled.iter().filter(|g| collected.contains(&format!("Remake|{g}"))).cloned().collect(), state.has("Triforce", 1))
            }
            None => { let k = *counts.get("Clef").unwrap_or(&0); (self.names.keys().filter(|g| g[1..].parse::<i64>().unwrap() / 10 <= k).cloned().collect(), k >= 5) }
        }
    }
    fn holds(&self, gid: &str, item: Option<&str>) -> bool {
        match &self.c { Some(c) => c.allowed(&item.map(String::from).unwrap_or_else(|| crate::catalog::ap_items::ap_item("?")), gid).unwrap_or(false), None => true }
    }
    fn in_logic(&self, gid: &str) -> bool { self.c.as_ref().map(|c| c.logic.virtual_.contains_key(&format!("Remake|{gid}"))).unwrap_or(true) }
}

type Placement = HashMap<(usize, String), Placed>;
/// Everything reachable by all the players together from `pool` items in hand.
fn sweep_all(players: &[Player], placed: &Placement, pool: &[Counts]) -> (Vec<HashSet<String>>, Vec<bool>, usize) {
    let mut counts = pool.to_vec();
    let mut done: HashSet<(usize, String)> = HashSet::new();
    let mut last: Vec<(HashSet<String>, bool)> = vec![Default::default(); players.len()];
    let mut dirty = vec![true; players.len()];
    let mut spheres = 0;
    loop {
        for (i, p) in players.iter().enumerate() { if dirty[i] { last[i] = p.reach(&counts[i]); dirty[i] = false; } }
        let mut moved = false;
        for (i, (locs, _)) in last.iter().enumerate() { for g in locs {
            let key = (i, g.clone());
            if done.contains(&key) { continue; }
            if let Some(p) = placed.get(&key) { if p.advancement { *counts[p.owner].entry(p.item.clone()).or_insert(0) += 1; dirty[p.owner] = true; moved = true; } done.insert(key); }
        } }
        if !moved { break; }
        spheres += 1;
    }
    let (a, b) = last.into_iter().unzip();
    (a, b, spheres)
}

/// Archipelago's order: items bound to their dungeon, then the important ones over every world, then the rest.
fn fill(players: &[Player], rng: &mut DetRandom) -> Result<Placement> {
    // Songs shuffled between song places stay in their world (vendored bridge.py).
    let songs = ["Zeldas Lullaby", "Eponas Song", "Sarias Song", "Suns Song", "Song of Time", "Song of Storms", "Minuet of Forest", "Bolero of Fire", "Serenade of Water", "Requiem of Spirit", "Nocturne of Shadow", "Prelude of Light"];
    let mut placed: Placement = HashMap::new();
    let mut bound: Vec<(usize, String)> = vec![];
    let mut main: Vec<(usize, String)> = vec![];
    let mut rest: Vec<(usize, String)> = vec![];
    for (i, p) in players.iter().enumerate() {
        match &p.c {
            Some(c) => for item in &c.pool {
                if c.restricted_dungeon.contains_key(item) || (p.options["shuffle_song_items"] == "shuffled" && songs.contains(&item.as_str())) { bound.push((i, item.clone())); }
                else if p.progression.contains(item) { main.push((i, item.clone())); } else { rest.push((i, item.clone())); }
            },
            None => { for _ in 0..5 { main.push((i, "Clef".into())); } for _ in 0..55 { rest.push((i, "Babiole".into())); } }
        }
    }
    let mut pool: Vec<Counts> = vec![HashMap::new(); players.len()];
    for (i, item) in bound.iter().chain(&main) { if players[*i].progression.contains(item) { *pool[*i].entry(item.clone()).or_insert(0) += 1; } }
    let bound = rng.shuffle(&bound);
    let main = rng.shuffle(&main);
    for (n, (i, item)) in bound.iter().chain(&main).enumerate() {
        let local = n < bound.len();
        let adv = players[*i].progression.contains(item);
        if adv { *pool[*i].get_mut(item).unwrap() -= 1; }
        let (reach, _, _) = if adv { sweep_all(players, &placed, &pool) } else { (players.iter().map(|p| p.names.keys().cloned().collect()).collect(), vec![], 0) };
        let mut free: Vec<(usize, String)> = vec![];
        for (w, p) in players.iter().enumerate() {
            if local && w != *i { continue; }
            for g in &reach[w] { if !placed.contains_key(&(w, g.clone())) && (!adv || p.in_logic(g)) && p.holds(g, if w == *i { Some(item) } else { None }) { free.push((w, g.clone())); } }
        }
        free.sort();
        if free.is_empty() { bail!("no place left for {item} of {}", players[*i].name); }
        let spot = rng.choice(&free).clone();
        placed.insert(spot, Placed { item: item.clone(), owner: *i, advancement: adv });
    }
    let mut free: Vec<(usize, String)> = players.iter().enumerate().flat_map(|(w, p)| p.names.keys().map(move |g| (w, g.clone()))).filter(|k| !placed.contains_key(k)).collect();
    free.sort();
    let mut free = rng.shuffle(&free);
    // As Archipelago's `remaining_fill`: an item without a place takes that of another one, which is
    // placed again (twice at most).
    let mut queue = rng.shuffle(&rest);
    let mut late: Vec<((usize, String), (usize, String))> = vec![];
    let mut swapped: HashMap<(usize, String), usize> = HashMap::new();
    let fits = |k: &(usize, String), it: &(usize, String)| players[k.0].holds(&k.1, if k.0 == it.0 { Some(&it.1) } else { None });
    let mut swaps = 0;
    while let Some(it) = queue.pop() {
        if let Some(at) = free.iter().position(|k| fits(k, &it)) { late.push((free.remove(at), it)); continue; }
        let at = late.iter().position(|(k, old)| swapped.get(old).copied().unwrap_or(0) <= 1 && fits(k, &it)).ok_or_else(|| anyhow!("no place left for {} of {} ({} more); empty: {:?}", it.1, players[it.0].name, queue.len(), free.iter().map(|(w, g)| format!("{} {}", players[*w].name, players[*w].names[g])).collect::<Vec<_>>()))?;
        let (spot, old) = late.remove(at);
        *swapped.entry(old.clone()).or_insert(0) += 1;
        swaps += 1;
        late.push((spot, it));
        queue.push(old);
    }
    if swaps > 0 { println!("{swaps} items moved to make room"); }
    for (spot, (i, item)) in late { placed.insert(spot, Placed { item, owner: i, advancement: false }); }
    if !free.is_empty() { bail!("{} empty places", free.len()); }
    Ok(placed)
}

/// Patch of one player, as the apworld writes it.
fn patch_of(players: &[Player], placed: &Placement, w: usize, scan: &Scan, spheres_of: &HashSet<String>) -> Value {
    let p = &players[w];
    let game = |i: usize| if players[i].c.is_some() { bridge::GAME } else { OTHER_GAME };
    let placements: Map<String, Value> = p.names.keys().map(|g| { let x = &placed[&(w, g.clone())];
        (g.clone(), json!({"item": x.item, "own": x.owner == w, "player": players[x.owner].name, "game": game(x.owner), "progression": x.advancement, "sphere": if spheres_of.contains(g) { json!(1) } else { Value::Null }})) }).collect();
    let mut remote: Vec<(String, Value)> = placed.iter().filter(|((i, _), x)| *i != w && x.owner == w)
        .map(|((i, g), x)| (format!("{i}{g}"), json!({"item": x.item, "location": players[*i].names[g], "player": players[*i].name}))).collect();
    remote.sort_by(|a, b| a.0.cmp(&b.0));
    let ids: Map<String, Value> = p.names.iter().map(|(g, n)| (g.clone(), json!(bridge::stable_id("location", n)))).collect();
    json!({"format": bridge::PATCH_FORMAT, "version": 1, "game": bridge::GAME, "game_build": "x", "world": WORLD.fingerprint(), "scan": bridge::scan_fingerprint(&scan.groups, &scan.enemies, &scan.extra),
        "seed_name": "sim", "slot_name": p.name, "player": w + 1, "seed_key": p.seed_key, "options": p.options, "open_forest": p.forest, "placements": placements,
        "remote": remote.into_iter().map(|r| r.1).collect::<Vec<_>>(), "precollected": [], "location_ids": ids})
}

#[derive(Default)]
struct Room { checked: Vec<HashSet<i64>>, items: Vec<Vec<Value>>, goals: HashSet<usize>, messages: usize, drops: usize, invalid: Vec<String> }
struct Server { room: Mutex<Room>, /// (slot, location id) -> (item id, owner)
    data: HashMap<(usize, i64), (i64, usize)>, names: Vec<String>, games: Vec<&'static str>, keys: Vec<String>, package: Value, drop_every: usize }

impl Server {
    fn check(&self, slot: usize, id: i64) {
        let mut r = self.room.lock().unwrap();
        let Some((item, owner)) = self.data.get(&(slot, id)) else { r.invalid.push(format!("unknown location {id} of {}", self.names[slot])); return };
        if r.checked[slot].insert(id) { r.items[*owner].push(json!({"item": item, "location": id, "player": slot + 1, "flags": 1, "class": "NetworkItem"})); }
    }
    /// One connection, as Archipelago's MultiServer answers it.
    fn serve(&self, stream: std::net::TcpStream) -> Result<()> {
        let mut ws = tungstenite::accept(stream).map_err(|e| anyhow!("{e}"))?;
        ws.get_ref().set_read_timeout(Some(Duration::from_millis(20)))?;
        let send = |ws: &mut tungstenite::WebSocket<std::net::TcpStream>, v: Value| ws.send(tungstenite::Message::Text(v.to_string().into()));
        send(&mut ws, json!([{"cmd": "RoomInfo", "seed_name": "sim", "games": [bridge::GAME, OTHER_GAME], "password": false}]))?;
        let (mut slot, mut index): (Option<usize>, usize) = (None, 0);
        loop {
            if let Some(s) = slot {
                let fresh = { let r = self.room.lock().unwrap(); r.items[s][index..].to_vec() };
                if !fresh.is_empty() { let n = fresh.len(); send(&mut ws, json!([{"cmd": "ReceivedItems", "index": index, "items": fresh}]))?; index += n; }
            }
            let text = match ws.read() {
                Ok(tungstenite::Message::Text(t)) => t,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                Ok(_) => continue,
                Err(e) => return Err(e.into()),
            };
            for p in serde_json::from_str::<Value>(&text)?.as_array().unwrap() {
                match p["cmd"].as_str().unwrap_or("") {
                    "GetDataPackage" => send(&mut ws, json!([{"cmd": "DataPackage", "data": {"games": self.package}}]))?,
                    "Connect" => {
                        let Some(s) = self.names.iter().position(|n| p["name"] == json!(n)) else { send(&mut ws, json!([{"cmd": "ConnectionRefused", "errors": ["InvalidSlot"]}]))?; continue };
                        let players: Vec<Value> = self.names.iter().enumerate().map(|(i, n)| json!({"team": 0, "slot": i + 1, "alias": n, "name": n})).collect();
                        let info: Map<String, Value> = self.names.iter().enumerate().map(|(i, n)| ((i + 1).to_string(), json!({"name": n, "game": self.games[i], "type": 1, "group_members": []}))).collect();
                        let checked: Vec<i64> = self.room.lock().unwrap().checked[s].iter().copied().collect();
                        send(&mut ws, json!([{"cmd": "Connected", "team": 0, "slot": s + 1, "players": players, "missing_locations": [], "checked_locations": checked,
                            "slot_info": info, "hint_points": 0, "slot_data": {"seed_key": self.keys[s]}}]))?;
                        slot = Some(s); index = 0;
                    }
                    "Sync" => index = 0,
                    "LocationChecks" => {
                        let Some(s) = slot else { bail!("checks before Connect") };
                        let n = { let mut r = self.room.lock().unwrap(); r.messages += 1; r.messages };
                        let cut = self.drop_every > 0 && n % self.drop_every == 0;
                        // The line is cut before the message counts, or just after it (no answer).
                        if cut && (n / self.drop_every) % 2 == 0 { self.room.lock().unwrap().drops += 1; return Ok(()); }
                        for id in p["locations"].as_array().unwrap() { self.check(s, id.as_i64().unwrap()); }
                        if cut { self.room.lock().unwrap().drops += 1; return Ok(()); }
                        let ids = p["locations"].clone();
                        send(&mut ws, json!([{"cmd": "RoomUpdate", "checked_locations": ids}]))?;
                    }
                    "StatusUpdate" => if p["status"] == 30 { if let Some(s) = slot { self.room.lock().unwrap().goals.insert(s); } },
                    _ => {}
                }
            }
        }
    }
}

/// The game's side of the mailbox: MainUpdate clears the signal and asks for the event; the event
/// is refused now and then (Link busy), else gives every waiting item once.
#[derive(Clone)]
struct FakeGame(Arc<Mutex<FakeState>>);
struct FakeState { bools: HashMap<u32, bool>, rng: DetRandom, given: HashMap<String, usize>, refused: usize }
impl GameMemory for FakeGame {
    fn bools(&mut self) -> Result<HashMap<u32, bool>, String> {
        let mut s = self.0.lock().unwrap();
        if s.rng.below(40) == 0 { return Err("lecture ratée".into()); }
        Ok(s.bools.clone())
    }
    fn set(&mut self, key: u32, value: bool) -> Result<bool, String> { self.0.lock().unwrap().bools.insert(key, value); Ok(true) }
}

fn room(scan: &Scan, preset: usize, remakes: usize, seed: &str) -> Result<()> {
    let clock = Instant::now();
    let mut rng = DetRandom::derived(&format!("sim|{seed}"));
    let catalogue_items: HashSet<&String> = scan.items.iter().collect();
    let mut players = vec![];
    for i in 0..remakes {
        // The recommended preset for the first two, then the wildest one.
        let (v, x) = crate::gui::newseed::preset_pick(if i == 2 { 2 } else { preset });
        let mut v = v;
        for k in ro::LOCAL_ONLY { v.remove(k); }
        let v = ro::validate(&v, true)?;
        let seed_key = format!("archipelago|{seed}|{}", i + 1);
        let c = prepare(&WORLD, &v, &scan.groups, &scan.enemies, &seed_key, x.open_forest, None, Some(&scan.extra))?;
        let names: BTreeMap<String, String> = c.shuffled.iter().map(|g| Ok((g.clone(), scan.ids.get(g).cloned().ok_or_else(|| anyhow!("{g} is not in the catalogue"))?))).collect::<Result<_>>()?;
        if let Some(bad) = c.pool.iter().find(|i| !catalogue_items.contains(i)) { bail!("{bad} is not in the catalogue"); }
        let progression = c.pool.iter().filter(|i| c.relevant.contains(*i)).cloned().collect();
        players.push(Player { name: format!("Link{}", i + 1), options: v, forest: x.open_forest, seed_key, names, progression, c: Some(c) });
    }
    players.push(Player { name: "Ami".into(), c: None, seed_key: "other".into(), options: Map::new(), forest: false, names: (0..60).map(|n| (format!("o{n:02}"), format!("Coin {n}"))).collect(), progression: ["Clef".to_string()].into() });

    // Fill (Archipelago tries again the same way), then the proof that every world can be finished.
    let mut attempt = 0;
    let placed = loop { attempt += 1; match fill(&players, &mut rng) { Ok(p) => break p, Err(e) if attempt < 10 => println!("fill {attempt}: {e}"), Err(e) => return Err(e) } };
    let none = vec![HashMap::new(); players.len()];
    let (reach, won, spheres) = sweep_all(&players, &placed, &none);
    for (i, p) in players.iter().enumerate() {
        let hidden: Vec<&String> = p.names.keys().filter(|g| p.in_logic(g) && !reach[i].contains(*g)).collect();
        println!("{}: {} places, {} of its important items elsewhere, victory {}, {} out of reach", p.name, p.names.len(),
            placed.iter().filter(|((w, _), x)| *w != i && x.owner == i && x.advancement).count(), won[i], hidden.len());
        if !won[i] || !hidden.is_empty() { bail!("{} is blocked: {hidden:?}", p.name); }
    }
    println!("filled in {attempt} attempt(s), {spheres} spheres, {:.1}s", clock.elapsed().as_secs_f32());

    // What each player imports: the patch, checked and turned back into a seed.
    let mut manifests = vec![];
    for w in 0..remakes {
        let p = &players[w];
        let patch: Value = serde_json::from_str(&patch_of(&players, &placed, w, scan, &reach[w]).to_string())?;
        bridge::check_patch(&patch)?;
        crate::randomizer::full_randomizer::plan_assigned(&WORLD, &p.options, &scan.groups, &scan.enemies, &p.seed_key, &bridge::assigned_items(&patch), p.forest, Some(&scan.extra), &bridge::foreign_labels(&patch), &[], &|_| {})?;
        let records = crate::patching::ap_mailbox::records(patch["remote"].as_array().unwrap())?;
        println!("{}: patch accepted, {} items to receive", p.name, records.len());
        manifests.push(json!({"seed_id": p.seed_key, "archipelago": {"slot_name": p.name, "location_ids": patch["location_ids"]}, "settings": {"archipelago": {"seed_key": p.seed_key}},
            "skips": {"ap_mailbox": {"items": records, "signal": crate::patching::ap_mailbox::SIGNAL}}}));
    }

    let item_id = |i: usize, n: &str| if players[i].c.is_some() { bridge::stable_id("item", n) as i64 } else if n == "Clef" { 1 } else { 2 };
    let loc_id = |i: usize, n: &str| if players[i].c.is_some() { bridge::stable_id("location", n) as i64 } else { 100 + n[5..].parse::<i64>().unwrap() };
    let package = json!({bridge::GAME: {"item_name_to_id": scan.items.iter().map(|n| (n.clone(), json!(bridge::stable_id("item", n)))).collect::<Map<_, _>>(),
            "location_name_to_id": scan.ids.values().map(|n| (n.clone(), json!(bridge::stable_id("location", n)))).collect::<Map<_, _>>()},
        OTHER_GAME: {"item_name_to_id": {"Clef": 1, "Babiole": 2}, "location_name_to_id": players[remakes].names.values().map(|n| (n.clone(), json!(loc_id(remakes, n)))).collect::<Map<_, _>>()}});
    let server = Server { room: Mutex::new(Room { checked: vec![HashSet::new(); players.len()], items: vec![vec![]; players.len()], ..Default::default() }),
        data: placed.iter().map(|((w, g), x)| ((*w, loc_id(*w, &players[*w].names[g])), (item_id(x.owner, &x.item), x.owner))).collect(),
        names: players.iter().map(|p| p.name.clone()).collect(), games: players.iter().map(|p| if p.c.is_some() { bridge::GAME } else { OTHER_GAME }).collect(),
        keys: players.iter().map(|p| p.seed_key.clone()).collect(), package, drop_every: 5 };
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let address = format!("ws://{}", listener.local_addr()?);
    let over = std::sync::atomic::AtomicBool::new(false);
    let limit = Duration::from_secs(150);
    let mut games: Vec<FakeGame> = vec![];
    let mut clients: Vec<ArchipelagoClient> = vec![];
    let mut deliveries: Vec<LiveDelivery> = vec![];
    for (w, m) in manifests.iter().enumerate() {
        let mut bools = HashMap::new();
        bools.insert(crate::catalog::hashing::murmur3(&crate::randomizer::randomizer_core::save_marker(m)), true);
        bools.insert(crate::catalog::hashing::murmur3(crate::patching::ap_mailbox::SIGNAL), false);
        for r in m["skips"]["ap_mailbox"]["items"].as_array().unwrap() { for k in ["recv", "got"] { bools.insert(crate::catalog::hashing::murmur3(r[k].as_str().unwrap()), false); } }
        let game = FakeGame(Arc::new(Mutex::new(FakeState { bools, rng: DetRandom::derived(&format!("game|{seed}|{w}")), given: HashMap::new(), refused: 0 })));
        let mut d = LiveDelivery::new(m, Box::new(game.clone()));
        d.speed = 60.0;
        deliveries.push(d); games.push(game);
        clients.push(ArchipelagoClient::start(m, &address, "", "", Arc::new(|| {})).map_err(|e| anyhow!("{e}"))?);
    }
    std::thread::scope(|scope| -> Result<()> {
        scope.spawn(|| while !over.load(Ordering::Relaxed) {
            match listener.accept() { Ok((s, _)) => { s.set_nonblocking(false).ok(); let sv = &server; scope.spawn(move || { let _ = sv.serve(s); }); } Err(_) => std::thread::sleep(Duration::from_millis(20)) }
        });
        let result = (|| -> Result<()> {
            let signal = crate::catalog::hashing::murmur3(crate::patching::ap_mailbox::SIGNAL);
            let mut done: Vec<HashSet<String>> = vec![HashSet::new(); players.len()];
            let mut have: Vec<Counts> = vec![HashMap::new(); players.len()];
            let mut reach: Vec<(HashSet<String>, bool)> = players.iter().enumerate().map(|(i, p)| p.reach(&have[i])).collect();
            let mut asides = 0;
            let start = Instant::now();
            loop {
                for w in 0..remakes {
                    // The delivery turn of the client, then the game's.
                    let _ = deliveries[w].step(&clients[w].received_keys());
                    asides += deliveries[w].deliverer.take_stuck().len();
                    let mut got = vec![];
                    { let mut g = games[w].0.lock().unwrap();
                        if g.bools.get(&signal) == Some(&true) {
                            g.bools.insert(signal, false);
                            if g.rng.below(3) == 0 { g.refused += 1; } else {
                                for r in manifests[w]["skips"]["ap_mailbox"]["items"].as_array().unwrap() {
                                    let (rk, gk) = (crate::catalog::hashing::murmur3(r["recv"].as_str().unwrap()), crate::catalog::hashing::murmur3(r["got"].as_str().unwrap()));
                                    if g.bools[&rk] { g.bools.insert(rk, false); if !g.bools[&gk] { g.bools.insert(gk, true); *g.given.entry(r["key"].as_str().unwrap().into()).or_insert(0) += 1; got.push(r["item"].as_str().unwrap().to_string()); } }
                                }
                            }
                        }
                    }
                    // Link opens a few of the places in reach.
                    let mut free: Vec<String> = reach[w].0.iter().filter(|g| !done[w].contains(*g)).cloned().collect();
                    free.sort();
                    for g in rng.shuffle(&free).into_iter().take(rng.below(6)) {
                        let x = &placed[&(w, g.clone())];
                        if x.owner == w { got.push(x.item.clone()); }
                        done[w].insert(g);
                    }
                    if !got.is_empty() { for i in got { *have[w].entry(i).or_insert(0) += 1; } reach[w] = players[w].reach(&have[w]); }
                    if reach[w].1 { for g in players[w].names.keys().filter(|g| !players[w].in_logic(g)) { done[w].insert(g.clone()); } }
                    clients[w].update(&done[w], reach[w].1);
                }
                // The friend's game answers to the server directly.
                { let w = remakes;
                    let keys = server.room.lock().unwrap().items[w].iter().filter(|i| i["item"] == 1).count() as i64;
                    let (r, _) = players[w].reach(&[("Clef".to_string(), keys)].into());
                    let next: Vec<String> = r.into_iter().filter(|g| !done[w].contains(g)).take(1).collect();
                    for g in next { server.check(w, loc_id(w, &players[w].names[&g])); done[w].insert(g); }
                }
                let r = server.room.lock().unwrap();
                let all = (0..players.len()).all(|w| r.checked[w].len() == players[w].names.len()) && r.goals.len() == remakes;
                drop(r);
                let delivered = (0..remakes).all(|w| games[w].0.lock().unwrap().given.len() == deliveries[w].deliverer.records.len());
                if all && delivered { println!("game finished by everyone in {:.0}s", start.elapsed().as_secs_f32()); break; }
                if start.elapsed() > limit { println!("STUCK after {limit:?}"); break; }
                std::thread::sleep(Duration::from_millis(40));
            }
            let r = server.room.lock().unwrap();
            let mut bad = r.invalid.clone();
            for w in 0..players.len() { println!("{}: {}/{} checks known by the server", players[w].name, r.checked[w].len(), players[w].names.len()); if r.checked[w].len() != players[w].names.len() { bad.push(format!("{} lacks checks", players[w].name)); } }
            for w in 0..remakes {
                let g = games[w].0.lock().unwrap();
                let twice = g.given.values().filter(|n| **n > 1).count();
                println!("{}: {}/{} received items in the game, {twice} given twice, {} refused at first, goal {}", players[w].name, g.given.len(), deliveries[w].deliverer.records.len(), g.refused, r.goals.contains(&w));
                if twice > 0 || g.given.len() != deliveries[w].deliverer.records.len() || !r.goals.contains(&w) { bad.push(format!("{}: delivery or goal", players[w].name)); }
            }
            println!("{} check messages, line cut {} times, {asides} items set aside then given", r.messages, r.drops);
            if bad.is_empty() { println!("NO BLOCKING POINT"); Ok(()) } else { bail!("problems: {bad:?}") }
        })();
        over.store(true, Ordering::Relaxed);
        for c in &clients { c.stop(); }
        if result.is_err() { for c in &clients { for l in c.summary().log.iter().rev().take(6) { println!("log: {l}"); } } }
        // Open connections end when their client leaves.
        clients.clear();
        result
    })
}

// ------------------------------------------------------------------ a real Archipelago
fn make(scan: &Scan, folder: &std::path::Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let catalog = crate::archipelago::apworld::build_catalog(&WORLD, &scan.groups, &scan.enemies, &scan.extra, crate::randomizer::randomizer_core::BUILD, &|_| {})?;
    crate::archipelago::apworld::write_apworld(&catalog, &folder.join("oot_remake.apworld"))?;
    for (i, name) in [(3, "Archi"), (4, "ArchiPlus"), (2, "Melange")] {
        let (mut v, x) = crate::gui::newseed::preset_pick(i);
        for k in ro::LOCAL_ONLY { v.remove(k); }
        std::fs::write(folder.join(format!("{name}.yaml")), bridge::player_yaml(&v, x.open_forest, name)? + "  progression_balancing: 50\n")?;
    }
    println!("{} locations, {} items", catalog["locations"].as_object().unwrap().len(), catalog["items"].as_array().unwrap().len());
    Ok(())
}

/// The checks `build_full` makes before composing, then the plan. Returns the patch and its manifest.
fn import(scan: &Scan, path: &str) -> Result<(Value, Value)> {
    let patch = bridge::load_patch(std::path::Path::new(path))?;
    let settings = crate::randomizer::randomizer_core::settings_from_patch(patch.as_object().unwrap(), false)?;
    settings.validate_supported()?;
    if patch["game_build"] != crate::randomizer::randomizer_core::BUILD || patch["world"].as_str() != Some(WORLD.fingerprint().as_str())
        || patch["scan"].as_str() != Some(bridge::scan_fingerprint(&scan.groups, &scan.enemies, &scan.extra).as_str()) { bail!("{path}: made with another apworld"); }
    let starting: Vec<String> = patch["precollected"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
    let plan = crate::randomizer::full_randomizer::plan_assigned(&WORLD, settings.full.as_ref().unwrap(), &scan.groups, &scan.enemies, patch["seed_key"].as_str().unwrap(),
        &bridge::assigned_items(&patch), settings.open_forest, Some(&scan.extra), &bridge::foreign_labels(&patch), &starting, &|_| {})?;
    let records = crate::patching::ap_mailbox::records(patch["remote"].as_array().unwrap())?;
    let checks = patch["placements"].as_object().unwrap().len();
    println!("{}: patch accepted, {checks} checks, {} planned, {} items of other players here, {} to receive", patch["slot_name"].as_str().unwrap_or("?"),
        plan["placements"].as_array().map(|a| a.len()).unwrap_or(0), bridge::foreign_labels(&patch).len(), records.len());
    let manifest = json!({"seed_id": patch["seed_key"], "archipelago": {"slot_name": patch["slot_name"], "location_ids": patch["location_ids"]},
        "settings": {"archipelago": {"seed_key": patch["seed_key"]}}, "skips": {"ap_mailbox": {"items": records, "signal": crate::patching::ap_mailbox::SIGNAL}}});
    Ok((patch, manifest))
}

fn play(scan: &Scan, address: &str, paths: &[String]) -> Result<()> {
    if paths.is_empty() { bail!("no patch"); }
    use crate::catalog::hashing::murmur3;
    struct One<'a> { patch: Value, records: Vec<Value>, c: FillContext<'a>, game: FakeGame, delivery: LiveDelivery, client: ArchipelagoClient, have: Counts, done: HashSet<String>, connected: bool }
    let signal = murmur3(crate::patching::ap_mailbox::SIGNAL);
    let mut rng = DetRandom::derived(address);
    let mut all = vec![];
    for (w, path) in paths.iter().enumerate() {
        let (patch, m) = import(scan, path)?;
        let options = ro::validate(patch["options"].as_object().unwrap(), true)?;
        let c = prepare(&WORLD, &options, &scan.groups, &scan.enemies, patch["seed_key"].as_str().unwrap(), patch["open_forest"].as_bool().unwrap(), None, Some(&scan.extra))?;
        let records = m["skips"]["ap_mailbox"]["items"].as_array().unwrap().clone();
        let mut bools: HashMap<u32, bool> = [(murmur3(&crate::randomizer::randomizer_core::save_marker(&m)), true), (signal, false)].into();
        for r in &records { for k in ["recv", "got"] { bools.insert(murmur3(r[k].as_str().unwrap()), false); } }
        let game = FakeGame(Arc::new(Mutex::new(FakeState { bools, rng: DetRandom::derived(&format!("game|{w}")), given: HashMap::new(), refused: 0 })));
        let mut delivery = LiveDelivery::new(&m, Box::new(game.clone()));
        delivery.speed = 60.0;
        let mut have = Counts::new();
        for i in patch["precollected"].as_array().unwrap() { *have.entry(i.as_str().unwrap().into()).or_insert(0) += 1; }
        let client = ArchipelagoClient::start(&m, address, "", "", Arc::new(|| {})).map_err(|e| anyhow!("{e}"))?;
        all.push(One { patch, records, c, game, delivery, client, have, done: HashSet::new(), connected: false });
    }
    let start = Instant::now();
    let finished = loop {
        let mut over = true;
        for p in all.iter_mut() {
            let s = p.client.summary();
            if s.fatal { bail!("{}: {}", p.client.slot_name, s.status); }
            p.connected |= s.connected;
            let _ = p.delivery.step(&p.client.received_keys());
            let mut got = vec![];
            { let mut g = p.game.0.lock().unwrap();
                if g.bools.get(&signal) == Some(&true) {
                    g.bools.insert(signal, false);
                    if g.rng.below(3) == 0 { g.refused += 1; } else { for r in &p.records {
                        let (rk, gk) = (murmur3(r["recv"].as_str().unwrap()), murmur3(r["got"].as_str().unwrap()));
                        if g.bools[&rk] { g.bools.insert(rk, false); if !g.bools[&gk] { g.bools.insert(gk, true); *g.given.entry(r["key"].as_str().unwrap().into()).or_insert(0) += 1; got.push(r["item"].as_str().unwrap().to_string()); } }
                    } }
                }
            }
            for i in got { *p.have.entry(i).or_insert(0) += 1; }
            let (state, collected, _) = p.c.sweep(&HashMap::new(), Some(&p.have), false);
            let won = state.has("Triforce", 1);
            let mut free: Vec<String> = p.c.shuffled.iter().filter(|g| !p.done.contains(*g) && (won || collected.contains(&format!("Remake|{g}")))).cloned().collect();
            free.sort();
            for g in rng.shuffle(&free).into_iter().take(12) {
                let x = &p.patch["placements"][&g];
                if x["own"] == true { *p.have.entry(x["item"].as_str().unwrap().into()).or_insert(0) += 1; }
                p.done.insert(g);
            }
            p.client.update(&p.done, won);
            let given = p.game.0.lock().unwrap().given.len();
            over &= p.connected && won && s.goal && p.done.len() == p.c.shuffled.len() && s.checks == s.total && given == p.records.len();
        }
        if over { break true; }
        if start.elapsed() > Duration::from_secs(100) { break false; }
        std::thread::sleep(Duration::from_millis(60));
    };
    std::thread::sleep(Duration::from_secs(1));
    for p in &all {
        let (s, g) = (p.client.summary(), p.game.0.lock().unwrap());
        println!("{}: {}; {}/{} checks sent, {}/{} items received in the game, {} twice, {} refused at first, goal {}", p.client.slot_name, s.status, p.done.len(), p.c.shuffled.len(),
            g.given.len(), p.records.len(), g.given.values().filter(|n| **n > 1).count(), g.refused, s.goal);
        for l in s.log.iter().filter(|l| l.contains("refus") || l.contains("Déconnecté")).take(5) { println!("  log: {l}"); }
        for l in s.log.iter().rev().take(3) { println!("  last: {l}"); }
        if g.given.values().any(|n| *n > 1) { bail!("an item was given twice"); }
    }
    println!("{} in {:.0}s", if finished { "finished by everyone" } else { "STUCK" }, start.elapsed().as_secs_f32());
    if finished { Ok(()) } else { bail!("not finished") }
}
