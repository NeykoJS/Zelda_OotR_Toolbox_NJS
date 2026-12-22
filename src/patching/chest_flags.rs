//! Per-chest opening flags (patching/chest_flags.py).
use crate::evfl::{parse_flow, EntryPoint, EventData};
use crate::formats::byml::{self, ix, k, Change, Node};
use crate::patching::flowedit::{b, container, ensure_actor, gamedata_actor_params, i, s};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const EVENT_SETTINGS: &str = "RSDB/EventSetting.Product.111.rstbl.byml.zs";
pub const ANALYZED: &str = "RSDB/GameAnalyzedEventInfo.Product.111.rstbl.byml.zs";
const PREFIX: &str = "RandoChest_";
const FLOWS: &str = "Event/EventFlow/";
const BIG_CHESTS: [&str; 2] = ["Obj_TBox_A_02", "Obj_TBox_A_03"];

#[derive(Clone, Debug)]
pub struct Variant { pub resource: String, pub index: usize, pub before: Option<String> }
#[derive(Clone, Debug)]
pub struct Record { pub id: String, pub event: String, pub base: String, pub entry: String, pub flow: String, pub flag: String, pub variants: Vec<Variant> }
impl Record {
    pub fn json(&self) -> Value {
        json!({"id": self.id, "event": self.event, "base": self.base, "entry": self.entry, "flow": self.flow, "flag": self.flag,
            "variants": self.variants.iter().map(|v| json!({"resource": v.resource, "index": v.index, "before": v.before})).collect::<Vec<_>>()})
    }
}

fn default_event(gyaml: &str) -> &'static str { if BIG_CHESTS.iter().any(|b| gyaml.starts_with(b)) { "Dm_SY_Treasurebox" } else { "Dm_SY_TreasureboxSmall" } }
pub fn flag_name(identity: &str, gid: &str) -> String { format!("RandoCheck.{}.{gid}", &identity[..16]) }

/// (resource, index) pairs of a placement's `variants` (pairs or objects with `index`).
fn variant_pairs(v: &Value) -> Vec<(String, usize)> {
    v.as_array().map(|a| a.iter().filter_map(|x| match x {
        Value::Array(p) if p.len() == 2 => Some((p[0].as_str()?.to_string(), p[1].as_u64()? as usize)),
        Value::Object(o) => Some((o.get("resource")?.as_str()?.to_string(), o.get("index")?.as_u64()? as usize)),
        _ => None,
    }).collect()).unwrap_or_default()
}

/// Placement-like (id, variants) of the matched chests left in place.
pub fn vanilla_placements(matches: &Value, placements: &[Value]) -> Vec<(String, Vec<(String, usize)>)> {
    let placed: HashSet<&str> = placements.iter().filter_map(|p| p["id"].as_str()).collect();
    let mut out = Vec::new();
    let Some(m) = matches.as_object() else { return out };
    let mut ids: Vec<&String> = m.keys().collect();
    ids.sort();
    for gid in ids {
        let entry = &m[gid];
        if placed.contains(gid.as_str()) || entry.get("source").and_then(|v| v.as_str()).unwrap_or("chest") != "chest" { continue; }
        let vars = entry.get("variants");
        if !vars.map(crate::pyv::truthy).unwrap_or(false) { continue; }
        let pairs: Vec<(String, usize)> = vars.unwrap().as_array().unwrap().iter().filter(|v| v.get("index").is_some())
            .map(|v| (v["resource"].as_str().unwrap_or("").to_string(), v["index"].as_u64().unwrap_or(0) as usize)).collect();
        out.push((gid.clone(), pairs));
    }
    out
}

/// placements: (id, source, variants). Returns (records, skipped).
pub fn plan_records(placements: &[(String, String, Vec<(String, usize)>)], map_root: &dyn Fn(&str) -> Result<Node>, identity: &str,
                    settings_rows: &HashMap<String, Node>) -> Result<(Vec<Record>, BTreeMap<String, String>)> {
    let mut records = Vec::new();
    let mut skipped = BTreeMap::new();
    let mut roots: HashMap<String, Node> = HashMap::new();
    for (gid, source, pvariants) in placements {
        if source != "chest" || pvariants.is_empty() { continue; }
        let mut variants = Vec::new();
        let mut bases: Vec<Option<String>> = Vec::new();
        for (resource, index) in pvariants {
            if !roots.contains_key(resource) { roots.insert(resource.clone(), map_root(resource)?); }
            let actor = roots[resource].get("Actors").and_then(|a| a.as_arr()).and_then(|a| a.get(*index)).ok_or_else(|| anyhow!("actor {resource} {index}"))?;
            let gyaml = actor.get("Gyaml").and_then(|v| v.as_str()).unwrap_or("");
            let hash = actor.get("Hash").and_then(|h| h.as_u64()).map(|h| h.to_string()).unwrap_or_default();
            if !(gyaml.starts_with("Obj_TBox") || (gid.starts_with("Market#") && crate::game::remake_world::is_treasure_game_reward(gyaml, &hash))) {
                if !bases.contains(&None) { bases.push(None); }
                continue;
            }
            let current = actor.get("Dynamic").and_then(|d| d.get("GetEventName")).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
            let base = Some(current.clone().unwrap_or_else(|| default_event(gyaml).to_string()));
            if !bases.contains(&base) { bases.push(base); }
            variants.push(Variant { resource: resource.clone(), index: *index, before: actor.get("Dynamic").and_then(|d| d.get("GetEventName")).and_then(|v| v.as_str()).map(String::from) });
        }
        if bases.len() != 1 || bases.contains(&None) { skipped.insert(gid.clone(), "variants without one chest event".to_string()); continue; }
        let base = bases.pop().unwrap().unwrap();
        let row = settings_rows.get(&base);
        let ff = row.and_then(|r| r.get("FlowchartFileName")).and_then(|v| v.as_str()).unwrap_or("");
        if row.is_none() || !ff.ends_with(".evfc") { skipped.insert(gid.clone(), format!("unknown event {base}")); continue; }
        let flow = ff.rsplit('/').next().unwrap();
        let flow = &flow[..flow.len() - ".evfc".len()];
        records.push(Record { id: gid.clone(), event: format!("{PREFIX}{}", gid.rsplit('#').next().unwrap()), base: base.clone(),
            entry: row.unwrap().get("EntryPointName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            flow: format!("{FLOWS}{flow}.bfevfl.zs"), flag: flag_name(identity, gid), variants });
    }
    let names: HashSet<&String> = records.iter().map(|r| &r.event).collect();
    if names.len() != records.len() || names.iter().any(|n| settings_rows.contains_key(*n)) { bail!("Chest event name collision."); }
    Ok((records, skipped))
}

pub fn map_edits(records: &[Record]) -> BTreeMap<String, Vec<Change>> {
    let mut edits: BTreeMap<String, Vec<Change>> = BTreeMap::new();
    for r in records {
        for v in &r.variants {
            edits.entry(v.resource.clone()).or_default().push(Change::string(vec![k("Actors"), ix(v.index), k("Dynamic"), k("GetEventName")], v.before.as_deref(), &r.event));
        }
    }
    edits
}

fn row_id(n: &Node) -> String { n.get("__RowId").and_then(|v| v.as_str()).unwrap_or("").to_string() }
fn set_str(n: &mut Node, key: &str, v: &str) -> Result<()> {
    *n.get_mut(key).ok_or_else(|| anyhow!("row key {key}"))? = Node::Str(v.to_string());
    Ok(())
}

pub fn add_rows(raw: &[u8], records: &[Record]) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    let rows = doc.root.as_arr_mut().ok_or_else(|| anyhow!("rows"))?;
    let mut by_id: HashMap<String, usize> = rows.iter().enumerate().map(|(i, r)| (row_id(r), i)).collect();
    for r in records {
        if by_id.contains_key(&r.event) { bail!("EventSetting row already present: {}", r.event); }
        let mut row = rows[*by_id.get(&r.base).ok_or_else(|| anyhow!("base row {}", r.base))?].clone();
        set_str(&mut row, "__RowId", &r.event)?;
        set_str(&mut row, "EntryPointName", &r.event)?;
        rows.push(row);
        by_id.insert(r.event.clone(), rows.len() - 1);
    }
    rows.sort_by(|a, b| row_id(a).cmp(&row_id(b)));
    Ok(byml::dump(&doc))
}

pub fn add_analyzed_rows(raw: &[u8], records: &[Record]) -> Result<(Vec<u8>, usize)> {
    let mut doc = byml::load(raw)?;
    let rows = doc.root.as_arr_mut().ok_or_else(|| anyhow!("rows"))?;
    let mut by_id: HashMap<String, usize> = rows.iter().enumerate().map(|(i, r)| (row_id(r), i)).collect();
    let mut added = 0;
    for r in records {
        if by_id.contains_key(&r.event) { bail!("GameAnalyzedEventInfo row already present: {}", r.event); }
        let Some(base) = by_id.get(&r.base) else { continue };
        let mut row = rows[*base].clone();
        set_str(&mut row, "__RowId", &r.event)?;
        rows.push(row);
        by_id.insert(r.event.clone(), rows.len() - 1);
        added += 1;
    }
    rows.sort_by(|a, b| row_id(a).cmp(&row_id(b)));
    Ok((byml::dump(&doc), added))
}

pub fn add_entries(raw: &[u8], records: &[&Record]) -> Result<Vec<u8>> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let entries: HashSet<String> = fc.entry_points.iter().map(|e| e.name.clone()).collect();
    let events: HashSet<String> = fc.events.iter().map(|e| e.name.clone()).collect();
    let actor = ensure_actor(fc, "GameDataActor", gamedata_actor_params());
    let action = fc.ensure_action(actor, "EventTriggerSetGameDataBool");
    for r in records {
        if !entries.contains(&r.entry) { bail!("Chest entry point missing: {}/{}", r.flow, r.entry); }
        let run_name = format!("{}_Run", r.event);
        if entries.contains(&r.event) || events.contains(&r.event) || events.contains(&run_name) { bail!("Chest entry point already present: {}", r.event); }
        let mark = fc.push_event(&r.event, EventData::Action { nxt: None, actor, action,
            params: Some(container(&[("GameDataName", s(&r.flag)), ("Index", i(-1)), ("Value", b(true))])) });
        let run = fc.push_event(&run_name, EventData::SubFlow { nxt: None, params: None, res_flowchart_name: String::new(), entry_point_name: r.entry.clone() });
        fc.events[mark].set_nxt(Some(run));
        fc.entry_points.push(EntryPoint { name: r.event.clone(), main_event: Some(mark), variable_defs: vec![], sub_flow_event_indices: vec![] });
    }
    flow.write()
}

pub fn by_flow(records: &[Record]) -> BTreeMap<String, Vec<&Record>> {
    let mut m: BTreeMap<String, Vec<&Record>> = BTreeMap::new();
    for r in records { m.entry(r.flow.clone()).or_default().push(r); }
    m
}
