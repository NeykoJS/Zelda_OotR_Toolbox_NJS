//! Enemy souls: planning part of patching/soul_adapter.py (items, map edits, logic requirements).
use crate::catalog::dungeons::FOLDER_AP_DUNGEON;
use crate::catalog::souls::{families, family_of, flag_prefix, soul_actor, soul_item};
use crate::pyv::{gs, list_of};
use anyhow::{bail, Result};
use indexmap::{IndexMap, IndexSet};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const EXCLUDED_FOLDERS: &[&str] = &["DreamWorld", "GanonCastle"];
pub const LOCATION_KEYWORDS: &[(&str, &str)] = &[("Wolfos", "Wolfos"), ("Redead", "ReDead"), ("Moblin", "Moblin"), ("Octorok", "Octorok"),
    ("Tektite", "Tektite"), ("Deku Baba", "DekuBaba"), ("Dodongo", "Dodongo"), ("Peahat", "Peahat"), ("Target in Woods", "DekuScrub")];
pub const ALWAYS_MECHANICAL: &[&str] = &["BigOcto", "DarkLink", "FlareDancer", "JabuTentacle"];

/// The soul plan (dict of plan_souls).
#[derive(Default, Clone)]
pub struct SoulPlan {
    pub mode: String,
    pub items: Vec<String>,
    pub edits: Vec<Value>,
    pub door_edits: Vec<Value>,
    pub exit_requirements: IndexMap<(String, String), BTreeSet<String>>,
    pub location_requirements: IndexMap<String, BTreeSet<String>>,
    pub per_map: IndexMap<String, Vec<String>>,
    pub families: IndexMap<String, Vec<String>>,
    pub combat_targets: IndexMap<String, Vec<String>>,
    pub combat_regions: IndexMap<String, Vec<String>>,
}

fn sv(set: &BTreeSet<String>) -> Value { json!(set.iter().collect::<Vec<_>>()) }
fn map_lists(m: &IndexMap<String, Vec<String>>) -> Value { Value::Object(m.iter().map(|(k, v)| (k.clone(), json!(v))).collect()) }

impl SoulPlan {
    /// The plan as the Python dict (sets sorted, tuple keys joined by '|', as the dev dump writes them).
    pub fn to_value(&self) -> Value {
        let exits = Value::Object(self.exit_requirements.iter().map(|((a, b), v)| (format!("{a}|{b}"), sv(v))).collect());
        let locs = Value::Object(self.location_requirements.iter().map(|(k, v)| (k.clone(), sv(v))).collect());
        if self.mode == "off" {
            return json!({"items": [], "edits": [], "door_edits": [], "exit_requirements": {}, "location_requirements": {},
                          "chest_requirements": {}, "families": {}});
        }
        json!({"items": self.items, "edits": self.edits, "door_edits": self.door_edits, "exit_requirements": exits,
               "location_requirements": locs, "per_map": map_lists(&self.per_map), "families": map_lists(&self.families),
               "mode": self.mode, "combat_targets": map_lists(&self.combat_targets), "combat_regions": map_lists(&self.combat_regions)})
    }
}

fn boss_of(family: &str) -> Option<String> { families().into_iter().find(|f| f.0 == family).and_then(|f| f.3) }

pub fn is_mechanical(enemy: &Value) -> bool {
    if enemy.get("mechanics").is_none() { return true; }
    crate::pyv::opt_truthy(enemy.get("mechanics")) || crate::pyv::opt_truthy(enemy.get("locks")) || crate::pyv::opt_truthy(enemy.get("combat"))
        || family_of(gs(enemy, "actor")).map(|f| ALWAYS_MECHANICAL.contains(&f.as_str())).unwrap_or(false)
}

type Cand<'a> = (&'a Value, String, Option<String>);

/// Keep "defeat every enemy" rooms openable without their soul. Returns (kept candidates, door edits).
pub fn resolve_room_locks<'a>(candidates: Vec<Cand<'a>>) -> (Vec<Cand<'a>>, Vec<Value>) {
    let mut candidates = candidates;
    let (mut door_flag, mut door_info): (BTreeMap<String, String>, HashMap<String, Value>);
    loop {
        let mut counters: IndexMap<String, (Vec<Value>, Vec<(usize, String)>)> = IndexMap::new();
        for (position, (enemy, key, _)) in candidates.iter().enumerate() {
            for lock in list_of(enemy, "locks") {
                let e = counters.entry(gs(lock, "counter").to_string()).or_insert_with(|| (list_of(lock, "doors").to_vec(), vec![]));
                e.1.push((position, key.clone()));
            }
        }
        let mut drop: BTreeSet<usize> = BTreeSet::new();
        door_flag = BTreeMap::new();
        door_info = HashMap::new();
        let mut ids: Vec<&String> = counters.keys().collect();
        ids.sort();
        for counter_id in ids {
            let (doors, members) = &counters[counter_id];
            let mut weight: IndexMap<&str, i64> = IndexMap::new();
            for (_, key) in members { *weight.entry(key.as_str()).or_insert(0) += 1; }
            let primary = weight.iter().min_by(|a, b| (-a.1, a.0).cmp(&(-b.1, b.0))).map(|(k, _)| k.to_string()).unwrap();
            let blocked = doors.iter().any(|door| !door["presence"].is_null()
                || door_flag.get(gs(door, "hash")).map(|f| *f != primary).unwrap_or(false));
            if blocked || doors.is_empty() {
                drop.extend(members.iter().map(|(p, _)| *p));
                continue;
            }
            drop.extend(members.iter().filter(|(_, k)| *k != primary).map(|(p, _)| *p));
            for door in doors {
                door_flag.insert(gs(door, "hash").to_string(), primary.clone());
                door_info.insert(gs(door, "hash").to_string(), door.clone());
            }
        }
        if drop.is_empty() { break; }
        candidates = candidates.into_iter().enumerate().filter(|(p, _)| !drop.contains(p)).map(|(_, c)| c).collect();
    }
    let edits = door_flag.iter().map(|(h, soul)| {
        let d = &door_info[h];
        json!({"resource": d["resource"], "index": d["index"], "actor": d["actor"], "hash": h, "soul": soul,
               "flag": format!("{}{}", flag_prefix(), soul_actor(&soul_item(soul))), "door": true})
    }).collect();
    (candidates, edits)
}

/// Soul items, map edits and logic requirements for `mode`.
pub fn plan_souls(mode: &str, enemies: &[Value], regions: &[Value]) -> Result<SoulPlan> {
    if mode == "off" { return Ok(SoulPlan { mode: "off".into(), ..Default::default() }); }
    if !["bosses", "regional", "all"].contains(&mode) { bail!("Unknown soul mode."); }
    let mut patched: IndexMap<String, BTreeSet<String>> = IndexMap::new();
    let mut per_folder: HashMap<String, IndexSet<String>> = HashMap::new();
    let mut boss_rooms: HashMap<String, String> = HashMap::new();
    let mut per_map: IndexMap<String, BTreeSet<String>> = IndexMap::new();
    let mut combat_targets: IndexMap<String, BTreeSet<String>> = IndexMap::new();
    let mut combat_regions: IndexMap<String, BTreeSet<String>> = IndexMap::new();
    let mut scripted: IndexMap<String, BTreeSet<String>> = IndexMap::new();
    let mut edits = vec![];
    let mut candidates: Vec<Cand> = vec![];
    for enemy in enemies {
        let folder = gs(enemy, "folder");
        if EXCLUDED_FOLDERS.contains(&folder) { continue; }
        let Some(family) = family_of(gs(enemy, "actor")) else { continue };
        let boss = boss_of(&family);
        if mode == "bosses" && boss.is_none() { continue; }
        let key = if mode != "regional" { family } else { format!("Region:{folder}") };
        candidates.push((enemy, key, boss));
    }
    let (candidates, door_edits) = resolve_room_locks(candidates);
    for (enemy, key, boss) in &candidates {
        let folder = gs(enemy, "folder");
        let item = soul_item(key);
        patched.entry(key.clone()).or_default().insert(folder.to_string());
        let family = family_of(gs(enemy, "actor"));
        if folder == "KokiriForest" && family.as_deref() == Some("DekuBaba") {
            for location in ["Deku Baba Sticks", "Deku Baba Nuts"] { scripted.entry(location.into()).or_default().insert(item.clone()); }
        }
        if list_of(enemy, "mechanics").iter().any(|m| m.as_str() == Some("NPC_Scrub_Deku_TargetPractice")) {
            scripted.entry("LW Target in Woods".into()).or_default().insert(item.clone());
        }
        for combat in list_of(enemy, "combat") {
            for target in list_of(combat, "targets") {
                combat_targets.entry(format!("{folder}#{}", target.as_str().unwrap_or(""))).or_default().insert(item.clone());
            }
            for region in list_of(combat, "regions") {
                combat_regions.entry(region.as_str().unwrap_or("").to_string()).or_default().insert(item.clone());
            }
        }
        if folder == "Graveyard" && family.as_deref() == Some("Keese") && crate::pyv::opt_truthy(enemy.get("locks")) {
            combat_regions.entry("Graveyard Royal Familys Tomb".into()).or_default().insert(item.clone());
        }
        if boss.is_some() && mode != "regional" {
            boss_rooms.insert(boss.clone().unwrap(), key.clone());
        } else {
            if is_mechanical(enemy) { per_folder.entry(folder.to_string()).or_default().insert(key.clone()); }
            per_map.entry(gs(enemy, "resource").to_string()).or_default().insert(key.clone());
        }
        let mut edit = json!({"resource": enemy["resource"], "index": enemy["index"], "actor": enemy["actor"],
            "hash": enemy["hash"], "soul": key, "flag": format!("{}{}", flag_prefix(), soul_actor(&item))});
        if !enemy["presence"].is_null() { edit["vanilla"] = enemy["presence"].clone(); }
        edits.push(edit);
    }
    let by_name: HashMap<&str, &Value> = {
        let mut m = HashMap::new();
        for r in regions { m.entry(gs(r, "region_name")).or_insert(r); }
        m
    };
    let mut exit_requirements: IndexMap<(String, String), BTreeSet<String>> = IndexMap::new();
    for region in regions {
        let name = gs(region, "region_name");
        let dungeon = region.get("dungeon").filter(|d| !d.is_null());
        let Some(exits) = region.get("exits").and_then(Value::as_object) else { continue };
        for target in exits.keys() {
            let Some(target_region) = by_name.get(target.as_str()) else { continue };
            let mut requirement: BTreeSet<String> = BTreeSet::new();
            let target_dungeon = target_region.get("dungeon").filter(|d| crate::pyv::truthy(d));
            if let Some(td) = target_dungeon {
                if Some(td) != dungeon {
                    for (folder, ap_dungeon) in FOLDER_AP_DUNGEON {
                        if td.as_str() == Some(*ap_dungeon) {
                            if let Some(keys) = per_folder.get(*folder) { requirement.extend(keys.iter().map(|k| soul_item(k))); }
                        }
                    }
                }
            }
            if let Some(k) = boss_rooms.get(target.as_str()) {
                if !crate::pyv::opt_truthy(region.get("is_boss_room")) { requirement.insert(soul_item(k)); }
            }
            if let Some(c) = combat_regions.get(target.as_str()) { requirement.extend(c.iter().cloned()); }
            if !requirement.is_empty() { exit_requirements.insert((name.to_string(), target.clone()), requirement); }
        }
    }
    let mut location_requirements = scripted.clone();
    for region in regions {
        if let Some(required) = combat_regions.get(gs(region, "region_name")).filter(|r| !r.is_empty()) {
            if let Some(locs) = region.get("locations").and_then(Value::as_object) {
                for location in locs.keys() { location_requirements.entry(location.clone()).or_default().extend(required.iter().cloned()); }
            }
        }
    }
    let lists = |m: IndexMap<String, BTreeSet<String>>| -> IndexMap<String, Vec<String>> { m.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect() };
    let mut items: Vec<String> = patched.keys().map(|k| soul_item(k)).collect();
    items.sort();
    Ok(SoulPlan {
        mode: mode.into(), items, edits, door_edits, exit_requirements, location_requirements,
        per_map: lists(per_map), families: lists(patched), combat_targets: lists(combat_targets), combat_regions: lists(combat_regions),
    })
}

/// Extra souls for one remake chest group (conditional chests, named enemies).
pub fn chest_requirements(plan: &SoulPlan, group: &Value, ap_locations: &[Value]) -> BTreeSet<String> {
    let mut required = BTreeSet::new();
    if plan.items.is_empty() { return required; }
    if let Some(t) = group.get("id").and_then(Value::as_str).and_then(|id| plan.combat_targets.get(id)) { required.extend(t.iter().cloned()); }
    let folder = gs(group, "folder");
    for variant in list_of(group, "variants") {
        let hash = match variant.get("hash") { None | Some(Value::Null) => "None".to_string(), Some(h) => crate::pyv::int_str(h) };
        if let Some(t) = plan.combat_targets.get(&format!("{folder}#{hash}")) { required.extend(t.iter().cloned()); }
        let spawn = variant.get("dynamic").and_then(|d| d.get("SpawnType"));
        if spawn.map(|s| crate::pyv::py_eq(s, &json!(1))).unwrap_or(false) {
            if let Some(keys) = plan.per_map.get(gs(variant, "resource")) { required.extend(keys.iter().map(|k| soul_item(k))); }
        }
    }
    let locs: Vec<&str> = ap_locations.iter().filter_map(Value::as_str).collect();
    if plan.mode != "regional" {
        for location in &locs {
            for (word, family) in LOCATION_KEYWORDS {
                if location.contains(word) && plan.families.contains_key(*family) { required.insert(soul_item(family)); }
            }
        }
    } else {
        for location in &locs {
            if LOCATION_KEYWORDS.iter().any(|(w, _)| location.contains(w)) {
                let key = format!("Region:{folder}");
                if plan.families.contains_key(&key) { required.insert(soul_item(&key)); }
            }
        }
    }
    required
}
