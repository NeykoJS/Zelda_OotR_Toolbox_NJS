//! A generated seed folder: its manifest, its check catalogue, and whether this version accepts it.
use crate::pyjson;
use crate::randomizer::randomizer_core::{settings_identity_of, Settings, BUILD, RESTBL, TITLE};
use anyhow::{bail, Result};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const ACCEPTED_GENERATORS: &[(&str, &str)] = &[
    ("0.1.0", "kokiri-qol-v1"), ("0.2.0", "prudent-chests-v2"), ("0.3.0", "native-environment-v1"),
    ("0.4.0", "ap-glitchless-v1"), ("0.5.0", "ap-glitchless-v2"), ("0.6.0", "ap-glitchless-v2"),
    ("0.7.0", "ap-glitchless-v3"), ("0.8.0", "ap-glitchless-v4"), ("0.9.0", "ap-glitchless-v5"),
    ("0.10.0", "ap-glitchless-v5"), ("0.11.0", "ap-glitchless-v5"), ("0.11.1", "ap-glitchless-v5"),
    ("0.11.2", "ap-glitchless-v5"), ("0.11.3", "ap-glitchless-v5"), ("0.11.4", "ap-glitchless-v5"),
    ("0.10.1", "ap-glitchless-v5"), ("0.12.0", "ap-glitchless-v5"), ("0.12.1", "ap-glitchless-v5"),
    ("0.12.2", "ap-glitchless-v5"), ("0.12.3", "ap-glitchless-v5"), ("0.12.4", "ap-glitchless-v5"),
    ("0.12.5", "ap-glitchless-v5"), ("0.12.6", "ap-glitchless-v5"), ("0.12.7", "ap-glitchless-v5"),
    ("0.12.8", "ap-glitchless-v5"), ("0.12.16", "ap-glitchless-v5"), ("0.12.18", "ap-glitchless-v5"),
    ("0.12.19", "ap-glitchless-v5"), ("0.12.20", "ap-glitchless-v5"),
    ("0.12.21", "ap-glitchless-v5"), ("0.12.22", "ap-glitchless-v5"), ("0.12.23", "ap-glitchless-v5")];

pub const QOL_FOLDER: &str = "OoT_QoL";
pub const QOL_KIND: &str = "qol";
pub const RELOAD_TEST_STATE: &str = "reload_test.json";

const VALIDATE_SUPPORTED: &[&str] = &["0.2.0", "0.3.0", "0.4.0", "0.5.0", "0.6.0", "0.7.0", "0.8.0", "0.9.0", "0.10.0", "0.11.0",
    "0.11.1", "0.11.2", "0.11.3", "0.11.4", "0.10.1", "0.12.0", "0.12.1", "0.12.2", "0.12.3", "0.12.16", "0.12.18", "0.12.19",
    "0.12.20", "0.12.21", "0.12.22", "0.12.23"];
const RAW_IDENTITY: &[&str] = &["0.1.0", "0.4.0", "0.9.0", "0.10.0", "0.11.0", "0.11.1", "0.11.2", "0.11.3", "0.11.4", "0.10.1"];

fn sha(data: &[u8]) -> String { hex::encode(Sha256::digest(data)) }

pub fn seed_original(seed: &Path, name: &str, data: Vec<u8>) -> Vec<u8> {
    let state = seed.join(RELOAD_TEST_STATE);
    let backup = seed.join(format!("{RELOAD_TEST_STATE}.restbl"));
    if name != RESTBL || !state.is_file() || !backup.is_file() { return data; }
    let installed = pyjson::read(&state).ok().and_then(|v| v.get("restbl_sha256").and_then(|x| x.as_str()).map(String::from));
    match installed {
        Some(i) if !i.is_empty() && sha(&data) == i => std::fs::read(&backup).unwrap_or(data),
        _ => data,
    }
}

pub struct Artifact { pub manifest: Value, pub checks: Value }

pub fn read_artifact(directory: &Path) -> Result<Artifact> {
    let directory = crate::paths::resolve(directory);
    let manifest = pyjson::read(&directory.join("manifest.json"))?;
    let m = manifest.as_object().cloned().unwrap_or_default();
    let s = |k: &str| m.get(k).and_then(|v| v.as_str()).map(String::from);
    if s("kind").as_deref() == Some(QOL_KIND) { bail!("This folder is a quality-of-life install, not a randomizer seed."); }
    if m.get("schema_version").and_then(|v| v.as_i64()) != Some(1) || s("title_id").as_deref() != Some(TITLE) || s("build_id").as_deref() != Some(BUILD) {
        bail!("Unsupported manifest or build.");
    }
    let settings_value = m.get("settings").cloned().unwrap_or(Value::Null);
    let settings = Settings::from_dict(&settings_value)?;
    let (g, a) = (s("generator_version").unwrap_or_default(), s("adapter_version").unwrap_or_default());
    if !ACCEPTED_GENERATORS.iter().any(|(x, y)| *x == g && *y == a) { bail!("Unsupported generator version."); }
    if VALIDATE_SUPPORTED.contains(&g.as_str()) { settings.validate_supported()?; }
    let identity = if RAW_IDENTITY.contains(&g.as_str()) {
        let mut o = Map::new();
        o.insert("generator".into(), Value::from(g.clone()));
        o.insert("adapter".into(), Value::from(a.clone()));
        o.insert("settings".into(), settings_value.clone());
        sha(pyjson::canonical(&Value::Object(o)).as_bytes())
    } else { settings_identity_of(&settings, &g, &a)? };
    if s("seed_id").as_deref() != Some(identity.as_str()) { bail!("Seed identity does not match its settings."); }
    let Some(Value::Object(files)) = m.get("files") else { bail!("The mod holds no resource to install.") };
    if files.is_empty() { bail!("The mod holds no resource to install."); }
    let romfs = directory.join("romfs");
    let files: Vec<(&String, &Value)> = files.iter().collect();
    crate::parallel::each(&files, |(name, info)| {
        if name.starts_with('/') || name.split('/').any(|p| p == "..") || name.contains('\\') || name.contains(':') { bail!("Invalid resource path."); }
        let path = crate::paths::resolve(&romfs.join(name));
        if !path.starts_with(&romfs) { bail!("Resource outside the mod."); }
        let data = seed_original(&directory, name, std::fs::read(&path)?);
        if Some(data.len() as u64) != info.get("size").and_then(|v| v.as_u64()) || Some(sha(&data).as_str()) != info.get("sha256").and_then(|v| v.as_str()) {
            bail!("Modified or incomplete resource: {name}");
        }
        Ok(())
    })?;
    let checks = pyjson::read(&directory.join("checks.json"))?;
    if checks.get("seed_id") != m.get("seed_id") { bail!("The check catalogue belongs to another seed."); }
    let Some(Value::Array(rows)) = checks.get("checks") else { bail!("Invalid tracking catalogue.") };
    let mut ids = std::collections::HashSet::new();
    for c in rows {
        let ok = c.get("id").map(|v| v.is_string()).unwrap_or(false) && c.get("name").map(|v| v.is_string()).unwrap_or(false)
            && c.get("region").map(|v| v.is_string()).unwrap_or(false);
        if !ok { bail!("Invalid tracking catalogue."); }
        ids.insert(c["id"].as_str().unwrap().to_string());
    }
    if ids.len() != rows.len() { bail!("Duplicate tracking identifiers."); }
    if let Some(t) = m.get("tracking").filter(|t| crate::randomizer::save_patch::truthy(t)) {
        let raw = std::fs::read(directory.join("tracking.json"))?;
        let tracking = pyjson::loads(&String::from_utf8_lossy(&raw))?;
        if Some(sha(&raw).as_str()) != t.get("sha256").and_then(|v| v.as_str()) || tracking.get("seed_id") != m.get("seed_id")
            || tracking.get("schema_version").and_then(|v| v.as_i64()) != Some(1) {
            bail!("Tracking data modified or belonging to another seed.");
        }
    }
    Ok(Artifact { manifest, checks })
}

pub fn regeneration_settings(manifest: &Value) -> Option<Settings> {
    if !manifest.is_object() { return None; }
    if let Some(made_by) = manifest.get("app_version").filter(|v| !v.is_null()) {
        let made = made_by.as_str().map(String::from).unwrap_or_else(|| made_by.to_string());
        if crate::versions::version_key(&made).is_none() || !crate::versions::is_newer(crate::randomizer::randomizer_core::APP_VERSION, &made) { return None; }
    }
    let s = Settings::from_dict(manifest.get("settings")?).ok()?;
    s.validate_supported().ok()?;
    Some(s)
}

pub fn installed_regeneration(directory: &Path) -> Option<Settings> {
    regeneration_settings(&read_artifact(directory).ok()?.manifest)
}

pub fn is_randomizer_seed(directory: &Path) -> bool {
    let name = crate::fsutil::name_of(directory);
    if !directory.is_dir() || !name.starts_with("OoT_Randomizer_") { return false; }
    let Ok(m) = pyjson::read(&directory.join("manifest.json")) else { return false };
    let Some(seed) = m.get("seed_id").and_then(|v| v.as_str()) else { return false };
    m.get("title_id").and_then(|v| v.as_str()) == Some(TITLE) && name == format!("OoT_Randomizer_{}", seed.chars().take(16).collect::<String>())
}

pub fn is_qol_install(directory: &Path) -> bool {
    if !directory.is_dir() || crate::fsutil::name_of(directory) != QOL_FOLDER { return false; }
    let Ok(m) = pyjson::read(&directory.join("manifest.json")) else { return false };
    m.get("kind").and_then(|v| v.as_str()) == Some(QOL_KIND) && m.get("title_id").and_then(|v| v.as_str()) == Some(TITLE)
}

pub fn manifest_of(directory: &Path) -> Value {
    match pyjson::read(&directory.join("manifest.json")) { Ok(v @ Value::Object(_)) => v, _ => Value::Object(Map::new()) }
}

pub fn seed_dirs(mods: &Path) -> Vec<PathBuf> { crate::fsutil::children(mods).into_iter().filter(|p| is_randomizer_seed(p)).collect() }
