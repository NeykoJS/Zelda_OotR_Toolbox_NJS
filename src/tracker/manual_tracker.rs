//! Checks ticked by hand in the tracker, one profile per seed and save slot.
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

pub struct ManualTracker {
    pub seed_id: String,
    pub slot: String,
    pub allowed: HashSet<String>,
    pub path: PathBuf,
    pub completed: HashSet<String>,
}

impl ManualTracker {
    pub fn new(directory: &Path, seed_id: &str, slot: &str, check_ids: impl IntoIterator<Item = String>) -> Result<ManualTracker> {
        if slot.trim().is_empty() { bail!("Give the game profile a name."); }
        let digest = crate::randomizer::randomizer_core::sha256_hex(format!("{seed_id}\0{slot}").as_bytes());
        let path = directory.join(format!("{digest}.json"));
        let allowed: HashSet<String> = check_ids.into_iter().collect();
        let mut completed = HashSet::new();
        if path.exists() {
            let data = crate::pyjson::read(&path)?;
            if data.get("seed_id").and_then(|v| v.as_str()) != Some(seed_id) || data.get("slot").and_then(|v| v.as_str()) != Some(slot) {
                bail!("Inconsistent tracking profile.");
            }
            completed = data["completed"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).filter(|i| allowed.contains(i)).collect()).unwrap_or_default();
        }
        Ok(ManualTracker { seed_id: seed_id.into(), slot: slot.into(), allowed, path, completed })
    }

    pub fn set_completed(&mut self, ident: &str, value: bool) -> Result<()> {
        if !self.allowed.contains(ident) { bail!("Check inconnu."); }
        let mut updated = self.completed.clone();
        if value { updated.insert(ident.to_string()); } else { updated.remove(ident); }
        if let Some(parent) = self.path.parent() { std::fs::create_dir_all(parent)?; }
        let sorted: BTreeSet<&String> = updated.iter().collect();
        let doc = json!({"schema_version": 1, "seed_id": self.seed_id, "slot": self.slot, "source": "manual", "completed": sorted});
        let text = crate::pyjson::dumps(&doc, crate::pyjson::Opts { indent: Some(2), sort_keys: false, ensure_ascii: true, compact: false });
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &self.path)?;
        self.completed = updated;
        Ok(())
    }
}

pub fn _unused(_: Value) {}
