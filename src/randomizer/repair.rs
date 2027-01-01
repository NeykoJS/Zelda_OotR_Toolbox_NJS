//! Seeds made before 1.3.0, put right where they are installed: same seed, same items, same save.
//! With the Master Sword shuffled, an adult Link without it could have no way back to his childhood (patching/master_sword_item.rs).
//! With the game's common pictures inside, the ocarina showed the Switch's buttons whatever the controller (patching/title_badge.rs).
//! With 5 Big Poes or less to bring back, the collector ended his quest before the sale that gives the check (patching/adult_start.rs).
use crate::formats::resources::{decompress, recompress, Dictionaries};
use crate::patching::master_sword_item::{pedestal_action, PEDESTAL_ACTION, PEDESTAL_PACK};
use crate::patching::adult_start::{patch_big_poes, poe_points, POE_FLOW};
use crate::patching::title_badge::COMMON_BNTX;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::path::Path;

/// Is it a seed whose pedestal has another action than it should? Read from its manifest alone.
pub fn needs_repair(seed: &Path) -> bool {
    let Ok(m) = crate::pyjson::read(&seed.join("manifest.json")) else { return false };
    m["settings"]["full"]["shuffle_master_sword"] == true && m["files"].get(PEDESTAL_PACK).is_some() && m["pedestal_action"] != PEDESTAL_ACTION
}

/// The number of Big Poes asked by a seed whose collector ended his quest without the check (5 or less, before 1.3.0).
fn poes_to_repair(manifest: &Value) -> Option<i64> {
    let skips = &manifest["skips"];
    skips["big_poes"].as_i64().filter(|n| (1..=5).contains(n) && skips["big_poe_points"].is_null())
}

/// Replace one file of this installed seed. The manifest follows (`done` writes the mark of the repair), so the seed is
/// still accepted; a file that is not the one the manifest names is left alone.
fn repair_file(seed: &Path, name: &str, dicts: &Dictionaries, fix: &dyn Fn(&[u8]) -> Result<Vec<u8>>, done: &dyn Fn(&mut Value)) -> Result<()> {
    let manifest_path = seed.join("manifest.json");
    let mut manifest = crate::pyjson::read(&manifest_path)?;
    let path = seed.join("romfs").join(name);
    let old = std::fs::read(&path)?;
    let raw = decompress(&old, dicts)?;
    let fixed = fix(&raw)?;
    // Already right when a repair was cut before the manifest: it only has to follow.
    let named = manifest["files"][name]["sha256"].as_str() == Some(crate::randomizer::generate::sha256(&old).as_str());
    if !named && fixed != raw { bail!("Modified resource: {name}"); }
    // The game's table of resource sizes is not touched: the unpacked size must stay the same.
    if fixed.len() != raw.len() { bail!("Unexpected size: {name}."); }
    let new = if fixed == raw { old.clone() } else { recompress(&fixed, &old, dicts)? };
    if !manifest.is_object() { bail!("manifest"); }
    manifest["files"][name] = json!({"size": new.len(), "sha256": crate::randomizer::generate::sha256(&new)});
    done(&mut manifest);
    // Both files are written aside, then put in place; the old one comes back if the manifest cannot be.
    let (file_tmp, manifest_tmp) = (path.with_extension("tmp"), manifest_path.with_extension("tmp"));
    std::fs::write(&file_tmp, &new)?;
    std::fs::write(&manifest_tmp, crate::randomizer::finish::text_bytes(&crate::pyjson::pretty(&manifest)))?;
    std::fs::rename(&file_tmp, &path)?;
    if let Err(e) = std::fs::rename(&manifest_tmp, &manifest_path) { std::fs::write(&path, &old)?; return Err(e.into()); }
    Ok(())
}

/// Give the pedestal of this installed seed its right action.
pub fn repair_pedestal(seed: &Path, dicts: &Dictionaries) -> Result<()> {
    repair_file(seed, PEDESTAL_PACK, dicts, &|raw| pedestal_action(raw), &|m| m["pedestal_action"] = Value::from(PEDESTAL_ACTION))
}

/// Give the Big Poe collector of this installed seed the right counts.
pub fn repair_big_poes(seed: &Path, dicts: &Dictionaries) -> Result<()> {
    let manifest = crate::pyjson::read(&seed.join("manifest.json"))?;
    let Some(count) = poes_to_repair(&manifest) else { return Ok(()) };
    let files: Vec<String> = manifest["files"].as_object().into_iter().flatten().map(|(name, _)| name.clone())
        .filter(|name| name.starts_with(&format!("Event/EventFlow/{POE_FLOW}."))).collect();
    for (n, name) in files.iter().enumerate() {
        let last = n + 1 == files.len();
        repair_file(seed, name, dicts, &|raw| patch_big_poes(raw, count), &|m| if last { m["skips"]["big_poe_points"] = json!(poe_points(count)); })?;
    }
    Ok(())
}

/// Take the game's common pictures out of this seed (its badge in the main menu goes with them): Longshot can then draw
/// the buttons of the player's controller. Returns whether it had them; a file the manifest does not name is left alone.
pub fn free_button_icons(seed: &Path) -> Result<bool> {
    let manifest_path = seed.join("manifest.json");
    let Ok(mut manifest) = crate::pyjson::read(&manifest_path) else { return Ok(false) };
    if manifest["files"].get(COMMON_BNTX).is_none() || manifest["skips"]["title_badge"].get(COMMON_BNTX).is_none() { return Ok(false); }
    // The file first: cut before the manifest, the next start ends the work.
    match std::fs::remove_file(seed.join("romfs").join(COMMON_BNTX)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    if let Value::Object(files) = &mut manifest["files"] { files.shift_remove(COMMON_BNTX); }
    if let Value::Object(badges) = &mut manifest["skips"]["title_badge"] { badges.shift_remove(COMMON_BNTX); }
    let tmp = manifest_path.with_extension("tmp");
    std::fs::write(&tmp, crate::randomizer::finish::text_bytes(&crate::pyjson::pretty(&manifest)))?;
    std::fs::rename(&tmp, &manifest_path)?;
    Ok(true)
}

/// The seeds installed in this mods folder. Returns how many were repaired.
pub fn repair_installed(mods: &Path, nup: &Path) -> Result<usize> {
    let all: Vec<_> = std::fs::read_dir(mods)?.flatten().map(|e| e.path()).collect();
    let mut icons = 0;
    for seed in &all { if free_button_icons(seed).context(tr!("Les boutons de ta manette n'ont pas pu être rétablis sur l'ocarina dans cette seed", "Your controller's buttons could not be restored on the ocarina in this seed"))? { icons += 1; } }
    let pedestals: Vec<_> = all.iter().filter(|p| needs_repair(p)).collect();
    let poes: Vec<_> = all.iter().filter(|p| crate::pyjson::read(&p.join("manifest.json")).is_ok_and(|m| poes_to_repair(&m).is_some())).collect();
    if pedestals.is_empty() && poes.is_empty() { return Ok(icons); }
    let game = crate::game::gamefs::GameFs::open(nup)?;
    for seed in &pedestals { repair_pedestal(seed, &game.dicts).context(tr!("Le socle de l'Épée de Légende n'a pas pu être réparé dans cette seed : Link adulte pourrait ne pas redevenir enfant sans elle", "The Master Sword pedestal could not be repaired in this seed: adult Link might not become a child again without it"))?; }
    for seed in &poes { repair_big_poes(seed, &game.dicts).context(tr!("Le collectionneur de Gros Poes n'a pas pu être réparé dans cette seed : il pourrait ne jamais donner son objet", "The Big Poe collector could not be repaired in this seed: they might never give their item"))?; }
    Ok(icons + pedestals.len() + poes.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patching::master_sword_item::test_pack;

    #[test]
    fn an_old_seed_leaves_the_button_icons_to_longshot() {
        let dir = std::env::temp_dir().join(format!("oot-icons-{}", uuid::Uuid::new_v4().simple()));
        let seed = dir.join("OoT_Randomizer_x");
        let title = crate::patching::title_badge::TITLE_BNTX;
        for name in [COMMON_BNTX, title] {
            let path = seed.join("romfs").join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"x").unwrap();
        }
        let write = |m: &Value| std::fs::write(seed.join("manifest.json"), crate::pyjson::pretty(m)).unwrap();
        let manifest = json!({"seed_id": "x", "files": {COMMON_BNTX: {"size": 1}, title: {"size": 1}}, "skips": {"title_badge": {title: {}, COMMON_BNTX: {}}}});
        // A mod of someone else that brings its own pictures keeps them.
        write(&json!({"files": {COMMON_BNTX: {"size": 1}}}));
        assert!(!free_button_icons(&seed).unwrap() && seed.join("romfs").join(COMMON_BNTX).is_file());
        write(&manifest);
        // The game is not needed for this repair.
        assert_eq!(repair_installed(&dir, Path::new("missing.nup")).unwrap(), 1);
        assert!(!seed.join("romfs").join(COMMON_BNTX).exists() && seed.join("romfs").join(title).is_file());
        assert_eq!(crate::pyjson::read(&seed.join("manifest.json")).unwrap(), json!({"seed_id": "x", "files": {title: {"size": 1}}, "skips": {"title_badge": {title: {}}}}));
        assert_eq!(repair_installed(&dir, Path::new("missing.nup")).unwrap(), 0);
        // Cut between the two files: the next start ends the work.
        write(&manifest);
        assert!(free_button_icons(&seed).unwrap() && !free_button_icons(&seed).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_old_seed_gets_the_new_pedestal() {
        let dir = std::env::temp_dir().join(format!("oot-repair-{}", uuid::Uuid::new_v4().simple()));
        let path = dir.join("romfs").join(PEDESTAL_PACK);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let old = zstd::bulk::compress(&test_pack(1302650721, 2411603822), 10).unwrap();
        std::fs::write(&path, &old).unwrap();
        let manifest = json!({"seed_id": "x", "settings": {"full": {"shuffle_master_sword": true}},
            "files": {PEDESTAL_PACK: {"size": old.len(), "sha256": crate::randomizer::generate::sha256(&old)}}});
        let write = |m: &Value| std::fs::write(dir.join("manifest.json"), crate::pyjson::pretty(m)).unwrap();
        let follows = || {
            let (m, data) = (crate::pyjson::read(&dir.join("manifest.json")).unwrap(), std::fs::read(&path).unwrap());
            m["seed_id"] == "x" && m["files"][PEDESTAL_PACK]["sha256"] == json!(crate::randomizer::generate::sha256(&data)) && m["files"][PEDESTAL_PACK]["size"] == json!(data.len())
                && decompress(&data, &vec![]).unwrap() == test_pack(3988115166, 3988115166)
        };
        write(&manifest);
        assert!(needs_repair(&dir));
        repair_pedestal(&dir, &vec![]).unwrap();
        assert!(follows() && !needs_repair(&dir));
        // Cut between the two files: the next start ends the work.
        write(&manifest);
        repair_pedestal(&dir, &vec![]).unwrap();
        assert!(follows() && !needs_repair(&dir));
        // The first try of 1.3.0: the prompt was changed, not the answer.
        let half = zstd::bulk::compress(&test_pack(3988115166, 2411603822), 10).unwrap();
        std::fs::write(&path, &half).unwrap();
        let mut tried = manifest.clone();
        tried["pedestal_action"] = json!("Check");
        tried["files"][PEDESTAL_PACK] = json!({"size": half.len(), "sha256": crate::randomizer::generate::sha256(&half)});
        write(&tried);
        assert!(needs_repair(&dir));
        repair_pedestal(&dir, &vec![]).unwrap();
        assert!(follows() && !needs_repair(&dir));
        // Another file than the one of the seed is not touched, nor a seed that does not shuffle the sword.
        write(&manifest);
        std::fs::write(&path, zstd::bulk::compress(&test_pack(2411603822, 2411603822), 10).unwrap()).unwrap();
        assert!(repair_pedestal(&dir, &vec![]).is_err());
        write(&json!({"settings": {"full": {"shuffle_master_sword": false}}, "files": {PEDESTAL_PACK: {}}}));
        assert!(!needs_repair(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
