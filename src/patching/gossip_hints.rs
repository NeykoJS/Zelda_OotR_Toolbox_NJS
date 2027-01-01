//! Hints of the Gossip Stones when Link makes no progress (patching/gossip_hints.py, OotrR of
//! 13 December). The global sequence counts the minutes played and starts again at each step of
//! the seed; a stone then speaks of the first step not done. Texts in French and English.
use crate::catalog::hashing::murmur3;
use crate::catalog::souls::soul_actor;
use crate::catalog::tokens::applied_flag;
use crate::evfl::{parse_flow, CValue, Container, Flowchart};
use crate::formats::byml::{self, Node};
use crate::formats::msbt;
use crate::logic::rando_options as ro;
use crate::patching::flowedit::{b, container, entry, event_req, f, i, push_switch, s};
use crate::patching::item_build::{add_saved_flags, bump};
use crate::patching::progressive::{action, ainb_input, link, switch, system, WATCHER_GROUP};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const FLOW: &str = "Event/EventFlow/GossipStone.bfevfl.zs";
pub const MAIN_UPDATE: &str = "Sequence/MainUpdate.module.ainb";
const MESSAGES: &str = "EventFlowMsg/GossipStone.msbt";
const TICKS: &str = "RandoHint.StallTicks";
const ACTIVE: &str = "RandoHint.ActiveStep";
const STAGE: &str = "RandoHint.Stage";
const VOICE: &[u8] = b"\x0e\x00\x00\x03\x00\x02\x00\x01\x00\x0e\x00\x00\x02\x00\x02\x00P\x00\x0e\x03\x00\x00\x00\x03\x00\x0f\x00\x00";

const SINGLETON_IS_GET_FLAGS: &[(&str, &str)] = &[("Stone of Agony", "IsGet.Item_AgonyStone"), ("Fire Arrows", "IsGet.Item_Arrow_Fire"), ("Ice Arrows", "IsGet.Item_Arrow_Ice"), ("Light Arrows", "IsGet.Item_Arrow_Light"), ("Boomerang", "IsGet.Item_Boomerang"), ("Bottle", "IsGet.Item_Bottle"), ("Rutos Letter", "IsGet.Item_Bottle_Letter"), ("Bottle with Milk", "IsGet.Item_Bottle_Milk"), ("Dins Fire", "IsGet.Item_DinFire"), ("Double Defense", "IsGet.Item_FairyBless_DefenseDouble"), ("Farores Wind", "IsGet.Item_FaroreWind"), ("Lens of Truth", "IsGet.Armor_GlassTruth"), ("Megaton Hammer", "IsGet.Item_Hammer"), ("Iron Boots", "IsGet.Armor_Adult_HeavyBoot"), ("Hover Boots", "IsGet.Armor_Adult_HoverBoot"), ("Fire Medallion", "IsGet.Item_Medal_Fire"), ("Forest Medallion", "IsGet.Item_Medal_Forest"), ("Light Medallion", "IsGet.Item_Medal_Light"), ("Shadow Medallion", "IsGet.Item_Medal_Shadow"), ("Spirit Medallion", "IsGet.Item_Medal_Spirit"), ("Water Medallion", "IsGet.Item_Medal_Water"), ("Eponas Song", "IsGet.Item_Melody_EponaSong"), ("Bolero of Fire", "IsGet.Item_Melody_FireBolero"), ("Minuet of Forest", "IsGet.Item_Melody_ForestMinuet"), ("Prelude of Light", "IsGet.Item_Melody_LightPrelude"), ("Sarias Song", "IsGet.Item_Melody_SariaSong"), ("Nocturne of Shadow", "IsGet.Item_Melody_ShadowNocturne"), ("Requiem of Spirit", "IsGet.Item_Melody_SpiritRequiem"), ("Song of Storms", "IsGet.Item_Melody_StormSong"), ("Suns Song", "IsGet.Item_Melody_SunSong"), ("Song of Time", "IsGet.Item_Melody_TimeSong"), ("Serenade of Water", "IsGet.Item_Melody_WaterSerenade"), ("Zeldas Lullaby", "IsGet.Item_Melody_ZeldaLullaby"), ("Nayrus Love", "IsGet.Item_NayruLove"), ("Fairy Ocarina", "IsGet.Item_Ocarina_Fairy"), ("Ocarina of Time", "IsGet.Item_Ocarina_Time"), ("Mirror Shield", "IsGet.Weapon_Shield_Mirror"), ("Goron Ruby", "IsGet.Item_Stone_Fire"), ("Kokiri Emerald", "IsGet.Item_Stone_Forest"), ("Zora Sapphire", "IsGet.Item_Stone_Water"), ("Biggoron Sword", "IsGet.Weapon_Sword_Biggoron"), ("Kokiri Sword", "IsGet.Weapon_Sword_Kokiri"), ("Gerudo Membership Card", "IsGet.Item_Token_Gerudo"), ("Zeldas Letter", "IsGet.Item_ZeldaLetter"), ("Goron Tunic", "IsGet.Armor_Adult_Goron"), ("Zora Tunic", "IsGet.Armor_Adult_Zora"), ("Deku Shield", "IsGet.Weapon_Shield_Deku"), ("Hylian Shield", "IsGet.Weapon_Shield_Hylian")];
const SOURCE_PHRASES_EN: &[(&str, &str)] = &[("chest", "inside a treasure chest"), ("freestanding", "lying out in the open"), ("pots", "hidden inside a pot"), ("crates", "hidden inside a wooden crate"), ("rocks", "beneath a rock or boulder"), ("bushes", "hidden in the grass or bushes"), ("trees", "perched up in a tree"), ("beehives", "inside a beehive"), ("npc", "held by someone waiting to help"), ("quest", "granted through a quest or encounter"), ("shop", "for sale inside a shop"), ("scrub", "sold by a Business Scrub"), ("cow", "kept by a friendly cow"), ("song", "taught where a melody is shared"), ("fairy", "blessed at a Great Fairy Fountain"), ("boss", "guarded by a dungeon boss"), ("bossheart", "dropped by a dungeon boss"), ("skulltula", "carried by a Gold Skulltula"), ("gerudo_card", "earned by freeing the carpenters"), ("master_sword", "resting at the Pedestal of Time")];
const SOURCE_PHRASES_FR: &[(&str, &str)] = &[("chest", "dans un coffre au trésor"), ("freestanding", "posé bien en vue"), ("pots", "caché dans une jarre"), ("crates", "caché dans une caisse en bois"), ("rocks", "sous un rocher"), ("bushes", "caché dans les hautes herbes"), ("trees", "perché dans un arbre"), ("beehives", "dans une ruche"), ("npc", "détenu par quelqu'un prêt à aider"), ("quest", "offert lors d'une rencontre importante"), ("shop", "en vente dans une boutique"), ("scrub", "vendu par une peste marchande"), ("cow", "gardé par une vache amicale"), ("song", "enseigné là où résonne une mélodie"), ("fairy", "accordé par une Grande Fée"), ("boss", "gardé par un boss de donjon"), ("bossheart", "laissé par un boss de donjon"), ("skulltula", "porté par une Skulltula dorée"), ("gerudo_card", "obtenu en libérant les charpentiers"), ("master_sword", "au Piédestal du Temps")];
const TRIAL_MEDALLION_FLAGS: &[(&str, &str)] = &[("Forest", "IsGet.Item_Medal_Forest"), ("Fire", "IsGet.Item_Medal_Fire"), ("Water", "IsGet.Item_Medal_Water"), ("Shadow", "IsGet.Item_Medal_Shadow"), ("Spirit", "IsGet.Item_Medal_Spirit"), ("Light", "IsGet.Item_Medal_Light")];
const TRIAL_NAMES_FR: &[(&str, &str)] = &[("Forest", "de la Forêt"), ("Fire", "du Feu"), ("Water", "de l'Eau"), ("Shadow", "de l'Ombre"), ("Spirit", "de l'Esprit"), ("Light", "de la Lumière")];
const PROGRESSIVE_NEEDED_TIERS: &[(&str, &[&str])] = &[("Bow", &["IsGet.Weapon_Range_Bow"]), ("Bomb Bag", &["IsGet.Item_BombBag_Small"]), ("Slingshot", &["IsGet.Weapon_Range_SlingShot"]), ("Magic Meter", &["IsGet.Item_FairyBless_MP"]), ("Ocarina", &["IsGet.Item_Ocarina_Fairy"]), ("Progressive Hookshot", &["IsGet.Item_Hookshot", "IsGet.Item_Longshot"]), ("Progressive Strength Upgrade", &["IsGet.Armor_Child_Gauntlet_Goron", "IsGet.Armor_Adult_Gauntlet_Silver", "IsGet.Armor_Adult_Gauntlet_Gold"]), ("Progressive Scale", &["IsGet.Item_Scale_Silver", "IsGet.Item_Scale_Gold"]), ("Progressive Wallet", &["IsGet.Item_Wallet_Medium", "IsGet.Item_Wallet_Large"])];
const NON_PROGRESSION: &[&str] = &["Biggoron Sword", "Double Defense", "Heart Container", "Nayrus Love", "Piece of Heart", "Piece of Heart (Treasure Chest Game)"];

/// How much a stone tells (1: place, 2: exact check, 3: item too) and after how many minutes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config { pub stages: u32, pub minutes: u32 }

type Cond = (&'static str, String);
fn has(flag: &str) -> Cond { ("bool", flag.to_string()) }
fn exp(flag: &str) -> Cond { ("boolexp", flag.to_string()) }

pub struct Step {
    pub done: Cond, pub satisfied: Vec<String>, pub min_tokens: u32, pub prereqs: Vec<Cond>, pub any: Vec<Vec<Cond>>,
    pub en: [String; 3], pub fr: [String; 3],
}

fn look(t: &[(&'static str, &'static str)], k: &str) -> Option<&'static str> { t.iter().find(|x| x.0 == k).map(|x| x.1) }
fn st<'a>(v: &'a Value, k: &str) -> &'a str { v.get(k).and_then(|x| x.as_str()).unwrap_or("") }
fn three(t: [&str; 3]) -> [String; 3] { t.map(String::from) }

fn item_flag(item: &str, actor: &str) -> Option<String> {
    let folder = || crate::catalog::keys::item_folder(item).ok();
    if item.starts_with("Small Key Ring (") { return folder().map(|d| format!("RandoKeyRing.{d}")); }
    if item.starts_with("Boss Key (") { return folder().map(|d| format!("DungeonInfo.{d}.IsGetBossKey")); }
    if item.starts_with("Soul (") { return Some(format!("IsGet.{}", soul_actor(item))); }
    if item == "Master Sword" {
        let clean = ["Obj_Rando_", "Obj_RandoWater_", "Shop_Rando_"].iter().fold(actor, |a, p| a.strip_prefix(p).unwrap_or(a));
        return Some(if clean == "Item_Rando_MasterSword" { "IsGet.Item_Rando_MasterSword" } else { "IsGet.Weapon_Sword_Master" }.into());
    }
    look(SINGLETON_IS_GET_FLAGS, item).map(String::from)
}

fn stones(mode: &str) -> Vec<Cond> {
    match mode {
        "all" => vec![has("IsGet.Item_Stone_Forest"), has("IsGet.Item_Stone_Fire"), has("IsGet.Item_Stone_Water")],
        "vanilla" => vec![has("IsGet.Item_Stone_Fire"), has("IsGet.Item_Stone_Water")],
        _ => vec![],
    }
}

/// (story steps with a condition, meeting Zelda).
fn story_steps(o: &Map<String, Value>, open_forest: bool) -> (Vec<Step>, Vec<Step>) {
    let v = |k: &str| ro::stored_value(o, k);
    let is = |k: &str, x: &str| v(k).as_str() == Some(x);
    let on = |k: &str| v(k) == Value::Bool(true);
    let step = |done: Cond, prereqs: Vec<Cond>, any: Vec<Vec<Cond>>, en: [&str; 3], fr: [&str; 3]| Step { done, satisfied: vec![], min_tokens: 0, prereqs, any, en: three(en), fr: three(fr) };
    let (mut gated, mut castle) = (vec![], vec![]);
    if is("starting_age", "child") && !on("skip_child_zelda") {
        castle.push(step(exp("Goto_HyruleCastle_IsCompleted_Exp"), if open_forest { vec![] } else { vec![exp("Get_StoneOfForest_IsCompleted_Exp")] }, vec![],
            ["They say a fateful meeting awaits within Hyrule Castle...", "They say sneaking past the courtyard guards in Hyrule Castle leads to someone waiting to meet you...",
             "Sneak into Hyrule Castle Courtyard as a child and speak with Princess Zelda to advance the story."],
            ["On raconte qu’une rencontre décisive t’attend au Château d’Hyrule...", "On raconte qu’en déjouant les gardes de la cour du Château d’Hyrule, quelqu’un t’y attend...",
             "Entre dans la cour du Château d’Hyrule, enfant, et parle à la Princesse Zelda."]));
    }
    if is("open_kakariko", "closed") {
        gated.push(step(has("Npc_Hylia_Soldier_003_GateOpen"), vec![has("IsGet.Item_ZeldaLetter")], vec![],
            ["They say a guarded path in Kakariko Village awaits royal permission...", "They say the soldier watching the Death Mountain gate in Kakariko Village is waiting to read an official letter...",
             "Show Zelda's Letter to the gate guard at the top of Kakariko Village to open Death Mountain Trail."],
            ["On raconte qu’un passage gardé au Village Cocorico attend un laissez-passer royal...", "On raconte que le soldat qui garde l’accès au Mont du Péril, au Village Cocorico, attend une lettre officielle...",
             "Montre la Lettre de Zelda au garde en haut du Village Cocorico pour ouvrir le Chemin du Péril."]));
    }
    if is("zora_fountain", "closed") {
        gated.push(step(has("HavePlayedEvent.Dm_Zora_0010"), vec![has("IsGet.Item_Bottle_Letter")], vec![],
            ["They say someone of royal stature in Zora's Domain is anxious for news...", "They say King Zora on his throne in Zora's Domain will step aside once shown word of Princess Ruto...",
             "Present Ruto's Letter to King Zora in Zora's Domain to open the way to Zora's Fountain."],
            ["On raconte qu’un souverain au Domaine Zora attend des nouvelles...", "On raconte que le Roi Zora s’écartera de son trône si on lui montre un message de la Princesse Ruto...",
             "Montre la Lettre de Ruto au Roi Zora, au Domaine Zora, pour ouvrir la Fontaine Zora."]));
    }
    let mut escape = vec![exp("Goto_HyruleCastle_IsCompleted_Exp")];
    escape.extend(stones(ro::escape_requirement(o).as_str().unwrap_or("all")));
    gated.push(step(has("HavePlayedEvent.Dm_HrlField_0040"), escape, vec![],
        ["They say urgency stirs near the approach to Hyrule Castle in Hyrule Field...", "They say approaching the Hyrule Castle drawbridge with the Spiritual Stones triggers a fateful escape...",
         "Cross toward the Hyrule Castle drawbridge from Hyrule Field with your Spiritual Stones to trigger Zelda's escape."],
        ["On raconte que le destin s’agite aux abords du Château d’Hyrule, dans la Plaine...", "On raconte qu’approcher du pont-levis avec les Pierres Ancestrales déclenche une fuite décisive...",
         "Approche du pont-levis depuis la Plaine d’Hyrule avec tes Pierres Ancestrales pour déclencher la fuite de Zelda."]));
    if is("starting_age", "child") && !on("open_door_of_time") {
        let mut p = vec![has("IsGet.Item_Melody_TimeSong")];
        p.extend(stones(v("door_of_time_requirement").as_str().unwrap_or("song")));
        gated.push(step(exp("DoorOfTime_IsAfter_Step05_Exp"), p, vec![vec![has("IsGet.Item_Ocarina_Fairy"), has("IsGet.Item_Ocarina_Time")]],
            ["They say a sacred melody awaits within the Temple of Time...", "They say standing before the altar in the Temple of Time and playing an ancient song parts the stone door...",
             "Stand at the altar inside the Temple of Time and play the Song of Time to open the Door of Time."],
            ["On raconte qu’une mélodie sacrée est attendue dans le Temple du Temps...", "On raconte qu’un chant ancien joué devant l’autel du Temple du Temps ouvre la porte de pierre...",
             "Joue le Chant du Temps devant l’autel du Temple du Temps pour ouvrir la Porte du Temps."]));
    }
    let medals: Vec<Cond> = TRIAL_MEDALLION_FLAGS.iter().map(|x| has(x.1)).collect();
    let mut base = match v("bridge").as_str() {
        Some("vanilla") => vec![has("IsGet.Item_Medal_Shadow"), has("IsGet.Item_Medal_Spirit")],
        Some("dungeons") => medals.into_iter().chain(stones("all")).collect(),
        _ => medals,
    };
    base.extend([has("IsGet.Weapon_Range_Bow"), has("IsGet.Item_Arrow_Light")]);
    for trial in ["Forest", "Fire", "Water", "Shadow", "Spirit", "Light"].iter().take(v("trials").as_i64().unwrap_or(6).max(0) as usize) {
        let mut p = base.clone();
        if on("medallion_locked_trials") {
            let medal = TRIAL_MEDALLION_FLAGS.iter().find(|x| x.0 == *trial).unwrap().1;
            if !p.iter().any(|c| c.1 == medal) { p.push(has(medal)); }
        }
        if *trial == "Light" { p.push(has("IsGet.Armor_Adult_Gauntlet_Gold")); }
        let fr = look(TRIAL_NAMES_FR, trial).unwrap_or(trial);
        gated.push(step(has(&format!("InsideGanonCastle_Dungeon_BarrierRemove_{trial}")), p, vec![vec![has("IsGet.Item_FairyBless_MP"), has("IsGet.Item_FairyBless_MPDouble")]],
            ["They say a dark seal still lingers inside Ganon's Castle...", &format!("They say the {trial} Trial chamber inside Ganon's Castle still binds the central tower barrier..."),
             &format!("Complete the {trial} Trial inside Ganon's Castle and shoot its core with a Light Arrow to dispel the barrier.")],
            ["On raconte qu’un sceau ténébreux subsiste dans le Château de Ganon...", &format!("On raconte que l’épreuve {fr}, dans le Château de Ganon, maintient encore la barrière centrale..."),
             &format!("Termine l’épreuve {fr} dans le Château de Ganon et tire une Flèche de Lumière sur son noyau.")]));
    }
    (gated, castle)
}

/// The steps of the seed, in order. `patch`: the Archipelago placements; there, only this
/// player's own progression items found in this game are told.
pub fn plan_steps(plan: &Value, options: &Map<String, Value>, open_forest: bool, patch: Option<&Value>) -> Vec<Step> {
    let list = |k: &str| plan[k].as_array().cloned().unwrap_or_default();
    let checks: HashMap<String, Value> = list("checks").into_iter().map(|c| (st(&c, "id").to_string(), c)).collect();
    let rows = list("spoiler");
    let item_of = |r: &Value| match st(r, "ap_item") { "" => st(r, "item").to_string(), x => x.to_string() };
    let ice = ro::stored_value(options, "blue_fire_arrows") == Value::Bool(true);
    let useless = |x: &str| NON_PROGRESSION.contains(&x) || (x == "Ice Arrows" && !ice);
    let through: HashSet<(i64, String)> = list("playthrough").iter().flat_map(|p| {
        let n = p["sphere"].as_i64().unwrap_or(0);
        p["items"].as_array().cloned().unwrap_or_default().into_iter().map(move |x| (n, x.as_str().unwrap_or("").to_string()))
    }).collect();
    let filler = ["Rupee", "Bombs (", "Arrows (", "Deku ", "Ice Trap", "Fake "];
    let tokens_needed = [10u32, 20, 30, 40, 50].into_iter().filter(|n| rows.iter().any(|r| st(r, "id") == format!("npc#Kak {n} Gold Skulltula Reward") && {
        let x = item_of(r);
        !x.is_empty() && !useless(&x) && !filler.iter().any(|p| x.starts_with(p))
    })).max().unwrap_or(0);
    let mut found: Vec<(i64, String, String, &Value)> = rows.iter().filter_map(|r| {
        let (sphere, gid, item, loc) = (r["sphere"].as_i64()?, st(r, "id"), item_of(r), st(r, "location"));
        if useless(&item) { return None; }
        let wanted = match patch {
            Some(p) => { let x = &p["placements"][gid]; x["own"] == Value::Bool(true) && x["progression"] == Value::Bool(true) }
            None => through.is_empty() || through.contains(&(sphere, format!("{loc} : {item}"))),
        };
        wanted.then(|| (sphere, loc.to_string(), gid.to_string(), r))
    }).collect();
    found.sort_by(|a, b| (a.0, &a.1, &a.2).cmp(&(b.0, &b.1, &b.2)));
    let progressive = &plan["progressive"]["tokens"];
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut items: Vec<(i64, Step)> = vec![];
    for (sphere, loc, gid, r) in found {
        let item = item_of(r);
        let actor = match st(r, "reward_actor") { "" => st(r, "actor"), x => x };
        let mut flags: Vec<String> = vec![];
        let mut min_tokens = 0;
        let kind = if item.starts_with("Bombchus (") { "Bombchus" } else if item == "Bottle with Milk" { "Bottle" } else { &item }.to_string();
        let n = counts.entry(kind.clone()).or_default();
        if let Some((_, tiers)) = PROGRESSIVE_NEEDED_TIERS.iter().find(|t| t.0 == item) {
            let Some(t) = tiers.get(*n) else { continue };
            flags.push(t.to_string());
            if item == "Ocarina" { flags.push("IsGet.Item_Ocarina_Time".into()); }
        } else if kind == "Bottle" || kind == "Bombchus" {
            if *n > 0 { continue; }
            if kind == "Bottle" { flags.extend(["IsGet.Item_Bottle".to_string(), "IsGet.Item_Bottle_Milk".into()]); }
        } else if item == "Gold Skulltula Token" {
            if *n as u32 >= tokens_needed { continue; }
            min_tokens = *n as u32 + 1;
        }
        *n += 1;
        let done = if let Some(t) = plan["matches"][&gid]["tracking_flag"].as_str().filter(|x| !x.is_empty()) { t.to_string() }
            else if let Some(t) = flags.first() { t.clone() }
            else {
                let own = progressive[&gid].as_str().map(applied_flag).or_else(|| item_flag(&item, actor));
                match own { Some(t) if seen.insert(t.clone()) => t, _ => continue }
            };
        flags.retain(|x| *x != done);
        let check = checks.get(&gid);
        let region = check.map(|c| st(c, "region")).filter(|x| !x.is_empty()).unwrap_or("Hyrule");
        let source = match st(r, "source") { "" => "chest", x => x };
        let nice = crate::randomizer::finish::reward_label(&item, actor);
        let fr_zone = check.map(|c| crate::gui::labels::zone_fr(st(c, "zone"))).unwrap_or_else(|| "Hyrule".into());
        let fr_loc = format!("« {} » ({fr_zone})", crate::gui::labels::check_fr(check.map(|c| st(c, "name")).unwrap_or(&loc)));
        let fr_item = crate::gui::labels::item_fr(&nice);
        items.push((sphere, Step { done: ("bool", done), satisfied: flags, min_tokens, prereqs: vec![], any: vec![],
            en: [format!("They say something vital to your quest rests in {region}, {}...", look(SOURCE_PHRASES_EN, source).unwrap_or("hidden nearby")),
                format!("They say a key to your destiny awaits at {loc}..."), format!("They say {nice} can be found at {loc}.")],
            fr: [format!("On raconte qu’un trésor essentiel repose ici : {fr_zone}, {}...", look(SOURCE_PHRASES_FR, source).unwrap_or("caché dans les environs")),
                format!("On raconte qu’une clé de ton destin t’attend ici : {fr_loc}..."), format!("On raconte ceci : {fr_item}, à trouver ici : {fr_loc}.")] }));
    }
    let (mut steps, castle) = story_steps(options, open_forest);
    let (first, later): (Vec<_>, Vec<_>) = items.into_iter().partition(|x| x.0 == 0);
    steps.extend(first.into_iter().map(|x| x.1));
    steps.extend(castle);
    steps.extend(later.into_iter().map(|x| x.1));
    steps
}

fn seen_flag(index: usize) -> String { format!("RandoHint.Seen.{index}") }

/// Saved values of the hints in the game's data list; every flag read must exist there.
pub fn register(raw: &[u8], steps: &[Step]) -> Result<Vec<u8>> {
    let flags: BTreeMap<String, bool> = (1..=steps.len()).map(|n| (seen_flag(n), false)).collect();
    let mut doc = byml::load(&add_saved_flags(raw, &flags)?)?;
    let known = crate::patching::chart::all_hashes(&doc);
    for step in steps {
        for name in step.satisfied.iter().chain([&step.done.1]).chain(step.prereqs.iter().chain(step.any.iter().flatten()).map(|c| &c.1)) {
            if !known.contains(&(murmur3(name) as u64)) { bail!("Gossip hints: unknown game flag {name}"); }
        }
    }
    for (kind, name, zero) in [("Int", ACTIVE, Node::Int(0)), ("Int", STAGE, Node::Int(0)), ("Float", TICKS, Node::Float(0.0))] {
        let key = murmur3(name);
        if known.contains(&(key as u64)) { bail!("Gossip hints already applied."); }
        let list = doc.root.get_mut("Data").and_then(|d| d.get_mut(kind)).and_then(|a| a.as_arr_mut()).ok_or_else(|| anyhow!("GameData {kind}"))?;
        let mut e = list.iter().find(|e| e.get("SaveFileIndex").and_then(|v| v.as_i64()) == Some(0) && e.get("ResetTypeValue").and_then(|v| v.as_i64()) == Some(8))
            .cloned().ok_or_else(|| anyhow!("no saved {kind} template"))?;
        e.set("Hash", Node::U32(key));
        e.set("DefaultValue", zero);
        list.push(e);
    }
    let meta = doc.root.get_mut("MetaData").ok_or_else(|| anyhow!("MetaData"))?;
    for (k, at) in [("SaveDataSize", Some(0)), ("SaveDataOffsetPos", Some(0)), ("AllDataSaveSize", None), ("AllDataSaveOffset", None)] { bump(meta, k, at, 24)?; }
    Ok(byml::dump(&doc))
}

fn wrap(text: &str) -> String {
    let mut out: Vec<String> = vec![];
    for line in text.split('\n') {
        let mut cur = String::new();
        for w in line.split_whitespace() {
            if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > 54 { out.push(std::mem::take(&mut cur)); }
            if !cur.is_empty() { cur.push(' '); }
            cur.push_str(w);
        }
        out.push(cur);
    }
    out.join("\n")
}

fn messages(steps: &[Step], cfg: Config, french: bool) -> Vec<(String, String)> {
    let (m, half) = (cfg.minutes, (cfg.minutes / 2).max(1));
    let pick = |fr: String, en: String| if french { fr } else { en };
    let mut out = vec![
        ("RandoHint_NotYet".to_string(), wrap(&pick(format!("L’esprit de la pierre sommeille encore...\nReviens si ta quête n’avance plus pendant {m} minutes."), format!("The stone's vision has not yet awakened...\nReturn once your journey stalls for {m} minutes.")))),
        ("RandoHint_AllClear".to_string(), wrap(&pick("On raconte que le héros possède déjà tout ce qu’il faut\npour accomplir son destin et affronter Ganon...".into(), "They say the hero already holds everything needed\nto fulfill destiny and confront the King of Evil...".into()))),
    ];
    for (n, step) in steps.iter().enumerate() {
        let t = if french { &step.fr } else { &step.en };
        for k in 0..cfg.stages as usize {
            let more = match k {
                0 if cfg.stages >= 2 => pick(format!("\n(Plus précis après {half} min sans progrès.)"), format!("\n(Clearer vision if still stuck for {half}m.)")),
                1 if cfg.stages >= 3 => pick(format!("\n(Révélation complète après {half} min.)"), format!("\n(Full reveal if still stuck for {half}m.)")),
                _ => String::new(),
            };
            out.push((format!("RandoHint_S{}_{}", n + 1, k + 1), wrap(&t[k]) + &more));
        }
    }
    out.sort();
    out
}

/// The stones' lines in a message archive (`Mals/<language>.…`).
pub fn patch_messages(raw: &[u8], language: &str, steps: &[Step], cfg: Config) -> Result<Vec<u8>> {
    let mut files = byml::sarc(raw)?;
    let file = files.iter_mut().find(|x| x.0 == MESSAGES).ok_or_else(|| anyhow!("Gossip Stone messages missing: {language}"))?;
    let mut msg = msbt::load(&file.1)?;
    for (label, text) in messages(steps, cfg, language.ends_with("fr")) {
        let mut body = VOICE.to_vec();
        body.extend_from_slice(text.as_bytes());
        body.push(0);
        if msg.index(&label).is_none() { msg.add(&label, "x")?; }
        msg.set_text(&label, body)?;
    }
    file.1 = msbt::dump(&msg);
    Ok(byml::build_sarc(&files, 8))
}

fn talk(label: &str) -> Container {
    container(&[("IsWaitEnd", b(true)), ("IsCloseDialog", b(true)), ("EndDialogOption", i(0)), ("IsAnimeDriven", b(false)), ("IsPlayASAllSlot", b(false)),
        ("ChoiceNumber", i(0)), ("ChoiceLabel1", i(0)), ("ChoiceLabel2", i(0)), ("ChoiceLabel3", i(0)), ("ChoiceLabel4", i(0)), ("ChoiceDefaultNo", i(0)),
        ("ChoiceCancelNo", i(0)), ("IsNotBecomeSpeaker", b(false)), ("ChangeMstxtForActor", b(false)), ("IsAnonymous", b(false)), ("NotPlayLipSyncAnim", b(false)),
        ("IsNotOpenIfSkipedMostRecent", b(false)), ("MessageId", s(&format!("EventFlowMsg/GossipStone:{label}"))), ("IsOverrideStyle", b(true)),
        ("OverrideStyle", i(8)), ("ASName", s("TalkMonolog")), ("MaintainPerformanceState", i(0))])
}

fn condition(fc: &mut Flowchart, name: &str, c: &Cond, t: usize, f: usize) -> Result<usize> {
    let mut p = container(&[("GameDataName", s(&c.1))]);
    if c.0 == "bool" { p.set("Index", i(-1)); }
    switch(fc, name, "GameDataActor", if c.0 == "bool" { "EventQueryIsGameDataBool" } else { "EventQueryIsGameDataBoolExp" }, p, Some(t), Some(f))
}
/// A number compared with `value`: below, or equal and above.
fn compare(fc: &mut Flowchart, name: &str, flag: &str, value: CValue, below: usize, equal: usize, above: usize) -> Result<usize> {
    let a = system(fc, "GameDataActor")?;
    let q = if matches!(value, CValue::Float(_)) { "EventQueryIsGameDataFloat" } else { "EventQueryIsGameDataInt" };
    Ok(push_switch(fc, name, a, q, Some(container(&[("GameDataName", s(flag)), ("Index", i(-1)), ("Value", value)])), vec![(0, below), (1, equal), (2, above)]))
}

/// The stone's flow: the first step not done, at the stage its timer allows.
pub fn patch_flow(raw: &[u8], steps: &[Step], cfg: Config) -> Result<Vec<u8>> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let talk_entry = entry(fc, "Talk").ok_or_else(|| anyhow!("Unexpected GossipStone event flow."))?;
    let (init, rumor) = (event_req(fc, "Event6")?, event_req(fc, "Event90")?);
    if fc.events.iter().any(|e| e.name.starts_with("RandoHint_")) { bail!("Gossip hints already applied."); }
    let say = |fc: &mut Flowchart, name: &str, label: &str| action(fc, name, "Npc_EventStarter", "EventTalk", talk(label));
    let sleeping = say(fc, "RandoHint_TalkNotYet", "RandoHint_NotYet")?;
    // With the Mask of Truth, a stone not ready yet tells its usual rumour.
    let not_ready = switch(fc, "RandoHint_CheckMaskVanillaFallback", "Player_Event", "EventQueryPlayerIsEquipArmor",
        container(&[("ArmorName", s("Armor_Child_Mask_Truth")), ("ArmorSlot", i(0))]), Some(rumor), Some(sleeping))?;
    let mut next = say(fc, "RandoHint_TalkAllClear", "RandoHint_AllClear")?;
    let first = cfg.minutes as f32 * 1800.0;
    let set_int = |fc: &mut Flowchart, name: String, flag: &str, v: usize, to: usize| -> Result<usize> {
        let e = action(fc, &name, "GameDataActor", "EventTriggerSetGameDataInt", container(&[("GameDataName", s(flag)), ("Index", i(-1)), ("Value", i(v as i32))]))?;
        link(fc, e, Some(to));
        Ok(e)
    };
    for (at, step) in steps.iter().enumerate().rev() {
        let n = at + 1;
        let id = |x: &str| format!("RandoHint_S{n}_{x}");
        // (the line, what unlocks it) per stage
        let mut stages = vec![];
        for k in 1..=cfg.stages as usize {
            let line = say(fc, &id(&format!("Talk{k}")), &id(&k.to_string()))?;
            let reset = action(fc, &id(&format!("Reset{k}")), "GameDataActor", "EventTriggerSetGameDataFloat", container(&[("GameDataName", s(TICKS)), ("Index", i(-1)), ("Value", f(0.0))]))?;
            link(fc, reset, Some(line));
            stages.push((line, set_int(fc, id(&format!("SetStage{k}")), STAGE, k, reset)?));
        }
        let active = set_int(fc, id("SetActive"), ACTIVE, n, stages[0].1)?;
        let fresh = compare(fc, &id("CheckFirstTimer"), TICKS, f(first), not_ready, active, active)?;
        let mut follow = |fc: &mut Flowchart, k: usize| compare(fc, &id(&format!("CheckFollow{k}")), TICKS, f(first * 0.5), stages[k - 2].0, stages[k - 1].1, stages[k - 1].1);
        let again = match cfg.stages {
            1 => stages[0].0,
            2 => { let a = follow(fc, 2)?; compare(fc, &id("CheckStage"), STAGE, i(2), a, stages[1].0, stages[1].0)? }
            _ => { let (a, b) = (follow(fc, 2)?, follow(fc, 3)?); compare(fc, &id("CheckStage"), STAGE, i(2), a, b, stages[2].0)? }
        };
        let mut target = compare(fc, &id("CheckActive"), ACTIVE, i(n as i32), fresh, again, fresh)?;
        for (g, group) in step.any.iter().rev().enumerate() {
            let mut chain = next;
            for (k, c) in group.iter().rev().enumerate() { chain = condition(fc, &id(&format!("Any{g}_{k}")), c, target, chain)?; }
            target = chain;
        }
        for (k, c) in step.prereqs.iter().rev().enumerate() { target = condition(fc, &id(&format!("Pre{k}")), c, target, next)?; }
        if step.min_tokens > 0 { target = compare(fc, &id("TokCnt"), "PouchData.Item_Token_Gold.StockNum", i(step.min_tokens as i32), target, next, next)?; }
        for (k, flag) in step.satisfied.iter().rev().enumerate() { target = condition(fc, &id(&format!("Sat{k}")), &has(flag), next, target)?; }
        next = condition(fc, &id("Done"), &step.done, next, target)?;
    }
    if !fc.events[init].set_nxt(Some(next)) { bail!("Unexpected GossipStone event flow."); }
    fc.entry_points[talk_entry].main_event = Some(init);
    let out = flow.write()?;
    parse_flow(&out)?;
    Ok(out)
}

/// The global sequence: minutes really played, back to zero at each step done.
pub fn patch_main_update(raw: &[u8], steps: &[Step]) -> Result<Vec<u8>> {
    let mut doc = crate::ainb::load_dict(raw)?;
    let mut nodes = doc["Nodes"].as_array().cloned().unwrap_or_default();
    let root = nodes.first().cloned().unwrap_or_default();
    if root["Node Type"] != "Element_Simultaneous" || !root["Flags"].as_array().map(|f| f.iter().any(|x| x == "Is Root Node")).unwrap_or(false) { bail!("Unexpected MainUpdate root."); }
    let model = |k: &str, v: &str| nodes.iter().find(|n| n[k] == v).cloned().ok_or_else(|| anyhow!("MainUpdate without {v}"));
    let dummy = model("Name", "SeqExecuteGenericDummyAction")?;
    let selector_model = model("Node Type", "Element_BoolSelector")?;
    let guid = |n: usize| format!("0a9a9d00-0000-4000-8000-{n:012x}");
    let user = |n: usize, name: &str, inputs: Value, output: Option<(&str, &str)>, queries: Value, plugs: Value| -> Value {
        let (flags, outputs, props) = match output {
            Some((kind, out)) => (json!(["Is Query"]), json!({kind: [{"Name": out, "Is Output": true}]}), "OutputOnlyOnEnter"),
            None => (json!([]), json!({}), "ExecuteEveryFrame"),
        };
        let props = if name == "SeqExecuteAddNonStructGameDataFloat" { json!({}) } else { json!({"Bool": [{"Name": props, "Default Value": false, "Flags": []}]}) };
        json!({"Node Type": "UserDefined", "Node Index": n, "Name": name, "GUID": guid(n), "Flags": flags, "Queries": queries, "Attachments": [],
            "Properties": props, "Parameters": {"Inputs": inputs, "Outputs": outputs}, "XLink Actions": [], "Plugs": plugs})
    };
    let copy = |of: &Value, n: usize| { let mut x = of.clone(); x["Node Index"] = json!(n); x["GUID"] = json!(guid(n)); x };
    let index = || json!([ainb_input("GameDataIndex", json!(-1), true)]);
    let named = |flag: &str| json!([ainb_input("GameDataFullName", json!(flag), false)]);
    let child = |n: usize| json!({"Node Index": n, "Name": ""});
    let attach = |nodes: &mut Vec<Value>, to: usize, n: usize| { if let Some(a) = nodes[to]["Plugs"]["Child"].as_array_mut() { a.push(child(n)); } };
    let selector = |n: usize, q: usize, t: usize, f: usize| {
        let mut x = copy(&selector_model, n);
        x["Queries"] = json!([q]);
        x["Flags"] = Value::Array(selector_model["Flags"].as_array().into_iter().flatten().filter(|x| *x != "Is Root Node").cloned().collect());
        x["Parameters"] = json!({"Inputs": {"Bool": [{"Name": "Input", "Default Value": false, "Node Index": q, "Output Index": 0, "Flags": []}]}, "Outputs": {}});
        x["Plugs"] = json!({"Generic": [{"Node Index": q, "Name": "Input", "Unknown 1": 0, "Unknown 2": 0}], "Child": [{"Node Index": t, "Name": "True"}, {"Node Index": f, "Name": "False"}]});
        x
    };
    let bool_query = |n: usize, flag: &str| user(n, "SeqQueryGetNonStructGameDataBool", json!({"Int": index(), "Bool": [ainb_input("IsDirect", json!(true), false)], "String": named(flag)}), Some(("Bool", "Value")), json!([]), json!({}));

    let at = nodes.len();
    let (rate, cur, select, add, idle) = (at, at + 1, at + 2, at + 3, at + 4);
    let no_flags = |name: &str, v: Value| json!({"Name": name, "Default Value": v, "Flags": []});
    nodes.push(user(rate, "SeqQueryGetGameFrameStepRate", json!({}), Some(("Float", "GameFrameStepRate")), json!([]), json!({})));
    nodes.push(user(cur, "SeqQueryGetNonStructGameDataFloat", json!({"Int": index(), "Bool": [ainb_input("IsDirect", json!(false), true)], "String": named(TICKS)}), Some(("Float", "Value")), json!([]), json!({})));
    nodes.push(json!({"Node Type": "Element_F32Selector", "Node Index": select, "Name": "", "GUID": guid(select), "Flags": [], "Queries": [cur], "Attachments": [],
        "Properties": {"Int": [no_flags("CalculateTiming", json!(0)), no_flags("PlugJudgeType", json!(0))], "Bool": [no_flags("ChildFrameSync", json!(false)), no_flags("IsNoSelectWhenChildBusy", json!(false))],
            "Float": [no_flags("InputValue", json!(0.0))]},
        "Parameters": {"Inputs": {"Float": [{"Name": "Input", "Default Value": 0.0, "Node Index": cur, "Output Index": 0, "Flags": []}]}, "Outputs": {}},
        "XLink Actions": [], "Plugs": {"Generic": [{"Node Index": cur, "Name": "Input", "Unknown 1": 0, "Unknown 2": 0.0}],
            "Child": [{"Node Index": add, "Name": "", "Condition Min": 0.0, "Condition Max": 500000.0}, {"Node Index": idle, "Name": "", "Is Default": true}]}}));
    nodes.push(user(add, "SeqExecuteAddNonStructGameDataFloat", json!({"Int": index(), "Float": [{"Name": "Value", "Default Value": 0.0, "Node Index": rate, "Output Index": 0, "Flags": []}], "String": named(TICKS)}),
        None, json!([rate]), json!({"Generic": [{"Node Index": rate, "Name": "Value"}]})));
    nodes.push(copy(&dummy, idle));
    attach(&mut nodes, 0, select);

    let mut group = 0;
    for (k, step) in steps.iter().enumerate() {
        if k % WATCHER_GROUP == 0 {
            group = nodes.len();
            let mut g = copy(&root, group);
            g["Flags"] = json!([]);
            g["Plugs"] = json!({"Child": []});
            nodes.push(g);
            attach(&mut nodes, 0, group);
        }
        let n = nodes.len();
        let seen = seen_flag(k + 1);
        let done = if step.done.0 == "bool" { bool_query(n, &step.done.1) } else {
            user(n, "SeqQueryGetNonStructGameDataBoolExp", json!({"Int": index(), "Bool": [ainb_input("IsDirect", json!(false), true)], "String": named(&step.done.1)}), Some(("Bool", "Value")), json!([]), json!({}))
        };
        let mut both = copy(&root, n + 4);
        both["Flags"] = json!([]);
        both["Plugs"] = json!({"Child": [child(n + 5), child(n + 6)]});
        let set = user(n + 5, "SeqOneShotSetNonStructGameDataBool", json!({"Int": index(), "Bool": [ainb_input("Value", json!(true), false)], "String": named(&seen)}), None, json!([]), json!({}));
        let clear = user(n + 6, "SeqOneShotSetNonStructGameDataFloat", json!({"Int": index(), "Float": [ainb_input("Value", json!(0.0), true)], "String": named(TICKS)}), None, json!([]), json!({}));
        let block = [done, selector(n + 1, n, n + 3, n + 7), bool_query(n + 2, &seen), selector(n + 3, n + 2, n + 8, n + 4), both, set, clear, copy(&dummy, n + 7), copy(&dummy, n + 8)];
        nodes.extend(block);
        attach(&mut nodes, group, n + 1);
    }
    doc["Nodes"] = Value::Array(nodes);
    crate::ainb::dict_to_binary(&doc)
}
