//! Seed / tracker / Archipelago hooks used by the Saves page. The randomizer and the tracker
//! arrive in the next stages of the Rust version; until then these say so instead of acting.
use super::app::{App, Page, Progress};
use crate::parties::Party;
use std::path::{Path, PathBuf};

pub fn new_party(app: &mut App) { super::newseed::reset_form(app); app.ext.seed_preset = 0; app.ext.seed_mode = 0; app.ext.seed_cat = 0; app.show_page(Page::NewSeed); }
pub fn new_archipelago(app: &mut App) { super::newseed::open_archipelago(app); }

/// This player's .aprmk taken out of the zip Archipelago generated (rooms made with an apworld older
/// than the Toolbox 1.2.0 offer no download: the patch is only in that zip).
fn patch_from_zip(archive: &Path, player: Option<&str>) -> anyhow::Result<PathBuf> {
    use crate::archipelago::bridge::PATCH_SUFFIX;
    let mut bundle = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
    let members: Vec<String> = bundle.file_names().filter(|m| m.ends_with(PATCH_SUFFIX)).map(String::from).collect();
    if members.is_empty() { anyhow::bail!("Aucun patch OoT Remake ({PATCH_SUFFIX}) dans {}.", crate::fsutil::name_of(archive)); }
    let mut mine: Vec<&String> = members.iter().filter(|m| player.map(|p| m.ends_with(&format!("_{p}{PATCH_SUFFIX}"))).unwrap_or(false)).collect();
    if mine.is_empty() && members.len() == 1 { mine = members.iter().collect(); }
    let Some(chosen) = mine.first() else {
        let names: Vec<String> = members.iter().map(|m| Path::new(m).file_stem().map(|s| s.to_string_lossy().rsplit('_').next().unwrap_or("").to_string()).unwrap_or_default()).collect();
        anyhow::bail!("Ce zip contient les patchs de plusieurs joueurs ({}). Ajoute-le depuis ta partie en attente dans Parties, ou sors ton .aprmk du zip.", names.join(", "));
    };
    let target = crate::paths::data_dir().join("archipelago-patches").join(Path::new(chosen.as_str()).file_name().unwrap());
    std::fs::create_dir_all(target.parent().unwrap())?;
    let mut data = vec![];
    std::io::Read::read_to_end(&mut bundle.by_name(chosen)?, &mut data)?;
    std::fs::write(&target, data)?;
    Ok(target)
}

/// Install the world of a host's patch; it takes the place of the Archipelago game waiting in
/// Saves for it (`pending`, else the one of the same player).
pub fn generate_from_patch(app: &mut App, pending: Option<String>) {
    if app.busy() { return app.notify("Une opération est déjà en cours."); }
    let Some(file) = rfd::FileDialog::new().set_title("Ton patch Archipelago (.aprmk), ou le zip généré par l'hôte").add_filter("Patch Archipelago ou zip", &["aprmk", "zip"]).pick_file() else { return };
    generate_from_patch_file(app, pending, file);
}

/// Same, with the file already chosen (dropped on the page).
pub fn generate_from_patch_file(app: &mut App, pending: Option<String>, file: std::path::PathBuf) {
    if app.busy() { return app.notify("Une opération est déjà en cours."); }
    let waiting = app.library.as_ref().map(|l| l.pending_archipelago()).unwrap_or_default();
    let chosen = waiting.iter().find(|e| pending.is_some() && e.get("id").and_then(|v| v.as_str()) == pending.as_deref()).cloned();
    let result = (|| -> anyhow::Result<(crate::randomizer::randomizer_core::Settings, Option<serde_json::Map<String, serde_json::Value>>, Option<String>)> {
        let path = if file.extension().map(|e| e.eq_ignore_ascii_case("zip")).unwrap_or(false) {
            patch_from_zip(&file, chosen.as_ref().and_then(|e| e.get("player")).and_then(|v| v.as_str()))?
        } else { file.clone() };
        let (patch, server) = crate::archipelago::bridge::load_patch_server(&path)?;
        let map = patch.as_object().cloned().unwrap_or_default();
        let settings = crate::randomizer::randomizer_core::settings_from_patch(&map, false)?;
        settings.validate_supported()?;
        let slot = patch.get("slot_name").and_then(|v| v.as_str()).unwrap_or("");
        let entry = chosen.clone().or_else(|| waiting.iter().rev().find(|e| e.get("player").and_then(|v| v.as_str()) == Some(slot)).cloned());
        Ok((settings, entry, server))
    })();
    match result {
        Ok((settings, entry, server)) => {
            let name = entry.as_ref().and_then(|e| e.get("name")).and_then(|v| v.as_str()).map(String::from)
                .unwrap_or_else(|| format!("Archipelago {}", settings.archipelago.as_ref().and_then(|a| a.get("slot_name")).and_then(|v| v.as_str()).unwrap_or("")));
            let id = entry.as_ref().and_then(|e| e.get("id")).and_then(|v| v.as_str()).map(String::from);
            // Local choices of the Nouvelle seed page (they change nothing for the other players).
            let mut settings = settings;
            if let Some(c) = id.as_ref().and_then(|i| app.state.get(&format!("ap_comfort_{i}"))) {
                settings.skulltulas_always_present = c["day"].as_bool().unwrap_or(false);
                let skip = c["skip"].as_bool().unwrap_or(true);
                settings.skip_locked_cutscenes = skip;
                settings.skip_auto_dialogues = skip;
                let mut x = crate::randomizer::new_seed::Extras::default();
                x.read_comfort(&c["more"]);
                x.comfort(&mut settings);
            }
            super::newseed::install(app, settings, name, id, server);
        }
        Err(e) => app.error(e),
    }
}

/// The manual marks of the tracker open on this seed (none until the tracker is ported).
pub fn manual_tracker_for(_app: &App, _seed: &Path) -> Option<PathBuf> { None }

pub fn ap_address(app: &App) -> String {
    let a = app.ext.ap_address.trim();
    if a.is_empty() { "archipelago.gg:38281".into() } else { a.to_string() }
}

/// Stop what reads or writes the game while saves are swapped (tracker, AP client, Turbo A).
pub fn pause_services(app: &mut App) { app.ext.party_job_paused = true; }

/// Write OoT_QoL into the mods folder (randomizer/qol_install.py); returns its warnings.
pub fn install_qol(nup: &Path, mods: &Path, intro_skip: bool, fast_chests: bool, markers: bool, pr: &Progress) -> anyhow::Result<Vec<String>> {
    crate::randomizer::qol_install::install_qol(nup, mods, intro_skip, fast_chests, markers, &|m| pr.report(m)).map(|(_, w)| w)
}

/// The seed folder of a party: installed, else its stored snapshot.
pub fn party_seed_dir(app: &App, party: &Party) -> Option<PathBuf> {
    if party.is_standard() { return None; }
    let live = Path::new(&party.mods()).join(party.mod_name());
    if live.is_dir() { return Some(live); }
    if let Some(lib) = &app.library {
        let snap = lib.bundle(party).ok()?.join("seed");
        if snap.is_dir() { return Some(snap); }
    }
    Some(live)
}

pub fn party_opened(app: &mut App, party: &Party) {
    app.ext.ap_address = { let a = party.ap_address(); if a.is_empty() { "archipelago.gg:38281".into() } else { a } };
    app.party_context = Some(party.clone());
    app.ext.ap_slot.clear();
    app.ext.ap_server.clear();
    if party.is_standard() {
        app.ext.artifact = None;
        app.ext.artifact_manifest = None;
        app.ext.seed_name.clear();
    } else if let Some(dir) = party_seed_dir(app, party) {
        let m = crate::randomizer::artifact::manifest_of(&dir);
        let chosen = m.pointer("/settings/seed").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let name = if chosen.is_empty() { m.get("seed_id").and_then(|v| v.as_str()).unwrap_or("").chars().take(12).collect() } else { chosen };
        app.ext.seed_name = name.chars().take(28).collect();
        app.ext.artifact_manifest = Some(m);
        app.ext.artifact = Some(dir);
    }
}
