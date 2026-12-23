//! French names of zones, checks, items and dungeons (assets/labels_fr.json), from the
//! remake's English names. A name missing from the table gets a word-by-word fallback.
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;

struct Table { zones: HashMap<String, String>, checks: HashMap<String, String>, items: HashMap<String, String>, dungeons: HashMap<String, String> }

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("../../assets/labels_fr.json")).unwrap_or(Value::Null);
    let map = |k: &str| -> HashMap<String, String> {
        v.get(k).and_then(|m| m.as_object()).map(|m| m.iter().map(|(a, b)| (a.clone(), b.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default()
    };
    Table { zones: map("zones"), checks: map("checks"), items: map("items"), dungeons: map("dungeons") }
});

pub fn zone(code: &str) -> String {
    if let Some(z) = TABLE.zones.get(code) { return z.clone(); }
    let english = crate::game::remake_world::zone_label(code);
    TABLE.zones.iter().find(|(k, _)| crate::game::remake_world::zone_label(k) == english).map(|(_, v)| v.clone()).unwrap_or(english)
}

/// The zone a map arrow leads to: « Vers Forêt Kokiri » → `KokiriForest`.
pub fn zone_of_arrow(label: &str) -> Option<&'static str> {
    let name = label.strip_prefix("Vers ")?;
    // The remake's own spelling of the Wasteland comes with a corrected twin: the shorter list wins.
    TABLE.zones.iter().filter(|(k, v)| v.as_str() == name && k.as_str() != "HauntedWasteland").map(|(k, _)| k.as_str()).next()
}

pub fn item(name: &str) -> String { TABLE.items.get(name).cloned().unwrap_or_else(|| name.to_string()) }
pub fn item_names() -> impl Iterator<Item = (&'static String, &'static String)> { TABLE.items.iter() }
pub fn dungeon(name: &str) -> String { TABLE.dungeons.get(name).cloned().unwrap_or_else(|| name.to_string()) }

/// French name of a check when the table has it.
pub fn known_check(name: &str) -> Option<String> { TABLE.checks.get(name).cloned() }

/// (French name, age tag) of a check: "Enfant" / "Adulte" when the English name says so.
pub fn check(name: &str) -> (String, Option<&'static str>) {
    let age = if name.contains("(child)") || name.ends_with("as Child") { Some("Enfant") } else if name.contains("(adult)") || name.ends_with("as Adult") { Some("Adulte") } else { None };
    if let Some(fr) = TABLE.checks.get(name) { return (fr.clone(), age); }
    (fallback(name), age)
}

const PREFIXES: [&str; 32] = ["KF", "LW", "SFM", "HF", "LLR", "Market", "ToT", "HC", "Kak", "Graveyard", "DMT", "GC", "DMC", "ZR", "ZD", "ZF", "LH", "GV",
    "Fortress", "Hideout", "Wasteland", "Colossus", "DT", "DC", "Jabu", "FoT", "FiT", "WT", "Shadow", "SpT", "Well", "IC"];

fn fallback(name: &str) -> String {
    let mut words: Vec<&str> = name.split_whitespace().collect();
    if words.len() > 1 && (PREFIXES.contains(&words[0]) || words[0] == "GTG") { words.remove(0); }
    let text = words.join(" ").replace("(child)", "").replace("(adult)", "");
    let swaps = [("GS ", "Skulltula : "), (" Freestanding PoH", " : quart de cœur"), (" PoH", " : quart de cœur"), ("Great Fairy Reward", "Grande fée"),
        ("Boss Key Chest", "Coffre de la clé du boss"), ("Compass Chest", "Coffre de la boussole"), ("Map Chest", "Coffre de la carte"), (" Chest", " : coffre"),
        ("Deku Scrub", "Peste Mojo"), ("Heart", "réceptacle"), ("Bean Patch", "carré de haricots"), ("Grotto", "grotte")];
    let mut out = text.trim().to_string();
    for (a, b) in swaps { out = out.replace(a, b); }
    out
}
