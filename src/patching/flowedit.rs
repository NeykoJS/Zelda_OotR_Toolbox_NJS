//! Small helpers to edit event flows the way the Python patches do with the `evfl` library.
use crate::evfl::{Actor, CValue, Container, EventData, EventFlow, Flowchart};
use anyhow::{anyhow, Result};
use serde_json::Value;

pub fn s(v: &str) -> CValue { CValue::Str(v.to_string()) }
pub fn i(v: i32) -> CValue { CValue::Int(v) }
pub fn b(v: bool) -> CValue { CValue::Bool(v) }
pub fn f(v: f32) -> CValue { CValue::Float(v) }

pub fn container(items: &[(&str, CValue)]) -> Container {
    Container { data: items.iter().map(|(k, v)| (k.to_string(), v.clone())).collect() }
}

/// Parameters of GameDataActor in 896 of the 900 vanilla flows that declare it.
pub fn gamedata_actor_params() -> Container {
    container(&[("EventMemberCreateMethod", i(0)), ("IsBindNearestActor", b(false)), ("IsGrounding", b(false)),
        ("IsWorld", b(false)), ("UseEventModelAnime", s("使用しない")), ("UseEventAS", s("使用しない"))])
}

pub fn find_actor(fc: &Flowchart, name: &str) -> Option<usize> {
    fc.actors.iter().position(|a| a.name == name && a.sub_name.is_empty())
}

/// The actor `name` (no sub-name), appended with `params` when absent.
pub fn ensure_actor(fc: &mut Flowchart, name: &str, params: Container) -> usize {
    if let Some(i) = find_actor(fc, name) { return i; }
    fc.actors.push(Actor { name: name.to_string(), sub_name: String::new(), argument_name: String::new(),
        argument_entry_point: None, actions: vec![], queries: vec![], params: Some(params), concurrent_clips: 1 });
    fc.actors.len() - 1
}

/// Python `{e.name: e for e in events}[name]`: the last event of that name.
pub fn event(fc: &Flowchart, name: &str) -> Option<usize> { fc.events.iter().rposition(|e| e.name == name) }
pub fn event_req(fc: &Flowchart, name: &str) -> Result<usize> { event(fc, name).ok_or_else(|| anyhow!("Event missing: {name}")) }
pub fn entry(fc: &Flowchart, name: &str) -> Option<usize> { fc.entry_points.iter().rposition(|e| e.name == name) }
pub fn has_event(fc: &Flowchart, name: &str) -> bool { fc.events.iter().any(|e| e.name == name) }

pub fn push_action(fc: &mut Flowchart, name: &str, actor: usize, action: &str, params: Option<Container>, nxt: Option<usize>) -> usize {
    let a = fc.ensure_action(actor, action);
    fc.push_event(name, EventData::Action { nxt, actor, action: a, params })
}

pub fn push_switch(fc: &mut Flowchart, name: &str, actor: usize, query: &str, params: Option<Container>, cases: Vec<(u32, usize)>) -> usize {
    let q = fc.ensure_query(actor, query);
    fc.push_event(name, EventData::Switch { actor, query: q, params, cases })
}

pub fn push_subflow(fc: &mut Flowchart, name: &str, flowchart: &str, entry: &str, params: Option<Container>, nxt: Option<usize>) -> usize {
    fc.push_event(name, EventData::SubFlow { nxt, params, res_flowchart_name: flowchart.to_string(), entry_point_name: entry.to_string() })
}

pub fn action_of(fc: &Flowchart, e: usize) -> Option<&str> { fc.action_name(e).map(|(_, _, a)| a) }
pub fn actor_of(fc: &Flowchart, e: usize) -> Option<&str> { fc.action_name(e).map(|(a, _, _)| a) }
pub fn query_of(fc: &Flowchart, e: usize) -> Option<&str> { fc.query_name(e).map(|(_, _, q)| q) }

pub fn param<'a>(fc: &'a Flowchart, e: usize, key: &str) -> Option<&'a CValue> { fc.events[e].params().and_then(|p| p.get(key)) }
pub fn param_str<'a>(fc: &'a Flowchart, e: usize, key: &str) -> Option<&'a str> {
    match param(fc, e, key) { Some(CValue::Str(v)) | Some(CValue::Argument(v)) => Some(v), _ => None }
}
pub fn set_param(fc: &mut Flowchart, e: usize, key: &str, v: CValue) -> Result<()> {
    match fc.events[e].params_mut() {
        Some(Some(p)) => { p.set(key, v); Ok(()) }
        _ => Err(anyhow!("Event without parameters: {}", fc.events[e].name)),
    }
}
pub fn subflow_of(fc: &Flowchart, e: usize) -> Option<(&str, &str)> {
    match &fc.events[e].data { EventData::SubFlow { res_flowchart_name, entry_point_name, .. } => Some((res_flowchart_name, entry_point_name)), _ => None }
}

pub fn write(flow: &EventFlow) -> Result<Vec<u8>> { flow.write() }

/// Python value of a container item (for reports).
pub fn cvalue_json(v: &CValue) -> Value {
    use serde_json::json;
    match v {
        CValue::Int(x) => json!(x), CValue::Bool(x) => json!(x), CValue::Float(x) => json!(*x as f64),
        CValue::Str(x) | CValue::Argument(x) => json!(x),
        CValue::ActorId(a, b) | CValue::CustomKey(a, b) => json!([a, b]),
        CValue::IntArr(x) => json!(x), CValue::BoolArr(x) => json!(x),
        CValue::FloatArr(x) => json!(x.iter().map(|f| *f as f64).collect::<Vec<_>>()), CValue::StrArr(x) => json!(x),
    }
}
