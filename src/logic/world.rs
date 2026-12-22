include!("world_files.rs");

fn load(text: &str) -> Value { serde_json::from_str(text).expect("logic world JSON") }

fn obj(v: &Value) -> Map<String, Value> { v.as_object().cloned().unwrap_or_default() }

static REMAKE: Lazy<Value> = Lazy::new(|| load(w!("remake.json")));

fn remake_section(name: &str, field: &str) -> Map<String, Value> {
    obj(REMAKE.get(name).unwrap_or(&Value::Null)).into_iter().map(|(k, v)| (k, v.get(field).cloned().unwrap_or(Value::Null))).collect()
}

/// {location: rule} of the remake layer.
pub static REMAKE_LOCATION_RULES: Lazy<Map<String, Value>> = Lazy::new(|| remake_section("location_rules", "rule"));
/// {location: (from, to)}
pub static REMAKE_LOCATION_REGIONS: Lazy<Vec<(String, String, String)>> = Lazy::new(|| {
    obj(REMAKE.get("location_regions").unwrap_or(&Value::Null)).into_iter()
        .map(|(k, v)| (k, v["from"].as_str().unwrap_or("").to_string(), v["to"].as_str().unwrap_or("").to_string())).collect()
});
pub static REMAKE_LOCATION_VANILLA: Lazy<Map<String, Value>> = Lazy::new(|| remake_section("location_vanilla", "item"));
pub static REMAKE_EXIT_RULES: Lazy<Map<String, Value>> = Lazy::new(|| remake_section("exit_rules", "rule"));
pub static REMAKE_EVENTS: Lazy<Map<String, Value>> = Lazy::new(|| {
    obj(REMAKE.get("events").unwrap_or(&Value::Null)).into_iter()
        .map(|(region, events)| (region, Value::Object(obj(&events).into_iter().map(|(e, v)| (e, v["rule"].clone())).collect()))).collect()
});

/// Regions, helpers, location and item tables of the remake logic (read-only).
pub struct World {
    pub base_version: String,
    pub helpers: Map<String, Value>,
    pub regions: Vec<Value>,
    pub location_table: Map<String, Value>,
    pub item_table: Map<String, Value>,
    pub remake: Map<String, Value>,
}

pub static WORLD: Lazy<World> = Lazy::new(World::new);

/// Newer findings of OotrR about the remake, for the tracker only (tools/make_tracker_logic.py):
/// the generator and the seeds' fingerprints keep [`WORLD`].
pub static TRACKER: Lazy<Value> = Lazy::new(|| load(include_str!("../../data/tables/tracker_logic.json")));
pub static TRACKER_WORLD: Lazy<World> = Lazy::new(|| {
    let mut w = World::new();
    w.helpers.extend(obj(&TRACKER["helpers"]));
    for part in ["location_rules", "exit_rules", "location_regions"] {
        if let Some(Value::Object(m)) = w.remake.get_mut(part) { m.extend(obj(&TRACKER[part])); }
    }
    if let Some(Value::Object(m)) = w.remake.get_mut("events") {
        for (region, events) in obj(&TRACKER["events"]) {
            match m.entry(region).or_insert_with(|| Value::Object(Map::new())) { Value::Object(e) => e.extend(obj(&events)), _ => {} }
        }
    }
    w
});

impl World {
    pub fn new() -> World {
        let origin = load(w!("origin.json"));
        let mut regions = vec![];
        for name in origin["region_files"].as_array().cloned().unwrap_or_default() {
            let name = name.as_str().unwrap_or("");
            let text = REGION_FILES.iter().find(|(n, _)| *n == name).map(|(_, t)| *t).expect("region file");
            regions.extend(load(text).as_array().cloned().unwrap_or_default());
        }
        let mut remake = Map::new();
        remake.insert("location_rules".into(), Value::Object(REMAKE_LOCATION_RULES.clone()));
        remake.insert("location_regions".into(), Value::Object(REMAKE_LOCATION_REGIONS.iter()
            .map(|(l, a, b)| (l.clone(), serde_json::json!([a, b]))).collect()));
        remake.insert("exit_rules".into(), Value::Object(REMAKE_EXIT_RULES.clone()));
        remake.insert("events".into(), Value::Object(REMAKE_EVENTS.clone()));
        remake.insert("location_vanilla".into(), Value::Object(REMAKE_LOCATION_VANILLA.clone()));
        World {
            base_version: origin["archipelago_world_version"].as_str().map(String::from).unwrap_or_else(|| origin["archipelago_world_version"].to_string()),
            helpers: obj(&load(w!("helpers.json"))),
            regions,
            location_table: obj(&load(w!("locations.json"))),
            item_table: obj(&load(w!("items.json"))),
            remake,
        }
    }

    pub fn version(&self) -> String { format!("remake-{} (base AP OoT {})", &self.fingerprint()[..12], self.base_version) }

    /// SHA-256 of the logic content, as Python's json.dumps(sort_keys=True, ensure_ascii=False).
    pub fn fingerprint(&self) -> String {
        static FP: once_cell::sync::OnceCell<String> = once_cell::sync::OnceCell::new();
        FP.get_or_init(|| {
            let mut content = Map::new();
            content.insert("helpers".into(), Value::Object(self.helpers.clone()));
            content.insert("regions".into(), Value::Array(self.regions.clone()));
            content.insert("locations".into(), Value::Object(self.location_table.clone()));
            content.insert("items".into(), Value::Object(self.item_table.clone()));
            content.insert("remake".into(), Value::Object(self.remake.clone()));
            let text = crate::pyjson::dumps(&Value::Object(content), crate::pyjson::Opts { indent: None, sort_keys: true, ensure_ascii: false, compact: false });
            crate::randomizer::randomizer_core::sha256_hex(text.as_bytes())
        }).clone()
    }

    pub fn is_progression(&self, item: &str) -> bool {
        self.item_table.get(item).and_then(|e| e.get("progression")).map(crate::randomizer::save_patch::truthy).unwrap_or(false)
    }

    pub fn vanilla_item(&self, location: &str) -> Option<String> {
        if let Some(v) = self.remake["location_vanilla"].get(location) { return v.as_str().map(String::from); }
        self.location_table.get(location).and_then(|e| e.get("vanilla")).and_then(|v| v.as_str()).map(String::from)
    }

    pub fn location_type(&self, location: &str) -> Option<String> {
        self.location_table.get(location).and_then(|e| e.get("type")).and_then(|v| v.as_str()).map(String::from)
    }

    pub fn location_areas(&self, location: &str) -> Vec<String> {
        self.location_table.get(location).and_then(|e| e.get("categories")).and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
    }
}

impl Default for World { fn default() -> Self { World::new() } }
