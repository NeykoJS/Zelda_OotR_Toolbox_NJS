//! What the game's mods folder holds, and what waits aside (Mods page, read only).
use crate::parties::PartyLibrary;
use crate::randomizer::artifact::{is_qol_install, is_randomizer_seed, manifest_of, QOL_FOLDER};
use serde_json::Value;
use std::path::Path;

pub const QOL_LABELS: &[(&str, &str)] = &[("intro_skip", "Intro passable"), ("fast_chests", "Coffres sans cinématique"), ("tracking_markers", "Marqueurs de suivi")];

pub fn qol_options_of(folder: &Path) -> Option<Vec<(String, bool)>> {
    if !is_qol_install(folder) { return None; }
    match manifest_of(folder).get("options") {
        Some(Value::Object(o)) => Some(QOL_LABELS.iter().map(|(n, _)| (n.to_string(), o.get(*n).map(crate::randomizer::save_patch::truthy).unwrap_or(false))).collect()),
        _ => None,
    }
}

pub fn qol_summary(options: &Option<Vec<(String, bool)>>) -> String {
    match options {
        None => "options non notées (installé par une ancienne version)".into(),
        Some(o) => {
            let chosen: Vec<&str> = QOL_LABELS.iter().filter(|(n, _)| o.iter().any(|(k, v)| k == n && *v)).map(|(_, l)| *l).collect();
            if chosen.is_empty() { "aucune option".into() } else { chosen.join(", ") }
        }
    }
}

/// (options, where) of the OoT_QoL of this mods folder: "installed", "set aside" or "".
pub fn installed_qol(mods: &str, library: Option<&PartyLibrary>) -> (Option<Vec<(String, bool)>>, &'static str) {
    if !mods.is_empty() {
        let f = Path::new(mods).join(QOL_FOLDER);
        if is_qol_install(&f) { return (qol_options_of(&f), "installed"); }
        if let Some(lib) = library {
            let parked = lib.parked_qol(Path::new(mods));
            if is_qol_install(&parked) { return (qol_options_of(&parked), "set aside"); }
        }
    }
    (None, "")
}

pub fn qol_install_allowed(mods: &str, library: Option<&PartyLibrary>) -> (bool, String) {
    if let Some(active) = library.and_then(|l| l.get_active()) {
        if active.is_standard() { return (true, String::new()); }
        return (false, "Choisis une partie standard (page Parties) pour modifier ces réglages.".into());
    }
    if !mods.is_empty() && Path::new(mods).is_dir() && crate::fsutil::children(Path::new(mods)).iter().any(|p| is_randomizer_seed(p)) {
        return (false, "Une seed est installée dans le dossier des mods : elle désactiverait le confort de jeu.".into());
    }
    (true, String::new())
}

pub struct ModRow { pub name: String, pub kind: String, pub state: String, pub detail: String }

pub fn mods_overview(mods: &str, library: Option<&PartyLibrary>) -> Vec<ModRow> {
    let mut rows = vec![];
    let active = library.and_then(|l| l.get_active());
    let row = |n: &str, k: &str, s: &str, d: String| ModRow { name: n.into(), kind: k.into(), state: s.into(), detail: d };
    if !mods.is_empty() && Path::new(mods).is_dir() {
        let mut entries = crate::fsutil::children(Path::new(mods));
        entries.sort_by_key(|p| crate::paths::casefold(&crate::fsutil::name_of(p)));
        for p in entries {
            let name = crate::fsutil::name_of(&p);
            if !p.is_dir() || name.starts_with(".party-") { continue; }
            if is_randomizer_seed(&p) {
                let owner = active.as_ref().filter(|a| a.mod_name() == name).map(|a| a.name()).unwrap_or_default();
                rows.push(row(&name, "Randomizer seed", "Active", if owner.is_empty() { "Seed installée hors des parties".into() } else { format!("Seed de la partie « {owner} »") }));
            } else if is_qol_install(&p) {
                rows.push(row(&name, "Quality of life", "Active", qol_summary(&qol_options_of(&p))));
            } else if name == crate::comfort_mod::FOLDER {
                let options = crate::comfort_mod::installed(Path::new(mods)).unwrap_or_default();
                rows.push(row("Turbo A et Passer avec X", "Quality of life", if options.any() { "Active" } else { "Set aside" }, options.summary().into()));
            } else if name == crate::comfort_mod::OCARINA_FOLDER {
                let on = crate::comfort_mod::ocarina_on(Path::new(mods));
                rows.push(row("Ocarina automatique", "Quality of life", if on { "Active" } else { "Set aside" }, if on { "Joue les chants appris" } else { "Éteint" }.into()));
            } else {
                rows.push(row(&name, "Other mod", "Active", "Autre mod, jamais déplacé".into()));
            }
        }
    }
    if let (Some(lib), false) = (library, mods.is_empty()) {
        let parked = lib.parked_qol(Path::new(mods));
        if is_qol_install(&parked) {
            rows.push(row(QOL_FOLDER, "Quality of life", "Set aside", format!("{} · revient avec une partie standard", qol_summary(&qol_options_of(&parked)))));
        }
        for party in lib.list().unwrap_or_default() {
            if party.is_standard() || active.as_ref().map(|a| a.id() == party.id()).unwrap_or(false) { continue; }
            rows.push(row(&party.mod_name(), "Randomizer seed", "Kept with its save", format!("Installée quand « {} » est choisie", party.name())));
        }
    }
    rows
}
