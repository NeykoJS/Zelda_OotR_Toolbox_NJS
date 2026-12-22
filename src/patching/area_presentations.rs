//! Area presentations never play (patching/area_presentations.py).
use crate::evfl::{parse_flow, EventData};
use crate::patching::flowedit::{b, container, ensure_actor, entry, event, gamedata_actor_params};
use crate::patching::qol_patches::{add_skip_window, flow_path, AREA_PRESENTATIONS};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const PREMARKED: [(&str, &str, &str); 11] = [
    ("Dm_GanonCastle_0000", "HavePlayedEvent.Dm_GanonCastle_0000", "IsVisitLocation.GanonCastle"),
    ("Dm_Gerudo_0000", "HavePlayedEvent.Dm_Gerudo_0000", "IsVisitLocation.GerudoFortress"),
    ("Dm_Graveyard_0000", "HavePlayedEvent.Dm_Graveyard_0000", "IsVisitLocation.Graveyard"),
    ("Dm_ZoraFountain_0000", "HavePlayedEvent.Dm_ZoraFountain_0000", "IsVisitLocation.ZoraFountain"),
    ("Goto_FireTemple", "HavePlayedEvent.Goto_FireTemple", "IsVisitLocation.FireTemple"),
    ("Goto_IceCave", "HavePlayedEvent.Goto_IceCave", "IsVisitLocation.IceCavern"),
    ("Goto_KakarikoWells", "HavePlayedEvent.Goto_KakarikoWells", "IsVisitLocation.BottomOfTheWell"),
    ("Goto_SacredForest", "HavePlayedEvent.Goto_SacredForest", "IsVisitLocation.SacredForestMeadow"),
    ("Goto_ShadowTemple", "HavePlayedEvent.Goto_ShadowTemple", "IsVisitLocation.ShadowTemple"),
    ("Goto_SpiritTemple", "HavePlayedEvent.Goto_SpritTemple", "IsVisitLocation.SpiritTemple"),
    ("Goto_ZoraRiver", "HavePlayedEvent.Goto_ZoraRiver", "IsVisitLocation.ZoraRiver"),
];
const KEPT_ACTIONS: [&str; 1] = ["EventExecuteProgressChallengeStep"];
const AUTO_PREFIX: &str = "RandoAutoSkip_";
const LOADING_WAIT: &str = "RandoLoadingWait_";
const LOADING_ACTOR: &str = "UISystemActor";
const LOADING_ACTION: &str = "EventWaitCloseLoadingFade";
pub const LOCATION_FRAMES: [(&str, &str); 36] = [
    ("Dm_DeathMtCrater_0000", "DeathMountainCrater"), ("Dm_DeathMtTrail_0000", "DeathMountainTrail"),
    ("Dm_Deku_0000", "InsideTheDekuTree"), ("Dm_DesertColossus_0000", "DesertColossus"),
    ("Dm_DodongoCave_0000", "DodongoCavern"), ("Dm_ForestTemple_0000", "ForestTemple"),
    ("Dm_GanonCastle_0000", "GanonCastle"), ("Dm_GerudoValley_0000", "GerudoValley"),
    ("Dm_Gerudo_0000", "GerudoFortress"), ("Dm_Goron_0000", "GoronCity"), ("Dm_Graveyard_0000", "Graveyard"),
    ("Dm_HrlCastle_0000", "HyruleCastle"), ("Dm_HrlCastle_0005", "Market"), ("Dm_HrlField_0000", "HyruleField"),
    ("Dm_InsideGanonCastle_0003", "InsideGanonCastle"), ("Dm_InsideJabu_Jabu_0000", "InsideJabuJabuBelly"),
    ("Dm_Kakariko_0000", "KakarikoVillage"), ("Dm_Kokiri_0045", "KokiriForest"), ("Dm_LakeHrl_0000", "LakeHylia"),
    ("Dm_LakeHrl_0003", "LakeHylia"), ("Dm_LakeHrl_0005", "LakeHylia"), ("Dm_LonLon_0010", "LonLonRanch"),
    ("Dm_TimeTemple_0000", "TimeTemple"), ("Dm_TimeTemple_0065", "Market"), ("Dm_ZoraFountain_0000", "ZoraFountain"),
    ("Dm_Zora_0000", "ZoraDomain"), ("Goto_FireTemple", "FireTemple"),
    ("Goto_GerudoTrainingGround", "GerudoTrainingGround"), ("Goto_IceCave", "IceCavern"),
    ("Goto_KakarikoWells", "BottomOfTheWell"), ("Goto_SacredForest", "SacredForestMeadow"),
    ("Goto_ShadowTemple", "ShadowTemple"), ("Goto_SpiritTemple", "SpiritTemple"), ("Goto_WaterTemple", "WaterTemple"),
    ("Goto_ZoraRiver", "ZoraRiver"), ("Npc_Dream", "DreamWorld"),
];

/// Ordered GameData values (Python dict insertion order).
pub type Values = indexmap::IndexMap<String, Value>;

pub fn start_values() -> Values {
    let mut v = Values::new();
    for (_, played, visit) in PREMARKED { v.insert(played.into(), json!(true)); v.insert(visit.into(), json!(true)); }
    v
}
pub fn with_area_visits(values: &Values) -> Values {
    let mut out = values.clone();
    for (scene, area) in LOCATION_FRAMES {
        if out.get(&format!("HavePlayedEvent.{scene}")) == Some(&json!(true)) {
            out.entry(format!("IsVisitLocation.{area}")).or_insert(json!(true));
        }
    }
    out
}

fn auto_skip_presentation(raw: &[u8]) -> Result<(Vec<u8>, Vec<Value>)> {
    let (windowed, records) = add_skip_window(raw, true)?;
    let mut records: Vec<Value> = records.as_array().cloned().unwrap_or_default();
    let mut flow = parse_flow(&windowed)?;
    let fc = flow.chart_mut();
    let mut by_entry: indexmap::IndexMap<String, Vec<usize>> = indexmap::IndexMap::new();
    for (i, r) in records.iter().enumerate() { by_entry.entry(r["entry"].as_str().unwrap_or("").to_string()).or_default().push(i); }
    for (entry_name, idx) in &by_entry {
        let ei = entry(fc, entry_name).ok_or_else(|| anyhow!("entry {entry_name}"))?;
        let start = fc.entry_points[ei].main_event.ok_or_else(|| anyhow!("entry start"))?;
        let ends: Vec<usize> = idx.iter().map(|i| event(fc, records[*i]["end"].as_str().unwrap_or("")).ok_or_else(|| anyhow!("end"))).collect::<Result<_>>()?;
        let stops: HashSet<String> = ends.iter().map(|e| fc.events[*e].name.clone()).collect();
        // reachable([start.nxt], stops)
        let mut seen = HashSet::new();
        let mut region = vec![];
        let mut stack = vec![fc.events[start].nxt()];
        while let Some(item) = stack.pop() {
            let Some(e) = item else { continue };
            let name = fc.events[e].name.clone();
            if seen.contains(&name) || stops.contains(&name) { continue; }
            seen.insert(name);
            region.push(e);
            if let EventData::SubFlow { res_flowchart_name, entry_point_name, .. } = &fc.events[e].data {
                if res_flowchart_name.is_empty() {
                    stack.push(entry(fc, entry_point_name).and_then(|i| fc.entry_points[i].main_event));
                }
            }
            stack.extend(fc.next_events(e).into_iter().map(Some));
        }
        // order = position of the last event of each name
        let order = |fc: &crate::evfl::Flowchart, e: usize| -> usize { fc.events.iter().rposition(|x| x.name == fc.events[e].name).unwrap() };
        let mut kept: Vec<usize> = region.into_iter().filter(|e| matches!(fc.events[*e].data, EventData::Action { .. })
            && fc.action_name(*e).map(|(_, _, a)| KEPT_ACTIONS.contains(&a)).unwrap_or(false)).collect();
        kept.sort_by_key(|e| order(fc, *e));
        let check = fc.events[ends[0]].nxt().ok_or_else(|| anyhow!("fade check"))?;
        let fade = fc.events[check].case(0).ok_or_else(|| anyhow!("fade"))?;
        if let Some(shown) = fc.events[fade].nxt() {
            if fc.events[shown].name.starts_with("RandoLocationCheck_") {
                let c1 = fc.events[shown].case(1);
                fc.events[fade].set_nxt(c1);
            }
        }
        let mut after = fade;
        for (index, original) in kept.iter().enumerate().rev() {
            let (actor, action, params) = match &fc.events[*original].data { EventData::Action { actor, action, params, .. } => (*actor, *action, params.clone()), _ => unreachable!() };
            let params = Some(params.unwrap_or_default());
            after = fc.push_event(&format!("{AUTO_PREFIX}{entry_name}_{index}"), EventData::Action { nxt: Some(after), actor, action, params });
        }
        fc.entry_points[ei].main_event = Some(after);
        let fade_name = fc.events[fade].name.clone();
        let steps: Vec<Value> = kept.iter().map(|e| fc.events[*e].params().and_then(|p| p.get("StepName")).map(crate::patching::flowedit::cvalue_json).unwrap_or(Value::Null)).collect();
        for i in idx { records[*i]["auto"] = json!(fade_name); records[*i]["kept"] = json!(steps); }
    }
    Ok((flow.write()?, records))
}

fn add_loading_wait(raw: &[u8], records: &mut [Value]) -> Result<Vec<u8>> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let actor = ensure_actor(fc, LOADING_ACTOR, gamedata_actor_params());
    let action = fc.ensure_action(actor, LOADING_ACTION);
    let names: BTreeSet<String> = records.iter().map(|r| r["entry"].as_str().unwrap_or("").to_string()).collect();
    for entry_name in names {
        let ei = entry(fc, &entry_name).ok_or_else(|| anyhow!("entry {entry_name}"))?;
        let start = fc.entry_points[ei].main_event;
        if start.map(|s| fc.events[s].name.starts_with(LOADING_WAIT)).unwrap_or(true) { bail!("Loading wait: unexpected entry start: {entry_name}"); }
        let wait = fc.push_event(&format!("{LOADING_WAIT}{entry_name}"), EventData::Action { nxt: start, actor, action, params: Some(container(&[("IsWaitEnd", b(true))])) });
        fc.entry_points[ei].main_event = Some(wait);
    }
    for r in records.iter_mut() { r["loading_wait"] = json!(true); }
    flow.write()
}

/// presentation_files(read_flow, premarked): ({path: bytes}, report).
pub fn presentation_files(read_flow: &dyn Fn(&str) -> Result<Vec<u8>>, premarked: bool, auto: bool) -> Result<(BTreeMap<String, Vec<u8>>, Value)> {
    let mut files = BTreeMap::new();
    let mut report = serde_json::Map::new();
    for name in AREA_PRESENTATIONS {
        let raw = read_flow(&flow_path(name))?;
        let (patched, mut records) = if premarked && (PREMARKED.iter().any(|p| p.0 == *name) || (auto && crate::patching::auto_skip::PREMARKED.contains(name))) {
            let (p, r) = add_skip_window(&raw, true)?;
            (p, r.as_array().cloned().unwrap_or_default())
        } else { auto_skip_presentation(&raw)? };
        let out = add_loading_wait(&patched, &mut records)?;
        files.insert(flow_path(name), out);
        report.insert(name.to_string(), Value::Array(records));
    }
    Ok((files, Value::Object(report)))
}
