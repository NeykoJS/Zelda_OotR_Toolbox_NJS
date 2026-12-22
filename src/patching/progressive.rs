//! Progressive items: every copy gives the level above the one Link holds (patching/progressive.py).
use super::event_info::{self, Charts};
use super::flowedit::*;
use super::item_build::{self, add_saved_flags, ainb_default, copy_ref, Files, ItemSpec, NewFiles, ReadRaw};
use crate::catalog::tokens::{self, applied_flag, got_flag, token_family};
use crate::evfl::{parse_flow, Container, EntryPoint, EventData, Flowchart};
use crate::formats::byml::{self, Node};
use crate::game::item_forms::{pack_path, resolve_components, SAME_MODEL};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const ACTION_GUIDE_FLOW: &str = "Event/EventFlow/ActionGuide.bfevfl.zs";
pub const ACTION_GUIDE: &str = "ActionGuide";
pub const GUIDE_ENTRIES: [&str; 2] = ["ActionGuide", "ActionGuideForShop"];
pub const CONVERTER_ENTRY: &str = "RandoProgressive";
pub const GIVE_CALL: (&str, &str) = ("GetPouchContent", "GetPouchContentByActorName");
pub const AFTER_PREFIX: &str = "RandoProgAfter_";
const POUCH_NAMES: &[(&str, &str)] = &[("Item_Range_Bow", "Weapon_Range_Bow"), ("Item_Range_SlingShot", "Weapon_Range_SlingShot"),
    ("Item_Gauntlet_Goron", "Armor_Child_Gauntlet_Goron"), ("Item_Gauntlet_Silver", "Armor_Adult_Gauntlet_Silver"),
    ("Item_Gauntlet_Gold", "Armor_Adult_Gauntlet_Gold")];
const HELD_BY_FLAG: [&str; 2] = ["Item_FairyBless_MP", "Item_FairyBless_MPDouble"];
const STRENGTH: &str = "Progressive Strength Upgrade";
const LIFT_GRADE: &str = "PlayerStatus.LiftGrade";
const LIFT_GRADES: [&str; 3] = ["Low", "Middle", "High"];
const LIFT_PREFIX: &str = "RandoProgLift_";

pub fn pouch_name(actor: &str) -> &str { POUCH_NAMES.iter().find(|(a, _)| *a == actor).map(|(_, p)| *p).unwrap_or(actor) }

fn tiers_of(family: &str) -> &'static [&'static str] { tokens::progressive(family).unwrap() }

/// (system actor, query, parameters) true once Link holds the level `actor`.
pub fn held_query(actor: &str) -> (&'static str, &'static str, Container) {
    if HELD_BY_FLAG.contains(&actor) {
        return ("GameDataActor", "EventQueryIsGameDataBool", container(&[("GameDataName", s(&format!("IsGet.{}", pouch_name(actor)))), ("Index", i(-1))]));
    }
    ("PouchSystemActor", "EventQueryIsExistInPouch", container(&[("Actor", s(pouch_name(actor))), ("Num", i(1))]))
}

/// A system actor of the flow, added with its vanilla parameters when missing.
pub fn system(fc: &mut Flowchart, identifier: &str) -> Result<usize> {
    if let Some(a) = find_actor(fc, identifier) { return Ok(a); }
    match identifier {
        "GameDataActor" | "PouchSystemActor" => Ok(ensure_actor(fc, identifier, gamedata_actor_params())),
        _ => bail!("Flow has no {identifier}."),
    }
}

pub fn action(fc: &mut Flowchart, name: &str, identifier: &str, act: &str, params: Container) -> Result<usize> {
    let a = system(fc, identifier)?;
    Ok(push_action(fc, name, a, act, Some(params), None))
}

/// Bool switch (case 0 = true); a None branch ends the flow.
pub fn switch(fc: &mut Flowchart, name: &str, identifier: &str, query: &str, params: Container, t: Option<usize>, f: Option<usize>) -> Result<usize> {
    let a = system(fc, identifier)?;
    let cases: Vec<(u32, usize)> = [(0u32, t), (1, f)].into_iter().filter_map(|(k, v)| v.map(|v| (k, v))).collect();
    Ok(push_switch(fc, name, a, query, Some(params), cases))
}

pub fn link(fc: &mut Flowchart, event: usize, target: Option<usize>) { if target.is_some() { fc.events[event].set_nxt(target); } }

pub fn tier_events(name: &str, count: usize) -> Vec<(String, usize, usize)> {
    let last = count - 1;
    (0..count).rev().map(|k| (if k == last { name.to_string() } else { format!("{name}_Has{k}") }, k, (k + 1).min(last))).collect()
}

fn give(fc: &mut Flowchart, name: &str, actor: &str) -> usize {
    push_subflow(fc, name, GIVE_CALL.0, GIVE_CALL.1, Some(container(&[("ActorName", s(actor))])), None)
}

fn add_tier_chain(fc: &mut Flowchart, name: &str, tiers: &[&str], done: Option<usize>) -> Result<usize> {
    let mut otherwise = give(fc, &format!("{name}_Give0"), tiers[0]);
    link(fc, otherwise, done);
    for (check_name, held, given) in tier_events(name, tiers.len()).into_iter().rev() {
        let first = give(fc, &format!("{name}_Give{given}_From{held}"), tiers[given]);
        link(fc, first, done);
        let (id, q, p) = held_query(tiers[held]);
        otherwise = switch(fc, &check_name, id, q, p, Some(first), Some(otherwise))?;
    }
    Ok(otherwise)
}

fn add_lift_grade(fc: &mut Flowchart) -> Result<usize> {
    let tiers = tiers_of(STRENGTH);
    let mut otherwise = None;
    for (level, actor) in tiers.iter().enumerate() {
        let grade = action(fc, &format!("{LIFT_PREFIX}Set{level}"), "GameDataActor", "EventTriggerSetGameDataEnum",
            container(&[("GameDataName", s(LIFT_GRADE)), ("Value", s(LIFT_GRADES[level])), ("Index", i(-1))]))?;
        let (id, q, p) = held_query(actor);
        otherwise = Some(switch(fc, &format!("{LIFT_PREFIX}Has{level}"), id, q, p, Some(grade), otherwise)?);
    }
    Ok(otherwise.unwrap())
}

fn stem(token: &str) -> &str { &token["Item_".len()..] }

/// ActionGuide whose item-get entries first convert the tokens. Returns (bytes, report).
pub fn add_converter(raw: &[u8], tokens_in: &[String]) -> Result<(Vec<u8>, Value)> {
    let mut tokens: Vec<String> = tokens_in.to_vec();
    tokens.sort();
    let bad: Vec<&String> = tokens.iter().filter(|t| !tokens::is_token(t)).collect();
    if !bad.is_empty() || tokens.is_empty() { bail!("Not progressive tokens"); }
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    for name in GUIDE_ENTRIES {
        match entry(fc, name) { Some(e) if fc.entry_points[e].main_event.is_some() => {}, _ => bail!("Unexpected ActionGuide flow.") }
    }
    if entry(fc, CONVERTER_ENTRY).is_some() || fc.events.iter().any(|e| e.name.starts_with("RandoProg")) {
        bail!("ActionGuide flow already converts the progressive tokens.");
    }
    let mut following = add_lift_grade(fc)?;
    for token in tokens.iter().rev() {
        let st = stem(token);
        let family = token_family(token).unwrap();
        let first = add_tier_chain(fc, &format!("RandoProgTier_{st}"), tiers_of(family), Some(following))?;
        let take = action(fc, &format!("RandoProgTake_{st}"), "PouchSystemActor", "EventTriggerAddOrRemovePouchContent",
            container(&[("Num", i(-1)), ("IsEquipDIrect", b(false)), ("IsSetMessageTargetActorName", b(true)), ("Actor", s(token)), ("IsGetEvent", b(false))]))?;
        link(fc, take, Some(first));
        let mark = action(fc, &format!("RandoProgMark_{st}"), "GameDataActor", "EventTriggerSetGameDataBool",
            container(&[("GameDataName", s(&applied_flag(token))), ("Index", i(-1)), ("Value", b(true))]))?;
        link(fc, mark, Some(take));
        let done = switch(fc, &format!("RandoProgDone_{st}"), "GameDataActor", "EventQueryIsGameDataBool",
            container(&[("GameDataName", s(&applied_flag(token))), ("Index", i(-1))]), Some(following), Some(mark))?;
        following = switch(fc, &format!("RandoProgHeld_{st}"), "GameDataActor", "EventQueryIsGameDataBool",
            container(&[("GameDataName", s(&got_flag(token))), ("Index", i(-1))]), Some(done), Some(following))?;
    }
    fc.entry_points.push(EntryPoint { name: CONVERTER_ENTRY.into(), main_event: Some(following), variable_defs: vec![], sub_flow_event_indices: vec![] });
    for name in GUIDE_ENTRIES {
        let e = entry(fc, name).unwrap();
        let main = fc.entry_points[e].main_event;
        let run = push_subflow(fc, &format!("RandoProgRun_{name}"), "", CONVERTER_ENTRY, None, main);
        fc.entry_points[e].main_event = Some(run);
    }
    Ok((write(&flow)?, json!({"entry": CONVERTER_ENTRY, "tokens": tokens, "guides": GUIDE_ENTRIES})))
}

/// Whether ActionGuide's item-get entries can run after `event` of `flow`.
pub fn reaches_item_guide(current: &Charts, flow: &str, event: &str) -> bool {
    let mut stack: Vec<event_info::Call> = event_info::event_calls(current.get(flow).as_deref(), event).into_iter().collect();
    let mut seen = HashSet::new();
    while let Some(call) = stack.pop() {
        if seen.contains(&call) || call.0 == event_info::SWITCH_CALL.0 { continue; }
        seen.insert(call.clone());
        if call.0 == ACTION_GUIDE && GUIDE_ENTRIES.contains(&call.1.as_str()) { return true; }
        stack.extend(event_info::entry_calls(current.get(&call.0).as_deref(), &call.1).into_iter().filter(|c| !seen.contains(c)));
    }
    false
}

/// {resource: [event]} of the token gifts that must call the converter themselves.
pub fn hook_sites(sources: &[Vec<(String, String)>], current: &Charts, covered: &BTreeSet<String>) -> Result<BTreeMap<String, Vec<String>>> {
    let mut result: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for sites in sources {
        let mut by_resource: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (resource, event) in sites {
            if !covered.contains(resource) { by_resource.entry(resource.clone()).or_default().insert(event.clone()); }
        }
        for (resource, events) in &by_resource {
            let name = event_info::flow_name(resource).unwrap();
            let chart = current.get(&name).ok_or_else(|| anyhow!("flow missing: {name}"))?;
            for ev in events {
                let e = event(&chart, ev).ok_or_else(|| anyhow!("KeyError: {ev}"))?;
                let reach: HashSet<&str> = event_info::reachable(&chart, e).into_iter().map(|x| chart.events[x].name.as_str()).filter(|n| n != ev).collect();
                if events.iter().any(|o| reach.contains(o.as_str())) { continue; }
                if !reaches_item_guide(current, &name, ev) { result.entry(resource.clone()).or_default().push(ev.clone()); }
            }
        }
    }
    Ok(result)
}

/// A call to ActionGuide/RandoProgressive right after each of `events`.
pub fn add_converter_calls(raw: &[u8], events: &[String], flow_name: &str) -> Result<Vec<u8>> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let mut sorted: Vec<&String> = events.iter().collect();
    sorted.sort();
    for name in sorted {
        let anchor = event(fc, name);
        let ok = anchor.map(|a| matches!(fc.events[a].data, EventData::Action { .. } | EventData::Join { .. } | EventData::SubFlow { .. })).unwrap_or(false);
        if !ok || has_event(fc, &format!("{AFTER_PREFIX}{name}")) { bail!("No gift to follow in {flow_name}: {name}"); }
        let anchor = anchor.unwrap();
        let nxt = fc.events[anchor].nxt();
        let call = push_subflow(fc, &format!("{AFTER_PREFIX}{name}"), ACTION_GUIDE, CONVERTER_ENTRY, None, nxt);
        fc.events[anchor].set_nxt(Some(call));
    }
    write(&flow)
}

// ---------------------------------------------------------------- global watcher
pub const MAIN_UPDATE: &str = "Sequence/MainUpdate.module.ainb";
pub const EVENT_SETTINGS: &str = "RSDB/EventSetting.Product.111.rstbl.byml.zs";
const WATCH_EVENT: &str = CONVERTER_ENTRY;
const WATCH_TEMPLATE_ROW: &str = "CrumblingGanonCastle_Arrive";
const WATCH_TEMPLATE_ANALYZED: &str = "NaviLockOnHint";
pub const WATCHER_GROUP: usize = 64;

fn row_id(r: &Node) -> &str { r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("") }
pub fn sort_rows(rows: &mut [Node]) { rows.sort_by(|a, b| row_id(a).cmp(row_id(b))); }
fn lower_sorted<I: IntoIterator<Item = String>>(v: I) -> Vec<String> {
    let mut v: Vec<String> = v.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
    v.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    v
}

pub fn watch_event_row(settings_raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = byml::load(settings_raw)?;
    let rows = doc.root.as_arr_mut().unwrap();
    if rows.iter().any(|r| row_id(r) == WATCH_EVENT) { bail!("EventSetting row already present: {WATCH_EVENT}"); }
    let mut row = rows.iter().rev().find(|r| row_id(r) == WATCH_TEMPLATE_ROW).cloned().ok_or_else(|| anyhow!("template row"))?;
    row.remove("EventEffectSetting");
    row.set("__RowId", Node::Str(WATCH_EVENT.into()));
    row.set("FlowchartFileName", Node::Str(format!("Work/Event/EventFlow/{ACTION_GUIDE}.evfc")));
    row.set("EntryPointName", Node::Str(CONVERTER_ENTRY.into()));
    rows.push(row);
    sort_rows(rows);
    Ok(byml::dump(&doc))
}

pub fn watch_analyzed_row(info_raw: &[u8], current: &Charts) -> Result<(Vec<u8>, Value)> {
    let mut doc = byml::load(info_raw)?;
    let rows = doc.root.as_arr_mut().unwrap();
    if rows.iter().any(|r| row_id(r) == WATCH_EVENT) { bail!("GameAnalyzedEventInfo row already present: {WATCH_EVENT}"); }
    let call = (ACTION_GUIDE.to_string(), CONVERTER_ENTRY.to_string());
    let mut row = rows.iter().rev().find(|r| row_id(r) == WATCH_TEMPLATE_ANALYZED).cloned().ok_or_else(|| anyhow!("template row"))?;
    let mut memo = Default::default();
    let mut flows = event_info::closure(&[call.clone()].into_iter().collect(), current, &mut memo);
    flows.remove(ACTION_GUIDE);
    if !flows.is_empty() { row.set("SubFlowList", Node::Arr(lower_sorted(flows).into_iter().map(Node::Str).collect())); }
    let mut tmemo = Default::default();
    let mut children = event_info::reachable_transitions(&call, current, &mut tmemo);
    for child in children.clone() {
        if let Some(r) = rows.iter().rev().find(|r| row_id(r) == child) {
            for c in r.get("ChildEventList").and_then(|v| v.as_arr()).map(|a| a.as_slice()).unwrap_or(&[]) { if let Some(s) = c.as_str() { children.insert(s.to_string()); } }
        }
    }
    if !children.is_empty() { row.set("ChildEventList", Node::Arr(lower_sorted(children).into_iter().map(Node::Str).collect())); }
    row.set("__RowId", Node::Str(WATCH_EVENT.into()));
    let list = |k: &str| -> Vec<String> { row.get(k).and_then(|v| v.as_arr()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
    let report = json!({"subflows": list("SubFlowList"), "children": list("ChildEventList")});
    rows.push(row);
    sort_rows(rows);
    Ok((byml::dump(&doc), report))
}

pub fn ainb_input(name: &str, value: Value, output: bool) -> Value {
    json!({"Name": name, "Default Value": value, "Node Index": -1, "Output Index": 0,
        "Flags": if output { json!(["Uses Default", "Is Output"]) } else { json!(["Uses Default"]) }})
}

/// The global sequence with one watcher per token (7 nodes each, in groups under the root).
pub fn patch_main_update(raw: &[u8], tokens_in: &[String]) -> Result<Vec<u8>> {
    let mut document = crate::ainb::load_dict(raw)?;
    let mut nodes = document["Nodes"].as_array().unwrap().clone();
    if nodes[0]["Node Type"] != "Element_Simultaneous" || !nodes[0]["Flags"].as_array().map(|f| f.iter().any(|x| x == "Is Root Node")).unwrap_or(false) {
        bail!("Unexpected MainUpdate root.");
    }
    let dummy = nodes.iter().find(|n| n["Name"] == "SeqExecuteGenericDummyAction").cloned().unwrap();
    let selector_model = nodes.iter().find(|n| n["Node Type"] == "Element_BoolSelector").cloned().unwrap();
    let once = json!({"Bool": [{"Name": "ExecuteEveryFrame", "Default Value": false, "Flags": []}]});
    let mut tokens: Vec<String> = tokens_in.to_vec();
    tokens.sort();
    let guid = |index: usize| format!("0a9a9b00-0000-4000-8000-{index:012x}");
    let user = |index: usize, name: &str, inputs: Value, outputs: Value, flags: Value, properties: Value| -> Value {
        json!({"Node Type": "UserDefined", "Node Index": index, "Name": name, "GUID": guid(index), "Flags": flags, "Queries": [],
            "Attachments": [], "Properties": properties, "Parameters": {"Inputs": inputs, "Outputs": outputs}, "XLink Actions": [], "Plugs": {}})
    };
    let query = |index: usize, flag: &str| -> Value {
        user(index, "SeqQueryGetNonStructGameDataBool", json!({"Int": [ainb_input("GameDataIndex", json!(-1), true)],
            "Bool": [ainb_input("IsDirect", json!(true), false)], "String": [ainb_input("GameDataFullName", json!(flag), false)]}),
            json!({"Bool": [{"Name": "Value", "Is Output": true}]}), json!(["Is Query"]),
            json!({"Bool": [{"Name": "OutputOnlyOnEnter", "Default Value": false, "Flags": []}]}))
    };
    let selector = |index: usize, q: usize, t: usize, f: usize| -> Value {
        let mut node = selector_model.clone();
        let flags: Vec<Value> = node["Flags"].as_array().unwrap().iter().filter(|x| *x != "Is Root Node").cloned().collect();
        node["Node Index"] = json!(index); node["GUID"] = json!(guid(index)); node["Queries"] = json!([q]); node["Flags"] = Value::Array(flags);
        node["Parameters"] = json!({"Inputs": {"Bool": [{"Name": "Input", "Default Value": false, "Node Index": q, "Output Index": 0, "Flags": []}]}, "Outputs": {}});
        node["Plugs"] = json!({"Generic": [{"Node Index": q, "Name": "Input", "Unknown 1": 0, "Unknown 2": 0}],
            "Child": [{"Node Index": t, "Name": "True"}, {"Node Index": f, "Name": "False"}]});
        node
    };
    let mut group_index = 0usize;
    for (position, token) in tokens.iter().enumerate() {
        if position % WATCHER_GROUP == 0 {
            let mut group = nodes[0].clone();
            let at = nodes.len();
            group["Node Index"] = json!(at); group["GUID"] = json!(guid(at)); group["Flags"] = json!([]); group["Plugs"] = json!({"Child": []});
            nodes.push(group);
            nodes[0]["Plugs"]["Child"].as_array_mut().unwrap().push(json!({"Node Index": at, "Name": ""}));
            group_index = at;
        }
        let n = nodes.len();
        let (got_q, got_s, applied_q, applied_s, request_i, idle_a, idle_b) = (n, n + 1, n + 2, n + 3, n + 4, n + 5, n + 6);
        let request = user(request_i, "SeqOneShotRequestEvent", json!({"Bool": [ainb_input("IsBancParamValue", json!(false), true)],
            "String": [ainb_input("EventName", json!(WATCH_EVENT), false)]}), json!({}), json!([]), once.clone());
        let mut idle = vec![];
        for index in [idle_a, idle_b] { let mut d = dummy.clone(); d["Node Index"] = json!(index); d["GUID"] = json!(guid(index)); idle.push(d); }
        nodes.push(query(got_q, &got_flag(token)));
        nodes.push(selector(got_s, got_q, applied_s, idle_a));
        nodes.push(query(applied_q, &applied_flag(token)));
        nodes.push(selector(applied_s, applied_q, idle_b, request_i));
        nodes.push(request);
        nodes.extend(idle);
        nodes[group_index]["Plugs"]["Child"].as_array_mut().unwrap().push(json!({"Node Index": got_s, "Name": ""}));
    }
    document["Nodes"] = Value::Array(nodes);
    crate::ainb::dict_to_binary(&document)
}

// ---------------------------------------------------------------- token actors
fn token_texts(token: &str, language: &str) -> Vec<(&'static str, String)> {
    let (_, english, french, _) = tokens::family(token_family(token).unwrap()).unwrap();
    if language.ends_with("fr") {
        return vec![("Name", format!("{french} (progressif)")), ("Caption", format!("Donne le niveau suivant : {french}.")),
            ("GetMessage", format!("Vous avez obtenu un objet progressif : {french} !")), ("GetCaption", "Il devient le niveau suivant de cet objet.".into())];
    }
    vec![("Name", format!("Progressive {english}")), ("Caption", format!("Gives the next {english} level.")),
        ("GetMessage", format!("You got a progressive item: {english}!")), ("GetCaption", "It becomes the next level of this item.".into())]
}

const POSE_KEYS: [&str; 3] = ["ASRef", "ASInfoRef", "AnimationRef"];
const POSE_ASINFO: &str = "Item_GetDemo";

pub type PoseParts = (crate::game::item_forms::Pack, Vec<(String, Node)>, Vec<(String, Node)>);

/// (files, components, actor_info) posing a generated item like `lender`, or None.
pub fn actor_pose_parts(read_raw: ReadRaw, lender: &str) -> Result<Option<PoseParts>> {
    let pack = byml::sarc(&read_raw(&format!("Pack/Actor/{lender}.pack.zs"))?)?;
    let components = resolve_components(&pack, lender)?;
    let mut refs = vec![];
    for key in POSE_KEYS {
        match components.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.as_str()) {
            Some(r) if !r.is_empty() => refs.push((key.to_string(), r.to_string())),
            _ => return Ok(None),
        }
    }
    if !refs[1].1.contains(POSE_ASINFO) { return Ok(None); }
    let mut files = vec![];
    for (_, r) in &refs { copy_ref(&pack, r, &mut files)?; }
    let animation = pack_path(&refs[2].1).unwrap_or_default();
    let Some(anim) = item_build::get(&files, &animation) else { bail!("Item pose animation not found: {lender}") };
    let resources = byml::load(anim)?.root.get("AnimationResources").cloned().unwrap_or(Node::Null);
    Ok(Some((files, refs.into_iter().map(|(k, v)| (k, Node::Str(v))).collect(), vec![("AnimationResources".into(), resources)])))
}

fn pose_lender(family: &str) -> String {
    let model = tokens::family(family).unwrap().3;
    SAME_MODEL.iter().find(|(a, _)| *a == model).map(|(_, b)| *b).unwrap_or(model).to_string()
}

pub fn token_specs(tokens_in: &[String], read_raw: ReadRaw) -> Result<Vec<ItemSpec>> {
    let mut sorted: Vec<String> = tokens_in.to_vec();
    sorted.sort();
    let mut poses: BTreeMap<&str, Option<PoseParts>> = BTreeMap::new();
    let mut specs = vec![];
    for token in sorted {
        let family = token_family(&token).unwrap();
        let name = format!("RandoProg_{}.event.root", stem(&token));
        if !poses.contains_key(family) { poses.insert(family, actor_pose_parts(read_raw, &pose_lender(family))?); }
        let t = token.clone();
        let mut spec = ItemSpec { actor: token.clone(), model: tokens::family(family).unwrap().3.to_string(), event_name: name.clone(),
            event_member: format!("AI/{name}.ainb"), event_ain: format!("Work/AI/Root/Event/{name}.ain"),
            texts: Box::new(move |language| token_texts(&t, language)), model_info: vec![], files: vec![], components: vec![], actor_info: vec![] };
        if let Some((files, components, info)) = poses[family].clone() { spec.files = files; spec.components = components; spec.actor_info = info; }
        specs.push(spec);
    }
    Ok(specs)
}

pub fn build_token_files(read_raw: ReadRaw, tokens_in: &[String], message_archives: &[String]) -> Result<(Files, NewFiles)> {
    if tokens_in.is_empty() { return Ok((Files::new(), NewFiles::new())); }
    let (mut modified, new) = item_build::build_item_files(read_raw, token_specs(tokens_in, read_raw)?, message_archives)?;
    let raw = match modified.get(item_build::GAMEDATA) { Some(r) => r.clone(), None => read_raw(item_build::GAMEDATA)? };
    let flags: BTreeMap<String, bool> = tokens_in.iter().map(|t| (applied_flag(t), false)).collect();
    modified.insert(item_build::GAMEDATA.to_string(), add_saved_flags(&raw, &flags)?);
    Ok((modified, new))
}

#[allow(dead_code)]
fn _unused() -> Value { ainb_default("x", json!(0)) }
