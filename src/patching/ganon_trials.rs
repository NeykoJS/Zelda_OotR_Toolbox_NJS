//! Ganon's Castle trial doors locked by their medallion (patching/ganon_trials.py of OotrR, 13 December).
//! Each door of the lobby gets its own row `RandoTrialDoor_<Trial>`, a copy of the usual one with a new
//! entry point: without the medallion it ends at once (the door stays shut), else it opens the door.
use crate::evfl::{parse_flow, EntryPoint};
use crate::formats::byml::{ix, k, Change, Node};
use crate::patching::chest_flags::{Record, Variant};
use crate::patching::flowedit::{container, ensure_actor, gamedata_actor_params, i, push_subflow, push_switch, s};
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;

pub const MAP: &str = "Banc/InsideGanonCastle/InsideGanonCastle_Static.bcett.byml.zs";
const DOOR: &str = "Obj_InsideGanonCastle_SwitchShutter_A_01";
/// Door of the lobby leading into each trial, by hash.
pub const DOORS: [(&str, u64); 6] = [("Forest", 2419854912261814384), ("Fire", 399054663657392680), ("Water", 7124800717538768497),
    ("Shadow", 8495610940054253979), ("Spirit", 609021425778003787), ("Light", 936558425084482814)];
/// What a door plays when it names nothing (the game's own spelling: `NomralEvent`).
const DEFAULT_DOOR_EVENT: &str = "Common_Dungeon_OpenShutterMoveToPlusZ";
const KEY: &str = "NomralEvent";

pub fn enabled(full: &serde_json::Map<String, serde_json::Value>) -> bool {
    full.get("medallion_locked_trials").map(crate::pyv::truthy).unwrap_or(false)
}

/// One record per trial door. `map_root`: root of `MAP`; `rows`: EventSetting rows by id.
pub fn door_records(map_root: &Node, rows: &HashMap<String, Node>) -> Result<Vec<Record>> {
    let actors = map_root.get("Actors").and_then(|a| a.as_arr()).ok_or_else(|| anyhow!("Actors"))?;
    let row = rows.get(DEFAULT_DOOR_EVENT).ok_or_else(|| anyhow!("Unknown trial door event: {DEFAULT_DOOR_EVENT}"))?;
    let text = |key: &str| row.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let file = text("FlowchartFileName");
    let flow = file.rsplit('/').next().and_then(|f| f.strip_suffix(".evfc")).ok_or_else(|| anyhow!("Unknown trial door event: {DEFAULT_DOOR_EVENT}"))?;
    let mut records = vec![];
    for (trial, hash) in DOORS {
        let found: Vec<usize> = actors.iter().enumerate().filter(|(_, a)| a.get("Hash").and_then(|h| h.as_u64()) == Some(hash)).map(|(n, _)| n).collect();
        let [index] = found[..] else { bail!("{trial} trial door not found.") };
        let door = &actors[index];
        if door.get("Gyaml").and_then(|g| g.as_str()) != Some(DOOR) || door.get("Dynamic").and_then(|d| d.get(KEY)).is_some() { bail!("Unexpected {trial} trial door."); }
        let event = format!("RandoTrialDoor_{trial}");
        if rows.contains_key(&event) { bail!("Trial door rows already present."); }
        records.push(Record { id: trial.into(), event, base: DEFAULT_DOOR_EVENT.into(), entry: text("EntryPointName"),
            flow: format!("Event/EventFlow/{flow}.bfevfl.zs"), flag: format!("IsGet.Item_Medal_{trial}"), variants: vec![Variant { resource: MAP.into(), index, before: None }] });
    }
    Ok(records)
}

pub fn map_edits(records: &[Record]) -> Vec<Change> {
    records.iter().flat_map(|r| r.variants.iter().map(move |v| Change::string(vec![k("Actors"), ix(v.index), k("Dynamic"), k(KEY)], None, &r.event))).collect()
}

/// New entry points `event`: run `entry` only once `flag` is set.
pub fn add_entries(raw: &[u8], records: &[&Record]) -> Result<Vec<u8>> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let actor = ensure_actor(fc, "GameDataActor", gamedata_actor_params());
    for r in records {
        if fc.entry_index(&r.entry).is_none() { bail!("Trial door entry point missing: {}/{}", r.flow, r.entry); }
        let open = format!("{}_Open", r.event);
        if fc.entry_index(&r.event).is_some() || fc.event_index(&r.event).is_some() || fc.event_index(&open).is_some() { bail!("Trial door entry point already present: {}", r.event); }
        let run = push_subflow(fc, &open, "", &r.entry, None, None);
        // Case 0: the medallion is held; without it the event ends there.
        let check = push_switch(fc, &r.event, actor, "EventQueryIsGameDataBool", Some(container(&[("GameDataName", s(&r.flag)), ("Index", i(-1))])), vec![(0, run)]);
        fc.entry_points.push(EntryPoint { name: r.event.clone(), main_event: Some(check), variable_defs: vec![], sub_flow_event_indices: vec![run as u16] });
    }
    flow.write()
}
