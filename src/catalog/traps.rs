//! Fake item traps: planner names, pouch actors and saved flags (catalog/traps.py).
use anyhow::{bail, Result};

pub const PREFIX: &str = "Trap: ";
pub const ACTOR_PREFIX: &str = "Item_Trap_";
pub const SPRUNG_PREFIX: &str = "RandoTrap.";
pub const SENSOR_ACTOR: &str = "RandoIceTrapSensor";

pub const TRAPPED: &[(&str, (&str, &str))] = &[
    ("Progressive Hookshot", ("Hookshot", "Item_Hookshot")),
    ("Bow", ("Bow", "Item_Range_Bow")),
    ("Slingshot", ("Slingshot", "Item_Range_SlingShot")),
    ("Boomerang", ("Boomerang", "Item_Boomerang")),
    ("Bomb Bag", ("BombBag", "Item_BombBag_Small")),
    ("Megaton Hammer", ("Hammer", "Item_Hammer")),
    ("Iron Boots", ("IronBoots", "Item_HeavyBoot")),
    ("Hover Boots", ("HoverBoots", "Item_HoverBoot")),
    ("Progressive Strength Upgrade", ("Strength", "Item_Gauntlet_Goron")),
    ("Progressive Scale", ("Scale", "Item_Scale_Silver")),
    ("Lens of Truth", ("Lens", "Item_GlassTruth")),
    ("Magic Meter", ("Magic", "Item_FairyBless_MP")),
    ("Fire Arrows", ("FireArrows", "Item_Arrow_Fire")),
    ("Ice Arrows", ("IceArrows", "Item_Arrow_Ice")),
    ("Light Arrows", ("LightArrows", "Item_Arrow_Light")),
    ("Dins Fire", ("DinsFire", "Item_DinFire")),
    ("Farores Wind", ("FaroresWind", "Item_FaroreWind")),
    ("Nayrus Love", ("NayrusLove", "Item_NayruLove")),
    ("Ocarina", ("Ocarina", "Item_Ocarina_Fairy")),
    ("Kokiri Sword", ("KokiriSword", "Item_Sword_Kokiri")),
    ("Mirror Shield", ("MirrorShield", "Item_Shield_Mirror")),
    ("Goron Tunic", ("GoronTunic", "Obj_Armor_Goron")),
    ("Zora Tunic", ("ZoraTunic", "Obj_Armor_Zora")),
    ("Stone of Agony", ("Agony", "Item_AgonyStone")),
];
pub const EXTRA_TRAPPED: &[(&str, (&str, &str))] = &[
    ("Kokiri Emerald", ("KokiriEmerald", "Item_Stone_Forest")),
    ("Goron Ruby", ("GoronRuby", "Item_Stone_Fire")),
    ("Zora Sapphire", ("ZoraSapphire", "Item_Stone_Water")),
    ("Forest Medallion", ("ForestMedallion", "Item_Medal_Forest")),
    ("Fire Medallion", ("FireMedallion", "Item_Medal_Fire")),
    ("Water Medallion", ("WaterMedallion", "Item_Medal_Water")),
    ("Shadow Medallion", ("ShadowMedallion", "Item_Medal_Shadow")),
    ("Spirit Medallion", ("SpiritMedallion", "Item_Medal_Spirit")),
    ("Light Medallion", ("LightMedallion", "Item_Medal_Light")),
    ("Zeldas Lullaby", ("Lullaby", "Item_Melody_ZeldaLullaby")),
    ("Eponas Song", ("EponaSong", "Item_Melody_EponaSong")),
    ("Sarias Song", ("SariaSong", "Item_Melody_SariaSong")),
    ("Suns Song", ("SunSong", "Item_Melody_SunSong")),
    ("Song of Time", ("TimeSong", "Item_Melody_TimeSong")),
    ("Song of Storms", ("StormSong", "Item_Melody_StormSong")),
    ("Minuet of Forest", ("Minuet", "Item_Melody_ForestMinuet")),
    ("Bolero of Fire", ("Bolero", "Item_Melody_FireBolero")),
    ("Serenade of Water", ("Serenade", "Item_Melody_WaterSerenade")),
    ("Requiem of Spirit", ("Requiem", "Item_Melody_SpiritRequiem")),
    ("Nocturne of Shadow", ("Nocturne", "Item_Melody_ShadowNocturne")),
    ("Prelude of Light", ("Prelude", "Item_Melody_LightPrelude")),
];
pub const COPY_MARK: &str = " #";

fn trapped(item: &str) -> Option<(&'static str, &'static str)> {
    TRAPPED.iter().find(|(i, _)| *i == item).map(|(_, v)| *v)
}

fn all_trapped(item: &str) -> Option<(&'static str, &'static str)> {
    trapped(item).or_else(|| EXTRA_TRAPPED.iter().find(|(i, _)| *i == item).map(|(_, v)| *v))
}

pub fn levels(level: &str) -> Option<usize> {
    match level { "none" => Some(0), "some" => Some(1), "plentiful" => Some(2), _ => None }
}

/// Planner name of fake copy number `copy` of `item`.
pub fn trap_item(item: &str, copy: u32) -> Result<String> {
    if all_trapped(item).is_none() || !(copy == 1 || copy == 2) || (copy == 2 && trapped(item).is_none()) {
        bail!("No trap for: {item} (copy {copy})");
    }
    Ok(format!("{PREFIX}{item}{}", if copy == 1 { String::new() } else { format!("{COPY_MARK}{copy}") }))
}

pub fn is_trap_item(item: &str) -> bool { item.starts_with(PREFIX) }

fn split(trap: &str) -> Result<(String, u32)> {
    let Some(mut name) = trap.strip_prefix(PREFIX).map(|s| s.to_string()) else { bail!("Not a trap: {trap}") };
    let mut copy = 1;
    let chars: Vec<char> = name.chars().collect();
    if chars.len() >= 3 && chars[chars.len() - 3..chars.len() - 1].iter().collect::<String>() == COPY_MARK
        && chars[chars.len() - 1].is_ascii_digit() {
        copy = chars[chars.len() - 1].to_digit(10).unwrap();
        name = chars[..chars.len() - 3].iter().collect();
    }
    if all_trapped(&name).is_none() || trap_item(&name, copy).ok().as_deref() != Some(trap) {
        bail!("Not a trap: {trap}");
    }
    Ok((name, copy))
}

pub fn trapped_item(trap: &str) -> Result<String> { Ok(split(trap)?.0) }

pub fn trap_actor(trap: &str) -> Result<String> {
    let (item, copy) = split(trap)?;
    Ok(format!("{ACTOR_PREFIX}{}{}", all_trapped(&item).unwrap().0, if copy == 1 { String::new() } else { copy.to_string() }))
}

fn code_trap(code: &str) -> Option<String> {
    for (item, (c, _)) in TRAPPED.iter().chain(EXTRA_TRAPPED.iter()) {
        if *c == code { return trap_item(item, 1).ok(); }
    }
    for (item, (c, _)) in TRAPPED {
        if format!("{c}2") == code { return trap_item(item, 2).ok(); }
    }
    None
}

pub fn is_trap_actor(actor: &str) -> bool {
    actor.strip_prefix(ACTOR_PREFIX).map(|c| code_trap(c).is_some()).unwrap_or(false)
}

pub fn actor_trap(actor: &str) -> Result<String> {
    actor.strip_prefix(ACTOR_PREFIX).and_then(code_trap).ok_or_else(|| anyhow::anyhow!("Not a trap actor: {actor}"))
}

pub fn model_actor(trap: &str) -> Result<&'static str> {
    Ok(all_trapped(&trapped_item(trap)?).unwrap().1)
}

/// Traps of option value `level` for `pool`, most important first.
pub fn planned_traps(pool: &[String], level: &str) -> Result<Vec<String>> {
    let copies = levels(level).ok_or_else(|| anyhow::anyhow!("KeyError: {level}"))?;
    let majors: Vec<&str> = TRAPPED.iter().map(|(i, _)| *i).filter(|i| pool.iter().any(|p| p == i)).collect();
    let mut traps = vec![];
    if copies > 0 { for i in &majors { traps.push(trap_item(i, 1)?); } }
    if copies >= 2 {
        for (i, _) in EXTRA_TRAPPED { traps.push(trap_item(i, 1)?); }
        for i in &majors { traps.push(trap_item(i, 2)?); }
    }
    Ok(traps)
}

pub fn sprung_flag(actor: &str) -> String { format!("{SPRUNG_PREFIX}{}", actor.strip_prefix(ACTOR_PREFIX).unwrap_or(actor)) }
