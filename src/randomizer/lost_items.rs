//! Items lost before 1.3.0: the game writes a broken pot, bush, crate, rock or beehive in the save
//! as soon as it breaks. When its item was never received, the source stayed broken for good.
//! Before the game starts, those sources are taken off that list: they drop their item again.
use crate::formats::save_file::{decode_progress, load_snapshot, PROGRESS_TYPE_HASH};
use crate::randomizer::save_patch;
use anyhow::{bail, Result};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The sources of this seed that are broken in the save while their check is not recorded.
fn lost_sources(data: &[u8], tracking: &Value) -> Result<BTreeSet<u64>> {
    let snap = decode_progress(data)?;
    let marker = match &tracking["seed_marker"] { Value::String(s) => s.parse().ok(), v => v.as_u64() };
    // Another seed's save: nothing is known about it.
    if marker.and_then(|m| snap.bools.get(&(m as u32))) != Some(&true) { return Ok(BTreeSet::new()); }
    Ok(tracking["repeatables"].as_array().into_iter().flatten().filter(|r| r["kind"] == "pickup").filter_map(|r| {
        let source: u64 = r["id"].as_str()?.rsplit('#').next()?.parse().ok()?;
        let flag = r["flag_hash"].as_u64()? as u32;
        (snap.bool64.contains(&source) && snap.bools.get(&flag) == Some(&false)).then_some(source)
    }).collect())
}

/// The same save without these sources. The list is the last thing in the file: sorted, ended by a zero.
fn without_sources(data: &[u8], lost: &BTreeSet<u64>) -> Result<Vec<u8>> {
    let before = decode_progress(data)?;
    let u32at = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
    let table_end = u32at(8) as usize;
    let Some(entry) = (32..table_end).step_by(8).find(|o| u32at(*o) == PROGRESS_TYPE_HASH) else { bail!("Collection list not found.") };
    let start = u32at(entry + 4) as usize;
    let mut out = data[..start].to_vec();
    for raw in data[start..].chunks(8) {
        let known = raw.try_into().map(u64::from_le_bytes).map(|v| lost.contains(&v)).unwrap_or(false);
        if !known { out.extend_from_slice(raw); }
    }
    let after = decode_progress(&out)?;
    let expected: BTreeSet<u64> = before.bool64.iter().copied().filter(|h| !lost.contains(h)).collect();
    if after.bools != before.bools || after.ints != before.ints || after.strings != before.strings
        || after.bool64.iter().copied().collect::<BTreeSet<u64>>() != expected || out.len() + 8 * lost.len() != data.len() {
        bail!("The save read back differs from what was meant.");
    }
    Ok(out)
}

/// Put the saves of a seed right (the account's slots and Longshot's working copy of them); each one
/// changed is kept as it was in `backups`. Returns how many sources came back.
pub fn recover(seed: &Path, accounts: &[PathBuf], backups: &Path) -> Result<usize> {
    let tracking = crate::pyjson::read(&seed.join("tracking.json"))?;
    let mut found = BTreeSet::new();
    rewrite_saves(accounts, backups, |data| {
        let lost = lost_sources(data, &tracking)?;
        if lost.is_empty() { return Ok(None); }
        let fixed = without_sources(data, &lost)?;
        found.extend(lost);
        Ok(Some(fixed))
    })?;
    Ok(found.len())
}

/// Adult starts made before 1.3.0 have neither the minimap nor the map of the menu: the marks the
/// game waits for are put in their saves. Returns how many saves changed.
pub fn recover_adult_maps(seed: &Path, accounts: &[PathBuf], backups: &Path) -> Result<usize> {
    use crate::patching::adult_start::{enabled, MAP_VALUES};
    let manifest = crate::pyjson::read(&seed.join("manifest.json"))?;
    if !enabled(manifest.pointer("/settings/full").and_then(|v| v.as_object())) { return Ok(0); }
    let values = MAP_VALUES.iter().map(|k| (k.to_string(), Value::Bool(true))).collect();
    let marker = [save_patch::seed_marker_name(&manifest)];
    let mut count = 0;
    rewrite_saves(accounts, backups, |data| {
        // Refused: another seed's save, left alone.
        let Ok(plan) = save_patch::plan_patch(data, &values, &marker) else { return Ok(None) };
        if plan.changes.is_empty() { return Ok(None); }
        count += 1;
        Ok(Some(plan.data))
    })?;
    Ok(count)
}

/// Every save of these accounts goes through `fix`; one it changes is first copied to `backups`.
fn rewrite_saves(accounts: &[PathBuf], backups: &Path, mut fix: impl FnMut(&[u8]) -> Result<Option<Vec<u8>>>) -> Result<()> {
    for account in accounts {
        for path in crate::fsutil::walk_files(account).into_iter().filter(|p| crate::fsutil::name_of(p) == "progress.sav") {
            // An unreadable save is the game's business, not a reason to stop.
            if load_snapshot(&path).is_err() { continue; }
            let data = std::fs::read(&path)?;
            let Some(fixed) = fix(&data)? else { continue };
            std::fs::create_dir_all(backups)?;
            let slot = path.parent().map(|p| crate::fsutil::name_of(p)).unwrap_or_default();
            crate::fsutil::write_sync(&backups.join(format!("{}-{slot}-{}.sav", chrono::Local::now().format("%Y%m%d-%H%M%S"), uuid::Uuid::new_v4().simple())), &data)?;
            let tmp = path.with_extension("rando-tmp");
            crate::fsutil::write_sync(&tmp, &fixed)?;
            if let Err(e) = std::fs::rename(&tmp, &path) { let _ = std::fs::remove_file(&tmp); return Err(e.into()); }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A minimal save: two booleans (the seed's marker, a check) and the list of broken sources.
    fn save(check: bool, broken: &[u64]) -> Vec<u8> {
        let mut table: Vec<(u32, u32)> = vec![(0, 0), (7, 1), (9, check as u32)];
        table.extend((1..=32).map(|s| (0, s)));
        let end = 32 + (table.len() + 1) * 8;
        table.push((PROGRESS_TYPE_HASH, end as u32));
        let mut out = vec![];
        for v in [crate::formats::save_file::MAGIC, crate::formats::save_file::FORMAT_VERSION, end as u32] { out.extend(v.to_le_bytes()); }
        out.resize(32, 0);
        for (k, v) in table { out.extend(k.to_le_bytes()); out.extend(v.to_le_bytes()); }
        for h in broken.iter().chain([&0]) { out.extend(h.to_le_bytes()); }
        out
    }

    #[test]
    fn a_source_whose_item_was_lost_comes_back() {
        let dir = std::env::temp_dir().join(format!("oot-lost-{}", uuid::Uuid::new_v4().simple()));
        let (seed, account, backups) = (dir.join("seed"), dir.join("save"), dir.join("copies"));
        let slot = account.join("slot_00").join("progress.sav");
        for d in [&seed, &account.join("slot_00")] { std::fs::create_dir_all(d).unwrap(); }
        let tracking = |marker: u32| json!({"seed_marker": marker, "repeatables": [
            {"id": "Zone#pots#50", "kind": "pickup", "flag_hash": 9}, {"id": "Zone#shop#Shop_X#60", "kind": "shop", "flag_hash": 9}]});
        let write = |m: u32| std::fs::write(seed.join("tracking.json"), crate::pyjson::pretty(&tracking(m))).unwrap();
        write(7);
        let run = || recover(&seed, &[account.clone()], &backups).unwrap();
        // Lost: only that source leaves the list, and the save is kept as it was.
        std::fs::write(&slot, save(false, &[40, 50, 60])).unwrap();
        assert_eq!(run(), 1);
        assert_eq!(std::fs::read(&slot).unwrap(), save(false, &[40, 60]));
        assert_eq!(std::fs::read(std::fs::read_dir(&backups).unwrap().next().unwrap().unwrap().path()).unwrap(), save(false, &[40, 50, 60]));
        assert_eq!(run(), 0);
        // Received: nothing changes. Another seed's save: neither.
        std::fs::write(&slot, save(true, &[50])).unwrap();
        assert_eq!(run(), 0);
        write(8);
        std::fs::write(&slot, save(false, &[50])).unwrap();
        assert_eq!(run(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_adult_start_gets_its_maps_back() {
        use crate::catalog::hashing::murmur3;
        let dir = std::env::temp_dir().join(format!("oot-maps-{}", uuid::Uuid::new_v4().simple()));
        let (seed, account, backups) = (dir.join("seed"), dir.join("save"), dir.join("copies"));
        let slot = account.join("slot_00").join("progress.sav");
        for d in [&seed, &account.join("slot_00")] { std::fs::create_dir_all(d).unwrap(); }
        let manifest = |age: &str| json!({"seed_id": "0123456789abcdef", "save_seed_id": "0123456789abcdef", "settings": {"full": {"starting_age": age}}});
        let marker = save_patch::seed_marker_name(&manifest("adult"));
        let write = |age: &str| std::fs::write(seed.join("manifest.json"), crate::pyjson::pretty(&manifest(age))).unwrap();
        let save = |mine: bool, maps: bool| {
            let mut table: Vec<(u32, u32)> = vec![(0, 0), (murmur3(&marker), mine as u32), (9, 0)];
            table.extend(crate::patching::adult_start::MAP_VALUES.iter().map(|k| (murmur3(k), maps as u32)));
            table.extend((1..=32).map(|s| (0, s)));
            let end = 32 + (table.len() + 1) * 8;
            table.push((PROGRESS_TYPE_HASH, end as u32));
            let mut out = vec![];
            for v in [crate::formats::save_file::MAGIC, crate::formats::save_file::FORMAT_VERSION, end as u32] { out.extend(v.to_le_bytes()); }
            out.resize(32, 0);
            for (k, v) in table { out.extend(k.to_le_bytes()); out.extend(v.to_le_bytes()); }
            for h in [40u64, 0] { out.extend(h.to_le_bytes()); }
            out
        };
        let run = || recover_adult_maps(&seed, &[account.clone()], &backups).unwrap();
        // A child start, then another seed's save: nothing moves.
        write("child");
        std::fs::write(&slot, save(true, false)).unwrap();
        assert_eq!(run(), 0);
        write("adult");
        std::fs::write(&slot, save(false, false)).unwrap();
        assert_eq!(run(), 0);
        assert!(!backups.exists());
        // Only the four marks change, once, and the save is kept as it was.
        std::fs::write(&slot, save(true, false)).unwrap();
        assert_eq!(run(), 1);
        assert_eq!(std::fs::read(&slot).unwrap(), save(true, true));
        assert_eq!(std::fs::read(std::fs::read_dir(&backups).unwrap().next().unwrap().unwrap().path()).unwrap(), save(true, false));
        assert_eq!(run(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
