//! Constant tables exported from the Python modules (tools/export_tables.py), embedded.
use once_cell::sync::Lazy;
use serde_json::{Map, Value};
use std::collections::HashMap;

macro_rules! table {
    ($name:literal) => { ($name, include_str!(concat!("../data/tables/", $name, ".json"))) };
}

const FILES: &[(&str, &str)] = &[
    table!("catalog.souls"), table!("catalog.keys"), table!("catalog.tokens"), table!("catalog.traps"),
    table!("catalog.ap_items"), table!("catalog.dungeons"), table!("catalog.songs"),
    table!("game.remake_world"), table!("game.check_names"), table!("game.item_forms"), table!("game.extra_sources"),
    table!("game.combat"), table!("game.underwater"), table!("game.resource_allocations"), table!("game.tracking_metadata"),
    table!("game.world_maps"), table!("randomizer.vanilla_checks"),
];

static TABLES: Lazy<HashMap<&'static str, Map<String, Value>>> = Lazy::new(|| {
    FILES.iter().map(|(n, t)| (*n, serde_json::from_str::<Value>(t).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default())).collect()
});

/// A constant of a Python module (`get("catalog.souls", "FAMILIES")`); Null when absent.
pub fn get(module: &str, name: &str) -> &'static Value {
    static NULL: Value = Value::Null;
    TABLES.get(module).and_then(|m| m.get(name)).unwrap_or(&NULL)
}

pub fn str_map(module: &str, name: &str) -> HashMap<String, String> {
    get(module, name).as_object().map(|m| m.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default()
}

pub fn str_list(module: &str, name: &str) -> Vec<String> {
    get(module, name).as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// Ordered (key, value) pairs of a dict constant (Python insertion order).
pub fn pairs(module: &str, name: &str) -> Vec<(String, Value)> {
    match get(module, name) {
        Value::Object(m) if m.contains_key("__pairs__") => m["__pairs__"].as_array().map(|a| a.iter().map(|p| (p[0].as_str().map(String::from).unwrap_or_else(|| p[0].to_string()), p[1].clone())).collect()).unwrap_or_default(),
        Value::Object(m) => m.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        _ => vec![],
    }
}
