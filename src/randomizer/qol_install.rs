//! Quality-of-life install without randomization (randomizer/qol_install.py): intro skip,
//! fast chests and the markers of the vanilla 100 % tracker, written as `OoT_QoL` into the
//! emulator's mods folder from the player's own game file. Patches from OotrR by Mozencaz,
//! reused with his permission.
use crate::formats::nup::Nup;
use crate::game::gamefs::GameFs;
use crate::patching::event_patch::add_collection_markers;
use crate::patching::item_build::{add_saved_flags, Files, NewFiles, GAMEDATA};
use crate::patching::qol_patches::{patch_intro, quick_chest, quick_small_chest, CHEST_FLOW, INTRO, INTRO_PARENT, SMALL_CHEST_FLOW};
use crate::randomizer::artifact::{is_qol_install, is_randomizer_seed, QOL_FOLDER, QOL_KIND};
use crate::randomizer::finish::{compress_all, text_bytes};
use crate::randomizer::generate::sha256;
use crate::randomizer::mods_folder::{conflicting_mods, validate_mod_directory};
use crate::randomizer::pipeline::{complete_event_info, Gen};
use crate::randomizer::randomizer_core::{BUILD, GENERATOR_VERSION, TITLE, UPDATE_VERSION};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const CREDIT: &str = "Patches from OotrR by Mozencaz, reused with his permission.";
const SEED_ID: &str = "vanilla-100";
const MARKER_PREFIX: &str = "VanillaCheck.";

/// randomize_kokiri.check_supported_game: the base game and update v131072, by build id.
pub fn check_supported_game(nup: &Nup) -> Result<()> {
    let base = u64::from_str_radix(TITLE, 16)?;
    let update = base + 0x800;
    let found: BTreeMap<u64, u32> = nup.packages.iter().map(|p| (p.0, p.4)).collect();
    if !found.contains_key(&base) {
        let ids: Vec<String> = found.keys().map(|t| format!("{t:016X}")).collect();
        bail!(trf!("Ce fichier n'est pas Ocarina of Time ({TITLE}). Jeux trouvés : {}.", "This file is not Ocarina of Time ({TITLE}). Games found: {}.", if ids.is_empty() { tr!("aucun", "none").into() } else { ids.join(", ") }));
    }
    let merged = !found.contains_key(&update) && found.len() == 1 && found[&base] == UPDATE_VERSION;
    if !found.contains_key(&update) && !merged {
        bail!(trf!("La mise à jour du jeu manque dans le .nup. Refais le dump du jeu avec sa mise à jour v{UPDATE_VERSION}.", "The game update is missing from the .nup. Dump the game again with its v{UPDATE_VERSION} update."));
    }
    let version = if merged { found[&base] } else { found[&update] };
    if version != UPDATE_VERSION { bail!(trf!("Mise à jour v{version} du jeu non prise en charge : il faut la v{UPDATE_VERSION}.", "Game update v{version} is not supported: v{UPDATE_VERSION} is needed.")); }
    let main = nup.read(if merged { "0/exefs/main" } else { "1/exefs/main" }).map_err(|_| anyhow!(trf!("Le .nup n'a pas de exefs/main dans la mise à jour.", "The .nup has no exefs/main in the update.")))?;
    if main.len() < 0x60 || &main[..4] != b"NSO0" || hex::encode(&main[0x40..0x60]) != BUILD {
        bail!(trf!("Version du jeu non prise en charge (build différent). Refais le dump du jeu original et de sa mise à jour, sans mods.", "Game version not supported (different build). Dump the original game and its update again, without mods."));
    }
    Ok(())
}

/// vanilla_checks.marker_plan: ({flow: {event: flag}}, {gid: flag}).
fn marker_plan(matches: &indexmap::IndexMap<String, Value>) -> (BTreeMap<String, BTreeMap<String, String>>, BTreeMap<String, String>) {
    let mut flags: BTreeMap<String, String> = BTreeMap::new();
    let mut owners: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut sorted: Vec<(&String, &Value)> = matches.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    for (gid, entry) in sorted {
        let variants: Vec<&Value> = entry.get("variants").and_then(|v| v.as_array()).map(|a| a.iter().filter(|v| v.get("event").map(crate::pyv::truthy).unwrap_or(false)).collect()).unwrap_or_default();
        if variants.is_empty() || entry.get("native_flag").map(crate::pyv::truthy).unwrap_or(false) || entry.get("source").and_then(|v| v.as_str()) == Some("song") { continue; }
        for v in variants {
            let key = (crate::pyv::gs(v, "resource").to_string(), crate::pyv::gs(v, "event").to_string());
            owners.entry(key).or_default().insert(gid.clone());
        }
        flags.insert(gid.clone(), format!("{MARKER_PREFIX}{gid}"));
    }
    let shared: BTreeSet<String> = owners.values().filter(|o| o.len() > 1).flat_map(|o| o.iter().cloned()).collect();
    let mut plan: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for ((resource, event), owner) in &owners {
        let gid = owner.iter().next().unwrap();
        if !shared.contains(gid) { plan.entry(resource.clone()).or_default().insert(event.clone(), flags[gid].clone()); }
    }
    flags.retain(|gid, _| !shared.contains(gid));
    (plan, flags)
}

/// add_tracking_markers: the markers into `g.extra`; returns {gid: flag}.
fn add_tracking_markers(g: &mut Gen, report: &dyn Fn(&str)) -> Result<BTreeMap<String, String>> {
    let game = g.game;
    let (_, groups, enemies, extra) = game.unlogged(|| crate::game::extra_sources::scan_world(game, report))?;
    let mut options = crate::logic::rando_options::defaults();
    for (k, v) in [("tokensanity", json!("all")), ("shuffle_freestanding_items", json!("all")), ("shuffle_npc_gifts", json!(true)),
        ("shuffle_boss_rewards", json!(true)), ("shuffle_great_fairies", json!(true)), ("shuffle_quest_rewards", json!(true)),
        ("shuffle_scrubs", json!("low")), ("shuffle_song_items", json!("everywhere")), ("shuffle_master_sword", json!(true)),
        ("shuffle_gerudo_card", json!(true))] { options.insert(k.into(), v); }
    let context = game.unlogged(|| crate::randomizer::full_randomizer::prepare(&crate::logic::world::WORLD, &options, &groups, &enemies, SEED_ID, false, None, Some(&extra)))?;
    let (plan, flags) = marker_plan(&context.matches);
    for (resource, events) in &plan {
        g.fix(resource, |raw| Ok(add_collection_markers(raw, events)?.0))?;
    }
    let saved: BTreeMap<String, bool> = flags.values().map(|f| (f.clone(), false)).collect();
    g.fix(GAMEDATA, |raw| add_saved_flags(raw, &saved))?;
    Ok(flags)
}

/// generate_qol_files: (romfs files, manifest).
pub fn generate_qol_files(nup_path: &Path, intro_skip: bool, fast_chests: bool, tracking_markers: bool, report: &dyn Fn(&str)) -> Result<(BTreeMap<String, Vec<u8>>, Value)> {
    if !(intro_skip || fast_chests || tracking_markers) { bail!(trf!("Choisis au moins une option : l'intro passable, les coffres rapides ou les marqueurs de suivi.", "Choose at least one option: skippable intro, fast chests or tracking markers.")); }
    report("Vérification du jeu…");
    let game = GameFs::open(nup_path)?;
    check_supported_game(&game.nup)?;
    game.start_log();
    let mut g = Gen { game: &game, extra: Files::new(), maps: BTreeMap::new(), plain: Files::new(), files: Files::new(),
        new_files: NewFiles::new(), sources: BTreeMap::new(), plan: None, missing: vec![], start_values: BTreeMap::new(), chest_records: vec![],
        skips: Value::Object(Map::new()), seed_markers: vec![], goal: None, extra_sources: vec![] };
    let mut skips = Map::new();
    if intro_skip {
        report("Introduction passable…");
        let intro = patch_intro(&game.read(INTRO)?, &game.read(INTRO_PARENT)?)?;
        g.files.insert(INTRO.into(), intro);
        skips.insert("intro".into(), json!(["Dm_Kokiri_0000"]));
    }
    if fast_chests {
        report("Coffres sans cinématique…");
        let (big, s1) = quick_chest(&game.read_plain(CHEST_FLOW)?)?;
        g.extra.insert(CHEST_FLOW.into(), big);
        skips.insert("quick_chest".into(), s1);
        let (small, s2) = quick_small_chest(&game.read_plain(SMALL_CHEST_FLOW)?)?;
        g.extra.insert(SMALL_CHEST_FLOW.into(), small);
        skips.insert("quick_small_chest".into(), s2);
    }
    let mut markers = BTreeMap::new();
    if tracking_markers {
        report("Marqueurs de suivi sur les cadeaux du jeu…");
        markers = add_tracking_markers(&mut g, report)?;
    }
    if fast_chests || !markers.is_empty() {
        for (k, v) in complete_event_info(&mut g)? { skips.insert(k, v); }
    }
    report("Compression des fichiers…");
    let (files, allocations) = compress_all(&g, false, report)?;
    let mut sources = Map::new();
    for p in game.take_log() { sources.insert(p.clone(), Value::from(sha256(&game.read(&p)?))); }
    let manifest = json!({"schema_version": 1, "kind": QOL_KIND, "generator_version": GENERATOR_VERSION,
        "title_id": TITLE, "build_id": BUILD,
        "options": {"intro_skip": intro_skip, "fast_chests": fast_chests, "tracking_markers": tracking_markers},
        "tracking_markers": markers,
        "files": files.iter().map(|(p, v)| (p.clone(), json!({"size": v.len(), "sha256": sha256(v)}))).collect::<Map<String, Value>>(),
        "source_files": sources, "resource_allocations": allocations, "skips": skips, "credit": CREDIT});
    Ok((files, manifest))
}

/// install_warnings: a seed enabled beside OoT_QoL, or another mod changing the same resources.
pub fn install_warnings(title_dir: &Path, manifest: &Value) -> Vec<String> {
    if !title_dir.is_dir() { return vec![]; }
    let mut warnings = vec![];
    let mut seeds: Vec<String> = std::fs::read_dir(title_dir).map(|r| r.flatten().map(|e| e.path()).filter(|p| is_randomizer_seed(p)).map(|p| crate::fsutil::name_of(&p)).collect()).unwrap_or_default();
    seeds.sort();
    if !seeds.is_empty() {
        warnings.push(trf!("Une seed du randomizer est installée ({}). Elle contient déjà son propre confort de jeu, et l'émulateur désactive {QOL_FOLDER} tant qu'une seed est active.", "A randomizer seed is installed ({}). It already has its own quality of life options, and the emulator turns {QOL_FOLDER} off while a seed is active.", seeds.join(", ")));
    }
    let shared = conflicting_mods(title_dir, manifest, QOL_FOLDER);
    if !shared.is_empty() {
        warnings.push(trf!("D'autres mods changent les mêmes fichiers : {}. Un seul peut s'appliquer : désactive les autres.", "Other mods change the same files: {}. Only one can apply: turn the others off.", shared.join(", ")));
    }
    warnings
}

/// publish_mod: romfs files then manifest.json, in a staging folder renamed at the end.
fn publish_mod(output: &Path, files: &BTreeMap<String, Vec<u8>>, manifest: &Value) -> Result<()> {
    let parent = output.parent().ok_or_else(|| anyhow!("output parent"))?;
    std::fs::create_dir_all(parent)?;
    let staging_root = parent.join(format!(".oot-stage-{}", uuid::Uuid::new_v4().simple()));
    let staging = staging_root.join("ready");
    let result = (|| -> Result<()> {
        std::fs::create_dir_all(&staging)?;
        for (path, data) in files {
            if path.split('/').any(|c| c.is_empty() || c == "." || c == "..") { bail!("Generated game resource: invalid path {path}"); }
            let dest = staging.join("romfs").join(path);
            std::fs::create_dir_all(dest.parent().unwrap())?;
            std::fs::write(&dest, data)?;
        }
        std::fs::write(staging.join("manifest.json"), text_bytes(&crate::pyjson::pretty(manifest)))?;
        std::fs::rename(&staging, output)?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&staging_root);
    result
}

/// install_qol: write OoT_QoL into `title_dir`, replacing an earlier install of it (never a
/// folder of that name this application did not write). Returns the folder and the warnings.
pub fn install_qol(nup_path: &Path, title_dir: &Path, intro_skip: bool, fast_chests: bool, tracking_markers: bool, report: &dyn Fn(&str)) -> Result<(PathBuf, Vec<String>)> {
    let title_dir = validate_mod_directory(title_dir)?;
    let destination = title_dir.join(QOL_FOLDER);
    if destination.exists() && !is_qol_install(&destination) {
        bail!(trf!("Un dossier {QOL_FOLDER} existe déjà dans les mods et n'a pas été installé par la Toolbox. Déplace-le ailleurs, puis réessaie.", "A {QOL_FOLDER} folder already exists in the mods and was not installed by the Toolbox. Move it elsewhere, then try again."));
    }
    let (files, manifest) = generate_qol_files(nup_path, intro_skip, fast_chests, tracking_markers, report)?;
    let warnings = install_warnings(&title_dir, &manifest);
    for w in &warnings { report(&format!("Attention : {w}")); }
    report("Écriture du mod…");
    if destination.exists() { std::fs::remove_dir_all(&destination)?; }
    publish_mod(&destination, &files, &manifest)?;
    report(&format!("Installé : {}", destination.display()));
    Ok((destination, warnings))
}
