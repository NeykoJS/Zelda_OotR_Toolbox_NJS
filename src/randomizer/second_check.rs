//! A second player for every solo seed: the generator proves a seed with its own rules, then the whole game is played
//! again with the tracker's, which hold the newest findings in the game. A seed that only the first can finish is drawn again.
use crate::randomizer::full_randomizer::FillContext;
use crate::tracker::auto_tracker::TrackerSession;
use anyhow::{bail, Result};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::Path;

pub fn flag(g: &str) -> u32 { crate::catalog::hashing::murmur3(&format!("sim.{g}")) }
pub fn owned(item: &str, n: i64) -> u32 { flag(&format!("{item}|{n}")) }

/// The tracker of a seed that is not written yet. `real`: the items its save would hold. Nothing is written on the disk.
pub fn session(name: &str, plan: &Value, real: &[String], options: &Map<String, Value>) -> Result<TrackerSession> {
    let item_of: HashMap<&str, &str> = plan["placements"].as_array().into_iter().flatten().map(|p| (p["id"].as_str().unwrap_or(""), p["item"].as_str().unwrap_or(""))).collect();
    let rows: Map<String, Value> = plan["checks"].as_array().into_iter().flatten().map(|p| {
        let g = p["id"].as_str().unwrap_or("");
        let item = item_of.get(g);
        (g.to_string(), json!({"collection": item.map(|_| json!({"type": "bool", "hash": flag(g).to_string()})), "item": item.unwrap_or(&""),
            "reward": "", "logic": p["logic"], "location": plan["matches"].get(g).map(|_| format!("Remake|{g}"))}))
    }).collect();
    let inventory: Vec<Value> = real.iter().flat_map(|i| (1..=if i == "Gold Skulltula Token" { 100 } else { 10 }).map(move |n| json!({"item": i, "count": n, "hash": owned(i, n).to_string()}))).collect();
    let seed = json!({"seed_id": format!("sim{name}"), "checks": plan["checks"], "tracking": {"seed_marker": "100", "checks": rows, "inventory": inventory, "souls": [],
        "logic": plan["tracking_logic"], "logic_world_sha256": crate::logic::world::WORLD.fingerprint(), "known_bool64": []}});
    let mut s = TrackerSession::new(Path::new(""), "sim", "x", None, Some(Path::new("oot-sim")), Some(&seed))?;
    s.manifest["settings"] = json!({"full": options});
    Ok(s)
}

/// The plan played to the end with the tracker's rules: is the game won, and the places that stay closed.
pub fn play(c: &FillContext, plan: &Value, placed: &HashMap<String, String>, options: &Map<String, Value>) -> Result<(bool, Vec<String>)> {
    let mut s = session("play", plan, &[], options)?;
    let (held, shut) = s.debug_play(&c.logic, &c.base, placed, c.starting.clone());
    if !s.logic_error().is_empty() { bail!("Tracker rules: {}", s.logic_error()); }
    Ok((held.get("Triforce").copied().unwrap_or(0) > 0, shut))
}

/// The tracker of a seed that has no placement yet: its rules, for the generator to follow them too.
pub fn rules(c: &FillContext) -> Result<TrackerSession> { session("rules", &c.rules_plan(), &[], &c.options) }
