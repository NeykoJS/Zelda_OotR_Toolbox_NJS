// Settings of a seed (included by randomizer_core.rs)
use crate::logic::rando_options;
use crate::pyjson;
use anyhow::{anyhow, bail, Result};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub const GENERATOR_VERSION: &str = "0.12.23";
pub const ADAPTER_VERSION: &str = "ap-glitchless-v5";
pub const TITLE: &str = "0400486024DEC000";
pub const BUILD: &str = "e0f3ccfaf50065ae4ea01eb5aeb13b1a45da3348000000000000000000000000";
pub const UPDATE_VERSION: u32 = 131072;
pub const MAP: &str = "Banc/KokiriForest/KokiriForest_Child_Dynamic.bcett.byml.zs";
pub const RESTBL: &str = "System/Resource/ResourceSizeTable.Product.111.Nin_Ounce_NVN2.rsizetable.zs";
pub const POOL: &[&str] = &["TBox_Rupee_Green", "TBox_Rupee_Blue", "TBox_Rupee_Red", "TBox_Rupee_Purple",
    "TBox_Rupee_Gold", "TBox_DekuNutBundle", "TBox_DekuSeedBundle", "TBox_ArrowBundle_Small", "TBox_ArrowBundle_Medium",
    "TBox_ArrowBundle_Large", "TBox_Shield_Deku", "TBox_Shield_Hylian"];
pub const GOAL_MARKER_PREFIX: &str = "RandoGoal.";
pub const SEED_MARKER_PREFIX: &str = "RandoSeed.";
pub const SKIP_OPTIONS: &[&str] = &["skip_locked_cutscenes", "skip_auto_dialogues", "skip_chest_cutscenes"];
pub const OPTIONAL_SKIPS: &[&str] = &["skip_locked_cutscenes", "skip_auto_dialogues", "skip_chest_cutscenes", "skulltulas_always_present",
    "free_epona", "free_scarecrow", "auto_skip_cutscenes"];
pub const SAFE_CATEGORIES: &[&str] = &["world_chests", "pots", "bushes", "rocks"];
const FIELDS: &[&str] = &["seed", "randomize_chests", "pool", "excluded_checks", "avoid_vanilla", "open_forest",
    "skip_locked_cutscenes", "skip_auto_dialogues", "skip_chest_cutscenes", "skulltulas_always_present",
    "free_epona", "free_scarecrow", "auto_skip_cutscenes", "gossip_hints", "gossip_minutes", "categories", "full", "archipelago"];

pub fn prudent_pool() -> Vec<String> { POOL.iter().filter(|p| p.starts_with("TBox_Rupee_")).map(|s| s.to_string()).collect() }

pub fn categories() -> &'static Map<String, Value> { &rando_options::DATA.categories }

pub fn save_marker(manifest: &Value) -> String {
    let id = manifest.get("save_seed_id").filter(|v| crate::randomizer::save_patch::truthy(v))
        .or_else(|| manifest.get("seed_id")).map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).unwrap_or_default();
    format!("{SEED_MARKER_PREFIX}{id}")
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub seed: String,
    pub randomize_chests: bool,
    pub pool: Vec<String>,
    pub excluded_checks: Vec<String>,
    pub avoid_vanilla: bool,
    pub open_forest: bool,
    pub skip_locked_cutscenes: bool,
    pub skip_auto_dialogues: bool,
    pub skip_chest_cutscenes: bool,
    pub skulltulas_always_present: bool,
    /// Comfort of this game only: neither the logic nor the placement knows of them, so an
    /// Archipelago game needs nothing more from its host. Written in a seed only when on.
    pub free_epona: bool,
    pub free_scarecrow: bool,
    pub auto_skip_cutscenes: bool,
    /// Gossip Stone hints: 0 off, else how much they tell (1 to 3), after `gossip_minutes`.
    pub gossip_hints: u32,
    pub gossip_minutes: u32,
    pub categories: Map<String, Value>,
    pub full: Option<Map<String, Value>>,
    pub archipelago: Option<Map<String, Value>>,
}

impl Settings {
    pub fn new(seed: &str) -> Settings {
        Settings { seed: seed.into(), randomize_chests: true, pool: prudent_pool(), excluded_checks: vec![], avoid_vanilla: true,
            open_forest: true, skip_locked_cutscenes: false, skip_auto_dialogues: false, skip_chest_cutscenes: false,
            skulltulas_always_present: false, free_epona: false, free_scarecrow: false, auto_skip_cutscenes: false, gossip_hints: 0, gossip_minutes: 30, categories: categories().keys().map(|k| (k.clone(), Value::Bool(false))).collect(),
            full: None, archipelago: None }
    }

    pub fn skip(&self, name: &str) -> bool {
        match name { "skip_locked_cutscenes" => self.skip_locked_cutscenes, "skip_auto_dialogues" => self.skip_auto_dialogues,
            "skip_chest_cutscenes" => self.skip_chest_cutscenes, "skulltulas_always_present" => self.skulltulas_always_present,
            "free_epona" => self.free_epona, "free_scarecrow" => self.free_scarecrow, "auto_skip_cutscenes" => self.auto_skip_cutscenes, _ => false }
    }
    pub fn set_skip(&mut self, name: &str, v: bool) {
        match name { "skip_locked_cutscenes" => self.skip_locked_cutscenes = v, "skip_auto_dialogues" => self.skip_auto_dialogues = v,
            "skip_chest_cutscenes" => self.skip_chest_cutscenes = v, "skulltulas_always_present" => self.skulltulas_always_present = v,
            "free_epona" => self.free_epona = v, "free_scarecrow" => self.free_scarecrow = v, "auto_skip_cutscenes" => self.auto_skip_cutscenes = v, _ => {} }
    }
    pub fn category(&self, name: &str) -> bool { self.categories.get(name).and_then(|v| v.as_bool()).unwrap_or(false) }

    /// Normalize `full` (Python `__post_init__`).
    fn post_init(mut self) -> Result<Settings> {
        if let Some(f) = &self.full { self.full = Some(rando_options::validate(f, false)?); }
        Ok(self)
    }

    pub fn validate(&self) -> Result<&Settings> {
        if self.seed.trim().is_empty() || self.seed.chars().count() > 256 {
            bail!("The seed must be a non-empty text of at most 256 characters.");
        }
        let chest_ids: Vec<String> = crate::catalog::kokiri_chests::CHESTS.iter().map(|c| c.0.to_string()).collect();
        for (name, values, allowed) in [("pool", &self.pool, POOL.iter().map(|s| s.to_string()).collect::<Vec<_>>()), ("excluded_checks", &self.excluded_checks, chest_ids)] {
            let mut seen = std::collections::HashSet::new();
            if values.iter().any(|v| !seen.insert(v) || !allowed.contains(v)) { bail!("{name} holds an unknown or duplicate value."); }
        }
        if self.categories.iter().any(|(k, v)| !categories().contains_key(k) || !v.is_boolean()) {
            bail!("Unknown categories or non-boolean values.");
        }
        if let Some(full0) = &self.full {
            let full = rando_options::validate(full0, false)?;
            if self.randomize_chests || self.category("world_chests") {
                bail!("The full randomizer handles every chest: disable the four Kokiri chests and the Ordinary chests category.");
            }
            let mut overlap = vec![];
            for (name, option, off) in [("pots", "shuffle_pots", Value::from("off")), ("bushes", "shuffle_bushes", Value::Bool(false)),
                ("rocks", "shuffle_rocks", Value::Bool(false)), ("trees", "shuffle_trees", Value::Bool(false))] {
                if self.category(name) && full.get(option).map(|v| !rando_options::py_eq(v, &off)).unwrap_or(false) {
                    overlap.push(categories()[name].as_str().unwrap().to_string());
                }
            }
            if !overlap.is_empty() {
                bail!("These categories are already shuffled as checks by the full randomizer: {}. Untick the matching cosmetic category.", overlap.join(", "));
            }
        }
        if let Some(ap) = &self.archipelago {
            crate::archipelago::bridge::check_patch(&Value::Object(ap.clone()))?;
            let mut po = ap["options"].as_object().cloned().unwrap_or_default();
            if !po.contains_key("spiritual_stones") { po.insert("spiritual_stones".into(), rando_options::unrecorded("spiritual_stones").unwrap().clone()); }
            let expected = rando_options::validate(&po, false)?;
            if self.full.as_ref().map(|f| *f != expected).unwrap_or(true) {
                bail!("The full randomizer options must be those of the Archipelago patch.");
            }
            if Some(self.open_forest) != ap.get("open_forest").and_then(|v| v.as_bool()) {
                bail!("\"Open the way\" must match the Archipelago patch.");
            }
        }
        if self.randomize_chests {
            for (ident, orig) in crate::catalog::kokiri_chests::CHESTS {
                if !self.excluded_checks.contains(&ident.to_string()) && !self.pool.iter().any(|v| !self.avoid_vanilla || v != orig) {
                    bail!("The pool cannot fill every active chest.");
                }
            }
        }
        let any_cat = self.categories.values().any(|v| v.as_bool() == Some(true));
        if !(self.full.is_some() || any_cat || self.open_forest || OPTIONAL_SKIPS.iter().any(|n| self.skip(n))
            || (self.randomize_chests && self.excluded_checks.len() < 4)) {
            bail!("Enable at least one option or chest to randomize to generate a mod.");
        }
        Ok(self)
    }

    pub fn validate_supported(&self) -> Result<&Settings> {
        self.validate()?;
        if self.randomize_chests && self.pool.iter().any(|n| !n.starts_with("TBox_Rupee_")) {
            bail!("Rewards other than rupees are disabled in the first prudent release. Use the prudent profile.");
        }
        if let Some(f) = &self.full { rando_options::validate(f, true)?; }
        let pending: Vec<String> = self.categories.iter().filter(|(n, v)| v.as_bool() == Some(true) && !SAFE_CATEGORIES.contains(&n.as_str()))
            .map(|(n, _)| categories()[n].as_str().unwrap().to_string()).collect();
        if !pending.is_empty() {
            bail!("Adapters still to be written for: {}. Settings can be exported; no partial seed is produced.", pending.join(", "));
        }
        Ok(self)
    }

    pub fn to_dict(&self) -> Result<Map<String, Value>> {
        self.validate()?;
        let mut r = Map::new();
        for f in FIELDS {
            let v: Value = match *f {
                "seed" => Value::from(self.seed.clone()),
                "randomize_chests" => Value::Bool(self.randomize_chests),
                "pool" => { let mut p = self.pool.clone(); p.sort(); Value::from(p) }
                "excluded_checks" => { let mut p = self.excluded_checks.clone(); p.sort(); Value::from(p) }
                "avoid_vanilla" => Value::Bool(self.avoid_vanilla),
                "open_forest" => Value::Bool(self.open_forest),
                "categories" => {
                    let mut names: Vec<&String> = categories().keys().collect();
                    names.sort();
                    Value::Object(names.into_iter().map(|n| (n.clone(), Value::Bool(self.category(n)))).collect())
                }
                "full" => match &self.full {
                    None => continue,
                    Some(full) => {
                        let rec = rando_options::recorded(&rando_options::validate(full, false)?);
                        let mut keys: Vec<&String> = rec.keys().collect();
                        keys.sort();
                        Value::Object(keys.into_iter().map(|k| (k.clone(), rec[k].clone())).collect())
                    }
                },
                "archipelago" => match &self.archipelago { None => continue, Some(a) => Value::Object(a.clone()) },
                "gossip_hints" | "gossip_minutes" => {
                    if self.gossip_hints == 0 { continue; }
                    Value::from(if *f == "gossip_hints" { self.gossip_hints } else { self.gossip_minutes })
                }
                skip => { if !self.skip(skip) { continue; } Value::Bool(true) }
            };
            r.insert(f.to_string(), v);
        }
        Ok(r)
    }

    pub fn from_dict(value: &Value) -> Result<Settings> {
        let Value::Object(v) = value else { bail!("Unknown settings or invalid format.") };
        let mut v = v.clone();
        for d in ["skip_saria_dialogue", "skip_npc_dialogues"] { v.remove(d); }
        if let Some(enabled) = v.remove("skip_intro") {
            let Value::Bool(e) = enabled else { bail!("skip_intro must be a boolean.") };
            let cur = v.get("skip_locked_cutscenes").map(crate::randomizer::save_patch::truthy).unwrap_or(false);
            v.insert("skip_locked_cutscenes".into(), Value::Bool(cur || e));
        }
        if v.keys().any(|k| !FIELDS.contains(&k.as_str())) { bail!("Unknown settings or invalid format."); }
        if !v.contains_key("seed") { bail!("The seed is required."); }
        let mut s = Settings::new("");
        let b = |k: &str, d: bool| -> Result<bool> {
            match v.get(k) { None => Ok(d), Some(Value::Bool(x)) => Ok(*x), Some(_) => Err(anyhow!("{k} must be a boolean.")) }
        };
        let list = |k: &str| -> Result<Option<Vec<String>>> {
            match v.get(k) {
                None => Ok(None),
                Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(String::from).ok_or_else(|| anyhow!("{k} must be a list of texts."))).collect::<Result<Vec<_>>>().map(Some),
                Some(_) => Err(anyhow!("{k} must be a list of texts.")),
            }
        };
        s.seed = match &v["seed"] { Value::String(x) => x.clone(), _ => bail!("The seed must be a non-empty text of at most 256 characters.") };
        s.randomize_chests = b("randomize_chests", true)?;
        if let Some(p) = list("pool")? { s.pool = p; }
        if let Some(p) = list("excluded_checks")? { s.excluded_checks = p; }
        s.avoid_vanilla = b("avoid_vanilla", true)?;
        s.open_forest = b("open_forest", true)?;
        for n in OPTIONAL_SKIPS { let x = b(n, false)?; s.set_skip(n, x); }
        let number = |k: &str, d: u32, lo: u32, hi: u32| match v.get(k) {
            None => Ok(d),
            Some(x) => x.as_u64().map(|n| n as u32).filter(|n| (lo..=hi).contains(n)).ok_or_else(|| anyhow!("{k} must be a number from {lo} to {hi}.")),
        };
        s.gossip_hints = number("gossip_hints", 0, 0, 3)?;
        s.gossip_minutes = number("gossip_minutes", 30, 20, 60)?;
        if let Some(c) = v.get("categories") {
            let Value::Object(m) = c else { bail!("Unknown categories or non-boolean values.") };
            s.categories = m.clone();
        }
        s.full = match v.get("full") {
            None | Some(Value::Null) => None,
            Some(Value::Object(f)) => {
                let mut f = f.clone();
                if !f.contains_key("spiritual_stones") { f.insert("spiritual_stones".into(), rando_options::unrecorded("spiritual_stones").unwrap().clone()); }
                Some(f)
            }
            Some(_) => bail!("Invalid full randomizer options."),
        };
        s.archipelago = match v.get("archipelago") {
            None | Some(Value::Null) => None,
            Some(Value::Object(a)) => Some(a.clone()),
            Some(_) => bail!("Not an OoT Remake Archipelago patch."),
        };
        let s = s.post_init()?;
        s.validate()?;
        Ok(s)
    }
}

pub fn settings_from_patch(patch: &Map<String, Value>, skulltulas_always_present: bool) -> Result<Settings> {
    crate::archipelago::bridge::check_patch(&Value::Object(patch.clone()))?;
    let mut options = patch["options"].as_object().cloned().unwrap_or_default();
    if !options.contains_key("spiritual_stones") { options.insert("spiritual_stones".into(), rando_options::unrecorded("spiritual_stones").unwrap().clone()); }
    let sn = patch.get("seed_name").and_then(|v| v.as_str()).unwrap_or("");
    let pl = patch.get("slot_name").and_then(|v| v.as_str()).unwrap_or("");
    let seed: String = format!("AP {sn} {pl}").trim().chars().take(256).collect();
    let mut s = Settings::new(&seed);
    s.randomize_chests = false;
    s.open_forest = patch["open_forest"].as_bool().unwrap_or(false);
    s.full = Some(options);
    s.archipelago = Some(patch.clone());
    s.skulltulas_always_present = skulltulas_always_present;
    for n in SKIP_OPTIONS { s.set_skip(n, true); }
    let s = s.post_init()?;
    s.validate()?;
    Ok(s)
}

pub fn sha256_hex(data: &[u8]) -> String { hex::encode(Sha256::digest(data)) }

pub fn settings_identity_of(settings: &Settings, generator: &str, adapter: &str) -> Result<String> {
    let mut m = Map::new();
    m.insert("generator".into(), Value::from(generator));
    m.insert("adapter".into(), Value::from(adapter));
    m.insert("settings".into(), Value::Object(settings.to_dict()?));
    Ok(sha256_hex(pyjson::canonical(&Value::Object(m)).as_bytes()))
}

pub fn settings_identity(settings: &Settings) -> Result<String> { settings_identity_of(settings, GENERATOR_VERSION, ADAPTER_VERSION) }

/// Complete map of the four Kokiri chests (prudent mode), sha256-counter RNG.
pub fn placements_for(settings: &Settings) -> Result<Vec<(u64, String)>> {
    use num_bigint::BigUint;
    settings.validate()?;
    let key = hex::decode(settings_identity(settings)?)?;
    let mut counter: u64 = 0;
    let mut result: Vec<(u64, String)> = crate::catalog::kokiri_chests::CHESTS.iter().map(|c| (c.0, c.1.to_string())).collect();
    if settings.randomize_chests {
        for ident in crate::catalog::kokiri_chests::sorted_hashes() {
            if settings.excluded_checks.contains(&ident.to_string()) { continue; }
            let orig = crate::catalog::kokiri_chests::original(ident).unwrap();
            let mut choices: Vec<String> = settings.pool.iter().filter(|v| !settings.avoid_vanilla || v.as_str() != orig).cloned().collect();
            choices.sort();
            let n = BigUint::from(choices.len());
            let full = BigUint::from(1u8) << 256;
            let limit = &full - (&full % &n);
            loop {
                let mut h = Sha256::new();
                h.update(&key);
                h.update(counter.to_be_bytes());
                let sample = BigUint::from_bytes_be(&h.finalize());
                counter += 1;
                if sample < limit {
                    let idx: usize = (&sample % &n).try_into().unwrap();
                    for r in result.iter_mut() { if r.0 == ident { r.1 = choices[idx].clone(); } }
                    break;
                }
            }
        }
    }
    Ok(result)
}
