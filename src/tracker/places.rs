//! Where every check goes on the game's maps, interiors included. The game gives the position of
//! what lies on its maps; what is handed over by someone or found behind a door (shops, houses,
//! grottos, tombs, great fairies, songs…) comes from the characters' own spots and from
//! `map_pins.json` (OotrR's hand-checked places), so that nothing is missing on the map.
use super::map_index as mi;
use once_cell::sync::Lazy;
use serde_json::{Map, Value};
use std::collections::HashMap;

static PINS: Lazy<Map<String, Value>> = Lazy::new(|| {
    let v: Value = serde_json::from_str(include_str!("../../data/tables/map_pins.json")).expect("map_pins.json");
    let mut out = Map::new();
    for (area, pins) in v["pins"].as_object().into_iter().flatten() {
        for (name, pin) in pins.as_object().into_iter().flatten() {
            let mut p = pin.clone();
            p["area"] = Value::from(area.as_str());
            out.insert(name.clone(), p);
        }
    }
    out
});

/// Checks without a pin of their own that are got at the same spot as another one.
const SAME_SPOT: &[(&str, &str)] = &[
    ("ap#Kak Anju as Adult", "npc#Kak Anju as Child"),
    ("npc#GC Rolling Goron as Child", "npc#GC Rolling Goron as Adult"),
    ("npc#GC Rolling Goron as Adult", "npc#GC Rolling Goron as Child"),
    ("ap#ZR Frogs in the Rain", "npc#ZR Frogs Ocarina Game"),
    ("npc#ZR Frogs in the Rain", "npc#ZR Frogs Ocarina Game"),
];
/// Keys the game does not list by position: an object of the same room that it does list. The jail
/// of each carpenter (a pot in it), the coffin room of the Well (the pot of a coffin) and the room
/// of the giant pot in the Shadow Temple (its Skulltula).
const JAILS: &[(&str, &str)] = &[
    ("ap#Hideout 1 Torch Jail Gerudo Key", "GerudoFortress#pots#14149922038181651872"),
    ("ap#Hideout 2 Torches Jail Gerudo Key", "GerudoFortress#pots#12036531709858383178"),
    ("ap#Hideout 3 Torches Jail Gerudo Key", "GerudoFortress#pots#17564413325240842430"),
    ("ap#Hideout 4 Torches Jail Gerudo Key", "GerudoFortress#pots#10284629266025908616"),
    ("ap#Bottom of the Well Freestanding Key", "BottomOfTheWell#pots#8650410172248468465"),
    ("ap#Shadow Temple Freestanding Key", "ShadowTemple#gs#15564367841356014861"),
];
/// Zones drawn on their own picture although they are part of another map of the game.
const INSIDE: &[(&str, &str)] = &[("LakeHylia", "HyruleField"), ("LonLonRanch", "HyruleField"), ("TempleOfTime", "Market")];

/// The ranch inside the plain: its yard and its pasture (min x, min z, max x, max z). The game's
/// own area only covers the tower.
const RANCH: [[f64; 4]; 2] = [[-112.0, 174.0, -32.0, 210.0], [-161.0, 205.0, -16.0, 303.0]];

/// One spot of a check. `real` is where the game has it, when the pin was moved to the door.
#[derive(Clone, Debug, PartialEq)]
pub struct Place { pub map: String, pub x: f64, pub y: f64, pub z: f64, pub real: Option<(f64, f64)> }

pub struct Row<'a> { pub id: &'a str, pub name: &'a str, pub zone: &'a str, pub hash: &'a str }

pub type Places = HashMap<String, Vec<Place>>;

fn known(index: &Value, key: &str) -> bool { index["layouts"].get(key).is_some() }
fn with_age(key: &str, age: &str) -> String { format!("{}_{age}", mi::split_banc(key).0) }
fn age_of(key: &str) -> Option<&'static str> { mi::split_banc(key).1 }

/// The zone whose picture shows a check of `zone`.
pub fn picture_zone(zone: &str) -> &str { if zone == "TempleOfTime" { "Market" } else { zone } }

/// The zone a check belongs to for the player. The game's files put the lake and the ranch in the
/// plain (« LH … », « LLR … » listed under Hyrule Field) and Saria's gift in the Lost Woods.
pub fn zone_of(name: &str, zone: &str) -> String {
    if name.starts_with("LH ") { return "LakeHylia".into(); }
    if name.starts_with("LLR ") { return "LonLonRanch".into(); }
    match PINS.get(name).and_then(|p| p["area"].as_str()) { Some(a) if zone != "TempleOfTime" => a.to_string(), _ => zone.to_string() }
}

/// The map a spot shows on: Lake Hylia's checks lie on the plain's map but have their own picture.
fn own_map(index: &Value, map: &str, zone: &str) -> String {
    let (base, age, variant) = mi::split_banc(map);
    if zone == "TempleOfTime" || !INSIDE.iter().any(|(z, b)| *z == zone && *b == base) { return map.to_string(); }
    let key = match age { Some("adult") => format!("{zone}_Adult"), Some(_) => format!("{zone}_Child"), None => zone.to_string() };
    if variant.is_empty() && known(index, &key) { key } else { map.to_string() }
}

fn from_index(index: &Value, id: &str, zone: &str) -> Vec<Place> {
    index["checks"].get(id).and_then(|v| v.as_array()).into_iter().flatten().filter_map(|s| Some(Place {
        map: own_map(index, s[0].as_str()?, zone), x: s[1].as_f64()?, y: s[2].as_f64()?, z: s[3].as_f64()?, real: None })).collect()
}

fn floor_height(index: &Value, map: &str, floor: &str) -> Option<f64> {
    index["layouts"][map]["floors"].as_array()?.iter().find(|f| f["label"] == floor)?["y"].as_f64()
}

/// The maps a pin is drawn on.
fn pin_maps(index: &Value, pin: &Value, zone: &str) -> Vec<String> {
    let area = pin["area"].as_str().unwrap_or(zone);
    let named: Vec<String> = pin["maps"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(String::from)).collect();
    let mut out: Vec<String> = vec![];
    let ages: &[&str] = match pin["age"].as_str() { Some("child") => &["Child"], Some("adult") => &["Adult"], _ => &["Child", "Adult"] };
    // The town of the adult is a ruin: its shops are for child Link only.
    let one_map = area == "Market" && !named.is_empty() && pin["age"].is_null();
    if !one_map {
        for base in if named.is_empty() { vec![area.to_string()] } else { named.clone() } {
            for age in ages { let k = with_age(&base, age); if known(index, &k) && !out.contains(&k) { out.push(k); } }
        }
    }
    if out.is_empty() { out = if named.is_empty() { vec![area.to_string()] } else { named }; }
    out.retain(|k| known(index, k));
    out
}

fn place_one(index: &Value, row: &Row) -> Vec<Place> {
    let mut places = from_index(index, row.id, row.zone);
    if places.is_empty() && !row.hash.is_empty() {
        places = index["loose"].get(row.hash).map(|v| from_index(&serde_json::json!({"checks": {"x": v}, "layouts": index["layouts"]}), "x", row.zone)).unwrap_or_default();
    }
    let short = row.name.split_once('#').map(|(_, n)| n).unwrap_or(row.name);
    let Some(pin) = PINS.get(row.name).or_else(|| PINS.get(row.id)).or_else(|| PINS.get(short)) else { return places };
    if pin["hidden"] == true { return vec![]; }
    if let Some(age) = pin["age"].as_str().filter(|a| *a != "both") { places.retain(|p| age_of(&p.map).map(|a| a == age).unwrap_or(true)); }
    let (Some(x), Some(z)) = (pin["x"].as_f64(), pin["z"].as_f64()) else { return places };
    let floor = pin["floor"].as_str();
    let mut extra = vec![];
    if !pin["maps"].is_null() || places.is_empty() {
        for map in pin_maps(index, pin, row.zone) { if !places.iter().any(|p| p.map == map) { extra.push(Place { map, x, y: 0.0, z, real: None }); } }
    }
    for p in &mut places { p.real = Some((p.x, p.z)); p.x = x; p.z = z; }
    places.extend(extra);
    for p in &mut places { if let Some(y) = floor.and_then(|f| floor_height(index, &p.map, f)) { p.y = y + 0.1; } }
    places
}

/// Every check's spots, on every map that shows it.
pub fn build(index: &Value, rows: &[Row]) -> Places {
    let mut out: Places = rows.iter().map(|r| (r.id.to_string(), place_one(index, r))).collect();
    for r in rows {
        if !out[r.id].is_empty() { continue; }
        let jail = JAILS.iter().find(|j| j.0 == r.id).map(|j| from_index(index, j.1, r.zone)).unwrap_or_default();
        let twin = SAME_SPOT.iter().find(|s| s.0 == r.id).and_then(|s| out.get(s.1)).cloned().unwrap_or_default();
        let mut found = if jail.is_empty() { twin } else { jail };
        // Whoever is met by one age only: the same spot, on that age's map.
        let age = if r.id.contains(" as Adult") { Some("Adult") } else if r.id.contains(" as Child") { Some("Child") } else { None };
        if let Some(a) = age {
            for p in &mut found { let k = with_age(&p.map, a); if known(index, &k) { p.map = k; } }
            found.dedup();
        }
        out.insert(r.id.to_string(), found);
    }
    out.retain(|_, v| !v.is_empty());
    out
}

/// The zone Link really is in: the lake and the ranch are part of the plain's map in the game.
pub fn zone_inside(index: &Value, banc: &str, pos: Option<[f32; 3]>) -> Option<(String, String)> {
    let p = pos?;
    let (base, _, _) = mi::split_banc(banc);
    if base == "HyruleField" && RANCH.iter().any(|r| (r[0]..=r[2]).contains(&(p[0] as f64)) && (r[1]..=r[3]).contains(&(p[2] as f64))) {
        let map = own_map(index, banc, "LonLonRanch");
        if map != banc { return Some(("LonLonRanch".into(), map)); }
    }
    for a in index["areas"].get(&base)?.as_array()? {
        let zone = a[0].as_str()?;
        let inside = (0..3).all(|i| (p[i] as f64 - a[1 + i].as_f64().unwrap_or(f64::NAN)).abs() <= a[4 + i].as_f64().unwrap_or(0.0));
        if !inside || zone == "TempleOfTime" { continue; }
        let map = own_map(index, banc, zone);
        if map != banc { return Some((zone.to_string(), map)); }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn index() -> Value {
        let l = json!({"center": [0, 0], "height": 100, "aspect": 1.4, "picture": "p", "floors": [], "markers": []});
        let mut layouts = Map::new();
        for k in ["KakarikoVillage_Child", "KakarikoVillage_Adult", "KokiriForest_Child", "KokiriForest_Adult", "HyruleField_Child", "HyruleField_Adult", "LakeHylia_Child", "LakeHylia_Adult",
            "Market_Child", "Market_Adult", "GerudoFortress_Adult", "GoronCity_Child", "GoronCity_Adult", "DeathMountainCrater_Child", "DeathMountainCrater_Adult"] { layouts.insert(k.into(), l.clone()); }
        let mut d = l.clone();
        d["floors"] = json!([{"label": "1F", "y": 0.0}, {"label": "B2", "y": -20.0}]);
        layouts.insert("InsideTheDekuTree".into(), d);
        json!({"layouts": layouts, "maps": {}, "areas": {"HyruleField": [["LakeHylia", -200.0, 0.0, 500.0, 100.0, 50.0, 100.0]]},
            "loose": {"77": [["DeathMountainCrater_Child", 5.0, 1.0, 6.0]]},
            "checks": {
                "KokiriForest#1": [["KokiriForest_Child", -300.0, 2.0, 10.0], ["KokiriForest_Adult", -300.0, 2.0, 10.0]],
                "HyruleField#gs#9": [["HyruleField_Child", -210.0, 1.0, 520.0]],
                "GerudoFortress#pots#14149922038181651872": [["GerudoFortress_Adult", 1.0, 2.0, 3.0]],
                "npc#GC Rolling Goron as Child": [["GoronCity_Child", 7.0, 8.0, 9.0]]}})
    }
    fn at(id: &str, name: &str, zone: &str, hash: &str) -> Vec<Place> {
        let i = index();
        let rows = [Row { id, name, zone, hash }, Row { id: "npc#GC Rolling Goron as Child", name: "GC Rolling Goron as Child", zone: "GoronCity", hash: "" },
            Row { id: "npc#Kak Anju as Child", name: "Kak Anju as Child", zone: "KakarikoVillage", hash: "" }];
        let mut v = build(&i, &rows).remove(id).unwrap_or_default();
        v.sort_by(|a, b| a.map.cmp(&b.map));
        v
    }
    fn maps(v: &[Place]) -> Vec<&str> { v.iter().map(|p| p.map.as_str()).collect() }

    #[test]
    fn interiors_are_placed_at_their_door() {
        // A chest of Mido's house: drawn on the house, its real spot kept for the distance.
        let v = at("KokiriForest#1", "KF Mido House Chest 1", "KokiriForest", "");
        assert_eq!(maps(&v), ["KokiriForest_Adult", "KokiriForest_Child"]);
        assert!(v.iter().all(|p| p.x == -57.212 && p.real == Some((-300.0, 10.0))));
        // The Skulltula house gives its rewards to both ages; the town's bowling to the child only.
        assert_eq!(maps(&at("npc#Kak 10 Gold Skulltula Reward", "Kak 10 Gold Skulltula Reward", "KakarikoVillage", "")), ["KakarikoVillage_Adult", "KakarikoVillage_Child"]);
        assert_eq!(maps(&at("npc#Market Bombchu Bowling First Prize", "Market Bombchu Bowling First Prize", "Market", "")), ["Market_Child"]);
    }
    #[test]
    fn lake_checks_show_on_the_lake() {
        assert_eq!(maps(&at("HyruleField#gs#9", "LH GS Tree", "LakeHylia", "")), ["LakeHylia_Child"]);
        assert_eq!(maps(&at("HyruleField#gs#9", "HF GS Near Kak", "HyruleField", "")), ["HyruleField_Child"]);
        let i = index();
        assert_eq!(zone_inside(&i, "HyruleField_Adult", Some([-190.0, 0.0, 510.0])), Some(("LakeHylia".into(), "LakeHylia_Adult".into())));
        assert_eq!(zone_inside(&i, "HyruleField_Adult", Some([0.0, 0.0, 0.0])), None);
        // The gate of the ranch, where the game already shows the ranch's own map.
        let mut i = i;
        i["layouts"]["LonLonRanch_Child"] = i["layouts"]["LakeHylia_Child"].clone();
        assert_eq!(zone_inside(&i, "HyruleField_Child", Some([-60.0, 152.0, 190.0])), Some(("LonLonRanch".into(), "LonLonRanch_Child".into())));
        assert_eq!(zone_inside(&i, "HyruleField_Child", Some([-60.0, 152.0, 160.0])), None);
    }
    /// The 383 checks of the 100 % game: whatever the game does not place by itself has a place.
    #[test]
    fn every_check_of_the_game_has_a_place() {
        let catalogue: Value = serde_json::from_str(crate::gui::tracker::BUNDLED_CATALOGUE).unwrap();
        let tracked = catalogue["tracking"]["checks"].as_object().unwrap();
        let list = catalogue["checks"].as_array().unwrap();
        assert_eq!(list.len(), 383);
        let layout = json!({"center": [0, 0], "height": 100, "aspect": 1.4, "picture": "p", "floors": [], "markers": []});
        let (mut layouts, mut checks) = (Map::new(), Map::new());
        for c in list {
            let (id, zone) = (c["id"].as_str().unwrap(), c["zone"].as_str().unwrap());
            for z in [zone_of(c["name"].as_str().unwrap(), zone), picture_zone(zone).to_string()] {
                for k in [z.clone(), format!("{z}_Child"), format!("{z}_Adult")] { layouts.insert(k, layout.clone()); }
            }
            // Ids made of a map folder are actors of that map: the game gives their position.
            let folder = id.split('#').next().unwrap();
            if folder.chars().next().unwrap().is_uppercase() { checks.insert(id.into(), json!([[format!("{folder}_Child"), 1.0, 0.0, 1.0], [format!("{folder}_Adult"), 1.0, 0.0, 1.0]])); }
        }
        for (_, near) in JAILS { let folder = near.split('#').next().unwrap(); let map = if folder == "GerudoFortress" { "GerudoFortress_Adult" } else { folder }; checks.insert(near.to_string(), json!([[map, 1.0, 0.0, 1.0]])); }
        let index = json!({"layouts": layouts, "checks": checks, "loose": {}});
        let zones: Vec<String> = list.iter().map(|c| zone_of(c["name"].as_str().unwrap(), c["zone"].as_str().unwrap())).collect();
        let rows: Vec<Row> = list.iter().zip(&zones).map(|(c, z)| { let id = c["id"].as_str().unwrap(); Row { id, name: c["name"].as_str().unwrap(), zone: z,
            hash: tracked[id]["collection"]["hash"].as_str().unwrap_or("") } }).collect();
        let places = build(&index, &rows);
        let mut without: Vec<&str> = rows.iter().filter(|r| !places.contains_key(r.id)).map(|r| r.id).collect();
        without.sort();
        // Read from the characters and loose actors of the game's maps (map_index).
        assert_eq!(without, ["ap#DMC GS Bean Patch", "ap#DMC GS Crate", "ap#GC Medigoron", "ap#GC Pot Freestanding PoH",
            "ap#GV Waterfall Freestanding PoH", "ap#HC Malon Egg",
            "npc#GC Rolling Goron as Adult", "npc#GC Rolling Goron as Child", "npc#Graveyard Dampe Gravedigging Tour", "npc#Kak Man on Roof", "npc#LH Lab Dive", "quest#HC Zeldas Letter"]);
        // Each one is on its own zone's picture, or where the game puts it (the chests in the
        // hands of the Spirit Temple's statue are outside, over the desert).
        for r in &rows {
            for p in places.get(r.id).into_iter().flatten() {
                let zone = mi::split_banc(&p.map).0;
                assert!(zone == picture_zone(r.zone) || r.id.starts_with(&format!("{zone}#")), "{} on {}", r.id, p.map);
            }
        }
    }
    #[test]
    fn people_jails_bosses_and_loose_ones() {
        assert_eq!(maps(&at("npc#GC Rolling Goron as Adult", "GC Rolling Goron as Adult", "GoronCity", "")), ["GoronCity_Adult"]);
        assert_eq!(maps(&at("ap#Kak Anju as Adult", "Kak Anju as Adult", "KakarikoVillage", "")), ["KakarikoVillage_Adult"]);
        assert_eq!(maps(&at("ap#Hideout 1 Torch Jail Gerudo Key", "Hideout 1 Torch Jail Gerudo Key", "GerudoFortress", "")), ["GerudoFortress_Adult"]);
        assert_eq!(maps(&at("ap#DMC GS Crate", "DMC GS Crate", "DeathMountainCrater", "77")), ["DeathMountainCrater_Child"]);
        let b = at("boss#Queen Gohma", "Queen Gohma", "InsideTheDekuTree", "");
        assert_eq!((maps(&b), b[0].y), (vec!["InsideTheDekuTree"], -19.9));
    }
}
