//! Seed generation (randomizer_core.generate / _build_full).
use crate::catalog::{keys, songs, tokens, traps};
use crate::formats::byml::{self, After, Before, Change, PathKey};
use crate::game::gamefs::GameFs;
use crate::game::item_forms;
use crate::game::remake_world::Maps;
use crate::patching::event_info::{self, Charts};
use crate::patching::event_patch::{add_collection_markers, patch_event_params, ParamValue};
use crate::patching::item_build::{self, add_saved_flags, Files, NewFiles};
use crate::patching::{progressive, qol_patches, song_adapter};
use crate::randomizer::randomizer_core::{settings_identity, Settings};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub type Report<'a> = &'a dyn Fn(&str);

pub fn sha256(b: &[u8]) -> String { use sha2::{Digest, Sha256}; hex::encode(Sha256::digest(b)) }

pub fn messages(game: &GameFs) -> Vec<String> {
    game.members.keys().filter(|m| m.starts_with("Mals/") && m.contains(".Product.110.")).cloned().collect()
}

pub fn event_paths(game: &GameFs, stem: &str) -> Vec<String> {
    [format!("Event/EventFlow/{stem}.bfevfl.zs"), format!("Event/EventFlow/{stem}.110.bfevfl.zs")].into_iter().filter(|p| game.has(p)).collect()
}

fn s(v: &Value) -> &str { v.as_str().unwrap_or("") }
fn arr(v: &Value) -> &[Value] { v.as_array().map(|a| a.as_slice()).unwrap_or(&[]) }
fn has_key(v: &Value, k: &str) -> bool { v.as_object().map(|o| o.contains_key(k)).unwrap_or(false) }

fn path_keys(path: &[Value]) -> Vec<PathKey> {
    path.iter().map(|p| match p { Value::Number(n) => PathKey::Index(n.as_u64().unwrap_or(0) as usize), other => PathKey::Key(s(other).to_string()) }).collect()
}
fn before_of(v: &Value) -> Before {
    match v { Value::Null => Before::Absent, Value::Bool(b) => Before::Bool(*b), other => Before::Str(s(other).to_string()) }
}

/// Fire Arrows (LH Sun): actor that replaces the pickup, or None.
fn fire_arrow_actor(placements: &[Value]) -> Option<String> {
    for p in placements {
        if s(&p["before"]) == "Obj_Arrow_Fire" && s(&p["source"]) == "quest" {
            let after = s(&p["after"]);
            return if !after.is_empty() && after != "Obj_Arrow_Fire" { Some(after.to_string()) } else { None };
        }
    }
    None
}

/// Dm_LakeHrl_0030 with its Obj_Arrow_Fire[Item] actor renamed actor[Item] (patching/fire_arrows.py).
fn retarget_fire_cutscene(raw: &[u8], actor: &str) -> Result<Vec<u8>> {
    if actor.is_empty() || actor == "Obj_Arrow_Fire" { return Ok(raw.to_vec()); }
    let mut flow = crate::evfl::parse_flow(raw)?;
    let chart = flow.flowchart.as_mut().ok_or_else(|| anyhow!("flowchart"))?;
    let found: Vec<usize> = chart.actors.iter().enumerate().filter(|(_, a)| a.name == "Obj_Arrow_Fire" && a.sub_name == "Item").map(|(i, _)| i).collect();
    if found.len() != 1 { bail!("Fire Arrow cutscene actor not found."); }
    if chart.actors.iter().any(|a| a.name == actor && a.sub_name == "Item") { bail!("Fire Arrow cutscene already retargeted."); }
    chart.actors[found[0]].name = actor.to_string();
    let result = flow.write()?;
    crate::evfl::parse_flow(&result)?;
    Ok(result)
}

fn reward_of(p: &Value) -> Result<String> {
    let actor = if has_key(p, "reward_actor") { s(&p["reward_actor"]) } else { s(&p["after"]) };
    if item_forms::is_derived(actor) { item_forms::canonical_of(actor) } else { Ok(actor.to_string()) }
}

/// Plan and compose the complete randomizer. Returns (plan, modified, new).
pub fn build_full(game: &GameFs, settings: &Settings, raw_maps: &mut BTreeMap<String, Vec<u8>>, sources: &mut BTreeMap<String, String>,
                  report: Report) -> Result<(Value, Files, NewFiles)> {
    let full_options = settings.full.as_ref().ok_or_else(|| anyhow!("full options"))?;
    let identity = settings_identity(settings)?;
    let dec = |p: &str| game.read_plain(p);
    report("Reading the remake logic…");
    let world = &*crate::logic::world::WORLD;
    let (maps, groups, enemies, extra) = game.unlogged(|| crate::game::extra_sources::scan_world(game, report))?;
    let mut plan = if let Some(ap) = &settings.archipelago {
        use crate::archipelago::bridge;
        let patch = Value::Object(ap.clone());
        if patch["game_build"] != crate::randomizer::randomizer_core::BUILD || patch["world"].as_str() != Some(world.fingerprint().as_str())
            || patch["scan"].as_str() != Some(bridge::scan_fingerprint(&groups, &enemies, &extra).as_str()) {
            if std::env::var("OOT_AP_DEBUG").is_ok() { eprintln!("build {} world {} scan {}", patch["game_build"], world.fingerprint(), bridge::scan_fingerprint(&groups, &enemies, &extra)); }
            bail!("This Archipelago patch was generated with an apworld built from another game or another version of the application: rebuild the apworld and generate again.");
        }
        report("Applying the Archipelago placements…");
        let starting: Vec<String> = patch.get("precollected").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        let mut plan = crate::randomizer::full_randomizer::plan_assigned(world, full_options, &groups, &enemies, s(&patch["seed_key"]),
            &bridge::assigned_items(&patch), settings.open_forest, Some(&extra), &bridge::foreign_labels(&patch), &starting, report)?;
        plan["archipelago"] = json!({"starting": plan["starting"].clone(), "seed_name": patch.get("seed_name").cloned().unwrap_or(Value::Null),
            "slot_name": patch.get("slot_name").cloned().unwrap_or(Value::Null), "player": patch.get("player").cloned().unwrap_or(Value::Null),
            "location_ids": patch.get("location_ids").cloned().unwrap_or(json!({})), "remote": patch["remote"].clone(), "spheres": bridge::patch_spheres(&patch)});
        plan
    } else {
        report("Glitchless placement and independent check…");
        crate::randomizer::full_randomizer::plan(world, full_options, &groups, &enemies, &identity, settings.open_forest, Some(&extra), report)?
    };
    // Repeatable sources (pots, bushes, shops…).
    let mut repeatables = crate::patching::repeatable::prepare_repeatables(&mut plan, &maps)?;
    let repeatable_actors: BTreeSet<String> = repeatables.iter().map(|r| s(&r["actor"]).to_string()).collect();
    plan["repeatables"] = json!(repeatables);
    for record in &repeatables {
        let id = s(&record["id"]).to_string();
        plan["matches"][&id]["tracking_flag"] = record["flag"].clone();
        if let Some(rows) = plan["spoiler"].as_array_mut() {
            for row in rows.iter_mut() {
                if row["id"].as_str() == Some(id.as_str()) {
                    let actor = row["actor"].clone();
                    row["reward_actor"] = actor;
                    row["actor"] = record["actor"].clone();
                }
            }
        }
    }
    let mut changes: BTreeMap<String, Vec<Change>> = BTreeMap::new();
    let mut event_changes: BTreeMap<String, Vec<(String, String, ParamValue, ParamValue)>> = BTreeMap::new();
    let mut lifts: BTreeMap<String, Vec<(usize, f64)>> = BTreeMap::new();
    let natives: Vec<Value> = arr(&plan["progressive"]["natives"]).to_vec();
    let placements: Vec<Value> = arr(&plan["placements"]).to_vec();
    for placement in placements.iter().chain(natives.iter()) {
        let unchanged = placement["after"] == placement["before"];
        for patch in arr(&placement["patches"]) {
            let resource = s(&patch["resource"]).to_string();
            if has_key(patch, "after") {
                event_changes.entry(resource).or_default().push((s(&patch["event"]).into(), s(&patch["param"]).into(),
                    ParamValue::from_json(&patch["before"]), ParamValue::from_json(&patch["after"])));
            } else if unchanged {
                continue;
            } else if has_key(patch, "event") {
                event_changes.entry(resource).or_default().push((s(&patch["event"]).into(), s(&patch["param"]).into(),
                    ParamValue::from_json(&patch["before"]), ParamValue::from_json(&placement["after"])));
            } else {
                let path = arr(&patch["path"]);
                let after = s(&placement["after"]).to_string();
                changes.entry(resource.clone()).or_default().push(Change { path: path_keys(path), before: before_of(&patch["before"]), after: After::Str(after.clone()) });
                if path.last().map(|p| s(p) == "Gyaml").unwrap_or(false) {
                    let index = path[1].as_u64().unwrap_or(0) as usize;
                    let height = item_forms::ground_lift(s(&patch["before"]), &after)?;
                    if height != 0.0 {
                        let l = lifts.entry(resource.clone()).or_default();
                        match l.iter_mut().find(|(i, _)| *i == index) { Some(x) => x.1 = height, None => l.push((index, height)) }
                    }
                    let scale = item_forms::world_scale(&after)?;
                    if scale != 1.0 {
                        if has_key(&maps[&resource].root["Actors"][index], "Scale") { bail!("Freestanding spot already scaled: {resource}"); }
                        let mut p = path_keys(&path[..path.len() - 1]);
                        p.push(PathKey::Key("Scale".into()));
                        changes.entry(resource.clone()).or_default().push(Change { path: p, before: Before::Absent, after: After::Floats(vec![scale as f32; 3]) });
                    }
                }
            }
        }
    }
    let soul_edits: Vec<Value> = arr(&plan["souls"]["edits"]).iter().chain(arr(&plan["souls"]["door_edits"]).iter()).cloned().collect();
    for (resource, edits) in crate::patching::soul_files::presence_changes(&soul_edits, &maps)? { changes.entry(resource).or_default().extend(edits); }
    for (resource, edits) in &changes {
        report(&format!("Composition : {}", resource.rsplit('/').next().unwrap()));
        let map = maps.get(resource).ok_or_else(|| anyhow!("map not scanned: {resource}"))?;
        if !raw_maps.contains_key(resource) { sources.insert(resource.clone(), sha256(&map.compressed)); }
        let current = raw_maps.get(resource).cloned().unwrap_or_else(|| map.raw.clone());
        let patched = byml::patch_strings(&current, edits)?;
        raw_maps.insert(resource.clone(), byml::lift_actors(&patched, lifts.get(resource).map(|v| v.as_slice()).unwrap_or(&[]))?);
    }
    crate::patching::repeatable::patch_repeatable_sources(&repeatables, &maps, raw_maps)?;
    let mut modified = Files::new();
    let mut new = NewFiles::new();
    if full_options.get("shuffle_master_sword").map(crate::pyv::truthy).unwrap_or(false) {
        let (m, n) = crate::patching::master_sword_item::build_files(&|p: &str| dec(p))?;
        modified.extend(m);
        new.extend(n);
    }
    let soul_items: Vec<String> = arr(&plan["souls"]["items"]).iter().map(|v| s(v).to_string()).collect();
    if !soul_items.is_empty() {
        report("Building souls: items, tables, flags and texts…");
        let msgs = messages(game);
        if msgs.is_empty() { bail!("Message archives not found: soul names cannot be shown."); }
        let snapshot = modified.clone();
        let read = |p: &str| -> Result<Vec<u8>> { match snapshot.get(p) { Some(r) => Ok(r.clone()), None => dec(p) } };
        let (m, n) = crate::patching::soul_files::build_soul_files(&read, &soul_items, &msgs)?;
        modified.extend(m);
        new.extend(n);
        let raw = match modified.get(item_build::GAMEDATA) { Some(r) => r.clone(), None => dec(item_build::GAMEDATA)? };
        modified.insert(item_build::GAMEDATA.into(), crate::patching::soul_files::add_soul_expressions(&raw, arr(&plan["souls"]["edits"]))?);
    }
    // Dungeon-specific keys.
    let mut key_items = BTreeSet::new();
    for p in &placements { if keys::is_key_actor(&reward_of(p)?) { key_items.insert(s(&p["item"]).to_string()); } }
    if let Some(remote) = settings.archipelago.as_ref().and_then(|a| a.get("remote")).and_then(|r| r.as_array()) {
        key_items.extend(crate::patching::ap_mailbox::key_items(&crate::patching::ap_mailbox::records(remote)?));
    }
    let key_records = crate::patching::key_adapter::key_records(&key_items)?;
    plan["key_items"] = json!(key_records);
    if !key_records.is_empty() {
        report("Building dungeon-specific items (key rings, boss keys, maps, compasses)…");
        let msgs = messages(game);
        let snapshot = modified.clone();
        let read = |p: &str| -> Result<Vec<u8>> { match snapshot.get(p) { Some(r) => Ok(r.clone()), None => dec(p) } };
        use crate::patching::key_adapter as ka;
        ka::check_dungeon_data(&read(crate::patching::item_build::GAMEDATA)?, &key_records)?;
        let (m, n) = ka::build_key_files(&read, &key_records, &msgs)?;
        ka::check_got_flags(&m[crate::patching::item_build::GAMEDATA], &key_records)?;
        modified.extend(m);
        new.extend(n);
    }
    // Items of other Archipelago players: the medallion with the logo, named for them.
    if let Some(ap) = &settings.archipelago {
        let placed: BTreeSet<String> = placements.iter().map(|p| s(&p["item"]).to_string()).collect();
        let ap_items: BTreeMap<String, (String, String)> = crate::archipelago::bridge::foreign_items(&Value::Object(ap.clone()))
            .into_iter().filter(|(k, _)| placed.contains(k)).collect();
        if !ap_items.is_empty() {
            report(&format!("Building {} Archipelago items (medallion with the logo, names)…", ap_items.len()));
            let msgs = messages(game);
            let snapshot = modified.clone();
            let read = |p: &str| -> Result<Vec<u8>> { match snapshot.get(p) { Some(r) => Ok(r.clone()), None => dec(p) } };
            let (m, n) = crate::patching::ap_item::build_ap_files(&read, &ap_items, &msgs)?;
            modified.extend(m);
            new.extend(n);
        }
    }
    // Fake traps.
    let trap_list = crate::patching::fake_traps::placed_traps(&placements)?;
    if !trap_list.is_empty() {
        plan["fake_traps"] = json!(crate::patching::fake_traps::trap_records(&trap_list)?);
        report(&format!("Building {} fake item traps…", trap_list.len()));
        let msgs = messages(game);
        let snapshot = modified.clone();
        let read = |p: &str| -> Result<Vec<u8>> { match snapshot.get(p) { Some(r) => Ok(r.clone()), None => dec(p) } };
        let (m, n) = crate::patching::fake_traps::build_trap_files(&read, &trap_list, &msgs)?;
        modified.extend(m);
        new.extend(n);
    }
    // Progressive tokens.
    let mut token_set: BTreeSet<String> = plan["progressive"]["tokens"].as_object().map(|o| o.values().map(|v| s(v).to_string()).collect()).unwrap_or_default();
    for n in &natives { token_set.insert(s(&n["token"]).to_string()); }
    let token_list: Vec<String> = token_set.into_iter().collect();
    plan["progressive"]["actors"] = json!(token_list);
    let msgs = messages(game);
    if !token_list.is_empty() {
        report(&format!("Building {} progressive items (next level once found)…", token_list.len()));
        let snapshot = modified.clone();
        let read = |p: &str| -> Result<Vec<u8>> { match snapshot.get(p) { Some(r) => Ok(r.clone()), None => dec(p) } };
        let (m, n) = progressive::build_token_files(&read, &token_list, &msgs)?;
        modified.extend(m);
        new.extend(n);
    }
    for (resource, edits) in &event_changes {
        report(&format!("Event: {}", resource.rsplit('/').next().unwrap()));
        modified.insert(resource.clone(), patch_event_params(&dec(resource)?, edits)?);
    }
    if let Some(fire) = fire_arrow_actor(&placements) {
        const FLOW: &str = "Event/EventFlow/Dm_LakeHrl_0030.bfevfl.zs";
        let raw = match modified.get(FLOW) { Some(r) => r.clone(), None => dec(FLOW)? };
        modified.insert(FLOW.into(), retarget_fire_cutscene(&raw, &fire)?);
        plan["fire_arrow_cutscene"] = json!({"flow": FLOW, "actor": fire});
    }
    if event_changes.contains_key(qol_patches::SARIA_GIFT_FLOW) {
        let (b, _) = qol_patches::saria_add_before_display(&modified[qol_patches::SARIA_GIFT_FLOW])?;
        modified.insert(qol_patches::SARIA_GIFT_FLOW.into(), b);
    }
    // Collection markers.
    let mut markers: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut saved_flags: BTreeMap<String, bool> = BTreeMap::new();
    let shuffled_ids: BTreeSet<String> = placements.iter().map(|p| s(&p["id"]).to_string()).collect();
    let match_ids: Vec<String> = { let mut v: Vec<String> = plan["matches"].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default(); v.sort(); v };
    for gid in &match_ids {
        let entry = plan["matches"][gid].clone();
        let event_variants: Vec<&Value> = arr(&entry["variants"]).iter().filter(|v| has_key(v, "event")).collect();
        if event_variants.is_empty() { continue; }
        if s(&entry["source"]) == "song" && !shuffled_ids.contains(gid) { continue; }
        if !entry["native_flag"].is_null() && crate::pyv::truthy(&entry["native_flag"]) {
            plan["matches"][gid]["tracking_flag"] = entry["native_flag"].clone();
            continue;
        }
        let flag = format!("RandoCheck.{}.{gid}", &identity[..16]);
        plan["matches"][gid]["tracking_flag"] = json!(flag);
        saved_flags.insert(flag.clone(), false);
        for variant in event_variants {
            let m = markers.entry(s(&variant["resource"]).to_string()).or_default();
            if let Some(old) = m.get(s(&variant["event"])) { if *old != flag { bail!("Two checks share the same collection event."); } }
            m.insert(s(&variant["event"]).to_string(), flag.clone());
        }
    }
    let mut collection = Map::new();
    for (resource, events) in &markers {
        let raw = match modified.get(resource) { Some(r) => r.clone(), None => dec(resource)? };
        let (b, records) = add_collection_markers(&raw, events)?;
        modified.insert(resource.clone(), b);
        collection.insert(resource.clone(), Value::Array(records));
    }
    plan["collection_markers"] = Value::Object(collection);
    // Songs.
    let mut song_inputs = vec![];
    for p in &placements {
        if s(&p["form"]) != "event" { continue; }
        song_inputs.push(song_adapter::SongInput { source: s(&p["source"]).into(), ap: arr(&p["ap_locations"]).iter().map(|x| s(x).to_string()).collect(),
            before: s(&p["before"]).into(), after: s(&p["after"]).into(),
            variants: arr(&p["patches"]).iter().filter(|x| has_key(x, "event") && !has_key(x, "after")).map(|x| (s(&x["resource"]).to_string(), s(&x["event"]).to_string())).collect() });
    }
    let mut song_flags = BTreeMap::new();
    for e in plan["matches"].as_object().unwrap().values() {
        if s(&e["source"]) == "song" && crate::pyv::truthy(&e["tracking_flag"]) && !arr(&e["ap"]).is_empty() {
            song_flags.insert(s(&e["ap"][0]).to_string(), s(&e["tracking_flag"]).to_string());
        }
    }
    let shuffle_songs = full_options.get("shuffle_song_items").and_then(|v| v.as_str()).map(String::from);
    let song_flows = song_adapter::plan_song_flows(&song_inputs, &song_flags, shuffle_songs.as_deref(), &|stem| event_paths(game, stem),
        &|resource, ev| song_adapter::site_kind(&dec(resource)?, ev))?;
    for (resource, ops) in &song_flows {
        let raw = match modified.get(resource) { Some(r) => r.clone(), None => dec(resource)? };
        modified.insert(resource.clone(), song_adapter::patch_flow(&raw, ops)?);
    }
    if song_flows.values().any(|ops| crate::pyv::truthy(&ops["teaching"])) {
        if modified.contains_key(song_adapter::TEACHING_FLOW_PATH) { bail!("Ocarina teaching flow already modified."); }
        modified.insert(song_adapter::TEACHING_FLOW_PATH.into(), song_adapter::add_teaching_entries(&dec(song_adapter::TEACHING_FLOW_PATH)?)?);
    }
    plan["song_flows"] = Value::Object(song_flows);
    // Cutscene gifts given back after the cutscene.
    let mut gift_get = Map::new();
    let mut gifts: Vec<&(&str, &str, &str, &str)> = qol_patches::GIFT_AFTER_CUTSCENE.iter().collect();
    gifts.sort();
    for (resource, ev, target, after) in gifts {
        if !event_changes.contains_key(*resource) { continue; }
        let (b, bypass) = qol_patches::bypass_cutscene_gift(&modified[*resource], ev)?;
        modified.insert(resource.to_string(), b);
        let raw = match modified.get(*target) { Some(r) => r.clone(), None => dec(target)? };
        let flag = bypass["flag"].as_str().map(String::from);
        let (b, given) = qol_patches::give_gift_after(&raw, after, s(&bypass["actor"]), flag.as_deref())?;
        modified.insert(target.to_string(), b);
        gift_get.insert(resource.to_string(), json!({"event": ev, "actor": bypass["actor"], "flag": bypass["flag"], "flow": target, "after": after, "call": given["call"]}));
    }
    let covered: BTreeSet<String> = gift_get.keys().cloned().collect();
    plan["gift_get"] = Value::Object(gift_get);
    // Token gifts whose flow never reaches an item get.
    let token_ids: BTreeSet<String> = plan["progressive"]["tokens"].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
    let holders: Vec<&Value> = placements.iter().filter(|p| token_ids.contains(s(&p["id"]))).chain(natives.iter()).collect();
    let token_sources: Vec<Vec<(String, String)>> = holders.iter().map(|p| arr(&p["patches"]).iter().filter(|x| has_key(x, "event"))
        .map(|x| (s(&x["resource"]).to_string(), s(&x["event"]).to_string())).collect()).collect();
    let current_flow = |modified: &Files, name: &str| -> Option<Vec<u8>> {
        let path = event_info::flow_path(name);
        if let Some(r) = modified.get(&path) { return Some(r.clone()); }
        if game.has(&path) { dec(&path).ok() } else { None }
    };
    let hooks = {
        let snapshot = modified.clone();
        let charts = Charts::new(|n| current_flow(&snapshot, n));
        progressive::hook_sites(&token_sources, &charts, &covered)?
    };
    for (resource, events) in &hooks {
        let name = event_info::flow_name(resource).unwrap();
        let raw = current_flow(&modified, &name).ok_or_else(|| anyhow!("flow missing: {name}"))?;
        modified.insert(resource.clone(), progressive::add_converter_calls(&raw, events, &name)?);
    }
    plan["progressive"]["hooks"] = json!(hooks);
    if !saved_flags.is_empty() {
        let raw = match modified.get(item_build::GAMEDATA) { Some(r) => r.clone(), None => dec(item_build::GAMEDATA)? };
        modified.insert(item_build::GAMEDATA.into(), add_saved_flags(&raw, &saved_flags)?);
    }
    // Shuffled shelves are sold once by the shop itself.
    for (seller, slots) in crate::patching::repeatable::shop_stock_edits(&repeatables, &maps)? {
        let path = format!("Pack/Actor/{seller}.pack.zs");
        if modified.contains_key(&path) || new.contains_key(&path) { bail!("Shopkeeper pack already modified: {seller}"); }
        modified.insert(path.clone(), crate::patching::repeatable::limit_shop_stock(&dec(&path)?, &slots)?);
    }
    // Songs drawn as Sheik's harp in chests or as pickups.
    let mut harp_songs = BTreeSet::new();
    for p in &placements {
        let form = s(&p["form"]);
        if form == "chest" || form == "world" { let r = reward_of(p)?; if crate::patching::song_models::is_harp_song(&r) { harp_songs.insert(r); } }
    }
    let mut song_models = Map::new();
    for song in &harp_songs { song_models.insert(song.clone(), json!(crate::patching::song_models::project_of(song)?)); }
    plan["song_models"] = Value::Object(song_models);
    if !harp_songs.is_empty() {
        report(&format!("Building {} song harps (one colour per song)…", harp_songs.len()));
        let snapshot = modified.clone();
        let read = |p: &str| -> Result<Vec<u8>> { match snapshot.get(p) { Some(r) => Ok(r.clone()), None => dec(p) } };
        let list: Vec<String> = harp_songs.iter().cloned().collect();
        let (m, n) = crate::patching::song_models::build_files(&read, &list)?;
        modified.extend(m);
        new.extend(n);
    }
    let derived = item_forms::derived_actors(placements.iter().chain(natives.iter()).map(|p| s(&p["after"])));
    if !derived.is_empty() || !repeatables.is_empty() {
        report(&format!("Building {} derived actors (freestanding and shop items)…", derived.len()));
        let packs: std::sync::Mutex<BTreeMap<String, Option<item_forms::Pack>>> = Default::default();
        let new_snapshot = new.clone();
        let mod_snapshot = modified.clone();
        let read_pack = |actor: &str| -> Result<Option<item_forms::Pack>> {
            if let Some(p) = packs.lock().unwrap().get(actor) { return Ok(p.clone()); }
            let path = format!("Pack/Actor/{actor}.pack.zs");
            let pack = if let Some((raw, _)) = new_snapshot.get(&path) { Some(byml::sarc(raw)?) }
                else if let Some(raw) = mod_snapshot.get(&path) { Some(byml::sarc(raw)?) }
                else if game.has(&path) { Some(byml::sarc(&dec(&path)?)?) } else { None };
            packs.lock().unwrap().insert(actor.to_string(), pack.clone());
            Ok(pack)
        };
        new.extend(crate::parallel::map(&derived, |actor| Ok::<_, anyhow::Error>((format!("Pack/Actor/{actor}.pack.zs"), crate::game::item_packs::build_pack(actor, &read_pack)?)), |_| {})?);
        let mut documents = vec![];
        for (name, path) in item_build::RSDB_FILES {
            let raw = match modified.get(*path) { Some(r) => r.clone(), None => dec(path)? };
            documents.push((name.to_string(), path.to_string(), byml::load(&raw)?));
        }
        let mut tables: crate::game::item_packs::Tables = documents.iter_mut()
            .map(|(n, _, d)| (n.clone(), std::mem::take(d.root.as_arr_mut().expect("RSDB rows")))).collect();
        crate::game::item_packs::add_rsdb_rows(&mut tables, &derived)?;
        let snapshot = modified.clone();
        let read_raw = |p: &str| -> Result<Vec<u8>> { match snapshot.get(p) { Some(r) => Ok(r.clone()), None => dec(p) } };
        let built = crate::patching::repeatable::build_repeatable_packs(&repeatables, &read_pack, &read_raw, &mut tables, report)?;
        new.extend(built);
        report("Building unchecked source textures…");
        let textures = crate::patching::source_textures::build_files(&mut repeatables, &maps, raw_maps, &read_pack, &read_raw, &mut tables)?;
        new.extend(textures);
        for ((_, path, mut doc), (_, rows)) in documents.into_iter().zip(tables.into_iter()) {
            doc.root = byml::Node::Arr(rows);
            modified.insert(path, byml::dump(&doc));
        }
    }
    if !repeatables.is_empty() {
        let raw = match modified.get(item_build::GAMEDATA) { Some(r) => r.clone(), None => dec(item_build::GAMEDATA)? };
        let (b, summary) = crate::patching::repeatable::register_repeatable_flags(&raw, &repeatables)?;
        modified.insert(item_build::GAMEDATA.into(), b);
        plan["repeatable_flags"] = summary;
    }
    plan["repeatables"] = json!(repeatables);
    plan["master_sword_flows"] = json!({});
    for path in crate::patching::special_item_shuffle::flow_paths(&Value::Object(full_options.clone()), &|p| game.has(p))? {
        let raw = match modified.get(&path) { Some(r) => r.clone(), None => dec(&path)? };
        let (b, details) = crate::patching::special_item_shuffle::patch_flow(&path, &raw)?;
        modified.insert(path.clone(), b);
        plan["master_sword_flows"][&path] = details;
    }
    plan["derived_actors"] = json!(derived.iter().cloned().chain(repeatable_actors.iter().cloned()).collect::<Vec<_>>());
    plan["logic_world_version"] = json!(world.version());
    plan["logic_world_sha256"] = json!(world.fingerprint());
    let _ = (tokens::TOKEN_PREFIX, &maps as &Maps);
    Ok((plan, modified, new))
}


