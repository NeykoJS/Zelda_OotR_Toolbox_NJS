//! Bring an existing progress.sav up to date with the start values of its seed.
use crate::catalog::hashing::murmur3;
use crate::formats::save_file::{decode_progress, load_snapshot};
use crate::pc_port::{is_port_process, KNOWN_EXES};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const BACKUP_SUFFIX: &str = ".backup-";
pub const BEFORE_RECORDED_VERSIONS: &str = "0.0.0";

#[derive(Debug, thiserror::Error)]
pub enum SavePatchRefused {
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    GameRunning(String),
}

pub fn running_game_in(processes: &[String]) -> Option<String> {
    let mut names: std::collections::BTreeSet<String> = KNOWN_EXES.iter().map(|s| s.to_string()).collect();
    names.extend(crate::system::emulator_exes());
    for image in processes {
        let name = image.replace('\\', "/").rsplit('/').next().unwrap_or("").to_lowercase();
        if names.contains(&name) || is_port_process(image) { return Some(name); }
    }
    None
}

/// Exe name of a running game (PC port or emulator), or None.
pub fn running_game() -> Option<String> { running_game_in(&crate::winapi::process_images()) }

pub fn ensure_closed() -> anyhow::Result<()> {
    if let Some(game) = running_game() {
        return Err(SavePatchRefused::GameRunning(trf!("Sauvegarde et ferme le jeu d'abord ({game} est lancé).", "Save and close the game first ({game} is running).")).into());
    }
    Ok(())
}

pub fn seed_marker_name(manifest: &Value) -> String { crate::randomizer::randomizer_core::save_marker(manifest) }

/// `{hash: (name, value)}` of the boolean start values.
pub fn bool_targets(start_values: &serde_json::Map<String, Value>) -> Vec<(u32, String, bool)> {
    let mut map = std::collections::HashMap::new();
    for (name, v) in start_values {
        if let Value::Bool(b) = v { map.insert(murmur3(name), (name.clone(), *b)); }
    }
    let mut v: Vec<(u32, String, bool)> = map.into_iter().map(|(k, (n, b))| (k, n, b)).collect();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v
}

fn bool_offsets(data: &[u8]) -> std::collections::HashMap<u32, usize> {
    let table_end = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
    let mut offsets = std::collections::HashMap::new();
    let mut section: i64 = -1;
    let mut off = 32;
    while off < table_end {
        let key = u32::from_le_bytes(data[off..off + 4].try_into().unwrap());
        let value = u32::from_le_bytes(data[off + 4..off + 8].try_into().unwrap());
        if key == 0 { section = value as i64; if section > 0 { break; } } else if section == 0 { offsets.insert(key, off + 4); }
        off += 8;
    }
    offsets
}

pub struct Plan { pub data: Vec<u8>, pub changes: Vec<(String, bool, bool)>, pub missing: Vec<String> }

pub fn plan_patch(data: &[u8], start_values: &serde_json::Map<String, Value>, markers: &[String]) -> Result<Plan, SavePatchRefused> {
    let snap = decode_progress(data).map_err(|e| SavePatchRefused::Refused(format!("Unsupported save: {e}")))?;
    if !markers.iter().any(|n| snap.bools.get(&murmur3(n)) == Some(&true)) {
        return Err(SavePatchRefused::Refused("This save does not belong to this seed.".into()));
    }
    let offsets = bool_offsets(data);
    let mut patched = data.to_vec();
    let (mut changes, mut missing) = (vec![], vec![]);
    for (key, name, value) in bool_targets(start_values) {
        let Some(off) = offsets.get(&key) else { missing.push(name); continue };
        let old = snap.bools[&key];
        if old != value {
            patched[*off..*off + 4].copy_from_slice(&(value as u32).to_le_bytes());
            changes.push((name, old, value));
        }
    }
    Ok(Plan { data: patched, changes, missing })
}

pub fn backup_path(path: &Path) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let name = path.file_name().unwrap().to_string_lossy().to_string();
    let mut target = path.with_file_name(format!("{name}{BACKUP_SUFFIX}{stamp}"));
    let mut i = 1;
    while target.exists() { i += 1; target = path.with_file_name(format!("{name}{BACKUP_SUFFIX}{stamp}-{i}")); }
    target
}

pub struct PatchReport { pub path: PathBuf, pub changes: Vec<(String, bool, bool)>, pub missing: Vec<String>, pub backup: Option<PathBuf> }

pub fn patch_save(path: &Path, start_values: &serde_json::Map<String, Value>, markers: &[String]) -> anyhow::Result<PatchReport> {
    if let Some(game) = running_game() { return Err(SavePatchRefused::GameRunning(format!("Close the game first ({game} is running).")).into()); }
    let snap = load_snapshot(path)?;
    let data = std::fs::read(path)?;
    use sha2::Digest;
    if snap.sha256 != hex::encode(sha2::Sha256::digest(&data)) {
        return Err(SavePatchRefused::Refused("The save changed while it was read; try again.".into()).into());
    }
    let plan = plan_patch(&data, start_values, markers)?;
    let mut report = PatchReport { path: path.to_path_buf(), changes: plan.changes.clone(), missing: plan.missing.clone(), backup: None };
    if plan.changes.is_empty() { return Ok(report); }
    let backup = backup_path(path);
    crate::fsutil::copy_file(path, &backup)?;
    report.backup = Some(backup.clone());
    let tmp = path.with_file_name(format!("{}.rando-tmp", path.file_name().unwrap().to_string_lossy()));
    let r = (|| -> anyhow::Result<()> {
        crate::fsutil::write_sync(&tmp, &plan.data)?;
        std::fs::rename(&tmp, path)?;
        let written = std::fs::read(path)?;
        let after = decode_progress(&written)?;
        let expected = decode_progress(&plan.data)?;
        if written != plan.data || after.bools != expected.bools || written.len() != data.len() {
            anyhow::bail!(SavePatchRefused::Refused("The save read back differs from what was written.".into()));
        }
        Ok(())
    })();
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        crate::fsutil::copy_file(&backup, path)?;
        return Err(e);
    }
    Ok(report)
}

pub fn pending_changes(path: &Path, start_values: &serde_json::Map<String, Value>, markers: &[String]) -> Vec<String> {
    match std::fs::read(path).ok().and_then(|d| plan_patch(&d, start_values, markers).ok()) {
        Some(p) => p.changes.into_iter().map(|c| c.0).collect(),
        None => vec![],
    }
}

pub fn saves_from(manifest: &Value) -> Option<String> {
    let s = manifest.get("saves_from").filter(|v| truthy(v)).or_else(|| manifest.get("app_version").filter(|v| truthy(v)))?;
    Some(match s { Value::String(s) => s.clone(), other => other.to_string() })
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false, Value::Bool(b) => *b, Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(), Value::Object(o) => !o.is_empty(),
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
    }
}

/// Booleans to set in the saves of `manifest`'s seed (start values; SAVE_FIXES is empty).
pub fn migration_values(manifest: &Value, _previous: Option<&Value>) -> serde_json::Map<String, Value> {
    let mut values = manifest.get("start_values").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    if !bool_targets(&values).is_empty() { values.insert(seed_marker_name(manifest), Value::Bool(true)); }
    values
}

pub fn migration_markers(manifest: &Value, previous: Option<&Value>) -> Vec<String> {
    let mut markers = vec![seed_marker_name(manifest)];
    let mut add = |m: String, markers: &mut Vec<String>| if !markers.contains(&m) { markers.push(m) };
    if let Some(prev) = previous {
        if prev.is_object() && prev.get("settings") == manifest.get("settings") { add(seed_marker_name(prev), &mut markers); }
    }
    if !manifest.get("save_seed_id").map(truthy).unwrap_or(false) {
        if let Some(settings) = manifest.get("settings").filter(|s| s.is_object()) {
            use crate::randomizer::randomizer_core::{settings_identity_of, Settings, SEED_MARKER_PREFIX};
            if let Ok(s) = Settings::from_dict(settings) {
                for (g, a) in crate::randomizer::artifact::ACCEPTED_GENERATORS {
                    if let Ok(id) = settings_identity_of(&s, g, a) { add(format!("{SEED_MARKER_PREFIX}{id}"), &mut markers); }
                }
            }
        }
    }
    markers
}

pub fn migration_candidates(paths: &[PathBuf], manifest: &Value, previous: Option<&Value>) -> Vec<(PathBuf, Vec<String>)> {
    let values = migration_values(manifest, previous);
    if bool_targets(&values).is_empty() { return vec![]; }
    let markers = migration_markers(manifest, previous);
    paths.iter().filter_map(|p| { let n = pending_changes(p, &values, &markers); if n.is_empty() { None } else { Some((p.clone(), n)) } }).collect()
}
