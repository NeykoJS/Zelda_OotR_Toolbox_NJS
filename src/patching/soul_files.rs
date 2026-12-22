//! Enemy souls: their pouch actors, flags, texts, BoolExps and enemy Presence edits (second half of patching/soul_adapter.py).
use crate::catalog::hashing::murmur3;
use crate::catalog::souls::{self, flag_prefix, soul_actor, soul_event_ain, soul_event_member, soul_event_name, soul_name};
use crate::formats::byml::{self, After, Before, Change, Node, PathKey};
use crate::patching::item_build::{build_item_files, Files, ItemSpec, NewFiles, ReadRaw};
use anyhow::{bail, Result};
use serde_json::Value;
use std::collections::BTreeMap;

pub const MODEL: &str = "Obj_Spirit_Poe";

pub fn soul_messages(item: &str, language: &str) -> Vec<(&'static str, String)> {
    if language.ends_with("fr") {
        let name = soul_name(item, true);
        return vec![("Name", format!("Âme : {name}")),
            ("Caption", format!("L'âme des monstres « {name} ».\nSans elle, ces ennemis n'apparaissent pas.")),
            ("GetMessage", format!("Vous avez obtenu l'âme : {name} !")),
            ("GetCaption", "Ces monstres peuvent désormais apparaître.".to_string())];
    }
    let name = soul_name(item, false);
    vec![("Name", format!("Soul: {name}")),
        ("Caption", format!("The soul of the \"{name}\" monsters.\nWithout it, these enemies do not appear.")),
        ("GetMessage", format!("You got the soul: {name}!")),
        ("GetCaption", "These monsters can now appear.".to_string())]
}

pub fn build_soul_files(read_raw: ReadRaw, soul_items: &[String], message_archives: &[String]) -> Result<(Files, NewFiles)> {
    let specs = soul_items.iter().map(|item| {
        let actor = soul_actor(item);
        let it = item.clone();
        ItemSpec { actor: actor.clone(), model: MODEL.into(), event_name: soul_event_name(&actor), event_member: soul_event_member(&actor),
            event_ain: soul_event_ain(&actor), texts: Box::new(move |lang| soul_messages(&it, lang)),
            model_info: vec![], files: vec![], components: vec![], actor_info: vec![] }
    }).collect();
    build_item_files(read_raw, specs, message_archives)
}

pub fn is_boss_soul(key: &str) -> bool {
    souls::families().into_iter().find(|f| f.0 == key).map(|f| f.3.map(|b| !b.is_empty()).unwrap_or(false)).unwrap_or(false)
}

const EXPRESSION_PREFIX: &str = "RandoSoul.";

fn s(v: &Value) -> &str { v.as_str().unwrap_or("") }
fn truthy(v: &Value) -> bool { crate::pyv::truthy(v) }

pub fn soul_expression(flag: &str, vanilla: &Value) -> String {
    let negation = if truthy(&vanilla["IsNegation"]) { ".Not" } else { "" };
    format!("{EXPRESSION_PREFIX}{}.{}{negation}", &flag[flag_prefix().len()..], s(&vanilla["FlagName"]))
}

fn expression_program(flag: &str, vanilla: &Value, kind: &str) -> Vec<Vec<u64>> {
    let push = if kind == "Bool" { 0 } else { 10 };
    let mut program = vec![vec![0, murmur3(flag) as u64], vec![push, murmur3(s(&vanilla["FlagName"])) as u64]];
    if truthy(&vanilla["IsNegation"]) { program.push(vec![5]); }
    program.push(vec![3]);
    program
}

fn hash_of(e: &Node) -> Option<u64> { e.get("Hash").and_then(|v| v.as_u64()) }

pub fn add_soul_expressions(gamedata_raw: &[u8], edits: &[Value]) -> Result<Vec<u8>> {
    let mut document = byml::load(gamedata_raw)?;
    let mut kinds: BTreeMap<u64, &str> = BTreeMap::new();
    for kind in ["Bool", "BoolExp"] {
        for e in document.root.get("Data").and_then(|d| d.get(kind)).and_then(|v| v.as_arr()).map(|a| a.as_slice()).unwrap_or(&[]) {
            if let Some(h) = hash_of(e) { kinds.insert(h, kind); }
        }
    }
    let mut programs: BTreeMap<String, Vec<Vec<u64>>> = BTreeMap::new();
    for edit in edits {
        let vanilla = &edit["vanilla"];
        if vanilla.is_null() { continue; }
        let name = soul_expression(s(&edit["flag"]), vanilla);
        let Some(kind) = kinds.get(&(murmur3(s(&vanilla["FlagName"])) as u64)) else { bail!("Soul enemy condition not in the game data: {name}") };
        let program = expression_program(s(&edit["flag"]), vanilla, kind);
        if programs.entry(name.clone()).or_insert_with(|| program.clone()) != &program { bail!("Two programs for one soul condition: {name}"); }
    }
    if programs.is_empty() { return Ok(gamedata_raw.to_vec()); }
    let data = document.root.get_mut("Data").unwrap();
    let mut known = std::collections::BTreeSet::new();
    if let Node::Map(m) = &*data { for (_, entries) in m { for e in entries.as_arr().map(|a| a.as_slice()).unwrap_or(&[]) { if let Some(h) = hash_of(e) { known.insert(h); } } } }
    let bools: std::collections::BTreeSet<u64> = data.get("Bool").and_then(|v| v.as_arr()).map(|a| a.iter().filter_map(hash_of).collect()).unwrap_or_default();
    for (name, program) in &programs {
        let h = murmur3(name) as u64;
        if known.contains(&h) { bail!("Soul condition name collision: {name}"); }
        if !bools.contains(&program[0][1]) { bail!("Soul flag missing for: {name}"); }
        let entry = Node::Map(vec![("Hash".into(), Node::U32(h as u32)), ("ResetTypeValue".into(), Node::Int(0)), ("SaveFileIndex".into(), Node::Int(-1)),
            ("Values".into(), Node::Arr(program.iter().map(|step| Node::Arr(step.iter().map(|v| Node::U64(*v)).collect())).collect()))]);
        data.get_mut("BoolExp").and_then(|v| v.as_arr_mut()).ok_or_else(|| anyhow::anyhow!("BoolExp"))?.push(entry);
        known.insert(h);
    }
    Ok(byml::dump(&document))
}

fn before(v: &Value) -> Before {
    match v { Value::Null => Before::Absent, Value::Bool(b) => Before::Bool(*b), other => Before::Str(s(other).to_string()) }
}

/// BYML edits giving every soul-bound enemy its soul Presence.
pub fn presence_changes(edits: &[Value], maps: &crate::game::remake_world::Maps) -> Result<Vec<(String, Vec<Change>)>> {
    let mut changes: Vec<(String, Vec<Change>)> = vec![];
    for edit in edits {
        let resource = s(&edit["resource"]);
        let index = edit["index"].as_u64().unwrap_or(0) as usize;
        let actor = maps.get(resource).map(|m| &m.root["Actors"][index]).unwrap_or(&Value::Null);
        let vanilla = &edit["vanilla"];
        let hash = match &actor["Hash"] { Value::Number(n) => n.to_string(), other => s(other).to_string() };
        if s(&actor["Gyaml"]) != s(&edit["actor"]) || hash != s(&edit["hash"]) || actor["Presence"] != *vanilla {
            bail!("Unexpected enemy for souls: {}", s(&edit["hash"]));
        }
        let flag = s(&edit["flag"]);
        let key = s(&edit["soul"]);
        let (flag_name, lazy) = if vanilla.is_null() { (flag.to_string(), is_boss_soul(key)) }
            else { (soul_expression(flag, vanilla), truthy(&vanilla["IsCheckLazy"]) || is_boss_soul(key)) };
        let presence: [(&str, After); 3] = [("FlagName", After::Str(flag_name.clone())), ("IsNegation", After::Bool(false)), ("IsCheckLazy", After::Bool(lazy))];
        let pos = match changes.iter().position(|(r, _)| r == resource) { Some(p) => p, None => { changes.push((resource.to_string(), vec![])); changes.len() - 1 } };
        for (name, after) in presence {
            let old = &vanilla[name];
            let same = match (&after, old) { (After::Str(a), Value::String(b)) => a == b, (After::Bool(a), Value::Bool(b)) => a == b, _ => false };
            if !vanilla.is_null() && same { continue; }
            changes[pos].1.push(Change {
                path: vec![PathKey::Key("Actors".into()), PathKey::Index(index), PathKey::Key("Presence".into()), PathKey::Key(name.into())],
                before: before(old), after });
        }
    }
    Ok(changes)
}
