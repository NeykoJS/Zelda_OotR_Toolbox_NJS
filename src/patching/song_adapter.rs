//! Songs as items: song cutscenes without their minigame, text-only gets (patching/song_adapter.py).
use super::flowedit::*;
use crate::catalog::songs::{is_song_actor, SONG_LOCATIONS};
use crate::evfl::{parse_flow, CValue, EntryPoint, EventData};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::collections::BTreeMap;

const SONG_FLAG_EVENTS: &[(&str, &[(&str, &str, &str)])] = &[("Sheik in Crater", &[("Dm_MelodyGet_Fire", "Event1", "IsGet.Item_Melody_FireBolero")])];
const TRIGGER_QUERIES: &[(&str, (&str, &[&str], &str))] = &[("Song from Windmill", ("Npc_Hylia_009_Adult", &["Event9", "Event17", "Event31", "Event69"], "IsGet.Item_Melody_StormSong"))];
const TEACHING_FLOW: &str = "Dm_SY_Ocarina";
const TEACHING_PREFIX: &str = "LearningOcarina";
pub const TEACHING_FLOW_PATH: &str = "Event/EventFlow/Dm_SY_Ocarina.bfevfl.zs";
pub const KEEP_ADD: &str = "keep_add";
const TEACHING_KEEP_ADD: [&str; 2] = ["LearningOcarinaPlayAuto", "LearningOcarinaPlayAutoForSeek"];
const TEACHING_KEPT: [&str; 1] = ["LearningOcarinaFollowExample"];
const TEACHING_REPLACED: [(&str, &str); 3] = [("LearningOcarinaPlayExample", "RandoLearningPrepare"),
    ("LearningOcarinaPlayAuto", "RandoLearningPlayAuto"), ("LearningOcarinaPlayAutoForSeek", "RandoLearningPlayAutoForSeek")];
const PLAY_AUTO_WAITS: [(i32, i32); 7] = [(0, 330), (1, 270), (2, 250), (3, 150), (4, 380), (5, 180), (12, 60)];
const GET_FLOW: &str = "GetPouchContent";
const GIVE_ENTRY: &str = "GetPouchContentByActorName";
const DISPLAY_ENTRY: &str = "DisplayGetByActorName";
const DISPLAY_ENTRIES: [&str; 2] = [DISPLAY_ENTRY, "DisplayRutoGetByActorName"];
const POSE_FLOW: &str = "Dm_SY_GetInEvent";
pub const TEXT_ONLY_SOURCES: [&str; 4] = ["song", "boss", "fairy", "quest"];
pub const SHUFFLE_MODES: [&str; 4] = ["shuffled", "dungeon", "any", "everywhere"];

fn wait_params() -> crate::evfl::Container { container(&[("IsWaitEnd", b(true)), ("Frames", i(1))]) }

pub fn location_flows(ap: &str) -> Result<Vec<String>> {
    for (location, stem, _, _, teaching) in SONG_LOCATIONS {
        if *location == ap { return Ok(match teaching { None => vec![stem.to_string()], Some(t) => t.iter().map(|s| s.to_string()).collect() }); }
    }
    bail!("Not a song location: {ap}")
}

pub fn display_event_name(event: &str) -> String { format!("RandoTextGet_{event}") }

fn replaced(entry: &str) -> Option<&'static str> { TEACHING_REPLACED.iter().find(|(a, _)| *a == entry).map(|(_, b)| *b) }

/// Apply the song operations of one flow.
pub fn patch_flow(raw: &[u8], ops: &Value) -> Result<Vec<u8>> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let mut wait: Option<(usize, usize)> = None;
    let mut to_wait = |fc: &mut crate::evfl::Flowchart, e: usize| -> Result<()> {
        if wait.is_none() {
            let actor = find_actor(fc, "EventSystemActor").ok_or_else(|| anyhow!("EventSystemActor missing from the song flow."))?;
            let act = fc.ensure_action(actor, "EventWait");
            wait = Some((actor, act));
        }
        let (actor, act) = wait.unwrap();
        let nxt = fc.events[e].nxt();
        fc.events[e].data = EventData::Action { nxt, actor, action: act, params: Some(wait_params()) };
        Ok(())
    };
    let teaching = &ops["teaching"];
    let mode = match teaching { Value::Null | Value::Bool(false) => None, Value::Bool(true) => Some(true), Value::String(s) if s == KEEP_ADD => Some(false), _ => bail!("Unknown song teaching mode.") };
    if let Some(full) = mode {
        let mut stripped = 0;
        for e in 0..fc.events.len() {
            let entry_name = match &fc.events[e].data {
                EventData::SubFlow { res_flowchart_name, entry_point_name, .. } if res_flowchart_name == TEACHING_FLOW && entry_point_name.starts_with(TEACHING_PREFIX) => entry_point_name.clone(),
                _ => continue,
            };
            if TEACHING_KEPT.contains(&entry_name.as_str()) || (!full && TEACHING_KEEP_ADD.contains(&entry_name.as_str())) { continue; }
            if let Some(r) = replaced(&entry_name) {
                if let EventData::SubFlow { entry_point_name, .. } = &mut fc.events[e].data { *entry_point_name = r.to_string(); }
            } else {
                to_wait(fc, e)?;
            }
            stripped += 1;
        }
        if stripped == 0 { bail!("No melody teaching found in the song flow."); }
    }
    for name in ops["neutralize"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let name = name.as_str().unwrap_or("");
        let e = event(fc, name).ok_or_else(|| anyhow!("Song flag event missing: {name}"))?;
        to_wait(fc, e)?;
    }
    for edit in ops["params"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let (name, p, before, after) = (edit[0].as_str().unwrap_or(""), edit[1].as_str().unwrap_or(""), edit[2].as_str().unwrap_or(""), edit[3].as_str().unwrap_or(""));
        let e = event(fc, name).ok_or_else(|| anyhow!("Unexpected song event parameter: {name}.{p}"))?;
        if param_str(fc, e, p) != Some(before) || after.is_empty() { bail!("Unexpected song event parameter: {name}.{p}"); }
        set_param(fc, e, p, s(after))?;
    }
    for get in ops["text_get"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let (name, actor, show) = (get[0].as_str().unwrap_or(""), get[1].as_str().unwrap_or(""), get[2].as_bool().unwrap_or(false));
        if actor.is_empty() { bail!("Invalid text-only item."); }
        let e = event(fc, name).ok_or_else(|| anyhow!("Give event that cannot show a text-only get: {name}"))?;
        match subflow_of(fc, e).map(|(f, en)| (f.to_string(), en.to_string())) {
            Some((f, en)) if f == GET_FLOW && DISPLAY_ENTRIES.contains(&en.as_str()) => continue,
            Some((f, en)) if f == GET_FLOW || f == POSE_FLOW => {
                if f == POSE_FLOW || en != GIVE_ENTRY {
                    if let EventData::SubFlow { res_flowchart_name, entry_point_name, params, .. } = &mut fc.events[e].data {
                        *res_flowchart_name = GET_FLOW.into(); *entry_point_name = GIVE_ENTRY.into();
                        *params = Some(container(&[("ActorName", s(actor))]));
                    }
                }
                // This entry opens the get window by itself, then adds the item: a second window showed the item twice.
                continue;
            }
            _ => {
                if !(actor_of(fc, e) == Some("PouchSystemActor") && action_of(fc, e) == Some("EventTriggerAddOrRemovePouchContent")) {
                    bail!("Give event that cannot show a text-only get: {name}");
                }
            }
        }
        if !show { continue; }
        let display = display_event_name(name);
        if has_event(fc, &display) { bail!("Text-only get already added: {name}"); }
        let nxt = fc.events[e].nxt();
        let shown = push_subflow(fc, &display, GET_FLOW, DISPLAY_ENTRY, Some(container(&[("ActorName", s(actor))])), nxt);
        fc.events[e].set_nxt(Some(shown));
    }
    write(&flow)
}

/// Dm_SY_Ocarina with the entries the patched song cutscenes call.
pub fn add_teaching_entries(raw: &[u8]) -> Result<Vec<u8>> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    if TEACHING_REPLACED.iter().any(|(_, r)| entry(fc, r).is_some()) { bail!("Teaching entries already added."); }
    for needed in ["PlayAuto_MelodyGet", "LightOff_NoPalette"].into_iter().chain(TEACHING_REPLACED.iter().map(|(a, _)| *a)) {
        if entry(fc, needed).is_none() { bail!("Dm_SY_Ocarina entry missing: {needed}"); }
    }
    let system = |fc: &crate::evfl::Flowchart, name: &str| find_actor(fc, name).ok_or_else(|| anyhow!("{TEACHING_FLOW} has no {name}."));
    let add_entry = |fc: &mut crate::evfl::Flowchart, name: &str, first: usize| {
        fc.entry_points.push(EntryPoint { name: name.into(), main_event: Some(first), variable_defs: vec![], sub_flow_event_indices: vec![] });
    };
    let gsa = system(fc, "GameSystemActor")?;
    let melody = push_action(fc, "RandoTeach_SetMelody", gsa, "EventTriggerPreparePlayExample", Some(container(&[("MelodyType", CValue::Argument("MelodyType".into()))])), None);
    add_entry(fc, "RandoLearningPrepare", melody);
    let play = push_subflow(fc, "RandoTeach_PlayAuto", "", "PlayAuto_MelodyGet", None, None);
    let light = push_subflow(fc, "RandoTeach_LightOff", "", "LightOff_NoPalette", None, None);
    let chooser = push_switch(fc, "RandoTeach_Melody", gsa, "EventQueryMelodyTypeForNormal", None, vec![]);
    let esa = system(fc, "EventSystemActor")?;
    let mut cases = vec![];
    for (melody_type, frames) in PLAY_AUTO_WAITS {
        let w = push_action(fc, &format!("RandoTeach_Wait{melody_type}"), esa, "EventWait", Some(container(&[("IsWaitEnd", b(true)), ("Frames", i(frames))])), Some(light));
        cases.push((melody_type as u32, w));
    }
    *fc.events[chooser].cases_mut().unwrap() = cases;
    fc.events[play].set_nxt(Some(chooser));
    add_entry(fc, "RandoLearningPlayAuto", play);
    let close = push_action(fc, "RandoTeach_SeekClose", gsa, "EventCloseMessageDialog", Some(container(&[("IsWaitEnd", b(true))])), None);
    let pause = push_action(fc, "RandoTeach_SeekWait", esa, "EventWait", Some(container(&[("IsWaitEnd", b(true)), ("Frames", i(30))])), None);
    let tune = push_action(fc, "RandoTeach_SeekTune", gsa, "EventTriggerPlayAutoFixedTune", Some(container(&[("IsLearningWarpMelodyDemo", b(true))])), None);
    fc.events[close].set_nxt(Some(pause));
    fc.events[pause].set_nxt(Some(tune));
    add_entry(fc, "RandoLearningPlayAutoForSeek", close);
    write(&flow)
}

/// 'display' (text window call) or 'silent' for one give event.
pub fn site_kind(raw: &[u8], ev: &str) -> Result<&'static str> {
    let flow = parse_flow(raw)?;
    let fc = flow.chart();
    if let Some(e) = event(fc, ev) {
        if let Some((f, en)) = subflow_of(fc, e) { if f == GET_FLOW && DISPLAY_ENTRIES.contains(&en) { return Ok("display"); } }
    }
    Ok("silent")
}

pub struct SongInput { pub source: String, pub ap: Vec<String>, pub before: String, pub after: String, pub variants: Vec<(String, String)> }

fn py_cmp(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::String(x), Value::String(y)) => x.cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Number(x), Value::Number(y)) => x.as_f64().partial_cmp(&y.as_f64()).unwrap_or(Ordering::Equal),
        (Value::Array(x), Value::Array(y)) => {
            for (p, q) in x.iter().zip(y.iter()) { let o = py_cmp(p, q); if o != Ordering::Equal { return o; } }
            x.len().cmp(&y.len())
        }
        _ => Ordering::Equal,
    }
}

/// Song operations per flow (resource path → ops) for the placed items.
pub fn plan_song_flows(placements: &[SongInput], tracking_flags: &BTreeMap<String, String>, shuffled_mode: Option<&str>,
                       paths: &dyn Fn(&str) -> Vec<String>, kind: &dyn Fn(&str, &str) -> Result<&'static str>) -> Result<Map<String, Value>> {
    let mut ops: Map<String, Value> = Map::new();
    fn flow_ops<'a>(ops: &'a mut Map<String, Value>, path: &str) -> &'a mut Map<String, Value> {
        ops.entry(path.to_string()).or_insert_with(|| json!({})).as_object_mut().unwrap()
    }
    fn push(ops: &mut Map<String, Value>, path: &str, key: &str, v: Value) {
        flow_ops(ops, path).entry(key.to_string()).or_insert_with(|| json!([])).as_array_mut().unwrap().push(v);
    }
    let text_gets = |ops: &mut Map<String, Value>, p: &SongInput, after: &str| -> Result<()> {
        let mut shown = false;
        for (r, e) in &p.variants { if kind(r, e)? == "display" { shown = true; break; } }
        for (r, e) in &p.variants { push(ops, r, "text_get", json!([e, after, !shown])); }
        Ok(())
    };
    for (ap, ..) in SONG_LOCATIONS {
        for stem in location_flows(ap)? { for path in paths(&stem) { flow_ops(&mut ops, &path).insert("teaching".into(), json!(KEEP_ADD)); } }
    }
    for p in placements {
        if p.source == "song" {
            let ap = &p.ap[0];
            if p.after != p.before {
                for stem in location_flows(ap)? { for path in paths(&stem) { flow_ops(&mut ops, &path).insert("teaching".into(), json!(true)); } }
                text_gets(&mut ops, p, &p.after)?;
                for (_, list) in SONG_FLAG_EVENTS.iter().filter(|(a, _)| a == ap) {
                    for (stem, ev, flag) in list.iter() {
                        for path in paths(stem) {
                            if is_song_actor(&p.after) { push(&mut ops, &path, "params", json!([ev, "GameDataName", flag, format!("IsGet.{}", p.after)])); }
                            else { push(&mut ops, &path, "neutralize", json!(ev)); }
                        }
                    }
                }
            }
        } else if is_song_actor(&p.after) && p.after != p.before {
            if !TEXT_ONLY_SOURCES.contains(&p.source.as_str()) { bail!("A song cannot be given by this source: {}", p.source); }
            text_gets(&mut ops, p, &p.after)?;
        }
    }
    if shuffled_mode.map(|m| SHUFFLE_MODES.contains(&m)).unwrap_or(false) {
        for (ap, (stem, events, flag)) in TRIGGER_QUERIES {
            let Some(own) = tracking_flags.get(*ap).filter(|f| !f.is_empty()) else { continue };
            for path in paths(stem) { for e in events.iter() { push(&mut ops, &path, "params", json!([e, "GameDataName", flag, own])); } }
        }
    }
    for value in ops.values_mut() {
        for key in ["text_get", "params", "neutralize"] {
            if let Some(Value::Array(list)) = value.get_mut(key) { list.sort_by(py_cmp); }
        }
    }
    let mut sorted: Vec<(String, Value)> = ops.into_iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(sorted.into_iter().collect())
}
