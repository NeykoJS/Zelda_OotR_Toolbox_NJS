//! Names of zones, checks, items and dungeons as the interface shows them, from the remake's English names, which
//! stay the identifiers. French: assets/labels_fr.json; a name missing from the table gets a word-by-word fallback.
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;

struct Table { zones: HashMap<String, String>, checks: HashMap<String, String>, items: HashMap<String, String>, dungeons: HashMap<String, String> }

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("../../assets/labels_fr.json")).unwrap_or(Value::Null);
    let map = |k: &str| -> HashMap<String, String> {
        v.get(k).and_then(|m| m.as_object()).map(|m| m.iter().map(|(a, b)| (a.clone(), b.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default()
    };
    Table { zones: map("zones"), checks: map("checks"), items: map("items"), dungeons: map("dungeons") }
});

/// The French name of a zone: what the map index and the hints written in the seeds keep, whatever the language.
pub fn zone_fr(code: &str) -> String {
    if let Some(z) = TABLE.zones.get(code) { return z.clone(); }
    let english = crate::game::remake_world::zone_label(code);
    TABLE.zones.iter().find(|(k, _)| crate::game::remake_world::zone_label(k) == english).map(|(_, v)| v.clone()).unwrap_or(english)
}
pub fn zone(code: &str) -> String {
    if !crate::i18n::en() { return zone_fr(code); }
    match code { "HauntedWasteland" => "Haunted Wasteland".into(), "DreamWorld" => "Dream World".into(), _ => crate::game::remake_world::zone_label(code) }
}

/// What a marker of the map index says (« Vers Forêt Kokiri », « Bazar »), in the language of the interface.
pub fn marker(label: &str) -> String {
    if !crate::i18n::en() { return label.to_string(); }
    match zone_of_arrow(label) { Some(z) => format!("To {}", zone(z)), None => crate::i18n::t(label).to_string() }
}

/// The zone a map arrow leads to: « Vers Forêt Kokiri » → `KokiriForest`.
pub fn zone_of_arrow(label: &str) -> Option<&'static str> {
    let name = label.strip_prefix("Vers ")?;
    // The remake's own spelling of the Wasteland comes with a corrected twin: the shorter list wins.
    TABLE.zones.iter().filter(|(k, v)| v.as_str() == name && k.as_str() != "HauntedWasteland").map(|(k, _)| k.as_str()).next()
}

pub fn item_fr(name: &str) -> String { TABLE.items.get(name).cloned().unwrap_or_else(|| name.to_string()) }
pub fn item(name: &str) -> String { if crate::i18n::en() { english_item(name).to_string() } else { item_fr(name) } }
pub fn item_names() -> impl Iterator<Item = (&'static String, &'static String)> { TABLE.items.iter() }
pub fn dungeon(name: &str) -> String {
    if crate::i18n::en() {
        return match name { "Dodongos Cavern" => "Dodongo's Cavern", "Jabu Jabus Belly" => "Jabu-Jabu's Belly", "Ganons Castle" => "Ganon's Castle", "Thieves Hideout" => "Thieves' Hideout", n => n }.to_string();
    }
    TABLE.dungeons.get(name).cloned().unwrap_or_else(|| name.to_string())
}

/// The randomizer's names, with their apostrophes and without its own words.
pub fn english_item(name: &str) -> &str {
    match name {
        "Progressive Hookshot" => "Hookshot", "Progressive Strength Upgrade" => "Strength", "Progressive Scale" => "Scale", "Progressive Wallet" => "Wallet",
        "Giants Knife" => "Giant's Knife", "Bow" => "Fairy Bow", "Dins Fire" => "Din's Fire", "Farores Wind" => "Farore's Wind", "Nayrus Love" => "Nayru's Love",
        "Rutos Letter" => "Ruto's Letter", "Zeldas Letter" => "Zelda's Letter", "Magic Meter" => "Magic", "Zeldas Lullaby" => "Zelda's Lullaby", "Eponas Song" => "Epona's Song",
        "Sarias Song" => "Saria's Song", "Suns Song" => "Sun's Song", "Gold Skulltula Token" => "Gold Skulltula", "Deku Stick Capacity" => "Deku Sticks +", "Deku Nut Capacity" => "Deku Nuts +",
        "Poachers Saw" => "Poacher's Saw", "Scarecrow Song" => "Scarecrow's Song", "Magic Bean Pack" => "Magic Beans", "Bombchu Drop" => "Bombchus", "Deku Nut Drop" => "Deku Nuts",
        "Deku Stick (1)" | "Deku Stick Drop" => "Deku Stick", "Deku Shield Drop" => "Deku Shield", "Rupee (Treasure Chest Game)" => "Rupees", "Piece of Heart (Treasure Chest Game)" => "Piece of Heart",
        n => n,
    }
}

#[cfg(test)]
pub fn check_names() -> Vec<&'static String> { TABLE.checks.keys().collect() }

/// French name of a check when the table has it.
pub fn known_check(name: &str) -> Option<String> { TABLE.checks.get(name).cloned() }

/// (name, age tag) of a check: child / adult when the English name says so.
pub fn check(name: &str) -> (String, Option<&'static str>) {
    let age = if name.contains("(child)") || name.ends_with("as Child") { Some(tr!("Enfant", "Child")) } else if name.contains("(adult)") || name.ends_with("as Adult") { Some(tr!("Adulte", "Adult")) } else { None };
    (if crate::i18n::en() { check_en(name) } else { check_fr(name) }, age)
}
pub fn check_fr(name: &str) -> String { TABLE.checks.get(name).cloned().unwrap_or_else(|| fallback(name)) }

/// A check as the randomizer calls it, without what the page says beside it (zone, age) and with its short words in full.
pub fn check_en(name: &str) -> String {
    const PLACES: [&str; 14] = ["Dodongos Cavern ", "Jabu Jabus Belly ", "Bottom of the Well ", "Gerudo Training Ground ", "Ganons Castle ", "Ganon's Castle ", "Ganons Tower ", "Goron City ",
        "Shadow Temple ", "KaK ", "Fot ", "DreamWorld ", "GTG ", "GF "];
    let mut text = name.split(" [").next().unwrap_or(name).replace(" (child)", "").replace(" (adult)", "");
    let prefix = PLACES.iter().map(|p| p.trim_end()).chain(PREFIXES.into_iter().filter(|p| *p != "Hideout")).find(|p| text.strip_prefix(p).is_some_and(|r| r.starts_with(' ') && r.trim() != "Chest")).map(str::len);
    if let Some(n) = prefix { text = text[n..].trim_start().to_string(); }
    if let Some(r) = text.strip_prefix("GS ") { text = format!("Skulltula: {r}"); }
    let words: Vec<&str> = text.split(' ').map(|w| match w { "PoH" => "Piece of Heart", "ZL" => "Zelda's Lullaby", "SoT" => "Song of Time", "GS" => "Skulltula", "HBA" => "Horseback Archery:", "WInd" => "Wind",
        "Dampe" => "Dampé", "Dampes" => "Dampé's", "Mido" => "Mido's", "Eponas" => "Epona's", "Sarias" => "Saria's", "Suns" => "Sun's", "Zeldas" => "Zelda's", "Talons" => "Talon's", "Darunias" => "Darunia's", "Links" => "Link's",
        "Impas" => "Impa's", "Dodongos" => "Dodongo's", "DC" => "Dodongo's Cavern", "Deadhand" => "Dead Hand", "CHest" => "Chest", w => w }).collect();
    words.join(" ")
}

const PREFIXES: [&str; 32] = ["KF", "LW", "SFM", "HF", "LLR", "Market", "ToT", "HC", "Kak", "Graveyard", "DMT", "GC", "DMC", "ZR", "ZD", "ZF", "LH", "GV",
    "Fortress", "Hideout", "Wasteland", "Colossus", "DT", "DC", "Jabu", "FoT", "FiT", "WT", "Shadow", "SpT", "Well", "IC"];

fn fallback(name: &str) -> String {
    let mut words: Vec<&str> = name.split_whitespace().collect();
    if words.len() > 1 && (PREFIXES.contains(&words[0]) || words[0] == "GTG") { words.remove(0); }
    let text = words.join(" ").replace("(child)", "").replace("(adult)", "");
    let swaps = [("GS ", "Skulltula : "), (" Freestanding PoH", " : quart de cœur"), (" PoH", " : quart de cœur"), ("Great Fairy Reward", "Grande fée"),
        ("Boss Key Chest", "Coffre de la clé du boss"), ("Compass Chest", "Coffre de la boussole"), ("Map Chest", "Coffre de la carte"), (" Chest", " : coffre"),
        ("Deku Scrub", "Peste Mojo"), ("Heart", "réceptacle"), ("Bean Patch", "carré de haricots"), ("Grotto", "grotte")];
    let mut out = text.trim().to_string();
    for (a, b) in swaps { out = out.replace(a, b); }
    out
}
