//! Sub-flow dependencies of events, RSDB/GameAnalyzedEventInfo (patching/event_info.py).
use crate::evfl::{parse_flow, EventData, Flowchart};
use crate::formats::byml::{self, Node};
use anyhow::{bail, Result};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

pub const GAME_ANALYZED_EVENT_INFO: &str = "RSDB/GameAnalyzedEventInfo.Product.111.rstbl.byml.zs";
const FLOWS: &str = "Event/EventFlow/";
pub const SWITCH_CALL: (&str, &str) = ("<SubFlowSwitchEvent>", "");

pub type Chart = Rc<Flowchart>;
pub type Call = (String, String);

pub fn flow_path(name: &str) -> String { format!("{FLOWS}{name}.bfevfl.zs") }
pub fn flow_name(path: &str) -> Option<String> {
    if path.starts_with(FLOWS) && path.ends_with(".bfevfl.zs") { Some(path[FLOWS.len()..path.len() - ".bfevfl.zs".len()].to_string()) } else { None }
}

pub fn chart_of(raw: &[u8]) -> Option<Chart> { parse_flow(raw).ok().and_then(|f| f.flowchart).map(Rc::new) }

/// Each flow decoded once: `current(name)` gives its raw bytes or None.
pub struct Charts<'a> { current: Box<dyn Fn(&str) -> Option<Vec<u8>> + 'a>, cache: RefCell<HashMap<String, Option<Chart>>> }
impl<'a> Charts<'a> {
    pub fn new(current: impl Fn(&str) -> Option<Vec<u8>> + 'a) -> Self { Charts { current: Box::new(current), cache: Default::default() } }
    pub fn get(&self, name: &str) -> Option<Chart> {
        if let Some(c) = self.cache.borrow().get(name) { return c.clone(); }
        let c = (self.current)(name).and_then(|raw| chart_of(&raw));
        self.cache.borrow_mut().insert(name.to_string(), c.clone());
        c
    }
}

pub fn successors(fc: &Flowchart, e: usize) -> Vec<usize> {
    let mut out = vec![];
    match &fc.events[e].data {
        EventData::Action { nxt, .. } | EventData::Join { nxt } | EventData::SubFlow { nxt, .. } => { if let Some(n) = nxt { out.push(*n); } }
        EventData::Switch { cases, .. } | EventData::SubFlowSwitch { cases, .. } => out.extend(cases.iter().map(|(_, c)| *c)),
        EventData::Fork { forks, join } => { out.extend(forks.iter().cloned()); out.push(*join); }
        EventData::Return { .. } => {}
    }
    out
}

/// Events reachable from `event` (included) without entering sub-flows.
pub fn reachable(fc: &Flowchart, event: usize) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut stack = vec![event];
    let mut found = vec![];
    while let Some(e) = stack.pop() {
        if !seen.insert(e) { continue; }
        found.push(e);
        stack.extend(successors(fc, e));
    }
    found
}

/// (external calls, transition events) reachable from `entry` (or from the events named `start`).
pub fn entry_walk(chart: Option<&Flowchart>, entry: Option<&str>, start: Option<&str>) -> (BTreeSet<Call>, BTreeSet<String>) {
    let mut calls = BTreeSet::new();
    let mut transitions = BTreeSet::new();
    let Some(fc) = chart else { return (calls, transitions) };
    let entries: HashMap<&str, usize> = fc.entry_points.iter().enumerate().map(|(i, e)| (e.name.as_str(), i)).collect();
    let mut seen_entries = HashSet::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut stack: Vec<usize> = entry.and_then(|e| entries.get(e).copied()).into_iter().collect();
    let mut events: Vec<Option<usize>> = match start { Some(s) => (0..fc.events.len()).filter(|i| fc.events[*i].name == s).map(Some).collect(), None => vec![] };
    while !stack.is_empty() || !events.is_empty() {
        if let Some(item) = events.pop() {
            let Some(e) = item else { continue };
            if seen.contains(fc.events[e].name.as_str()) { continue; }
            seen.insert(&fc.events[e].name);
            match &fc.events[e].data {
                EventData::Action { params, .. } => {
                    if fc.action_name(e).map(|(_, _, a)| a) == Some("EventTransition") {
                        if let Some(crate::evfl::CValue::Str(n)) | Some(crate::evfl::CValue::Argument(n)) = params.as_ref().and_then(|p| p.get("EventName")) {
                            if !n.is_empty() { transitions.insert(n.clone()); }
                        }
                    }
                }
                EventData::SubFlowSwitch { .. } => { calls.insert((SWITCH_CALL.0.to_string(), String::new())); }
                EventData::SubFlow { res_flowchart_name, entry_point_name, .. } => {
                    if !res_flowchart_name.is_empty() { calls.insert((res_flowchart_name.clone(), entry_point_name.clone())); }
                    else if let Some(i) = entries.get(entry_point_name.as_str()) { stack.push(*i); }
                }
                _ => {}
            }
            events.extend(successors(fc, e).into_iter().map(Some));
            continue;
        }
        let point = stack.pop().unwrap();
        if seen_entries.insert(point) { events.push(fc.entry_points[point].main_event); }
    }
    (calls, transitions)
}

pub fn entry_calls(chart: Option<&Flowchart>, entry: &str) -> BTreeSet<Call> { entry_walk(chart, Some(entry), None).0 }
pub fn event_calls(chart: Option<&Flowchart>, event: &str) -> BTreeSet<Call> { entry_walk(chart, None, Some(event)).0 }
pub fn entry_names(chart: Option<&Flowchart>) -> Vec<String> { chart.map(|c| c.entry_points.iter().map(|e| e.name.clone()).collect()).unwrap_or_default() }

/// {(flow, entry): external calls only the changed version makes}.
pub fn new_subflows(modified: &BTreeMap<String, Vec<u8>>, original: &dyn Fn(&str) -> Option<Vec<u8>>) -> BTreeMap<Call, BTreeSet<Call>> {
    let mut added = BTreeMap::new();
    for (name, raw) in modified {
        let before = original(name).and_then(|r| chart_of(&r));
        let after = chart_of(raw);
        for entry in entry_names(after.as_deref()) {
            let calls: BTreeSet<Call> = entry_calls(after.as_deref(), &entry).difference(&entry_calls(before.as_deref(), &entry)).cloned().collect();
            if !calls.is_empty() { added.insert((name.clone(), entry), calls); }
        }
    }
    added
}

pub fn closure(calls: &BTreeSet<Call>, current: &Charts, memo: &mut HashMap<Call, BTreeSet<Call>>) -> BTreeSet<String> {
    let mut seen = HashSet::new();
    let mut stack: Vec<Call> = calls.iter().cloned().collect();
    let mut flows = BTreeSet::new();
    while let Some(call) = stack.pop() {
        if !seen.insert(call.clone()) { continue; }
        flows.insert(call.0.clone());
        if !memo.contains_key(&call) { let c = entry_calls(current.get(&call.0).as_deref(), &call.1); memo.insert(call.clone(), c); }
        stack.extend(memo[&call].iter().filter(|c| !seen.contains(*c)).cloned());
    }
    flows
}

pub fn event_entries(event_settings_root: &Node, entries_of: &mut dyn FnMut(&str) -> Vec<String>) -> HashMap<String, Call> {
    let mut rows = HashMap::new();
    for row in event_settings_root.as_arr().map(|a| a.as_slice()).unwrap_or(&[]) {
        let path = row.get("FlowchartFileName").and_then(|v| v.as_str()).unwrap_or("");
        let row_id = row.get("__RowId").and_then(|v| v.as_str()).unwrap_or("");
        if row_id.is_empty() || path.is_empty() { continue; }
        let flow = path.rsplit('/').next().unwrap().replace(".evfc", "");
        let mut entry = row.get("EntryPointName").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if entry.is_empty() {
            let names = entries_of(&flow);
            entry = if names.contains(&flow) { flow.clone() } else if names.iter().any(|n| n == "EntryPoint0") { "EntryPoint0".into() } else { names.first().cloned().unwrap_or_default() };
        }
        rows.insert(row_id.to_string(), (flow, entry));
    }
    rows
}

fn str_list(n: Option<&Node>) -> Vec<String> { n.and_then(|v| v.as_arr()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() }
fn lower_sorted(set: BTreeSet<String>) -> Vec<String> { let mut v: Vec<String> = set.into_iter().collect(); v.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b))); v }

pub fn add_subflow_dependencies(info_raw: &[u8], event_settings_root: &Node, added: &BTreeMap<Call, BTreeSet<Call>>, current: &Charts) -> Result<(Vec<u8>, Value)> {
    if added.is_empty() { return Ok((info_raw.to_vec(), json!({}))); }
    let mut memo = HashMap::new();
    let by_entry: BTreeMap<Call, BTreeSet<String>> = added.iter().map(|(k, calls)| (k.clone(), closure(calls, current, &mut memo))).collect();
    for (key, flows) in &by_entry {
        if flows.contains(SWITCH_CALL.0) { bail!("New sub-flow call through a message sub-flow switch: {}/{}", key.0, key.1); }
    }
    let mut by_flow: HashMap<String, BTreeSet<String>> = HashMap::new();
    for ((flow, _), flows) in &by_entry { by_flow.entry(flow.clone()).or_default().extend(flows.iter().cloned()); }
    let mut names: HashMap<String, Vec<String>> = HashMap::new();
    let owners = event_entries(event_settings_root, &mut |flow| names.entry(flow.to_string()).or_insert_with(|| entry_names(current.get(flow).as_deref())).clone());
    let mut doc = byml::load(info_raw)?;
    let mut report = Map::new();
    for row in doc.root.as_arr_mut().unwrap().iter_mut() {
        let row_id = row.get("__RowId").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let own = owners.get(&row_id);
        let listed = str_list(row.get("SubFlowList"));
        let mut wanted: BTreeSet<String> = own.and_then(|o| by_entry.get(o)).cloned().unwrap_or_default();
        let listed_set: BTreeSet<String> = listed.iter().cloned().collect();
        for flow in &listed_set { if let Some(f) = by_flow.get(flow) { wanted.extend(f.iter().cloned()); } }
        let missing: BTreeSet<String> = wanted.into_iter().filter(|f| !listed_set.contains(f) && own.map(|o| &o.0 != f).unwrap_or(true)).collect();
        if missing.is_empty() { continue; }
        let all: BTreeSet<String> = listed_set.union(&missing).cloned().collect();
        row.set("SubFlowList", Node::Arr(lower_sorted(all).into_iter().map(Node::Str).collect()));
        report.insert(row_id, json!(missing.into_iter().collect::<Vec<_>>()));
    }
    if report.is_empty() { return Ok((info_raw.to_vec(), json!({}))); }
    Ok((byml::dump(&doc), Value::Object(report)))
}

pub fn reachable_transitions(call: &Call, current: &Charts, memo: &mut HashMap<Call, (BTreeSet<Call>, BTreeSet<String>)>) -> BTreeSet<String> {
    let mut seen = HashSet::new();
    let mut stack = vec![call.clone()];
    let mut events = BTreeSet::new();
    while let Some(call) = stack.pop() {
        if seen.contains(&call) || (call.0 == SWITCH_CALL.0 && call.1 == SWITCH_CALL.1) { continue; }
        seen.insert(call.clone());
        if !memo.contains_key(&call) { let w = entry_walk(current.get(&call.0).as_deref(), Some(&call.1), None); memo.insert(call.clone(), w); }
        let (calls, transitions) = &memo[&call];
        events.extend(transitions.iter().cloned());
        stack.extend(calls.iter().filter(|c| !seen.contains(*c)).cloned());
    }
    events
}

pub fn new_transitions(modified: &BTreeMap<String, Vec<u8>>, original: &dyn Fn(&str) -> Option<Vec<u8>>) -> BTreeMap<Call, BTreeSet<String>> {
    let orig = Charts::new(|n| original(n));
    let now = Charts::new(|n| modified.get(n).cloned().or_else(|| original(n)));
    let (mut memo_now, mut memo_before) = (HashMap::new(), HashMap::new());
    let mut added = BTreeMap::new();
    for name in modified.keys() {
        for entry in entry_names(now.get(name).as_deref()) {
            let call = (name.clone(), entry.clone());
            let a = reachable_transitions(&call, &now, &mut memo_now);
            let b = reachable_transitions(&call, &orig, &mut memo_before);
            let events: BTreeSet<String> = a.difference(&b).cloned().collect();
            if !events.is_empty() { added.insert(call, events); }
        }
    }
    added
}

pub fn add_child_events(info_raw: &[u8], event_settings_root: &Node, added: &BTreeMap<Call, BTreeSet<String>>, current: &Charts) -> Result<(Vec<u8>, Value)> {
    if added.is_empty() { return Ok((info_raw.to_vec(), json!({}))); }
    let mut doc = byml::load(info_raw)?;
    let rows: HashMap<String, Vec<String>> = doc.root.as_arr().unwrap().iter()
        .map(|r| (r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("").to_string(), str_list(r.get("ChildEventList")))).collect();
    let unknown: BTreeSet<&String> = added.values().flatten().filter(|e| !rows.contains_key(*e)).collect();
    if !unknown.is_empty() { bail!("New transition to an event without info row: {}", unknown.into_iter().cloned().collect::<Vec<_>>().join(", ")); }
    let with_children = |events: &BTreeSet<String>| -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<String> = events.iter().cloned().collect();
        while let Some(e) = stack.pop() {
            if seen.insert(e.clone()) { stack.extend(rows[&e].iter().cloned()); }
        }
        seen
    };
    let by_entry: BTreeMap<Call, BTreeSet<String>> = added.iter().map(|(k, e)| (k.clone(), with_children(e))).collect();
    let mut by_flow: HashMap<String, BTreeSet<String>> = HashMap::new();
    for ((flow, _), events) in &by_entry { by_flow.entry(flow.clone()).or_default().extend(events.iter().cloned()); }
    let mut names: HashMap<String, Vec<String>> = HashMap::new();
    let owners = event_entries(event_settings_root, &mut |flow| names.entry(flow.to_string()).or_insert_with(|| entry_names(current.get(flow).as_deref())).clone());
    let mut report = Map::new();
    for row in doc.root.as_arr_mut().unwrap().iter_mut() {
        let row_id = row.get("__RowId").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let listed: BTreeSet<String> = str_list(row.get("ChildEventList")).into_iter().collect();
        let mut wanted: BTreeSet<String> = owners.get(&row_id).and_then(|o| by_entry.get(o)).cloned().unwrap_or_default();
        for flow in str_list(row.get("SubFlowList")).into_iter().collect::<BTreeSet<_>>() { if let Some(f) = by_flow.get(&flow) { wanted.extend(f.iter().cloned()); } }
        let missing: BTreeSet<String> = wanted.into_iter().filter(|e| !listed.contains(e) && *e != row_id).collect();
        if missing.is_empty() { continue; }
        let all: BTreeSet<String> = listed.union(&missing).cloned().collect();
        row.set("ChildEventList", Node::Arr(lower_sorted(all).into_iter().map(Node::Str).collect()));
        report.insert(row_id, json!(missing.into_iter().collect::<Vec<_>>()));
    }
    if report.is_empty() { return Ok((info_raw.to_vec(), json!({}))); }
    Ok((byml::dump(&doc), Value::Object(report)))
}
