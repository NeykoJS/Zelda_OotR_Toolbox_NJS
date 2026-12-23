//! Archipelago-style options of the complete randomizer (data exported from the Python Toolbox).
use anyhow::{anyhow, bail, Result};
use once_cell::sync::Lazy;
use serde::Deserialize;
use serde_json::{Map, Value};

#[derive(Deserialize, Debug, Clone)]
pub struct Opt {
    pub name: String,
    pub tab: String,
    pub label: String,
    /// [value, label, reason-or-null]; for bools label is null
    pub values: Option<Vec<(Value, Option<String>, Option<String>)>>,
    pub default: Value,
    pub help: String,
    pub kind: String,
    pub minimum: i64,
    pub maximum: i64,
    pub supported_ints: Vec<i64>,
    pub experimental: Vec<Value>,
}

#[derive(Deserialize)]
pub struct Data {
    pub options: Vec<Opt>,
    pub tabs: Vec<String>,
    pub out_of_scope: String,
    pub unrecorded: Map<String, Value>,
    pub startable: Vec<String>,
    pub max_start: i64,
    pub key_ring_dungeons: Vec<String>,
    pub presets: Map<String, Value>,
    pub remake_only: Vec<String>,
    pub category_options: Map<String, Value>,
    pub categories: Map<String, Value>,
    pub no_adapter: String,
}

pub static DATA: Lazy<Data> = Lazy::new(|| serde_json::from_str(include_str!("../../data/rando_options.json")).expect("rando_options.json"));

pub fn options() -> &'static [Opt] { &DATA.options }
pub fn startable() -> &'static [String] { &DATA.startable }
pub fn by_name(name: &str) -> Option<&'static Opt> { DATA.options.iter().find(|o| o.name == name) }
pub fn unrecorded(name: &str) -> Option<&'static Value> { DATA.unrecorded.get(name) }

/// Python equality between JSON values (1 == 1.0, True != "true").
pub fn py_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Bool(x), Value::Number(y)) | (Value::Number(y), Value::Bool(x)) => y.as_f64() == Some(*x as i64 as f64),
        _ => a == b,
    }
}

impl Opt {
    pub fn supported(&self, value: &Value) -> bool {
        match self.kind.as_str() {
            "items" | "list" => true,
            "bool" => self.values.as_ref().unwrap().iter().any(|(v, _, r)| py_eq(v, value) && r.is_none()),
            "int" => value.as_i64().map(|i| self.supported_ints.contains(&i)).unwrap_or(false),
            _ => self.values.as_ref().unwrap().iter().any(|(v, _, r)| py_eq(v, value) && r.is_none()),
        }
    }
    pub fn reason(&self, value: &Value) -> Option<String> {
        match self.kind.as_str() {
            "items" | "list" => None,
            "bool" => self.values.as_ref().unwrap().iter().find(|(v, _, _)| py_eq(v, value)).and_then(|x| x.2.clone()),
            "int" => if self.supported(value) { None } else { Some("Value differs from the vanilla game: no adapter.".into()) },
            _ => match self.values.as_ref().unwrap().iter().find(|(v, _, _)| py_eq(v, value)) {
                Some(x) => x.2.clone(),
                None => Some("Unknown value.".into()),
            },
        }
    }
    pub fn allowed(&self) -> Vec<Value> {
        match self.kind.as_str() {
            "items" => vec![],
            "bool" => vec![Value::Bool(false), Value::Bool(true)],
            "int" => (self.minimum..=self.maximum).map(Value::from).collect(),
            _ => self.values.as_ref().unwrap().iter().map(|x| x.0.clone()).collect(),
        }
    }
    pub fn is_allowed(&self, v: &Value) -> bool { self.allowed().iter().any(|a| py_eq(a, v)) }
    /// Marked « non testé en jeu »: unconfirmed for OotrR, and not in [`SEEN_IN_GAME`] either.
    pub fn is_experimental(&self, v: &Value) -> bool {
        self.experimental.iter().any(|a| py_eq(a, v)) && !SEEN_IN_GAME.iter().any(|(name, value, _)| *name == self.name && py_repr_plain(v) == *value)
    }
    pub fn value_label(&self, v: &Value) -> String {
        self.values.as_ref().and_then(|vals| vals.iter().find(|x| py_eq(&x.0, v)).and_then(|x| x.1.clone()))
            .unwrap_or_else(|| py_repr_plain(v))
    }
}

/// Values really seen working in the game, with what was seen: (option, value, proof). A simulation
/// is not enough. Add a line here after a try in the game; data/rando_options.json stays OotrR's own.
pub const SEEN_IN_GAME: [(&str, &str, &str); 8] = [
    ("shuffle_chests", "True", "22 Dec 2026, Archipelago+ save: Kokiri Sword chest and the four chests of Mido's house"),
    ("tokensanity", "all", "22 Dec 2026, Archipelago+ save: skulltula of the Market guard house"),
    ("tokensanity", "overworld", "same skulltula"),
    ("shuffle_crates", "all", "22 Dec 2026, Archipelago+ save: child's crate of the Market guard house"),
    ("shuffle_quest_rewards", "True", "22 Dec 2026, Archipelago+ save: Saria's gift at the forest exit"),
    ("shuffle_song_items", "everywhere", "22 Dec 2026, Archipelago+ save: a song given by a check that is not a song"),
    ("shuffle_pots", "all", "23 Dec 2026, trial seed in the game: two pots near the Twins' house drop their rupees, both told as done"),
    ("shuffle_rocks", "True", "23 Dec 2026, trial seed in the game: rocks behind Saria's house and in Mido's circle, told as done"),
];

pub fn py_repr_plain(v: &Value) -> String {
    match v { Value::String(s) => s.clone(), Value::Bool(b) => if *b { "True".into() } else { "False".into() }, o => o.to_string() }
}

/// Python `repr` of simple values ('x', True, 3).
pub fn py_repr(v: &Value) -> String {
    match v {
        Value::String(s) => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")),
        Value::Bool(b) => if *b { "True".into() } else { "False".into() },
        Value::Null => "None".into(),
        o => o.to_string(),
    }
}

pub fn recorded(values: &Map<String, Value>) -> Map<String, Value> {
    values.iter().filter(|(k, v)| unrecorded(k).map(|u| !py_eq(u, v)).unwrap_or(true)).map(|(k, v)| (k.clone(), v.clone())).collect()
}

pub fn stored_value(values: &Map<String, Value>, name: &str) -> Value {
    values.get(name).cloned().or_else(|| unrecorded(name).cloned()).unwrap_or_else(|| by_name(name).unwrap().default.clone())
}

/// Options of this application the installed apworld does not know: never sent to Archipelago.
pub const LOCAL_ONLY: [&str; 1] = ["fill_hardness"];

/// Boss heart containers and lying pieces of heart: their own choice, else that of their family.
pub fn own_or_family(values: &Map<String, Value>, name: &str) -> bool {
    match values.get(name).and_then(Value::as_str) {
        Some("shuffled") => true,
        Some("vanilla") => false,
        _ => {
            let family = if name == "shuffle_boss_hearts" { "shuffle_boss_rewards" } else { "shuffle_freestanding_items" };
            !matches!(values.get(family), None | Some(Value::Null) | Some(Value::Bool(false))) && values.get(family).and_then(Value::as_str) != Some("off")
        }
    }
}

pub fn escape_requirement(values: &Map<String, Value>) -> Value {
    let v = stored_value(values, "spiritual_stones");
    if v == "door" { stored_value(values, "door_of_time_requirement") } else { v }
}

pub fn defaults() -> Map<String, Value> {
    DATA.options.iter().map(|o| (o.name.clone(), o.default.clone())).collect()
}

pub fn parse_items(text: &str) -> Result<Map<String, Value>> {
    let re = regex::Regex::new(r"(?i)^(.+?)\s*(?:[x×*]\s*(\d+))?$").unwrap();
    let mut result: Map<String, Value> = Map::new();
    for part in text.replace(';', ",").split(',').map(str::trim) {
        if part.is_empty() { continue; }
        let c = re.captures(part).ok_or_else(|| anyhow!("Unknown or unavailable starting item: {part}"))?;
        let name = c[1].trim();
        let count: i64 = c.get(2).map(|m| m.as_str().parse().unwrap_or(1)).unwrap_or(1);
        let canon = DATA.startable.iter().find(|i| crate::paths::casefold(i) == crate::paths::casefold(name))
            .ok_or_else(|| anyhow!("Unknown or unavailable starting item: {name}"))?;
        let cur = result.get(canon).and_then(|v| v.as_i64()).unwrap_or(0);
        result.insert(canon.clone(), Value::from(cur + count));
    }
    Ok(result)
}

pub fn format_items(items: &Map<String, Value>) -> String {
    let mut keys: Vec<&String> = items.keys().collect();
    keys.sort();
    keys.iter().map(|k| { let n = items[*k].as_i64().unwrap_or(1); if n == 1 { k.to_string() } else { format!("{k} x{n}") } }).collect::<Vec<_>>().join(", ")
}

fn sorted_map(m: &Map<String, Value>) -> Map<String, Value> {
    let mut keys: Vec<&String> = m.keys().collect();
    keys.sort();
    keys.into_iter().map(|k| (k.clone(), m[k].clone())).collect()
}

pub fn validate(values: &Map<String, Value>, supported_only: bool) -> Result<Map<String, Value>> {
    let mut unknown: Vec<&String> = values.keys().filter(|k| by_name(k).is_none()).collect();
    if !unknown.is_empty() { unknown.sort(); bail!("Unknown options: {}", unknown.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")); }
    let mut result = defaults();
    for (k, v) in values { result.insert(k.clone(), v.clone()); }
    let names: Vec<String> = result.keys().cloned().collect();
    for name in names {
        let option = by_name(&name).unwrap();
        let value = result[&name].clone();
        match option.kind.as_str() {
            "list" => {
                let Value::Array(items) = &value else { bail!("{name}: unknown or duplicate value.") };
                let allowed = option.allowed();
                let mut seen = vec![];
                for it in items { if seen.contains(&it) || !allowed.contains(it) { bail!("{name}: unknown or duplicate value."); } seen.push(it); }
                result.insert(name.clone(), Value::Array(allowed.into_iter().filter(|a| items.contains(a)).collect()));
            }
            "items" => {
                let Value::Object(m) = &value else { bail!("{name}: unknown item or invalid count.") };
                for (item, n) in m {
                    let ok = DATA.startable.contains(item) && n.is_i64() && (1..=DATA.max_start).contains(&n.as_i64().unwrap());
                    if !ok { bail!("{name}: unknown item or invalid count."); }
                }
                result.insert(name.clone(), Value::Object(sorted_map(m)));
            }
            "bool" => if !value.is_boolean() { bail!("{name} must be a boolean."); },
            "int" => {
                let ok = value.is_i64() && (option.minimum..=option.maximum).contains(&value.as_i64().unwrap());
                if !ok { bail!("{name} must be an integer between {} and {}.", option.minimum, option.maximum); }
            }
            _ => if !option.is_allowed(&value) { bail!("Unknown value for {name}: {}", py_repr(&value)); },
        }
        if supported_only && !option.supported(&value) {
            bail!("{} = {}: {}", option.label, py_repr(&value), option.reason(&value).unwrap_or_default());
        }
    }
    if result["starting_age"] == "adult" { result.insert("open_door_of_time".into(), Value::Bool(true)); }
    if supported_only {
        let sk = result["shuffle_smallkeys"].as_str().unwrap_or("");
        let moved = sk != "vanilla" && sk != "remove";
        let kr = result["key_rings"].as_str().unwrap_or("");
        if moved && kr == "off" { bail!("Small keys out of their place: set \"Key rings\" (remake keys are generic)."); }
        if kr != "off" && !moved { bail!("Key rings: choose where the small keys go (not \"Vanilla\")."); }
        if kr == "choose" && result["key_rings_list"].as_array().map(|a| a.is_empty()).unwrap_or(true) {
            bail!("Key rings: choose at least one dungeon.");
        }
    }
    Ok(result)
}

pub fn experimental_choices(values: &Map<String, Value>) -> Vec<String> {
    let mut v: Vec<String> = values.iter().filter_map(|(n, v)| {
        let o = by_name(n)?;
        if o.is_experimental(v) { Some(format!("{} = {}", o.label, py_repr_plain(v))) } else { None }
    }).collect();
    v.sort();
    v
}

pub fn preset(name: &str) -> Map<String, Value> {
    let mut values = defaults();
    if let Some(p) = DATA.presets.get(name).and_then(|p| p.get("values")).and_then(|v| v.as_object()) {
        for (k, v) in p { values.insert(k.clone(), v.clone()); }
    }
    values
}

pub const AP_GAME: &str = "OoT Remake";
pub const AP_APP_SECTION: &str = "OoT Remake application";

fn yaml_to_json(y: &serde_yaml::Value) -> Value {
    serde_json::to_value(y).unwrap_or(Value::Null)
}

pub fn from_ap_yaml(text: &str) -> Result<(Map<String, Value>, Vec<String>)> {
    let doc: serde_yaml::Value = serde_yaml::from_str(text).map_err(|_| anyhow!("Invalid Archipelago YAML."))?;
    let doc = yaml_to_json(&doc);
    let Value::Object(document) = doc else { bail!("Invalid Archipelago YAML.") };
    let original = document.get("Ocarina of Time").filter(|v| crate::randomizer::save_patch::truthy(v)).or_else(|| document.get("oot")).cloned();
    let remake = document.get(AP_GAME).cloned();
    let (section, extra, section_is_remake) = match (&remake, &original) {
        (Some(Value::Object(r)), o) if document.get("game").and_then(|g| g.as_str()) == Some(AP_GAME) || !matches!(o, Some(Value::Object(_))) =>
            (r.clone(), document.get(AP_APP_SECTION).cloned(), true),
        (_, Some(Value::Object(o))) => (o.clone(), remake.clone(), false),
        _ => bail!("\"{AP_GAME}\" section missing from the YAML."),
    };
    let mut values = defaults();
    let mut ignored = vec![];
    let mut items: Vec<(String, Value)> = section.into_iter().collect();
    if let Some(Value::Object(e)) = extra { items.extend(e); }
    for (key0, raw0) in items {
        let mut key = key0.clone();
        let mut raw = raw0.clone();
        if key == "open_forest" {
            if !section_is_remake { ignored.push("open_forest: set by \"Open the way\" in the setup".into()); }
            continue;
        }
        if raw == "randomized" { if let Some(o) = by_name(&key) { if o.is_allowed(&Value::from("random")) { raw = Value::from("random"); } } }
        if key == "start_inventory" { key = "start_inventory_from_pool".into(); }
        let Some(option) = by_name(&key) else { ignored.push(format!("{key}: option not carried over in this version")); continue };
        if option.kind == "list" {
            let raw_list: Vec<Value> = match &raw { Value::Array(a) => a.clone(), Value::Object(m) => m.keys().map(|k| Value::from(k.clone())).collect(), _ => vec![] };
            let allowed = option.allowed();
            for v in &raw_list { if !allowed.contains(v) { ignored.push(format!("{key}: unknown dungeon {}", py_repr(v))); } }
            values.insert(key, Value::Array(allowed.into_iter().filter(|a| raw_list.contains(a)).collect()));
            continue;
        }
        if option.kind == "items" {
            let mut kept: Map<String, Value> = Map::new();
            if let Value::Object(m) = &raw {
                for (item, count) in m {
                    if DATA.startable.contains(item) && count.is_i64() && (1..=DATA.max_start).contains(&count.as_i64().unwrap()) {
                        let cur = kept.get(item).and_then(|v| v.as_i64()).unwrap_or(0);
                        kept.insert(item.clone(), Value::from(cur + count.as_i64().unwrap()));
                    } else { ignored.push(format!("{key}: {item} not available as a starting item")); }
                }
            }
            values.insert(key, Value::Object(sorted_map(&kept)));
            continue;
        }
        if let Value::Object(m) = &raw {
            let weighted: Vec<(&String, &Value)> = m.iter().filter(|(_, w)| w.as_f64().map(|f| f > 0.0).unwrap_or(false) && !w.is_boolean()).collect();
            if weighted.len() != 1 { ignored.push(format!("{key}: several weighted values not supported")); continue; }
            raw = Value::from(weighted[0].0.clone());
        }
        match option.kind.as_str() {
            "bool" => if !raw.is_boolean() {
                let s = py_repr_plain(&raw).to_lowercase();
                raw = Value::Bool(["true", "on", "1", "yes", "y"].contains(&s.as_str()));
            },
            "int" => {
                let parsed = match &raw { Value::Number(n) => n.as_i64(), Value::String(s) => s.trim().parse().ok(), Value::Bool(b) => Some(*b as i64), _ => None };
                match parsed { Some(i) => raw = Value::from(i), None => { ignored.push(format!("{key}: integer expected")); continue; } }
            }
            _ => {
                if key == "logic_tricks" { raw = Value::from(if crate::randomizer::save_patch::truthy(&raw) { "custom" } else { "none" }); }
                else if let Value::Bool(b) = raw { raw = Value::from(if b { "on" } else { "off" }); }
                else if let Value::Number(n) = &raw { if n.is_i64() { raw = Value::from(n.to_string()); } }
            }
        }
        if !option.is_allowed(&raw) { ignored.push(format!("{key}: unknown value {}", py_repr(&raw))); continue; }
        values.insert(key.clone(), raw.clone());
        if !option.supported(&raw) { ignored.push(format!("{key} = {}: {}", py_repr(&raw), option.reason(&raw).unwrap_or_default())); }
    }
    Ok((values, ignored))
}

pub fn category_options(category: &str) -> Vec<(String, Value, Value)> {
    DATA.category_options.get(category).and_then(|v| v.as_array()).map(|a| a.iter().map(|t| {
        (t[0].as_str().unwrap().to_string(), t[1].clone(), t[2].clone())
    }).collect()).unwrap_or_default()
}

pub fn category_checked(values: &Map<String, Value>, category: &str) -> bool {
    category_options(category).iter().any(|(o, _, off)| !py_eq(&values[o], off))
}

pub fn set_category(values: &Map<String, Value>, category: &str, checked: bool) -> Map<String, Value> {
    let mut r = values.clone();
    for (o, on, off) in category_options(category) { r.insert(o, if checked { on } else { off }); }
    r
}

pub fn ap_settings(options: &Map<String, Value>, open_forest: bool) -> Map<String, Value> {
    let mut v = Map::new();
    for n in ["open_kakariko", "open_door_of_time", "door_of_time_requirement", "zora_fountain", "spiritual_stones", "gerudo_fortress",
        "open_gerudo_valley_bridge", "starting_age", "bridge", "trials", "shuffle_ganon_bosskey", "big_poe_count", "chicken_count",
        "free_scarecrow", "shuffle_child_trade", "logic_rules", "shuffle_master_sword", "shuffle_gerudo_card",
        "logic_no_night_tokens_without_suns_song", "skip_child_zelda"] {
        v.insert(n.into(), options[n].clone());
    }
    // Absent when off: the logic settings of older seeds stay as they were.
    if options.get("medallion_locked_trials").map(crate::pyv::truthy).unwrap_or(false) { v.insert("medallion_locked_trials".into(), Value::Bool(true)); }
    v.insert("open_forest".into(), Value::from(if open_forest { "closed_deku" } else { "closed" }));
    v.insert("keysanity".into(), Value::Bool(options.get("shuffle_smallkeys").and_then(|x| x.as_str()).unwrap_or("vanilla") != "vanilla"));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seen_values_exist_and_lose_their_tag() {
        for (name, value, _) in SEEN_IN_GAME {
            let o = by_name(name).unwrap_or_else(|| panic!("{name}"));
            let v = o.allowed().into_iter().find(|v| py_repr_plain(v) == value).unwrap_or_else(|| panic!("{name} = {value}"));
            assert!(!o.is_experimental(&v));
        }
        assert!(by_name("tokensanity").unwrap().is_experimental(&Value::from("dungeons")));
    }
}
