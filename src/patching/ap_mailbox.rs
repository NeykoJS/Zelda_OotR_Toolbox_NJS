//! Archipelago reception through one global watcher and an event dispatcher (patching/ap_mailbox.py).
//!
//! The client writes `RandoAP.Recv.<key>` then the shared `RandoAP.Pending` in the game's memory;
//! MainUpdate requests `RandoAP_Dispatch`, which hands the pending item over once
//! (`RandoAP.Got.<key>` saved).
use super::event_info::{self, Charts};
use super::flowedit::*;
use super::progressive::{action, held_query, link, sort_rows, switch, tier_events, ainb_input};
use crate::catalog::{keys, songs, tokens};
use crate::evfl::{parse_flow, Container, EntryPoint, Flowchart};
use crate::formats::byml::{self, Node};
use crate::game::{item_forms::form_actor, remake_world::item_actor};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub const PREFIX: &str = "RandoAP_";
pub const RECV: &str = "RandoAP.Recv.";
pub const GOT: &str = "RandoAP.Got.";
pub const FLOW: &str = "Dm_SY_GetInEvent";
pub const FLOW_PATH: &str = "Event/EventFlow/Dm_SY_GetInEvent.bfevfl.zs";
const GET_ENTRY: &str = "GetInEvent_NotTurn_NotNpc";
pub const MAIN_UPDATE: &str = "Sequence/MainUpdate.module.ainb";
pub const EVENT_SETTINGS: &str = "RSDB/EventSetting.Product.111.rstbl.byml.zs";
pub const ANALYZED: &str = "RSDB/GameAnalyzedEventInfo.Product.111.rstbl.byml.zs";
const TEMPLATE_ROW: &str = "CrumblingGanonCastle_Arrive";
const TEMPLATE_ANALYZED: &str = "NaviLockOnHint";
pub const DISPATCH: &str = "RandoAP_Dispatch";
pub const SIGNAL: &str = "RandoAP.Pending";
const DISPLAY_ONLY: [&str; 2] = ["Item_Ocarina_Fairy", "Item_Ocarina_Time"];
const DISPLAY_FLOW: &str = "GetPouchContent";
const DISPLAY_ENTRY: &str = "DisplayGetByActorName";
const CONSUMABLE_PREFIXES: [&str; 8] = ["Rupee (", "Rupees (", "Deku Nuts (", "Deku Stick (", "Deku Seeds (", "Bombs (", "Bombchus (", "Arrows ("];
const CONSUMABLES: [&str; 3] = ["Recovery Heart", "Remake: Magic Jar", "Remake: Scrub Seed"];

pub fn record_key(player: &str, location: &str) -> String {
    hex::encode(Sha256::digest(format!("{player}\0{location}").as_bytes()))[..12].to_string()
}

pub fn is_consumable(item: &str) -> bool { CONSUMABLE_PREFIXES.iter().any(|p| item.starts_with(p)) || CONSUMABLES.contains(&item) }

/// Actor handed over for an item received from another world.
pub fn remote_actor(item: &str) -> Result<String> {
    if let Some(inner) = item.strip_prefix("Boss Key (").and_then(|r| r.strip_suffix(')')) {
        if let Some(folder) = crate::catalog::dungeons::dungeon_folder(inner) {
            if keys::BOSS_KEY_DUNGEONS.contains(&folder) { return Ok(keys::boss_actor(folder)); }
        }
    }
    let actor = item_actor(item, None).map_err(|_| anyhow!("No remake actor for: {item}"))?;
    if actor.starts_with("Item_Dungeon_") { bail!("A dungeon item tied to its dungeon cannot come from another world: {item}"); }
    Ok(actor)
}

/// One record per item of this game found in another world (the patch's `remote`), as JSON objects.
pub fn records(remote: &[Value]) -> Result<Vec<Value>> {
    let mut result = vec![];
    let mut seen = BTreeSet::new();
    for entry in remote {
        let (item, player, location) = (entry["item"].as_str().unwrap_or(""), entry["player"].as_str().unwrap_or(""), entry["location"].as_str().unwrap_or(""));
        let key = record_key(player, location);
        if !seen.insert(key.clone()) { bail!("Two remote items share a key: {key}"); }
        if let Some(tiers) = tokens::progressive(item) {
            result.push(json!({"key": key, "item": item, "player": player, "location": location, "actor": tiers[0], "tiers": tiers,
                "style": "progressive", "event": format!("{PREFIX}{key}"), "recv": format!("{RECV}{key}"), "got": format!("{GOT}{key}")}));
            continue;
        }
        let actor = form_actor(&remote_actor(item)?, "chest", false)?;
        result.push(json!({"key": key, "item": item, "player": player, "location": location, "actor": actor,
            "style": if is_consumable(item) { "pickup" } else { "get" },
            "event": format!("{PREFIX}{key}"), "recv": format!("{RECV}{key}"), "got": format!("{GOT}{key}")}));
    }
    Ok(result)
}

/// AP names of the dungeon-specific keys among reception records.
pub fn key_items(items: &[Value]) -> BTreeSet<String> {
    items.iter().filter(|r| keys::is_key_actor(r["actor"].as_str().unwrap_or(""))).map(|r| r["item"].as_str().unwrap_or("").to_string()).collect()
}

fn st<'a>(r: &'a Value, k: &str) -> &'a str { r[k].as_str().unwrap_or("") }

/// (first, last, sub-flow events) handing `actor` over.
fn give_events(fc: &mut Flowchart, name: &str, actor: &str) -> Result<(usize, usize, Vec<usize>)> {
    if DISPLAY_ONLY.contains(&actor) || songs::is_song_actor(actor) {
        let add = action(fc, name, "PouchSystemActor", "EventTriggerAddOrRemovePouchContent", container(&[("Num", i(1)), ("IsEquipDIrect", b(false)),
            ("IsSetMessageTargetActorName", b(true)), ("Actor", s(actor)), ("IsGetEvent", b(false))]))?;
        let show = push_subflow(fc, &format!("{name}_Show"), DISPLAY_FLOW, DISPLAY_ENTRY, Some(container(&[("ActorName", s(actor))])), None);
        link(fc, add, Some(show));
        return Ok((add, show, vec![show]));
    }
    let e = push_subflow(fc, name, "", GET_ENTRY, Some(container(&[("ActorName", s(actor)), ("IsNpcEventStarter", b(false))])), None);
    Ok((e, e, vec![e]))
}

fn got_event(fc: &mut Flowchart, record: &Value) -> Result<usize> {
    action(fc, &format!("{}_Got", st(record, "event")), "GameDataActor", "EventTriggerSetGameDataBool",
        container(&[("GameDataName", s(st(record, "got"))), ("Index", i(-1)), ("Value", b(true))]))
}

fn add_entry(fc: &mut Flowchart, name: &str, first: usize, subs: &[usize]) {
    fc.entry_points.push(EntryPoint { name: name.into(), main_event: Some(first), variable_defs: vec![], sub_flow_event_indices: subs.iter().map(|&e| e as u16).collect() });
}

fn add_tier_chain(fc: &mut Flowchart, name: &str, tiers: &[&str], done: usize) -> Result<(usize, Vec<usize>)> {
    let (mut otherwise, last, mut subflows) = give_events(fc, &format!("{name}_Give0"), tiers[0])?;
    link(fc, last, Some(done));
    for (check_name, held, given) in tier_events(name, tiers.len()).into_iter().rev() {
        let (first, last, subs) = give_events(fc, &format!("{name}_Give{given}_From{held}"), tiers[given])?;
        link(fc, last, Some(done));
        subflows.extend(subs);
        let (id, q, p) = held_query(tiers[held]);
        otherwise = switch(fc, &check_name, id, q, p, Some(first), Some(otherwise))?;
    }
    Ok((otherwise, subflows))
}

/// Entry point per record in Dm_SY_GetInEvent (then Got = true), and the shared dispatcher.
pub fn add_entries(raw: &[u8], items: &[Value]) -> Result<Vec<u8>> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    if entry(fc, GET_ENTRY).is_none() { bail!("Item get entry point missing: {GET_ENTRY}"); }
    for record in items {
        let name = st(record, "event").to_string();
        if entry(fc, &name).is_some() || [name.clone(), format!("{name}_Show"), format!("{name}_Got")].iter().any(|n| has_event(fc, n)) {
            bail!("Reception entry point already present: {name}");
        }
        let actor = st(record, "actor").to_string();
        match st(record, "style") {
            "progressive" => {
                let got = got_event(fc, record)?;
                let tiers: Vec<String> = record["tiers"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
                let tiers: Vec<&str> = tiers.iter().map(|x| x.as_str()).collect();
                let (first, subs) = add_tier_chain(fc, &name, &tiers, got)?;
                add_entry(fc, &name, first, &subs);
            }
            style => {
                let (first, last, subs) = if style == "pickup" {
                    let first = action(fc, &name, "PouchSystemActor", "EventTriggerAddOrRemovePouchContent", container(&[("Num", i(1)), ("IsEquipDIrect", b(false)),
                        ("IsSetMessageTargetActorName", b(false)), ("Actor", s(&actor)), ("IsGetEvent", b(false))]))?;
                    let show = action(fc, &format!("{name}_Show"), "UISystemActor", "EventTriggerRequestOpenPickUpWindow", container(&[("ActorName", s(&actor))]))?;
                    link(fc, first, Some(show));
                    (first, show, vec![])
                } else {
                    let first = push_subflow(fc, &name, "", GET_ENTRY, Some(container(&[("ActorName", s(&actor)), ("IsNpcEventStarter", b(false))])), None);
                    (first, first, vec![first])
                };
                let got = got_event(fc, record)?;
                link(fc, last, Some(got));
                add_entry(fc, &name, first, &subs);
            }
        }
    }
    if !items.is_empty() {
        let mut first: Option<usize> = None;
        let mut calls = vec![];
        for record in items.iter().rev() {
            let name = st(record, "event");
            let give = push_subflow(fc, &format!("{name}_DispatchGive"), "", name, None, None);
            calls.push(give);
            let held = switch(fc, &format!("{name}_DispatchGot"), "GameDataActor", "EventQueryIsGameDataBool",
                container(&[("GameDataName", s(st(record, "got"))), ("Index", i(-1))]), None, Some(give))?;
            let clear = action(fc, &format!("{name}_DispatchClear"), "GameDataActor", "EventTriggerSetGameDataBool",
                container(&[("GameDataName", s(st(record, "recv"))), ("Index", i(-1)), ("Value", b(false))]))?;
            link(fc, clear, Some(held));
            first = Some(switch(fc, &format!("{name}_DispatchRecv"), "GameDataActor", "EventQueryIsGameDataBool",
                container(&[("GameDataName", s(st(record, "recv"))), ("Index", i(-1))]), Some(clear), first)?);
        }
        add_entry(fc, DISPATCH, first.unwrap(), &calls);
    }
    let _: Option<Container> = None;
    write(&flow)
}

fn row_id(r: &Node) -> &str { r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("") }

/// The dispatcher's EventSetting row, playing FLOW/RandoAP_Dispatch.
pub fn add_event_rows(settings_raw: &[u8], items: &[Value]) -> Result<Vec<u8>> {
    let mut doc = byml::load(settings_raw)?;
    if items.is_empty() { return Ok(byml::dump(&doc)); }
    let rows = doc.root.as_arr_mut().unwrap();
    if rows.iter().any(|r| row_id(r) == DISPATCH) { bail!("EventSetting row already present: {DISPATCH}"); }
    let mut row = rows.iter().rev().find(|r| row_id(r) == TEMPLATE_ROW).cloned().ok_or_else(|| anyhow!("template row"))?;
    row.remove("EventEffectSetting");
    row.set("__RowId", Node::Str(DISPATCH.into()));
    row.set("FlowchartFileName", Node::Str(format!("Work/Event/EventFlow/{FLOW}.evfc")));
    row.set("EntryPointName", Node::Str(DISPATCH.into()));
    rows.push(row);
    sort_rows(rows);
    Ok(byml::dump(&doc))
}

fn lower_sorted<I: IntoIterator<Item = String>>(v: I) -> Vec<String> {
    let mut v: Vec<String> = v.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
    v.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    v
}

/// The dispatcher's GameAnalyzedEventInfo row: every flow it calls, transitively.
pub fn add_analyzed_rows(info_raw: &[u8], items: &[Value], current: &Charts) -> Result<(Vec<u8>, Value)> {
    let mut doc = byml::load(info_raw)?;
    let rows = doc.root.as_arr_mut().unwrap();
    let mut template = rows.iter().rev().find(|r| row_id(r) == TEMPLATE_ANALYZED).cloned().ok_or_else(|| anyhow!("template row"))?;
    if items.is_empty() { return Ok((byml::dump(&doc), json!({"subflows": [], "children": []}))); }
    let call = (FLOW.to_string(), DISPATCH.to_string());
    let mut memo = Default::default();
    let mut flows = event_info::closure(&[call.clone()].into_iter().collect(), current, &mut memo);
    flows.remove(FLOW);
    if !flows.is_empty() { template.set("SubFlowList", Node::Arr(lower_sorted(flows).into_iter().map(Node::Str).collect())); }
    let mut tmemo = Default::default();
    let mut children = event_info::reachable_transitions(&call, current, &mut tmemo);
    for child in children.clone() {
        if let Some(r) = rows.iter().rev().find(|r| row_id(r) == child) {
            for c in r.get("ChildEventList").and_then(|v| v.as_arr()).map(|a| a.as_slice()).unwrap_or(&[]) { if let Some(x) = c.as_str() { children.insert(x.to_string()); } }
        }
    }
    if !children.is_empty() { template.set("ChildEventList", Node::Arr(lower_sorted(children).into_iter().map(Node::Str).collect())); }
    if rows.iter().any(|r| row_id(r) == DISPATCH) { bail!("GameAnalyzedEventInfo row already present: {DISPATCH}"); }
    let list = |k: &str| -> Vec<String> { template.get(k).and_then(|v| v.as_arr()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
    let report = json!({"subflows": list("SubFlowList"), "children": list("ChildEventList")});
    let mut row = template.clone();
    row.set("__RowId", Node::Str(DISPATCH.into()));
    rows.push(row);
    sort_rows(rows);
    Ok((byml::dump(&doc), report))
}

/// One shared watcher of SIGNAL requesting the dispatcher (seven nodes).
pub fn patch_main_update(raw: &[u8], items: &[Value]) -> Result<Vec<u8>> {
    let mut document = crate::ainb::load_dict(raw)?;
    if items.is_empty() { return crate::ainb::dict_to_binary(&document); }
    let mut nodes = document["Nodes"].as_array().unwrap().clone();
    if nodes[0]["Node Type"] != "Element_Simultaneous" || !nodes[0]["Flags"].as_array().map(|f| f.iter().any(|x| x == "Is Root Node")).unwrap_or(false) {
        bail!("Unexpected MainUpdate root.");
    }
    let dummy = nodes.iter().find(|n| n["Name"] == "SeqExecuteGenericDummyAction").cloned().unwrap();
    let selector_model = nodes.iter().find(|n| n["Node Type"] == "Element_BoolSelector").cloned().unwrap();
    let once = json!({"Bool": [{"Name": "ExecuteEveryFrame", "Default Value": false, "Flags": []}]});
    let guid = |index: usize| format!("0a9a9a00-0000-4000-8000-{index:012x}");
    let user = |index: usize, name: &str, inputs: Value, outputs: Value, flags: Value, properties: Value| -> Value {
        json!({"Node Type": "UserDefined", "Node Index": index, "Name": name, "GUID": guid(index), "Flags": flags, "Queries": [],
            "Attachments": [], "Properties": properties, "Parameters": {"Inputs": inputs, "Outputs": outputs}, "XLink Actions": [], "Plugs": {}})
    };
    let at = nodes.len();
    let mut group = nodes[0].clone();
    group["Node Index"] = json!(at); group["GUID"] = json!(guid(at)); group["Flags"] = json!([]); group["Plugs"] = json!({"Child": []});
    nodes.push(group);
    nodes[0]["Plugs"]["Child"].as_array_mut().unwrap().push(json!({"Node Index": at, "Name": ""}));
    let n = nodes.len();
    let (query_i, selector_i, both_i, request_i, clear_i, idle_i) = (n, n + 1, n + 2, n + 3, n + 4, n + 5);
    let query = user(query_i, "SeqQueryGetNonStructGameDataBool", json!({"Int": [ainb_input("GameDataIndex", json!(-1), true)],
        "Bool": [ainb_input("IsDirect", json!(true), false)], "String": [ainb_input("GameDataFullName", json!(SIGNAL), false)]}),
        json!({"Bool": [{"Name": "Value", "Is Output": true}]}), json!(["Is Query"]),
        json!({"Bool": [{"Name": "OutputOnlyOnEnter", "Default Value": false, "Flags": []}]}));
    let mut selector = selector_model.clone();
    let flags: Vec<Value> = selector["Flags"].as_array().unwrap().iter().filter(|x| *x != "Is Root Node").cloned().collect();
    selector["Node Index"] = json!(selector_i); selector["GUID"] = json!(guid(selector_i)); selector["Queries"] = json!([query_i]); selector["Flags"] = Value::Array(flags);
    selector["Parameters"] = json!({"Inputs": {"Bool": [{"Name": "Input", "Default Value": false, "Node Index": query_i, "Output Index": 0, "Flags": []}]}, "Outputs": {}});
    selector["Plugs"] = json!({"Generic": [{"Node Index": query_i, "Name": "Input", "Unknown 1": 0, "Unknown 2": 0}],
        "Child": [{"Node Index": both_i, "Name": "True"}, {"Node Index": idle_i, "Name": "False"}]});
    let mut both = nodes[0].clone();
    both["Node Index"] = json!(both_i); both["GUID"] = json!(guid(both_i)); both["Flags"] = json!([]);
    both["Plugs"] = json!({"Child": [{"Node Index": request_i, "Name": ""}, {"Node Index": clear_i, "Name": ""}]});
    let request = user(request_i, "SeqOneShotRequestEvent", json!({"Bool": [ainb_input("IsBancParamValue", json!(false), true)],
        "String": [ainb_input("EventName", json!(DISPATCH), false)]}), json!({}), json!([]), once.clone());
    let clear = user(clear_i, "SeqOneShotSetNonStructGameDataBool", json!({"Int": [ainb_input("GameDataIndex", json!(-1), true)],
        "Bool": [ainb_input("Value", json!(false), false)], "String": [ainb_input("GameDataFullName", json!(SIGNAL), false)]}), json!({}), json!([]), once.clone());
    let mut idle = dummy.clone();
    idle["Node Index"] = json!(idle_i); idle["GUID"] = json!(guid(idle_i));
    nodes.extend([query, selector, both, request, clear, idle]);
    nodes[at]["Plugs"]["Child"].as_array_mut().unwrap().push(json!({"Node Index": selector_i, "Name": ""}));
    document["Nodes"] = Value::Array(nodes);
    crate::ainb::dict_to_binary(&document)
}
