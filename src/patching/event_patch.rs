//! Exact edits of event flows: item parameters, collection markers, silent pouch items and
//! start values (patching/event_patch.py).
use super::flowedit::*;
use crate::evfl::{parse_flow, CValue};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

/// One `(event name, parameter, before, after)` edit; numbers for a scrub price.
#[derive(Clone, Debug)]
pub enum ParamValue { Str(String), Int(i64) }

impl ParamValue {
    pub fn from_json(v: &Value) -> ParamValue {
        match v { Value::Number(n) => ParamValue::Int(n.as_i64().unwrap_or(0)), Value::String(s) => ParamValue::Str(s.clone()), other => ParamValue::Str(other.to_string()) }
    }
    fn matches(&self, c: Option<&CValue>) -> bool {
        match (self, c) {
            (ParamValue::Str(s), Some(CValue::Str(v))) | (ParamValue::Str(s), Some(CValue::Argument(v))) => s == v,
            (ParamValue::Int(n), Some(CValue::Int(v))) => *n == *v as i64,
            (ParamValue::Int(n), Some(CValue::Float(v))) => *n as f64 == *v as f64,
            _ => false,
        }
    }
}

pub fn patch_event_params(raw: &[u8], edits: &[(String, String, ParamValue, ParamValue)]) -> Result<Vec<u8>> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let mut seen = HashSet::new();
    for (name, param, before, after) in edits {
        if !seen.insert((name.clone(), param.clone())) { bail!("Duplicate event change: {name}.{param}"); }
        let Some(e) = event(fc, name) else { bail!("Unexpected event parameter: {name}.{param}") };
        let current = fc.events[e].params().and_then(|p| p.get(param)).cloned();
        if fc.events[e].params().is_none() || !before.matches(current.as_ref()) { bail!("Unexpected event parameter: {name}.{param}"); }
        let value = match (before, after) {
            (ParamValue::Int(_), ParamValue::Int(n)) if *n >= 0 => CValue::Int(*n as i32),
            (ParamValue::Str(_), ParamValue::Str(s)) if !s.is_empty() && !s.contains('\0') => CValue::Str(s.clone()),
            _ => bail!("Invalid parameter value."),
        };
        set_param(fc, e, param, value)?;
    }
    write(&flow)
}

/// Append a saved-flag action after each completed gift, keeping its continuation.
pub fn add_collection_markers(raw: &[u8], markers: &BTreeMap<String, String>) -> Result<(Vec<u8>, Vec<Value>)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let actor = ensure_actor(fc, "GameDataActor", gamedata_actor_params());
    fc.ensure_action(actor, "EventTriggerSetGameDataBool");
    let mut records = vec![];
    for (name, flag) in markers {
        let Some(original) = event(fc, name) else { bail!("Reward event without continuation: {name}") };
        if !matches!(fc.events[original].data, crate::evfl::EventData::Action { .. } | crate::evfl::EventData::Join { .. } | crate::evfl::EventData::SubFlow { .. }) {
            bail!("Reward event without continuation: {name}");
        }
        let marker_name = format!("RandoCollected_{name}");
        if has_event(fc, &marker_name) { bail!("Duplicate collection marker: {name}"); }
        let nxt = fc.events[original].nxt();
        let e = push_action(fc, &marker_name, actor, "EventTriggerSetGameDataBool",
            Some(container(&[("GameDataName", s(flag)), ("Index", i(-1)), ("Value", b(true))])), nxt);
        fc.events[original].set_nxt(Some(e));
        records.push(json!({"event": name, "marker": marker_name, "flag": flag}));
    }
    Ok((write(&flow)?, records))
}

pub fn starting_item_events(actors: &[String]) -> Vec<String> {
    let mut seen: std::collections::HashMap<&str, usize> = Default::default();
    actors.iter().map(|item| {
        let n = seen.entry(item).or_insert(0);
        *n += 1;
        if *n == 1 { format!("RandoStartItem_{item}") } else { format!("RandoStartItem_{item}_{n}") }
    }).collect()
}

/// Silently add pouch contents after event `after` (native cutscene action).
pub fn add_pouch_items(raw: &[u8], after: &str, actors: &[String]) -> Result<Vec<u8>> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let Some(anchor) = event(fc, after) else { bail!("Anchor event without continuation: {after}") };
    let actor = ensure_actor(fc, "PouchSystemActor", gamedata_actor_params());
    fc.ensure_action(actor, "EventTriggerAddOrRemovePouchContent");
    let mut previous = anchor;
    for (item, name) in actors.iter().zip(starting_item_events(actors)) {
        if has_event(fc, &name) { bail!("Duplicate starting item: {item}"); }
        let nxt = fc.events[previous].nxt();
        let e = push_action(fc, &name, actor, "EventTriggerAddOrRemovePouchContent",
            Some(container(&[("Num", i(1)), ("IsEquipDIrect", b(false)), ("IsSetMessageTargetActorName", b(false)),
                ("Actor", s(item)), ("IsGetEvent", b(false))])), nxt);
        fc.events[previous].set_nxt(Some(e));
        previous = e;
    }
    write(&flow)
}

/// A start value: a bool or an int GameData value.
#[derive(Clone, Debug, PartialEq)]
pub enum StartValue { Bool(bool), Int(i64) }

impl StartValue {
    pub fn json(&self) -> Value { match self { StartValue::Bool(b) => json!(b), StartValue::Int(n) => json!(n) } }
    pub fn from_json(v: &Value) -> Result<StartValue> {
        match v { Value::Bool(b) => Ok(StartValue::Bool(*b)), Value::Number(n) if n.is_i64() => Ok(StartValue::Int(n.as_i64().unwrap())), _ => bail!("Unsupported start value: {v}") }
    }
}

/// Write GameData values after event `after`, in name order.
pub fn add_start_values(raw: &[u8], after: &str, values: &BTreeMap<String, StartValue>) -> Result<Vec<u8>> {
    if values.is_empty() { return Ok(raw.to_vec()); }
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let Some(anchor) = event(fc, after) else { bail!("Anchor event without continuation: {after}") };
    let actor = ensure_actor(fc, "GameDataActor", gamedata_actor_params());
    let mut previous = anchor;
    for (key, value) in values {
        let name = format!("RandoStartValue_{key}");
        if has_event(fc, &name) { bail!("Duplicate start value: {key}"); }
        let (kind, v) = match value { StartValue::Bool(x) => ("EventTriggerSetGameDataBool", b(*x)), StartValue::Int(n) => ("EventTriggerSetGameDataInt", i(*n as i32)) };
        let nxt = fc.events[previous].nxt();
        let e = push_action(fc, &name, actor, kind, Some(container(&[("GameDataName", s(key)), ("Value", v), ("Index", i(-1))])), nxt);
        fc.events[previous].set_nxt(Some(e));
        previous = e;
    }
    write(&flow)
}
