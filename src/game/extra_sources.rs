//! Non-chest reward sources of the complete randomizer (game/extra_sources.py).
use crate::catalog::{dungeons, songs};
use crate::evfl::{CValue, EventData, EventFlow};
use crate::game::gamefs::GameFs;
use crate::game::item_forms;
use crate::game::remake_world::{self as rw, actor_item, folder_areas, inaccessible_child_actor, map_age, Groups, Maps};
use crate::logic::rules::Logic;
use crate::logic::world::World;
use crate::pyv::{dict_of, gs, int_of, list_of, num};
use anyhow::Result;
use indexmap::IndexMap;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub type Entries = IndexMap<String, Value>;

pub const GIVE_PARAMS: &[&str] = &["ActorName", "ReveiveItem", "ReceiveItem", "TakenRewardActor", "Actor"];
pub const ENVIRONMENT: &[&str] = &["pots", "bushes", "rocks", "crates", "beehives", "trees"];
pub const FREESTANDING_JUNK: &[&str] = &["Obj_Rupee_Green", "Obj_Rupee_Blue", "Obj_Rupee_Red", "Obj_Rupee_Purple", "Obj_Rupee_Gold", "Obj_Heart"];
pub const ENV_DROPS: &[&str] = FREESTANDING_JUNK;
pub const EMPTY_SOURCES: &[&str] = &["rocks", "pots", "crates", "trees"];
pub const EMPTY_VANILLA: &str = "Rupee (1)";
pub const SKIP_FOLDERS: &[&str] = &["DreamWorld", "SageRoom"];

pub const SHOP_ITEMS: &[(&str, &str)] = &[
    ("Shop_Bottle_BlueFire", "Buy Blue Fire"), ("Shop_Bottle_Bug", "Buy Bottle Bug"), ("Shop_Bottle_Fish", "Buy Fish"),
    ("Shop_Bottle_Fairy", "Buy Fairy's Spirit"), ("Shop_Weapon_Shield_Deku", "Buy Deku Shield"),
    ("Shop_Weapon_Shield_Hylian", "Buy Hylian Shield"), ("Shop_Armor_Goron", "Buy Goron Tunic"),
    ("Shop_Armor_Zora", "Buy Zora Tunic"), ("Shop_DekuStick", "Buy Deku Stick (1)"),
    ("Shop_DekuNutBundle_01", "Buy Deku Nut (5)"), ("Shop_DekuNutBundle_02", "Buy Deku Nut (10)"),
    ("Shop_BombchuBundle_01", "Buy Bombchu (10)"), ("Shop_BombchuBundle_02", "Buy Bombchu (20)"),
    ("Shop_BombchuBundle_03", "Buy Bombchu (5)"), ("Shop_BombchuBundle_04", "Buy Bombchu (5)"),
    ("Shop_BombchuBundle_05", "Buy Bombchu (5)"), ("Shop_BombchuBundle_06", "Buy Bombchu (10)"),
    ("Shop_BombchuBundle_07", "Buy Bombchu (20)"), ("Shop_BombchuBundle_08", "Buy Bombchu (20)"),
];
pub fn shop_item(actor: &str) -> Option<&'static str> { SHOP_ITEMS.iter().find(|(a, _)| *a == actor).map(|(_, i)| *i) }
pub const SHOP_EXCLUDED_PREFIXES: &[&str] = &["Shop_Mask_", "Shop_Board_", "Shop_Item_Base", "Shop_Sword_"];
pub const SHOP_RADIUS: f64 = 6.0;

/// {gid: shop key} of shop entries, a key per shop (shelves clustered by position).
pub fn shop_groups(entries: &Entries) -> HashMap<String, String> {
    let mut by_folder: BTreeMap<String, Vec<(String, f64, f64)>> = BTreeMap::new();
    let mut gids: Vec<&String> = entries.keys().collect();
    gids.sort();
    for gid in gids {
        let entry = &entries[gid];
        if gs(entry, "source") == "shop" {
            let p = crate::pyv::pos3(list_of(entry, "variants")[0].get("position")).unwrap_or([0.0; 3]);
            by_folder.entry(gs(entry, "folder").to_string()).or_default().push((gid.clone(), p[0], p[2]));
        }
    }
    let mut groups = HashMap::new();
    for (folder, shelves) in by_folder {
        let mut clusters: Vec<Vec<(String, f64, f64)>> = vec![];
        for (gid, x, z) in shelves {
            let near: Vec<usize> = (0..clusters.len()).filter(|&i| clusters[i].iter()
                .any(|(_, cx, cz)| (x - cx).powi(2) + (z - cz).powi(2) <= SHOP_RADIUS * SHOP_RADIUS)).collect();
            let mut merged = vec![(gid, x, z)];
            for &i in &near { merged.extend(clusters[i].iter().cloned()); }
            let mut rest: Vec<Vec<(String, f64, f64)>> = clusters.into_iter().enumerate().filter(|(i, _)| !near.contains(i)).map(|(_, c)| c).collect();
            rest.push(merged);
            clusters = rest;
        }
        let min_gid = |c: &Vec<(String, f64, f64)>| c.iter().map(|(g, _, _)| g.clone()).min().unwrap();
        clusters.sort_by_key(min_gid);
        for cluster in &clusters {
            let key = format!("{folder}#{}", min_gid(cluster));
            for (gid, _, _) in cluster { groups.insert(gid.clone(), key.clone()); }
        }
    }
    groups
}

type Sites = Vec<(&'static str, &'static str)>;
/// (AP locations, guard locations, event file stem, ((event, vanilla actor), ...)).
pub fn npc_gifts() -> Vec<(Vec<&'static str>, Vec<&'static str>, &'static str, Sites)> {
    vec![
        (vec!["Market Bombchu Bowling First Prize"], vec![], "MiniGame_BombchuBowling", vec![("Event304", "Item_BombBag_Medium"), ("Event306", "Item_BombBag_Large")]),
        (vec!["Market Bombchu Bowling Second Prize"], vec![], "MiniGame_BombchuBowling", vec![("Event143", "Obj_Heart_Piece")]),
        (vec!["LH Child Fishing"], vec![], "MiniGame_Fishing", vec![("Event573", "Obj_Heart_Piece"), ("Event821", "Obj_Heart_Piece")]),
        (vec!["LH Adult Fishing"], vec![], "MiniGame_Fishing", vec![("Event579", "Item_Scale_Gold"), ("Event822", "Item_Scale_Gold")]),
        (vec!["ZR Frogs Ocarina Game", "ZR Frogs in the Rain"], vec![], "MiniGame_FrogTenors", vec![("Event384", "Obj_Heart_Piece")]),
        (vec!["Market Shooting Gallery Reward"], vec![], "MiniGame_HitTarget", vec![("Event241", "Item_BulletBag_Medium"), ("Event378", "Item_BulletBag_Large")]),
        (vec!["Kak Shooting Gallery Reward"], vec![], "MiniGame_HitTarget", vec![("Event381", "Item_Quiver_Medium"), ("Event242", "Item_Quiver_Large")]),
        (vec!["ZD Diving Minigame"], vec![], "MiniGame_Diving", vec![("Event21", "Item_Scale_Silver")]),
        (vec!["GF HBA 1500 Points"], vec![], "Minigame_HorsebackArchery", vec![("Event320", "Item_Quiver_Medium"), ("Event319", "Item_Quiver_Large")]),
        (vec!["GF HBA 1000 Points"], vec![], "Minigame_HorsebackArchery", vec![("Event322", "Obj_Heart_Piece")]),
        (vec!["GC Rolling Goron as Child"], vec![], "Npc_Goron_006_Child", vec![("Event58", "Item_BombBag_Medium"), ("Event92", "Item_BombBag_Large")]),
        (vec!["Deku Theater Skull Mask"], vec![], "LostWood_ScrubForestStageElder_SkullMaskFirst", vec![("Event29", "Item_StickBag_Medium"), ("Event32", "Item_StickBag_Large")]),
        (vec!["Deku Theater Mask of Truth"], vec![], "LostWood_ScrubForestStageElder_TrueMaskFirst", vec![("Event2", "Item_NutBag_Medium"), ("Event31", "Item_NutBag_Large")]),
        (vec!["LW Target in Woods"], vec![], "Dm_LostWood_0040", vec![("Event30", "Item_BulletBag_Medium"), ("Event17", "Item_BulletBag_Large")]),
        (vec!["LW Skull Kid"], vec![], "Npc_SkullKid_Child", vec![("Event71", "Obj_Heart_Piece")]),
        (vec!["LW Ocarina Memory Game"], vec![], "Npc_SkullKid_Child_02", vec![("Event24", "Obj_Heart_Piece")]),
        (vec!["Market Lost Dog"], vec![], "SubEvent_FindRichard", vec![("Event16", "Obj_Heart_Piece")]),
        (vec!["LH Lab Dive"], vec!["LH Child Fishing"], "Npc_Hylia_045_Child", vec![("Event113", "Obj_Heart_Piece")]),
        (vec!["Kak Man on Roof"], vec!["Kak Anju as Adult"], "Npc_Hylia_001_Adult", vec![("Event4", "Obj_Heart_Piece")]),
        (vec!["Graveyard Dampe Gravedigging Tour"], vec![], "Npc_Hylia_Dampe_001", vec![("Event628", "Obj_Heart_Piece")]),
        (vec!["GC Rolling Goron as Adult"], vec![], "SageOfFire", vec![("Event18", "Obj_Armor_Goron")]),
        (vec!["ZD King Zora Thawed"], vec![], "SageOfWater", vec![("Event242", "Obj_Armor_Zora")]),
        (vec!["GC Darunias Joy"], vec![], "Dm_Goron_0030", vec![("Event127", "Item_Gauntlet_Goron")]),
        (vec!["Kak Anju as Child"], vec![], "Minigame_CatchCucco", vec![("Event181", "Item_Bottle")]),
        (vec!["Market 10 Big Poes"], vec![], "Npc_Hylia_048_BottleShop", vec![("Event329", "Item_Bottle")]),
        (vec!["LLR Talons Chickens"], vec![], "Minigame_FindOutCucco", vec![("Event23", "Item_Bottle_Milk")]),
        (vec!["Kak 10 Gold Skulltula Reward"], vec![], "GatheringTokenGold", vec![("Event398", "Item_Wallet_Medium")]),
        (vec!["Kak 20 Gold Skulltula Reward"], vec![], "GatheringTokenGold", vec![("Event75", "Item_AgonyStone")]),
        (vec!["Kak 30 Gold Skulltula Reward"], vec![], "GatheringTokenGold", vec![("Event194", "Item_Wallet_Large")]),
        (vec!["Kak 40 Gold Skulltula Reward"], vec![], "GatheringTokenGold", vec![("Event200", "Item_BombchuBundle_Large")]),
        (vec!["HC Malon Egg"], vec![], "Goto_HyruleCastle", vec![("Event35", "Item_WeirdEgg")]),
        (vec!["Kak 50 Gold Skulltula Reward"], vec![], "GatheringTokenGold", vec![("Event219", "Obj_Heart_Piece")]),
    ]
}
pub const EXCLUDED_NPC_LOCATIONS: &[&str] = &["DMT Biggoron", "Kak Anju as Adult", "GC Medigoron", "Wasteland Bombchu Salesman",
    "ZR Magic Bean Salesman", "HF Ocarina of Time Item"];
pub const LETTER_ACTOR: &str = "Obj_Bottle_Letter";
pub const LETTER_LOCATION: &str = "LH Underwater Item";
pub const FIRE_ARROW_ACTOR: &str = "Obj_Arrow_Fire";
pub const FIRE_ARROW_LOCATION: &str = "LH Sun";

pub type Gift = (&'static str, Vec<&'static str>, Vec<&'static str>, Vec<(&'static str, &'static str, &'static str)>);
/// Cutscene rewards: (source, AP locations, guards, ((stem, event, vanilla actor), ...)), songs included.
pub fn event_gifts() -> Vec<Gift> {
    let one = |src: &'static str, ap: &'static str, sites: Vec<(&'static str, &'static str, &'static str)>| (src, vec![ap], vec![], sites);
    let mut v: Vec<Gift> = vec![
        one("master_sword", "ToT Master Sword", vec![("DoorOfTime", "Event115", "Weapon_Sword_Master")]),
        one("gerudo_card", "Hideout Gerudo Membership Card", vec![("Dm_Gerudo_0025", "Event294", "Item_Token_Gerudo")]),
        one("boss", "Queen Gohma", vec![("Dm_Kokiri_0130", "Event22", "Item_Stone_Forest")]),
        one("boss", "King Dodongo", vec![("Dm_DeathMtTrail_0025", "Event26", "Item_Stone_Fire")]),
        one("boss", "Barinade", vec![("Dm_InsideJabu_Jabu_0030", "Event181", "Item_Stone_Water"), ("Dm_ZoraFountain_0030", "Event3", "Item_Stone_Water")]),
        one("boss", "Phantom Ganon", vec![("Dm_Awake_Forest_Get", "Event13", "Item_Medal_Forest")]),
        one("boss", "Volvagia", vec![("Dm_Awake_Fire_Get", "Event13", "Item_Medal_Fire")]),
        one("boss", "Morpha", vec![("Dm_Awake_Water_Get", "Event13", "Item_Medal_Water")]),
        one("boss", "Bongo Bongo", vec![("Dm_Awake_Shadow_Get", "Event3", "Item_Medal_Shadow")]),
        one("boss", "Twinrova", vec![("Dm_Awake_Spirit_Get", "Event14", "Item_Medal_Spirit")]),
        one("boss", "Links Pocket", vec![("Dm_SageRoom_0005", "Event48", "Item_Medal_Light")]),
        one("fairy", "DMT Great Fairy Reward", vec![("Dm_FairyFountain_Din", "Event212", "Item_DinFire")]),
        one("fairy", "ZF Great Fairy Reward", vec![("Dm_FairyFountain_Frore", "Event174", "Item_FaroreWind")]),
        one("fairy", "Colossus Great Fairy Reward", vec![("Dm_FairyFountain_Nayru", "Event163", "Item_NayruLove")]),
        one("fairy", "HC Great Fairy Reward", vec![("Dm_FairyFountain_Power", "Event141", "Item_FairyBless_MP")]),
        one("fairy", "DMC Great Fairy Reward", vec![("Dm_FairyFountain_Wisdom", "Event144", "Item_FairyBless_MPDouble")]),
        one("fairy", "OGC Great Fairy Reward", vec![("Dm_FairyFountain_Courage", "Event144", "Item_FairyBless_DefenseDouble")]),
        one("quest", "LW Gift from Saria", vec![("Dm_Kokiri_0155", "Event68", "Item_Ocarina_Fairy"), ("Dm_Kokiri_0155", "Event77", "Item_Ocarina_Fairy")]),
        one("quest", "HF Ocarina of Time Item", vec![("Dm_MelodyGet_Time", "Event70", "Item_Ocarina_Time"), ("Dm_MelodyGet_Time", "Event229", "Item_Ocarina_Time")]),
        one("quest", "HC Zeldas Letter", vec![("Dm_HrlCastle_0050", "Event59", "Item_ZeldaLetter")]),
        one("quest", "ToT Light Arrows Cutscene", vec![("Dm_TimeTemple_0130", "Event85", "Item_Arrow_Light")]),
        one("quest", "DMT Biggoron", vec![("Npc_Goron_Biggoron_Adult", "Event123", "Item_Sword_Biggoron")]),
    ];
    for (ap, stem, event, actor, _) in songs::SONG_LOCATIONS { v.push(("song", vec![*ap], vec![], vec![(*stem, *event, *actor)])); }
    v
}

/// (AP location, flow stem, ((event, vanilla actor, vanilla price), ...), native saved flag).
pub const SCRUB_GIFTS: &[(&str, &str, &[(&str, &str, i64)], &str)] = &[
    ("LW Deku Scrub Near Bridge", "Enemy_Scrub_Business_Common",
     &[("Event322", "Item_StickBag_Medium", 40), ("Event317", "Item_StickBag_Large", 40), ("Event555", "Item_StickBag_Medium", 40)],
     "LostWood_Enemy_Scrub_Business_DekuStickPouch_01"),
    ("LW Deku Scrub Grotto Front", "Enemy_Scrub_Business_Common",
     &[("Event326", "Item_NutBag_Medium", 40), ("Event318", "Item_NutBag_Large", 40)], "Lostwood_Enemy_Scrub_Business_DekuNutsPouch_01"),
    ("HF Deku Scrub Grotto", "Enemy_Scrub_Business_Common", &[("Event645", "Obj_Heart_Piece", 100)], "HyruleField_Enemy_Scrub_Business_HeartPiece_01"),
    ("DMC Deku Scrub", "Enemy_Scrub_Business_Common", &[("Event293", "Obj_Heart_Piece", 100)], "DeathMountain_Enemy_Scrub_Business_HeartPiece_01"),
];
pub const SCRUB_LOW_PRICE: i64 = 10;
pub const CHILD_WALLET: i64 = 200;
pub const SCRUB_RANDOM_MAX: i64 = 99;
pub const EVENT_SOURCES: &[&str] = &["npc", "boss", "fairy", "quest", "scrub", "song", "master_sword", "gerudo_card"];
pub const BOSS_HEARTS: &[(&str, &str)] = &[
    ("InsideTheDekuTree", "Deku Tree Queen Gohma Heart"), ("DodongoCavern", "Dodongos Cavern King Dodongo Heart"),
    ("InsideJabuJabuBelly", "Jabu Jabus Belly Barinade Heart"), ("ForestTemple", "Forest Temple Phantom Ganon Heart"),
    ("FireTemple", "Fire Temple Volvagia Heart"), ("WaterTemple", "Water Temple Morpha Heart"),
    ("ShadowTemple", "Shadow Temple Bongo Bongo Heart"), ("SpiritTemple", "Spirit Temple Twinrova Heart"),
];

pub fn event_paths(game: &GameFs, stem: &str) -> Vec<String> {
    [format!("Event/EventFlow/{stem}.bfevfl.zs"), format!("Event/EventFlow/{stem}.110.bfevfl.zs")].into_iter().filter(|p| game.has(p)).collect()
}

fn new_entry(source: &str, form: &str, gid: &str, folder: &str, before: Option<&str>, vanilla: &str, ident: &str) -> Value {
    json!({"id": gid, "source": source, "form": form, "folder": folder, "hash": ident, "actor": before,
           "before": before, "vanilla": vanilla, "variants": [], "event": null,
           "dungeon": dungeons::folder_dungeon(folder), "kind": "junk", "ap": [], "guards": [], "reason": null})
}

fn upd(entry: &mut Value, pairs: Vec<(&str, Value)>) { for (k, v) in pairs { entry[k] = v; } }

pub const BURNT_BANC: &str = "Adult_Alternative_";
pub const BURNT_MERGE_RADIUS: f64 = 0.5;

fn dist(a: &Value, b: &Value) -> f64 {
    let (a, b) = (a.as_array().unwrap(), b.as_array().unwrap());
    let mut s = 0.0;
    for (x, y) in a.iter().zip(b.iter()) { let d = num(x).unwrap() - num(y).unwrap(); s += d * d; }
    s.sqrt()
}

pub fn merge_burnt_kakariko(entries: &mut Entries) {
    let (mut normal, mut burnt) = (vec![], vec![]);
    let mut gids: Vec<String> = entries.keys().cloned().collect();
    gids.sort();
    for gid in gids {
        let entry = &entries[&gid];
        let variants = list_of(entry, "variants");
        if gs(entry, "folder") != "KakarikoVillage" || gs(entry, "source") == "shop" || variants.len() != 1 { continue; }
        let resource = gs(&variants[0], "resource");
        if resource.contains("_Adult_") { if resource.contains(BURNT_BANC) { burnt.push(gid) } else { normal.push(gid) } }
    }
    let v0 = |e: &Entries, g: &str| list_of(&e[g], "variants")[0].clone();
    let mut pairs: Vec<(f64, String, String)> = vec![];
    for n in &normal {
        for b in &burnt {
            let (vn, vb) = (v0(entries, n), v0(entries, b));
            let tail = gs(&vb, "resource").rsplit(BURNT_BANC).next().unwrap().to_string();
            if gs(&entries[n], "source") == gs(&entries[b], "source") && gs(&vn, "resource").ends_with(&tail) {
                pairs.push((dist(&vn["position"], &vb["position"]), n.clone(), b.clone()));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
    let mut done: HashSet<String> = HashSet::new();
    for (distance, n, b) in pairs {
        if distance > BURNT_MERGE_RADIUS { break; }
        if done.contains(&n) || done.contains(&b) { continue; }
        done.insert(n.clone());
        done.insert(b.clone());
        let replacement = entries.shift_remove(&b).unwrap();
        let original = entries.get_mut(&n).unwrap();
        if !replacement["reason"].is_null() { original["reason"] = replacement["reason"].clone(); }
        if !crate::pyv::py_eq(&original["before"], &replacement["before"]) { original["reason"] = json!("variant_mismatch"); }
        original["variants"].as_array_mut().unwrap().extend(list_of(&replacement, "variants").iter().cloned());
    }
}

pub fn candidate_category(actor: &Value) -> &'static str {
    let name = gs(actor, "Gyaml");
    let dynamic = dict_of(actor, "Dynamic");
    if name.starts_with("Obj_TBox") && dynamic.map(|d| d.contains_key("Drop__DropActor")).unwrap_or(false) { return "world_chests"; }
    let table: &[(&[&str], &str)] = &[
        (&["Obj_Pot_"], "pots"), (&["Obj_Plant_Grass", "Land_kokiri_Plant_A_02"], "bushes"), (&["Obj_Tree", "Land_Tree"], "trees"),
        (&["Obj_BrokenBox", "Obj_WoodBox", "Obj_Box", "Obj_Crate"], "crates"),
        (&["Obj_BrokenRock", "Obj_LiftRock", "Obj_Rock", "Obj_Stone"], "rocks"),
        (&["Obj_Kokiri_Beehive", "Obj_Bee", "Obj_Beehive"], "beehives"), (&["Shop_"], "shops"), (&["Npc_"], "npc_gifts"),
        (&["Enemy_"], "enemies"), (&["Item_"], "loose_items"),
    ];
    for (prefixes, category) in table {
        if prefixes.iter().any(|p| name.starts_with(p)) {
            if *category == "enemies" && dynamic.map(|d| d.keys().any(|k| k.contains("ScrubBusiness_ShopItemActorName"))).unwrap_or(false) { return "scrubs"; }
            return category;
        }
    }
    "other_sources"
}

pub fn scan_map_sources(maps: &Maps, instance_param: &mut dyn FnMut(&str, &str) -> Result<bool>, world_respawn: &mut dyn FnMut(&str) -> Result<bool>) -> Result<Entries> {
    let mut entries: Entries = IndexMap::new();
    fn add(entries: &mut Entries, source: &str, form: &str, gid: &str, folder: &str, before: Option<&str>, vanilla: &str, mut variant: Value, ident: &str, position: &Value) {
        if variant.get("position").is_none() { crate::pyv::set_key(&mut variant, "position", position.clone()); }
        match entries.get_mut(gid) {
            None => { entries.insert(gid.to_string(), new_entry(source, form, gid, folder, before, vanilla, ident)); }
            Some(e) => { if e["before"].as_str() != before { e["reason"] = json!("variant_mismatch"); } }
        }
        entries[gid]["variants"].as_array_mut().unwrap().push(variant);
    }
    for (path, map) in maps {
        let folder = path.split('/').nth(1).unwrap_or("");
        if SKIP_FOLDERS.contains(&folder) { continue; }
        for (index, actor) in list_of(&map.root, "Actors").iter().enumerate() {
            if inaccessible_child_actor(path, actor) { continue; }
            let name = gs(actor, "Gyaml");
            if int_of(actor.get("Hash")).is_none() { continue; }
            let empty = Map::new();
            let dynamic = dict_of(actor, "Dynamic").unwrap_or(&empty);
            let ident = crate::pyv::int_str(&actor["Hash"]);
            let position = actor.get("Translate").cloned().unwrap_or(Value::Null);
            let has_presence = actor.get("Presence").is_some();
            let field_variant = |field: &str, before: Value| json!({"resource": path, "index": index, "field": field, "before": before});
            if name == "Enemy_Skulltula_Gold" {
                let before = dynamic.get("Drop__DropActor").cloned().unwrap_or(Value::Null);
                let gid = format!("{folder}#gs#{ident}");
                add(&mut entries, "skulltula", "world", &gid, folder, Some("Obj_Token_Gold"), "Gold Skulltula Token",
                    field_variant("Drop__DropActor", before.clone()), &ident, &position);
                if !before.is_null() { entries[&gid]["reason"] = json!("existing_drop"); }
            } else if name == LETTER_ACTOR || name == FIRE_ARROW_ACTOR {
                let (tag, vanilla, loc) = if name == LETTER_ACTOR { ("letter", "Rutos Letter", LETTER_LOCATION) } else { ("firearrow", "Fire Arrows", FIRE_ARROW_LOCATION) };
                let gid = format!("{folder}#{tag}#{ident}");
                add(&mut entries, "quest", "world", &gid, folder, Some(name), vanilla, field_variant("Gyaml", json!(name)), &ident, &position);
                upd(&mut entries[&gid], vec![("kind", json!("exact")), ("ap", json!([loc]))]);
                if has_presence { entries[&gid]["reason"] = json!("conditional_presence"); }
            } else if name == "Obj_Heart_Container" {
                let gid = format!("{folder}#heart#{ident}");
                add(&mut entries, "bossheart", "world", &gid, folder, Some(name), "Heart Container", field_variant("Gyaml", json!(name)), &ident, &position);
                if has_presence { entries[&gid]["reason"] = json!("conditional_presence"); }
            } else if name == "Obj_Heart_Piece" || (FREESTANDING_JUNK.contains(&name) && !world_respawn(name)?) {
                let gid = format!("{folder}#free#{ident}");
                let vanilla = actor_item(item_forms::world_canonical(name).unwrap_or(name), folder);
                add(&mut entries, "freestanding", "world", &gid, folder, Some(name), &vanilla, field_variant("Gyaml", json!(name)), &ident, &position);
                if has_presence { entries[&gid]["reason"] = json!("conditional_presence"); }
            } else if name.starts_with("Shop_") && !SHOP_EXCLUDED_PREFIXES.iter().any(|p| name.starts_with(p)) {
                let slot = dynamic.get("ShopItemIndex").cloned().unwrap_or(json!(0));
                let gid = format!("{folder}#shop#{name}#{}", py_str(&slot));
                let vanilla = shop_item(name).map(String::from).unwrap_or_else(|| format!("Remake: {name}"));
                add(&mut entries, "shop", "shop", &gid, folder, Some(name), &vanilla, field_variant("Gyaml", json!(name)), &ident, &position);
            } else {
                let category = candidate_category(actor);
                let drop = dynamic.get("Drop__DropActor");
                if EMPTY_SOURCES.contains(&category) && !dynamic.keys().any(|k| k.starts_with("Drop__"))
                    && !name.contains("Respawn") && instance_param(name, "Drop__DropActor")? {
                    let gid = format!("{folder}#{category}#{ident}");
                    add(&mut entries, category, "world", &gid, folder, None, EMPTY_VANILLA, field_variant("Drop__DropActor", Value::Null), &ident, &position);
                    continue;
                }
                let Some(drop) = drop.and_then(Value::as_str).filter(|d| ENVIRONMENT.contains(&category) && ENV_DROPS.contains(d)) else { continue };
                let gid = format!("{folder}#{category}#{ident}");
                let vanilla = actor_item(item_forms::world_canonical(drop).unwrap(), folder);
                add(&mut entries, category, "world", &gid, folder, Some(drop), &vanilla, field_variant("Drop__DropActor", json!(drop)), &ident, &position);
                let reason = if name.contains("Respawn") || ["Drop__DropTable", "Drop__DropTableOverWrite"].iter().any(|k| crate::pyv::opt_truthy(dynamic.get(*k))) {
                    Some("drop_table_or_respawn_variant")
                } else if ["Drop__CheckActor", "Drop__DropActor_Substitute", "GetEventName"].iter().any(|k| dynamic.contains_key(*k)) {
                    Some("special_drop_behavior")
                } else if !instance_param(name, "Drop__DropActor")? { Some("instance_parameter_not_proven") } else { None };
                if let Some(r) = reason { entries[&gid]["reason"] = json!(r); }
            }
        }
    }
    merge_burnt_kakariko(&mut entries);
    for entry in entries.values_mut() {
        let variants = list_of(entry, "variants");
        let resources: HashSet<&str> = variants.iter().map(|v| gs(v, "resource")).collect();
        if entry["reason"].is_null() && resources.len() != variants.len() && gs(entry, "source") != "shop" {
            entry["reason"] = json!("ambiguous_hash");
        }
    }
    Ok(entries)
}

/// Python `str()` of a scalar (f-string formatting).
fn py_str(v: &Value) -> String {
    match v {
        Value::Bool(true) => "True".into(), Value::Bool(false) => "False".into(), Value::Null => "None".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) if n.is_f64() => crate::ainb::pyval::dumps(v),
        other => other.to_string(),
    }
}

fn cvalue_eq_str(v: Option<&CValue>, s: &str) -> bool {
    matches!(v, Some(CValue::Str(x)) | Some(CValue::Argument(x)) if x == s)
}

fn cvalue_eq_int(v: Option<&CValue>, n: i64) -> bool {
    match v { Some(CValue::Int(x)) => *x as i64 == n, Some(CValue::Float(x)) => *x as f64 == n as f64, Some(CValue::Bool(b)) => *b as i64 == n, _ => false }
}

pub fn scan_event_sources(game: &GameFs, flows: &mut HashMap<String, EventFlow>, gifts: &[Gift]) -> Result<Entries> {
    let mut entries: Entries = IndexMap::new();
    for (source, ap, guards, sites) in gifts {
        let gid = format!("{}#{}", source, ap[0]);
        let first = sites[0].2;
        let mut entry = new_entry(source, "event", &gid, "Npc", Some(first), &actor_item(first, ""), "");
        let actors: BTreeSet<&str> = sites.iter().map(|s| s.2).collect();
        upd(&mut entry, vec![("kind", json!(if ap.len() == 1 { "exact" } else { "group" })), ("ap", json!(ap)), ("guards", json!(guards))]);
        entry["actors"] = json!(actors.into_iter().collect::<Vec<_>>());
        for (stem, name, before) in sites {
            let paths = event_paths(game, stem);
            if paths.is_empty() { upd(&mut entry, vec![("kind", json!("junk")), ("ap", json!([])), ("reason", json!("event_missing"))]); }
            for path in paths {
                if !flows.contains_key(&path) { flows.insert(path.clone(), EventFlow::read(&game.decompress(&game.read(&path)?)?)?); }
                let flow = &flows[&path];
                let event = flow.flowchart.as_ref().and_then(|f| f.events.iter().rev().find(|e| e.name == *name));
                let params = event.and_then(|e| e.params());
                let keys: Vec<&str> = GIVE_PARAMS.iter().copied().filter(|k| params.map(|p| cvalue_eq_str(p.get(k), before)).unwrap_or(false)).collect();
                let kind_ok = matches!(event.map(|e| &e.data), Some(EventData::Action { .. }) | Some(EventData::SubFlow { .. }));
                if !kind_ok || keys.len() != 1 {
                    if path.ends_with(".110.bfevfl.zs") && event.is_none() { continue; }
                    upd(&mut entry, vec![("kind", json!("junk")), ("ap", json!([])), ("reason", json!("event_param_mismatch"))]);
                    continue;
                }
                entry["variants"].as_array_mut().unwrap().push(json!({"resource": path, "event": name, "param": keys[0], "before": before}));
            }
        }
        entries.insert(gid, entry);
    }
    Ok(entries)
}

pub fn scan_npc_sources(game: &GameFs) -> Result<Entries> {
    let mut gifts: Vec<Gift> = npc_gifts().into_iter().map(|(ap, guards, stem, sites)|
        ("npc", ap, guards, sites.into_iter().map(|(e, a)| (stem, e, a)).collect())).collect();
    gifts.extend(event_gifts());
    for (ap, stem, sites, _) in SCRUB_GIFTS { gifts.push(("scrub", vec![*ap], vec![], sites.iter().map(|(e, a, _)| (*stem, *e, *a)).collect())); }
    let mut flows = HashMap::new();
    let mut entries = scan_event_sources(game, &mut flows, &gifts)?;
    for (ap, _stem, sites, flag) in SCRUB_GIFTS {
        let entry = entries.get_mut(&format!("scrub#{ap}")).unwrap();
        entry["native_flag"] = json!(flag);
        let prices: HashMap<&str, i64> = sites.iter().map(|(e, _, p)| (*e, *p)).collect();
        entry["price"] = json!(prices.values().max().unwrap());
        let variants: Vec<Value> = list_of(entry, "variants").to_vec();
        for (i, variant) in variants.iter().enumerate() {
            let flow = &flows[gs(variant, "resource")];
            let ev_name = gs(variant, "event");
            let event = flow.flowchart.as_ref().unwrap().events.iter().rev().find(|e| e.name == ev_name).unwrap();
            let price = prices[ev_name];
            if !cvalue_eq_int(event.params().and_then(|p| p.get("Price")), price) {
                upd(entry, vec![("kind", json!("junk")), ("ap", json!([])), ("reason", json!("event_param_mismatch"))]);
                continue;
            }
            entry["variants"][i]["price"] = json!(price);
        }
    }
    Ok(entries)
}

/// Price of a shuffled scrub for the `shuffle_scrubs` option value.
pub fn scrub_price(option: &str, rng_key: &str, entry: &Value) -> i64 {
    use sha2::{Digest, Sha256};
    match option {
        "low" => SCRUB_LOW_PRICE,
        "random" => {
            let d = Sha256::digest(format!("{rng_key}\0scrub-price\0{}", gs(entry, "id")).as_bytes());
            let v = u64::from_be_bytes(d[..8].try_into().unwrap());
            SCRUB_LOW_PRICE + (v % (SCRUB_RANDOM_MAX - SCRUB_LOW_PRICE + 1) as u64) as i64
        }
        _ => entry["price"].as_i64().unwrap_or(0),
    }
}

pub const KF_SPOT_SOURCES: &[&str] = &["pots", "freestanding", "rocks", "bushes", "crates"];
pub const KF_MIDO_GATE_X: f64 = 26.0;
const KF_GROTTO: ([f64; 3], f64) = ([-60.0, 104.0, -63.0], 16.0);
const KF_BEAN_PLATFORM: ([f64; 3], f64) = ([21.5, 117.0, -14.0], 4.0);
pub const KF_ANCHOR_VILLAGE: &[&str] = &["KF Links House Pot"];
pub const KF_ANCHOR_BEAN: &[&str] = &["KF Bean Platform Red Rupee"];

fn near(p: &[f64; 3], sphere: &([f64; 3], f64)) -> bool {
    let (c, r) = sphere;
    (p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2) <= r * r
}

pub fn kokiri_spot(entry: &Value) -> Option<&'static [&'static str]> {
    if gs(entry, "folder") != "KokiriForest" || !KF_SPOT_SOURCES.contains(&gs(entry, "source")) { return None; }
    let variants = list_of(entry, "variants");
    let positions: Vec<[f64; 3]> = variants.iter().map(|v| crate::pyv::pos3(v.get("position"))).collect::<Option<_>>()?;
    if positions.is_empty() { return None; }
    let ages: HashSet<Option<&str>> = variants.iter().map(|v| map_age(gs(v, "resource"))).collect();
    if ages.contains(&None) { return None; }
    if positions.iter().all(|p| near(p, &KF_BEAN_PLATFORM)) {
        return if ages.len() == 1 && ages.contains(&Some("adult")) { Some(KF_ANCHOR_BEAN) } else { None };
    }
    if positions.iter().any(|p| near(p, &KF_GROTTO) || p[0] >= KF_MIDO_GATE_X) { return None; }
    Some(KF_ANCHOR_VILLAGE)
}

pub const KNOWN_SOURCE_LOCATIONS: &[(&str, &str)] = &[
    ("Graveyard#gs#229475726653285413", "Graveyard GS Wall"),
    ("Graveyard#gs#16798263777516949500", "Graveyard GS Bean Patch"),
];

/// Assign AP locations to map-based entries (NPC entries come pre-matched).
pub fn match_sources(entries: &mut Entries, data: &World, logic: &Logic, used: &[String]) {
    let mut used: HashSet<String> = used.iter().cloned().collect();
    let mut by_type: HashMap<Option<String>, Vec<(String, Option<String>, Vec<String>)>> = HashMap::new();
    for location in logic.location_names() {
        let areas = data.location_areas(&location);
        if areas.iter().any(|a| a == "Master Quest") && !areas.iter().any(|a| a == "Vanilla") { continue; }
        by_type.entry(data.location_type(&location)).or_default().push((location.clone(), data.vanilla_item(&location), areas));
    }
    for entry in entries.values() {
        if EVENT_SOURCES.contains(&gs(entry, "source")) {
            for l in list_of(entry, "ap") { used.insert(l.as_str().unwrap().to_string()); }
        }
    }
    let candidates = |used: &HashSet<String>, types: &[&str], folder: &str, item: Option<&str>| -> Vec<String> {
        let areas = folder_areas(folder).unwrap_or(&[]);
        let mut v: Vec<String> = types.iter().flat_map(|t| by_type.get(&Some(t.to_string())).map(|x| x.as_slice()).unwrap_or(&[]))
            .filter(|(l, v, cats)| !used.contains(l) && cats.iter().any(|c| areas.contains(&c.as_str())) && (item.is_none() || v.as_deref() == item))
            .map(|(l, _, _)| l.clone()).collect();
        v.sort();
        v
    };
    for (gid, location) in KNOWN_SOURCE_LOCATIONS {
        if let Some(entry) = entries.get_mut(*gid) {
            if !crate::pyv::truthy(&entry["reason"]) && logic.location_region.contains(location) && !used.contains(*location) {
                upd(entry, vec![("kind", json!("exact")), ("ap", json!([location]))]);
                used.insert(location.to_string());
            }
        }
    }
    let mut groups: BTreeMap<(String, String, String), Vec<String>> = BTreeMap::new();
    let gids: Vec<String> = entries.keys().cloned().collect();
    for gid in &gids {
        let entry = entries.get_mut(gid).unwrap();
        if EVENT_SOURCES.contains(&gs(entry, "source")) || crate::pyv::truthy(&entry["reason"]) { continue; }
        if KNOWN_SOURCE_LOCATIONS.iter().any(|(g, _)| g == gid) && entry["kind"] == "exact" { continue; }
        if gs(entry, "source") == "bossheart" {
            let location = BOSS_HEARTS.iter().find(|(f, _)| *f == gs(entry, "folder")).map(|(_, l)| *l);
            match location {
                Some(l) if !used.contains(l) => { upd(entry, vec![("kind", json!("exact")), ("ap", json!([l]))]); used.insert(l.to_string()); }
                _ => entry["reason"] = json!("no_reliable_ap_match"),
            }
            continue;
        }
        if folder_areas(gs(entry, "folder")).is_none() { entry["reason"] = json!("remake_only_area"); continue; }
        if let Some(anchors) = kokiri_spot(entry) {
            if anchors.iter().all(|a| logic.location_region.contains(a)) {
                upd(entry, vec![("kind", json!("area")), ("ap", json!(anchors)), ("spot", json!(true))]);
                continue;
            }
        }
        let item = if gs(entry, "source") == "freestanding" { gs(entry, "vanilla").to_string() } else { String::new() };
        groups.entry((gs(entry, "source").to_string(), gs(entry, "folder").to_string(), item)).or_default().push(gid.clone());
    }
    for ((source, folder, item), members) in groups {
        let options = match source.as_str() {
            "skulltula" => candidates(&used, &["GS Token"], &folder, None),
            "shop" => candidates(&used, &["Shop"], &folder, None),
            "freestanding" if item == "Piece of Heart" => candidates(&used, &["Collectable", "Freestanding"], &folder, Some(&item)),
            _ => vec![],
        };
        if !options.is_empty() && (options.len() == members.len() || source == "shop") {
            let kind = if options.len() == 1 && members.len() == 1 { "exact" } else { "group" };
            for g in &members { upd(entries.get_mut(g).unwrap(), vec![("kind", json!(kind)), ("ap", json!(options))]); }
            used.extend(options);
        } else {
            for g in &members { upd(entries.get_mut(g).unwrap(), vec![("kind", json!("area")), ("ap", json!([]))]); }
        }
    }
    for entry in entries.values_mut() {
        if entry["kind"] == "junk" && !crate::pyv::truthy(&entry["reason"]) { entry["reason"] = json!("no_reliable_ap_match"); }
    }
}

pub fn area_locations(data: &World, logic: &Logic, folder: &str) -> Vec<String> {
    let areas = folder_areas(folder).unwrap_or(&[]);
    let mut v: Vec<String> = logic.location_names().into_iter().filter(|l| {
        let la = data.location_areas(l);
        la.iter().any(|a| areas.contains(&a.as_str()))
            && !(la.iter().any(|a| a == "Master Quest") && !la.iter().any(|a| a == "Vanilla"))
            && !matches!(data.location_type(l).as_deref(), Some("HintStone") | Some("Hint") | Some("Drop") | Some("Event"))
    }).collect();
    v.sort();
    v
}

/// All candidate entries of the local game (read-only).
pub fn collect(game: &GameFs, maps: &Maps) -> Result<Entries> {
    let mut packs: HashMap<String, Option<item_forms::Pack>> = HashMap::new();
    let packs_cell = std::cell::RefCell::new(&mut packs);
    let pack = |actor: &str| -> Result<Option<item_forms::Pack>> {
        let mut p = packs_cell.borrow_mut();
        if !p.contains_key(actor) {
            let path = format!("Pack/Actor/{actor}.pack.zs");
            let v = if game.has(&path) { Some(crate::formats::byml::sarc(&game.decompress(&game.read(&path)?)?)?) } else { None };
            p.insert(actor.to_string(), v);
        }
        Ok(p[actor].clone())
    };
    // Asked again for every actor of the maps: each answer is worked out once.
    let mut params: HashMap<(String, String), bool> = HashMap::new();
    let mut respawns: HashMap<String, bool> = HashMap::new();
    let instance_param = |actor: &str, field: &str| -> Result<bool> {
        let data = pack(actor)?.unwrap_or_default();
        for (path, raw) in &data {
            if path.contains("BlackboardParamTable/") && path.ends_with(".bgyml") {
                let root = crate::pyv::node_value(&crate::formats::byml::root_of(raw)?);
                for entry in root.get("BlackboardParamStringArray").and_then(Value::as_array).map(|a| a.as_slice()).unwrap_or(&[]) {
                    if entry.get("BBKey").and_then(Value::as_str) == Some(field) && entry.get("IsInstanceParam") == Some(&Value::Bool(true)) { return Ok(true); }
                }
            }
        }
        Ok(false)
    };
    let world_respawn = |actor: &str| -> Result<bool> {
        let Some(data) = pack(actor)? else { return Ok(true) };
        let comps = item_forms::resolve_components(&data, actor)?;
        let setting = comps.iter().find(|(k, _)| k == "ActorGameDataSetting").and_then(|(_, v)| v.as_str()).unwrap_or("");
        Ok(!setting.contains("NoRespawn"))
    };
    let mut instance_param = |actor: &str, field: &str| -> Result<bool> {
        let key = (actor.to_string(), field.to_string());
        if let Some(known) = params.get(&key) { return Ok(*known); }
        let answer = instance_param(actor, field)?;
        params.insert(key, answer);
        Ok(answer)
    };
    let mut world_respawn = |actor: &str| -> Result<bool> {
        if let Some(known) = respawns.get(actor) { return Ok(*known); }
        let answer = world_respawn(actor)?;
        respawns.insert(actor.to_string(), answer);
        Ok(answer)
    };
    let mut entries = scan_map_sources(maps, &mut instance_param, &mut world_respawn)?;
    for (k, v) in scan_npc_sources(game)? { entries.insert(k, v); }
    Ok(entries)
}

pub const UNDERWATER_INFO: &str = "RSDB/ActorInfo.Product.111.rstbl.byml.zs";

pub fn mark_underwater(game: &GameFs, maps: &Maps, extra: &mut Entries) -> Result<usize> {
    use crate::game::underwater as uw;
    if !game.has(UNDERWATER_INFO) { return Ok(0); }
    let rows = crate::formats::byml::load(&game.decompress(&game.read(UNDERWATER_INFO)?)?)?.root;
    let xyz = |n: &crate::formats::byml::Node| -> Option<[f64; 3]> { Some([n.get("X")?.as_f64()?, n.get("Y")?.as_f64()?, n.get("Z")?.as_f64()?]) };
    let mut boxes = uw::Boxes::new();
    for row in rows.as_arr().map(|a| a.as_slice()).unwrap_or(&[]) {
        let id = row.get("__RowId").and_then(|v| v.as_str()).unwrap_or("");
        if !id.contains("WaterPlane") { continue; }
        if let (Some(lo), Some(hi)) = (row.get("ModelAabbMin"), row.get("ModelAabbMax")) {
            if let (Some(lo), Some(hi)) = (xyz(lo), xyz(hi)) { boxes.insert(id.to_string(), (lo, hi)); }
        }
    }
    let marked = uw::mark_entries(maps, extra, &boxes);
    uw::mark_deep(maps, extra, &boxes);
    uw::drop_child_deep(extra);
    Ok(marked)
}

/// Maps, chest groups, enemies and the other reward sources.
pub fn scan_world(game: &GameFs, report: &dyn Fn(&str)) -> Result<(Maps, Groups, Vec<Value>, Entries)> {
    let (maps, mut groups, enemies) = rw::scan_maps(game, report)?;
    let mut extra = collect(game, &maps)?;
    crate::game::check_names::label_entries(&maps, &mut groups, &mut extra);
    mark_underwater(game, &maps, &mut extra)?;
    Ok((maps, groups, enemies, extra))
}
