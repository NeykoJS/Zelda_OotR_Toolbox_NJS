//! Seeds in the game's mods folder: conservative installation, archiving and conflicts.
use crate::fsutil::{children, name_of};
use crate::pc_port::is_port_folder;
use crate::randomizer::artifact::{is_qol_install, is_randomizer_seed, manifest_of, read_artifact, QOL_FOLDER};
use crate::randomizer::randomizer_core::{settings_identity, Settings, TITLE};
use anyhow::{bail, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn archive_previous_seeds(title_dir: &Path, archive: &Path, keep: Option<&str>) -> Result<Vec<PathBuf>> {
    let mut moved = vec![];
    if !title_dir.is_dir() { return Ok(moved); }
    for other in children(title_dir) {
        if Some(name_of(&other).as_str()) != keep && is_randomizer_seed(&other) {
            std::fs::create_dir_all(archive)?;
            let mut target = archive.join(name_of(&other));
            if target.exists() {
                use sha2::Digest;
                let h = hex::encode(sha2::Sha256::digest(other.to_string_lossy().as_bytes()));
                target = archive.join(format!("{}-{}", name_of(&other), &h[..6]));
            }
            crate::fsutil::move_path(&other, &target)?;
            moved.push(target);
        }
    }
    Ok(moved)
}

pub fn validate_mod_directory(directory: &Path) -> Result<PathBuf> {
    let directory = crate::paths::resolve(directory);
    crate::paths::in_trial(&directory)?;
    if directory.exists() && !directory.is_dir() { bail!("The selected mods folder is a file."); }
    if name_of(&directory).to_uppercase() == TITLE { return Ok(directory); }
    if name_of(&directory).to_lowercase() == "mods" && directory.parent().map(is_port_folder).unwrap_or(false) { return Ok(directory); }
    bail!("Choose the mods folder of title {TITLE} (emulator), or the mods folder of a PC port (next to image.bin and romfs: Hookshot, Longshot...).")
}

pub fn conflicting_mods(title_dir: &Path, manifest: &Value, skip: &str) -> Vec<String> {
    let files: Vec<String> = manifest.get("files").and_then(|f| f.as_object()).map(|m| m.keys().cloned().collect()).unwrap_or_default();
    children(title_dir).into_iter().filter(|o| o.is_dir() && name_of(o) != skip && !is_randomizer_seed(o) && !is_qol_install(o)
        && files.iter().any(|n| o.join("romfs").join(n).exists())).map(|o| name_of(&o)).collect()
}

pub fn move_to_archive(directory: &Path, archive: &Path, suffix: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(crate::path_safety::fs_path(archive))?;
    let target = crate::path_safety::safe_archive_target(archive, &name_of(directory), suffix);
    crate::fsutil::move_path(&crate::path_safety::fs_path(directory), &crate::path_safety::fs_path(&target))?;
    Ok(target)
}

pub fn continued_save(title_dir: &Path, settings: &Settings) -> Result<Option<String>> {
    if settings.archipelago.is_none() || !title_dir.is_dir() { return Ok(None); }
    let patch = settings.to_dict()?.get("archipelago").cloned();
    for other in children(title_dir) {
        if !is_randomizer_seed(&other) { continue; }
        let m = crate::pyjson::read(&other.join("manifest.json"))?;
        if m.get("settings").and_then(|s| s.get("archipelago")).cloned() == patch {
            let id = m.get("save_seed_id").filter(|v| crate::randomizer::save_patch::truthy(v)).or_else(|| m.get("seed_id"));
            return Ok(id.and_then(|v| v.as_str()).map(String::from));
        }
    }
    Ok(None)
}

pub fn saves_origin(title_dir: &Path, destination: &Path, settings: &Settings) -> Result<Option<String>> {
    use crate::randomizer::save_patch::{saves_from, BEFORE_RECORDED_VERSIONS};
    use crate::versions::{is_newer, version_key};
    let mut replaced = if is_randomizer_seed(destination) { vec![destination.to_path_buf()] } else { vec![] };
    if settings.archipelago.is_some() && title_dir.is_dir() {
        let patch = settings.to_dict()?.get("archipelago").cloned();
        for other in children(title_dir) {
            if other != destination && is_randomizer_seed(&other) && manifest_of(&other).get("settings").and_then(|s| s.get("archipelago")).cloned() == patch {
                replaced.push(other);
            }
        }
    }
    let versions: Vec<String> = replaced.iter().map(|p| saves_from(&manifest_of(p)).unwrap_or_else(|| BEFORE_RECORDED_VERSIONS.into()))
        .map(|v| if version_key(&v).is_some() { v } else { BEFORE_RECORDED_VERSIONS.into() }).collect();
    let Some(oldest) = versions.into_iter().min_by(|a, b| version_key(a).cmp(&version_key(b))) else { return Ok(None) };
    Ok(if is_newer(crate::randomizer::randomizer_core::APP_VERSION, &oldest) { Some(oldest) } else { None })
}

pub fn qol_seed_warning(title_dir: &Path) -> Option<String> {
    if is_qol_install(&title_dir.join(QOL_FOLDER)) {
        Some(format!("{QOL_FOLDER} is installed in this mods folder. Turn it off in your emulator's add-ons, or move it out of the mods folder, while playing this seed."))
    } else { None }
}

pub fn seed_folder_name(settings: &Settings) -> Result<String> { Ok(format!("OoT_Randomizer_{}", &settings_identity(settings)?[..16])) }

pub fn read_artifact_ok(p: &Path) -> bool { read_artifact(p).is_ok() }
