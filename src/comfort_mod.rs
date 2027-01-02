//! Turbo A and « Passer avec X » (assets/comfort_mod), « Ocarina automatique » (assets/ocarina_mod): two small Longshot
//! mods of ours, the same for every party. Their switches live in the Toolbox; the first one's `src/options.ts` is
//! written from them. Two mods, so that the ocarina's own permissions do not ask again for the first. And « DeathLink »
//! (assets/deathlink_mod), on with the Archipelago games made with that option.
use anyhow::{bail, Result};
use serde_json::Value;
use std::path::Path;

pub const FOLDER: &str = "Toolbox_Confort";
const ID: &str = "local/toolbox_comfort";
const FILES: [(&str, &str); 3] = [
    ("mod.toml", include_str!("../assets/comfort_mod/mod.toml")),
    ("src/main.ts", include_str!("../assets/comfort_mod/src/main.ts")),
    ("src/timing.ts", include_str!("../assets/comfort_mod/src/timing.ts")),
];
pub const OCARINA_FOLDER: &str = "Toolbox_Ocarina";
const OCARINA_ID: &str = "local/toolbox_ocarina";
const OCARINA_FILES: [(&str, &str); 4] = [
    ("mod.toml", include_str!("../assets/ocarina_mod/mod.toml")),
    ("src/main.tsx", include_str!("../assets/ocarina_mod/src/main.tsx")),
    ("src/player.ts", include_str!("../assets/ocarina_mod/src/player.ts")),
    ("src/songs.ts", include_str!("../assets/ocarina_mod/src/songs.ts")),
];
pub const DEATHLINK_FOLDER: &str = "Toolbox_DeathLink";
const DEATHLINK_ID: &str = "local/toolbox_deathlink";
const DEATHLINK_FILES: [(&str, &str); 3] = [
    ("mod.toml", include_str!("../assets/deathlink_mod/mod.toml")),
    ("src/main.ts", include_str!("../assets/deathlink_mod/src/main.ts")),
    ("src/request.ts", include_str!("../assets/deathlink_mod/src/request.ts")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options { pub turbo_a: bool, pub skip_x: bool, pub ocarina: bool, pub death_link: bool }

impl Options {
    /// Whether the mod of Turbo A and « Passer avec X » is on.
    pub fn any(self) -> bool { self.turbo_a || self.skip_x }
    pub fn summary(self) -> &'static str {
        match (self.turbo_a, self.skip_x) { (true, true) => tr!("Turbo A, Passer avec X", "Turbo A, Skip with X"), (true, false) => "Turbo A", (false, true) => tr!("Passer avec X", "Skip with X"), _ => tr!("Éteint", "Off") }
    }
}

/// The switches of the mod as it is in this mods folder.
pub fn installed(mods: &Path) -> Option<Options> {
    let text = std::fs::read_to_string(mods.join(FOLDER).join("src/options.ts")).ok()?;
    Some(Options { turbo_a: text.contains("TURBO_A = true"), skip_x: text.contains("SKIP_WITH_X = true"), ..Default::default() })
}

fn write_if_changed(path: &Path, text: &str) -> Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|now| now == text) { return Ok(()); }
    if let Some(dir) = path.parent() { std::fs::create_dir_all(dir)?; }
    std::fs::write(path, text)?;
    Ok(())
}

/// The texts of the mods that the player reads, in English (French in the files).
const IN_ENGLISH: [(&str, &str); 25] = [
    ("Toolbox : Turbo A et Passer avec X", "Toolbox: Turbo A and Skip with X"),
    ("A appuyé : les dialogues défilent. X : la cinématique est passée. Installé et réglé par la Toolbox, page Mods, Confort de jeu.", "Hold A: dialogue scrolls. X: the cutscene is skipped. Installed and set by the Toolbox, Mods page, Quality of life."),
    ("Toolbox : DeathLink", "Toolbox: DeathLink"),
    ("Archipelago : quand un autre joueur meurt, Link meurt aussi. N'agit que si la Toolbox est connectée, dans une partie créée avec DeathLink. Installé par la Toolbox.", "Archipelago: when another player dies, Link dies too. Only acts while the Toolbox is connected, in a game created with DeathLink. Installed by the Toolbox."),
    ("Toolbox : Ocarina automatique", "Toolbox: Automatic ocarina"),
    ("Ocarina en main, garde ZL (la liste des chants) : gauche et droite de la croix choisissent un chant appris, bas le joue. Installé et réglé par la Toolbox, page Mods, Confort de jeu.", "Ocarina in hand, hold ZL (the list of songs): left and right on the D-pad choose a learned song, down plays it. Installed and set by the Toolbox, Mods page, Quality of life."),
    ("Le jeu n'a pas reconnu le chant. Dans Longshot (touche Inser, Commandes), mets « Commandes de l'ocarina » sur « Switch 2 »,", "The game did not recognise the song. In Longshot (Insert key, Controls), set “Ocarina controls” to “Switch 2”,"),
    ("et laisse vides les lignes « Note d'ocarina » de la page Assignations.", "and leave the “Ocarina note” lines of the Bindings page empty."),
    ("Aucun chant appris à jouer.", "No learned song to play."),
    ("Lecture automatique…", "Playing…"),
    ("Croix directionnelle`", "D-pad`"),
    (">jouer<", ">play<"),
    ("\"Ocarina automatique\"", "\"Automatic ocarina\""),
    ("Berceuse de Zelda", "Zelda's Lullaby"), ("Chant d'Epona", "Epona's Song"), ("Chant de Saria", "Saria's Song"), ("Chant du soleil", "Sun's Song"),
    ("Chant du temps", "Song of Time"), ("Chant des tempêtes", "Song of Storms"), ("Menuet des bois", "Minuet of Forest"), ("Boléro du feu", "Bolero of Fire"),
    ("Sérénade de l'eau", "Serenade of Water"), ("Requiem des esprits", "Requiem of Spirit"), ("Nocturne de l'ombre", "Nocturne of Shadow"),
    ("Prélude de la lumière", "Prelude of Light"),
];
fn in_language(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    if !crate::i18n::en() { return text; }
    IN_ENGLISH.iter().fold(text, |t, (fr, en)| t.replace(fr, en))
}

/// Puts the mods and their switches in the profile's mods folder.
pub fn apply(mods: &Path, options: Options) -> Result<()> {
    let switches = format!("// Written by the Toolbox (page Mods, « Confort de jeu »).\nexport const TURBO_A = {};\nexport const SKIP_WITH_X = {};\n", options.turbo_a, options.skip_x);
    let files: Vec<(&str, &str)> = FILES.into_iter().chain([("src/options.ts", switches.as_str())]).collect();
    install(mods, FOLDER, ID, &files, options.any())?;
    install(mods, OCARINA_FOLDER, OCARINA_ID, &OCARINA_FILES, options.ocarina)?;
    install(mods, DEATHLINK_FOLDER, DEATHLINK_ID, &DEATHLINK_FILES, options.death_link)
}

fn is_on(mods: &Path, folder: &str) -> bool {
    crate::longshot4::profile_dir_for_mods(mods).is_some_and(|p| crate::longshot4::profile_mods(&p).iter().any(|(name, on)| name == folder && *on))
}
/// Whether the ocarina's mod is on in the profile of this mods folder.
pub fn ocarina_on(mods: &Path) -> bool { is_on(mods, OCARINA_FOLDER) }
/// The same for the DeathLink's.
pub fn death_link_on(mods: &Path) -> bool { is_on(mods, DEATHLINK_FOLDER) }

/// One mod of ours. Off: it stays there, switched off, so that Longshot keeps the permission the player gave it.
fn install(mods: &Path, name: &str, id: &str, files: &[(&str, &str)], enabled: bool) -> Result<()> {
    crate::paths::in_trial(mods)?;
    let folder = mods.join(name);
    if !enabled && !folder.is_dir() { return Ok(()); }
    let Some(profile) = crate::longshot4::profile_dir_for_mods(mods) else { bail!(trf!("Le confort de jeu demande Longshot 4 (page Configuration).", "The quality of life options need Longshot 4 (Setup page).")) };
    for (file, text) in files { write_if_changed(&folder.join(file), &in_language(text))?; }
    let path = format!("mods/{name}");
    let is_ours = |r: &Value| r.get("path").and_then(|v| v.as_str()).is_some_and(|p| p.replace('\\', "/") == path);
    let on = Value::Bool(enabled);
    let doc = crate::longshot4::read_profile(&profile)?;
    if doc.get("mods").and_then(|v| v.as_array()).is_some_and(|a| a.iter().any(|r| is_ours(r) && r.get("on") == Some(&on) && r.get("copied").is_none())) { return Ok(()); }
    crate::longshot4::update_profile(&profile, |doc| {
        let Value::Array(rows) = doc.entry("mods").or_insert_with(|| Value::Array(vec![])) else { bail!(trf!("Liste des mods du profil Longshot invalide.", "The mod list of the Longshot profile is invalid.")) };
        // First in the list: a seed asks to stay last.
        if !rows.iter().any(is_ours) { rows.insert(0, serde_json::json!({ "path": path })); }
        for row in rows.iter_mut().filter(|r| is_ours(r)) {
            let Value::Object(row) = row else { continue };
            row.insert("id".into(), Value::from(id));
            row.insert("on".into(), on.clone());
            row.remove("copied");
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn english_mods() {
        let all: String = FILES.iter().chain(&OCARINA_FILES).chain(&DEATHLINK_FILES).map(|(_, t)| *t).collect();
        for (fr, _) in IN_ENGLISH { assert!(all.contains(fr), "{fr}"); }
        assert!(in_language(&all).contains("Berceuse de Zelda"));
        crate::i18n::set_english(true);
        let text = in_language(&all);
        // Nothing French left outside the comments, and the same file otherwise.
        for l in text.lines().filter(|l| !["//", "/*", "*"].iter().any(|k| l.trim_start().starts_with(k))) { assert!(!l.contains(['é', 'è', 'à', 'ê', '«']), "{l}"); }
        assert_eq!(text.lines().count(), all.lines().count());
    }
    #[test]
    fn installed_beside_a_seed_and_kept_when_off() {
        let t = tempdir::TempDir::new("comfort").unwrap();
        let profile = t.path().join("profiles").join("default");
        let mods = profile.join("mods");
        std::fs::create_dir_all(mods.join("OoT_Randomizer_abc")).unwrap();
        std::fs::write(profile.join("profile.json"), r#"{"v":1,"name":"Default","mods":[{"id":"x/y","path":"mods/Other","on":true}]}"#).unwrap();
        // Never switched on: nothing is written.
        apply(&mods, Options::default()).unwrap();
        assert!(!mods.join(FOLDER).exists());
        apply(&mods, Options { turbo_a: true, ..Default::default() }).unwrap();
        assert!(std::fs::read_to_string(mods.join(FOLDER).join("src/options.ts")).unwrap().contains("TURBO_A = true;\nexport const SKIP_WITH_X = false"));
        // The game writes the player's yes in the row; a seed registered after leaves the mod on.
        crate::longshot4::update_profile(&profile, |d| { d["mods"][0]["granted"] = serde_json::json!(["input.write"]); Ok(()) }).unwrap();
        crate::longshot4::sync_profile(&mods, None).unwrap();
        assert_eq!(crate::longshot4::profile_mods(&profile), vec![(FOLDER.into(), true), ("Other".into(), true), ("OoT_Randomizer_abc".into(), true)]);
        apply(&mods, Options::default()).unwrap();
        apply(&mods, Options { turbo_a: true, skip_x: true, ocarina: false, ..Default::default() }).unwrap();
        let doc = crate::longshot4::read_profile(&profile).unwrap();
        assert_eq!(doc["mods"][0], serde_json::json!({"id": ID, "path": "mods/Toolbox_Confort", "on": true, "granted": ["input.write"]}));
        assert_eq!(doc["mods"].as_array().unwrap().len(), 3);
        // The ocarina is a mod of its own: the first one keeps its yes, and both stay with the seed.
        apply(&mods, Options { turbo_a: true, skip_x: true, ocarina: true, ..Default::default() }).unwrap();
        crate::longshot4::sync_profile(&mods, None).unwrap();
        assert!(ocarina_on(&mods) && mods.join(OCARINA_FOLDER).join("src/main.tsx").is_file());
        let doc = crate::longshot4::read_profile(&profile).unwrap();
        let row = |name: &str| doc["mods"].as_array().unwrap().iter().find(|r| r["path"] == format!("mods/{name}")).unwrap().clone();
        assert_eq!(row(FOLDER)["granted"], serde_json::json!(["input.write"]));
        assert_eq!(row("OoT_Randomizer_abc")["on"], true);
        apply(&mods, Options { turbo_a: true, skip_x: true, ocarina: false, ..Default::default() }).unwrap();
        assert!(!ocarina_on(&mods) && mods.join(OCARINA_FOLDER).is_dir());
        // The DeathLink's, on for one party then off.
        assert!(!mods.join(DEATHLINK_FOLDER).exists());
        apply(&mods, Options { death_link: true, ..Default::default() }).unwrap();
        assert!(death_link_on(&mods) && mods.join(DEATHLINK_FOLDER).join("src/request.ts").is_file());
        apply(&mods, Options::default()).unwrap();
        assert!(!death_link_on(&mods));
    }
}
