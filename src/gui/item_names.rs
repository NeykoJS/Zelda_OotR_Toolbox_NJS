//! What an in-game notification shows for an item: its French name and its picture. Only used on
//! screen: the names written in the seeds keep coming from `labels::item`.
use super::{labels, style as st};
use crate::tracker::icons;
use egui::Color32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape { Heart, Note, Stone, Medal, Key, Scroll, Soul, Ice, Chest, Leaf, Lock }

#[derive(Clone, PartialEq, Debug)]
pub enum Icon {
    /// A picture of the player's own game (tracker::icons).
    Game(&'static str),
    /// The game's rupee, in the colour of its value.
    Rupee(Color32),
    /// Items without a flat picture in the game are drawn.
    Drawn(Shape, Color32),
    Archipelago,
}

const fn rgb(v: u32) -> Color32 { Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }

const EXTRA: &[(&str, &str)] = &[
    ("Rupees", "Rubis"), ("Rupee (Treasure Chest Game)", "Rubis"), ("Piece of Heart (Treasure Chest Game)", "Quart de cœur"), ("Recovery Heart", "Cœur"),
    ("Arrows", "Flèches"), ("Bombs", "Bombes"), ("Bombchu Drop", "Missiles teigneux"), ("Deku Seeds", "Graines Mojo"), ("Deku Nuts", "Noix Mojo"),
    ("Deku Nut Drop", "Noix Mojo"), ("Deku Sticks", "Bâtons Mojo"), ("Deku Stick (1)", "Bâton Mojo"), ("Deku Stick Drop", "Bâton Mojo"), ("Deku Shield Drop", "Bouclier Mojo"),
    ("Magic Bean", "Haricot magique"), ("Magic Bean Pack", "Haricots magiques"), ("Magic Jar", "Magie"), ("Scrub Seed", "Noix de Peste marchande"),
    ("Small Key", "Petite clé"), ("Boss Key", "Clé du boss"), ("Map", "Carte"), ("Compass", "Boussole"),
    ("Bottle with Big Poe", "Bouteille (Âme)"), ("Bottle with Blue Fire", "Bouteille (feu bleu)"), ("Bottle with Blue Potion", "Bouteille (potion bleue)"),
    ("Bottle with Bugs", "Bouteille (insectes)"), ("Bottle with Fairy", "Bouteille (fée)"), ("Bottle with Fish", "Bouteille (poisson)"),
    ("Bottle with Green Potion", "Bouteille (potion verte)"), ("Bottle with Milk", "Bouteille (lait)"), ("Bottle with Poe", "Bouteille (esprit)"),
    ("Bottle with Red Potion", "Bouteille (potion rouge)"), ("Big Poe", "Âme"), ("Blue Fire", "Feu bleu"), ("Bugs", "Insectes"), ("Fairy", "Fée"), ("Fish", "Poisson"), ("Milk", "Lait"),
    ("Pocket Egg", "Œuf de poche"), ("Pocket Cucco", "Cocotte de poche"), ("Cojiro", "Cojiro"), ("Odd Mushroom", "Champignon suspect"), ("Odd Potion", "Potion suspecte"),
    ("Poachers Saw", "Scie du chasseur"), ("Broken Sword", "Épée brisée de Goron"), ("Prescription", "Ordonnance"), ("Eyeball Frog", "Crapaud-qui-louche"), ("Eyedrops", "Super gouttes"),
    ("Claim Check", "Certificat de Biggoron"), ("Keaton Mask", "Masque du renard"), ("Skull Mask", "Masque de mort"), ("Spooky Mask", "Masque d'effroi"), ("Bunny Hood", "Masque du lapin"),
    ("Goron Mask", "Masque Goron"), ("Zora Mask", "Masque Zora"), ("Gerudo Mask", "Masque Gerudo"), ("Mask of Truth", "Masque de vérité"), ("Ice Trap", "Piège de glace"),
    ("Scarecrow Song", "Chant de l'épouvantail"), ("Triforce", "Triforce"), ("Triforce Piece", "Fragment de Triforce"), ("Goron Bracelet", "Bracelet Goron"),
];

/// « 20 rubis », « 5 bombes »: counted items (French one and many, English one; an s makes it many).
const COUNTED: [(&str, &str, &str, &str); 8] = [("Rupees", "rubis", "rubis", "rupee"), ("Rupee", "rubis", "rubis", "rupee"), ("Bombs", "bombe", "bombes", "bomb"),
    ("Bombchus", "missile teigneux", "missiles teigneux", "Bombchu"), ("Bombchu", "missile teigneux", "missiles teigneux", "Bombchu"), ("Arrows", "flèche", "flèches", "arrow"),
    ("Deku Seeds", "graine Mojo", "graines Mojo", "Deku Seed"), ("Deku Nuts", "noix Mojo", "noix Mojo", "Deku Nut")];

const DUNGEON_ITEMS: [(&str, &str); 5] = [("Small Key Ring", "Trousseau de clés"), ("Small Key", "Petite clé"), ("Boss Key", "Clé du boss"), ("Map", "Carte"), ("Compass", "Boussole")];

fn plain(name: &str) -> &str {
    let n = name.strip_prefix("Remake: ").unwrap_or(name);
    let n = n.strip_prefix("Buy ").unwrap_or(n);
    n.split(" for ").next().unwrap_or(n)
}

/// `"Bombs (5)"` -> `("Bombs", "5")`.
fn split(name: &str) -> Option<(&str, &str)> { name.strip_suffix(')')?.rsplit_once(" (") }

pub fn name(item: &str) -> String {
    if crate::catalog::traps::is_trap_item(item) || item == "Ice Trap" { return tr!("Piège de glace", "Ice Trap").into(); }
    if let Some(other) = item.strip_prefix(crate::catalog::ap_items::PREFIX) { return other.to_string(); }
    // The seeds write « Soul: Skulltula ».
    if let Some(soul) = crate::catalog::souls::item_of_label(item) { return name(&soul); }
    if item.starts_with("Soul (") { return trf!("Âme : {}", "Soul: {}", crate::catalog::souls::soul_name(item, !crate::i18n::en())); }
    let n = plain(item);
    if let Some((_, fr)) = EXTRA.iter().find(|(en, _)| *en == n) { return if crate::i18n::en() { labels::english_item(n).to_string() } else { fr.to_string() }; }
    if let Some((base, inner)) = split(n) {
        if let (Some((_, one, many, en)), Ok(count)) = (COUNTED.iter().find(|c| c.0 == base), inner.parse::<u32>()) { return trf!(("{count} {}", if count > 1 { many } else { one }), ("{count} {en}{}", crate::i18n::s(count as usize))); }
        if let Some((_, fr)) = DUNGEON_ITEMS.iter().find(|(en, _)| *en == base) { return trf!(("{fr} ({})", labels::dungeon(inner)), ("{} ({})", if base == "Small Key Ring" { "Key Ring" } else { base }, labels::dungeon(inner))); }
    }
    labels::item(n)
}

/// The name of an item at the level Link would then have: a second hookshot is the Longshot.
pub fn level_name(item: &str, level: i64) -> String {
    name(match (item, level) {
        ("Progressive Hookshot", 2) => "Longshot",
        ("Progressive Strength Upgrade", 2) => "Silver Gauntlets",
        ("Progressive Strength Upgrade", 3) => "Golden Gauntlets",
        ("Progressive Scale", 2) => "Golden Scale",
        ("Ocarina", 2) => "Ocarina of Time",
        _ => item,
    })
}

pub fn icon(item: &str) -> Icon {
    if crate::catalog::ap_items::is_ap_item(item) { return Icon::Archipelago; }
    if crate::catalog::traps::is_trap_item(item) || item == "Ice Trap" { return Icon::Drawn(Shape::Ice, rgb(0x9AD8F2)); }
    let n = plain(item);
    let base = split(n).map(|s| s.0).unwrap_or(n);
    if base == "Rupees" || base == "Rupee" {
        return Icon::Rupee(match split(n).map(|s| s.1) { Some("5") => rgb(0x4C86F5), Some("20") => rgb(0xF0484C), Some("50") => rgb(0xB05CF0), Some("200") => rgb(0xF5C542), _ => rgb(0x4FD36B) });
    }
    if base == "Soul" || n.starts_with("Soul: ") { return Icon::Drawn(Shape::Soul, rgb(0xB89CF0)); }
    if let Some(i) = icons::icon_name(match n {
        "Hookshot" => "Progressive Hookshot", "Goron Bracelet" => "Progressive Strength Upgrade", "Silver Scale" => "Progressive Scale", "Fairy Ocarina" => "Ocarina",
        "Zelda's Letter" => "Zeldas Letter", "Magic Jar" => "Magic Meter", _ => n }, 1) { return Icon::Game(i); }
    match n { "Longshot" => return Icon::Game("Item_Longshot"), "Golden Scale" => return Icon::Game("Item_Scale_Gold"), "Ocarina of Time" => return Icon::Game("Item_Ocarina_Time"),
        "Silver Gauntlets" => return Icon::Game("Armor_Adult_Gauntlet_Silver"), "Golden Gauntlets" => return Icon::Game("Armor_Adult_Gauntlet_Gold"),
        "Goron Tunic" => return Icon::Drawn(Shape::Leaf, rgb(0xE5674F)), "Zora Tunic" => return Icon::Drawn(Shape::Leaf, rgb(0x5FA8E8)), _ => {} }
    match base {
        "Bombs" | "Bombchus" | "Bombchu" | "Bombchu Drop" => return Icon::Game("Item_BombBag_Small"),
        "Arrows" => return Icon::Game("Weapon_Range_Bow"), "Deku Seeds" => return Icon::Game("Weapon_Range_SlingShot"), "Scrub Seed" => return Icon::Drawn(Shape::Leaf, st::GREEN),
        "Deku Shield Drop" => return Icon::Game("Weapon_Shield_Deku"), "Boss Key" => return Icon::Game("Item_Dungeon_BossKey"),
        "Small Key" | "Small Key Ring" => return Icon::Drawn(Shape::Key, rgb(0xD9DEE2)),
        "Map" | "Compass" | "Prescription" | "Claim Check" | "Gerudo Membership Card" => return Icon::Drawn(Shape::Scroll, rgb(0xE6CF9A)),
        "Piece of Heart" | "Heart Container" | "Recovery Heart" | "Heart" | "Double Defense" => return Icon::Drawn(Shape::Heart, rgb(0xF0565E)),
        "Fish" | "Bugs" | "Fairy" | "Milk" | "Blue Fire" | "Poe" | "Blue Potion" | "Green Potion" | "Red Potion" => return Icon::Game("Item_Bottle"),
        "Big Poe" => return Icon::Drawn(Shape::Soul, rgb(0xB89CF0)),
        _ => {}
    }
    if n.starts_with("Bottle") { return Icon::Game("Item_Bottle"); }
    if n.starts_with("Deku ") || n.starts_with("Magic Bean") { return Icon::Drawn(Shape::Leaf, st::GREEN); }
    if let Some((_, _, c)) = icons::STONES.iter().find(|s| s.0 == n) { return Icon::Drawn(Shape::Stone, rgb(*c)); }
    if let Some((_, _, c)) = icons::MEDALLIONS.iter().find(|s| s.0 == n) { return Icon::Drawn(Shape::Medal, rgb(*c)); }
    if let Some((_, _, c)) = icons::SONGS.iter().find(|s| s.0 == n) { return Icon::Drawn(Shape::Note, rgb(*c)); }
    if n.ends_with("Song") { return Icon::Drawn(Shape::Note, st::GOLD); }
    Icon::Drawn(Shape::Chest, st::GOLD)
}

/// The picture of an item known by its shown name only (the tracker's « opened » message).
pub fn icon_of_name(shown: &str) -> Icon {
    labels::item_names().find(|(en, _)| labels::item(en) == shown).map(|(en, _)| icon(en)).unwrap_or(Icon::Drawn(Shape::Chest, st::GOLD))
}

/// Zone and French name of a check of the remake, from its English name alone (another world's check).
pub fn place(check: &str) -> String {
    let prefix = check.split_whitespace().next().unwrap_or("");
    let zone = match prefix {
        "KF" => "KokiriForest", "LW" => "LostWood", "SFM" => "SacredForestMeadow", "HF" => "HyruleField", "LLR" => "LonLonRanch", "Market" => "Market", "ToT" => "TempleOfTime",
        "HC" => "HyruleCastle", "Kak" | "KaK" => "KakarikoVillage", "Graveyard" => "Graveyard", "DMT" => "DeathMountainTrail", "GC" => "GoronCity", "DMC" => "DeathMountainCrater",
        "ZR" => "ZoraRiver", "ZD" => "ZoraDomain", "ZF" => "ZoraFountain", "LH" => "LakeHylia", "GV" => "GerudoValley", "Fortress" | "Hideout" => "GerudoFortress",
        "Wasteland" => "HauntedWasteland", "Colossus" => "DesertColossus", "DT" => "InsideTheDekuTree", "DC" => "DodongoCavern", "Jabu" => "InsideJabuJabuBelly",
        "FoT" => "ForestTemple", "FiT" => "FireTemple", "WT" => "WaterTemple", "Shadow" => "ShadowTemple", "SpT" => "SpiritTemple", "Well" => "BottomOfTheWell", "IC" => "IceCavern",
        "GTG" => "GerudoTrainingGround", "Ganon's" | "Ganons" => "InsideGanonCastle", _ => "",
    };
    let fr = place_name(check);
    if zone.is_empty() { fr } else { joined(&labels::zone(zone), &fr) }
}

/// French name of a check. The names the table lacks (pots, rocks, loose rupees of « Tout mélangé »)
/// come down to what the place is: the card already says the zone and the item.
pub fn place_name(check: &str) -> String {
    if crate::i18n::en() && !check.contains('_') { return labels::check_en(check); }
    let known = |n: &str| labels::known_check(n);
    if let Some(fr) = (!crate::i18n::en()).then(|| known(check).or_else(|| known(&format!("{check} (child)"))).or_else(|| known(&format!("{check} (adult)")))
        .or_else(|| known(&check.replace(" PoH", " Freestanding PoH")))).flatten() { return fr; }
    let name = check.split(" [").next().unwrap_or(check).replace('_', " ").to_lowercase();
    let has = |w: &str| name.split_whitespace().any(|x| x == w);
    let families: [(&[&str], &str); 11] = [(&["gs"], "Skulltula d'or"), (&["chest"], "Coffre"), (&["pot"], "Pot"), (&["crate"], "Caisse"), (&["rock", "boulder"], "Rocher"), (&["hive"], "Ruche"),
        (&["tree"], "Arbre"), (&["bush", "grass"], "Buisson"), (&["rupee"], "Rubis au sol"), (&["poh"], "Quart de cœur"), (&["heart"], "Cœur au sol")];
    families.iter().find(|(words, _)| words.iter().any(|w| has(w))).map(|(_, fr)| crate::i18n::t(fr).to_string()).unwrap_or_else(|| labels::check(check).0)
}

/// « Forêt Kokiri · Maison de Mido : coffre 4 », without repeating the zone.
pub fn joined(zone: &str, place: &str) -> String {
    if zone.is_empty() || place.to_lowercase().contains(&zone.to_lowercase()) { return place.to_string(); }
    if place.is_empty() { return zone.to_string(); }
    format!("{zone} · {place}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_item_has_a_french_name() {
        for (en, fr) in [("Rupees (20)", "20 rubis"), ("Bombs (5)", "5 bombes"), ("Rupee (1)", "1 rubis"), ("Small Key (Fire Temple)", "Petite clé (Temple du Feu)"),
            ("Gold Skulltula Token", "Skulltula d'or"), ("Small Key Ring (Water Temple)", "Trousseau de clés (Temple de l'Eau)"), ("Buy Bombs (5) for 25 Rupees", "5 bombes"),
            ("Bottle with Milk", "Bouteille (lait)"), ("Archipelago: Potion (Ami)", "Potion (Ami)"), ("Remake: Magic Jar", "Magie"), ("Remake: Scrub Seed", "Noix de Peste marchande")] { assert_eq!(name(en), fr, "{en}"); }
        assert!(name("Soul (Region:Market)").starts_with("Âme : "));
    }

    #[test]
    fn every_soul_of_a_seed_is_shown_in_french() {
        use crate::catalog::souls;
        let regions = crate::tables::str_map("catalog.souls", "REGION_CODES").into_iter().map(|(folder, _)| format!("Region:{folder}"));
        let mut seen = 0;
        for key in souls::families().into_iter().map(|f| f.0).chain(regions) {
            let item = souls::soul_item(&key);
            let label = souls::soul_label(&item);
            assert_eq!(name(&label), format!("Âme : {}", souls::soul_name(&item, true)), "{label}");
            assert_eq!(name(&label), name(&item));
            assert_eq!(icon(&label), icon(&item));
            seen += 1;
        }
        assert!(seen > 40, "{seen}");
        assert_eq!(icon("Soul: Skullwalltula"), Icon::Drawn(Shape::Soul, rgb(0xB89CF0)));
    }

    #[test]
    fn in_english() {
        crate::i18n::set_english(true);
        for (item, en) in [("Rupees (20)", "20 rupees"), ("Rupee (1)", "1 rupee"), ("Bombs (5)", "5 bombs"), ("Small Key (Fire Temple)", "Small Key (Fire Temple)"), ("Small Key Ring (Dodongos Cavern)", "Key Ring (Dodongo's Cavern)"),
            ("Progressive Hookshot", "Hookshot"), ("Zeldas Lullaby", "Zelda's Lullaby"), ("Archipelago: Potion (Friend)", "Potion (Friend)"), ("Ice Trap", "Ice Trap")] { assert_eq!(name(item), en); }
        assert_eq!(place("KF Mido House Chest 4"), "Kokiri Forest · Mido's House Chest 4");
        assert_eq!(place("DT_room5_rupee_1"), "Rupee on the ground");
        assert_eq!(labels::marker("Vers Forêt Kokiri"), "To Kokiri Forest");
        // No French, nor the randomizer's short words, in what the map, the items and the places are called.
        let french = |t: &str| t.replace("Dampé", "").contains(['é', 'è', 'à', 'ê', 'œ', 'É', 'Â', 'Œ', 'ô', 'â']);
        for (en, _) in EXTRA { assert!(!french(&name(en)), "{en}"); }
        for (en, _) in labels::item_names() { assert!(!french(&name(en)), "{en}: {}", name(en)); }
        let checks = labels::check_names();
        for c in &checks { let n = labels::check(c).0; assert!(!french(&n) && !n.is_empty() && !n.contains("PoH") && !n.contains("GS "), "{c}: {n}"); println!("{c} => {n}"); }
        assert!(checks.len() > 300);
    }

    #[test]
    fn a_second_one_has_its_own_name() {
        for (item, level, fr) in [("Progressive Hookshot", 1, "Grappin"), ("Progressive Hookshot", 2, "Super grappin"), ("Progressive Strength Upgrade", 2, "Gantelets d'argent"), ("Progressive Strength Upgrade", 3, "Gantelets d'or"),
            ("Progressive Scale", 2, "Écaille d'or"), ("Ocarina", 2, "Ocarina du Temps"), ("Bomb Bag", 1, "Sac de bombes")] { assert_eq!(level_name(item, level), fr, "{item} {level}"); }
    }

    #[test]
    fn icons_and_places() {
        assert_eq!(icon("Fire Arrows"), Icon::Game("Item_Arrow_Fire"));
        assert_eq!(icon("Gold Skulltula Token"), Icon::Game("Item_Token_Gold"));
        assert!(matches!(icon("Rupees (5)"), Icon::Rupee(_)));
        assert_eq!(icon("Archipelago: x"), Icon::Archipelago);
        assert!(matches!(icon("Zeldas Lullaby"), Icon::Drawn(Shape::Note, _)));
        assert!(place("KF Mido House Chest 4").starts_with("Forêt Kokiri · "), "{}", place("KF Mido House Chest 4"));
        assert_eq!(place("LH Lab Roof PoH"), "Lac Hylia · Quart de cœur : toit du labo");
        assert_eq!(place("KF Tree Near LW Entrance [trees#960339589683708397]"), "Forêt Kokiri · Arbre");
        assert_eq!(place("DT_room5_rupee_1"), "Rubis au sol");
        assert_eq!(joined("Puits", "Puits : coffre"), "Puits : coffre");
    }
}
