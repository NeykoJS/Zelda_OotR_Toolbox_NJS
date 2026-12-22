//! Item icons read from the player's own game (UI/Tex/Icon/*.bntx.zs), decoded once into
//! state_dir/icons as PNG (game_overlay.ICONS / icon_extract.py). Nothing from the game ships.
use crate::game::gamefs::GameFs;
use anyhow::Result;
use std::path::{Path, PathBuf};

pub const EQUIPMENT: u32 = 0x5f84b0;
pub const ITEMS: u32 = 0xa9814a;
pub const MAGIC: u32 = 0x8466b0;

/// The file-select grid: (item, French label, levels, colour).
pub const GRID: [[(&str, &str, i64, u32); 9]; 3] = [
    [("Kokiri Sword", "Épée Kokiri", 1, EQUIPMENT), ("Biggoron Sword", "Épée de Biggoron", 1, EQUIPMENT), ("Deku Shield", "Bouclier Mojo", 1, EQUIPMENT),
     ("Hylian Shield", "Bouclier hylien", 1, EQUIPMENT), ("Mirror Shield", "Bouclier miroir", 1, EQUIPMENT), ("Iron Boots", "Bottes de plomb", 1, EQUIPMENT),
     ("Hover Boots", "Bottes des airs", 1, EQUIPMENT), ("Progressive Strength Upgrade", "Force", 3, EQUIPMENT), ("Progressive Scale", "Écaille", 2, EQUIPMENT)],
    [("Slingshot", "Lance-pierre", 3, ITEMS), ("Bow", "Arc", 3, ITEMS), ("Bomb Bag", "Sac de bombes", 3, ITEMS),
     ("Progressive Hookshot", "Grappin", 2, ITEMS), ("Boomerang", "Boomerang", 1, ITEMS), ("Megaton Hammer", "Masse des Titans", 1, ITEMS),
     ("Lens of Truth", "Monocle de Vérité", 1, ITEMS), ("Ocarina", "Ocarina", 2, ITEMS), ("Bottle", "Flacons", 4, ITEMS)],
    [("Magic Meter", "Magie", 2, MAGIC), ("Dins Fire", "Feu de Din", 1, MAGIC), ("Farores Wind", "Vent de Farore", 1, MAGIC),
     ("Nayrus Love", "Amour de Nayru", 1, MAGIC), ("Fire Arrows", "Flèches de feu", 1, MAGIC), ("Ice Arrows", "Flèches de glace", 1, MAGIC),
     ("Light Arrows", "Flèches de lumière", 1, MAGIC), ("Zeldas Letter", "Lettre de Zelda", 1, ITEMS), ("Stone of Agony", "Pierre de Souffrance", 1, ITEMS)],
];

pub const STONES: [(&str, &str, u32); 3] = [("Kokiri Emerald", "Émeraude Kokiri", 0x3fb950), ("Goron Ruby", "Rubis Goron", 0xd9434e), ("Zora Sapphire", "Saphir Zora", 0x3b86e0)];
/// Clockwise from the top, as the game's medallion ring.
pub const MEDALLIONS: [(&str, &str, u32); 6] = [("Light Medallion", "Lumière", 0xd9c241), ("Forest Medallion", "Forêt", 0x44b54d), ("Fire Medallion", "Feu", 0xd65238),
    ("Water Medallion", "Eau", 0x3b80d9), ("Spirit Medallion", "Esprit", 0xde9331), ("Shadow Medallion", "Ombre", 0x8e55c9)];
pub const SONGS: [(&str, &str, u32); 12] = [
    ("Zeldas Lullaby", "Berceuse de Zelda", 0xd8c448), ("Eponas Song", "Chant d'Épona", 0xd67b38), ("Sarias Song", "Chant de Saria", 0x46b34f),
    ("Suns Song", "Chant du soleil", 0xe0a938), ("Song of Time", "Chant du temps", 0x5ca8d6), ("Song of Storms", "Chant des tempêtes", 0x8e9aa6),
    ("Minuet of Forest", "Menuet des bois", 0x46b34f), ("Bolero of Fire", "Boléro du feu", 0xd45538), ("Serenade of Water", "Sérénade de l'eau", 0x3b7ed6),
    ("Requiem of Spirit", "Requiem des esprits", 0xd99436), ("Nocturne of Shadow", "Nocturne de l'ombre", 0x8c56c4), ("Prelude of Light", "Prélude de la lumière", 0xd8c448),
];

/// Game icons per level; level 0 (missing) shows the first one greyed.
pub fn icon_names(item: &str) -> &'static [&'static str] {
    match item {
        "Kokiri Sword" => &["Weapon_Sword_Kokiri"], "Biggoron Sword" => &["Weapon_Sword_Biggoron"],
        "Deku Shield" => &["Weapon_Shield_Deku"], "Hylian Shield" => &["Weapon_Shield_Hylian"], "Mirror Shield" => &["Weapon_Shield_Mirror"],
        "Iron Boots" => &["Armor_Adult_HeavyBoot"], "Hover Boots" => &["Armor_Adult_HoverBoot"],
        "Progressive Strength Upgrade" => &["Armor_Child_Gauntlet_Goron", "Armor_Adult_Gauntlet_Silver", "Armor_Adult_Gauntlet_Gold"],
        "Progressive Scale" => &["Item_Scale_Silver", "Item_Scale_Gold"],
        "Slingshot" => &["Weapon_Range_SlingShot", "Item_BulletBag_Medium", "Item_BulletBag_Large"],
        "Bow" => &["Weapon_Range_Bow", "Item_Quiver_Medium", "Item_Quiver_Large"],
        "Bomb Bag" => &["Item_BombBag_Small", "Item_BombBag_Medium", "Item_BombBag_Large"],
        "Progressive Hookshot" => &["Item_Hookshot", "Item_Longshot"], "Boomerang" => &["Item_Boomerang"],
        "Megaton Hammer" => &["Item_Hammer"], "Lens of Truth" => &["Armor_GlassTruth"],
        "Ocarina" => &["Item_Ocarina_Fairy", "Item_Ocarina_Time"], "Bottle" => &["Item_Bottle"],
        "Magic Meter" => &["Item_FairyBless_MP", "Item_FairyBless_MPDouble"], "Dins Fire" => &["Item_DinFire"],
        "Farores Wind" => &["Item_FaroreWind"], "Nayrus Love" => &["Item_NayruLove"], "Fire Arrows" => &["Item_Arrow_Fire"],
        "Ice Arrows" => &["Item_Arrow_Ice"], "Light Arrows" => &["Item_Arrow_Light"], "Zeldas Letter" => &["Item_ZeldaLetter"],
        "Rutos Letter" => &["Item_Bottle"], "Stone of Agony" => &["Item_AgonyStone"],
        "Gold Skulltula Token" => &["Item_Token_Gold"], "Boss Key" => &["Item_Dungeon_BossKey"], "Rupees" => &["Obj_Rupee_Green"],
        _ => &[],
    }
}

pub fn icon_name(item: &str, level: i64) -> Option<&'static str> {
    let n = icon_names(item);
    if n.is_empty() { return None; }
    Some(n[(level.max(1) as usize).min(n.len()) - 1])
}

pub fn all_names() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = GRID.iter().flatten().flat_map(|(i, ..)| icon_names(i).iter().copied())
        .chain(["Item_Token_Gold", "Item_Dungeon_BossKey", "Obj_Rupee_Green"]).collect();
    v.sort(); v.dedup(); v
}

pub fn dir() -> PathBuf { crate::paths::state_dir().join("icons") }
pub fn path(name: &str) -> PathBuf { dir().join(format!("{name}.png")) }
pub fn all_ready() -> bool { all_names().iter().all(|n| path(n).is_file()) }

/// Decode every icon missing from the cache (about a second). Returns how many failed.
pub fn extract(nup: &Path) -> Result<usize> {
    let missing: Vec<&str> = all_names().into_iter().filter(|n| !path(n).is_file()).collect();
    if missing.is_empty() { return Ok(0); }
    let game = GameFs::open(nup)?;
    std::fs::create_dir_all(dir())?;
    let mut failed = 0;
    for name in missing {
        let member = format!("UI/Tex/Icon/{name}.bntx.zs");
        let r = (|| -> Result<()> {
            let img = super::map_index::decode_bntx(&game.decompress(&game.read(&member)?)?)?;
            let img = if img.width() > 128 { image::imageops::resize(&img, 128, (img.height() * 128 / img.width()).max(1), image::imageops::FilterType::Lanczos3) } else { img };
            let tmp = path(name).with_extension("tmp");
            img.save_with_format(&tmp, image::ImageFormat::Png)?;
            std::fs::rename(&tmp, path(name))?;
            Ok(())
        })();
        if let Err(e) = r { failed += 1; crate::paths::write_error_log(&format!("Icône {name} : {e}")); }
    }
    Ok(failed)
}
