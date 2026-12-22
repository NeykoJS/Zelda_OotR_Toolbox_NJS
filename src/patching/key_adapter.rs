//! Dungeon-specific keys: key rings, boss keys, maps and compasses usable anywhere (patching/key_adapter.py).
use super::flowedit::*;
use super::item_build::{add_saved_flags, build_item_files, Files, ItemSpec, NewFiles, ReadRaw, GAMEDATA};
use crate::catalog::hashing::murmur3;
use crate::catalog::keys::*;
use crate::evfl::parse_flow;
use crate::formats::byml;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const ACTION_GUIDE_FLOW: &str = "Event/EventFlow/ActionGuide.bfevfl.zs";
const ACTION_GUIDE_ENTRY: &str = "ActionGuide";

fn lookup(table: &[(&str, &str)], key: &str) -> String { table.iter().find(|(k, _)| *k == key).map(|(_, v)| v.to_string()).unwrap_or_default() }

pub fn key_texts(actor: &str, language: &str) -> Vec<(&'static str, String)> {
    let folder = actor_folder(actor).unwrap_or("");
    let ring = actor.starts_with(RING_PREFIX);
    let kind = actor_kind(actor).unwrap_or("");
    let french = language.ends_with("fr");
    let keys = ["Name", "Caption", "GetMessage", "GetCaption"];
    if kind == "map" || kind == "compass" {
        let n = lookup(if french { FRENCH_DUNGEONS } else { ENGLISH_DUNGEONS }, folder);
        let t: [String; 4] = match (french, kind) {
            (true, "map") => [format!("Carte : {n}"), format!("La carte du donjon « {n} »."), format!("Vous avez obtenu la carte du donjon : {n} !"), "Ouvrez la carte pour voir ses salles.".into()],
            (true, _) => [format!("Boussole : {n}"), format!("La boussole du donjon « {n} »."), format!("Vous avez obtenu la boussole du donjon : {n} !"), "La carte montre maintenant ses coffres et le boss.".into()],
            (false, "map") => [format!("Map: {n}"), format!("The map of the {n}."), format!("You got the {n} map!"), "Open the map to see its rooms.".into()],
            (false, _) => [format!("Compass: {n}"), format!("The compass of the {n}."), format!("You got the {n} compass!"), "The map now shows its chests and its boss.".into()],
        };
        return keys.into_iter().zip(t).collect();
    }
    if french {
        let name = lookup(FRENCH_DUNGEONS, folder);
        let t: [String; 4] = if ring {
            [format!("Trousseau : {name}"), format!("Toutes les petites clés du donjon « {name} »."), format!("Vous avez obtenu le trousseau du donjon : {name} !"), "Ses portes verrouillées peuvent maintenant s’ouvrir.".into()]
        } else {
            [format!("Clé du boss : {name}"), format!("La grande clé du donjon « {name} »."), format!("Vous avez obtenu la clé du boss : {name} !"), "Elle ouvre la porte du boss de ce donjon.".into()]
        };
        return keys.into_iter().zip(t).collect();
    }
    let name = lookup(ENGLISH_DUNGEONS, folder);
    let t: [String; 4] = if ring {
        [format!("Key Ring: {name}"), format!("Every small key of the {name}."), format!("You got the {name} key ring!"), "Its locked doors can now open.".into()]
    } else {
        [format!("Boss Key: {name}"), format!("The boss key of the {name}."), format!("You got the {name} boss key!"), "It opens the boss door of this dungeon.".into()]
    };
    keys.into_iter().zip(t).collect()
}

fn bool_kind(kind: &str) -> (&'static str, &'static str, &'static str) { BOOL_KINDS.iter().find(|(k, _)| *k == kind).unwrap().1 }

fn key_specs(actors: impl IntoIterator<Item = String>) -> Vec<ItemSpec> {
    let sorted: BTreeSet<String> = actors.into_iter().collect();
    sorted.into_iter().map(|actor| {
        let name = format!("RandoKey_{}.event.root", &actor["Item_".len()..]);
        let kind = actor_kind(&actor).unwrap_or("");
        let a = actor.clone();
        ItemSpec { actor: actor.clone(), model: if kind == "ring" { SMALL_KEY_MODEL.into() } else { bool_kind(kind).2.into() },
            event_name: name.clone(), event_member: format!("AI/{name}.ainb"), event_ain: format!("Work/AI/Root/Event/{name}.ain"),
            texts: Box::new(move |language| key_texts(&a, language)), model_info: vec![], files: vec![], components: vec![], actor_info: vec![] }
    }).collect()
}

/// Hook records for the key items of a seed (AP item names), as Python dicts.
pub fn key_records(items: &BTreeSet<String>) -> Result<Vec<Value>> {
    let mut records = vec![];
    for item in items {
        let folder = item_folder(item)?;
        if is_ring(item) {
            records.push(json!({"kind": "ring", "actor": ring_actor(folder), "folder": folder, "count": ring_count(folder).ok_or_else(|| anyhow!("ring {folder}"))?,
                "applied": format!("{APPLIED_PREFIX}{folder}"), "gamedata": format!("DungeonInfo.{folder}.SmallKeyNum")}));
        } else {
            let actor = dungeon_item_actor(item).unwrap_or_else(|| boss_actor(folder));
            let kind = actor_kind(&actor).ok_or_else(|| anyhow!("key kind {actor}"))?;
            records.push(json!({"kind": kind, "actor": actor, "folder": folder, "gamedata": format!("DungeonInfo.{folder}.{}", bool_kind(kind).1)}));
        }
    }
    Ok(records)
}

fn st<'a>(r: &'a Value, k: &str) -> &'a str { r[k].as_str().unwrap_or("") }

pub fn build_key_files(read_raw: ReadRaw, records: &[Value], messages: &[String]) -> Result<(Files, NewFiles)> {
    if records.is_empty() { return Ok((Files::new(), NewFiles::new())); }
    let (mut modified, new) = build_item_files(read_raw, key_specs(records.iter().map(|r| st(r, "actor").to_string())), messages)?;
    let applied: BTreeMap<String, bool> = records.iter().filter(|r| st(r, "kind") == "ring").map(|r| (st(r, "applied").to_string(), false)).collect();
    if !applied.is_empty() {
        let raw = match modified.get(GAMEDATA) { Some(r) => r.clone(), None => read_raw(GAMEDATA)? };
        modified.insert(GAMEDATA.into(), add_saved_flags(&raw, &applied)?);
    }
    Ok((modified, new))
}

pub fn got_flag(actor: &str) -> String { format!("IsGet.{actor}") }

fn saved_entries(raw: &[u8], kind: &str) -> Result<HashMap<u64, bool>> {
    let doc = byml::load(raw)?;
    Ok(doc.root.get("Data").and_then(|d| d.get(kind)).and_then(|a| a.as_arr()).map(|a| a.iter()
        .filter_map(|e| e.get("Hash").and_then(|h| h.as_u64()).map(|h| (h, e.get("SaveFileIndex").and_then(|v| v.as_i64()) == Some(0)))).collect()).unwrap_or_default())
}

pub fn check_dungeon_data(gamedata_raw: &[u8], records: &[Value]) -> Result<()> {
    for record in records {
        let kind = st(record, "kind");
        let entries = saved_entries(gamedata_raw, if kind == "ring" { "Int" } else { "Bool" })?;
        let mut names = vec![st(record, "gamedata").to_string()];
        if kind == "ring" { names.push(total_keys(st(record, "gamedata"))?); }
        for name in names {
            if entries.get(&(murmur3(&name) as u64)) != Some(&true) { bail!("Dungeon data not found: {name}"); }
        }
    }
    Ok(())
}

pub fn check_got_flags(gamedata_raw: &[u8], records: &[Value]) -> Result<()> {
    let entries = saved_entries(gamedata_raw, "Bool")?;
    for record in records {
        let flag = got_flag(st(record, "actor"));
        if entries.get(&(murmur3(&flag) as u64)) != Some(&true) { bail!("Get flag of a key item not saved: {flag}"); }
    }
    Ok(())
}

/// Prepend the key checks to `ActionGuide/ActionGuide`. Bool switches: case 0 = true.
pub fn add_key_hook(raw: &[u8], records: &[Value]) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let e = entry(fc, ACTION_GUIDE_ENTRY).filter(|e| fc.entry_points[*e].main_event.is_some()).ok_or_else(|| anyhow!("Flow ActionGuide inattendu."))?;
    if fc.events.iter().any(|e| e.name.starts_with("RandoKey")) { bail!("ActionGuide flow already has the keys."); }
    let gamedata = ensure_actor(fc, "GameDataActor", gamedata_actor_params());
    fc.ensure_query(gamedata, "EventQueryIsGameDataBool");
    fc.ensure_action(gamedata, "EventTriggerSetGameDataBool");
    fc.ensure_action(gamedata, "EventTriggerAddOrSubGameDataInt");
    let set_bool = |name: &str, value: bool| container(&[("GameDataName", s(name)), ("Value", b(value)), ("Index", i(-1))]);
    let add_int = |name: &str, value: i32| container(&[("GameDataName", s(name)), ("Value", i(value)), ("Index", i(-1))]);
    let is_bool = |name: &str| container(&[("GameDataName", s(name)), ("Index", i(-1))]);
    let mut following = fc.entry_points[e].main_event.unwrap();
    let mut report = vec![];
    for record in records.iter().rev() {
        let actor = st(record, "actor");
        let stem = &actor["Item_".len()..];
        let first;
        if st(record, "kind") == "ring" {
            let count = record["count"].as_i64().unwrap_or(0) as i32;
            let mark = push_action(fc, &format!("RandoKeyApplied_{stem}"), gamedata, "EventTriggerSetGameDataBool", Some(set_bool(st(record, "applied"), true)), Some(following));
            let found = push_action(fc, &format!("RandoKeyFound_{stem}"), gamedata, "EventTriggerAddOrSubGameDataInt", Some(add_int(&total_keys(st(record, "gamedata"))?, count)), Some(mark));
            let give = push_action(fc, &format!("RandoKeyGive_{stem}"), gamedata, "EventTriggerAddOrSubGameDataInt", Some(add_int(st(record, "gamedata"), count)), Some(found));
            let done = push_switch(fc, &format!("RandoKeyDone_{stem}"), gamedata, "EventQueryIsGameDataBool", Some(is_bool(st(record, "applied"))), vec![(0, following), (1, give)]);
            first = push_switch(fc, &format!("RandoKeyHeld_{stem}"), gamedata, "EventQueryIsGameDataBool", Some(is_bool(&got_flag(actor))), vec![(0, done), (1, following)]);
        } else {
            let give = push_action(fc, &format!("RandoKeyGive_{stem}"), gamedata, "EventTriggerSetGameDataBool", Some(set_bool(st(record, "gamedata"), true)), Some(following));
            first = push_switch(fc, &format!("RandoKeyHeld_{stem}"), gamedata, "EventQueryIsGameDataBool", Some(is_bool(&got_flag(actor))), vec![(0, give), (1, following)]);
        }
        report.push(json!({"actor": actor, "start": fc.events[first].name.clone()}));
        following = first;
    }
    fc.entry_points[e].main_event = Some(following);
    report.reverse();
    Ok((write(&flow)?, Value::Array(report)))
}
