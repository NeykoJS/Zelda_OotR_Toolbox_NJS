//! Remake ↔ Archipelago correspondence for chests and items (game/remake_world.py).
use crate::catalog::{ap_items, dungeons, keys, souls, tokens, traps};
use crate::game::gamefs::GameFs;
use crate::logic::rules::Logic;
use crate::logic::world::World;
use crate::pyv::{self, dict_of, gs, int_of, list_of, pos3};
use crate::tables;
use anyhow::{anyhow, bail, Result};
use indexmap::IndexMap;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const M: &str = "game.remake_world";

pub const TREASURE_GAME_REWARD: &str = "Market#16881481538337649070";
pub const TREASURE_GAME_LOCATION: &str = "Market Treasure Chest Game Reward";
pub const TREASURE_GAME_EVENT: &str = "MiniGame_ChoiceTreasure_OpenClearTreasureBox";

pub fn is_treasure_game_reward(actor: &str, ident: &str) -> bool {
    actor == "Obj_HrlCity_Shop_TBox_A_02" && ident == TREASURE_GAME_REWARD.split('#').nth(1).unwrap()
}

/// Remake region folder → AP hint areas (Python order).
pub const FOLDER_AREAS: &[(&str, &[&str])] = &[
    ("KokiriForest", &["Kokiri Forest"]), ("LostWood", &["the Lost Woods"]),
    ("SacredForestMeadow", &["Sacred Forest Meadow"]),
    ("HyruleField", &["Hyrule Field", "Lon Lon Ranch", "Lake Hylia"]),
    ("GanonCastle", &["Outside Ganon's Castle"]),
    ("Market", &["the Market"]), ("HyruleCastle", &["Hyrule Castle"]),
    ("KakarikoVillage", &["Kakariko Village"]), ("Graveyard", &["the Graveyard"]),
    ("DeathMountainTrail", &["Death Mountain Trail"]), ("DeathMountainCrater", &["Death Mountain Crater"]),
    ("GoronCity", &["Goron City"]), ("ZoraRiver", &["Zora's River"]), ("ZoraDomain", &["Zora's Domain"]),
    ("ZoraFountain", &["Zora's Fountain"]), ("LakeHylia", &["Lake Hylia"]), ("GerudoValley", &["Gerudo Valley"]),
    ("GerudoFortress", &["Gerudo's Fortress", "Thieves Hideout"]), ("HountedWasteland", &["Haunted Wasteland"]),
    ("DesertColossus", &["Desert Colossus"]),
    ("InsideTheDekuTree", &["Deku Tree"]), ("DodongoCavern", &["Dodongo's Cavern"]),
    ("InsideJabuJabuBelly", &["Jabu Jabu's Belly"]), ("ForestTemple", &["Forest Temple"]),
    ("FireTemple", &["Fire Temple"]), ("WaterTemple", &["Water Temple"]), ("ShadowTemple", &["Shadow Temple"]),
    ("SpiritTemple", &["Spirit Temple"]), ("BottomOfTheWell", &["Bottom of the Well"]),
    ("IceCavern", &["Ice Cavern"]), ("GerudoTrainingGround", &["Gerudo Training Ground"]),
    ("InsideGanonCastle", &["Ganon's Castle"]),
];

pub fn folder_areas(folder: &str) -> Option<&'static [&'static str]> {
    FOLDER_AREAS.iter().find(|(f, _)| *f == folder).map(|(_, a)| *a)
}

/// (zone, label) in map order.
pub static ZONE_LABELS: Lazy<Vec<(String, String)>> = Lazy::new(|| {
    tables::pairs(M, "ZONE_LABELS").into_iter().map(|(k, v)| (k, v.as_str().unwrap_or("").to_string())).collect()
});

pub fn zone_label(zone: &str) -> String {
    ZONE_LABELS.iter().find(|(z, _)| z == zone).map(|(_, l)| l.clone()).unwrap_or_else(|| zone.to_string())
}

pub fn zone_index(zone: &str) -> Option<usize> { ZONE_LABELS.iter().position(|(z, _)| z == zone) }

const AREA_ZONE: &[(&str, &str)] = &[("Lon Lon Ranch", "LonLonRanch"), ("Lake Hylia", "LakeHylia"), ("Temple of Time", "TempleOfTime"),
    ("Thieves' Hideout", "GerudoFortress"), ("Ganon's Tower", "InsideGanonCastle")];
const PREFIX_ZONE: &[(&str, &str)] = &[("KF ", "KokiriForest"), ("LW ", "LostWood"), ("SFM ", "SacredForestMeadow"), ("HF ", "HyruleField"),
    ("LLR ", "LonLonRanch"), ("Market ", "Market"), ("ToT ", "TempleOfTime"), ("HC ", "HyruleCastle"),
    ("OGC ", "GanonCastle"), ("Kak ", "KakarikoVillage"), ("Graveyard ", "Graveyard"),
    ("DMT ", "DeathMountainTrail"), ("DMC ", "DeathMountainCrater"), ("GC ", "GoronCity"),
    ("ZR ", "ZoraRiver"), ("ZD ", "ZoraDomain"), ("ZF ", "ZoraFountain"), ("LH ", "LakeHylia"),
    ("GV ", "GerudoValley"), ("GF ", "GerudoFortress"), ("Hideout ", "GerudoFortress"),
    ("Wasteland ", "HountedWasteland"), ("Colossus ", "DesertColossus"), ("Deku Tree ", "InsideTheDekuTree"),
    ("Dodongos Cavern ", "DodongoCavern"), ("Jabu Jabus Belly ", "InsideJabuJabuBelly"),
    ("Forest Temple ", "ForestTemple"), ("Fire Temple ", "FireTemple"), ("Water Temple ", "WaterTemple"),
    ("Shadow Temple ", "ShadowTemple"), ("Spirit Temple ", "SpiritTemple"),
    ("Bottom of the Well ", "BottomOfTheWell"), ("Ice Cavern ", "IceCavern"),
    ("Gerudo Training Ground ", "GerudoTrainingGround"), ("Ganons Castle ", "InsideGanonCastle"),
    ("Ganons Tower ", "InsideGanonCastle")];
const BOSS_ZONE: &[(&str, &str)] = &[("Queen Gohma", "InsideTheDekuTree"), ("King Dodongo", "DodongoCavern"), ("Barinade", "InsideJabuJabuBelly"),
    ("Phantom Ganon", "ForestTemple"), ("Volvagia", "FireTemple"), ("Morpha", "WaterTemple"),
    ("Bongo Bongo", "ShadowTemple"), ("Twinrova", "SpiritTemple"), ("Links Pocket", "TempleOfTime"),
    ("Gift from Sages", "TempleOfTime")];
pub const TRACKED_TYPES: &[&str] = &["Chest", "Freestanding", "GS Token", "Shop", "NPC", "Collectable", "Beehive", "Scrub",
    "GrottoScrub", "Song", "Crate", "SmallCrate", "Pot", "FlyingPot", "Boss", "BossHeart", "Cutscene", "RupeeTower"];

/// Tracker zone key of an AP location.
pub fn location_zone(data: &World, location: &str) -> String {
    if let Some((_, z)) = BOSS_ZONE.iter().find(|(l, _)| *l == location) { return z.to_string(); }
    for (prefix, zone) in PREFIX_ZONE { if location.starts_with(prefix) { return zone.to_string(); } }
    let areas = data.location_areas(location);
    for area in &areas { if let Some((_, z)) = AREA_ZONE.iter().find(|(a, _)| a == area) { return z.to_string(); } }
    for area in &areas {
        for (folder, names) in FOLDER_AREAS { if names.contains(&area.as_str()) { return folder.to_string(); } }
    }
    "Other".into()
}

pub const ACTOR_ITEMS: &[(&str, &str)] = &[
    ("TBox_Rupee_Green", "Rupee (1)"), ("TBox_Rupee_Blue", "Rupees (5)"), ("TBox_Rupee_Red", "Rupees (20)"),
    ("TBox_Rupee_Purple", "Rupees (50)"), ("TBox_Rupee_Gold", "Rupees (200)"),
    ("TBox_DekuNutBundle", "Deku Nuts (5)"), ("TBox_DekuSeedBundle", "Deku Seeds (30)"),
    ("Item_DekuStickBundle_Small", "Deku Stick (1)"), ("TBox_ArrowBundle_Small", "Arrows (5)"),
    ("TBox_ArrowBundle_Medium", "Arrows (10)"), ("TBox_ArrowBundle_Large", "Arrows (30)"),
    ("TBox_Shield_Deku", "Deku Shield"), ("TBox_Shield_Hylian", "Hylian Shield"),
    ("Item_Shield_Mirror", "Mirror Shield"), ("Item_Range_SlingShot", "Slingshot"), ("Item_Range_Bow", "Bow"),
    ("Item_Boomerang", "Boomerang"), ("Item_Hookshot", "Progressive Hookshot"),
    ("Item_Longshot", "Progressive Hookshot"), ("Item_Hammer", "Megaton Hammer"),
    ("Item_HeavyBoot", "Iron Boots"), ("Item_HoverBoot", "Hover Boots"),
    ("Item_Gauntlet_Silver", "Progressive Strength Upgrade"), ("Item_Gauntlet_Gold", "Progressive Strength Upgrade"),
    ("Item_GlassTruth", "Lens of Truth"), ("Item_Arrow_Ice", "Ice Arrows"), ("Item_Arrow_Fire", "Fire Arrows"), ("Item_Sword_Kokiri", "Kokiri Sword"),
    ("Item_BombBag_Small", "Bomb Bag"), ("Obj_Heart_Piece", "Piece of Heart"),
    ("Item_BombBundle_Small", "Bombs (5)"), ("Item_BombchuBundle_Small", "Bombchus (5)"),
    ("Item_BombchuBundle_Large", "Bombchus (10)"), ("Item_Token_Gold", "Gold Skulltula Token"),
    ("Item_Wallet_Medium", "Progressive Wallet"), ("Item_Wallet_Large", "Progressive Wallet"),
    ("Item_Scale_Silver", "Progressive Scale"), ("Item_Scale_Gold", "Progressive Scale"),
    ("Item_BombBag_Medium", "Bomb Bag"), ("Item_BombBag_Large", "Bomb Bag"),
    ("Item_Quiver_Medium", "Bow"), ("Item_Quiver_Large", "Bow"),
    ("Item_BulletBag_Medium", "Slingshot"), ("Item_BulletBag_Large", "Slingshot"),
    ("Item_StickBag_Medium", "Deku Stick Capacity"), ("Item_StickBag_Large", "Deku Stick Capacity"),
    ("Item_NutBag_Medium", "Deku Nut Capacity"), ("Item_NutBag_Large", "Deku Nut Capacity"),
    ("Item_Gauntlet_Goron", "Progressive Strength Upgrade"), ("Item_AgonyStone", "Stone of Agony"),
    ("Item_Bottle", "Bottle"), ("Item_Bottle_Milk", "Bottle with Milk"), ("Obj_Heart", "Recovery Heart"),
    ("Item_Stone_Forest", "Kokiri Emerald"), ("Item_Stone_Fire", "Goron Ruby"), ("Item_Stone_Water", "Zora Sapphire"),
    ("Item_Medal_Forest", "Forest Medallion"), ("Item_Medal_Fire", "Fire Medallion"),
    ("Item_Medal_Water", "Water Medallion"), ("Item_Medal_Shadow", "Shadow Medallion"),
    ("Item_Medal_Spirit", "Spirit Medallion"), ("Item_Medal_Light", "Light Medallion"),
    ("Obj_Heart_Container", "Heart Container"),
    ("Item_DinFire", "Dins Fire"), ("Item_FaroreWind", "Farores Wind"), ("Item_NayruLove", "Nayrus Love"),
    ("Item_FairyBless_MP", "Magic Meter"), ("Item_FairyBless_MPDouble", "Magic Meter"),
    ("Item_FairyBless_DefenseDouble", "Double Defense"),
    ("Item_Ocarina_Fairy", "Ocarina"), ("Item_Ocarina_Time", "Ocarina"),
    ("Item_ZeldaLetter", "Zeldas Letter"), ("Item_Arrow_Light", "Light Arrows"),
    ("Item_Bottle_Letter", "Rutos Letter"), ("Item_WeirdEgg", "Weird Egg"),
    ("Obj_Armor_Goron", "Goron Tunic"), ("Obj_Armor_Zora", "Zora Tunic"),
    ("Item_Sword_Biggoron", "Biggoron Sword"),
    ("Weapon_Sword_Master", "Master Sword"), ("Item_Rando_MasterSword", "Master Sword"),
    ("Item_Token_Gerudo", "Gerudo Membership Card"),
    ("Item_Melody_ZeldaLullaby", "Zeldas Lullaby"), ("Item_Melody_EponaSong", "Eponas Song"),
    ("Item_Melody_SariaSong", "Sarias Song"), ("Item_Melody_SunSong", "Suns Song"),
    ("Item_Melody_TimeSong", "Song of Time"), ("Item_Melody_StormSong", "Song of Storms"),
    ("Item_Melody_ForestMinuet", "Minuet of Forest"), ("Item_Melody_FireBolero", "Bolero of Fire"),
    ("Item_Melody_WaterSerenade", "Serenade of Water"), ("Item_Melody_SpiritRequiem", "Requiem of Spirit"),
    ("Item_Melody_ShadowNocturne", "Nocturne of Shadow"), ("Item_Melody_LightPrelude", "Prelude of Light"),
    ("Tbox_MagicJar_Large", "Remake: Magic Jar"), ("Item_ScrubBusinessSeed", "Remake: Scrub Seed"),
];
pub const DUNGEON_ACTORS: &[(&str, &str)] = &[("Item_Dungeon_Map", "Map"), ("Item_Dungeon_Compass", "Compass"),
    ("Item_Dungeon_SmallKey", "Small Key"), ("Item_Dungeon_BossKey", "Boss Key")];
pub const BASE_REQUIRED: &[&str] = &["Bomb Bag", "Bow", "Slingshot"];
/// Unshuffled sources giving a fixed tier (Python order).
pub const STATIC_TIER_SOURCES: &[(&str, (&str, usize))] = &[
    ("GC Darunias Joy", ("Progressive Strength Upgrade", 0)),
    ("HC Great Fairy Reward", ("Magic Meter", 0)),
    ("DMC Great Fairy Reward", ("Magic Meter", 1)),
];

pub fn actor_items(actor: &str) -> Option<&'static str> { ACTOR_ITEMS.iter().find(|(a, _)| *a == actor).map(|(_, i)| *i) }

pub fn static_tier_gid(location: &str) -> String {
    format!("{}{location}", if location.ends_with("Great Fairy Reward") { "fairy#" } else { "npc#" })
}

pub fn actor_item(actor: &str, folder: &str) -> String {
    if actor.starts_with("Item_Prog_") {
        if let Some(family) = tokens::token_family(actor) { return family.to_string(); }
    }
    if ["Item_KeyRing_", "Item_BossKey_", "Item_Map_", "Item_Compass_"].iter().any(|p| actor.starts_with(p)) {
        if let Some(item) = keys::key_actor_item(actor) { return item; }
    }
    if traps::is_trap_actor(actor) { return traps::actor_trap(actor).unwrap(); }
    if let Some((_, kind)) = DUNGEON_ACTORS.iter().find(|(a, _)| *a == actor) {
        let Some(dungeon) = dungeons::folder_dungeon(folder) else { return format!("Remake: {actor}") };
        if dungeon == "Ganons Castle" && (*kind == "Map" || *kind == "Compass") { return format!("Remake: {actor}"); }
        return format!("{kind} ({dungeon})");
    }
    actor_items(actor).map(String::from).unwrap_or_else(|| format!("Remake: {actor}"))
}

/// Remake actor for an AP item placed in `folder` (dungeon items stay generic).
pub fn item_actor(item: &str, _folder: Option<&str>) -> Result<String> {
    if ap_items::is_ap_item(item) { return Ok(ap_items::ap_actor(item)); }
    if traps::is_trap_item(item) { return traps::trap_actor(item); }
    if item.starts_with("Small Key Ring (") { return Ok(keys::ring_actor(keys::item_folder(item)?)); }
    if item.starts_with("Map (") || item.starts_with("Compass (") {
        if let Some(actor) = keys::dungeon_item_actor(item) { return Ok(actor); }
    }
    if let Some(name) = item.strip_prefix("Remake: ") {
        return Ok(match name { "Magic Jar" => "Tbox_MagicJar_Large", "Scrub Seed" => "Item_ScrubBusinessSeed", other => other }.to_string());
    }
    for (prefix, actor) in [("Map (", "Item_Dungeon_Map"), ("Compass (", "Item_Dungeon_Compass"),
                            ("Small Key (", "Item_Dungeon_SmallKey"), ("Boss Key (", "Item_Dungeon_BossKey")] {
        if item.starts_with(prefix) { return Ok(actor.to_string()); }
    }
    if item.starts_with("Soul (") { return Ok(souls::soul_actor(item)); }
    if let Some(levels) = tokens::progressive(item) { return Ok(levels[0].to_string()); }
    let mut candidates: Vec<&str> = ACTOR_ITEMS.iter().filter(|(_, i)| *i == item).map(|(a, _)| *a).collect();
    if candidates.is_empty() { bail!("No remake actor for: {item}"); }
    candidates.sort();
    Ok(candidates[0].to_string())
}

// ------------------------------------------------------------------ map scan
fn key(v: &Value) -> Option<i128> { int_of(Some(v)) }

struct Graph<'a> {
    actors: &'a [Value],
    index_of: HashMap<i128, usize>,
    incoming: HashMap<i128, Vec<usize>>,
}

impl<'a> Graph<'a> {
    fn new(root: &'a Value) -> Graph<'a> {
        let actors = list_of(root, "Actors");
        let mut index_of = HashMap::new();
        for (i, a) in actors.iter().enumerate() {
            if let Some(h) = int_of(a.get("Hash")) { index_of.insert(h, i); }
        }
        let mut incoming: HashMap<i128, Vec<usize>> = HashMap::new();
        for (i, actor) in actors.iter().enumerate() {
            for link in list_of(actor, "Links") {
                if let Some(dst) = link.get("Dst").and_then(key) {
                    if link.is_object() && index_of.contains_key(&dst) { incoming.entry(dst).or_default().push(i); }
                }
            }
        }
        Graph { actors, index_of, incoming }
    }
    fn hash(&self, i: usize) -> i128 { int_of(self.actors[i].get("Hash")).unwrap_or(i128::MIN) }
    fn incoming(&self, h: i128) -> Vec<usize> { self.incoming.get(&h).cloned().unwrap_or_default() }
    fn links_of(&self, i: usize) -> Vec<usize> {
        list_of(&self.actors[i], "Links").iter().filter(|l| l.is_object())
            .filter_map(|l| l.get("Dst").and_then(key)).filter_map(|d| self.index_of.get(&d).copied()).collect()
    }
}

fn is_door(actor: &Value) -> bool { let g = gs(actor, "Gyaml"); g.starts_with("Obj_") && g.contains("Shutter") }

/// Enemy hash → room locks opened by defeating it.
pub fn enemy_counter_locks(path: &str, root: &Value) -> HashMap<i128, Vec<Value>> {
    let g = Graph::new(root);
    let actors = g.actors;
    let door_row = |i: usize| -> Value {
        let d = &actors[i];
        json!({"resource": path, "index": i, "hash": pyv::int_str(&d["Hash"]), "actor": gs(d, "Gyaml"),
               "presence": d.get("Presence").cloned().unwrap_or(Value::Null)})
    };
    let mut locks: HashMap<i128, Vec<Value>> = HashMap::new();
    for (ci, counter) in actors.iter().enumerate() {
        if !gs(counter, "Gyaml").starts_with("Obj_EnemyCounter") || int_of(counter.get("Hash")).is_none() { continue; }
        let ch = g.hash(ci);
        let mut doors: Vec<usize> = g.incoming(ch).into_iter().filter(|&a| is_door(&actors[a])).collect();
        for event in g.incoming(ch) {
            if gs(&actors[event], "Gyaml") == "EventRequestActor" {
                let mut around = g.links_of(event);
                around.extend(g.incoming(g.hash(event)));
                doors.extend(around.into_iter().filter(|&a| is_door(&actors[a])));
            }
        }
        let mut unique: BTreeMap<i128, usize> = BTreeMap::new();
        for d in doors { unique.insert(g.hash(d), d); }
        let lock = json!({"counter": format!("{path}#{}", pyv::int_str(&counter["Hash"])),
                          "doors": unique.values().map(|&d| door_row(d)).collect::<Vec<_>>()});
        for target in g.links_of(ci) {
            if gs(&actors[target], "Gyaml").starts_with("Enemy_") { locks.entry(g.hash(target)).or_default().push(lock.clone()); }
        }
    }
    for (ei, enemy) in actors.iter().enumerate() {
        if !gs(enemy, "Gyaml").starts_with("Enemy_") || int_of(enemy.get("Hash")).is_none() { continue; }
        let eh = g.hash(ei);
        let mut around = g.links_of(ei);
        around.extend(g.incoming(eh));
        let mut doors: BTreeMap<i128, usize> = BTreeMap::new();
        for d in around { if is_door(&actors[d]) { doors.insert(g.hash(d), d); } }
        if !doors.is_empty() {
            locks.entry(eh).or_default().push(json!({"counter": format!("{path}#{}", pyv::int_str(&enemy["Hash"])), "direct": true,
                "doors": doors.values().map(|&d| door_row(d)).collect::<Vec<_>>()}));
        }
    }
    locks
}

const INERT_LINKS: &[&str] = &["DestinationAnchor", "StartPos", "MapIconOffsetAnchor", "AnchorAction",
    "FieldAndDungeonEntranceEventRequestActor"];
const MECHANIC_PARAMS: &[&str] = &["IsIntendedForEventAppear", "DefeatedOrder", "ShootOrder", "TalkEventName"];

/// Enemy hash → what its defeat (or presence) drives besides room locks.
pub fn enemy_mechanics(root: &Value) -> HashMap<i128, Vec<String>> {
    let g = Graph::new(root);
    let actors = g.actors;
    // by_hash keeps the last actor of a hash; index_of the... last too (dict comprehension).
    let neighbours = |i: usize| -> Vec<usize> { let mut v = g.links_of(i); v.extend(g.incoming(g.hash(i))); v };
    let meaningful = |a: &Value| -> bool {
        let name = gs(a, "Gyaml");
        !(name.starts_with("Enemy_") || name.contains("Shutter") || INERT_LINKS.iter().any(|p| name.starts_with(p)))
    };
    let mut result = HashMap::new();
    for (ei, enemy) in actors.iter().enumerate() {
        if !gs(enemy, "Gyaml").starts_with("Enemy_") || int_of(enemy.get("Hash")).is_none() { continue; }
        let dynamic = enemy.get("Dynamic").filter(|d| d.is_object());
        let mut reasons: BTreeSet<String> = MECHANIC_PARAMS.iter()
            .filter(|k| pyv::not_none_false_empty(dynamic.and_then(|d| d.get(**k))))
            .map(|k| format!("param:{k}")).collect();
        for other in neighbours(ei) {
            let name = gs(&actors[other], "Gyaml");
            if name == "EventRequestActor" || name.starts_with("Obj_EnemyCounter") {
                let mut hops = vec![other];
                if name.starts_with("Obj_EnemyCounter") {
                    hops.extend(g.incoming(g.hash(other)).into_iter().filter(|&a| gs(&actors[a], "Gyaml") == "EventRequestActor"));
                }
                for hop in hops {
                    for a in neighbours(hop) {
                        let an = gs(&actors[a], "Gyaml");
                        if meaningful(&actors[a]) && an != "EventRequestActor" && !an.starts_with("Obj_EnemyCounter") {
                            reasons.insert(an.to_string());
                        }
                    }
                }
            } else if meaningful(&actors[other]) {
                reasons.insert(name.to_string());
            }
        }
        result.insert(g.hash(ei), reasons.into_iter().collect());
    }
    result
}

pub struct MapData { pub raw: Vec<u8>, pub root: Value, pub compressed: Vec<u8> }
pub type Maps = BTreeMap<String, MapData>;
/// Chest groups: gid → variants (insertion order).
pub type Groups = IndexMap<String, Vec<Value>>;

pub fn map_age(path: &str) -> Option<&'static str> {
    if path.contains("_Child_") { Some("child") } else if path.contains("_Adult_") { Some("adult") } else { None }
}

const COLOSSUS_CHILD_PLATEAU_ROCKS: &[u64] = &[17604351797179232812, 18089518693918851857, 2465861655194430312,
    16808421367294770117, 15615314528351978483, 12414690125675705208, 352697202323389437];
const KOKIRI_CHILD_ROCKS: &[u64] = &[16780156705177292663, 4164292104786619976, 12045642716728132811, 13219695470225186387];
const KOKIRI_ADULT_ROCKS: &[u64] = &[10656348214587939196, 5853846732169153879, 8931631613049749371, 13164882936498639212,
    802407974539353270, 15388836867476865988, 2657789777104100407, 5675403228854574159];
const BROKEN_SOURCES: &[u64] = &[11354987278416404894, 16274291912323313727, 14951295602089760727, 5803622411498968148,
    8694345348366441423, 14131098108744088630, 6542764537258522428, 15851182856759542692, 1454416379990914625,
    4199675919137048754, 16293430382336788523, 621843243819307036];

fn hash_in(actor: &Value, set: &[u64]) -> bool {
    // `actor.get('Hash') in frozenset` uses ==: a float hash equal to the int would match too.
    match actor.get("Hash") { Some(Value::Number(n)) => n.as_u64().map(|h| set.contains(&h)).unwrap_or(false), _ => false }
}

/// Inaccessible actors kept out of the shuffle and the logic.
pub fn inaccessible_child_actor(path: &str, actor: &Value) -> bool {
    if hash_in(actor, BROKEN_SOURCES) { return true; }
    if path.starts_with("Banc/KokiriForest/") {
        return match map_age(path) { Some("child") => hash_in(actor, KOKIRI_CHILD_ROCKS), Some("adult") => hash_in(actor, KOKIRI_ADULT_ROCKS), _ => false };
    }
    if map_age(path) != Some("child") { return false; }
    if path.starts_with("Banc/DeathMountainCrater/") { return true; }
    if path.starts_with("Banc/DesertColossus/") { return hash_in(actor, COLOSSUS_CHILD_PLATEAU_ROCKS); }
    match pos3(actor.get("Translate")) {
        Some(p) if path.starts_with("Banc/GerudoValley/") => p[0] < -15.0 && p[1] >= 80.0,
        _ => false,
    }
}

/// 'child' or 'adult' when every copy of a source is on that age's maps, else None.
pub fn source_age(variants: &[Value]) -> Option<&'static str> {
    let ages: HashSet<Option<&str>> = variants.iter().map(|v| {
        let r = gs(v, "resource");
        if r.starts_with("Banc/") { map_age(r) } else { None }
    }).collect();
    if ages.len() == 1 { ages.into_iter().next().unwrap() } else { None }
}

fn dist2(a: &[f64; 3], b: &[f64]) -> f64 {
    // sum((a - b) ** 2 for a, b in zip(position, point))
    let mut s = 0.0;
    for (x, y) in a.iter().zip(b.iter()) { let d = x - y; s += d * d; }
    s
}

pub static BLAST_WALL: Lazy<Regex> = Lazy::new(|| Regex::new(r"^Obj_.*Crack(Wall|Floor)").unwrap());
pub const BLAST_WALL_RADIUS: f64 = 3.0;
pub const BOMBS_GUARD: &str = "Souls|Bomb Bag";
pub const LENS_GUARD: &str = "Souls|Lens of Truth|Magic Meter";
static NEAR_GUARDS: Lazy<Vec<(Regex, f64, &'static str)>> = Lazy::new(|| vec![
    (Regex::new(r"^(Obj_SongOfTime(Block|Sign)|CheckAttentionActor_TimeBlock)").unwrap(), 10.0, "Souls|Ocarina|Song of Time"),
    (Regex::new(r"^Obj_(.*_)?HookShotTarget").unwrap(), 10.0, "Souls|Progressive Hookshot"),
    (Regex::new(r"^Obj_ScarecrowMarker").unwrap(), 10.0, "Souls|Progressive Hookshot|Ocarina"),
    (Regex::new(r"^Obj_.*GlassTruth").unwrap(), 8.0, LENS_GUARD),
    (Regex::new(r"^Obj_CandleStick_TimeExtinguish").unwrap(), 10.0, "Souls|Dins Fire|Magic Meter"),
    (Regex::new(r"^(Obj_.*Crack(Wall|Floor)|WallCrack_)").unwrap(), 6.0, BOMBS_GUARD),
]);

fn behind_wall(variant: &Value, walls: &[(Option<&str>, Vec<f64>)]) -> bool {
    let Some(position) = pos3(variant.get("position")) else { return false };
    let age = map_age(gs(variant, "resource"));
    walls.iter().any(|(wall_age, point)| (wall_age.is_none() || age.is_none() || *wall_age == age) && point.len() == 3
        && dist2(&position, point) <= BLAST_WALL_RADIUS * BLAST_WALL_RADIUS)
}

fn near_guards(variant: &Value, gimmicks: &[(Option<&str>, &'static str, f64, Vec<f64>)]) -> Vec<String> {
    let Some(position) = pos3(variant.get("position")) else { return vec![] };
    let age = map_age(gs(variant, "resource"));
    let set: BTreeSet<String> = gimmicks.iter().filter(|(ga, _, radius, point)| (ga.is_none() || age.is_none() || *ga == age)
        && point.len() == 3 && dist2(&position, point) <= radius * radius).map(|(_, g, _, _)| g.to_string()).collect();
    set.into_iter().collect()
}

fn floats(v: &Value) -> Vec<f64> { v.as_array().map(|a| a.iter().map(|x| pyv::num(x).unwrap_or(f64::NAN)).collect()).unwrap_or_default() }

pub const SAME_CHESTS: &[(&str, &str)] = &[("KokiriForest#4349272251343787229", "LostWood#17479747339356189279"),
    ("KakarikoVillage#13080955777249750889", "KakarikoVillage#11929552275106311978")];

pub fn merge_same_chests(groups: &mut Groups) {
    for (copy_id, original_id) in SAME_CHESTS {
        if groups.contains_key(*copy_id) && groups.contains_key(*original_id) {
            let moved = groups.shift_remove(*copy_id).unwrap();
            groups.get_mut(*original_id).unwrap().extend(moved);
        }
    }
}

/// Decoded maps, chest groups and enemy instances (read-only).
pub fn scan_maps(game: &GameFs, report: &dyn Fn(&str)) -> Result<(Maps, Groups, Vec<Value>)> {
    let mut maps = Maps::new();
    let mut groups = Groups::new();
    let mut enemies = vec![];
    let mut modules: HashMap<String, Value> = HashMap::new();
    let mut walls: HashMap<String, Vec<(Option<&str>, Vec<f64>)>> = HashMap::new();
    let mut gimmicks: HashMap<String, Vec<(Option<&str>, &'static str, f64, Vec<f64>)>> = HashMap::new();
    let names: Vec<String> = game.members.keys().filter(|p| p.starts_with("Banc/") && p.ends_with(".bcett.byml.zs")).cloned().collect();
    let read = |path: &String| -> Result<MapData> {
        let compressed = game.read(path)?;
        let raw = game.decompress(&compressed)?;
        let root = pyv::node_value(&crate::formats::byml::root_of(&raw)?);
        Ok(MapData { raw, root, compressed })
    };
    let read = crate::parallel::map(&names, read, |n| if n % 20 == 0 { report(&format!("Reading maps: {}/{}", n, names.len())); })?;
    for (path, MapData { raw, root, compressed }) in names.iter().zip(read) {
        let folder = path.split('/').nth(1).unwrap_or("").to_string();
        let room_locks = enemy_counter_locks(path, &root);
        let mechanics = enemy_mechanics(&root);
        let combat = {
            let mut read_module = |p: &str| -> Result<Value> {
                if !modules.contains_key(p) {
                    if !game.has(p) { bail!("Missing combat logic module: {p}"); }
                    modules.insert(p.to_string(), crate::ainb::load_dict(&game.read(p)?)?);
                }
                Ok(modules[p].clone())
            };
            super::combat::combat_dependencies(path, &root, &mut read_module)?
        };
        let age = map_age(path);
        for (actor_index, actor) in list_of(&root, "Actors").iter().enumerate() {
            if inaccessible_child_actor(path, actor) { continue; }
            let name = gs(actor, "Gyaml");
            let translate = actor.get("Translate").filter(|t| t.is_array());
            if BLAST_WALL.is_match(name) {
                if let Some(t) = translate { walls.entry(folder.clone()).or_default().push((age, floats(t))); }
            }
            for (pattern, radius, guard) in NEAR_GUARDS.iter() {
                if pattern.is_match(name) {
                    if let Some(t) = translate { gimmicks.entry(folder.clone()).or_default().push((age, guard, *radius, floats(t))); }
                }
            }
            let Some(h) = int_of(actor.get("Hash")) else { continue };
            let hs = pyv::int_str(&actor["Hash"]);
            let empty = serde_json::Map::new();
            let dynamic = dict_of(actor, "Dynamic").unwrap_or(&empty);
            if (name.starts_with("Obj_TBox") || (folder == "Market" && is_treasure_game_reward(name, &hs)))
                && dynamic.get("Drop__DropActor").map(|v| v.is_string()).unwrap_or(false) {
                groups.entry(format!("{folder}#{hs}")).or_default().push(json!({
                    "resource": path, "index": actor_index, "actor": name, "folder": folder,
                    "hash": hs, "before": dynamic["Drop__DropActor"], "dynamic": Value::Object(dynamic.clone()),
                    "position": actor.get("Translate").cloned().unwrap_or(Value::Null)}));
            } else if name.starts_with("Enemy_") {
                enemies.push(json!({"resource": path, "index": actor_index, "actor": name, "folder": folder,
                    "hash": hs, "presence": actor.get("Presence").cloned().unwrap_or(Value::Null),
                    "locks": room_locks.get(&h).cloned().unwrap_or_default(),
                    "mechanics": mechanics.get(&h).cloned().unwrap_or_default(),
                    "combat": combat.get(&h).cloned().unwrap_or_default()}));
            }
        }
        maps.insert(path.clone(), MapData { raw, root, compressed });
    }
    merge_same_chests(&mut groups);
    for variants in groups.values_mut() {
        for variant in variants.iter_mut() {
            let folder = gs(variant, "folder").to_string();
            let bw = behind_wall(variant, walls.get(&folder).map(|v| v.as_slice()).unwrap_or(&[]));
            let ng = near_guards(variant, gimmicks.get(&folder).map(|v| v.as_slice()).unwrap_or(&[]));
            pyv::set_key(variant, "behind_wall", Value::Bool(bw));
            pyv::set_key(variant, "near_guards", pyv::strs(ng));
        }
    }
    Ok((maps, groups, enemies))
}

// ------------------------------------------------------------------ matching
pub fn junk_reason(variants: &[Value]) -> Option<&'static str> {
    let first = &variants[0];
    if folder_areas(gs(first, "folder")).is_none() { return Some("remake_only_area"); }
    let befores: HashSet<String> = variants.iter().map(|v| v["before"].to_string()).collect();
    let actors: HashSet<&str> = variants.iter().map(|v| gs(v, "actor")).collect();
    if befores.len() != 1 || actors.len() != 1 { return Some("variant_mismatch"); }
    let resources: HashSet<&str> = variants.iter().map(|v| gs(v, "resource")).collect();
    if resources.len() != variants.len() { return Some("ambiguous_hash"); }
    for variant in variants {
        let dynamic = &variant["dynamic"];
        let first_prize = gs(variant, "folder") == "Market"
            && is_treasure_game_reward(gs(variant, "actor"), gs(variant, "hash"))
            && gs(variant, "before") == "Obj_Heart_Piece"
            && dynamic.get("GetEventName").and_then(Value::as_str) == Some(TREASURE_GAME_EVENT);
        if pyv::opt_truthy(dynamic.get("IsEnableRepeatOpen")) && !first_prize { return Some("repeatable"); }
        if dynamic.get("Drop__CheckActor").is_some() || dynamic.get("Drop__DropActor_Substitute").is_some() { return Some("substitution_rule"); }
    }
    None
}

const MIDO_CHESTS: &[&str] = &["KF Midos Bottom Left Chest", "KF Midos Bottom Right Chest", "KF Midos Top Left Chest", "KF Midos Top Right Chest"];
pub static KNOWN_CHEST_GROUPS: Lazy<Vec<(String, Vec<&'static str>)>> = Lazy::new(|| {
    let mut v: Vec<(String, Vec<&'static str>)> = [10831981390482426294u64, 4555665598794293658, 9725242744547055868, 12786193094758345086]
        .iter().map(|i| (format!("KokiriForest#{i}"), MIDO_CHESTS.to_vec())).collect();
    v.push(("FireTemple#5634724236470386190".into(), vec!["Fire Temple Near Boss Chest"]));
    v.push(("ForestTemple#1171460703078800858".into(), vec!["Forest Temple First Room Chest"]));
    v
});

pub const CHEST_RULE_EVENTS: &[(&str, &str)] = &[
    ("HyruleField#2967378296224661060", "HF Fairy Memory Chest"),
    ("KakarikoVillage#free#13389209437182306002", "Kak Windmill Heart Piece"),
    ("KakarikoVillage#free#17926402522258180222", "Kak Impas House Heart Piece"),
    ("GoronCity#10944569637726152230", "GC Lower Ledge Chests"),
    ("GoronCity#9159710900681116662", "GC Lower Ledge Chests"),
    ("GoronCity#4402942101476009858", "GC Hammer Rock Chest"),
    ("GoronCity#14647422914070455120", "GC Maze Rocks"),
    ("GoronCity#1176975953041865014", "GC Maze Rocks"),
    ("GoronCity#3870071239709713434", "GC Silver Rock Chest"),
    ("HyruleField#17445672702269453589", "LLR Ruins Hookshot Chest"),
];

/// Members of the logic rule of a matched chest: its own event, else its AP locations.
pub fn rule_members(entry: &Value) -> Vec<String> {
    let id = gs(entry, "id");
    if let Some((_, event)) = CHEST_RULE_EVENTS.iter().find(|(g, _)| *g == id) { return vec![format!("Souls|{event}")]; }
    list_of(entry, "ap").iter().filter_map(|x| x.as_str().map(String::from)).collect()
}

pub fn chest_guards(variants: &[Value]) -> Vec<String> {
    let mut guards = vec![];
    if gs(&variants[0], "actor").starts_with("Obj_TBox_GlassTruth") { guards.push(LENS_GUARD.to_string()); }
    if variants.iter().any(|v| pyv::opt_truthy(v.get("behind_wall"))) { guards.push(BOMBS_GUARD.to_string()); }
    guards
}

fn add_near_guards(entry: &mut Value) {
    let mut guards: Vec<Value> = entry["guards"].as_array().cloned().unwrap_or_default();
    for variant in list_of(entry, "variants") {
        for guard in list_of(variant, "near_guards") {
            if !guards.contains(guard) { guards.push(guard.clone()); }
        }
    }
    entry["guards"] = Value::Array(guards);
}

fn update(entry: &mut Value, pairs: Vec<(&str, Value)>) { for (k, v) in pairs { entry[k] = v; } }

/// Map every chest group to AP locations. Returns (matches, unmatched AP chests).
pub fn match_locations(groups: &Groups, data: &World, logic: &Logic, mode: &str) -> Result<(IndexMap<String, Value>, Vec<String>)> {
    let mut ap_chests: BTreeMap<String, (Option<String>, Vec<String>)> = BTreeMap::new();
    for location in logic.location_names() {
        if data.location_type(&location).as_deref() != Some("Chest") { continue; }
        let areas = data.location_areas(&location);
        if areas.iter().any(|a| a == "Master Quest") && !areas.iter().any(|a| a == "Vanilla") { continue; }
        ap_chests.insert(location.clone(), (data.vanilla_item(&location), areas));
    }
    let mut used: HashSet<String> = HashSet::new();
    let mut result: IndexMap<String, Value> = IndexMap::new();
    let mut pending: Vec<String> = vec![];   // insertion order of `pending` (sorted gids)
    let mut gids: Vec<&String> = groups.keys().collect();
    gids.sort();
    for group_id in gids {
        let variants = &groups[group_id];
        let reason = junk_reason(variants);
        let folder = gs(&variants[0], "folder").to_string();
        let item = actor_item(gs(&variants[0], "before"), &folder);
        let entry = json!({"id": group_id, "folder": folder, "hash": variants[0]["hash"], "actor": variants[0]["actor"],
            "before": variants[0]["before"], "vanilla": item, "variants": variants,
            "event": variants[0]["dynamic"].get("GetEventName").cloned().unwrap_or(Value::Null),
            "dungeon": dungeons::folder_ap_dungeon(&folder), "kind": "junk", "ap": [], "reason": reason,
            "guards": chest_guards(variants)});
        result.insert(group_id.clone(), entry);
        if reason.is_none() && group_id == TREASURE_GAME_REWARD && ap_chests.contains_key(TREASURE_GAME_LOCATION) {
            update(result.get_mut(group_id).unwrap(), vec![("kind", json!("exact")), ("ap", json!([TREASURE_GAME_LOCATION]))]);
            used.insert(TREASURE_GAME_LOCATION.into());
        } else if reason.is_none() {
            pending.push(group_id.clone());
        }
    }
    let candidates = |used: &HashSet<String>, item: &str, areas: Option<&[&str]>| -> Vec<String> {
        ap_chests.iter().filter(|(l, (v, cats))| !used.contains(*l) && v.as_deref() == Some(item)
            && areas.map(|a| a.iter().any(|x| cats.iter().any(|c| c == x))).unwrap_or(true)).map(|(l, _)| l.clone()).collect()
    };
    // 0. Chests identified physically.
    for (group_id, locations) in KNOWN_CHEST_GROUPS.iter() {
        if !pending.contains(group_id) { continue; }
        let options: Vec<&&str> = locations.iter().filter(|l| ap_chests.contains_key(**l) && !used.contains(**l)).collect();
        if result[group_id]["kind"] == "junk" && options.len() == locations.len() {
            let members = KNOWN_CHEST_GROUPS.iter().filter(|(g, ls)| ls == locations && pending.contains(g)).count();
            if members == locations.len() {
                update(result.get_mut(group_id).unwrap(), vec![("kind", json!("group")), ("ap", json!(locations)), ("reason", Value::Null)]);
            }
        }
    }
    for gid in &pending {
        let e = &result[gid];
        if KNOWN_CHEST_GROUPS.iter().any(|(g, _)| g == gid) && e["kind"] == "group" {
            for l in list_of(e, "ap") { used.insert(l.as_str().unwrap().to_string()); }
        }
    }
    // 1. Same item in the same area, 1 ↔ 1; then a unique game-wide match.
    let mut by_key: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for gid in &pending {
        let e = &result[gid];
        by_key.entry((gs(e, "vanilla").to_string(), gs(e, "folder").to_string())).or_default().push(gid.clone());
    }
    for ((item, folder), entries) in &by_key {
        let options = candidates(&used, item, folder_areas(folder));
        if entries.len() == 1 && options.len() == 1 {
            update(result.get_mut(&entries[0]).unwrap(), vec![("kind", json!("exact")), ("ap", json!(options)), ("reason", Value::Null)]);
            used.insert(options[0].clone());
        }
    }
    for ((item, _folder), entries) in &by_key {
        if entries.iter().any(|g| result[g]["kind"] != "junk") || item.starts_with("Remake: ") { continue; }
        let options = candidates(&used, item, None);
        let same_item = pending.iter().filter(|g| gs(&result[*g], "vanilla") == item && result[*g]["kind"] == "junk").count();
        if entries.len() == 1 && options.len() == 1 && same_item == 1 {
            update(result.get_mut(&entries[0]).unwrap(), vec![("kind", json!("exact")), ("ap", json!(options)), ("reason", Value::Null)]);
            used.insert(options[0].clone());
        }
    }
    // 2. k interchangeable chests with the same item in the same area.
    for ((item, folder), entries) in &by_key {
        let entries: Vec<&String> = entries.iter().filter(|g| result[*g]["kind"] == "junk").collect();
        if entries.is_empty() { continue; }
        let options = candidates(&used, item, folder_areas(folder));
        if entries.len() == options.len() && options.len() > 1 {
            for g in &entries {
                update(result.get_mut(*g).unwrap(), vec![("kind", json!("group")), ("ap", json!(options)), ("reason", Value::Null)]);
            }
            used.extend(options);
        }
    }
    // 3. Optional heuristic: remaining chests ↔ remaining chests of the area.
    if mode == "scene" {
        let mut by_folder: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for gid in &pending {
            if result[gid]["kind"] == "junk" { by_folder.entry(gs(&result[gid], "folder").to_string()).or_default().push(gid.clone()); }
        }
        let mut names: Vec<String> = logic.location_names().into_iter().collect();
        names.sort();
        for (folder, entries) in &by_folder {
            let fa = folder_areas(folder).unwrap_or(&[]);
            let options: Vec<String> = ap_chests.iter().filter(|(l, (v, cats))| !used.contains(*l)
                && fa.iter().any(|x| cats.iter().any(|c| c == x))
                && !v.as_deref().map(|v| v.starts_with("Small Key") || v.starts_with("Boss Key")).unwrap_or(false))
                .map(|(l, _)| l.clone()).collect();
            if !options.is_empty() {
                for g in entries {
                    let e = result.get_mut(g).unwrap();
                    update(e, vec![("kind", json!("group")), ("ap", json!(options)), ("reason", Value::Null)]);
                    add_near_guards(e);
                }
                used.extend(options);
            } else {
                let area: Vec<String> = names.iter().filter(|l| {
                    let areas = data.location_areas(l);
                    fa.iter().any(|x| areas.iter().any(|c| c == x))
                        && !(areas.iter().any(|a| a == "Master Quest") && !areas.iter().any(|a| a == "Vanilla"))
                        && !matches!(data.location_type(l).as_deref(), Some("HintStone") | Some("Hint") | Some("Drop") | Some("Event"))
                }).cloned().collect();
                if !area.is_empty() {
                    for g in entries {
                        let e = result.get_mut(g).unwrap();
                        update(e, vec![("kind", json!("area")), ("ap", json!(area)), ("reason", Value::Null)]);
                        add_near_guards(e);
                    }
                }
            }
        }
    }
    for gid in &pending {
        let e = result.get_mut(gid).unwrap();
        if e["kind"] == "junk" && !pyv::truthy(&e["reason"]) { e["reason"] = json!("no_reliable_ap_match"); }
    }
    let unmatched: Vec<String> = ap_chests.keys().filter(|l| !used.contains(*l)).cloned().collect();
    Ok((result, unmatched))
}

pub fn coverage_summary(matches: &IndexMap<String, Value>) -> Value {
    let count = |k: &str| matches.values().filter(|e| e["kind"] == k).count();
    let mut reasons: BTreeMap<String, i64> = BTreeMap::new();
    for e in matches.values().filter(|e| e["kind"] == "junk") {
        // Counter keys: the reason (None prints as null in JSON, sorted by Python... reasons are str here).
        *reasons.entry(e["reason"].as_str().unwrap_or("None").to_string()).or_default() += 1;
    }
    json!({"groups": matches.len(), "exact": count("exact"), "group": count("group"), "area": count("area"),
           "junk_only": count("junk"), "junk_reasons": reasons})
}

pub fn _unused() -> Result<()> { Err(anyhow!("")) }
