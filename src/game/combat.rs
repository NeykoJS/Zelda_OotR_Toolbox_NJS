//! Native combat dependencies, read from map AI groups (game/combat.py).
use crate::pyv::{gs, int_of, list_of};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

const DEATH_OUTPUTS: &[&str] = &["Dead", "AllDestroyed", "IsDeadNotDelay", "IsDeadPerforming", "Request_Event_BossOut"];
const PASSAGE_REGIONS: &[(&str, &[&str])] = &[
    ("RoyalFamilyTomb_Common_eea8", &["Graveyard Royal Familys Tomb"]),
    ("Gimmick_DefeatEnemy_Open_03_c235", &["Sacred Forest Meadow"]),
];

pub fn module_path(logic: &str) -> String {
    let last = logic.rsplit('/').next().unwrap_or(logic);
    format!("Logic/{}.ainb", last.strip_suffix(".ain").unwrap_or(last))
}

/// Used defeat outputs in a native logic module (including module nodes).
pub fn death_signals(module: &Value) -> Vec<String> {
    let enemy_node = |node: &Value| -> bool {
        gs(node, "Name").contains("Enemy") || node.get("Properties").map(|p| list_of(p, "String").iter().any(|prop|
            gs(prop, "Name") == "InstanceName" && gs(prop, "Default Value").starts_with("Enemy_"))).unwrap_or(false)
    };
    let mut out = BTreeSet::new();
    for node in list_of(module, "Nodes") {
        if !enemy_node(node) { continue; }
        let Some(outputs) = node.get("Parameters").and_then(|p| p.get("Outputs")).and_then(Value::as_object) else { continue };
        for list in outputs.values() {
            for output in list.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                let name = gs(output, "Name");
                if crate::pyv::opt_truthy(output.get("Is Output")) && DEATH_OUTPUTS.contains(&name) {
                    out.insert(format!("{}.{}", gs(node, "Name"), name));
                }
            }
        }
    }
    out.into_iter().collect()
}

pub fn module_signals(logic: &str, read_module: &mut dyn FnMut(&str) -> Result<Value>, visited: &mut BTreeSet<String>) -> Result<Vec<String>> {
    if visited.contains(logic) { return Ok(vec![]); }
    visited.insert(logic.to_string());
    let module = read_module(logic)?;
    let mut signals: BTreeSet<String> = death_signals(&module).into_iter().map(|s| format!("{logic}:{s}")).collect();
    for node in list_of(&module, "Nodes") {
        let name = gs(node, "Name");
        let is_module = list_of(node, "Flags").iter().any(|f| f.as_str() == Some("Is Module"));
        if is_module && name.contains(".logic.") {
            signals.extend(module_signals(&module_path(name), read_module, visited)?);
        }
    }
    Ok(signals.into_iter().collect())
}

/// Enemy hash → native room evidence.
pub fn combat_dependencies(path: &str, root: &Value, read_module: &mut dyn FnMut(&str) -> Result<Value>) -> Result<HashMap<i128, Vec<Value>>> {
    let actors = list_of(root, "Actors");
    let mut by_hash: HashMap<i128, usize> = HashMap::new();
    for (i, a) in actors.iter().enumerate() { if let Some(h) = int_of(a.get("Hash")) { by_hash.insert(h, i); } }
    let mut result: HashMap<i128, Vec<Value>> = HashMap::new();
    for group in list_of(root, "AiGroups") {
        // dict insertion order of `actors` (hash → actor index)
        let mut order: Vec<i128> = vec![];
        let mut members: HashMap<i128, usize> = HashMap::new();
        for r in list_of(group, "References") {
            if let Some(h) = int_of(r.get("Reference")) {
                if let Some(&i) = by_hash.get(&h) { if members.insert(h, i).is_none() { order.push(h); } }
            }
        }
        for h in order.clone() {
            let counter = &actors[members[&h]];
            if gs(counter, "Gyaml").starts_with("Obj_EnemyCounter") {
                for link in list_of(counter, "Links") {
                    let Some(&t) = int_of(link.get("Dst")).and_then(|d| by_hash.get(&d)) else { continue };
                    if gs(&actors[t], "Gyaml").starts_with("Enemy_") {
                        let th = int_of(actors[t].get("Hash")).unwrap();
                        if members.insert(th, t).is_none() { order.push(th); }
                    }
                }
            }
        }
        let g = |h: &i128| gs(&actors[members[h]], "Gyaml");
        let enemies: Vec<i128> = order.iter().copied().filter(|h| g(h).starts_with("Enemy_")).collect();
        if enemies.is_empty() { continue; }
        let logic = module_path(gs(group, "Logic"));
        let mut visited = BTreeSet::new();
        let signals = module_signals(&logic, read_module, &mut visited)?;
        let counters = order.iter().any(|h| g(h).starts_with("Obj_EnemyCounter"));
        let shutters = order.iter().any(|h| g(h).contains("Shutter"));
        let chests = order.iter().any(|h| g(h).starts_with("Obj_TBox"));
        if !(!signals.is_empty() || counters || shutters || chests) { continue; }
        let name = logic.strip_prefix("Logic/").unwrap_or(&logic).split(".logic.").next().unwrap_or("").to_string();
        let mut targets: Vec<i128> = order.iter().copied().filter(|h| !enemies.contains(h)).collect();
        targets.sort();
        let evidence = json!({"id": format!("{path}#{}", crate::pyv::int_str(&group["Hash"])), "logic": logic,
            "signals": signals, "logic_modules": visited.into_iter().collect::<Vec<_>>(),
            "regions": PASSAGE_REGIONS.iter().find(|(n, _)| *n == name).map(|(_, r)| r.to_vec()).unwrap_or_default(),
            "targets": targets.iter().map(|h| h.to_string()).collect::<Vec<_>>()});
        for e in &enemies { result.entry(*e).or_default().push(evidence.clone()); }
    }
    Ok(result)
}
