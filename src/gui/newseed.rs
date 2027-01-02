//! Nouvelle seed (maquette H): Randomizer solo / Archipelago, 4 preset cards, the options by
//! category (only the values the game supports), and a summary with the creation button.
use crate::i18n;
use super::app::{App, Page};
use super::style as st;
use crate::archipelago::bridge;
use crate::logic::rando_options as ro;
use crate::randomizer::mods_folder::{seed_folder_name, validate_mod_directory};
use crate::randomizer::new_seed::{self, Extras};
use egui::{Align, Align2, Color32, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// State key of the player's name in Archipelago games.
const PLAYER_KEY: &str = "ap_player";
const ORANGE: Color32 = Color32::from_rgb(0xF2, 0xA6, 0x5A);

/// Cards in the maquette order: (name, text, tint).
const CARDS: [(&str, &str, Color32); 6] = [
    ("Par défaut", "Réglages standards d'OotrR", Color32::from_rgb(0x2E, 0x4A, 0x34)),
    ("100 %+", "Le 100 %, plus boutiques (4 articles), caisses et ruches", Color32::from_rgb(0x4A, 0x3A, 0x22)),
    ("Tout mélangé", "Toutes les valeurs disponibles", Color32::from_rgb(0x22, 0x3D, 0x4A)),
    ("Archipelago", "Tout le jeu à 100 % : Skulltulas, cœurs, PNJ, clés", Color32::from_rgb(0x3A, 0x2A, 0x4A)),
    ("Archipelago+", "Archipelago, plus boutiques (4 articles), caisses et ruches", Color32::from_rgb(0x4A, 0x26, 0x40)),
    ("100 %", "Tout le jeu : Skulltulas, cœurs, PNJ, clés", Color32::from_rgb(0x1F, 0x48, 0x48)),
];
/// The preset cards of each mode, from the smallest seed to the biggest: (preset, places shuffled;
/// counted with `--dev sim options`).
const DECK: [&[(usize, usize)]; 2] = [&[(0, 168), (5, 369), (1, 429), (2, 1017)], &[(3, 369), (4, 429), (2, 1017)]];

const TABS: [&str; 9] = ["Logique", "Monde", "Objectif", "Objets", "Donjons", "Âmes", "Confort", "Archipelago", "DeathLink"];
/// The tabs from this one on are for Archipelago only.
const AP_TABS: usize = 7;
const DEATH_TAB: usize = 8;

/// Archipelago options common to every game: (YAML key, label, help).
const AP_LISTS: [(&str, &str, &str); 9] = [
    ("local_items", "Objets locaux", "Toujours placés dans ton monde"),
    ("non_local_items", "Objets non locaux", "Toujours placés chez les autres"),
    ("start_hints", "Indices de départ (objets)", ""),
    ("start_location_hints", "Indices de départ (emplacements)", ""),
    ("exclude_locations", "Emplacements exclus", "Jamais d'objet important"),
    ("priority_locations", "Emplacements prioritaires", "Toujours un objet important"),
    ("start_inventory", "Inventaire de départ en plus", "Ajouté sans retirer d'objets de la réserve"),
    ("plando_items", "Placement manuel d'objets (plando)", "Pour les joueurs avancés"),
    ("item_links", "Liens d'objets", "Partager des objets entre joueurs"),
];
/// Lists written as YAML blocks, not as one name per line: (key, help, example).
const AP_BLOCKS: [(&str, &str, &str); 2] = [
    ("plando_items", "Écris les blocs plando comme dans Archipelago. L'hôte doit autoriser le plando (« items ») dans ses réglages.", "- items:\n    Bow: 1\n  locations:\n    - Nom du lieu\n  from_pool: true"),
    ("item_links", "Écris les liens comme dans Archipelago : le même nom de lien chez chaque joueur qui partage.", "- name: Arcs ensemble\n  item_pool:\n    - Bow\n  replacement_item: null"),
];
fn is_block(key: &str) -> bool { AP_BLOCKS.iter().any(|b| b.0 == key) }
/// The YAML blocks of plando / item links as a list, or what is wrong with them.
fn parse_blocks(text: &str) -> Result<Vec<Value>, String> {
    if text.trim().is_empty() { return Ok(vec![]); }
    let v: serde_yaml::Value = serde_yaml::from_str(text).map_err(|e| trf!("Ce YAML n'est pas lisible : {e}", "This YAML cannot be read: {e}"))?;
    match serde_json::to_value(&v) {
        Ok(Value::Array(a)) if a.iter().all(|x| x.is_object()) => Ok(a),
        _ => Err(tr!("Il faut une liste de blocs : chaque bloc commence par « - ».", "A list of blocks is needed: each block starts with “-”.").into()),
    }
}

/// A row that only shows what another option decides: never changed here.
struct Follows { label: &'static str, sub: &'static str, opt: &'static str }
static BIGGORON: Follows = Follows { label: "Épée de Biggoron mélangée", sub: "Suit « Récompenses de quête »", opt: "shuffle_quest_rewards" };

/// French label, help and value labels of an option (maquette wording).
fn fr(name: &str) -> (&'static str, &'static str, &'static [(&'static str, &'static str)]) {
    match name {
        "logic_rules" => ("Règles de logique", "Logique sans glitch du remake", &[("glitchless", "Sans glitch"), ("glitched", "Avec glitchs"), ("no_logic", "Sans logique")]),
        "logic_tricks" => ("Astuces", "Les astuces N64 ne sont pas vérifiées dans le remake", &[("none", "Aucune"), ("custom", "Choisies")]),
        "accessibility" => ("Accessibilité", "Vérifiée par un second solveur après placement", &[("full", "Tout atteignable"), ("minimal", "Seulement la victoire")]),
        "logic_no_night_tokens_without_suns_song" => ("Skulltulas de nuit : Chant du soleil requis", "La logique ne compte pas sur l'attente de la nuit", &[]),
        "open_kakariko" => ("Porte de Cocorico", "", &[("closed", "Fermée (Lettre de Zelda)"), ("zelda", "Ouverte après Zelda"), ("open", "Ouverte")]),
        "open_door_of_time" => ("Porte du Temps ouverte", "", &[]),
        "door_of_time_requirement" => ("Conditions de la Porte du Temps", "", &[("all", "Ocarina + Chant du temps + 3 pierres"), ("vanilla", "Ocarina + Chant du temps + Rubis et Saphir"), ("song", "Ocarina + Chant du temps")]),
        "spiritual_stones" => ("Pierres ancestrales exigées", "", &[("door", "Suivre la Porte du Temps (ancienne seed)"), ("all", "Les 3 pierres"), ("vanilla", "Rubis et Saphir (comme le remake)")]),
        "zora_fountain" => ("Roi Zora", "", &[("closed", "Lettre de Ruto requise"), ("adult", "Déplacé pour l'adulte"), ("open", "Toujours déplacé")]),
        "gerudo_fortress" => ("Forteresse Gerudo", "", &[("normal", "4 charpentiers"), ("fast", "1 charpentier"), ("open", "Ouverte")]),
        "open_gerudo_valley_bridge" => ("Pont de la Vallée Gerudo réparé", "", &[]),
        "starting_age" => ("Âge de départ", "", &[("child", "Enfant"), ("adult", "Adulte"), ("random", "Au hasard")]),
        "bridge" => ("Pont arc-en-ciel", "Un panneau devant le pont dit ce qu'il faut", &[("vanilla", "Médaillons Ombre et Esprit (normal)"), ("open", "Ouvert"), ("stones", "Pierres ancestrales"), ("medallions", "Médaillons"), ("dungeons", "Récompenses de donjon"), ("tokens", "Skulltulas d'or"), ("hearts", "Cœurs")]),
        "trials" => ("Nombre d'épreuves", "Dans l'ordre : Forêt, Feu, Eau, Ombre, Esprit, Lumière. Les autres sont déjà faites (solo uniquement)", &[]),
        "shuffle_ganon_bosskey" => ("Clé du boss de Ganon", "", &[("vanilla", "Normale"), ("remove", "Retirée"), ("dungeon", "Dans son donjon"), ("medallions", "Médaillons"), ("stones", "Pierres ancestrales"), ("dungeons", "Récompenses de donjon"), ("tokens", "Skulltulas d'or")]),
        "triforce_hunt" => ("Chasse à la Triforce", "", &[]),
        "blue_fire_arrows" => ("Les flèches de glace font fondre la glace rouge", "", &[]),
        "shuffle_chests" => ("Contenu de tous les coffres", "Objets majeurs compris", &[]),
        "chest_matching" => ("Emplacements utilisés pour la progression", "Par zone : plus de coffres, avec les conditions les plus prudentes de la zone", &[("strict", "Coffres identifiés (le plus sûr)"), ("scene", "Accès par zone")]),
        "shuffle_kokiri_sword" => ("Épée Kokiri mélangée", "", &[]),
        "shuffle_remake_items" => ("Inclure les objets propres au remake", "Mélangés sans être nécessaires pour progresser", &[]),
        "progressive_order" => ("Objets progressifs dans l'ordre", "Grappin avant Super grappin, etc.", &[]),
        "progressive_strict" => ("Ordre strict", "Le niveau suivant demande le précédent", &[]),
        "shuffle_song_items" => ("Chants", "", &[("song", "Normaux"), ("shuffled", "Entre emplacements de chants"), ("dungeon", "Chants et récompenses de donjon"), ("any", "Partout où une cinématique en donne"), ("everywhere", "Partout, coffres compris")]),
        "shopsanity" => ("Boutiques", "", &[("off", "Normales"), ("1", "1 objet par boutique"), ("2", "2 objets"), ("3", "3 objets"), ("4", "4 objets"), ("5", "5 objets"), ("6", "6 objets"), ("7", "7 objets"), ("8", "8 objets"), ("all", "Boutiques entières"), ("random", "1 à 4 au hasard")]),
        "tokensanity" => ("Skulltulas d'or", "", &[("off", "Normales"), ("dungeons", "Donjons"), ("overworld", "Monde"), ("all", "Toutes")]),
        "shuffle_scrubs" => ("Pestes Mojo", "La peste annonce encore son objet d'origine, mais elle donne celui de la seed.", &[("off", "Normales"), ("low", "Prix bas (10 rubis)"), ("regular", "Prix du remake"), ("random", "Prix aléatoires (10 à 99)")]),
        "shuffle_cows" => ("Vaches", "", &[]),
        "shuffle_ocarinas" => ("Ocarinas", "", &[]),
        "medallion_locked_trials" => ("Épreuves verrouillées par médaillon", "Chaque porte du château de Ganon attend son médaillon", &[]),
        "shuffle_child_trade" => ("Œuf de Malon et Lettre de Zelda", "Malon et Zelda donnent un objet au hasard, les masques ne changent pas", &[("vanilla", "Normaux"), ("shuffle", "Mélangés"), ("skip_child_zelda", "Passés avec Zelda")]),
        "shuffle_master_sword" => ("Épée de Légende", "Sans elle, Link adulte redevient enfant au socle du Temple du Temps : se placer devant, côté entrée", &[]),
        "shuffle_gerudo_card" => ("Carte de membre Gerudo", "", &[]),
        "shuffle_beans" => ("Haricots magiques", "", &[]),
        "shuffle_medigoron_carpet_salesman" => ("Médigoron et le marchand de tapis", "", &[]),
        "shuffle_freestanding_items" => ("Rubis et cœurs posés au sol", "", &[("off", "Normaux"), ("dungeons", "Donjons"), ("overworld", "Monde"), ("all", "Tous")]),
        "shuffle_npc_gifts" => ("Cadeaux de PNJ et mini-jeux", "", &[]),
        "shuffle_boss_rewards" => ("Récompenses de donjon", "Pierres et médaillons, avec les réceptacles des boss", &[("False", "Emplacements normaux"), ("True", "N'importe où")]),
        "fill_hardness" => ("Difficulté de placement", "Objets majeurs plus ou moins profonds", &[("easy", "Facile"), ("medium", "Moyenne"), ("hard", "Difficile")]),
        "rupee_mania" => ("Rupee Mania", "Change les rubis mélangés, sauf en boutique (solo uniquement)", &[("off", "Rubis normaux"), ("better", "Valeur au-dessus"), ("gold", "Rubis dorés partout"), ("ammo", "Munitions au lieu des verts")]),
        "shuffle_boss_hearts" => ("Réceptacles de cœur des boss", "", &[("follow", "Comme les récompenses de donjon"), ("shuffled", "Mélangés"), ("vanilla", "Normaux")]),
        "shuffle_freestanding_hearts" => ("Quarts de cœur posés", "", &[("follow", "Comme les rubis et cœurs au sol"), ("shuffled", "Mélangés"), ("vanilla", "Normaux")]),
        "shuffle_great_fairies" => ("Grandes fées", "", &[]),
        "shuffle_quest_rewards" => ("Récompenses de quête", "", &[]),
        "shuffle_pots" => ("Pots", "Le 1er objet est mélangé, puis le contenu normal", &[("off", "Normaux"), ("all", "Tous")]),
        "shuffle_crates" => ("Caisses", "", &[("off", "Normales"), ("all", "Toutes")]),
        "shuffle_beehives" => ("Ruches", "", &[]),
        "shuffle_bushes" => ("Buissons et herbes", "", &[]),
        "shuffle_rocks" => ("Rochers et pierres", "", &[]),
        "shuffle_trees" => ("Arbres", "", &[]),
        "shuffle_frog_song_rupees" => ("Rubis des grenouilles", "", &[]),
        "start_inventory_from_pool" => ("Inventaire de départ", "Objets retirés de la réserve", &[]),
        "item_pool_value" => ("Réserve d'objets", "", &[("balanced", "Équilibrée"), ("plentiful", "Abondante (un exemplaire de plus)"), ("scarce", "Rare (moins de flacons et de cœurs)"), ("minimal", "Minimale")]),
        "fake_item_traps" => ("Faux objets pièges", "", &[("none", "Aucun"), ("some", "Quelques-uns"), ("plentiful", "Beaucoup")]),
        "shuffle_mapcompass" => ("Cartes et boussoles", "", &[("vanilla", "Normales"), ("dungeon", "Dans leur donjon"), ("remove", "Retirées"), ("startwith", "Au départ"), ("any_dungeon", "N'importe quel donjon"), ("overworld", "Hors des donjons"), ("keysanity", "Partout")]),
        "shuffle_smallkeys" => ("Petites clés", "", &[("vanilla", "Normales"), ("dungeon", "Dans leur donjon (trousseaux)"), ("remove", "Retirées (toutes données au départ)"), ("any_dungeon", "N'importe quel donjon (trousseaux)"), ("overworld", "Hors des donjons (trousseaux)"), ("keysanity", "Partout (trousseaux)")]),
        "shuffle_hideoutkeys" => ("Clés du repaire Gerudo", "", &[("vanilla", "Normales"), ("overworld", "Hors des donjons"), ("keysanity", "Partout")]),
        "shuffle_bosskeys" => ("Clés du boss", "", &[("vanilla", "Normales"), ("dungeon", "Dans leur donjon"), ("remove", "Retirées (données au départ)"), ("any_dungeon", "N'importe quel donjon"), ("keysanity", "Partout")]),
        "key_rings" => ("Trousseaux de clés", "", &[("off", "Aucun"), ("all", "Tous les donjons"), ("choose", "Donjons choisis"), ("random", "Donjons au hasard")]),
        "key_rings_list" => ("Donjons à trousseau", "", &[]),
        "dungeon_shortcuts" => ("Raccourcis de donjon", "", &[("off", "Aucun"), ("all", "Tous")]),
        "shuffle_enemy_spawns" => ("Âmes d'ennemis", "Un ennemi n'apparaît qu'avec son âme", &[("off", "Désactivées"), ("bosses", "Boss seulement"), ("regional", "Une par région"), ("all", "Une par type d'ennemi")]),
        "skip_child_zelda" => ("Passer la cour du château (enfant)", "", &[]),
        "no_escape_sequence" => ("Passer la fuite du château", "", &[]),
        "no_guard_stealth" => ("Passer l'infiltration du château", "", &[]),
        "no_epona_race" => ("Épona sans la course", "", &[]),
        "fast_chests" => ("Coffres sans cinématique", "Le couvercle s'ouvre et l'objet est obtenu", &[]),
        "free_scarecrow" => ("Épouvantails gratuits", "", &[]),
        "big_poe_count" => ("Gros Poes (Âmes) à ramener", "L'objet mélangé vient à ce nombre, au 5e au plus tard ; 200 rubis ensuite. 10 = comme le jeu", &[]),
        "chicken_count" => ("Cocottes à rapporter", "", &[]),
        _ => ("", "", &[]),
    }
}

fn label_of(o: &ro::Opt) -> String { let l = fr(&o.name).0; if l.is_empty() { o.label.clone() } else { i18n::t(l).to_string() } }
fn value_fr(o: &ro::Opt, v: &Value) -> String {
    match v {
        Value::Bool(b) => if *b { tr!("Oui", "Yes").into() } else { tr!("Non", "No").into() },
        Value::Number(n) => n.to_string(),
        _ => {
            let s = ro::py_repr_plain(v);
            fr(&o.name).2.iter().find(|(k, _)| *k == s).map(|(_, l)| i18n::t(l).to_string()).unwrap_or_else(|| o.value_label(v))
        }
    }
}

// ------------------------------------------------------------------ presets and state

/// Option values and page choices of a preset card (maquette PRS).
pub fn preset_pick(i: usize) -> (Map<String, Value>, Extras) {
    let mut v = ro::defaults();
    let mut set = |l: &[(&str, Value)]| for (k, x) in l { v.insert(k.to_string(), x.clone()); };
    // The maquette's « Par défaut »: OotrR's own defaults, Kokiri Sword in its chest, NPC gifts shuffled.
    set(&[("shuffle_kokiri_sword", json!(false)), ("shuffle_npc_gifts", json!(true)), ("fast_chests", json!(true)),
        ("progressive_order", json!(true)), ("progressive_strict", json!(false))]);
    if matches!(i, 1 | 3 | 4 | 5) {
        set(&[("shuffle_great_fairies", json!(true)), ("shuffle_quest_rewards", json!(true)), ("shuffle_song_items", json!("shuffled")), ("shuffle_kokiri_sword", json!(true)),
            ("shuffle_boss_hearts", json!("shuffled")), ("shuffle_freestanding_hearts", json!("shuffled"))]);
    }
    if matches!(i, 1 | 3 | 4 | 5) {
        // Every check of the 100 % game the generator can shuffle; the keys stay inside dungeons.
        set(&[("tokensanity", json!("all")), ("shuffle_scrubs", json!("low")), ("shuffle_song_items", json!("everywhere")), ("shuffle_boss_rewards", json!(true)),
            ("shuffle_gerudo_card", json!(true)), ("shuffle_master_sword", json!(true)), ("chest_matching", json!("scene")),
            ("shuffle_smallkeys", json!("any_dungeon")), ("shuffle_bosskeys", json!("any_dungeon")), ("key_rings", json!("all"))]);
    }
    match i {
        1 | 4 => set(&[("shopsanity", json!("4")), ("shuffle_crates", json!("all")), ("shuffle_beehives", json!(true))]),
        2 => {
            for (k, x) in ro::preset("everything") { set(&[(k.as_str(), x)]); }
            // Comfort is the same on every card.
            set(&[("fast_chests", json!(true))]);
        }
        _ => {}
    }
    // Chosen by the user for every card, solo and Archipelago.
    set(&[("shuffle_child_trade", json!("shuffle")), ("medallion_locked_trials", json!(true))]);
    // Asked by the user for the solo cards; Archipelago places the items itself.
    if !matches!(i, 3 | 4) { set(&[("fill_hardness", json!("medium"))]); }
    let x = Extras { open_forest: i == 3 || i == 4, ..Default::default() };
    (ro::validate(&v, false).unwrap_or_else(|_| v.clone()), x)
}

/// The card that stands for this one in the other mode (100 % and Archipelago shuffle the same
/// places, 100 %+ and Archipelago+ too).
fn twin(preset: usize, mode: usize) -> usize {
    match (mode, preset) { (1, 5) => 3, (1, 1) => 4, (1, 0) => 3, (0, 3) => 0, (0, 4) => 1, _ => preset }
}

/// The solo preset card a seed's options are nearest to, for its logo.
pub fn closest_preset(full: &Map<String, Value>) -> usize {
    [0, 5, 1, 2].into_iter().min_by_key(|i| {
        let (v, _) = preset_pick(*i);
        ro::options().iter().filter(|o| full.get(&o.name).map(|x| !ro::py_eq(x, v.get(&o.name).unwrap_or(&Value::Null))).unwrap_or(false)).count()
    }).unwrap_or(0)
}

/// The forest's way out on a card: with others, everyone starts with the whole world open rather
/// than the forest only.
fn forest_default(preset: usize, mode: usize) -> bool { mode == 1 || preset_pick(preset).1.open_forest }

fn apply_preset(app: &mut App, i: usize) {
    let (v, mut x) = preset_pick(i);
    x.open_forest = forest_default(i, app.ext.seed_mode);
    app.ext.seed_preset = i;
    app.ext.seed_values = Some(v);
    app.ext.seed_extras = Some(x);
}

fn ensure(app: &mut App) {
    if app.ext.seed_text.is_empty() { app.ext.seed_text = new_seed::random_seed(); }
    if app.ext.seed_values.is_none() || app.ext.seed_extras.is_none() { apply_preset(app, app.ext.seed_preset.min(5)); }
    if app.ext.ap_player.is_empty() { app.ext.ap_player = saved_player(app); }
    if !app.ext.ap_balance_set { app.ext.ap_balance = 50; app.ext.ap_balance_set = true; }
    if app.ext.seed_mode == 0 && app.ext.seed_cat >= AP_TABS { app.ext.seed_cat = 0; }
}

fn values(app: &App) -> &Map<String, Value> { app.ext.seed_values.as_ref().unwrap() }

pub fn reset_form(app: &mut App) {
    app.ext.seed_text = new_seed::random_seed();
    app.party_name.clear();
    app.ext.seed_values = None;
    app.ext.seed_extras = None;
    app.ext.ap_death_link = false;
}

/// Opens the page on the Archipelago preset, in Archipelago mode.
pub fn open_archipelago(app: &mut App) {
    apply_preset(app, 3);
    app.ext.seed_mode = 1;
    app.ext.ap_death_link = false;
    app.ext.seed_cat = 0;
    app.show_page(Page::NewSeed);
}

// ------------------------------------------------------------------ rows

#[derive(Clone, Copy, PartialEq)]
enum Extra { Forest, SkDay, Skip, Epona, Scarecrow, AutoSkip }

#[derive(Clone, Copy)]
enum Row { Opt(&'static ro::Opt), Follows(&'static Follows), Extra(Extra), Gossip, GossipMinutes, ApName, ApBalance, ApAcc, ApDeath, ApList(usize) }

fn opt(name: &str) -> Option<Row> { ro::by_name(name).map(Row::Opt) }

/// The rows of a category, in the maquette order.
fn rows(cat: usize, ap: bool, v: &Map<String, Value>, app_gossip: u32) -> Vec<Row> {
    use Row::{Extra as X, Follows as S};
    let o = |n: &str| opt(n);
    let mut r: Vec<Option<Row>> = match cat {
        0 => {
            let mut r = vec![];
            if !ap { r.extend([o("logic_rules"), o("logic_tricks"), o("accessibility"), o("fill_hardness")]); }
            r.extend([o("logic_no_night_tokens_without_suns_song"), Some(X(Extra::SkDay))]);
            r
        }
        1 => vec![Some(X(Extra::Forest)), o("starting_age"), o("open_kakariko"), o("open_door_of_time"), o("door_of_time_requirement"), o("spiritual_stones"),
            o("zora_fountain"), o("gerudo_fortress"), o("open_gerudo_valley_bridge"), Some(X(Extra::Epona))],
        2 => vec![o("bridge"), if ap { None } else { o("trials") }, o("medallion_locked_trials"), o("shuffle_ganon_bosskey")],
        3 => {
            let mut r = vec![o("shuffle_chests"), o("chest_matching"), o("shuffle_kokiri_sword"), o("shuffle_remake_items"), o("shuffle_song_items"), o("shopsanity"),
                o("tokensanity"), o("shuffle_scrubs"), o("shuffle_child_trade"), o("shuffle_master_sword"), o("shuffle_gerudo_card"),
                o("shuffle_freestanding_items"), o("shuffle_npc_gifts"), Some(S(&BIGGORON)), o("shuffle_boss_rewards"), o("shuffle_boss_hearts"),
                o("shuffle_freestanding_hearts"), o("shuffle_great_fairies"), o("shuffle_quest_rewards"), o("blue_fire_arrows"), o("shuffle_pots"), o("shuffle_crates"),
                o("shuffle_beehives"), o("shuffle_bushes"), o("shuffle_rocks"), o("shuffle_trees"), o("item_pool_value")];
            if !ap { r.extend([o("rupee_mania"), o("fake_item_traps")]); }
            r.push(o("start_inventory_from_pool"));
            r
        }
        4 => vec![o("shuffle_mapcompass"), o("shuffle_smallkeys"), o("shuffle_bosskeys"), o("key_rings"), o("key_rings_list")],
        5 => vec![o("shuffle_enemy_spawns")],
        6 => vec![o("skip_child_zelda"), o("fast_chests"), Some(X(Extra::Skip)), Some(X(Extra::AutoSkip)), Some(Row::Gossip),
            (app_gossip > 0).then_some(Row::GossipMinutes), Some(X(Extra::Scarecrow)),
            o("big_poe_count"), o("chicken_count")],
        DEATH_TAB => vec![Some(Row::ApDeath)],
        _ => [Row::ApName, Row::ApBalance, Row::ApAcc].into_iter().chain((0..AP_LISTS.len()).map(Row::ApList)).map(Some).collect(),
    };
    r.retain(|row| match row {
        Some(Row::Opt(o)) if o.kind == "list" => v.get("key_rings").and_then(|x| x.as_str()) == Some("choose"),
        Some(_) => true,
        None => false,
    });
    r.into_iter().flatten().collect()
}

/// The values a player can pick for a choice option (those the game supports).
fn choices(o: &ro::Opt, cur: &Value) -> Vec<Value> {
    let mut vals: Vec<Value> = o.values.as_ref().map(|v| v.iter().filter(|x| x.2.is_none()).map(|x| x.0.clone()).collect()).unwrap_or_default();
    if !vals.iter().any(|x| ro::py_eq(x, cur)) && o.is_allowed(cur) { vals.insert(0, cur.clone()); }
    vals
}

fn extra_get(x: &Extras, e: Extra) -> bool { match e { Extra::Forest => x.open_forest, Extra::SkDay => x.skulltulas_day, Extra::Skip => x.skip_locked && x.skip_dialogues,
    Extra::Epona => x.epona, Extra::Scarecrow => x.scarecrow, Extra::AutoSkip => x.auto_skip } }
fn extra_set(x: &mut Extras, e: Extra, b: bool) { match e { Extra::Forest => x.open_forest = b, Extra::SkDay => x.skulltulas_day = b, Extra::Skip => { x.skip_locked = b; x.skip_dialogues = b; }
    Extra::Epona => x.epona = b, Extra::Scarecrow => x.scarecrow = b, Extra::AutoSkip => x.auto_skip = b } }
fn extra_text(e: Extra) -> (&'static str, &'static str) {
    match e {
        Extra::Forest => (tr!("Ouvrir le chemin (sortie de la Forêt Kokiri)", "Open the way (Kokiri Forest exit)"), tr!("Le garde et le mur invisible disparaissent", "The guard and the invisible wall are gone")),
        Extra::SkDay => (tr!("Skulltulas de nuit présentes aussi le jour", "Night Skulltulas also present by day"), tr!("Confort seulement, la logique ne change pas", "Comfort only, the logic does not change")),
        Extra::Skip => (tr!("Passer cinématiques et dialogues avec +", "Skip cutscenes and dialogue with +"), tr!("Intro, crédits, hibou, Navi, mini-jeux", "Intro, credits, owl, Navi, minigames")),
        Extra::Epona => (tr!("Épona libre", "Free Epona"), tr!("Le Chant d'Épona suffit, sans la course du ranch (la 1re fois, joue-le deux fois)", "Epona's Song is enough, without the ranch race (the first time, play it twice)")),
        Extra::Scarecrow => (tr!("Épouvantails gratuits", "Free scarecrows"), tr!("Sortir l'ocarina au bon endroit suffit, sans apprendre leur chant", "Taking out the ocarina in the right spot is enough, no need to learn their song")),
        Extra::AutoSkip => (tr!("Passer automatiquement cinématiques et dialogues", "Skip cutscenes and dialogue automatically"), tr!("Sans appuyer : les scènes uniques ne se jouent jamais", "Without pressing anything: one-time scenes never play")),
    }
}

fn row_experimental(row: &Row, v: &Map<String, Value>) -> bool {
    match row { Row::Extra(Extra::Scarecrow | Extra::AutoSkip) => true, Row::Opt(o) => v.get(&o.name).map(|x| o.is_experimental(x)).unwrap_or(false), _ => false }
}

/// Small keys / key rings problems the generator refuses (maquette warnings).
pub fn warnings(v: &Map<String, Value>) -> Vec<&'static str> {
    let sk = v.get("shuffle_smallkeys").and_then(|x| x.as_str()).unwrap_or("vanilla");
    let kr = v.get("key_rings").and_then(|x| x.as_str()).unwrap_or("off");
    let moved = sk != "vanilla" && sk != "remove";
    let mut w = vec![];
    if moved && kr == "off" { w.push(tr!("Petites clés déplacées : choisis des trousseaux (Donjons).", "Small keys are moved: choose key rings (Dungeons).")); }
    if !moved && kr != "off" { w.push(tr!("Trousseaux : déplace aussi les petites clés (Donjons).", "Key rings: move the small keys too (Dungeons).")); }
    if kr == "choose" && v.get("key_rings_list").and_then(|x| x.as_array()).map(|a| a.is_empty()).unwrap_or(true) { w.push(tr!("Trousseaux : choisis au moins un donjon.", "Key rings: choose at least one dungeon.")); }
    // Settings no seed can be made with (checked with `--dev sim options`).
    let is = |k: &str, x: &str| v.get(k).and_then(|x| x.as_str()) == Some(x);
    let on = |k: &str| v.get(k) == Some(&Value::Bool(true));
    if is("shuffle_song_items", "dungeon") && !on("shuffle_boss_rewards") {
        w.push(tr!("Chants dans les donjons : mélange aussi les récompenses de donjon (Objets).", "Songs in dungeons: shuffle dungeon rewards too (Items)."));
    }
    let many = ["4", "5", "6", "7", "8", "all"].iter().any(|n| is("shopsanity", n)) || is("shuffle_crates", "all");
    if !on("shuffle_chests") && !(on("shuffle_boss_rewards") && many) {
        w.push(tr!("Sans les coffres : mélange aussi les récompenses de donjon, et les caisses ou au moins 4 objets par boutique (Objets).", "Without chests: shuffle dungeon rewards too, and crates or at least 4 items per shop (Items)."));
    }
    w
}

/// Settings changed from « Par défaut ».
fn changed_count(app: &App) -> usize {
    let (dv, dx) = preset_pick(0);
    let v = values(app);
    let x = app.ext.seed_extras.unwrap_or_default();
    let hidden = |o: &ro::Opt| app.ext.seed_mode == 1 && ro::LOCAL_ONLY.contains(&o.name.as_str());
    let n = ro::options().iter().filter(|o| !hidden(o) && !ro::py_eq(v.get(&o.name).unwrap_or(&Value::Null), dv.get(&o.name).unwrap_or(&Value::Null))).count();
    n + [Extra::Forest, Extra::SkDay, Extra::Skip, Extra::Epona, Extra::Scarecrow, Extra::AutoSkip].iter().filter(|e| extra_get(&x, **e) != extra_get(&dx, **e)).count()
        + (x.gossip != dx.gossip) as usize
        + if app.ext.seed_mode == 1 { (app.ext.ap_balance != 50) as usize + app.ext.ap_death_link as usize + app.ext.seed_ap_lists.values().filter(|t| !t.trim().is_empty()).count() } else { 0 }
}

// ------------------------------------------------------------------ page

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    ensure(app);
    // Header: kicker + title, the mode switch on the right.
    st::head_with(ui, tr!("Nouvelle seed", "New seed"), tr!("Prépare ta prochaine aventure", "Prepare your next adventure"), "", |ui| {
        if let Some(i) = mode_switch(ui, app.ext.seed_mode) {
            if i == 0 && app.ext.seed_cat >= AP_TABS { app.ext.seed_cat = 0; }
            // An untouched card follows the mode: the same card there, else the recommended one.
            let now = app.ext.seed_preset;
            let untouched = ro::options().iter().all(|o| ro::py_eq(&values(app)[&o.name], &preset_pick(now).0[&o.name]));
            let before = app.ext.seed_mode;
            app.ext.seed_mode = i;
            if untouched { apply_preset(app, twin(now, i)); }
            // Changed settings are kept, but a forest left as it was follows the mode.
            else if let Some(x) = app.ext.seed_extras.as_mut() {
                if x.open_forest == forest_default(now, before) { x.open_forest = forest_default(twin(now, i), i); }
            }
        }
    });
    ui.add_space(18.0);
    // Preset cards.
    let ap = app.ext.seed_mode == 1;
    let deck = DECK[ap as usize];
    let w = (ui.available_width() - 14.0 * (deck.len() - 1) as f32) / deck.len() as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for &(i, count) in deck {
            let (name, d, tint) = &CARDS[i];
            let on = app.ext.seed_preset == i;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 149.0), Sense::click());
            let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.3);
            let r = rect.translate(Vec2::new(0.0, -8.0 * h));
            let p = ui.painter();
            if h > 0.01 { p.add(egui::Shadow { offset: [0, 18], blur: 40, spread: 0, color: Color32::from_black_alpha((115.0 * h) as u8) }.as_shape(r, 22.0)); }
            p.rect_filled(r, 22.0, st::alpha(st::SURFACE, 0.9));
            let top = Rect::from_min_size(r.min + Vec2::splat(1.0), Vec2::new(r.width() - 2.0, 57.0));
            p.rect_filled(top, egui::CornerRadius { nw: 21, ne: 21, sw: 0, se: 0 }, *tint);
            let badge = if ap { i == 3 } else { i == 0 };
            st::seed_icon(ui, p, i, egui::pos2(if badge { r.left() + 37.0 } else { r.center().x }, r.top() + 30.0), 36.0);
            if badge {
                let mut job = egui::text::LayoutJob::default();
                job.append(tr!("CONSEILLÉ", "SUGGESTED"), 0.0, egui::TextFormat { font_id: st::extra(10.0), color: st::GOLD_INK, extra_letter_spacing: 0.6, ..Default::default() });
                let g = p.layout_job(job);
                let br = Rect::from_center_size(egui::pos2(r.right() - 22.0 - g.size().x / 2.0, r.top() + 30.0), Vec2::new(g.size().x + 16.0, 18.0));
                p.rect_filled(br, 9.0, st::GOLD);
                p.galley(br.center() - g.size() / 2.0, g, st::GOLD_INK);
            }
            let x = r.left() + 16.0;
            p.text(egui::pos2(x, r.top() + 66.0), Align2::LEFT_TOP, i18n::t(name), st::extra(16.0), st::TEXT);
            p.text(egui::pos2(x, r.top() + 88.0), Align2::LEFT_TOP, format!("{count} checks"), st::extra(12.0), st::GOLD);
            let g = p.layout(i18n::t(d).to_string(), st::text(12.0), st::MUTED, w - 30.0);
            p.galley(egui::pos2(x, r.top() + 107.0), g, st::MUTED);
            p.rect_stroke(r, 22.0, Stroke::new(2.0, if on { st::GOLD } else { st::LINE.lerp_to_gamma(st::EDGE, h) }), StrokeKind::Inside);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                apply_preset(app, i);
            }
        }
    });
    ui.add_space(18.0);
    let ap = app.ext.seed_mode == 1;
    if !ap && app.ext.seed_cat >= AP_TABS { app.ext.seed_cat = 0; }
    // Category nav | options | summary.
    let h = st::rest(ui).max(380.0);
    // The side columns give way first in a small window.
    let small = ((1136.0 - ui.available_width()) / 100.0).clamp(0.0, 1.0);
    let (cats, sum) = (210.0 - 30.0 * small, 292.0 - 20.0 * small);
    let mid = ui.available_width() - cats - sum - 36.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        ui.allocate_ui_with_layout(Vec2::new(cats, h), Layout::top_down(Align::Min), |ui| categories(app, ui, ap));
        ui.allocate_ui_with_layout(Vec2::new(mid, h), Layout::top_down(Align::Min), |ui| {
            st::panel().inner_margin(egui::Margin { left: 22, right: 8, top: 4, bottom: 4 }).show(ui, |ui| {
                // The scroll bar runs in the card's margin, clear of the controls.
                ui.set_width(mid - 32.0);
                ui.set_height(h - 10.0);
                egui::ScrollArea::vertical().id_salt(("seed-opts", app.ext.seed_cat, ap)).auto_shrink([false, false]).min_scrolled_height(h - 10.0).max_height(h - 10.0).show(ui, |ui| { ui.set_max_width(mid - 46.0); options(app, ui, ap) });
            });
        });
        ui.allocate_ui_with_layout(Vec2::new(sum, h), Layout::top_down(Align::Min), |ui| summary(app, ui, ap, h));
    });
    editor(app, ui.ctx());
}

/// Two 150 px segments with a gold knob sliding under the chosen one.
fn mode_switch(ui: &mut egui::Ui, on: usize) -> Option<usize> {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(310.0, 50.0), Sense::hover());
    let p = ui.painter();
    p.rect(rect, 24.0, st::alpha(st::SURFACE, 0.9), Stroke::new(1.0, st::LINE), StrokeKind::Inside);
    let k = ui.ctx().animate_value_with_time(egui::Id::new("seed-mode-knob"), on as f32 * 150.0, 0.35);
    p.rect_filled(Rect::from_min_size(egui::pos2(rect.left() + 5.0 + k, rect.top() + 5.0), Vec2::new(150.0, 40.0)), 20.0, st::GOLD);
    let mut out = None;
    for (i, l) in [tr!("Randomizer solo", "Solo randomizer"), "Archipelago"].iter().enumerate() {
        let r = Rect::from_min_size(egui::pos2(rect.left() + 5.0 + 150.0 * i as f32, rect.top() + 5.0), Vec2::new(150.0, 40.0));
        let resp = ui.interact(r, egui::Id::new(("seed-mode", i)), Sense::click());
        let t = ((k / 150.0) - i as f32).abs().min(1.0);
        let col = st::GOLD_INK.lerp_to_gamma(if resp.hovered() { st::TEXT } else { st::MUTED }, t);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *l, st::extra(14.0), col);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && i != on { out = Some(i); }
    }
    out
}

fn categories(app: &mut App, ui: &mut egui::Ui, ap: bool) {
    ui.spacing_mut().item_spacing.y = 6.0;
    let v = values(app).clone();
    for (i, name) in TABS.iter().enumerate() {
        if i >= AP_TABS && !ap { continue; }
        let on = app.ext.seed_cat == i;
        let n = rows(i, ap, &v, app.ext.seed_extras.unwrap_or_default().gossip).len();
        let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
        let t = ui.ctx().animate_bool_with_time(resp.id.with("on"), on, 0.25);
        let hv = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.15);
        let p = ui.painter();
        let fill = if t > 0.0 { st::alpha(st::GOLD, 0.14 * t) } else { st::alpha(st::LINE, 0.4 * hv) };
        p.rect(r, 14.0, fill, Stroke::new(1.0, st::LINE.lerp_to_gamma(st::alpha(st::GOLD, 0.45), t)), StrokeKind::Inside);
        let col = if on { st::GOLD } else if hv > 0.5 { st::TEXT } else { st::MUTED };
        p.text(r.left_center() + Vec2::new(15.0, 0.0), Align2::LEFT_CENTER, i18n::t(name), st::semi(14.0), col);
        p.text(r.right_center() - Vec2::new(15.0, 0.0), Align2::RIGHT_CENTER, n.to_string(), st::semi(11.0), st::alpha(col, 0.75));
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { app.ext.seed_cat = i; }
    }
}

// ------------------------------------------------------------------ controls (maquette shapes)

fn switch48(ui: &mut egui::Ui, on: bool, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(48.0, 28.0), Sense::hover());
    let mut v = on;
    st::switch_at(ui, rect, &mut v, &format!("{:?}", resp.id), enabled)
}

/// Value pill that steps through the choices: +1 on click, -1 on right click.
fn cycle_pill(ui: &mut egui::Ui, text: &str, pos: &str) -> i32 {
    let g = ui.painter().layout_no_wrap(text.to_string(), st::extra(13.0), st::GOLD);
    let pg = ui.painter().layout_no_wrap(pos.to_string(), st::extra(11.0), st::alpha(st::GOLD, 0.8));
    let w = (g.size().x + pg.size().x + 38.0).min(300.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());
    let hv = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.15);
    let p = ui.painter();
    p.rect(rect, 18.0, st::alpha(st::GOLD, 0.08 + 0.08 * hv), Stroke::new(1.0, st::alpha(st::GOLD, 0.35 + 0.3 * hv)), StrokeKind::Inside);
    let tw = w - pg.size().x - 37.0;
    let clip = p.with_clip_rect(Rect::from_min_size(egui::pos2(rect.left() + 17.0, rect.top()), Vec2::new(tw.max(0.0), 36.0)));
    clip.galley(egui::pos2(rect.left() + 17.0, rect.center().y - g.size().y / 2.0), g, st::GOLD);
    p.galley(egui::pos2(rect.right() - 13.0 - pg.size().x, rect.center().y - pg.size().y / 2.0), pg, st::GOLD);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(trf!("{text}\nClic : valeur suivante · clic droit : valeur précédente", "{text}\nClick: next value · right click: previous value"));
    if resp.clicked() { 1 } else if resp.secondary_clicked() { -1 } else { 0 }
}

fn fixed_pill(ui: &mut egui::Ui, text: &str) {
    let g = ui.painter().layout_no_wrap(text.to_string(), st::extra(13.0), st::MUTED);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 34.0, 38.0), Sense::hover());
    ui.painter().rect_stroke(rect, 18.0, Stroke::new(1.0, st::LINE), StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, st::MUTED);
}

fn stepper(ui: &mut egui::Ui, text: &str, can_dec: bool, can_inc: bool) -> i32 {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(138.0, 38.0), Sense::hover());
    let p = ui.painter();
    p.rect(rect, 19.0, st::alpha(st::GOLD, 0.08), Stroke::new(1.0, st::alpha(st::GOLD, 0.35)), StrokeKind::Inside);
    let mut out = 0;
    for (k, (sym, ok, x)) in [("−", can_dec, rect.left() + 18.0), ("+", can_inc, rect.right() - 18.0)].into_iter().enumerate() {
        let b = Rect::from_center_size(egui::pos2(x, rect.center().y), Vec2::splat(28.0));
        let r = ui.interact(b, resp.id.with(("step", k)), Sense::click());
        if r.hovered() && ok { ui.painter().circle_filled(b.center(), 14.0, st::alpha(st::GOLD, 0.15)); }
        let (c, line) = (b.center(), Stroke::new(2.0, st::alpha(st::GOLD, if ok { 1.0 } else { 0.3 })));
        ui.painter().line_segment([c - Vec2::new(4.5, 0.0), c + Vec2::new(4.5, 0.0)], line);
        if sym == "+" { ui.painter().line_segment([c - Vec2::new(0.0, 4.5), c + Vec2::new(0.0, 4.5)], line); }
        if ok && r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { out = if k == 0 { -1 } else { 1 }; }
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, st::extra(14.0), st::GOLD);
    out
}

fn list_pill(ui: &mut egui::Ui, text: &str) -> bool {
    let g = ui.painter().layout_no_wrap(trf!("{text} · Modifier…", "{text} · Edit…"), st::extra(13.0), st::GOLD);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 34.0, 36.0), Sense::click());
    let hv = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.15);
    let p = ui.painter();
    st::dashed_rect(p, rect, 18.0, st::alpha(st::GOLD, 0.08 * hv), Stroke::new(1.0, st::alpha(st::GOLD, 0.4 + 0.3 * hv)), 3.0);
    p.galley(rect.center() - g.size() / 2.0, g, st::GOLD);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn tag(ui: &mut egui::Ui, text: &str, color: Color32, line: f32, tip: &str) {
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0.0, egui::TextFormat { font_id: st::extra(10.0), color, extra_letter_spacing: 0.5, ..Default::default() });
    let g = ui.painter().layout_job(job);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 18.0, 22.0), Sense::hover());
    ui.painter().rect_stroke(rect, 10.0, Stroke::new(1.0, st::alpha(color, line)), StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
    resp.on_hover_text(tip);
}
fn exp_tag(ui: &mut egui::Ui) { tag(ui, tr!("NON TESTÉ EN JEU", "NOT TESTED IN GAME"), ORANGE, 0.45, tr!("Valeur pas encore confirmée en jeu par OotrR", "Value not confirmed in game by OotrR yet")); }

/// One option row: a line on top, label and help on the left, the control on the right.
fn row_ui(ui: &mut egui::Ui, label: &str, sub: &str, exp: bool, control: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    let (left, top) = (ui.cursor().left(), ui.cursor().top());
    ui.painter().hline(left..=left + w, top + 0.5, Stroke::new(1.0, st::LINE));
    ui.add_space(11.0);
    // The row is as high as its text was on the last frame, so both sides stay centred.
    let id = egui::Id::new(("seed-row-h", label));
    let h: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(39.0f32).max(36.0);
    let mut text_h = 0.0;
    ui.allocate_ui_with_layout(Vec2::new(w, h), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        control(ui);
        if exp { exp_tag(ui); }
        let tw = ui.available_width();
        let g1 = ui.painter().layout(label.to_string(), st::semi(15.0), st::TEXT, tw);
        let g2 = if sub.is_empty() { None } else { Some(ui.painter().layout(sub.to_string(), st::text(12.0), st::MUTED, tw)) };
        text_h = g1.size().y + g2.as_ref().map(|g| g.size().y + 3.5).unwrap_or(0.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(tw, h), Sense::hover());
        let y = r.center().y - text_h / 2.0;
        let dy = g1.size().y + 3.5;
        ui.painter().galley(egui::pos2(r.left(), y), g1, st::TEXT);
        if let Some(g) = g2 { ui.painter().galley(egui::pos2(r.left(), y + dy), g, st::MUTED); }
    });
    if (text_h - h).abs() > 0.5 && !(text_h < 36.0 && h == 36.0) { ui.ctx().data_mut(|d| d.insert_temp(id, text_h)); ui.ctx().request_repaint(); }
    ui.add_space(10.0);
}

fn options(app: &mut App, ui: &mut egui::Ui, ap: bool) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let cat = app.ext.seed_cat.min(TABS.len() - 1);
    let v = values(app).clone();
    let mut new: Option<(String, Value)> = None;
    for (idx, row) in rows(cat, ap, &v, app.ext.seed_extras.unwrap_or_default().gossip).into_iter().enumerate() {
        // Rows fade in one after the other when the category changes (maquette .up).
        let id = egui::Id::new(("seed-row", cat, ap, idx));
        let first = ui.ctx().data(|d| d.get_temp::<f64>(id));
        let now = ui.input(|i| i.time);
        let t0 = first.unwrap_or_else(|| { ui.ctx().data_mut(|d| d.insert_temp(id, now)); now });
        let t = (((now - t0) as f32 - idx as f32 * 0.035) / 0.3).clamp(0.0, 1.0);
        if t < 1.0 { ui.ctx().request_repaint(); }
        ui.set_opacity(t);
        match row {
            Row::Extra(e) => {
                let (l, s) = extra_text(e);
                let mut x = app.ext.seed_extras.unwrap_or_default();
                let on = extra_get(&x, e);
                row_ui(ui, l, s, on && row_experimental(&row, &v), |ui| { if switch48(ui, on, true) { extra_set(&mut x, e, !on); } });
                app.ext.seed_extras = Some(x);
            }
            Row::Gossip => {
                let mut x = app.ext.seed_extras.unwrap_or_default();
                let names = [tr!("Désactivés", "Off"), tr!("Le lieu", "The place"), tr!("Le lieu, puis le check", "The place, then the check"), tr!("Lieu, check, puis objet", "Place, check, then item")];
                row_ui(ui, tr!("Indices des Pierres à potins", "Gossip Stone hints"), tr!("Quand tu n'avances plus, une pierre te guide", "When you stop making progress, a stone guides you"), x.gossip > 0, |ui| {
                    let d = cycle_pill(ui, names[x.gossip.min(3) as usize], &format!("{}/4", x.gossip + 1));
                    if d != 0 { x.gossip = (x.gossip as i32 + d).rem_euclid(4) as u32; }
                });
                app.ext.seed_extras = Some(x);
            }
            Row::GossipMinutes => {
                let mut x = app.ext.seed_extras.unwrap_or_default();
                row_ui(ui, tr!("Pierres à potins : minutes sans progrès", "Gossip Stones: minutes without progress"), tr!("Temps de jeu avant un indice, puis la moitié pour le préciser", "Play time before a hint, then half of it to make it more precise"), false, |ui| {
                    let d = stepper(ui, &x.gossip_minutes.to_string(), x.gossip_minutes > 20, x.gossip_minutes < 60);
                    if d != 0 { x.gossip_minutes = (x.gossip_minutes as i32 + d as i32 * 5).clamp(20, 60) as u32; }
                });
                app.ext.seed_extras = Some(x);
            }
            Row::Follows(w) => {
                let on = !matches!(v.get(w.opt), None | Some(Value::Bool(false))) && v.get(w.opt).and_then(|x| x.as_str()) != Some("off");
                row_ui(ui, i18n::t(w.label), i18n::t(w.sub), false, |ui| { switch48(ui, on, false); });
            }
            Row::ApName => {
                row_ui(ui, tr!("Nom du joueur", "Player name"), tr!("Demandé aussi au moment de créer les fichiers (lettres, chiffres, _ et -)", "Also asked when creating the files (letters, digits, _ and -)"), false, |ui| {
                    let r = st::field_sized(ui, &mut app.ext.ap_player, tr!("Ton nom", "Your name"), Vec2::new(200.0, 36.0), 18.0, 14.0, false);
                    if r.changed() { app.ext.ap_player = bridge::clean_player(&app.ext.ap_player); }
                });
            }
            Row::ApBalance => {
                let b = app.ext.ap_balance;
                row_ui(ui, tr!("Équilibrage de progression", "Progression balancing"), tr!("50 = normal, 0 = désactivé, 99 = extrême", "50 = normal, 0 = off, 99 = extreme"), false, |ui| {
                    let d = stepper(ui, &b.to_string(), b > 0, b < 99);
                    if d != 0 { let step = if ui.input(|i| i.modifiers.shift) { 10 } else { 1 }; app.ext.ap_balance = (b + d as i64 * step).clamp(0, 99); }
                });
            }
            Row::ApDeath => {
                let on = app.ext.ap_death_link;
                row_ui(ui, "DeathLink", tr!("Quand un joueur meurt, tous ceux qui l'ont activé meurent aussi. Ce choix est fixé à la création de la partie", "When a player dies, everyone who turned it on dies too. This choice is set when the game is created"), false, |ui| { if switch48(ui, on, true) { app.ext.ap_death_link = !on; } });
            }
            Row::ApAcc => {
                let full = v.get("accessibility").and_then(|x| x.as_str()) != Some("minimal");
                row_ui(ui, tr!("Accessibilité (Archipelago)", "Accessibility (Archipelago)"), tr!("Vérifiée par Archipelago sur tous les mondes", "Verified by Archipelago across all worlds"), false, |ui| {
                    if cycle_pill(ui, if full { tr!("Complète", "Full") } else { tr!("Minimale", "Minimal") }, if full { "1/2" } else { "2/2" }) != 0 {
                        new = Some(("accessibility".into(), json!(if full { "minimal" } else { "full" })));
                    }
                });
            }
            Row::ApList(k) => {
                let (key, l, s) = AP_LISTS[k];
                let (l, s) = (i18n::t(l), i18n::t(s));
                let n = app.ext.seed_ap_lists.get(key).map(|t| if is_block(key) { parse_blocks(t).map(|b| b.len()).unwrap_or(0) } else { t.lines().filter(|x| !x.trim().is_empty()).count() }).unwrap_or(0);
                let text = if n == 0 { if key == "start_inventory" { tr!("Vide", "Empty").to_string() } else { tr!("Aucun", "None").to_string() } } else { trf!("{n} élément{}", "{n} item{}", i18n::s(n)) };
                let cur = app.ext.seed_ap_lists.get(key).cloned().unwrap_or_default();
                row_ui(ui, l, s, false, |ui| { if list_pill(ui, &text) { open_editor(ui.ctx(), key, cur); } });
            }
            Row::Opt(o) => {
                let cur = v.get(&o.name).cloned().unwrap_or_else(|| o.default.clone());
                let help = i18n::t(fr(&o.name).1);
                let label = label_of(o);
                let exp = o.is_experimental(&cur);
                match o.kind.as_str() {
                    "bool" if o.name == "shuffle_boss_rewards" => {
                        let on = cur == Value::Bool(true);
                        row_ui(ui, &label, help, exp, |ui| { if cycle_pill(ui, if on { tr!("N'importe où", "Anywhere") } else { tr!("Emplacements normaux", "Normal locations") }, if on { "2/2" } else { "1/2" }) != 0 { new = Some((o.name.clone(), Value::Bool(!on))); } });
                    }
                    "bool" => {
                        if o.name == "open_door_of_time" && v.get("starting_age").and_then(|x| x.as_str()) == Some("adult") {
                            row_ui(ui, &label, help, false, |ui| fixed_pill(ui, tr!("Ouverte (départ adulte)", "Open (adult start)")));
                        } else {
                            let on = cur == Value::Bool(true);
                            row_ui(ui, &label, help, exp, |ui| { if switch48(ui, on, true) { new = Some((o.name.clone(), Value::Bool(!on))); } });
                        }
                    }
                    "int" => {
                        let mut seq = o.supported_ints.clone();
                        seq.sort();
                        let n = cur.as_i64().unwrap_or(o.minimum);
                        if seq.len() < 2 {
                            row_ui(ui, &label, help, exp, |ui| fixed_pill(ui, &trf!("{n} · seule valeur prise en charge", "{n} · only supported value")));
                        } else {
                            let k = seq.iter().position(|x| *x == n).unwrap_or(seq.len() - 1);
                            row_ui(ui, &label, help, exp, |ui| {
                                let d = stepper(ui, &n.to_string(), k > 0, k + 1 < seq.len());
                                if d != 0 { let j = (k as i32 + d).clamp(0, seq.len() as i32 - 1) as usize; new = Some((o.name.clone(), Value::from(seq[j]))); }
                            });
                        }
                    }
                    "items" => {
                        let m = cur.as_object().cloned().unwrap_or_default();
                        let text = if m.is_empty() { tr!("Vide", "Empty").to_string() } else { trf!("{} objet{}", "{} item{}", m.len(), i18n::s(m.len())) };
                        row_ui(ui, &label, help, false, |ui| { if list_pill(ui, &text) { open_editor(ui.ctx(), &o.name, ro::format_items(&m)); } });
                    }
                    "list" => {
                        let n = cur.as_array().map(|a| a.len()).unwrap_or(0);
                        let text = if n == 0 { tr!("Aucun", "None").to_string() } else { trf!("{n} donjon{}", "{n} dungeon{}", i18n::s(n)) };
                        row_ui(ui, &label, help, false, |ui| { if list_pill(ui, &text) { open_editor(ui.ctx(), &o.name, String::new()); } });
                    }
                    _ => {
                        let vals = choices(o, &cur);
                        if vals.len() < 2 {
                            row_ui(ui, &label, help, exp, |ui| fixed_pill(ui, &trf!("{} · seule valeur prise en charge", "{} · only supported value", value_fr(o, &cur))));
                        } else {
                            let k = vals.iter().position(|x| ro::py_eq(x, &cur)).unwrap_or(0);
                            row_ui(ui, &label, help, exp, |ui| {
                                let d = cycle_pill(ui, &value_fr(o, &cur), &format!("{}/{}", k + 1, vals.len()));
                                if d != 0 { let j = (k as i32 + d).rem_euclid(vals.len() as i32) as usize; new = Some((o.name.clone(), vals[j].clone())); }
                            });
                        }
                    }
                }
            }
        }
    }
    ui.set_opacity(1.0);
    ui.add_space(6.0);
    if let Some((k, x)) = new {
        let vals = app.ext.seed_values.as_mut().unwrap();
        if k == "starting_age" && x == "adult" { vals.insert("open_door_of_time".into(), Value::Bool(true)); }
        vals.insert(k, x);
    }
}

// ------------------------------------------------------------------ list editors (popup)

fn open_editor(ctx: &egui::Context, key: &str, text: String) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new("seed-editor"), Some(key.to_string()));
        d.insert_temp(egui::Id::new("seed-editor-buf"), text);
        d.insert_temp(egui::Id::new("seed-editor-err"), String::new());
    });
}

fn editor(app: &mut App, ctx: &egui::Context) {
    let Some(key) = ctx.data(|d| d.get_temp::<Option<String>>(egui::Id::new("seed-editor"))).flatten() else { return };
    let mut buf: String = ctx.data(|d| d.get_temp(egui::Id::new("seed-editor-buf"))).unwrap_or_default();
    let mut err: String = ctx.data(|d| d.get_temp(egui::Id::new("seed-editor-err"))).unwrap_or_default();
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::new("seed-editor-modal")).frame(st::panel().inner_margin(24)).show(ctx, |ui| {
        ui.set_width(460.0);
        let title = match key.as_str() {
            "key_rings_list" => tr!("Donjons à trousseau", "Dungeons with a key ring"),
            "start_inventory_from_pool" => tr!("Inventaire de départ", "Starting inventory"),
            k => AP_LISTS.iter().find(|x| x.0 == k).map(|x| i18n::t(x.1)).unwrap_or(tr!("Liste", "List")),
        };
        st::h2(ui, title);
        ui.add_space(6.0);
        if key == "key_rings_list" {
            let o = ro::by_name("key_rings_list").unwrap();
            let all: Vec<Value> = o.values.as_ref().map(|v| v.iter().map(|x| x.0.clone()).collect()).unwrap_or_default();
            let mut set: Vec<Value> = values(app).get("key_rings_list").and_then(|x| x.as_array()).cloned().unwrap_or_default();
            st::muted(ui, tr!("Les petites clés de ces donjons arrivent en un seul trousseau.", "The small keys of these dungeons come as a single key ring."));
            ui.add_space(6.0);
            let mut changed = false;
            for c in &all {
                let mut on = set.contains(c);
                let name = super::labels::dungeon(c.as_str().unwrap_or("")).to_string();
                if st::toggle(ui, &mut on, &name, "") {
                    if on { set.push(c.clone()); } else { set.retain(|x| x != c); }
                    changed = true;
                }
            }
            if changed {
                let ordered: Vec<Value> = all.iter().filter(|a| set.contains(a)).cloned().collect();
                app.ext.seed_values.as_mut().unwrap().insert("key_rings_list".into(), Value::Array(ordered));
            }
            ui.add_space(10.0);
            if st::pill(ui, st::Btn::Gold, tr!("Terminé", "Done"), true).clicked() { close = true; }
            return;
        }
        let items = key == "start_inventory_from_pool" || key == "start_inventory";
        let block = AP_BLOCKS.iter().find(|b| b.0 == key);
        st::muted(ui, if let Some(b) = block { i18n::t(b.1) } else if items { tr!("Un objet par ligne, sous la forme « Objet: nombre ».", "One item per line, written “Item: number”.") } else { tr!("Un nom par ligne, écrit comme dans Archipelago.", "One name per line, written as in Archipelago.") });
        ui.add_space(8.0);
        ui.add(egui::TextEdit::multiline(&mut buf).desired_width(460.0).desired_rows(8).font(if block.is_some() { egui::FontId::monospace(13.0) } else { st::text(14.0) }).margin(egui::Margin::symmetric(14, 10)).hint_text(block.map(|b| i18n::t(b.2)).unwrap_or(tr!("Vide", "Empty"))));
        if key == "start_inventory_from_pool" {
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(90.0).show(ui, |ui| st::small(ui, &trf!("Objets possibles : {}", "Possible items: {}", ro::startable().join(", "))));
        }
        if !err.is_empty() { ui.add_space(6.0); ui.label(RichText::new(&err).font(st::text(12.0)).color(st::RED)); }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if st::pill(ui, st::Btn::Gold, tr!("Enregistrer", "Save"), true).clicked() {
                if key == "start_inventory_from_pool" {
                    match ro::parse_items(&buf) {
                        Ok(m) => { app.ext.seed_values.as_mut().unwrap().insert(key.clone(), Value::Object(m)); close = true; }
                        Err(e) => err = format!("{e}"),
                    }
                } else if key == "start_inventory" && parse_counts(&buf).is_err() {
                    err = tr!("Chaque ligne doit être « Objet: nombre » (nombre de 1 à 99).", "Each line must be “Item: number” (number from 1 to 99).").into();
                } else if let Some(e) = block.and_then(|_| parse_blocks(&buf).err()) {
                    err = e;
                } else {
                    app.ext.seed_ap_lists.insert(key.clone(), buf.trim().to_string());
                    close = true;
                }
            }
            if st::pill(ui, st::Btn::Ghost, tr!("Annuler", "Cancel"), true).clicked() { close = true; }
        });
    });
    if modal.should_close() { close = true; }
    ctx.data_mut(|d| {
        if close { d.insert_temp::<Option<String>>(egui::Id::new("seed-editor"), None); }
        d.insert_temp(egui::Id::new("seed-editor-buf"), buf);
        d.insert_temp(egui::Id::new("seed-editor-err"), err);
    });
}

/// « Objet: nombre » lines (Archipelago start_inventory).
fn parse_counts(text: &str) -> Result<Map<String, Value>, ()> {
    let mut m = Map::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (name, n) = match line.rsplit_once(':') { Some((a, b)) => (a.trim(), b.trim().parse::<i64>().map_err(|_| ())?), None => (line, 1) };
        if name.is_empty() || !(1..=99).contains(&n) { return Err(()); }
        m.insert(name.to_string(), Value::from(n));
    }
    Ok(m)
}

/// Extra lines of the player YAML: the Archipelago lists filled in on the page.
fn ap_list_lines(app: &App) -> String {
    let mut out = String::new();
    for (key, _, _) in AP_LISTS {
        let Some(text) = app.ext.seed_ap_lists.get(key) else { continue };
        if text.trim().is_empty() { continue; }
        let value = if is_block(key) { Value::Array(parse_blocks(text).unwrap_or_default()) } else if key == "start_inventory" { Value::Object(parse_counts(text).unwrap_or_default()) }
            else { Value::Array(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| Value::from(l.to_string())).collect()) };
        out.push_str(&format!("  {key}: {}\n", serde_json::to_string(&value).unwrap_or_default()));
    }
    out
}

// ------------------------------------------------------------------ summary

fn summary(app: &mut App, ui: &mut egui::Ui, ap: bool, h: f32) {
    let w = ui.available_width() - 42.0;
    st::panel().inner_margin(20).show(ui, |ui| {
        ui.set_width(w);
        ui.set_height(h - 42.0);
        let bottom_y = ui.max_rect().top() + h - 42.0;
        ui.spacing_mut().item_spacing.y = 10.0;
        let v = values(app).clone();
        ui.label(RichText::new(tr!("Résumé", "Summary")).font(st::text(13.0)).color(st::MUTED));
        ui.label(RichText::new(i18n::t(CARDS[app.ext.seed_preset.min(5)].0)).font(st::title(22.0)).color(st::TEXT));
        let mode = if ap { tr!("Archipelago : crée ton fichier YAML et l'apworld « OoT Remake » à donner à l'hôte. Une fois la partie en ligne, tu télécharges ton patch .aprmk sur sa page et tu le glisses dans la page Archipelago.", "Archipelago: create your YAML file and the “OoT Remake” apworld to give to the host. Once the room is online, download your .aprmk patch from its page and drag it into the Archipelago page.") }
            else { tr!("Randomizer solo : la seed est créée et rangée dans Parties, prête à lancer.", "Solo randomizer: the seed is created and stored in Playthroughs, ready to launch.") };
        let mut job = egui::text::LayoutJob::default();
        job.append(mode, 0.0, egui::TextFormat { font_id: st::text(13.0), color: st::MUTED, line_height: Some(19.5), extra_letter_spacing: -0.12, ..Default::default() });
        ui.add(egui::Label::new(job).wrap());
        let n = changed_count(app);
        ui.allocate_ui_with_layout(Vec2::new(w, 18.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.label(RichText::new(n.to_string()).font(st::extra(13.0)).color(st::GOLD));
            ui.label(RichText::new(tr!(" réglage(s) modifié(s)", " setting(s) changed")).font(st::text(13.0)).color(st::TEXT));
        });
        let n_exp = (0..TABS.len()).filter(|c| *c < AP_TABS || ap).flat_map(|c| rows(c, ap, &v, app.ext.seed_extras.unwrap_or_default().gossip)).filter(|r| row_experimental(r, &v) && match r { Row::Extra(e) => extra_get(&app.ext.seed_extras.unwrap_or_default(), *e), _ => true }).count();
        let exp = if n_exp > 0 { trf!("{n_exp} valeur(s) pas encore testée(s) en jeu par OotrR", "{n_exp} value(s) not tested in game by OotrR yet") } else { tr!("Aucune valeur expérimentale", "No experimental value").into() };
        ui.add(egui::Label::new(RichText::new(exp).font(st::text(12.0)).color(ORANGE)).wrap());
        let warns = warnings(&v);
        for w in &warns {
            egui::Frame::new().fill(st::alpha(ORANGE, 0.1)).stroke(Stroke::new(1.0, st::alpha(ORANGE, 0.35))).corner_radius(12).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(*w).font(st::text(12.0)).color(ORANGE)).wrap());
            });
        }
        // The tools and the button sit at the bottom of the card (maquette: a flexible gap).
        let busy = app.busy();
        let status = busy && !app.status.is_empty();
        let tools = 28.0 + 6.0 + 28.0 + 10.0 + 15.0 + 10.0 + 52.0 + if status { 26.0 } else { 0.0 };
        let gap = bottom_y - tools - ui.cursor().top();
        if gap > 0.0 { ui.add_space(gap); }
        let button_h = (52.0 + gap.min(0.0)).max(34.0);
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        ui.horizontal(|ui| {
            if small_btn(ui, tr!("Copier le code", "Copy code")).on_hover_text(tr!("Copie un code qui contient tous ces réglages", "Copies a code that holds all these settings")).clicked() {
                ui.ctx().copy_text(export_code(app));
                app.notify(tr!("Code des réglages copié : colle-le à un ami ou garde-le pour plus tard.", "Settings code copied: paste it to a friend or keep it for later."));
            }
            if small_btn(ui, tr!("Coller un code", "Paste code")).on_hover_text(tr!("Reprend les réglages d'un code copié", "Uses the settings of a copied code")).clicked() {
                match read_clipboard().ok_or_else(|| anyhow::anyhow!(trf!("le presse-papiers est vide", "the clipboard is empty"))).and_then(|t| import_code(app, &t)) {
                    Ok(()) => app.notify(tr!("Réglages repris depuis le code.", "Settings taken from the code.")),
                    Err(e) => app.error(trf!("Ce code n'est pas lisible : {e}", "This code cannot be read: {e}")),
                }
            }
        });
        ui.horizontal(|ui| {
            if small_btn(ui, tr!("Importer un YAML", "Import a YAML")).on_hover_text(tr!("Reprend les réglages d'un fichier YAML Archipelago", "Uses the settings of an Archipelago YAML file")).clicked() { import_yaml(app); }
            if small_btn(ui, tr!("Seed au hasard", "Random seed")).on_hover_text(trf!("Tire une nouvelle seed avec les mêmes réglages\nSeed actuelle : {}", "Draws a new seed with the same settings\nCurrent seed: {}", app.ext.seed_text)).clicked() {
                app.ext.seed_text = new_seed::random_seed();
                app.notify(trf!("Nouvelle seed : {}", "New seed: {}", app.ext.seed_text));
            }
        });
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.add_space(4.0);
        ui.label(RichText::new(tr!("Réglages d'OotrR", "OotrR settings")).font(st::text(11.0)).color(st::MUTED));
        if status { st::cut(ui, i18n::progress(&app.status), st::text(12.0), st::GOLD); }
        let label = if ap { tr!("Créer les fichiers", "Create the files") } else { tr!("Créer la seed", "Create the seed") };
        if st::wide_button_h(ui, label, !busy && warns.is_empty(), button_h).clicked() {
            if ap { ask_player(app, None); } else { create(app); }
        }
    });
}

fn small_btn(ui: &mut egui::Ui, label: &str) -> egui::Response { st::pill_pad(ui, st::Btn::Ghost, label, true, 28.0, 11.0, 11.0) }

// ------------------------------------------------------------------ settings code

const CODE_PREFIX: &str = "OOTR-";
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn b64(data: &[u8]) -> String {
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..=c.len() { s.push(B64[(n >> (18 - 6 * k)) as usize & 63] as char); }
    }
    s
}
fn unb64(s: &str) -> Option<Vec<u8>> {
    let vals: Vec<u32> = s.bytes().map(|b| B64.iter().position(|x| *x == b).map(|p| p as u32)).collect::<Option<_>>()?;
    let mut out = vec![];
    for c in vals.chunks(4) {
        if c.len() < 2 { return None; }
        let n = c.iter().enumerate().fold(0u32, |n, (k, v)| n | v << (18 - 6 * k));
        for k in 0..c.len() - 1 { out.push((n >> (16 - 8 * k)) as u8); }
    }
    Some(out)
}

/// What a code leaves out: the « Par défaut » card as it was in the first codes, so that they keep their meaning.
fn code_base() -> Map<String, Value> {
    let (mut v, _) = preset_pick(0);
    v.insert("fill_hardness".into(), json!("easy"));
    v
}

fn export_code(app: &App) -> String {
    code_of(app.ext.seed_preset, app.ext.seed_mode, &values(app), app.ext.seed_extras.unwrap_or_default(), &json!(app.ext.ap_balance))
}

/// The code of these settings (also written by the developer tool that looks for trial seeds).
pub fn code_of(preset: usize, mode: usize, v: &Map<String, Value>, x: Extras, balance: &Value) -> String {
    let dv = code_base();
    let diff: Map<String, Value> = v.iter().filter(|(k, x)| !ro::py_eq(x, dv.get(*k).unwrap_or(&Value::Null))).map(|(k, x)| (k.clone(), x.clone())).collect();
    let doc = json!({"p": preset, "m": mode, "v": diff,
        "x": [x.open_forest, x.skulltulas_day, x.skip_locked, x.skip_dialogues], "c": x.comfort_json(), "b": balance});
    let raw = serde_json::to_vec(&doc).unwrap_or_default();
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    let _ = std::io::Write::write_all(&mut z, &raw);
    format!("{CODE_PREFIX}{}", b64(&z.finish().unwrap_or_default()))
}

/// The settings held by a code, and the whole document.
pub fn settings_of(text: &str) -> anyhow::Result<(Map<String, Value>, Extras, Value)> {
    let body = text.trim().strip_prefix(CODE_PREFIX).ok_or_else(|| anyhow::anyhow!(trf!("il doit commencer par {CODE_PREFIX}", "it must start with {CODE_PREFIX}")))?;
    let z = unb64(body).ok_or_else(|| anyhow::anyhow!(trf!("caractères inattendus", "unexpected characters")))?;
    let mut raw = vec![];
    std::io::Read::read_to_end(&mut flate2::read::DeflateDecoder::new(&z[..]), &mut raw)?;
    let doc: Value = serde_json::from_slice(&raw)?;
    let mut v = code_base();
    if let Some(m) = doc.get("v").and_then(|x| x.as_object()) { for (k, x) in m { if ro::by_name(k).is_some() { v.insert(k.clone(), x.clone()); } } }
    let v = ro::validate(&v, false)?;
    let (_, mut ex) = preset_pick(0);
    if let Some(a) = doc.get("x").and_then(|x| x.as_array()) {
        let b = |i: usize| a.get(i).and_then(|x| x.as_bool()).unwrap_or(false);
        ex = Extras { open_forest: b(0), skulltulas_day: b(1), fast_chests: true, skip_locked: b(2), skip_dialogues: b(2), ..Default::default() };
    }
    ex.read_comfort(&doc["c"]);
    Ok((v, ex, doc))
}

fn import_code(app: &mut App, text: &str) -> anyhow::Result<()> {
    let (v, ex, doc) = settings_of(text)?;
    app.ext.seed_preset = doc.get("p").and_then(|x| x.as_u64()).unwrap_or(0).min(5) as usize;
    app.ext.seed_mode = doc.get("m").and_then(|x| x.as_u64()).unwrap_or(0).min(1) as usize;
    if let Some(b) = doc.get("b").and_then(|x| x.as_i64()) { app.ext.ap_balance = b.clamp(0, 99); }
    app.ext.seed_values = Some(v);
    app.ext.seed_extras = Some(ex);
    Ok(())
}

fn import_yaml(app: &mut App) {
    let Some(file) = rfd::FileDialog::new().set_title(tr!("Fichier YAML Archipelago", "Archipelago YAML file")).add_filter("YAML", &["yaml", "yml"]).pick_file() else { return };
    let text = match std::fs::read_to_string(&file) { Ok(t) => t, Err(e) => return app.error(trf!("Lecture impossible : {e}", "Could not read the file: {e}")) };
    match ro::from_ap_yaml(&text) {
        Ok((v, ignored)) => {
            let (_, mut ex) = preset_pick(0);
            if let Ok(doc) = serde_yaml::from_str::<serde_yaml::Value>(&text) {
                if let Some(n) = doc.get("name").and_then(|n| n.as_str()) { app.ext.ap_player = bridge::clean_player(n); }
                if let Some(sec) = doc.get(ro::AP_GAME) {
                    if let Some(b) = sec.get("progression_balancing").and_then(|b| b.as_i64()) { app.ext.ap_balance = b.clamp(0, 99); }
                    app.ext.ap_death_link = sec.get("death_link").is_some_and(|d| d.as_bool() == Some(true) || d.as_str() == Some("true"));
                    app.ext.seed_ap_lists.clear();
                    for (key, _, _) in AP_LISTS {
                        let Some(x) = sec.get(key) else { continue };
                        let text = if is_block(key) { if x.as_sequence().map(|a| !a.is_empty()).unwrap_or(false) { serde_yaml::to_string(x).unwrap_or_default() } else { String::new() } }
                            else if let Some(a) = x.as_sequence() { a.iter().filter_map(|i| i.as_str()).collect::<Vec<_>>().join("\n") }
                            else if let Some(m) = x.as_mapping() { m.iter().filter_map(|(k, n)| Some(format!("{}: {}", k.as_str()?, n.as_i64()?))).collect::<Vec<_>>().join("\n") }
                            else { String::new() };
                        if !text.trim().is_empty() { app.ext.seed_ap_lists.insert(key.into(), text.trim_end().to_string()); }
                    }
                    if let Some(f) = sec.get("open_forest") { ex.open_forest = f.as_bool().unwrap_or(false) || f.as_str().map(|s| s != "closed").unwrap_or(false); }
                }
            }
            app.ext.seed_values = Some(v);
            app.ext.seed_extras = Some(ex);
            app.ext.seed_mode = 1;
            if ignored.is_empty() { app.notify(tr!("Réglages du YAML repris.", "YAML settings loaded.")); }
            else { app.notify(trf!("Réglages du YAML repris. {} réglage(s) laissé(s) de côté : {}", "YAML settings loaded. {} setting(s) left out: {}", ignored.len(), ignored.join(" ; "))); }
        }
        Err(e) => app.error(trf!("Ce YAML n'est pas lisible : {e}", "This YAML cannot be read: {e}")),
    }
}

#[cfg(windows)]
fn read_clipboard() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 { return None; }
        let h = GetClipboardData(13);
        let mut out = None;
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let mut n = 0;
                while *p.add(n) != 0 { n += 1; }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out
    }
}
#[cfg(not(windows))]
fn read_clipboard() -> Option<String> { None }

// ------------------------------------------------------------------ creation

fn current_settings(app: &mut App, seed: &str) -> anyhow::Result<crate::randomizer::randomizer_core::Settings> {
    let mut ex = app.ext.seed_extras.unwrap_or_default();
    let mut v = values(app).clone();
    // The solo-only choices stay on the page, out of an Archipelago game.
    if app.ext.seed_mode == 1 { for k in ro::LOCAL_ONLY { v.remove(k); } }
    ex.fast_chests = v.get("fast_chests") == Some(&Value::Bool(true));
    new_seed::custom_settings(&v, seed, ex)
}

fn create(app: &mut App) {
    if app.busy() { return app.notify(tr!("Une opération est déjà en cours.", "Something is already running.")); }
    let seed = app.ext.seed_text.trim().to_string();
    let settings = match current_settings(app, &seed) { Ok(s) => s, Err(e) => return app.error(e) };
    let name = { let n = app.party_name.trim(); if n.is_empty() { format!("Seed {seed}") } else { n.to_string() } };
    install(app, settings, name, None, None);
}

/// The player name of the last Archipelago files made.
pub fn saved_player(app: &App) -> String { app.state.get(PLAYER_KEY).and_then(|v| v.as_str()).map(bridge::clean_player).unwrap_or_default() }

/// « Créer les fichiers »: the player name first, then the files. `refused`: the name just typed,
/// when Archipelago would not take it as it is.
fn ask_player(app: &mut App, refused: Option<String>) {
    if app.busy() { return app.notify(tr!("Une opération est déjà en cours.", "Something is already running.")); }
    // What would stop the files is said before asking anything.
    if app.active_library().is_none() || nup_path(app).is_none() { return prepare_archipelago(app); }
    let mut text = tr!("C'est le nom que verront les autres joueurs. Il doit être différent du leur. La page Archipelago le remplira toute seule.", "This is the name the other players will see. It must be different from theirs. The Archipelago page will fill it in on its own.").to_string();
    let value = match refused {
        Some(typed) => {
            text = trf!("« {typed} » ne passe pas : seulement des lettres, des chiffres, _ et -, {} caractères au plus.", "“{typed}” is not valid: only letters, digits, _ and -, {} characters at most.", bridge::MAX_PLAYER);
            bridge::clean_player(&typed)
        }
        None => app.ext.ap_player.clone(),
    };
    app.dialog = Some(super::app::Dialog::Prompt { title: tr!("Ton pseudo dans la partie", "Your name in the room").into(), text, value, on_ok: Some(Box::new(|app, typed| {
        if bridge::clean_player(&typed) != typed { return ask_player(app, Some(typed)); }
        app.write_state(PLAYER_KEY, Value::from(typed.clone()));
        app.ext.ap_player = typed;
        prepare_archipelago(app);
    })) });
}

/// Archipelago: the YAML of these settings and the apworld, in one folder for the host; the
/// game waits in Saves until the host's patch is added (Python prepare_archipelago).
fn prepare_archipelago(app: &mut App) {
    if app.busy() { return app.notify(tr!("Une opération est déjà en cours.", "Something is already running.")); }
    let Some(lib) = app.active_library() else { return app.error(tr!("Les parties Archipelago ont besoin des Parties : active-les dans la page Configuration.", "Archipelago needs Playthroughs: turn them on in the Setup page.")) };
    let Some(nup) = nup_path(app) else { return app.error(tr!("Le fichier du jeu (.nup) n'est pas trouvé. Choisis-le dans la page Configuration.", "The game file (.nup) was not found. Choose it in the Setup page.")) };
    let player = bridge::clean_player(&app.ext.ap_player);
    if player.is_empty() { return app.error(tr!("Entre ton nom de joueur : lettres, chiffres, _ ou -.", "Enter your player name: letters, digits, _ or -.")); }
    let settings = match current_settings(app, "archipelago") { Ok(s) => s, Err(e) => return app.error(e) };
    let text = match crate::archipelago::bridge::player_yaml(settings.full.as_ref().unwrap(), settings.open_forest, &player) { Ok(t) => t, Err(e) => return app.error(trf!("Ce réglage n'est pas pris en charge par Archipelago : {e}", "This setting is not supported by Archipelago: {e}")) };
    let text = format!("{text}  progression_balancing: {}\n  death_link: {}\n{}", app.ext.ap_balance, app.ext.ap_death_link, ap_list_lines(app));
    let name = { let n = app.party_name.trim(); if n.is_empty() { format!("Archipelago {player} {}", chrono::Local::now().format("%d-%m %H.%M")) } else { n.to_string() } };
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " _-.".contains(c) { c } else { '_' }).collect();
    let folder = crate::paths::app_dir().join("Archipelago games").join(safe);
    let comfort = app.ext.seed_extras.map(|x| json!({"day": x.skulltulas_day, "skip": x.skip_locked, "more": x.comfort_json()})).unwrap_or_default();
    let (p2, f2) = (player.clone(), folder.clone());
    let shown = name.clone();
    app.run_job(move |pr| {
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join(format!("{player}.yaml")), &text)?;
        pr.report("Fabrication de l'apworld OoT Remake depuis ton jeu…");
        let game = crate::game::gamefs::GameFs::open(&nup)?;
        let doubt = crate::archipelago::apworld::build_apworld(&game, &folder.join("oot_remake.apworld"), Some((settings.full.as_ref().unwrap(), settings.open_forest)), &|m| pr.report(m))?;
        Ok((lib.add_pending_archipelago(&name, &player, &folder)?, doubt))
    }, move |app, (entry, doubt)| {
        // These two stay out of the YAML: they are put back when the host's patch is added.
        if let Some(id) = entry.get("id").and_then(|v| v.as_str()) { app.write_state(&format!("ap_comfort_{id}"), comfort); }
        app.party_name.clear();
        app.ext.seed_mode = 1;
        app.show_page(Page::Saves);
        app.notify(trf!("Fichiers prêts : {p2}.yaml et oot_remake.apworld dans {}. Envoie-les à l'hôte (l'apworld va dans custom_worlds d'Archipelago).", "Files ready: {p2}.yaml and oot_remake.apworld in {}. Send them to the host (the apworld goes in Archipelago's custom_worlds).", f2.display()));
        super::smith::files_ready(app, &p2, &f2, doubt.is_some());
        if let Some(d) = doubt { app.error(trf!("Les fichiers sont créés, mais ces réglages risquent de bloquer la génération chez l'hôte. {d}", "The files are created, but these settings may block generation on the host's side. {d}")); }
        let _ = std::process::Command::new("explorer").arg(&f2).spawn();
    });
    super::smith::start_files(app, &shown);
}

pub fn nup_path(app: &App) -> Option<PathBuf> {
    let n = app.nup.trim();
    if !n.is_empty() && Path::new(n).is_file() { return Some(PathBuf::from(n)); }
    app.longshot.as_ref().and_then(|l| l.nup.clone()).filter(|p| p.is_file())
}

/// Generate `settings` and install the seed as a new party (or straight in the mods folder when
/// parties are off). `pending`: the Archipelago game waiting in Saves that this seed replaces.
/// `server`: the address of its Archipelago server, when the patch says it.
pub fn install(app: &mut App, settings: crate::randomizer::randomizer_core::Settings, name: String, pending: Option<String>, server: Option<String>) {
    let Some(nup) = nup_path(app) else { return app.error(tr!("Le fichier du jeu (.nup) n'est pas trouvé. Choisis-le dans la page Configuration.", "The game file (.nup) was not found. Choose it in the Setup page.")) };
    let mods = match validate_mod_directory(Path::new(&app.mods)) { Ok(m) => m, Err(_) => return app.error(tr!("Le dossier des mods de Longshot n'est pas trouvé. Vérifie la page Configuration.", "The Longshot mods folder was not found. Check the Setup page.")) };
    if let Err(e) = crate::randomizer::save_patch::ensure_closed() { return app.error(e); }
    let Some(lib) = app.active_library() else { return create_plain(app, nup, mods, settings, server) };
    match super::saves::ensure_party_destination(app, &lib, &mods) { Ok(true) => {}, Ok(false) => return, Err(e) => return app.error(e) }
    let saves = match super::saves::party_destination(app, &lib, &mods) { Ok(Some(s)) => s, Ok(None) => return, Err(e) => return app.error(e) };
    let (mods, saves) = match lib.preflight_generation(&name, &mods, &saves, &settings, false) { Ok(r) => r, Err(e) => return app.error(e) };
    let address = super::ext_seed::ap_address(app);
    let outgoing = if app.party_context.is_some() { Some(address.clone()) } else { None };
    let address = server.unwrap_or(address);
    let longshot_nup = app.longshot.as_ref().and_then(|l| l.nup.clone());
    super::saves::pause_party_services(app);
    let shown = name.clone();
    app.run_job(move |pr| {
        let staging = crate::paths::data_dir().join("party-generation").join(format!("g-{}", uuid::Uuid::new_v4().simple()));
        let result = (|| -> anyhow::Result<crate::parties::Party> {
            pr.report("Lecture du jeu…");
            let game = crate::game::gamefs::GameFs::open(&nup)?;
            let installed = staging.join(crate::randomizer::randomizer_core::TITLE).join(seed_folder_name(&settings)?);
            new_seed::generate(&game, &settings, &installed, &|m| pr.report(m))?;
            pr.report("Création de la partie…");
            let party = lib.create(&name, &installed, &mods, &saves, false, None, &address, false)?;
            pr.report("Installation de la partie…");
            let party = lib.activate(&party.id(), outgoing.as_deref())?;
            if let Some(id) = &pending { let _ = lib.remove_pending_archipelago(id); }
            let m = PathBuf::from(party.mods());
            if crate::longshot4::is_v4_mods_dir(&m) { pr.report("Mise à jour du profil Longshot…"); crate::longshot4::sync_profile(&m, longshot_nup.as_deref())?; }
            Ok(party)
        })();
        let _ = std::fs::remove_dir_all(&staging);
        result
    }, |app, party| {
        let name = party.name();
        super::saves::party_opened(app, party);
        reset_form(app);
        app.show_page(Page::Saves);
        app.notify(super::forge::installed_text(&name));
        super::forge::finished(app, super::forge::installed_text(&name));
    });
    super::forge::start(app, &shown);
}

/// Parties turned off: the seed goes straight into the mods folder (Python generate_plain).
fn create_plain(app: &mut App, nup: PathBuf, mods: PathBuf, settings: crate::randomizer::randomizer_core::Settings, server: Option<String>) {
    let longshot_nup = app.longshot.as_ref().and_then(|l| l.nup.clone());
    let shown = format!("Seed {}", settings.seed);
    app.run_job(move |pr| {
        let destination = mods.join(seed_folder_name(&settings)?);
        if destination.exists() { anyhow::bail!(trf!("Cette seed est déjà installée dans le dossier des mods.", "This seed is already installed in the mods folder.")); }
        let archive = crate::paths::data_dir().join("seeds-uninstalled");
        pr.report("Lecture du jeu…");
        let game = crate::game::gamefs::GameFs::open(&nup)?;
        new_seed::generate(&game, &settings, &destination, &|m| pr.report(m))?;
        crate::randomizer::mods_folder::archive_previous_seeds(&mods, &archive, Some(&crate::fsutil::name_of(&destination)))?;
        if crate::longshot4::is_v4_mods_dir(&mods) { crate::longshot4::sync_profile(&mods, longshot_nup.as_deref())?; }
        Ok(destination)
    }, move |app, destination: PathBuf| {
        app.ext.ap_slot.clear();
        if let Some(s) = server { app.ext.ap_server = s; }
        app.ext.artifact_manifest = Some(crate::randomizer::artifact::manifest_of(&destination));
        app.ext.artifact = Some(destination.clone());
        reset_form(app);
        app.notify(trf!("Seed installée dans {}. Commence une nouvelle sauvegarde.", "Seed installed in {}. Start a new save.", destination.display()));
        super::forge::finished(app, tr!("La seed est installée. Commence une nouvelle sauvegarde dans le jeu.", "The seed is installed. Start a new save in the game.").into());
    });
    super::forge::start(app, &shown);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_build_and_codes_roundtrip() {
        for i in 0..CARDS.len() {
            let (v, x) = preset_pick(i);
            if DECK[0].iter().any(|d| d.0 == i) { assert_eq!(closest_preset(&v), i); }
            assert_eq!(v["fast_chests"], json!(true), "preset {i}");
            assert!(warnings(&v).is_empty(), "preset {i}: {:?}", warnings(&v));
            new_seed::custom_settings(&v, "test", x).unwrap();
            let yaml = crate::archipelago::bridge::player_yaml(&v, x.open_forest, "Tester").unwrap();
            assert!(ro::LOCAL_ONLY.iter().all(|k| !yaml.lines().any(|l| l.trim_start().split(':').next() == Some(*k))), "unknown to the apworld");
        }
        assert!((0..6).all(|i| preset_pick(i).0["fill_hardness"] == json!(if matches!(i, 3 | 4) { "easy" } else { "medium" })));
        // The forest follows the mode, but a card keeps its own way out in solo.
        assert!((0..6).all(|i| forest_default(i, 1)) && !forest_default(0, 0) && !forest_default(1, 0));
        // A code of the first versions did not say « easy ».
        assert_eq!(code_base()["fill_hardness"], json!("easy"));
        // Settings that leave too few places are said before anything is generated.
        for (k, x) in [("shuffle_song_items", json!("dungeon")), ("shuffle_smallkeys", json!("dungeon")), ("shuffle_chests", json!(false))] {
            let mut v = preset_pick(0).0;
            v.insert(k.into(), x);
            assert_eq!(warnings(&v).len(), 1, "{k}");
        }
        // Every option the generator can vary has its row, except the two OotrR itself hides.
        let v = preset_pick(0).0;
        let seen: Vec<String> = (0..7).flat_map(|c| rows(c, false, &v, 0)).filter_map(|r| match r { Row::Opt(o) => Some(o.name.clone()), _ => None }).collect();
        for o in ro::options() {
            let n = if o.kind == "int" { o.supported_ints.len() } else { o.allowed().iter().filter(|x| o.supported(x)).count() };
            if n > 1 && !["progressive_order", "progressive_strict", "key_rings_list"].contains(&o.name.as_str()) { assert!(seen.contains(&o.name), "{} has no row", o.name); }
        }
        // Rows of each category, solo then Archipelago.
        assert_eq!((0..7).map(|c| rows(c, false, &v, 0).len()).collect::<Vec<_>>(), [6, 10, 4, 30, 4, 1, 8]);
        assert_eq!((0..TABS.len()).map(|c| rows(c, true, &v, 0).len()).collect::<Vec<_>>(), [2, 10, 3, 28, 4, 1, 8, 12, 1]);
        assert_eq!(parse_blocks("- name: a\n  item_pool: [Bow]").unwrap().len(), 1);
        assert!(parse_blocks("Bow: 1").is_err());
        let data = b"hello world, settings!";
        assert_eq!(unb64(&b64(data)).unwrap(), data);
        assert_eq!(parse_counts("Bombchus: 5\nBow").unwrap().len(), 2);
    }
}
