//! World openings: zones open from the start of a new game (patching/world_openings.py,
//! and the fast-fortress half of patching/gerudo_fortress.py).
use super::chart::{self, bool_input, edit_ainb, guard_regressions, set_new_game_defaults, Chart, Default, Steps};
use super::flowedit::*;
use super::item_build::uuid5;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

type Files = BTreeMap<String, Vec<u8>>;
type Current<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>>;

fn str_default(v: &Default) -> Value {
    match v { Default::Bool(b) => json!(b), Default::Int(i) => json!(i), Default::Enum(s) => json!(s) }
}

/// Start `quest` at `floor` (plus `defaults`) and guard `flows` against going back.
fn open_quest(current: Current, gamedata: &[u8], steps: &Steps, quest: &str, floor: &str, flows: &[&str],
              defaults: Vec<(String, Default)>, prefix: &str) -> Result<(Vec<u8>, Files, Value)> {
    let mut values = defaults;
    values.retain(|(k, _)| *k != format!("Step_{quest}"));
    values.push((format!("Step_{quest}"), Default::Enum(floor.into())));
    let gamedata = set_new_game_defaults(gamedata, &values)?;
    let expression = chart::floor_expression(steps, quest, floor)?;
    chart::check_expressions(&gamedata, &[expression.as_str()])?;
    let mut edited = Files::new();
    let mut guarded = Map::new();
    for path in flows {
        let (raw, g) = guard_regressions(&current(path)?, quest, steps, floor, prefix)?;
        if g.is_empty() { bail!("{quest} guard: no request to guard in {path}"); }
        edited.insert(path.to_string(), raw);
        guarded.insert(path.to_string(), json!(g));
    }
    let mut sorted = values.clone();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let defaults: Map<String, Value> = sorted.iter().map(|(k, v)| (k.clone(), str_default(v))).collect();
    let mut report = json!({"defaults": defaults, "expression": expression, "guarded": guarded});
    if prefix != chart::QUEST_PREFIX { report["prefix"] = json!(prefix); }
    Ok((gamedata, edited, report))
}

fn node<'a>(nodes: &'a mut [Value], index: i64, name: &str) -> Result<&'a mut Value> {
    let n = nodes.iter_mut().find(|n| n["Node Index"].as_i64() == Some(index)).ok_or_else(|| anyhow!("Unexpected logic module: node {index} is not {name}"))?;
    if n["Name"] != name { bail!("Unexpected logic module: node {index} is not {name}"); }
    Ok(n)
}

pub const DOOR_MODULE: &str = "Logic/Market_Common_f252.logic.module.ainb";

fn door_always_open(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        node(nodes, 5, "OperateORFixInputTrue")?;
        let door = node(nodes, 3, "ActorLogicGateDoor")?;
        let flags = bool_input(door, "isClose")?["Flags"].clone();
        for name in ["isOpen", "IsSkipAnim"] {
            let e = bool_input(door, name)?;
            if (e["Node Index"].as_i64(), e["Output Index"].as_i64()) != (Some(5), Some(1)) { bail!("Unexpected Door of Time wiring: {name}"); }
            e["Default Value"] = json!(true);
            e["Node Index"] = json!(-1);
            e["Output Index"] = json!(0);
            e["Flags"] = flags.clone();
        }
        Ok(())
    })
}

const CELLS_RELEASED: &str = "GerudoFortress_Saved_Npc_Hylia_013_Adult";
const SPIRIT_FLOW: &str = "Event/EventFlow/SageOfSpirit.bfevfl.zs";
const UNLOCK_FLOW: &str = "Event/EventFlow/Common_Dungeon_OpenDoorChainLockMove.bfevfl.zs";
const CELL_MODULE: &str = "Logic/GerudoFortress_SwitchShutterSet_CarpenterSet_03_a01a.logic.module.ainb";

fn free_remaining_carpenters(raw: &[u8]) -> Result<(Vec<u8>, Vec<String>)> {
    let mut f = Chart::new(raw)?;
    let before = f.ev("Event192", "action")?;
    let step = f.ev("Event146", "action")?;
    if f.nxt(before) != Some(step) || f.param_str(step, "StepName").as_deref() != Some("Step02") { bail!("Unexpected fortress completion sequence."); }
    let carpenters: Vec<String> = (13..17).map(|i| format!("Npc_Hylia_{i:03}_Adult")).collect();
    let mut flags: Vec<String> = carpenters.iter().map(|c| format!("GerudoFortress_Saved_{c}")).collect();
    flags.extend(carpenters.iter().map(|c| format!("GerudoFortress_IsAfterHelpCarpenter_{c}")));
    flags.extend(carpenters.iter().map(|c| format!("GerudoFortress_DestroyGerudoThief_{c}")));
    let mut following = step;
    for (i, flag) in flags.iter().enumerate().rev() {
        following = f.set_bool(&format!("RandoFreeCarpenters{i}"), flag, true, Some(following))?;
    }
    f.set_nxt(before, Some(following))?;
    Ok((f.write()?, flags))
}

fn skip_completed_unlocks(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let mut entries: Vec<(String, String)> = [("013", 41), ("014", 42), ("015", 43), ("016", 44)].iter()
        .map(|(i, e)| (format!("GerudoFortress_OpenDoorChainLock_Npc_Hylia_{i}"), format!("Event{e}"))).collect();
    entries.sort();
    for (index, (entry, first)) in entries.iter().enumerate() {
        let point = f.entry(entry);
        let first = f.ev(first, "action")?;
        let Some(point) = point.filter(|p| f.main(*p) == Some(first)) else { bail!("Unexpected cell unlock flow (already patched?)."); };
        let guard = f.switch(&format!("RandoSkipUnlock{index}"), "EventQueryIsGameDataBool",
            container(&[("GameDataName", s(CELLS_RELEASED)), ("Index", i(-1))]), None, Some(first))?;
        f.set_main(point, Some(guard));
    }
    f.write()
}

fn open_completed_cells(raw: &[u8]) -> Result<Vec<u8>> {
    const RELEASED: i64 = 10;
    edit_ainb(raw, |nodes| {
        if nodes.len() != 10 || nodes[0]["Name"] != "ActorLogicDoorChainLock" || nodes[3]["Name"] != "ActorLogicSwitchShutter" {
            bail!("Unexpected fortress cell lock module (already patched?).");
        }
        let parent = uuid::Uuid::parse_str(nodes[0]["GUID"].as_str().unwrap_or(""))?;
        nodes.push(json!({"Node Type": "UserDefined", "Node Index": RELEASED, "Name": "HoldGameDataGetBoolSimple",
            "GUID": uuid5(&parent, &format!("completed-cell-{RELEASED}")), "Flags": ["Is Query"], "Queries": [], "Attachments": [], "Properties": {},
            "Parameters": {"Inputs": {
                "Int": [{"Name": "GameDataArrayIndex", "Default Value": -1, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default", "Is Output"]}],
                "String": [{"Name": "GameDataNameBool", "Default Value": CELLS_RELEASED, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default"]}]},
                "Outputs": {"Bool": [{"Name": "Bool", "Is Output": true}]}},
            "XLink Actions": [], "Plugs": {}}));
        for target in [0usize, 3] {
            let actor = &mut nodes[target];
            let e = bool_input(actor, "Logic_Delete")?;
            if e["Node Index"].as_i64() != Some(-1) { bail!("Unexpected cell Logic_Delete wiring."); }
            e["Node Index"] = json!(RELEASED);
            e["Output Index"] = json!(0);
            e["Flags"] = json!([]);
            actor["Queries"].as_array_mut().ok_or_else(|| anyhow!("Queries"))?.push(json!(RELEASED));
            actor["Plugs"]["Generic"].as_array_mut().ok_or_else(|| anyhow!("Plugs"))?.push(json!({"Node Index": RELEASED, "Name": "Logic_Delete"}));
        }
        Ok(())
    })
}

const BRIDGE_MODULE: &str = "Logic/GerudoValley_Adult_Prefab_9e43.logic.module.ainb";

fn gerudo_valley_bridge(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        let q = node(nodes, 2, "HoldGameDataGetBoolExpSimple")?;
        if q["Parameters"]["Inputs"]["String"][0]["Default Value"] != "SageOfSpirit_IsAfter_Step01_Exp" { bail!("Unexpected Gerudo bridge quest condition"); }
        {
            let sel = node(nodes, 3, "OperateAND")?;
            let e = bool_input(sel, "BoolMulti")?;
            if (e["Node Index"].as_i64(), e["Output Index"].as_i64()) != (Some(2), Some(0)) { bail!("Unexpected Gerudo bridge selector"); }
        }
        for (index, output) in [(0, 0), (1, 1), (4, 0), (5, 0)] {
            let actor = node(nodes, index, "ActorLogicSimpleActor")?;
            let e = bool_input(actor, "Logic_Create")?;
            if (e["Node Index"].as_i64(), e["Output Index"].as_i64()) != (Some(3), Some(output)) { bail!("Unexpected Gerudo bridge actor wiring"); }
        }
        let sel = node(nodes, 3, "OperateAND")?;
        let e = bool_input(sel, "BoolMulti")?;
        e["Default Value"] = json!(true);
        e["Node Index"] = json!(-1);
        e["Output Index"] = json!(0);
        e["Flags"] = json!(["Uses Default", "Is Output"]);
        sel["Queries"] = json!([]);
        sel["Plugs"] = json!({});
        Ok(())
    })
}

/// Every opening the options ask for. Returns (gamedata, files, reports).
pub fn apply_openings(options: &Map<String, Value>, current: Current, gamedata: &[u8], challenges_raw: &[u8]) -> Result<(Vec<u8>, Files, Value)> {
    let steps = chart::challenge_steps(challenges_raw)?;
    let mut files = Files::new();
    let mut reports = Map::new();
    let mut gamedata = gamedata.to_vec();
    let opt = |k: &str| options.get(k).cloned().unwrap_or(Value::Null);
    macro_rules! cur { () => { |p: &str| -> Result<Vec<u8>> { match files.get(p) { Some(b) => Ok(b.clone()), None => current(p) } } } }
    if opt("zora_fountain") == "open" {
        let (gd, ed, rep) = open_quest(&cur!(), &gamedata, &steps, "Get_StoneOfWater", "Step07",
            &["Event/EventFlow/Get_StoneOfWater.bfevfl.zs", "Event/EventFlow/Dm_SY_BancChangeArrive.bfevfl.zs"],
            vec![("HavePlayedEvent.Dm_Zora_0010".into(), Default::Bool(true))], chart::QUEST_PREFIX)?;
        gamedata = gd; files.extend(ed); reports.insert("zora_fountain".into(), rep);
    }
    if opt("open_kakariko") == "open" {
        let (gd, ed, rep) = open_quest(&cur!(), &gamedata, &steps, "Get_StoneOfFire", "KakarikoVillageLetter",
            &["Event/EventFlow/DoorOfTime.bfevfl.zs"], vec![("Npc_Hylia_Soldier_003_GateOpen".into(), Default::Bool(true))], chart::QUEST_PREFIX)?;
        gamedata = gd; files.extend(ed); reports.insert("open_kakariko".into(), rep);
    }
    if opt("open_door_of_time") == true {
        let values = vec![(super::story::DOOR_OPENED.to_string(), Default::Bool(true))];
        gamedata = set_new_game_defaults(&gamedata, &values)?;
        let module = door_always_open(&cur!()(DOOR_MODULE)?)?;
        files.insert(DOOR_MODULE.into(), module);
        reports.insert("open_door_of_time".into(), json!({"modules": [DOOR_MODULE], "defaults": {super::story::DOOR_OPENED: true}, "guarded": {}}));
    }
    if opt("gerudo_fortress") == "fast" {
        let values = vec![("GerudoFortress_Meet_FourCarpenter_NumOfCarpenterHelped".to_string(), Default::Int(3)),
                          ("GerudoFortress_Meet_FourCarpenter_NumOfCarpenterHelped_02".to_string(), Default::Int(1))];
        let (flow, freed) = free_remaining_carpenters(&cur!()(SPIRIT_FLOW)?)?;
        let unlock = skip_completed_unlocks(&cur!()(UNLOCK_FLOW)?)?;
        let cells = open_completed_cells(&cur!()(CELL_MODULE)?)?;
        files.insert(SPIRIT_FLOW.into(), flow);
        files.insert(UNLOCK_FLOW.into(), unlock);
        files.insert(CELL_MODULE.into(), cells);
        gamedata = set_new_game_defaults(&gamedata, &values)?;
        reports.insert("gerudo_fortress".into(), json!({"defaults": {"GerudoFortress_Meet_FourCarpenter_NumOfCarpenterHelped": 3,
            "GerudoFortress_Meet_FourCarpenter_NumOfCarpenterHelped_02": 1}, "guarded": {}, "freed": freed, "modules": [CELL_MODULE], "unlock_flow": UNLOCK_FLOW}));
    }
    if opt("open_gerudo_valley_bridge") == true {
        let raw = gerudo_valley_bridge(&cur!()(BRIDGE_MODULE)?)?;
        files.insert(BRIDGE_MODULE.into(), raw);
        reports.insert("open_gerudo_valley_bridge".into(), json!({"modules": [BRIDGE_MODULE], "defaults": {}, "guarded": {}}));
    }
    if crate::logic::rando_options::escape_requirement(options) == "song" {
        let (gd, ed, rep) = open_quest(&cur!(), &gamedata, &steps, "DoorOfTime", "Step03",
            &["Event/EventFlow/Goto_HyruleCastle.bfevfl.zs", "Event/EventFlow/DoorOfTime.bfevfl.zs",
              "Event/EventFlow/Npc_Hylia_Zelda_Child.bfevfl.zs", "Event/EventFlow/Dm_SY_Ocarina_SariaSong.bfevfl.zs"],
            vec![(super::story::BRIDGE_CLOSED.into(), Default::Bool(true)), ("DoorOfTime_GetStoneCount".into(), Default::Int(0))], "RandoZeldaEscapeFloor_")?;
        gamedata = gd; files.extend(ed); reports.insert("zelda_escape".into(), rep);
    }
    Ok((gamedata, files, Value::Object(reports)))
}
