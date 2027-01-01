//! A seed from the "Nouvelle seed" page: its settings (as the Python New seed page made them)
//! and the generation into a new folder (randomizer_core.generate).
use crate::game::gamefs::GameFs;
use crate::randomizer::generate::Report;
use crate::randomizer::randomizer_core::{prudent_pool, Settings};
use anyhow::Result;
use std::path::Path;

/// Presets offered on the page: (key, name, text).
pub const PRESETS: [(&str, &str, &str); 3] = [
    ("prudent", "Prudent", "Les coffres sont mélangés, les clés et les ennemis restent comme d'habitude."),
    ("ap_defaults", "Classique", "Les règles standard d'Archipelago. L'équilibre conseillé."),
    ("everything", "Tout mélangé", "Boutiques, chants, pots, caisses, herbes, rochers et âmes des ennemis en plus."),
];

/// A random seed text (Python `secrets.token_hex(8)`).
pub fn random_seed() -> String {
    let u = uuid::Uuid::new_v4();
    u.simple().to_string()[..16].to_string()
}

/// Settings of the page: preset options, all game-time savers on but the Skulltulas one.
pub fn page_settings(preset: &str, seed: &str) -> Result<Settings> { page_settings_with(preset, seed, &serde_json::Map::new()) }

/// Page settings with some options of the preset replaced (dev checks, Archipelago options).
pub fn page_settings_with(preset: &str, seed: &str, overrides: &serde_json::Map<String, serde_json::Value>) -> Result<Settings> {
    let mut base = crate::logic::rando_options::preset(preset);
    for (k, v) in overrides { base.insert(k.clone(), v.clone()); }
    let mut full = crate::logic::rando_options::validate(&base, false)?;
    full.insert("fast_chests".into(), serde_json::Value::Bool(true));
    let mut s = Settings::new(seed);
    s.randomize_chests = false;
    s.pool = prudent_pool();
    s.open_forest = true;
    s.skip_locked_cutscenes = true;
    s.skip_auto_dialogues = true;
    s.skip_chest_cutscenes = true;
    s.skulltulas_always_present = false;
    s.full = Some(crate::logic::rando_options::validate(&full, false)?);
    s.validate()?;
    Ok(s)
}

/// Page-level choices outside the option table (time savers and comfort of the seed).
#[derive(Clone, Copy)]
pub struct Extras { pub open_forest: bool, pub skulltulas_day: bool, pub fast_chests: bool, pub skip_locked: bool, pub skip_dialogues: bool,
    pub epona: bool, pub scarecrow: bool, pub auto_skip: bool, pub gossip: u32, pub gossip_minutes: u32 }
impl Default for Extras { fn default() -> Self { Extras { open_forest: true, skulltulas_day: false, fast_chests: true, skip_locked: true, skip_dialogues: true,
    epona: false, scarecrow: false, auto_skip: false, gossip: 0, gossip_minutes: 30 } } }

impl Extras {
    /// The comfort that changes neither the logic nor the placement.
    pub fn comfort(&self, s: &mut Settings) {
        s.free_epona = self.epona;
        s.free_scarecrow = self.scarecrow;
        s.auto_skip_cutscenes = self.auto_skip;
        s.gossip_hints = self.gossip.min(3);
        s.gossip_minutes = self.gossip_minutes.clamp(20, 60);
    }
    pub fn comfort_json(&self) -> serde_json::Value {
        serde_json::json!({"epona": self.epona, "scarecrow": self.scarecrow, "auto": self.auto_skip, "gossip": self.gossip, "minutes": self.gossip_minutes})
    }
    pub fn read_comfort(&mut self, c: &serde_json::Value) {
        let on = |k: &str| c[k].as_bool().unwrap_or(false);
        (self.epona, self.scarecrow, self.auto_skip) = (on("epona"), on("scarecrow"), on("auto"));
        self.gossip = c["gossip"].as_u64().unwrap_or(0).min(3) as u32;
        self.gossip_minutes = c["minutes"].as_u64().unwrap_or(30).clamp(20, 60) as u32;
    }
}

/// Settings from the option editor: every option value, plus the page-level choices.
pub fn custom_settings(values: &serde_json::Map<String, serde_json::Value>, seed: &str, x: Extras) -> Result<Settings> {
    let mut full = crate::logic::rando_options::validate(values, false)?;
    full.insert("fast_chests".into(), serde_json::Value::Bool(x.fast_chests));
    let mut s = Settings::new(seed);
    s.randomize_chests = false;
    s.pool = prudent_pool();
    s.open_forest = x.open_forest;
    s.skip_locked_cutscenes = x.skip_locked;
    s.skip_auto_dialogues = x.skip_dialogues;
    s.skip_chest_cutscenes = x.fast_chests;
    s.skulltulas_always_present = x.skulltulas_day;
    x.comfort(&mut s);
    s.full = Some(crate::logic::rando_options::validate(&full, false)?);
    s.validate()?;
    Ok(s)
}

/// The generator's refusals in the user's words.
pub fn explain(e: anyhow::Error) -> anyhow::Error {
    let t = format!("{e:#}");
    if t.contains("No beatable seed in") {
        anyhow::anyhow!(trf!("Aucune seed terminable avec ces réglages : il y a trop peu de lieux où cacher les objets importants. Mélange plus de lieux (page Nouvelle seed, Objets) ou change la seed.", "No seed can be finished with these settings: there are too few places to hide the important items. Shuffle more places (New seed page, Items) or change the seed."))
    } else if t.contains("progression items for") {
        anyhow::anyhow!(trf!("Trop d'objets importants pour le nombre de lieux mélangés. Choisis « Accès par zone » ou mélange plus de lieux (page Nouvelle seed, Objets).", "Too many important items for the number of shuffled places. Choose “Access by zone” or shuffle more places (New seed page, Items)."))
    } else if t.contains("do not match this game and options") || t.contains("cannot be placed at") {
        anyhow::anyhow!(trf!("Ce patch ne correspond pas à ton jeu : l'hôte doit utiliser l'apworld créé avec la même version de la Toolbox. ({t})", "This patch does not match your game: the host must use the apworld made with the same version of the Toolbox. ({t})"))
    } else { e }
}

/// Generate a complete seed folder at `output` (which must not exist).
pub fn generate(game: &GameFs, settings: &Settings, output: &Path, report: Report) -> Result<serde_json::Value> {
    settings.validate_supported()?;
    if output.exists() { anyhow::bail!("The output folder already exists. Choose a new folder."); }
    report("Vérification du jeu et des réglages…");
    let g = crate::randomizer::pipeline::compose(game, settings, report).map_err(explain)?;
    let seed = crate::randomizer::finish::finish(&g, settings, report)?;
    crate::randomizer::finish::publish(output, &seed)?;
    report("Seed créée.");
    Ok(seed.manifest)
}
