//! Dungeon folders of the remake and their Archipelago names (catalog/dungeons.py).

/// Folder → dungeon name used by AP item names ("Small Key (Forest Temple)").
pub const FOLDER_DUNGEON: &[(&str, &str)] = &[
    ("InsideTheDekuTree", "Deku Tree"), ("DodongoCavern", "Dodongos Cavern"),
    ("InsideJabuJabuBelly", "Jabu Jabus Belly"), ("ForestTemple", "Forest Temple"),
    ("FireTemple", "Fire Temple"), ("WaterTemple", "Water Temple"), ("ShadowTemple", "Shadow Temple"),
    ("SpiritTemple", "Spirit Temple"), ("BottomOfTheWell", "Bottom of the Well"),
    ("IceCavern", "Ice Cavern"), ("GerudoTrainingGround", "Gerudo Training Ground"),
    ("InsideGanonCastle", "Ganons Castle"),
];

/// AP region "dungeon" field of each dungeon folder (same names as FOLDER_DUNGEON).
pub const FOLDER_AP_DUNGEON: &[(&str, &str)] = FOLDER_DUNGEON;

pub fn folder_dungeon(folder: &str) -> Option<&'static str> {
    FOLDER_DUNGEON.iter().find(|(f, _)| *f == folder).map(|(_, d)| *d)
}

pub fn folder_ap_dungeon(folder: &str) -> Option<&'static str> { folder_dungeon(folder) }

pub fn dungeon_folder(dungeon: &str) -> Option<&'static str> {
    FOLDER_DUNGEON.iter().find(|(_, d)| *d == dungeon).map(|(f, _)| *f)
}
