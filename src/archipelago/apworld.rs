//! Build `oot_remake.apworld` from the local game (archipelago/apworld_build.py and the catalog
//! part of bridge.py). The apworld is the one Python part: the vendored application logic,
//! frozen in `assets/apworld_vendor.zip`, plus the catalog of this game's locations.
use super::bridge::{scan_fingerprint, stable_id, CATALOG_VERSION};
use crate::game::extra_sources::Entries;
use crate::game::remake_world::{self as rw, Groups};
use crate::logic::rando_options;
use crate::logic::world::World;
use crate::randomizer::full_randomizer::{check_name, entry_zone, prepare};
use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const PACKAGE: &str = "oot_remake";
static VENDOR: &[u8] = include_bytes!("../../assets/apworld_vendor.zip");
/// The world itself, kept as text: it takes the place of the `__init__.py` of the vendored zip.
static WORLD_INIT: &str = include_str!("../../assets/apworld_init.py");

fn manifest() -> Value {
    json!({"game": "OoT Remake", "world_version": "0.4.0", "minimum_ap_version": "0.6.2",
        "authors": ["OoT Randomizer"], "version": 7, "compatible_version": 7})
}

/// Option sets whose union covers every location and item the remake can shuffle.
fn catalog_variants() -> Vec<Map<String, Value>> {
    let mut everything = rando_options::defaults();
    for (k, v) in [("shuffle_chests", json!(true)), ("shuffle_kokiri_sword", json!(true)), ("shuffle_remake_items", json!(true)),
        ("shopsanity", json!("4")), ("tokensanity", json!("all")), ("shuffle_scrubs", json!("low")), ("shuffle_freestanding_items", json!("all")),
        ("shuffle_npc_gifts", json!(true)), ("shuffle_boss_rewards", json!(true)), ("shuffle_great_fairies", json!(true)),
        ("shuffle_quest_rewards", json!(true)), ("shuffle_child_trade", json!("shuffle")), ("shuffle_pots", json!("all")), ("shuffle_crates", json!("all")), ("shuffle_beehives", json!(true)),
        ("shuffle_master_sword", json!(true)), ("shuffle_gerudo_card", json!(true)),
        ("shuffle_bushes", json!(true)), ("shuffle_rocks", json!(true)), ("shuffle_trees", json!(true)), ("shuffle_mapcompass", json!("dungeon")),
        ("shuffle_smallkeys", json!("keysanity")), ("shuffle_bosskeys", json!("keysanity")), ("shuffle_song_items", json!("any"))] {
        everything.insert(k.into(), v);
    }
    let mut out = vec![];
    for matching in ["strict", "scene"] { for spawns in ["off", "bosses", "regional", "all"] { for rings in ["off", "all"] {
        let mut o = everything.clone();
        o.insert("chest_matching".into(), json!(matching));
        o.insert("shuffle_enemy_spawns".into(), json!(spawns));
        o.insert("key_rings".into(), json!(rings));
        o.insert("shuffle_smallkeys".into(), json!(if rings == "all" { "keysanity" } else { "vanilla" }));
        out.push(o);
    } } }
    out
}

fn location_name(data: &World, entry: &Value, gid: &str) -> String {
    let label = rw::zone_label(&entry_zone(data, entry, gid));
    let zone = if label.is_empty() { entry["folder"].as_str().unwrap_or("").to_string() } else { label };
    check_name(entry, gid, Some(&zone))
}

fn check_unique<'a>(kind: &str, names: impl Iterator<Item = &'a String>) -> Result<()> {
    let names: Vec<&String> = names.collect();
    if names.iter().collect::<BTreeSet<_>>().len() != names.len() { bail!("Duplicate {kind} names in the catalog."); }
    let mut ids = HashMap::new();
    for n in names { if ids.insert(stable_id(kind, n), ()).is_some() { bail!("{kind} ID collision: rename one {kind}."); } }
    Ok(())
}

/// Catalog shipped in the apworld.
pub fn build_catalog(data: &'static World, groups: &Groups, enemies: &[Value], extra: &Entries, game_build: &str, report: &dyn Fn(&str)) -> Result<Value> {
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    let mut items: BTreeSet<String> = data.item_table.keys().cloned().collect();
    for (index, options) in catalog_variants().iter().enumerate() {
        report(&format!("Catalogue : jeu d'options {}/16", index + 1));
        let c = prepare(data, options, groups, enemies, "catalog", true, None, Some(extra))?;
        let mut gids: Vec<&String> = c.matches.keys().collect();
        gids.sort();
        for gid in gids { names.entry(gid.clone()).or_insert_with(|| location_name(data, &c.matches[gid], gid)); }
        items.extend(c.pool.iter().cloned());
        items.extend(c.souls.items.iter().cloned());
    }
    let mut seen: HashMap<&String, usize> = HashMap::new();
    for n in names.values() { *seen.entry(n).or_insert(0) += 1; }
    let mut locations = Map::new();
    for (gid, name) in &names {
        let unique = if seen[name] == 1 { name.clone() } else { format!("{name} [{}]", gid.splitn(2, '#').last().unwrap()) };
        locations.insert(gid.clone(), Value::String(unique));
    }
    let loc_names: Vec<String> = locations.values().map(|v| v.as_str().unwrap().to_string()).collect();
    check_unique("location", loc_names.iter())?;
    check_unique("item", items.iter())?;
    let groups_v: Map<String, Value> = groups.iter().map(|(k, v)| (k.clone(), Value::Array(v.clone()))).collect();
    let extra_v: Map<String, Value> = extra.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    Ok(json!({"version": CATALOG_VERSION, "game_build": game_build, "world": data.fingerprint(),
        "scan": scan_fingerprint(groups, enemies, extra), "newest": {"rules": *crate::logic::world::TRACKER, "labels": crate::game::check_names::LABEL_OVERRIDES.iter().collect::<BTreeMap<_, _>>()},
        "careful": crate::randomizer::full_randomizer::CAREFUL.keys().filter(|g| names.contains_key(*g)).collect::<Vec<_>>(),
        "locations": locations, "items": items.into_iter().collect::<Vec<_>>(),
        "groups": groups_v, "enemies": enemies, "extra": extra_v}))
}

pub fn write_apworld(catalog: &Value, output: &Path) -> Result<PathBuf> {
    if let Some(parent) = output.parent() { std::fs::create_dir_all(parent)?; }
    let temporary = PathBuf::from(format!("{}.tmp", output.display()));
    {
        let file = std::fs::File::create(&temporary).with_context(|| format!("{}", temporary.display()))?;
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut vendor = zip::ZipArchive::new(std::io::Cursor::new(VENDOR))?;
        for index in 0..vendor.len() {
            let entry = vendor.by_index_raw(index)?;
            let first = entry.name() == format!("{PACKAGE}/__init__.py");
            if !first { zip.raw_copy_file(entry)?; continue; }
            drop(entry);
            zip.start_file(format!("{PACKAGE}/__init__.py"), opts)?;
            zip.write_all(WORLD_INIT.as_bytes())?;
            {
                zip.start_file(format!("{PACKAGE}/archipelago.json"), opts)?;
                zip.write_all(crate::pyjson::dumps(&manifest(), crate::pyjson::Opts { indent: Some(1), ..Default::default() }).as_bytes())?;
                zip.start_file(format!("{PACKAGE}/catalog.json"), opts)?;
                zip.write_all(crate::pyjson::dumps(catalog, crate::pyjson::Opts { compact: true, ensure_ascii: false, ..Default::default() }).as_bytes())?;
            }
        }
        zip.finish()?;
    }
    std::fs::rename(&temporary, output)?;
    Ok(output.to_path_buf())
}

/// Scan the game, build the catalog and write the apworld. `player`: the options and forest of
/// the player making it; refused when no Archipelago could use them, else returns a warning when
/// a trial seed cannot be finished.
pub fn build_apworld(game: &crate::game::gamefs::GameFs, output: &Path, player: Option<(&Map<String, Value>, bool)>, report: &dyn Fn(&str)) -> Result<Option<String>> {
    report("Lecture du jeu…");
    let (_, groups, enemies, extra) = game.unlogged(|| crate::game::extra_sources::scan_world(game, report))?;
    let doubt = match player {
        Some((options, forest)) => { report("Essai de tes réglages…"); try_options(options, forest, &groups, &enemies, &extra)? }
        None => None,
    };
    let catalog = build_catalog(&crate::logic::world::WORLD, &groups, &enemies, &extra, crate::randomizer::randomizer_core::BUILD, report)?;
    report(&format!("{} emplacements, {} objets.", catalog["locations"].as_object().unwrap().len(), catalog["items"].as_array().unwrap().len()));
    write_apworld(&catalog, output)?;
    Ok(doubt)
}

/// Err: the host's Archipelago would refuse these options. Some: it accepts them, but a seed
/// made with them alone cannot be finished.
pub fn try_options(options: &Map<String, Value>, open_forest: bool, groups: &Groups, enemies: &[Value], extra: &Entries) -> Result<Option<String>> {
    use crate::randomizer::{full_randomizer::plan_within, new_seed::explain};
    let world = &crate::logic::world::WORLD;
    prepare(world, options, groups, enemies, "archipelago", open_forest, None, Some(extra)).map_err(explain)?;
    Ok(plan_within(20, world, options, groups, enemies, "archipelago", open_forest, Some(extra), &|_| {}).err().map(|e| explain(e).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The world comes from assets/apworld_init.py and the rest from the vendored zip: a fix made in the
    /// `__init__.py` of that zip would be lost without a word.
    #[test]
    fn written_world_holds_the_careful_places() {
        let path = std::env::temp_dir().join(format!("apworld-{}.apworld", uuid::Uuid::new_v4().simple()));
        write_apworld(&json!({"careful": ["a"]}), &path).unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut read = |name: &str| {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut text).unwrap();
            text
        };
        assert!(read("oot_remake/vendor/oot_rando/archipelago/bridge.py").contains("careful"));
        assert!(read("oot_remake/catalog.json").contains("careful"));
        assert!(read("oot_remake/__init__.py").contains("archipelago.json"));
        assert!(read("oot_remake/__init__.py").contains("patch['death_link']"));
        std::fs::remove_file(&path).unwrap();
    }
}
