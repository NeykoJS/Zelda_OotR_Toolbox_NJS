//! Child Hyrule Castle made optional, skip_child_zelda (patching/child_castle_skip.py).
use super::chart::{edit_ainb, guard_requests, Chart, Steps};
use crate::evfl::{parse_flow, CValue, Container};
use crate::formats::byml::{self, Node};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};

const OPENING_ANCHOR: &str = "Event8";
const CASTLE_FLOW: &str = "Event/EventFlow/Goto_HyruleCastle.bfevfl.zs";
const DOOR_FLOW: &str = "Event/EventFlow/DoorOfTime.bfevfl.zs";
const ESCAPE_FLOW: &str = "Event/EventFlow/Dm_SY_BancChange_EscapeDungeon.bfevfl.zs";
const TALON_FLOWS: [&str; 2] = ["Event/EventFlow/Dm_HrlCastle_0020.bfevfl.zs", "Event/EventFlow/Dm_HrlCastle_0020.110.bfevfl.zs"];
const STEP_ACTOR: &str = "ChallengeSystemActor";
const STEP_ACTION: &str = "EventExecuteProgressChallengeStep";
const START_STEPS: [(&str, &str, &str, &str); 5] = [
    (ESCAPE_FLOW, "Event4", "Goto_HyruleCastle", "Step01"),
    (CASTLE_FLOW, "Event30", "Goto_HyruleCastle", "Complete"),
    (CASTLE_FLOW, "Event32", "DoorOfTime", "Step01"),
    (DOOR_FLOW, "Event7", "DoorOfTime", "Step02"),
    (DOOR_FLOW, "Event62", "Get_StoneOfFire", "KakarikoVillageNpc"),
];
pub const START_VALUES: [(&str, bool); 4] = [("Talon_AfterWakeUp", true), ("HavePlayedEvent.Dm_HrlCastle_0020", true),
    ("HyruleCastle_IsMalonAppear", false), ("HavePlayedEvent.Dm_MelodyGet_Zelda", true)];
const CASTLE_DONE: &str = "Goto_HyruleCastle_IsCompleted_Exp";
const DEKU_TREE_DONE: &str = "Get_StoneOfForest_IsCompleted_Exp";
pub const SARIA_MODULE: &str = "Logic/KokiriForest_Child_Level_Npc_Kokiri_Saria_Child_a766.logic.module.ainb";

pub fn enabled(options: Option<&Map<String, Value>>) -> bool {
    options.and_then(|o| o.get("skip_child_zelda")).map(crate::pyv::truthy).unwrap_or(false)
}

fn guards() -> Vec<(&'static str, &'static str, Vec<&'static str>, &'static str, &'static str)> {
    let mut g = vec![
        (CASTLE_FLOW, "Goto_HyruleCastle", vec!["Step01", "Step02", "Step03", "Step03_01", "Step03_02", "Step04"], CASTLE_DONE, "RandoCastleDone_"),
        (CASTLE_FLOW, "DoorOfTime", vec!["Ready", "Step01"], "DoorOfTime_IsAfter_Step01_Exp", "RandoCastleDoor_"),
    ];
    for p in TALON_FLOWS { g.push((p, "Goto_HyruleCastle", vec!["Step04"], CASTLE_DONE, "RandoCastleDone_")); }
    g
}

pub fn guarded_flows() -> Vec<&'static str> {
    let mut out: Vec<&str> = vec![];
    for (p, ..) in guards() { if !out.contains(&p) { out.push(p); } }
    out
}

/// The flow at `path` with its castle requests guarded.
pub fn guard_flow(path: &str, raw: &[u8], steps: &Steps) -> Result<(Vec<u8>, Value)> {
    let mut raw = raw.to_vec();
    let mut guarded = vec![];
    for (flow, challenge, wanted, expression, prefix) in guards() {
        if flow != path { continue; }
        let (r, g) = guard_requests(&raw, challenge, steps, &wanted, expression, true, prefix)?;
        if g.is_empty() { bail!("Castle skip guard: no {challenge} request to guard in {path}"); }
        raw = r;
        guarded.extend(g.into_iter().map(|(e, s, _)| json!([e, s, expression])));
    }
    Ok((raw, Value::Array(guarded)))
}

/// [(event name, params)] of the requests replayed at the start.
pub fn start_step_params(read_flow: &dyn Fn(&str) -> Result<Vec<u8>>, door_ready: bool) -> Result<Vec<(String, Container)>> {
    let mut charts: std::collections::HashMap<&str, Chart> = Default::default();
    let mut out = vec![];
    for (index, (path, event, challenge, step)) in START_STEPS.iter().enumerate() {
        if door_ready && *challenge == "DoorOfTime" { continue; }
        if !charts.contains_key(path) { charts.insert(path, Chart::new(&read_flow(path)?)?); }
        let c = &charts[path];
        let e = c.ev(event, "action")?;
        let mut params = c.params(e);
        if c.action_name(e).as_deref() != Some(STEP_ACTION) || c.actor_name(e).as_deref() != Some(STEP_ACTOR)
            || c.param_str(e, "ChallengeName").as_deref() != Some(challenge) || c.param_str(e, "StepName").as_deref() != Some(step) {
            bail!("Unexpected native quest request: {path} {event}");
        }
        params.set("IsIgnoreChallengeProgressUI", CValue::Bool(true));
        out.push((format!("RandoCastleSkip_{index}"), params));
    }
    Ok(out)
}

/// Opening flow where the `steps` requests run, in order, right after Event8.
pub fn add_start_steps(raw: &[u8], steps: &[(String, Container)]) -> Result<(Vec<u8>, Value)> {
    let mut f = Chart::new(raw)?;
    let anchor = f.find(OPENING_ANCHOR).filter(|&e| f.fc().events[e].kind() == "action")
        .ok_or_else(|| anyhow!("Anchor event without continuation: {OPENING_ANCHOR}"))?;
    let mut following = f.nxt(anchor);
    for (name, params) in steps.iter().rev() {
        following = Some(f.action(name, STEP_ACTOR, STEP_ACTION, params.clone(), following)?);
    }
    f.set_nxt(anchor, following)?;
    Ok((f.write()?, json!(steps.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>())))
}

pub fn kokiri_paths(members: &[String]) -> (Vec<String>, Vec<String>) {
    let mut schedules: Vec<String> = members.iter().filter(|p| p.starts_with("Component/AIScheduleParam/Npc_Kokiri_") && p.contains("_Child") && p.ends_with(".bgyml")).cloned().collect();
    let mut flows: Vec<String> = members.iter().filter(|p| p.starts_with("Event/EventFlow/Npc_Kokiri_") && p.contains("_Child") && p.ends_with(".bfevfl.zs")).cloned().collect();
    schedules.sort();
    flows.sort();
    (schedules, flows)
}

pub fn kokiri_schedule(raw: &[u8]) -> Result<(Vec<u8>, usize)> {
    let mut doc = byml::load(raw)?;
    let mut count = 0;
    if let Some(list) = doc.root.get_mut("ConditionalSchedule").and_then(|v| v.as_arr_mut()) {
        for entry in list.iter_mut() {
            if entry.get("ConditionFlag").and_then(|v| v.as_str()) == Some(CASTLE_DONE) {
                entry.set("ConditionFlag", Node::str(DEKU_TREE_DONE));
                count += 1;
            }
        }
    }
    if count == 0 { return Ok((raw.to_vec(), 0)); }
    Ok((byml::dump(&doc), count))
}

pub fn kokiri_talk(raw: &[u8]) -> Result<(Vec<u8>, Vec<String>)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let mut changed = vec![];
    for e in 0..fc.events.len() {
        let hit = fc.events[e].params().map(|p| p.get("GameDataName") == Some(&CValue::Str(CASTLE_DONE.into()))).unwrap_or(false)
            && fc.query_name(e).map(|(_, _, q)| q == "EventQueryIsGameDataBoolExp").unwrap_or(false);
        if hit {
            super::flowedit::set_param(fc, e, "GameDataName", CValue::Str(DEKU_TREE_DONE.into()))?;
            changed.push(fc.events[e].name.clone());
        }
    }
    if changed.is_empty() { return Ok((raw.to_vec(), changed)); }
    Ok((super::flowedit::write(&flow)?, changed))
}

pub fn saria_waits_for_deku_tree(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        let find = |i: i64| nodes.iter().position(|n| n["Node Index"].as_i64() == Some(i));
        let (Some(gate), Some(either), Some(saria)) = (find(15), find(14), find(11)) else { bail!("Unexpected Saria logic module."); };
        if (nodes[gate]["Name"].as_str(), nodes[either]["Name"].as_str(), nodes[saria]["Name"].as_str()) != (Some("HoldGameDataGetBoolExpSimple"), Some("OperateOR"), Some("ActorLogicNpc")) {
            bail!("Unexpected Saria logic module.");
        }
        let delete_ok = nodes[saria]["Parameters"]["Inputs"]["Bool"].as_array().and_then(|a| a.iter().find(|p| p["Name"] == "Logic_Delete"))
            .map(|d| d["Node Index"] == 14 && d["Output Index"] == 1).unwrap_or(false);
        let source_ok = nodes[either]["Parameters"]["Inputs"]["Bool"][0]["Sources"].as_array()
            .map(|a| a.iter().any(|s| s["Node Index"] == 15 && s["Output Index"] == 0)).unwrap_or(false);
        let name = &mut nodes[gate]["Parameters"]["Inputs"]["String"][0];
        if name["Name"] != "GameDataNameBoolExp" || name["Default Value"] != CASTLE_DONE || !delete_ok || !source_ok {
            bail!("Unexpected Saria castle state (already patched?).");
        }
        name["Default Value"] = json!(DEKU_TREE_DONE);
        Ok(())
    })
}
