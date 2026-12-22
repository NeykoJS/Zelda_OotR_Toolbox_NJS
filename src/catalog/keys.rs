//! Dungeon keys, maps and compasses: AP item names and actor names (catalog/keys.py).
use super::dungeons::{dungeon_folder, folder_dungeon};
use anyhow::{bail, Result};

pub const RING_PREFIX: &str = "Item_KeyRing_";
pub const BOSS_PREFIX: &str = "Item_BossKey_";
pub const MAP_PREFIX: &str = "Item_Map_";
pub const COMPASS_PREFIX: &str = "Item_Compass_";
/// Bool kinds: kind → (AP item kind, DungeonInfo Bool, model).
pub const BOOL_KINDS: &[(&str, (&str, &str, &str))] = &[
    ("boss", ("Boss Key", "IsGetBossKey", "Item_Dungeon_BossKey")),
    ("map", ("Map", "IsGetMap", "Item_Dungeon_Map")),
    ("compass", ("Compass", "IsGetCompass", "Item_Dungeon_Compass")),
];
pub const PREFIX_KIND: &[(&str, &str)] = &[(RING_PREFIX, "ring"), (BOSS_PREFIX, "boss"), (MAP_PREFIX, "map"), (COMPASS_PREFIX, "compass")];
pub const APPLIED_PREFIX: &str = "RandoKeyRing.";
pub const SMALL_KEY_MODEL: &str = "Item_Dungeon_SmallKey";
pub const BOSS_KEY_MODEL: &str = "Item_Dungeon_BossKey";
/// Dungeons with small keys (AP vanilla count) — Python dict order.
pub const RING_DUNGEONS: &[(&str, i64)] = &[
    ("ForestTemple", 5), ("FireTemple", 8), ("WaterTemple", 6), ("ShadowTemple", 5), ("SpiritTemple", 5),
    ("BottomOfTheWell", 3), ("GerudoTrainingGround", 9), ("InsideGanonCastle", 2),
];
pub const BOSS_KEY_DUNGEONS: &[&str] = &["ForestTemple", "FireTemple", "WaterTemple", "ShadowTemple", "SpiritTemple"];
pub const MAP_DUNGEONS: &[&str] = &["InsideTheDekuTree", "DodongoCavern", "InsideJabuJabuBelly", "ForestTemple", "FireTemple",
    "WaterTemple", "ShadowTemple", "SpiritTemple", "BottomOfTheWell", "IceCavern"];
pub const FRENCH_DUNGEONS: &[(&str, &str)] = &[
    ("ForestTemple", "Temple de la Forêt"), ("FireTemple", "Temple du Feu"), ("WaterTemple", "Temple de l’Eau"),
    ("ShadowTemple", "Temple de l’Ombre"), ("SpiritTemple", "Temple de l’Esprit"),
    ("BottomOfTheWell", "Puits de Cocorico"), ("GerudoTrainingGround", "Gymnase Gerudo"),
    ("InsideGanonCastle", "Château de Ganon"), ("InsideTheDekuTree", "Arbre Mojo"),
    ("DodongoCavern", "Caverne Dodongo"), ("InsideJabuJabuBelly", "Ventre de Jabu-Jabu"), ("IceCavern", "Caverne Polaire"),
];
pub const ENGLISH_DUNGEONS: &[(&str, &str)] = &[
    ("ForestTemple", "Forest Temple"), ("FireTemple", "Fire Temple"), ("WaterTemple", "Water Temple"),
    ("ShadowTemple", "Shadow Temple"), ("SpiritTemple", "Spirit Temple"), ("BottomOfTheWell", "Bottom of the Well"),
    ("GerudoTrainingGround", "Gerudo Training Ground"), ("InsideGanonCastle", "Ganon's Castle"),
    ("InsideTheDekuTree", "Deku Tree"), ("DodongoCavern", "Dodongo's Cavern"), ("InsideJabuJabuBelly", "Jabu-Jabu's Belly"),
    ("IceCavern", "Ice Cavern"),
];
pub const SHORT_FOLDER: &[(&str, &str)] = &[("BottomOfTheWell", "Well"), ("GerudoTrainingGround", "GTG"), ("InsideGanonCastle", "Ganon"),
    ("InsideTheDekuTree", "Deku"), ("DodongoCavern", "Dodongo"), ("InsideJabuJabuBelly", "Jabu")];
pub const TRACKED_BOSS_KEYS: &[&str] = &["ForestTemple", "FireTemple", "WaterTemple", "ShadowTemple", "SpiritTemple", "InsideGanonCastle"];

pub fn ring_count(folder: &str) -> Option<i64> { RING_DUNGEONS.iter().find(|(f, _)| *f == folder).map(|(_, n)| *n) }

pub fn total_keys(held: &str) -> Result<String> {
    match held.strip_suffix("SmallKeyNum") {
        Some(base) if held.ends_with(".SmallKeyNum") => Ok(format!("{base}SmallKeyTotalNum")),
        _ => bail!("Not a held key count: {held}"),
    }
}

fn dname(folder: &str) -> &str { folder_dungeon(folder).unwrap_or(folder) }
pub fn ring_item(folder: &str) -> String { format!("Small Key Ring ({})", dname(folder)) }
pub fn small_key_item(folder: &str) -> String { format!("Small Key ({})", dname(folder)) }
pub fn is_ring(item: &str) -> bool { item.starts_with("Small Key Ring (") }

/// Dungeon folder of a key item ("Small Key Ring (X)", "Boss Key (X)"…).
pub fn item_folder(item: &str) -> Result<&'static str> {
    let inner = item.find('(').map(|i| &item[i + 1..item.len().saturating_sub(1)]).unwrap_or("");
    dungeon_folder(inner).ok_or_else(|| anyhow::anyhow!("KeyError: {inner}"))
}

fn short(folder: &str) -> &str { SHORT_FOLDER.iter().find(|(f, _)| *f == folder).map(|(_, s)| *s).unwrap_or(folder) }
pub fn ring_actor(folder: &str) -> String { format!("{RING_PREFIX}{}", short(folder)) }
pub fn boss_actor(folder: &str) -> String { format!("{BOSS_PREFIX}{}", short(folder)) }
pub fn map_actor(folder: &str) -> String { format!("{MAP_PREFIX}{}", short(folder)) }
pub fn compass_actor(folder: &str) -> String { format!("{COMPASS_PREFIX}{}", short(folder)) }

/// Own actor of a "Map (X)"/"Compass (X)" AP item, or None.
pub fn dungeon_item_actor(item: &str) -> Option<String> {
    for (kind, make) in [("Map (", map_actor as fn(&str) -> String), ("Compass (", compass_actor)] {
        if let Some(rest) = item.strip_prefix(kind) {
            let name = &rest[..rest.len().saturating_sub(1)];
            if let Some(folder) = dungeon_folder(name) {
                if MAP_DUNGEONS.contains(&folder) { return Some(make(folder)); }
            }
        }
    }
    None
}

pub fn actor_kind(actor: &str) -> Option<&'static str> {
    PREFIX_KIND.iter().find(|(p, _)| actor.starts_with(p)).map(|(_, k)| *k)
}

pub fn specific_actor(item: &str) -> Result<String> {
    if is_ring(item) { return Ok(ring_actor(item_folder(item)?)); }
    if item.starts_with("Boss Key (") { return Ok(boss_actor(item_folder(item)?)); }
    dungeon_item_actor(item).ok_or_else(|| anyhow::anyhow!("Not a dungeon item: {item}"))
}

pub fn actor_folder(actor: &str) -> Option<&'static str> {
    for (prefix, _) in PREFIX_KIND {
        if let Some(name) = actor.strip_prefix(prefix) {
            let folder = SHORT_FOLDER.iter().find(|(_, s)| *s == name).map(|(f, _)| *f).unwrap_or(name);
            return super::dungeons::FOLDER_DUNGEON.iter().find(|(f, _)| *f == folder).map(|(f, _)| *f);
        }
    }
    None
}

pub fn key_actor_item(actor: &str) -> Option<String> {
    let folder = actor_folder(actor)?;
    let kind = actor_kind(actor)?;
    let name = if kind == "ring" { "Small Key Ring" } else { BOOL_KINDS.iter().find(|(k, _)| *k == kind).map(|(_, v)| v.0).unwrap() };
    Some(format!("{name} ({})", dname(folder)))
}

pub fn is_key_actor(actor: &str) -> bool { key_actor_item(actor).is_some() }
