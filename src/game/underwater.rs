//! Which map spots lie under water (game/underwater.py).
use crate::game::remake_world::{map_age, Maps};
use crate::pyv::{dict_of, gs, list_of, num};
use indexmap::IndexMap;
use serde_json::Value;
use std::collections::HashMap;

pub const MIN_DEPTH: f64 = 0.3;
pub const MAX_DEPTH: f64 = 40.0;
pub const RIVER_FLAG: &str = "IsInZoraRiver";
pub const DEEP_SOURCES: &[&str] = &["crates"];
pub const DEEP_DEPTH: f64 = 2.0;

type M3 = [[f64; 3]; 3];
pub struct Plane { translate: Vec<f64>, rotation: M3, scale: [f64; 3], low: [f64; 3], high: [f64; 3] }
/// (low, high) model box of an actor.
pub type Boxes = HashMap<String, ([f64; 3], [f64; 3])>;

fn rotation(rotate: Option<&Value>) -> M3 {
    let r: Vec<f64> = rotate.filter(|r| crate::pyv::truthy(r)).and_then(Value::as_array)
        .map(|a| a.iter().take(3).map(|x| num(x).unwrap_or(0.0)).collect()).unwrap_or_else(|| vec![0.0, 0.0, 0.0]);
    let (cx, sx, cy, sy, cz, sz) = (r[0].cos(), r[0].sin(), r[1].cos(), r[1].sin(), r[2].cos(), r[2].sin());
    let rx = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let ry = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let rz = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    let mul = |a: &M3, b: &M3| -> M3 {
        let mut m = [[0.0; 3]; 3];
        for i in 0..3 { for j in 0..3 {
            // sum() starts at int 0: 0 + a + b + c, same order.
            m[i][j] = 0.0 + a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        } }
        m
    };
    mul(&rz, &mul(&ry, &rx))
}

fn scale(value: Option<&Value>) -> [f64; 3] {
    match value {
        Some(v @ Value::Number(_)) | Some(v @ Value::Bool(_)) => { let x = num(v).unwrap(); [x, x, x] }
        Some(Value::Array(a)) if !a.is_empty() => {
            let mut s = [1.0; 3];
            for (i, x) in a.iter().take(3).enumerate() { s[i] = num(x).unwrap_or(1.0); }
            s
        }
        _ => [1.0, 1.0, 1.0],
    }
}

pub fn water_planes(root: &Value, boxes: &Boxes) -> Vec<Plane> {
    let mut planes = vec![];
    for actor in list_of(root, "Actors") {
        let name = gs(actor, "Gyaml");
        if !name.contains("WaterPlane") { continue; }
        let Some((low, high)) = boxes.get(name) else { continue };
        let Some(t) = actor.get("Translate").filter(|t| crate::pyv::truthy(t)) else { continue };
        let translate: Vec<f64> = t.as_array().map(|a| a.iter().map(|x| num(x).unwrap_or(f64::NAN)).collect()).unwrap_or_default();
        planes.push(Plane { translate, rotation: rotation(actor.get("Rotate")), scale: scale(actor.get("Scale")), low: *low, high: *high });
    }
    planes
}

pub fn water_depth(position: &[f64], planes: &[Plane]) -> Option<f64> {
    let mut deepest: Option<f64> = None;
    for p in planes {
        let delta: Vec<f64> = (0..3).map(|i| position[i] - p.translate[i]).collect();
        let local: Vec<f64> = (0..3).map(|i| {
            let s = 0.0 + p.rotation[0][i] * delta[0] + p.rotation[1][i] * delta[1] + p.rotation[2][i] * delta[2];
            s / if p.scale[i] != 0.0 { p.scale[i] } else { 1.0 }
        }).collect();
        if !(p.low[0] <= local[0] && local[0] <= p.high[0] && p.low[2] <= local[2] && local[2] <= p.high[2]) { continue; }
        let depth = (p.high[1] - local[1]) * (if p.scale[1] != 0.0 { p.scale[1] } else { 1.0 }).abs();
        if MIN_DEPTH < depth && depth <= MAX_DEPTH && deepest.map(|d| depth > d).unwrap_or(true) { deepest = Some(depth); }
    }
    deepest
}

pub fn mark_entries(maps: &Maps, entries: &mut IndexMap<String, Value>, boxes: &Boxes) -> usize {
    let mut planes: HashMap<String, Vec<Plane>> = HashMap::new();
    let mut marked = 0;
    for entry in entries.values_mut() {
        if entry.get("form").and_then(Value::as_str) != Some("world") { continue; }
        let Some(variants) = entry.get_mut("variants").and_then(Value::as_array_mut) else { continue };
        for variant in variants.iter_mut() {
            let resource = gs(variant, "resource").to_string();
            let Some(map) = maps.get(&resource) else { continue };
            let Some(index) = crate::pyv::int_of(variant.get("index")) else { continue };
            let actors = list_of(&map.root, "Actors");
            if index < 0 || index as usize >= actors.len() { continue; }
            let actor = &actors[index as usize];
            let river = dict_of(actor, "Dynamic").and_then(|d| d.get(RIVER_FLAG)) == Some(&Value::Bool(true));
            let pl = planes.entry(resource.clone()).or_insert_with(|| water_planes(&map.root, boxes));
            let covered = || -> bool {
                actor.get("Translate").filter(|t| crate::pyv::truthy(t)).and_then(Value::as_array)
                    .map(|a| { let p: Vec<f64> = a.iter().map(|x| num(x).unwrap_or(f64::NAN)).collect(); water_depth(&p, pl).is_some() })
                    .unwrap_or(false)
            };
            if river || covered() {
                crate::pyv::set_key(variant, "underwater", Value::Bool(true));
                marked += 1;
            }
        }
    }
    marked
}

fn layer(resource: &str) -> (String, Option<&'static str>) {
    let parts: Vec<&str> = resource.split('/').collect();
    (if parts.len() > 1 { parts[1].to_string() } else { resource.to_string() }, map_age(resource))
}

pub fn mark_deep(maps: &Maps, entries: &mut IndexMap<String, Value>, boxes: &Boxes) -> usize {
    let mut layers: HashMap<(String, Option<&str>), Vec<Plane>> = HashMap::new();
    for (resource, data) in maps { layers.entry(layer(resource)).or_default().extend(water_planes(&data.root, boxes)); }
    let mut marked = 0;
    for entry in entries.values_mut() {
        if !DEEP_SOURCES.contains(&gs(entry, "source")) { continue; }
        let Some(variants) = entry.get_mut("variants").and_then(Value::as_array_mut) else { continue };
        for variant in variants.iter_mut() {
            let resource = gs(variant, "resource").to_string();
            let Some(position) = crate::pyv::pos3(variant.get("position")) else { continue };
            if resource.is_empty() { continue; }
            let empty = vec![];
            let depth = water_depth(&position, layers.get(&layer(&resource)).unwrap_or(&empty));
            if depth.map(|d| d >= DEEP_DEPTH).unwrap_or(false) {
                crate::pyv::set_key(variant, "deep", Value::Bool(true));
                marked += 1;
            }
        }
    }
    marked
}

pub fn drop_child_deep(entries: &mut IndexMap<String, Value>) -> Vec<String> {
    let mut removed = vec![];
    let gids: Vec<String> = entries.keys().cloned().collect();
    for gid in gids {
        let entry = &entries[&gid];
        let variants = list_of(entry, "variants");
        let kept: Vec<Value> = variants.iter().filter(|v| !(crate::pyv::opt_truthy(v.get("deep"))
            && map_age(gs(v, "resource")) == Some("child"))).cloned().collect();
        if kept.len() == variants.len() { continue; }
        if !kept.is_empty() { entries.get_mut(&gid).unwrap()["variants"] = Value::Array(kept); }
        else { entries.shift_remove(&gid); removed.push(gid); }
    }
    removed
}
