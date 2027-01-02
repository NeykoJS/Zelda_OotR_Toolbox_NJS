//! Save-driven tracker: observed collection, inventory and spoiler-safe availability
//! (port of tracker/auto_tracker.py).
use crate::catalog::hashing::murmur3;
use crate::formats::save_file::{load_snapshot, Snapshot};
use crate::logic::rules::{split_age_member, Logic, State};
use crate::logic::world::{TRACKER, TRACKER_WORLD, WORLD};
use crate::tracker::manual_tracker::ManualTracker;
use anyhow::Result;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// What the running game's memory gives (tracker::live_memory).
#[derive(Clone, Default, Debug)]
pub struct LiveSnapshot {
    pub bools: HashMap<u32, bool>,
    /// Bool64bitKey flags set in the running game.
    pub bool64: HashSet<u64>,
    pub bool64_complete: bool,
    pub bool64_status: String,
    pub sha256: String,
}

pub trait LiveSource: Send {
    fn snapshot(&mut self) -> std::result::Result<LiveSnapshot, String>;
}

pub fn chest_flag(actor_hash: u64) -> u32 { murmur3(&format!("IsTreasureBoxOpen.{actor_hash}")) }

/// A save with nothing done yet (no save file: the running game's memory fills it).
pub fn empty_snapshot() -> Snapshot {
    Snapshot { bool64_complete: true, source: "memory", mtime_ns: now_ns(), ..Default::default() }
}

fn now_ns() -> u128 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) }

fn as_u64(v: &Value) -> u64 {
    match v { Value::Number(n) => n.as_u64().unwrap_or(0), Value::String(s) => s.parse().unwrap_or(0), _ => 0 }
}
fn as_u32(v: &Value) -> u32 { as_u64(v) as u32 }
fn s(v: &Value) -> &str { v.as_str().unwrap_or("") }

/// `[(dungeon, (found, total) or None, has boss key or None)]` from a save snapshot.
pub type KeyRow = (String, Option<(i64, i64)>, Option<bool>);
pub fn dungeon_keys(rows: Option<&Value>, snapshot: Option<&Snapshot>) -> Vec<KeyRow> {
    let empty_i = HashMap::new();
    let empty_b = HashMap::new();
    let ints = snapshot.map(|s| &s.ints).unwrap_or(&empty_i);
    let bools = snapshot.map(|s| &s.bools).unwrap_or(&empty_b);
    let mut out = vec![];
    for row in rows.and_then(|r| r.as_array()).map(|a| a.as_slice()).unwrap_or(&[]) {
        let small = row.get("small").filter(|v| !v.is_null() && v.as_object().map(|o| !o.is_empty()).unwrap_or(true)).map(|small| {
            let mut found = ints.get(&as_u32(&small["found"])).copied().unwrap_or(0).max(ints.get(&as_u32(&small["held"])).copied().unwrap_or(0));
            let total = small["total"].as_i64().unwrap_or(0);
            let ring = small.get("ring").map(|r| !r.is_null() && as_u32(r) != 0 && bools.get(&as_u32(r)).copied().unwrap_or(false)).unwrap_or(false);
            if crate::randomizer::save_patch::truthy(&small["all"]) || ring { found = found.max(total); }
            (found, total.max(found))
        });
        let boss = row.get("boss").filter(|v| crate::randomizer::save_patch::truthy(v)).map(|b| {
            crate::randomizer::save_patch::truthy(&b["all"]) || bools.get(&as_u32(&b["hash"])).copied().unwrap_or(false)
        });
        out.push((s(&row["dungeon"]).to_string(), small, boss));
    }
    out
}

/// Souls of a seed by zone: `[(zone label, [(soul name, owned)])]`, in map order.
pub fn soul_zones(metadata: Option<&Value>, counts: &HashMap<String, i64>) -> Vec<(String, Vec<(String, bool)>)> {
    let souls: Vec<(String, Vec<String>)> = match metadata.and_then(|m| m.get("souls")).filter(|v| !v.is_null()) {
        Some(list) => list.as_array().map(|a| a.iter().map(|x| (s(&x["item"]).to_string(),
            x["zones"].as_array().map(|z| z.iter().map(|v| s(v).to_string()).collect()).unwrap_or_default())).collect()).unwrap_or_default(),
        None => {
            let tracked: BTreeSet<String> = metadata.and_then(|m| m.get("inventory")).and_then(|v| v.as_array()).map(|a| a.iter()
                .map(|r| s(&r["item"]).to_string()).filter(|i| i.starts_with("Soul (")).collect()).unwrap_or_default();
            tracked.into_iter().map(|i| (i, vec!["All zones".to_string()])).collect()
        }
    };
    let mut zones: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
    for (item, z) in souls {
        let list = if z.is_empty() { vec!["Other".to_string()] } else { z };
        for zone in list {
            zones.entry(zone).or_default().push((crate::catalog::souls::soul_name(&item, false), counts.get(&item).copied().unwrap_or(0) != 0));
        }
    }
    let mut v: Vec<(String, Vec<(String, bool)>)> = zones.into_iter().collect();
    v.sort_by(|a, b| {
        let ia = crate::game::remake_world::zone_index(&a.0).map(|i| i as i64).unwrap_or(-1);
        let ib = crate::game::remake_world::zone_index(&b.0).map(|i| i as i64).unwrap_or(-1);
        (ia, &a.0).cmp(&(ib, &b.0))
    });
    v.into_iter().map(|(zone, mut entries)| { entries.sort(); (crate::game::remake_world::zone_label(&zone), entries) }).collect()
}

/// Logic items the world keeps offering, whatever the player picked up.
pub const RENEWABLE_ITEMS: [&str; 5] = ["Bugs", "Fish", "Fairy", "Blue Fire", "Big Poe"];

/// The ten chests of the dream left out of a seed are no check of it: not shown, not counted.
fn hide_dream(checks: &mut Vec<Value>) {
    let dream = format!("{}#", crate::randomizer::full_randomizer::DREAM_FOLDER);
    checks.retain(|c| c["randomized"].as_bool() == Some(true) || !s(&c["id"]).starts_with(&dream));
}

/// Places whose item never moves, whatever the seed (the bean salesman is never shuffled).
const FIXED_LOCATIONS: [&str; 2] = ["Master Sword Pedestal", "ZR Magic Bean Salesman"];
/// Logic items bought in shops, and the save's items that prove Link has them.
const STAND_INS: [(&[&str], &[&str]); 3] = [
    (&["Buy Deku Nut (5)", "Buy Deku Nut (10)"], &["Deku Nuts (5)", "Deku Nuts (10)", "Deku Nut Capacity"]),
    (&["Buy Deku Stick (1)"], &["Deku Stick (1)", "Deku Stick Capacity"]),
    (&["Buy Deku Shield"], &["Deku Shield"]),
];
/// What the logic proves by itself: the story events of its regions and the fixed items. Never
/// assumed: a check behind one that is not earned yet is blocked, not « unknown ».
fn earned_items(fixed: &HashMap<String, Option<String>>) -> HashSet<String> {
    let mut out: HashSet<String> = fixed.values().flatten().cloned().collect();
    for region in &WORLD.regions {
        if let Some(Value::Object(e)) = region.get("events") { out.extend(e.keys().cloned()); }
    }
    if let Some(Value::Object(regions)) = TRACKER_WORLD.remake.get("events") {
        for e in regions.values().filter_map(|e| e.as_object()) { out.extend(e.keys().cloned()); }
    }
    if out.contains("Buy Magic Bean") || out.contains("Magic Bean") { out.extend(["Magic Bean".to_string(), "Magic Bean Pack".to_string()]); }
    out
}

/// A check's name as the logic may write it: no age, the dungeon in full, letters only.
fn plain_name(name: &str) -> String {
    let base = name.trim_end_matches(" (child)").trim_end_matches(" (adult)");
    let (first, rest) = base.split_once(' ').unwrap_or((base, ""));
    let long = match first {
        "DT" => "Deku Tree", "DC" => "Dodongos Cavern", "Jabu" => "Jabu Jabus Belly", "FoT" | "Fot" => "Forest Temple", "FiT" => "Fire Temple", "WT" => "Water Temple",
        "SpT" => "Spirit Temple", "Shadow" => "Shadow Temple", "Well" => "Bottom of the Well", "IC" => "Ice Cavern", "GTG" => "Gerudo Training Ground",
        "Ganons" | "Ganon's" => "Ganons Castle", x => x,
    };
    format!("{long} {}", rest.strip_prefix("Temple ").unwrap_or(rest)).chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase()
}

/// The shops by the English name of their shelves: logic region, and Link's age when both enter.
const SHOPS: [(&str, &str, &str); 8] = [
    ("KF Shop Item", "KF Kokiri Shop", ""), ("Market Bazaar Item", "Market Bazaar", ""), ("Market Potion Shop Item", "Market Potion Shop", ""),
    ("Market Bombchu Shop Item", "Market Bombchu Shop", ""), ("KaK Bazaar Item", "Kak Bazaar", ""), ("Kak Potion Shop Item", "Kak Potion Shop Front", "Adult|"),
    ("Goron City Shop Item", "GC Shop", ""), ("ZD Shop Item", "ZD Shop", ""),
];
/// What a shop shelf asks for. The game does not say which N64 shelf each one is, so the generator
/// takes the needs of all the shelves of the map together (safe to place items). The tracker knows
/// better: a shuffled shelf is an article of its own at 10 rupees, whatever it sold before, and
/// any other still asks for what its own article does (a bottle, a wallet…).
fn shelf_members(gid: &str, name: &str, row: Option<&Value>, shuffled: bool) -> Option<Vec<String>> {
    let sold = gid.split_once("#shop#")?.1.split('#').next()?;
    let (_, region, age) = SHOPS.iter().find(|x| name.strip_prefix(x.0).is_some_and(|r| r.starts_with(' ')))?;
    let mut out = vec![format!("{age}Region|{region}")];
    if !shuffled {
        let actor = row.and_then(|r| r.get("actor")).map(s).filter(|a| a.starts_with("Shop_")).unwrap_or(sold);
        if let Some(rule) = crate::logic::rules::shop_rule(crate::game::extra_sources::shop_item(actor)) {
            for part in rule.split(" and ") {
                out.push(match part { "Progressive_Wallet" => "Souls|Shelf Adult Wallet", "(Progressive_Wallet, 2)" => "Souls|Shelf Giant Wallet",
                    "is_adult" => { out[0] = format!("Adult|Region|{region}"); continue }
                    "has_bottle" => "Souls|Shelf Bottle", _ => "Souls|Shelf Bombchus" }.to_string());
            }
        }
    }
    Some(out)
}

/// The checks with a rule of their own (tracker_logic.json, else the logic place of the same
/// name) instead of their whole area's, added to the logic as « Tracker|<id> ».
fn own_nodes(checks: &[Value], rows: Option<&Value>, logic: &mut Logic) -> HashMap<String, String> {
    static LABELS: once_cell::sync::Lazy<Vec<(regex::Regex, Vec<String>, bool)>> = once_cell::sync::Lazy::new(|| {
        let mut out = vec![];
        let re = |v: &Value| regex::Regex::new(v.as_str().unwrap_or("^$")).expect("label pattern");
        for r in TRACKER["label_rules"].as_array().into_iter().flatten() {
            let mut m = vec![format!("Region|{}", s(&r[1]))];
            if let Some(e) = r[2].as_str() { m.push(format!("Souls|{e}")); }
            out.push((re(&r[0]), m, false));
        }
        for r in TRACKER["label_locations"].as_array().into_iter().flatten() {
            let m: Vec<String> = r[1].as_array().into_iter().flatten().map(|x| s(x).to_string()).collect();
            if !m.iter().any(|x| x.contains('\\')) { out.push((re(&r[0]), m, false)); }
        }
        for r in TRACKER["label_guards"].as_array().into_iter().flatten() { out.push((re(&r[0]), vec![format!("Souls|{}", s(&r[1]))], true)); }
        out
    });
    let places = logic.location_names();
    let by_name: HashMap<String, &String> = places.iter().filter(|l| WORLD.location_type(l).map(|t| t == "GS Token" || t == "Chest").unwrap_or(false)).map(|l| (plain_name(l), l)).collect();
    let mut out = HashMap::new();
    for c in checks {
        let (gid, name) = (s(&c["id"]), s(&c["name"]));
        if gid.starts_with("ap#") { continue; }
        let row = rows.and_then(|r| r.get(gid));
        let kind = row.and_then(|r| r.get("logic")).and_then(|v| v.as_str()).unwrap_or("junk");
        let label = name.trim_end_matches(" (child)").trim_end_matches(" (adult)");
        let mut members: Vec<String> = TRACKER["nodes"].get(gid).and_then(|v| v.as_array()).map(|a| a.iter().map(|x| s(x).to_string()).collect()).unwrap_or_default();
        if let Some(m) = shelf_members(gid, name, row, c["randomized"].as_bool() == Some(true)) { members = m; }
        // A place the generator ties to others of its map although the logic has one of that very name.
        let tied = || row.and_then(|r| r.get("location")).and_then(|v| v.as_str()).and_then(|l| logic.virtual_.get(l))
            .filter(|m| m.iter().filter(|x| !x.starts_with("Souls|")).count() > 1)
            .and_then(|m| m.iter().find(|x| plain_name(split_age_member(x).1) == plain_name(name))).cloned();
        if let Some(l) = if members.is_empty() && !gid.starts_with("npc#") && !gid.starts_with("quest#") { tied() } else { None } { members.push(l); }
        if members.is_empty() && kind != "exact" {
            if let Some(l) = by_name.get(&plain_name(name)) { members.push(l.to_string()); }
            else if let Some((_, m, _)) = LABELS.iter().find(|(re, _, guard)| !guard && kind != "group" && re.is_match(label)) { members = m.clone(); }
            else if gid.contains('#') && places.contains(gid.split_once('#').unwrap().1) { members.push(gid.split_once('#').unwrap().1.to_string()); }
        }
        // « (adult) » and « (child) »: that object is only in the map of that age.
        let age = if name.ends_with(" (adult)") { "Adult|" } else if name.ends_with(" (child)") { "Child|" } else { "" };
        if members.is_empty() && !age.is_empty() {
            if let Some(l) = row.and_then(|r| r.get("location")).and_then(|v| v.as_str()) {
                members = logic.virtual_.get(l).cloned().unwrap_or_else(|| if places.contains(l) { vec![l.to_string()] } else { vec![] });
            }
        }
        if members.is_empty() { continue; }
        for m in members.iter_mut().filter(|m| !age.is_empty() && !m.starts_with("Souls|") && !m.starts_with("Adult|") && !m.starts_with("Child|")) { m.insert_str(0, age); }
        if members.iter().any(|m| (!m.contains('|') || m.starts_with("Adult|") || m.starts_with("Child|")) && !m.contains("Region|") && !places.contains(split_age_member(m).1)) { continue; }
        for (re, m, _) in LABELS.iter().filter(|l| l.2) { if re.is_match(label) { members.extend(m.clone()); } }
        // The souls the seed asks for that check still count.
        if let Some(old) = row.and_then(|r| r.get("location")).and_then(|v| v.as_str()).and_then(|l| logic.virtual_.get(l)) {
            members.extend(old.iter().filter(|m| m.starts_with("Souls|Soul (")).cloned());
        }
        let node = format!("Tracker|{gid}");
        logic.virtual_.insert(node.clone(), members);
        out.insert(gid.to_string(), node);
    }
    // Items only a check asks for (« Soul (Dodongo) »), and no way in: a missing one is told too.
    let asked: Vec<String> = logic.virtual_.values().flatten().filter_map(|m| m.strip_prefix("Souls|")).flat_map(|m| m.split('|'))
        .filter(|i| i.starts_with("Soul (") || WORLD.item_table.get(*i).and_then(|e| e.get("type")).and_then(|v| v.as_str()).is_some_and(|t| !matches!(t, "Event" | "Shop" | "Drop")))
        .map(String::from).collect();
    logic.referenced.extend(asked);
    out
}

pub fn renewable_placements(logic: &Logic) -> HashMap<String, Option<String>> {
    let shops = logic.settings.get("shopsanity").and_then(|v| v.as_str()).unwrap_or("off") != "all";
    let shuffled: HashSet<&str> = logic.virtual_.values().flatten().map(|m| m.as_str()).collect();
    let mut out = HashMap::new();
    for location in logic.location_names() {
        let item = WORLD.vanilla_item(&location).unwrap_or_default();
        // Story events never move either (the pedestal's « Time Travel », Ruto's letter given to
        // King Zora, Pierre's song…): without them the logic never reaches adult Link.
        if !item.is_empty() && !shuffled.contains(location.as_str()) && (matches!(WORLD.location_type(&location).as_deref(), Some("Event" | "Drop")) || FIXED_LOCATIONS.contains(&location.as_str())) {
            out.insert(location, Some(item));
            continue;
        }
        if item.ends_with(" Drop") || RENEWABLE_ITEMS.contains(&item.as_str()) || (shops && item.starts_with("Buy ")) {
            out.insert(location, Some(item));
        }
    }
    out
}

#[derive(Clone, Default, Debug)]
pub struct Summary {
    pub status: String,
    pub save: String,
    pub updated_at: String,
    pub automatic: usize,
    pub available: usize,
    pub blocked: usize,
    pub unknown: usize,
}

#[derive(Clone, Debug)]
pub struct CheckState {
    pub completed: bool,
    pub access: String,
    pub reward: String,
    pub source: &'static str,
    pub observed: bool,
    pub untracked: bool,
    pub missing_souls: Vec<String>,
}

/// See `TrackerSession::ground`.
struct Ground { placements: HashMap<String, Option<String>>, counts: HashMap<String, i64>, exist: HashSet<String> }

/// A session observes one selected save; rollbacks replace its automatic state.
pub struct TrackerSession {
    pub directory: PathBuf,
    pub live: Option<Box<dyn LiveSource>>,
    pub live_status: String,
    live_other_slot: Option<(String, Snapshot, String)>,
    pub live_bool64: bool,
    pub manifest: Value,
    pub seed_id: String,
    pub slot: String,
    pub checks: Vec<Value>,
    pub save_path: String,
    pub manual: ManualTracker,
    pub metadata: Option<Value>,
    known64: HashSet<String>,
    automatic: HashSet<String>,
    access: HashMap<String, String>,
    soul_reasons: HashMap<String, Vec<String>>,
    inventory: (HashMap<String, i64>, HashSet<String>),
    keys: Vec<KeyRow>,
    fingerprint: Option<(String, String, Option<String>)>,
    logic: Option<Logic>,
    logic_error: String,
    renewables: HashMap<String, Option<String>>,
    /// Checks whose own rule is known better than the seed's: {id: logic node}.
    nodes: HashMap<String, String>,
    soul_cache: Option<(String, HashMap<String, Vec<String>>)>,
    /// (item, checks it would open) for the missing items, best first; cached by inventory.
    unlocks: Vec<(String, Vec<String>)>,
    /// Lines of the original game the remake has nothing for: no item waits there.
    pub ghosts: HashSet<String>,
    unlock_cache: Option<(String, Vec<(String, Vec<String>)>)>,
    /// Places and items of the last availability, for `requirements`.
    inputs: Option<(HashMap<String, Option<String>>, HashMap<String, i64>)>,
    observed: bool,
    goal: bool,
    link: &'static str,
    source_path: String,
    good_summary: Option<Summary>,
    summary: Summary,
    /// Reads a save (load_snapshot; replaced in tests).
    pub loader: Box<dyn FnMut(&Path) -> std::result::Result<Snapshot, String> + Send>,
    /// File-select summary of the save last read.
    pub card: Option<SaveCard>,
}

impl TrackerSession {
    /// `vanilla`: the catalogue of a standard game instead of a seed folder.
    pub fn new(directory: &Path, slot: &str, save_path: &str, live: Option<Box<dyn LiveSource>>,
               manual_directory: Option<&Path>, vanilla: Option<&Value>) -> Result<TrackerSession> {
        let (manifest, catalogue) = match vanilla {
            Some(v) => {
                let mut m = Map::new();
                m.insert("seed_id".into(), v["seed_id"].clone());
                m.insert("tracking".into(), serde_json::json!({"mode": "save"}));
                (Value::Object(m), v.clone())
            }
            None => {
                let a = crate::randomizer::artifact::read_artifact(directory)?;
                (a.manifest, a.checks)
            }
        };
        let seed_id = s(&manifest["seed_id"]).to_string();
        let mut checks = catalogue["checks"].as_array().cloned().unwrap_or_default();
        // An adult start never plays the first sword pull: those two places hold a green rupee nobody can take.
        if manifest["settings"]["full"]["starting_age"] == "adult" {
            checks.retain(|c| !matches!(s(&c["id"]), "boss#Links Pocket" | "master_sword#ToT Master Sword"));
        }
        if vanilla.is_none() { hide_dream(&mut checks); }
        let manual_dir = manual_directory.map(PathBuf::from).unwrap_or_else(|| crate::paths::state_dir().join("tracker"));
        let manual = ManualTracker::new(&manual_dir, &seed_id, slot, checks.iter().map(|c| s(&c["id"]).to_string()))?;
        let metadata = if let Some(v) = vanilla { Some(v["tracking"].clone()) }
            else if manifest.get("tracking").map(crate::randomizer::save_patch::truthy).unwrap_or(false) {
                Some(crate::pyjson::read(&directory.join("tracking.json"))?)
            } else { None };
        let known64 = metadata.as_ref().and_then(|m| m.get("known_bool64")).and_then(|v| v.as_array())
            .map(|a| a.iter().map(|x| x.as_str().map(String::from).unwrap_or_else(|| x.to_string())).collect()).unwrap_or_default();
        let keys = dungeon_keys(metadata.as_ref().and_then(|m| m.get("keys")), None);
        let n = checks.len();
        Ok(TrackerSession {
            directory: directory.to_path_buf(), live, live_status: String::new(), live_other_slot: None, live_bool64: false,
            manifest, seed_id, slot: slot.into(), checks, save_path: save_path.into(), manual, metadata, known64,
            automatic: HashSet::new(), access: HashMap::new(), soul_reasons: HashMap::new(),
            inventory: (HashMap::new(), HashSet::new()), keys, fingerprint: None, logic: None, logic_error: String::new(),
            renewables: HashMap::new(), nodes: HashMap::new(), soul_cache: None, unlocks: vec![], ghosts: HashSet::new(), unlock_cache: None, inputs: None, observed: false, goal: false, link: "none", source_path: String::new(),
            good_summary: None,
            summary: Summary { status: "Choose a save to enable automatic tracking.".into(), unknown: n, ..Default::default() },
            loader: Box::new(|p: &Path| load_snapshot(p).map_err(|e| e.to_string())),
            card: None,
        })
    }

    /// "linked" (a save of this seed), "other" (another seed or the vanilla game) or "none".
    pub fn link(&self) -> &'static str { self.link }
    pub fn goal_reached(&self) -> bool { self.goal }
    pub fn summary(&self) -> Summary { self.summary.clone() }
    pub fn logic_error(&self) -> &str { &self.logic_error }

    pub fn completed(&self) -> HashSet<String> { self.automatic.union(&self.manual.completed).cloned().collect() }

    /// Changes when a check's done state or access changes (to redraw only then).
    pub fn signature(&self) -> String {
        let mut done: Vec<&String> = self.automatic.union(&self.manual.completed).collect();
        done.sort();
        let mut access: Vec<(&String, &String)> = self.access.iter().collect();
        access.sort();
        crate::randomizer::randomizer_core::sha256_hex(format!("{done:?}{access:?}{:?}", self.keys).as_bytes())
    }

    pub fn set_completed(&mut self, ident: &str, value: bool) -> Result<()> { self.manual.set_completed(ident, value) }

    fn meta_check(&self, ident: &str) -> Option<&Value> { self.metadata.as_ref().and_then(|m| m.get("checks")).and_then(|c| c.get(ident)) }

    pub fn check_state(&self, ident: &str) -> CheckState {
        let automatic = self.automatic.contains(ident);
        let completed = automatic || self.manual.completed.contains(ident);
        let row = self.meta_check(ident);
        let reward = if automatic { row.and_then(|r| r.get("reward")).map(|v| s(v).to_string()).unwrap_or_default() } else { String::new() };
        let untracked = self.metadata.is_some() && !row.and_then(|r| r.get("collection")).map(crate::randomizer::save_patch::truthy).unwrap_or(false);
        CheckState {
            completed, access: self.access.get(ident).cloned().unwrap_or_else(|| "unknown".into()), reward,
            source: if automatic { "save" } else if completed { "manual" } else { "" }, observed: automatic, untracked,
            missing_souls: self.soul_reasons.get(ident).cloned().unwrap_or_default(),
        }
    }

    fn ensure_logic(&mut self) -> bool {
        if self.logic.is_some() { return true; }
        if !self.logic_error.is_empty() { return false; }
        let Some(meta) = &self.metadata else { return false };
        let Some(graph) = meta.get("logic").filter(|g| crate::randomizer::save_patch::truthy(g)) else { return false };
        let result = (|| -> Result<Logic> {
            if Some(WORLD.fingerprint().as_str()) != meta.get("logic_world_sha256").and_then(|v| v.as_str()) {
                anyhow::bail!("Seed generated with another logic version: regenerate it to filter accessibility.");
            }
            let mut exits = HashMap::new();
            for e in graph["exits"].as_array().cloned().unwrap_or_default() {
                let items: BTreeSet<String> = e[2].as_array().map(|a| a.iter().map(|x| s(x).to_string()).collect()).unwrap_or_default();
                exits.insert((s(&e[0]).to_string(), s(&e[1]).to_string()), items);
            }
            // To place a key ring the generator asks for it at every place of its dungeon, even before the first
            // lock: the doors of the tracker's logic already ask for the keys where they are needed.
            let locations: HashMap<String, BTreeSet<String>> = graph["locations"].as_object().map(|m| m.iter().map(|(k, v)| (k.clone(),
                v.as_array().map(|a| a.iter().map(|x| s(x).to_string()).filter(|x| !x.starts_with("Small Key (")).collect()).unwrap_or_default())).collect()).unwrap_or_default();
            let mut settings = graph["settings"].as_object().cloned().unwrap_or_default();
            for k in ["free_epona", "free_scarecrow"] { if self.manifest["settings"][k] == Value::Bool(true) { settings.insert(k.into(), Value::Bool(true)); } }
            let mut logic = Logic::new(&TRACKER_WORLD, Some(&settings), exits, locations)?;
            *logic.virtual_ = graph["virtual"].as_object().map(|m| m.iter().map(|(k, v)| (k.clone(),
                v.as_array().map(|a| a.iter().map(|x| s(x).to_string()).collect()).unwrap_or_default())).collect()).unwrap_or_default();
            Ok(logic)
        })();
        match result {
            Ok(mut l) => {
                self.renewables = renewable_placements(&l);
                self.nodes = own_nodes(&self.checks, self.metadata.as_ref().and_then(|m| m.get("checks")), &mut l);
                self.logic = Some(l);
                true
            }
            Err(e) => { self.logic_error = e.to_string(); false }
        }
    }

    /// Observed inventory: ({item: level}, items readable in the save, items the seed tracks).
    pub fn inventory(&self) -> (HashMap<String, i64>, HashSet<String>, HashSet<String>) {
        let tracked = self.metadata.as_ref().and_then(|m| m.get("inventory")).and_then(|v| v.as_array())
            .map(|a| a.iter().map(|r| s(&r["item"]).to_string()).collect()).unwrap_or_default();
        (self.inventory.0.clone(), self.inventory.1.clone(), tracked)
    }

    pub fn keys(&self) -> Vec<KeyRow> { self.keys.clone() }

    pub fn souls(&self) -> Vec<(String, Vec<(String, bool)>)> { soul_zones(self.metadata.as_ref(), &self.inventory.0) }

    pub fn observed_inventory(snapshot: &Snapshot, metadata: &Value) -> (HashMap<String, i64>, HashSet<String>) {
        let mut counts: HashMap<String, i64> = HashMap::new();
        let mut known = HashSet::new();
        for rule in metadata.get("inventory").and_then(|v| v.as_array()).map(|a| a.as_slice()).unwrap_or(&[]) {
            let key = as_u32(&rule["hash"]);
            let item = s(&rule["item"]).to_string();
            if let Some(v) = snapshot.bools.get(&key) {
                known.insert(item.clone());
                if *v {
                    let c = rule.get("count").and_then(|c| c.as_i64()).unwrap_or(1);
                    let e = counts.entry(item).or_insert(0);
                    *e = (*e).max(c);
                }
            }
        }
        (counts, known)
    }

    fn node(&self, gid: &str, row: Option<&Value>) -> Option<String> {
        self.nodes.get(gid).cloned().or_else(|| Self::logic_location(gid, row))
    }

    /// Logic node answering "can I do this check?".
    pub fn logic_location(gid: &str, row: Option<&Value>) -> Option<String> {
        if let Some(rest) = gid.strip_prefix("ap#") { return Some(rest.to_string()); }
        let row = row?;
        if matches!(row.get("logic").and_then(|v| v.as_str()), Some("exact" | "group" | "area")) {
            return row.get("location").and_then(|v| v.as_str()).map(String::from);
        }
        None
    }

    fn collected(&self, r: &Value, snapshot: &Snapshot) -> Option<bool> {
        let key = r.get("hash").map(as_u64).unwrap_or(0);
        match s(&r["type"]) {
            "bool64" => {
                // A chest saves "IsTreasureBoxOpen.<actor hash>" instead of its actor flag.
                if let Some(opened) = snapshot.bools.get(&chest_flag(key)) { return Some(*opened); }
                if !snapshot.bool64_complete || !self.known64.contains(&key.to_string()) { return None; }
                Some(snapshot.bool64.contains(&key))
            }
            "bool" => snapshot.bools.get(&(key as u32)).copied(),
            "any_bool" => {
                let values: Vec<Option<bool>> = r["hashes"].as_array().map(|a| a.iter().map(|h| snapshot.bools.get(&as_u32(h)).copied()).collect()).unwrap_or_default();
                if values.iter().any(|v| *v == Some(true)) { Some(true) } else if values.contains(&Some(false)) { Some(false) } else { None }
            }
            "key_count" => {
                if snapshot.ints_unknown { return None; }
                let mut opened = 0i64;
                for source in r.get("sources").and_then(|v| v.as_array()).map(|a| a.as_slice()).unwrap_or(&[]) {
                    match self.collected(source, snapshot) { None => return None, Some(b) => opened += b as i64 }
                }
                let found = snapshot.ints.get(&as_u32(&r["found"])).copied().unwrap_or(0).max(snapshot.ints.get(&as_u32(&r["held"])).copied().unwrap_or(0));
                Some(found - opened >= r["rank"].as_i64().unwrap_or(1))
            }
            _ => None,
        }
    }

    fn availability(&mut self, snapshot: &Snapshot, metadata: &Value) -> HashMap<String, String> {
        self.soul_reasons.clear();
        if !self.ensure_logic() { return HashMap::new(); }
        let (mut counts, known) = Self::observed_inventory(snapshot, metadata);
        let mut observed_counts: HashMap<String, i64> = HashMap::new();
        if let Some(Value::Object(checks)) = metadata.get("checks") {
            for row in checks.values() {
                if let Some(r) = row.get("collection").filter(|v| crate::randomizer::save_patch::truthy(v)) {
                    let item = row.get("item").map(|v| s(v).to_string()).unwrap_or_default();
                    if !item.is_empty() && self.collected(r, snapshot) == Some(true) { *observed_counts.entry(item).or_insert(0) += 1; }
                }
            }
        }
        let vanilla = metadata.get("vanilla").map(crate::randomizer::save_patch::truthy).unwrap_or(false);
        let settings = self.manifest.get("settings").cloned().unwrap_or(Value::Null);
        let solo = vanilla || (settings["full"].is_object() && settings["archipelago"].is_null());
        for (item, amount) in observed_counts {
            // Items the save has no flag of its own for (bracelets, Lens of Truth, tunics…) are
            // proven by the finished check that gave them. In Archipelago they may come from others.
            if solo || item.starts_with("Small Key (") || item.starts_with("Boss Key (") || matches!(item.as_str(), "Gold Skulltula Token" | "Heart Container" | "Piece of Heart") {
                let e = counts.entry(item).or_insert(0);
                *e = (*e).max(amount);
            }
        }
        let mut known = known;
        if solo && !known.is_empty() {
            for key in ["start_inventory_from_pool", "start_inventory"] {
                for (item, n) in settings["full"][key].as_object().into_iter().flatten() {
                    let e = counts.entry(item.clone()).or_insert(0);
                    *e = (*e).max(n.as_i64().unwrap_or(1));
                }
            }
            // Every place of the item is followed: not found there means not owned.
            let rows: Vec<&Value> = metadata.get("checks").and_then(|c| c.as_object()).map(|c| c.values().collect()).unwrap_or_default();
            let followed = |r: &Value| r.get("collection").map(crate::randomizer::save_patch::truthy).unwrap_or(false);
            let lost: HashSet<&str> = rows.iter().filter(|r| !followed(r)).map(|r| s(&r["item"])).collect();
            known.extend(rows.iter().map(|r| s(&r["item"])).filter(|i| !i.is_empty() && !lost.contains(i)).map(String::from));
        }
        let logic = self.logic.as_ref().unwrap();
        // Keys as the save counts them, exactly: a door that needs one more key is blocked.
        if !snapshot.ints_unknown {
            for (dungeon, small, boss) in dungeon_keys(metadata.get("keys"), Some(snapshot)) {
                let name = dungeon.replace('\'', "");
                if let Some((found, _)) = small {
                    let item = format!("Small Key ({name})");
                    if logic.referenced.contains(&item) { let e = counts.entry(item.clone()).or_insert(0); *e = (*e).max(found); known.insert(item); }
                }
                if let Some(b) = boss {
                    let item = format!("Boss Key ({name})");
                    if logic.referenced.contains(&item) { let e = counts.entry(item.clone()).or_insert(0); *e = (*e).max(b as i64); known.insert(item); }
                }
            }
        }
        for (buys, held) in STAND_INS {
            if held.iter().any(|h| counts.get(*h).copied().unwrap_or(0) > 0) {
                for b in buys { let e = counts.entry(b.to_string()).or_insert(0); *e = (*e).max(1); known.insert(b.to_string()); }
            } else if held.iter().any(|h| known.contains(*h)) { known.extend(buys.iter().map(|b| b.to_string())); }
        }
        let earned = earned_items(&self.renewables);
        let mut placements: HashMap<String, Option<String>> = logic.location_names().into_iter().map(|l| (l, None)).collect();
        for name in logic.virtual_.keys() { placements.insert(name.clone(), None); }
        for (k, v) in &self.renewables { placements.insert(k.clone(), v.clone()); }
        let (state, available, _) = logic.sweep(&placements, Some(logic.new_state(counts.clone())), false);
        let mut optimistic = counts.clone();
        // Only real items the save cannot tell are assumed: events, shop buys and drops come
        // from the sweep itself, so assuming them would hide what is really blocked.
        let real = |i: &String| matches!(WORLD.item_table.get(i).and_then(|e| e.get("type")).and_then(|v| v.as_str()), Some(t) if !matches!(t, "Event" | "Shop" | "Drop"));
        for item in logic.referenced.iter().filter(|i| !known.contains(*i) && !earned.contains(*i) && real(i)) {
            let e = optimistic.entry(item.clone()).or_insert(0);
            *e = (*e).max(99);
        }
        let (best, possible, _) = logic.sweep(&placements, Some(logic.new_state(optimistic)), false);
        let mut result: HashMap<String, String> = HashMap::new();
        // Catalogue names and regions: a check whose contents are junk still has its logic
        // location when its name is one (« KF Storms Grotto Chest » needs the Song of Storms).
        let named: HashMap<&str, (&str, &str)> = self.checks.iter().map(|c| (s(&c["id"]), (s(&c["name"]), s(&c["region"])))).collect();
        let reached = |st: &State, region: &str| st.reached.iter().any(|r| r.contains(region));
        if let Some(Value::Object(checks)) = metadata.get("checks") {
            for (gid, row) in checks {
                let (name, region) = named.get(gid.as_str()).copied().unwrap_or(("", ""));
                let location = self.node(gid, Some(row)).filter(|l| placements.contains_key(l))
                    .or_else(|| full_names(name).into_iter().find(|n| placements.contains_key(n)));
                let state_name = match location.as_ref() {
                    // No logic node: never shown as possible; blocked only when even its region
                    // cannot be reached with every unknown item.
                    None if !region.is_empty() && logic.regions.contains_key(region) && !reached(&best, region) => "blocked",
                    None => "unknown",
                    Some(l) if available.contains(l) => "available",
                    Some(l) if !self.nodes.contains_key(gid) && row.get("logic").and_then(|v| v.as_str()) == Some("area") => {
                        if partly_reachable(logic, &state, l) { "partial" }
                        else if !partly_reachable(logic, &best, l) { "blocked" }
                        else { "unknown" }
                    }
                    Some(l) if !possible.contains(l) => "blocked",
                    Some(_) => "unknown",
                };
                result.insert(gid.clone(), state_name.into());
            }
        }
        let nodes: HashSet<String> = placements.keys().cloned().collect();
        self.zone_access(&mut result, metadata, &nodes);
        self.soul_reasons = self.missing_souls(&placements, &counts, &known, metadata, &result);
        self.unlocks = self.find_unlocks(&placements, &counts, &known, &available, metadata, &result);
        self.inputs = Some((placements, counts));
        result
    }

    /// What each missing item would open: one sweep per item the logic uses and the player lacks.
    fn find_unlocks(&mut self, placements: &HashMap<String, Option<String>>, counts: &HashMap<String, i64>, known: &HashSet<String>,
                    available: &HashSet<String>, metadata: &Value, access: &HashMap<String, String>) -> Vec<(String, Vec<String>)> {
        let logic = self.logic.as_ref().unwrap();
        let mut sorted_counts: Vec<(&String, &i64)> = counts.iter().collect();
        sorted_counts.sort();
        let mut sorted_access: Vec<(&String, &String)> = access.iter().filter(|(_, v)| v.as_str() != "available").collect();
        sorted_access.sort();
        let key = crate::randomizer::randomizer_core::sha256_hex(format!("{sorted_counts:?}|{sorted_access:?}").as_bytes());
        if let Some((k, v)) = &self.unlock_cache { if *k == key { return v.clone(); } }
        let checks = metadata.get("checks");
        let mut by_location: HashMap<String, Vec<String>> = HashMap::new();
        for (gid, state) in access {
            if state == "available" { continue; }
            if let Some(l) = self.node(gid, checks.and_then(|c| c.get(gid.as_str()))) { by_location.entry(l).or_default().push(gid.clone()); }
        }
        let mut out: Vec<(String, Vec<String>)> = vec![];
        if !by_location.is_empty() {
            let skip = ["Gold Skulltula Token", "Piece of Heart", "Heart Container", "Piece of Heart (Treasure Chest Game)"];
            let candidates: Vec<&String> = logic.referenced.iter().filter(|i| (i.starts_with("Soul (") || WORLD.is_progression(i)) && !skip.contains(&i.as_str())
                && WORLD.item_table.get(*i).and_then(|e| e.get("type")).and_then(|v| v.as_str()) != Some("Event")
                && counts.get(*i).copied().unwrap_or(0) == 0 && (known.is_empty() || known.contains(*i) || i.starts_with("Small Key") || i.starts_with("Boss Key"))).collect();
            for item in candidates {
                let mut with = counts.clone();
                // A key ring brings every small key of its dungeon at once.
                let shown = self.asked_as(item, 1).0;
                *with.entry(item.clone()).or_insert(0) += if shown == *item { 1 } else { 10 };
                let (_, opened, _) = logic.sweep(placements, Some(logic.new_state(with)), false);
                let mut gids: Vec<String> = opened.iter().filter(|l| !available.contains(*l)).filter_map(|l| by_location.get(l)).flatten().cloned().collect();
                if gids.is_empty() { continue; }
                gids.sort();
                out.push((shown, gids));
            }
            out.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.len().cmp(&b.0.len())).then(a.0.cmp(&b.0)));
            // Bottles with different contents open the same checks: keep the plainest name.
            let mut seen: Vec<Vec<String>> = vec![];
            out.retain(|(_, g)| if seen.contains(g) { false } else { seen.push(g.clone()); true });
        }
        self.unlock_cache = Some((key, out.clone()));
        out
    }

    /// What « Tu es bloqué » judges from: where the items the seed left in place wait, what Link has, and
    /// every shuffled item there is. `owned`: each item the Archipelago server gave; the save has no flag for some
    /// (the bracelets, the Lens of Truth, the tunics…). None in a game alone.
    fn ground(&self, owned: Option<&HashMap<String, usize>>) -> Option<Ground> {
        let (placements, counts) = self.inputs.as_ref()?;
        let (mut placements, mut counts) = (placements.clone(), counts.clone());
        let label = |n: &str| crate::catalog::souls::item_of_label(n).unwrap_or_else(|| n.to_string());
        let shuffled: HashSet<&str> = self.checks.iter().filter(|c| c["randomized"].as_bool() == Some(true)).map(|c| s(&c["id"])).collect();
        let mut exist: HashSet<String> = self.metadata.as_ref().and_then(|m| m["checks"].as_object()).into_iter().flatten()
            .filter(|(g, _)| shuffled.contains(g.as_str())).map(|(_, r)| label(s(&r["item"]))).collect();
        exist.extend(self.manifest["settings"]["archipelago"]["remote"].as_array().into_iter().flatten().map(|r| label(s(&r["item"]))));
        let mut given: HashMap<String, i64> = HashMap::new();
        for (name, n) in owned.into_iter().flatten() {
            // A key ring brings every small key of its dungeon at once.
            let (item, n) = match name.strip_prefix("Small Key Ring (") { Some(d) => (format!("Small Key ({d}"), 10), None => (label(name), *n as i64) };
            *given.entry(item).or_insert(0) += n;
        }
        for c in self.checks.iter().filter(|c| c["randomized"].as_bool() != Some(true) && !self.ghosts.contains(s(&c["id"]))) {
            let (gid, row) = (s(&c["id"]), self.meta_check(s(&c["id"])));
            let Some(place) = self.place(gid, s(&c["name"]), &placements) else { continue };
            let item = row.map(|r| s(&r["item"]).to_string()).filter(|i| !i.is_empty()).or_else(|| WORLD.vanilla_item(&place)).unwrap_or_default();
            if !WORLD.is_progression(&item) { continue; }
            // Taken already, or still there to take. Where the save does not tell, both come to the same.
            if self.automatic.contains(gid) { if owned.is_some() { *given.entry(item.clone()).or_insert(0) += 1; } }
            else if let Some(p) = placements.get_mut(&place).filter(|p| p.is_none()) { *p = Some(item); }
        }
        for (item, n) in given { let e = counts.entry(item).or_insert(0); *e = (*e).max(n); }
        Some(Ground { placements, counts, exist })
    }

    /// The logic's place for a check, by its own line or by its name.
    fn place(&self, gid: &str, name: &str, placements: &HashMap<String, Option<String>>) -> Option<String> {
        self.node(gid, self.meta_check(gid)).filter(|l| placements.contains_key(l)).or_else(|| full_names(name).into_iter().find(|n| placements.contains_key(n)))
    }

    /// The checks of `left` that can be done (in part is enough), and whether Ganon can be beaten.
    fn open_with(&self, left: &[&str], ground: &Ground, counts: HashMap<String, i64>) -> Option<(HashSet<String>, bool)> {
        let logic = self.logic.as_ref()?;
        let (state, places, _) = logic.sweep(&ground.placements, Some(logic.new_state(counts)), false);
        let open = left.iter().filter(|g| self.node(g, self.meta_check(g)).is_some_and(|l| places.contains(&l) || logic.virtual_.contains_key(&l) && partly_reachable(logic, &state, &l))).map(|g| g.to_string()).collect();
        Some((open, places.contains("Ganon")))
    }

    /// The checks of `left` that can be done now.
    pub fn open_now(&self, left: &[&str], owned: Option<&HashMap<String, usize>>) -> HashSet<String> {
        self.ground(owned).and_then(|g| self.open_with(left, &g, g.counts.clone())).map(|o| o.0).unwrap_or_default()
    }

    /// Whether none of the checks `left` can be done while Ganon cannot be beaten: then, how many of them the
    /// logic cannot judge.
    pub fn dead_end(&self, left: &[&str], owned: Option<&HashMap<String, usize>>) -> Option<usize> {
        if left.is_empty() || self.goal || !self.logic_error.is_empty() { return None; }
        let ground = self.ground(owned)?;
        let (open, winnable) = self.open_with(left, &ground, ground.counts.clone())?;
        if winnable || !open.is_empty() { return None; }
        let judged = |g: &str| self.node(g, self.meta_check(g)).is_some_and(|l| ground.placements.contains_key(&l));
        // Without the server's list, « unknown » may hang on an item the save says nothing of.
        Some(left.iter().filter(|g| self.access.get(**g).is_none_or(|a| a != "blocked") && (owned.is_none() || !judged(g))).count())
    }

    /// The one item that would open the most checks of `left`: (item, how many of it Link would then have,
    /// checks). Unlike `unlocks`, one more of an item he has counts too (the Longshot, a second small
    /// key). None when no item alone opens anything.
    pub fn best_missing(&self, left: &[&str], owned: Option<&HashMap<String, usize>>) -> Option<(String, i64, usize)> {
        let (logic, ground) = (self.logic.as_ref()?, self.ground(owned)?);
        let kind = |i: &str| WORLD.item_table.get(i).and_then(|e| e.get("type")).and_then(|v| v.as_str()).unwrap_or("");
        let mut best: Option<(String, i64, usize)> = None;
        for item in logic.referenced.iter().filter(|i| i.starts_with("Soul (") || WORLD.is_progression(i) && !matches!(kind(i), "Event" | "Shop" | "Drop" | "")) {
            if matches!(item.as_str(), "Gold Skulltula Token" | "Heart Container") || item.starts_with("Piece of Heart") { continue; }
            let shown = self.asked_as(item, 1).0;
            if !ground.exist.contains(&shown) { continue; }
            let mut with = ground.counts.clone();
            let had = with.entry(item.clone()).or_insert(0);
            *had += if shown == *item { 1 } else { 10 };
            let level = if shown == *item { *had } else { 1 };
            let n = self.open_with(left, &ground, with)?.0.len();
            // Same count: the plainest name, as in `unlocks`.
            if n > 0 && best.as_ref().is_none_or(|b| (std::cmp::Reverse(n), shown.len(), &shown) < (std::cmp::Reverse(b.2), b.0.len(), &b.0)) { best = Some((shown, level, n)); }
        }
        best
    }

    /// One way to open a check: the items still missing, as few as possible, with how many of each.
    /// None when the logic does not know the place, or cannot open it with items alone.
    pub fn requirements(&self, gid: &str) -> Option<Vec<(String, i64)>> {
        let (placements, counts) = self.inputs.as_ref()?;
        let logic = self.logic.as_ref()?;
        let name = self.checks.iter().find(|c| s(&c["id"]) == gid).map(|c| s(&c["name"])).unwrap_or("");
        let place = self.node(gid, self.meta_check(gid)).filter(|l| placements.contains_key(l))
            .or_else(|| full_names(name).into_iter().find(|n| placements.contains_key(n)))?;
        let kind = |i: &str| WORLD.item_table.get(i).and_then(|e| e.get("type")).and_then(|v| v.as_str()).unwrap_or("");
        let most = |i: &str| match i { "Gold Skulltula Token" => 100, "Piece of Heart" => 80, _ if i.starts_with("Small Key (") => 10, _ => 4 };
        // Tried out first to last: what is long to collect goes first, so that a shorter way is kept.
        let rank = |i: &str| match i { "Gold Skulltula Token" | "Piece of Heart" | "Heart Container" => 0, _ if i.contains("Medallion") || i.starts_with("Soul (") => 1, _ if i.contains("Key") => 2,
            "Kokiri Sword" | "Deku Shield" | "Slingshot" | "Progressive Slingshot" | "Ocarina" | "Progressive Ocarina" => 4, _ => 3 };
        let mut need: Vec<(String, i64)> = logic.referenced.iter().filter(|i| i.starts_with("Soul (") || WORLD.is_progression(i) && !matches!(kind(i), "Event" | "Shop" | "Drop" | ""))
            .map(|i| (i.clone(), most(i))).collect();
        need.sort_by(|a, b| rank(&a.0).cmp(&rank(&b.0)).then(a.0.cmp(&b.0)));
        let opens = |extra: &[(String, i64)]| -> bool {
            let mut with = counts.clone();
            for (i, n) in extra { *with.entry(i.clone()).or_insert(0) += n; }
            logic.sweep(placements, Some(logic.new_state(with)), false).1.contains(&place)
        };
        if !opens(&need) { return None; }
        let mut size = need.len().div_ceil(2).max(1);
        loop {
            let mut at = 0;
            while at < need.len() {
                let mut less = need.clone();
                less.drain(at..(at + size).min(need.len()));
                if opens(&less) { need = less; } else { at += size; }
            }
            if size == 1 { break; }
            size = size.div_ceil(2);
        }
        for k in 0..need.len() {
            let (mut low, mut high) = (1, need[k].1);
            while low < high {
                let mid = (low + high) / 2;
                need[k].1 = mid;
                if opens(&need) { high = mid; } else { low = mid + 1; }
            }
            need[k].1 = low;
        }
        need.reverse();
        Some(need)
    }

    /// The checks not done that these items would open together, on top of what the save holds.
    /// None when the logic does not know yet.
    pub fn opened_by(&self, items: &[String]) -> Option<Vec<String>> {
        let (placements, counts) = self.inputs.as_ref()?;
        let logic = self.logic.as_ref()?;
        let mut with = counts.clone();
        for item in items {
            // A key ring brings every small key of its dungeon at once.
            match item.strip_prefix("Small Key Ring (") { Some(d) => *with.entry(format!("Small Key ({d}")).or_insert(0) += 10, None => *with.entry(item.clone()).or_insert(0) += 1 }
        }
        for (buys, held) in STAND_INS {
            if held.iter().any(|h| with.get(*h).copied().unwrap_or(0) > 0) { for b in buys { let e = with.entry(b.to_string()).or_insert(0); *e = (*e).max(1); } }
        }
        let open = logic.sweep(placements, Some(logic.new_state(with)), false).1;
        let done = self.completed();
        Some(self.access.iter().filter(|(g, state)| state.as_str() != "available" && !done.contains(*g) && self.node(g, self.meta_check(g)).is_some_and(|l| open.contains(&l))).map(|(g, _)| g.clone()).collect())
    }

    /// What a requirement is called in this seed: the small keys of a dungeon with a key ring are that ring.
    pub fn asked_as(&self, item: &str, count: i64) -> (String, i64) {
        let rows = self.metadata.as_ref().and_then(|m| m.get("keys")).and_then(|v| v.as_array());
        let ring = item.strip_prefix("Small Key (").and_then(|x| x.strip_suffix(')')).filter(|d| rows.into_iter().flatten()
            .any(|r| s(&r["dungeon"]) == *d && r["small"].get("ring").is_some_and(|x| !x.is_null() && as_u32(x) != 0)));
        match ring { Some(d) => (format!("Small Key Ring ({d})"), 1), None => (item.to_string(), count) }
    }

    /// Regions the logic reaches with the observed inventory, per age (developer check).
    pub fn debug_regions(&mut self) -> Vec<(String, Vec<String>)> {
        if !self.ensure_logic() { return vec![]; }
        let logic = self.logic.as_ref().unwrap();
        let mut placements: HashMap<String, Option<String>> = logic.location_names().into_iter().map(|l| (l, None)).collect();
        for name in logic.virtual_.keys() { placements.insert(name.clone(), None); }
        for (k, v) in &self.renewables { placements.insert(k.clone(), v.clone()); }
        let (state, _, _) = logic.sweep(&placements, Some(logic.new_state(self.inventory.0.clone())), false);
        let mut ev: Vec<String> = state.counts.iter().filter(|(_, n)| **n > 0).map(|(k, n)| format!("{k}={n}")).collect();
        ev.sort();
        let unk: Vec<String> = logic.referenced.iter().filter(|i| !self.inventory.1.contains(*i)).cloned().collect();
        vec![("unknown-items".into(), unk), ("child".into(), state.reached[0].iter().cloned().collect()), ("adult".into(), state.reached[1].iter().cloned().collect()), ("counts".into(), ev)]
    }

    /// The whole game played with the tracker's (newest) rules, every item where the seed put it
    /// (developer check): what Link ends up with, and the seed's places that stay closed.
    pub fn debug_play(&mut self, seed: &Logic, fixed: &HashMap<String, Option<String>>, placed: &HashMap<String, String>, start: HashMap<String, i64>) -> (HashMap<String, i64>, Vec<String>) {
        let Some((logic, mut placements, nodes)) = self.play_ground(seed, fixed, &mut placed.keys()) else { return Default::default() };
        for (g, n) in &nodes { placements.insert(n.clone(), Some(placed[g].clone())); }
        let (state, found, _) = logic.sweep(&placements, Some(logic.new_state(start)), false);
        (state.counts.clone(), nodes.into_iter().filter(|(_, n)| !found.contains(n)).map(|(g, _)| g).collect())
    }

    /// What such a game starts from: the tracker's logic, what its places hold before the shuffled items
    /// (`fixed`: what the seed leaves in place), and the logic place of each check of `gids`.
    #[allow(clippy::type_complexity)]
    pub fn play_ground(&mut self, seed: &Logic, fixed: &HashMap<String, Option<String>>, gids: &mut dyn Iterator<Item = &String>) -> Option<(&Logic, HashMap<String, Option<String>>, Vec<(String, String)>)> {
        if !self.ensure_logic() { return None; }
        *self.logic.as_mut().unwrap().bundles = (*seed.bundles).clone(); // key rings
        let logic = self.logic.as_ref().unwrap();
        let mut placements: HashMap<String, Option<String>> = logic.location_names().into_iter().map(|l| (l, None)).collect();
        for (k, v) in &self.renewables { placements.insert(k.clone(), v.clone()); }
        for (k, v) in fixed.iter().filter(|(_, v)| v.is_some()) { placements.insert(k.clone(), v.clone()); }
        let nodes = gids.filter_map(|g| Some((g.clone(), self.node(g, self.meta_check(g))?))).collect();
        Some((logic, placements, nodes))
    }

    /// For every check, what decides it (developer check): its logic places, then the items without
    /// which it stays closed although Link has everything else; « ! » when even everything is not enough.
    pub fn debug_needs(&mut self) -> Vec<(String, Vec<String>, Vec<String>)> {
        if !self.ensure_logic() { return vec![]; }
        let logic = self.logic.as_ref().unwrap();
        let mut placements: HashMap<String, Option<String>> = logic.location_names().into_iter().map(|l| (l, None)).collect();
        for name in logic.virtual_.keys() { placements.insert(name.clone(), None); }
        for (k, v) in &self.renewables { placements.insert(k.clone(), v.clone()); }
        let earned = earned_items(&self.renewables);
        let real: Vec<&String> = logic.referenced.iter().filter(|i| !earned.contains(*i)).collect();
        let open = |without: Option<&String>| logic.sweep(&placements, Some(logic.new_state(real.iter().filter(|i| Some(**i) != without).map(|i| ((*i).clone(), 99)).collect())), false).1;
        let all = open(None);
        let less: Vec<(&String, HashSet<String>)> = real.iter().map(|i| (*i, open(Some(i)))).collect();
        self.checks.iter().map(|c| {
            let gid = s(&c["id"]);
            let row = self.meta_check(gid);
            let node = self.node(gid, row).filter(|l| placements.contains_key(l)).or_else(|| full_names(s(&c["name"])).into_iter().find(|n| placements.contains_key(n)));
            let Some(node) = node else { return (gid.to_string(), vec![], vec!["?".into()]) };
            let members = logic.virtual_.get(&node).cloned().unwrap_or_else(|| vec![node.clone()]);
            let needs = if !all.contains(&node) { vec!["!".into()] } else { less.iter().filter(|(_, o)| !o.contains(&node)).map(|(i, _)| i.to_string()).collect() };
            (gid.to_string(), members, needs)
        }).collect()
    }

    /// A Gold Skulltula that only shows at night (its rule asks for at_night).
    pub fn is_night(&self, gid: &str) -> bool {
        static NIGHT: once_cell::sync::Lazy<HashSet<String>> = once_cell::sync::Lazy::new(|| {
            let mut out = HashSet::new();
            for region in &WORLD.regions {
                if let Some(Value::Object(l)) = region.get("locations") {
                    for (location, rule) in l {
                        let rule = TRACKER_WORLD.remake["location_rules"].get(location).and_then(|v| v.as_str()).or(rule.as_str()).unwrap_or("");
                        if rule.contains("at_night") && WORLD.location_type(location).as_deref() == Some("GS Token") { out.insert(location.clone()); }
                    }
                }
            }
            out
        });
        match self.node(gid, self.meta_check(gid)) {
            Some(l) if l.starts_with("Tracker|") => self.logic.as_ref().and_then(|g| g.virtual_.get(&l)).map(|m| m.iter().any(|x| NIGHT.contains(x))).unwrap_or(false),
            Some(l) => NIGHT.contains(&l),
            None => false,
        }
    }

    /// Missing items and the checks each one would open, best first.
    pub fn unlocks(&self) -> Vec<(String, Vec<String>)> { self.unlocks.clone() }

    /// A remake source the logic has no node for takes its zone's access.
    fn zone_access(&self, result: &mut HashMap<String, String>, metadata: &Value, nodes: &HashSet<String>) {
        let mut zones: Vec<(Value, Vec<String>)> = vec![];
        for check in &self.checks {
            let z = check.get("zone").cloned().unwrap_or(Value::Null);
            match zones.iter_mut().find(|(k, _)| *k == z) { Some(e) => e.1.push(s(&check["id"]).to_string()), None => zones.push((z, vec![s(&check["id"]).to_string()])) }
        }
        let checks = metadata.get("checks");
        for (_, members) in zones {
            let loose: Vec<&String> = members.iter().filter(|gid| result.get(*gid).map(|s| s == "unknown").unwrap_or(false)
                && self.node(gid, checks.and_then(|c| c.get(gid.as_str()))).map(|l| !nodes.contains(&l)).unwrap_or(true)).collect();
            if loose.is_empty() { continue; }
            let known: Vec<Option<&String>> = members.iter().filter(|g| !loose.contains(g)).map(|g| result.get(g)).collect();
            // Only "blocked" is inferred from the zone: a check the logic cannot see is never
            // shown as possible.
            let set = if !known.is_empty() && known.iter().all(|s| s.map(|x| x.as_str()) == Some("blocked")) { Some("blocked") } else { None };
            if let Some(v) = set {
                let loose: Vec<String> = loose.into_iter().cloned().collect();
                for gid in loose { result.insert(gid, v.into()); }
            }
        }
    }

    fn missing_souls(&mut self, placements: &HashMap<String, Option<String>>, counts: &HashMap<String, i64>, known: &HashSet<String>,
                     metadata: &Value, access: &HashMap<String, String>) -> HashMap<String, Vec<String>> {
        let logic = self.logic.as_ref().unwrap();
        let mut souls: BTreeSet<String> = metadata.get("souls").and_then(|v| v.as_array()).map(|a| a.iter().map(|x| s(&x["item"]).to_string()).collect()).unwrap_or_default();
        souls.extend(logic.referenced.iter().filter(|i| i.starts_with("Soul (")).cloned());
        let missing: Vec<String> = souls.into_iter().filter(|x| counts.get(x).copied().unwrap_or(0) == 0 && (known.contains(x) || known.is_empty())).collect();
        if missing.is_empty() { return HashMap::new(); }
        let mut sorted_counts: Vec<(&String, &i64)> = counts.iter().collect();
        sorted_counts.sort();
        let key = format!("{sorted_counts:?}|{missing:?}");
        if let Some((k, v)) = &self.soul_cache { if *k == key { return v.clone(); } }
        let checks = metadata.get("checks");
        let mut candidates: BTreeMap<String, String> = access.iter().filter(|(_, v)| v.as_str() != "available")
            .filter_map(|(gid, _)| self.node(gid, checks.and_then(|c| c.get(gid.as_str()))).map(|l| (gid.clone(), l)))
            .filter(|(_, l)| placements.contains_key(l)).collect();
        let mut reasons: HashMap<String, Vec<String>> = HashMap::new();
        if !candidates.is_empty() {
            let reachable = |extra: &[String]| -> HashSet<String> {
                let mut with: HashMap<String, i64> = counts.clone();
                for x in extra { *with.entry(x.clone()).or_insert(0) += 1; }
                logic.sweep(placements, Some(logic.new_state(with)), false).1
            };
            let opened = reachable(&missing);
            candidates.retain(|_, l| opened.contains(l));
            if !candidates.is_empty() {
                for soul in &missing {
                    let others: Vec<String> = missing.iter().filter(|x| *x != soul).cloned().collect();
                    let still = reachable(&others);
                    for (gid, l) in &candidates {
                        if !still.contains(l) { reasons.entry(gid.clone()).or_default().push(soul.clone()); }
                    }
                }
            }
        }
        self.soul_cache = Some((key, reasons.clone()));
        reasons
    }

    /// Called off the GUI thread. Invalid reads retain the last good display.
    pub fn refresh(&mut self) -> Summary {
        let mut path = self.save_path.trim().to_string();
        let Some(metadata) = self.metadata.clone() else { return self.failure("This old seed has no tracking data. Generate a new seed.", false) };
        let vanilla = metadata.get("vanilla").map(crate::randomizer::save_patch::truthy).unwrap_or(false);
        let live_only = self.live.is_some() && vanilla;
        if path.is_empty() && !live_only {
            self.link = "none";
            return self.failure("Choose the progress.sav file of the game to track.", false);
        }
        let loaded = if path.is_empty() { Ok(empty_snapshot()) } else { (self.loader)(Path::new(&path)) };
        let mut snapshot = match loaded {
            Ok(s) => s,
            Err(e) => if live_only { empty_snapshot() } else { return self.failure(&format!("Lecture indisponible : {e}"), false) },
        };
        let marker = metadata.get("seed_marker").map(as_u32).filter(|m| *m != 0);
        if !vanilla && (marker.is_none() || snapshot.bools.get(&marker.unwrap()) != Some(&true)) {
            self.link = "other";
            return self.failure("This save is not linked to this seed. Start a new game with this seed.", true);
        }
        let mut live_digest: Option<String> = None;
        self.live_status.clear();
        if self.live.is_some() && marker.is_some() {
            live_digest = self.merge_live(&mut snapshot, marker);
        } else if self.live.is_some() && vanilla {
            live_digest = self.merge_live(&mut snapshot, None);
            if live_digest.is_none() {
                if let Some((p, snap, digest)) = self.live_other_slot.take() { path = p; snapshot = snap; live_digest = Some(digest); }
            }
            if live_digest.is_none() && snapshot.source == "memory" {
                return self.failure("No save found yet and the game is not running. Start the game, or choose progress.sav.", false);
            }
        }
        self.live_other_slot = None;
        let resolved = if path.is_empty() { crate::paths::resolve(Path::new(".")) } else { crate::paths::resolve(Path::new(&path)) };
        let token = (resolved.to_string_lossy().to_string(), snapshot.sha256.clone(), live_digest.clone());
        if Some(&token) == self.fingerprint.as_ref() {
            if let Some(g) = &self.good_summary { self.summary = g.clone(); }
            return self.summary.clone();
        }
        let mut automatic = HashSet::new();
        let mut found: HashMap<String, i64> = HashMap::new();
        if let Some(Value::Object(checks)) = metadata.get("checks") {
            for (gid, row) in checks {
                if let Some(r) = row.get("collection").filter(|v| crate::randomizer::save_patch::truthy(v)) {
                    if self.collected(r, &snapshot) == Some(true) {
                        automatic.insert(gid.clone());
                        if let Some(item) = row.get("item").and_then(|v| v.as_str()) { *found.entry(item.to_string()).or_insert(0) += 1; }
                    }
                }
            }
        }
        self.card = Some(save_card(&snapshot, &metadata, &found));
        let goal = metadata.get("goal_marker").map(as_u32).filter(|g| *g != 0).map(|g| snapshot.bools.get(&g) == Some(&true)).unwrap_or(false);
        let access = self.availability(&snapshot, &metadata);
        let inventory = Self::observed_inventory(&snapshot, &metadata);
        let keys = dungeon_keys(metadata.get("keys"), if snapshot.ints_unknown { None } else { Some(&snapshot) });
        let keys = if snapshot.ints_unknown {
            // Counters unknown (memory alone): boss keys from the flags, small keys as found = 0.
            let mut s2 = snapshot.clone(); s2.ints.clear(); dungeon_keys(metadata.get("keys"), Some(&s2))
        } else { keys };
        let mut stamp = {
            let secs = (snapshot.mtime_ns / 1_000_000_000) as i64;
            chrono::DateTime::from_timestamp(secs, 0).map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string()).unwrap_or_default()
        };
        let mut status = "Synced with the latest save".to_string();
        if live_digest.is_some() {
            stamp = chrono::Local::now().format("%H:%M:%S").to_string();
            status = format!("Real time (game memory){}", if self.live_bool64 { "" } else { " • chests at the latest save" });
        } else if !self.live_status.is_empty() {
            status += &format!(" • real time unavailable: {}", self.live_status);
        }
        if !self.logic_error.is_empty() { status += &format!(" • accessibility unavailable: {}", self.logic_error); }
        else if !metadata.get("logic").map(crate::randomizer::save_patch::truthy).unwrap_or(false) { status += " • accessibility not available for this seed"; }
        let available = access.values().filter(|v| v.as_str() == "available").count();
        let blocked = access.values().filter(|v| v.as_str() == "blocked").count();
        let unknown = self.checks.iter().filter(|c| access.get(s(&c["id"])).map(|v| v == "unknown").unwrap_or(true)).count();
        self.automatic = automatic;
        self.access = access;
        self.goal = self.goal || goal;
        self.inventory = inventory;
        self.keys = keys;
        self.fingerprint = Some(token);
        self.observed = true;
        self.source_path = path.clone();
        self.link = "linked";
        self.summary = Summary { status, save: path, updated_at: stamp, automatic: self.automatic.len(), available, blocked, unknown };
        self.good_summary = Some(self.summary.clone());
        self.summary.clone()
    }

    /// Overlay the running game's bools on the save's; None when not usable.
    fn merge_live(&mut self, snapshot: &mut Snapshot, marker: Option<u32>) -> Option<String> {
        let live = match self.live.as_mut().unwrap().snapshot() {
            Ok(l) => l,
            Err(e) => { self.live_status = e; return None; }
        };
        match marker {
            None => {
                if !live.bool64_complete {
                    self.live_status = if live.bool64_status.is_empty() { "flags of the running game not readable".into() } else { live.bool64_status.clone() };
                    return None;
                }
                if !live_matches(snapshot, &live) {
                    self.live_status = "the running game is not the followed save (title screen or another slot)".into();
                    let followed = snapshot.path.clone().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                    self.live_other_slot = self.slot_of(&live, &followed).or_else(|| self.memory_alone(&live));
                    return None;
                }
            }
            Some(m) => {
                if live.bools.get(&m) != Some(&true) {
                    self.live_status = "the running game is not this seed's".into();
                    return None;
                }
            }
        }
        for (k, v) in &live.bools { snapshot.bools.insert(*k, *v); }
        self.live_bool64 = live.bool64_complete;
        if self.live_bool64 { snapshot.bool64 = live.bool64.clone(); }
        Some(live.sha256)
    }

    fn memory_alone(&mut self, live: &LiveSnapshot) -> Option<(String, Snapshot, String)> {
        if live.bool64.is_empty() { return None; }
        let mut snap = empty_snapshot();
        snap.bools = live.bools.clone();
        snap.bool64 = live.bool64.clone();
        snap.ints_unknown = true;
        self.live_bool64 = true;
        self.live_status.clear();
        Some((String::new(), snap, live.sha256.clone()))
    }

    fn slot_of(&mut self, live: &LiveSnapshot, followed: &str) -> Option<(String, Snapshot, String)> {
        let followed = PathBuf::from(if followed.is_empty() { self.save_path.clone() } else { followed.to_string() });
        let root = followed.parent()?.parent()?.to_path_buf();
        let mut slots: Vec<PathBuf> = std::fs::read_dir(&root).ok()?.flatten().map(|e| e.path())
            .filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with("slot_")).unwrap_or(false)).map(|p| p.join("progress.sav"))
            .filter(|p| p.is_file()).collect();
        slots.sort();
        let mut best: Option<(usize, PathBuf, Snapshot)> = None;
        let followed_r = crate::paths::resolve(&followed);
        for other in slots {
            if crate::paths::resolve(&other) == followed_r { continue; }
            let Ok(candidate) = (self.loader)(&other) else { continue };
            if !live_matches(&candidate, live) { continue; }
            let count = candidate.bool64.len();
            if best.as_ref().map(|b| count > b.0).unwrap_or(true) { best = Some((count, other, candidate)); }
        }
        let (_, path, mut candidate) = best?;
        for (k, v) in &live.bools { candidate.bools.insert(*k, *v); }
        candidate.bool64 = live.bool64.clone();
        self.live_bool64 = true;
        self.live_status.clear();
        Some((path.to_string_lossy().to_string(), candidate, live.sha256.clone()))
    }

    fn failure(&mut self, message: &str, reset: bool) -> Summary {
        if reset || (!self.source_path.is_empty() && self.save_path.trim() != self.source_path) {
            self.automatic.clear();
            self.access.clear();
            self.soul_reasons.clear();
            self.unlocks.clear();
            self.inventory = (HashMap::new(), HashSet::new());
            self.goal = false;
            self.fingerprint = None;
            self.observed = false;
            self.source_path.clear();
            self.good_summary = None;
            self.summary.updated_at.clear();
            self.summary.automatic = 0; self.summary.available = 0; self.summary.blocked = 0;
            self.summary.unknown = self.checks.len();
        }
        self.summary.status = format!("{message}{}", if self.observed { " • last state kept" } else { "" });
        self.summary.clone()
    }
}

/// The running game holds the save's flags (maybe a few more since): it is that save.
pub fn live_matches(saved: &Snapshot, live: &LiveSnapshot) -> bool {
    let missing = saved.bool64.iter().filter(|k| !live.bool64.contains(k)).count();
    missing <= 2usize.max(saved.bool64.len() / 50)
}

/// A catalogue name and its dungeon prefix written out (« DT Map Chest » → « Deku Tree Map Chest »).
fn full_names(name: &str) -> Vec<String> {
    if name.is_empty() { return vec![]; }
    let mut out = vec![name.to_string()];
    const PREFIXES: [(&str, &str); 12] = [("DT ", "Deku Tree "), ("DC ", "Dodongos Cavern "), ("JB ", "Jabu Jabus Belly "), ("FoT ", "Forest Temple "),
        ("FiT ", "Fire Temple "), ("WT ", "Water Temple "), ("ShT ", "Shadow Temple "), ("SpT ", "Spirit Temple "), ("BotW ", "Bottom of the Well "),
        ("IC ", "Ice Cavern "), ("GTG ", "Gerudo Training Ground "), ("GC ", "Ganons Castle ")];
    for (short, long) in PREFIXES { if let Some(rest) = name.strip_prefix(short) { out.push(format!("{long}{rest}")); } }
    out
}

fn partly_reachable(logic: &Logic, state: &State, location: &str) -> bool {
    let members = logic.virtual_.get(location).cloned().unwrap_or_default();
    let guards: Vec<&String> = members.iter().filter(|m| m.starts_with("Souls|")).collect();
    let others: Vec<&String> = members.iter().filter(|m| !m.starts_with("Souls|")).collect();
    let aged: Vec<&String> = others.iter().copied().filter(|m| split_age_member(m).0.is_some()).collect();
    let pool = if aged.is_empty() { &others } else { &aged };
    guards.iter().all(|g| logic.accessible(state, g)) && pool.iter().any(|m| logic.accessible(state, m))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::randomizer::randomizer_core::{Settings, settings_identity, GENERATOR_VERSION, ADAPTER_VERSION, TITLE, BUILD, sha256_hex};
    use serde_json::json;

    fn make_session(base: &Path) -> TrackerSession {
        let root = base.join("seed");
        std::fs::create_dir_all(root.join("romfs")).unwrap();
        std::fs::write(root.join("romfs/resource"), b"unchanged").unwrap();
        let settings = Settings::new("auto-test");
        let ident = settings_identity(&settings).unwrap();
        let checks = json!([{"id": "chest", "name": "Chest", "region": "Kokiri"}, {"id": "future", "name": "Other chest", "region": "Kokiri"}]);
        let metadata = json!({"schema_version": 1, "seed_id": ident, "seed_marker": "100", "inventory": [],
            "known_bool64": ["10", "11"], "checks": {
                "chest": {"collection": {"type": "bool64", "hash": "10"}, "reward": "Hookshot", "item": "Progressive Hookshot", "logic": "exact", "location": "Remake|chest"},
                "future": {"collection": {"type": "bool64", "hash": "11"}, "reward": "SECRET", "item": "Bow", "logic": "exact", "location": "Remake|future"}}});
        let tracking = crate::pyjson::dumps(&metadata, Default::default());
        std::fs::write(root.join("tracking.json"), &tracking).unwrap();
        let manifest = json!({"schema_version": 1, "title_id": TITLE, "build_id": BUILD, "generator_version": GENERATOR_VERSION,
            "adapter_version": ADAPTER_VERSION, "seed_id": ident, "settings": settings.to_dict().unwrap(),
            "files": {"resource": {"size": 9, "sha256": sha256_hex(b"unchanged")}}, "tracking": {"sha256": sha256_hex(tracking.as_bytes())}});
        std::fs::write(root.join("manifest.json"), crate::pyjson::dumps(&manifest, Default::default())).unwrap();
        std::fs::write(root.join("checks.json"), crate::pyjson::dumps(&json!({"seed_id": ident, "checks": checks}), Default::default())).unwrap();
        TrackerSession::new(&root, "test", &base.join("progress.sav").to_string_lossy(), None, Some(&base.join("manual")), None).unwrap()
    }

    fn snap(flags: &[u64], marker: bool, fp: &str) -> Snapshot {
        let mut s = Snapshot { bool64_complete: true, source: "save", sha256: fp.into(), mtime_ns: 1_700_000_000_000_000_000, ..Default::default() };
        s.bools.insert(100, marker);
        s.bool64 = flags.iter().copied().collect();
        s
    }

    fn feed(session: &mut TrackerSession, s: std::result::Result<Snapshot, String>) -> Summary {
        session.loader = Box::new(move |_| s.clone());
        session.refresh()
    }

    #[test]
    fn reward_revealed_after_collection_and_rollback() {
        let t = tempdir::TempDir::new("trk").unwrap();
        let mut s = make_session(t.path());
        assert_eq!(feed(&mut s, Ok(snap(&[10], true, "one"))).automatic, 1);
        assert_eq!(s.check_state("chest").reward, "Hookshot");
        assert_eq!(s.check_state("future").reward, "");
        feed(&mut s, Ok(snap(&[], true, "older")));
        assert!(s.completed().is_empty());
        assert_eq!(s.check_state("chest").reward, "");
    }

    #[test]
    fn foreign_seed_and_transient_errors() {
        let t = tempdir::TempDir::new("trk").unwrap();
        let mut s = make_session(t.path());
        let good = feed(&mut s, Ok(snap(&[10], true, "one")));
        assert!(feed(&mut s, Err("busy".into())).status.contains("last state kept"));
        assert!(s.completed().contains("chest"));
        let again = feed(&mut s, Ok(snap(&[10], true, "one")));
        assert_eq!((again.status, again.automatic, again.updated_at), (good.status, good.automatic, good.updated_at));
        let st = feed(&mut s, Ok(snap(&[10], false, "two")));
        assert!(s.completed().is_empty());
        assert!(st.status.contains("not linked"));
    }

    #[test]
    fn shop_shelves_stand_alone() {
        // A shuffled shelf only asks to stand in its shop, whatever it sold before.
        let bugs = "Market#shop#Shop_Bottle_Bug#6";
        assert_eq!(shelf_members(bugs, "Market Potion Shop Item 2 (child)", None, true).unwrap(), ["Region|Market Potion Shop"]);
        assert_eq!(shelf_members(bugs, "Kak Potion Shop Item 2 (adult)", None, true).unwrap(), ["Adult|Region|Kak Potion Shop Front"]);
        // Left alone, it still asks for what its own article does, and no other.
        assert_eq!(shelf_members("ZoraDomain#shop#Shop_Armor_Zora#3", "ZD Shop Item 8", None, false).unwrap(), ["Adult|Region|ZD Shop", "Souls|Shelf Giant Wallet"]);
        assert_eq!(shelf_members("KokiriForest#shop#Shop_DekuStick#7", "KF Shop Item 5", None, false).unwrap(), ["Region|KF Kokiri Shop"]);
        assert!(shelf_members("KokiriForest#17067594426901953848", "KF Shop Item 5", None, true).is_none());
        // Every place named by the shelves and by the checks' own rules exists.
        let logic = Logic::new(&TRACKER_WORLD, None, HashMap::new(), HashMap::new()).unwrap();
        for (_, region, _) in SHOPS { assert!(logic.regions.contains_key(region), "{region}"); }
        let places = logic.location_names();
        for (gid, members) in TRACKER["nodes"].as_object().unwrap() {
            for m in members.as_array().unwrap() {
                let (_, m) = split_age_member(s(m));
                match m.strip_prefix("Region|") {
                    Some(r) => assert!(logic.regions.contains_key(r), "{gid}: {r}"),
                    None if m.starts_with("Souls|") => {}
                    None => assert!(places.contains(m), "{gid}: {m}"),
                }
            }
        }
    }
    #[test]
    fn grottos_follow_the_game_maps() {
        // Read in the game's maps: these grottos lie under a rock to blow up, not under a storm, and not in the open.
        let checks = json!([{"id": "KakarikoVillage#beehives#14822820938445509245", "name": "KaK Skullhouse Grotto Hive 1 (child)", "randomized": true},
            {"id": "SacredForestMeadow#1764383515296652106", "name": "SFM Bomb Grotto Chest", "randomized": true},
            {"id": "GerudoFortress#16619432200060282313", "name": "Fortress Grotto Chest (adult)", "randomized": true}]);
        let mut logic = Logic::new(&TRACKER_WORLD, None, HashMap::new(), HashMap::new()).unwrap();
        let nodes = own_nodes(checks.as_array().unwrap(), None, &mut logic);
        assert_eq!(nodes.len(), 3);
        let placements: HashMap<String, Option<String>> = logic.location_names().into_iter().chain(logic.virtual_.keys().cloned()).map(|l| (l, None)).collect();
        let opens = |items: &[&str], gid: &str| logic.sweep(&placements, Some(logic.new_state(items.iter().map(|i| (i.to_string(), 1)).collect())), false).1.contains(&nodes[gid]);
        let (hive, chest) = ("KakarikoVillage#beehives#14822820938445509245", "SacredForestMeadow#1764383515296652106");
        let base = ["Ocarina", "Boomerang", "Song of Storms", "Kokiri Sword"];
        assert!(!opens(&base, hive) && !opens(&base, chest));
        let bombs = ["Ocarina", "Boomerang", "Song of Storms", "Kokiri Sword", "Bomb Bag"];
        assert!(opens(&bombs, hive) && !opens(&bombs, chest));
        assert!(opens(&["Ocarina", "Bomb Bag", "Song of Time", "Kokiri Sword"], chest));
    }

    #[test]
    fn the_dream_is_only_shown_in_the_seeds_that_shuffle_it() {
        let mut checks = vec![json!({"id": "DreamWorld#1", "randomized": false}), json!({"id": "DreamWorld#2", "randomized": true}), json!({"id": "KokiriForest#1", "randomized": false})];
        hide_dream(&mut checks);
        assert_eq!(checks.iter().map(|c| s(&c["id"])).collect::<Vec<_>>(), ["DreamWorld#2", "KokiriForest#1"]);
    }

    #[test]
    fn an_adult_start_comes_back_without_the_sword() {
        // The pedestal takes an adult back to his childhood with or without the sword (seen in the game, 23 Dec 2026, both starts).
        let travels = |age: &str, sword: i64| {
            let mut settings = Map::new();
            settings.insert("shuffle_master_sword".into(), json!(true));
            settings.insert("open_door_of_time".into(), json!(true));
            settings.insert("open_forest".into(), json!("open"));
            settings.insert("starting_age".into(), json!(age));
            let logic = Logic::new(&TRACKER_WORLD, Some(&settings), HashMap::new(), HashMap::new()).unwrap();
            let placements = renewable_placements(&logic);
            let items = [("Ocarina", 1), ("Prelude of Light", 1), ("Master Sword", sword)];
            let held = logic.new_state(items.iter().filter(|i| i.1 > 0).map(|(i, n)| (i.to_string(), *n)).collect());
            logic.sweep(&placements, Some(held), false).0.has("Time Travel", 1)
        };
        assert!(travels("adult", 0));
        assert!(travels("adult", 1));
        assert!(travels("child", 0));
    }

    /// Seen in the remake as a child, guides of the remake for the others: what a Gold Skulltula asks for.
    #[test]
    fn skulltulas_ask_for_what_the_game_asks() {
        let logic = Logic::new(&TRACKER_WORLD, None, HashMap::new(), HashMap::new()).unwrap();
        let (stairs, lift) = ("DodongoCavern#gs#8470399761714006011", "DodongoCavern#gs#4565265801822094851");
        let node = |g: &str| TRACKER["nodes"][g].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>();
        // One Skulltula each: they used to ask for the needs of both.
        assert_eq!((node(stairs).len(), node(lift).len()), (1, 1));
        let side = "Dodongos Cavern GS Side Room Near Lower Lizalfos".to_string();
        let events = renewable_placements(&logic);
        let placements: HashMap<String, Option<String>> = logic.location_names().into_iter().map(|l| { let i = events.get(&l).cloned().flatten(); (l, i) }).collect();
        let opens = |more: &[&str], place: &String| {
            let start = ["Kokiri Sword", "Deku Shield", "Slingshot", "Progressive Strength Upgrade", "Weird Egg", "Zeldas Letter", "Soul (Gohma)", "Soul (DekuScrub)", "Soul (Skulltula)", "Soul (Skullwalltula)", "Soul (DekuBaba)",
                "Soul (Dodongo)", "Soul (Lizalfos)", "Soul (Beamos)", "Soul (Armos)"];
            logic.sweep(&placements, Some(logic.new_state(start.iter().chain(more).map(|i| (i.to_string(), 1)).collect())), false).1.contains(place)
        };
        // A child with the bracelet and the slingshot: no boomerang on the two walls, a bomb for the side room.
        assert!(opens(&[], &node(stairs)[0]) && opens(&[], &node(lift)[0]) && !opens(&[], &side));
        assert!(opens(&["Bomb Bag"], &side));
        // Chests: one past the four Poes, one that does not ask to beat Dead Hand.
        assert_eq!(node("ForestTemple#9038700938965170329"), ["Forest Temple Basement Chest"]);
        assert_eq!(node("BottomOfTheWell#6064359710907908886"), ["Bottom of the Well Invisible Chest"]);
        // Fire Temple: the remake put the compass where the map was, and the map in the lower boulder maze.
        assert_eq!(node("FireTemple#16713240760352215634"), ["Fire Temple Map Chest"]);
        assert_eq!(node("FireTemple#3688520809244472975"), ["Fire Temple Boulder Maze Lower Chest"]);
        // Jabu-Jabu: the map comes before the boomerang, the red rupee after it.
        assert_eq!(node("InsideJabuJabuBelly#14933854942830098290"), ["Region|Jabu Jabus Belly Main"]);
        assert_eq!(node("InsideJabuJabuBelly#3609242017501283521"), ["Souls|Jabu Southeast Room Reach"]);
        // The child takes the one behind the gravekeeper's hut with the boomerang.
        let hut = "Graveyard GS Wall".to_string();
        assert!(!opens(&[], &hut) && opens(&["Boomerang"], &hut));
        // Read in the game's maps: bombs or the hammer for the statue of the Shadow Temple, not the bow.
        assert_eq!(TRACKER["exit_rules"]["Shadow Temple Beyond Boat -> Shadow Temple Before Boss"], "can_blast_or_smash or shadow_temple_shortcuts");
        // The one of the wind tunnel is past the third locked door.
        assert!(TRACKER["location_rules"]["Shadow Temple GS Single Giant Pot"].as_str().unwrap().contains("at('Shadow Temple Wind Tunnel'"));
    }

    #[test]
    fn stuck_and_what_would_help() {
        let tmp = tempdir::TempDir::new("stuck").unwrap();
        let mut s = make_session(tmp.path());
        let (grotto, mido) = ("ap#KF Storms Grotto Chest", "ap#KF Midos Top Left Chest");
        let logic = Logic::new(&TRACKER_WORLD, None, HashMap::new(), HashMap::new()).unwrap();
        let events = renewable_placements(&logic);
        let placements = logic.location_names().into_iter().map(|l| { let i = events.get(&l).cloned().flatten(); (l, i) }).collect();
        s.checks = json!([{"id": grotto, "name": "KF Storms Grotto Chest", "randomized": true}, {"id": mido, "name": "KF Midos Top Left Chest", "randomized": false}]).as_array().unwrap().clone();
        s.manifest["settings"]["archipelago"] = json!({"remote": [{"item": "Song of Storms"}]});
        s.metadata = Some(json!({"checks": {grotto: {"item": "Rupees (5)"}, mido: {"item": "Rupees (5)"}}}));
        s.access = [(grotto.to_string(), "unknown".to_string())].into();
        (s.logic, s.inputs, s.logic_error) = (Some(logic), Some((placements, HashMap::new())), String::new());
        let own = |items: &[&str]| Some(items.iter().map(|i| (i.to_string(), 1usize)).collect::<HashMap<_, _>>());
        let (left, flute, both) = ([grotto], own(&["Ocarina"]), own(&["Ocarina", "Song of Storms"]));
        assert_eq!(s.dead_end(&left, flute.as_ref()), Some(0));
        assert_eq!(s.best_missing(&left, flute.as_ref()), Some(("Song of Storms".into(), 1, 1)));
        // Two items away: none alone helps.
        assert_eq!((s.dead_end(&left, own(&[]).as_ref()), s.best_missing(&left, own(&[]).as_ref())), (Some(0), None));
        // With the song, or with the song waiting where the seed left it: not stuck.
        assert_eq!(s.dead_end(&left, both.as_ref()), None);
        s.metadata.as_mut().unwrap()["checks"][mido]["item"] = json!("Song of Storms");
        assert_eq!(s.dead_end(&left, flute.as_ref()), None);
        // Nothing left, or the save alone (the check may be open).
        assert_eq!(s.dead_end(&[], flute.as_ref()), None);
        s.metadata.as_mut().unwrap()["checks"][mido]["item"] = json!("Rupees (5)");
        assert_eq!(s.dead_end(&left, None), Some(1));
    }

    #[test]
    fn pots_and_rupees_have_their_own_place() {
        let (rupee, lobby, well) = ("DeathMountainTrail#free#9972535766636368278", "ForestTemple#pots#9600596241209359414", "BottomOfTheWell#pots#2443543311722520559");
        let checks = json!([{"id": rupee, "name": "DMT Storms Grotto Rupee 1", "randomized": true}, {"id": lobby, "name": "FoT Lobby Pot 1", "randomized": true},
            {"id": well, "name": "Well Center Skulltula Pot 1", "randomized": true}]);
        let mut logic = Logic::new(&TRACKER_WORLD, None, HashMap::new(), HashMap::new()).unwrap();
        let nodes = own_nodes(checks.as_array().unwrap(), None, &mut logic);
        assert_eq!(nodes.len(), 3);
        // Story events in their place, as in a seed.
        let events = renewable_placements(&logic);
        let placements: HashMap<String, Option<String>> = logic.location_names().into_iter().chain(logic.virtual_.keys().cloned())
            .map(|l| { let i = events.get(&l).cloned().flatten(); (l, i) }).collect();
        let opens = |items: &[(&str, i64)], gid: &str| logic.sweep(&placements, Some(logic.new_state(items.iter().map(|(i, n)| (i.to_string(), *n)).collect())), false).1.contains(&nodes[gid]);
        // The only grotto of Death Mountain opens with the Song of Storms, bombs do nothing there.
        assert!(!opens(&[("Ocarina", 1), ("Bomb Bag", 1), ("Kokiri Sword", 1)], rupee));
        assert!(opens(&[("Ocarina", 1), ("Song of Storms", 1), ("Kokiri Sword", 1), ("Bomb Bag", 1)], rupee));
        // The first door of the Forest Temple is locked; the first rooms of the well are not.
        let adult = [("Ocarina", 1), ("Song of Time", 1), ("Kokiri Emerald", 1), ("Goron Ruby", 1), ("Zora Sapphire", 1), ("Master Sword", 1), ("Progressive Hookshot", 2), ("Minuet of Forest", 1),
            ("Soul (Bubble)", 1), ("Soul (Floormaster)", 1), ("Soul (Stalfos)", 1), ("Soul (Wolfos)", 1), ("Soul (DeadHand)", 1),
            // Out of Kokiri Forest, closed by default.
            ("Kokiri Sword", 1), ("Slingshot", 1), ("Deku Shield", 1), ("Soul (Gohma)", 1), ("Soul (DekuScrub)", 1), ("Soul (Skulltula)", 1), ("Soul (Skullwalltula)", 1), ("Soul (DekuBaba)", 1)];
        assert!(!opens(&adult, lobby));
        assert!(opens(&[adult.as_slice(), &[("Small Key (Forest Temple)", 1)]].concat(), lobby));
        let child = [("Song of Storms", 1), ("Lens of Truth", 1), ("Magic Meter", 1)];
        assert!(opens(&[child.as_slice(), &adult].concat(), well));
    }

    #[test]
    fn goal_and_chest_flags() {
        let t = tempdir::TempDir::new("trk").unwrap();
        let mut s = make_session(t.path());
        s.metadata.as_mut().unwrap()["goal_marker"] = json!("200");
        feed(&mut s, Ok(snap(&[10], true, "one")));
        assert!(!s.goal_reached());
        let mut won = snap(&[10], true, "won");
        won.bools.insert(200, true);
        feed(&mut s, Ok(won));
        assert!(s.goal_reached());
        feed(&mut s, Ok(snap(&[10], true, "x")));
        assert!(s.goal_reached());
        assert_eq!(s.collected(&json!({"type": "bool64", "hash": "123"}), &snap(&[10], true, "")), None);
        let flag = murmur3("IsTreasureBoxOpen.16757992849254467386");
        assert_eq!(chest_flag(16757992849254467386), flag);
    }

    #[test]
    fn rupees_come_from_the_save() {
        assert_eq!(murmur3("PlayerStatus.CurrentRupee"), CURRENT_RUPEE);
        let mut sn = snap(&[], true, "r");
        sn.ints.insert(CURRENT_RUPEE, 200);
        assert_eq!(save_card(&sn, &json!({}), &HashMap::new()).rupees, Some(200));
        sn.ints_unknown = true;
        assert_eq!(save_card(&sn, &json!({}), &HashMap::new()).rupees, None);
    }

    /// The standard game from its start: what is asked is enough, and nothing in it is useless.
    #[test]
    fn requirements_are_enough_and_needed() {
        let cat: Value = serde_json::from_str(crate::gui::tracker::BUNDLED_CATALOGUE).unwrap();
        let dir = std::env::temp_dir().join(format!("oot-need-{}", std::process::id()));
        let mut s = TrackerSession::new(&std::env::temp_dir(), "need", "x", None, Some(&dir), Some(&cat)).unwrap();
        s.loader = Box::new(|_| { let mut sn = empty_snapshot(); sn.sha256 = "n".into(); Ok(sn) });
        s.refresh();
        let id = |name: &str| s.checks.iter().find(|c| c["name"] == name).and_then(|c| c["id"].as_str()).unwrap().to_string();
        for name in ["Kak 10 Gold Skulltula Reward", "ZR Frogs Ocarina Game", "KF Storms Grotto Chest"] {
            let gid = id(name);
            assert_ne!(s.check_state(&gid).access, "available", "{name}");
            let need = s.requirements(&gid).unwrap_or_else(|| panic!("{name}: no way found"));
            println!("{name}: {need:?}");
            assert!(!need.is_empty() && need.len() < 12, "{name}: {need:?}");
            let (placements, counts) = s.inputs.clone().unwrap();
            let node = s.node(&gid, s.meta_check(&gid)).unwrap();
            let logic = s.logic.as_ref().unwrap();
            let opens = |list: &[(String, i64)]| {
                let mut with = counts.clone();
                for (i, n) in list { *with.entry(i.clone()).or_insert(0) += n; }
                logic.sweep(&placements, Some(logic.new_state(with)), false).1.contains(&node)
            };
            assert!(opens(&need), "{name}: {need:?}");
            for k in 0..need.len() { let mut less = need.clone(); less.remove(k); assert!(!opens(&less), "{name}: {} is useless", need[k].0); }
        }
        // Items received together open what they open together, and nothing for a rupee.
        let gid = id("ZR Frogs Ocarina Game");
        let all: Vec<String> = s.requirements(&gid).unwrap().into_iter().flat_map(|(i, n)| std::iter::repeat_n(i, n as usize)).collect();
        assert!(all.len() > 1 && s.opened_by(&all).unwrap().contains(&gid) && !s.opened_by(&all[1..]).unwrap().contains(&gid));
        assert!(s.opened_by(&["Rupees (20)".into()]).unwrap().is_empty());
        let need = s.requirements(&id("Kak 10 Gold Skulltula Reward")).unwrap();
        assert!(need.contains(&("Gold Skulltula Token".to_string(), 10)), "{need:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// What the game's file-select screen shows of a save (party_save_card.summarize_party_save).
#[derive(Clone, Debug, Default)]
pub struct SaveCard {
    pub counts: HashMap<String, i64>,
    pub hearts: i64,
    pub skulltulas: i64,
    /// Rupees at the latest save; None while no save was read.
    pub rupees: Option<i64>,
    pub slot: String,
}

/// Rupees in the wallet, in the save's Int table: murmur3('PlayerStatus.CurrentRupee').
pub const CURRENT_RUPEE: u32 = 0xA779_21D7;

fn save_card(snapshot: &Snapshot, metadata: &Value, found: &HashMap<String, i64>) -> SaveCard {
    let (mut counts, _) = TrackerSession::observed_inventory(snapshot, metadata);
    // Items the save names by their icon (strings table).
    let present: HashSet<&str> = snapshot.strings.values().map(|v| v.as_str()).filter(|v| !v.is_empty()).collect();
    for row in crate::tracker::icons::GRID.iter().flatten() {
        for (i, tok) in crate::tracker::icons::icon_names(row.0).iter().enumerate() {
            if present.contains(tok) { let e = counts.entry(row.0.to_string()).or_insert(0); *e = (*e).max(i as i64 + 1); }
        }
    }
    for (tok, item) in [("Item_Stone_Forest", "Kokiri Emerald"), ("Item_Stone_Fire", "Goron Ruby"), ("Item_Stone_Water", "Zora Sapphire"),
        ("Item_Medal_Forest", "Forest Medallion"), ("Item_Medal_Fire", "Fire Medallion"), ("Item_Medal_Water", "Water Medallion"), ("Item_Medal_Spirit", "Spirit Medallion"),
        ("Item_Medal_Shadow", "Shadow Medallion"), ("Item_Medal_Light", "Light Medallion"), ("Item_Medallion_Forest", "Forest Medallion"), ("Item_Medallion_Fire", "Fire Medallion"),
        ("Item_Medallion_Water", "Water Medallion"), ("Item_Medallion_Spirit", "Spirit Medallion"), ("Item_Medallion_Shadow", "Shadow Medallion"), ("Item_Medallion_Light", "Light Medallion"),
        ("Song_Lullaby", "Zeldas Lullaby"), ("Song_Epona", "Eponas Song"), ("Song_Saria", "Sarias Song"), ("Song_Sun", "Suns Song"), ("Song_Time", "Song of Time"),
        ("Song_Storms", "Song of Storms"), ("Song_Minuet", "Minuet of Forest"), ("Song_Bolero", "Bolero of Fire"), ("Song_Serenade", "Serenade of Water"),
        ("Song_Requiem", "Requiem of Spirit"), ("Song_Nocturne", "Nocturne of Shadow"), ("Song_Prelude", "Prelude of Light"),
        ("Item_Melody_Lullaby", "Zeldas Lullaby"), ("Item_Melody_EponaSong", "Eponas Song"), ("Item_Melody_SariaSong", "Sarias Song"), ("Item_Melody_SunSong", "Suns Song"),
        ("Item_Melody_TimeSong", "Song of Time"), ("Item_Melody_StormSong", "Song of Storms")] {
        if present.contains(tok) { counts.entry(item.to_string()).or_insert(1); }
    }
    let tracked: HashSet<String> = metadata.get("inventory").and_then(|v| v.as_array()).map(|a| a.iter().map(|r| s(&r["item"]).to_string()).collect()).unwrap_or_default();
    let songs: HashSet<&str> = crate::tracker::icons::SONGS.iter().map(|x| x.0).collect();
    for (item, n) in found {
        let always = matches!(item.as_str(), "Gold Skulltula Token" | "Heart Container" | "Piece of Heart");
        let key = item.replace('\'', "");
        if always || tracked.contains(item) || songs.contains(key.as_str()) || crate::tracker::icons::STONES.iter().any(|x| x.0 == key) || crate::tracker::icons::MEDALLIONS.iter().any(|x| x.0 == key) {
            let e = counts.entry(key).or_insert(0); *e = (*e).max(*n);
        }
    }
    // Names with an apostrophe in the metadata ("Zelda's Lullaby") count as the plain ones.
    let extra: Vec<(String, i64)> = counts.iter().filter(|(k, _)| k.contains('\'')).map(|(k, v)| (k.replace('\'', ""), *v)).collect();
    for (k, v) in extra { let e = counts.entry(k).or_insert(0); *e = (*e).max(v); }
    if counts.get("Rutos Letter").copied().unwrap_or(0) > 0 { counts.entry("Zeldas Letter".into()).or_insert(0); }
    let hearts = 3 + counts.get("Heart Container").copied().unwrap_or(0) + counts.get("Piece of Heart").copied().unwrap_or(0) / 4;
    let skulltulas = counts.get("Gold Skulltula Token").copied().unwrap_or(0);
    let slot = snapshot.path.as_ref().and_then(|p| p.parent()).and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let rupees = if snapshot.ints_unknown { None } else { snapshot.ints.get(&CURRENT_RUPEE).copied() };
    SaveCard { counts, hearts: hearts.min(20), skulltulas, rupees, slot }
}