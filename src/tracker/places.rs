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
    // Archipelago's names for what the remake lists under its own.
    ("ap#Kak Impas House Cow", "KakarikoVillage#free#17926402522258180222"),
    ("ap#Kak Impas House Freestanding PoH", "KakarikoVillage#free#17926402522258180222"),
];

/// A shop's goods under Archipelago's name (« KF Shop Item 3 »): on the game's icon of that shop,
/// each on its own spot around it, as the remake's own shop lines are.
fn shop_spots(index: &Value, row: &Row) -> Vec<Place> {
    if !row.id.starts_with("ap#") { return vec![]; }
    let slot = row.name.rsplit_once(" Item ").and_then(|(_, n)| n.parse::<f64>().ok());
    let mut out = vec![];
    for (key, layout) in index["layouts"].as_object().into_iter().flatten() {
        if mi::split_banc(key).0 != picture_zone(row.zone) { continue; }
        let Some(m) = layout["markers"].as_array().into_iter().flatten().find(|m| m["kind"] == "facility"
            && m["shop"].as_str().is_some_and(|s| !s.is_empty() && (row.name == s || row.name.starts_with(&format!("{s} Item "))))) else { continue };
        let (Some(x), Some(z)) = (m["x"].as_f64(), m["z"].as_f64()) else { continue };
        let (dx, dz) = slot.map(|n| { let a = (n - 1.0) * std::f64::consts::FRAC_PI_4; (2.5 * a.cos(), 2.5 * a.sin()) }).unwrap_or((0.0, 0.0));
        out.push(Place { map: key.clone(), x: x + dx, y: m["y"].as_f64().unwrap_or(0.0), z: z + dz, real: None });
    }
    out.sort_by(|a, b| a.map.cmp(&b.map));
    out
}

/// Zones drawn on their own picture although they are part of another map of the game.
const INSIDE: &[(&str, &str)] = &[("LakeHylia", "HyruleField"), ("LonLonRanch", "HyruleField"), ("TempleOfTime", "Market")];

/// Rewards handed over behind a door the game marks with its own icon: they are drawn on that icon,
/// as the hand-checked pins of these fall beside it (the bowling beside the Temple of Time, the
/// theater's masks and the Skulltula house out of their building).
fn facility_icon(name: &str) -> Option<u64> {
    let name = name.strip_prefix("GF ").map(|n| format!("Fortress {n}")).unwrap_or_else(|| name.to_string());
    if name.starts_with("Market Bombchu Bowling") { Some(22) }
    else if name.starts_with("Kak ") && name.ends_with(" Gold Skulltula Reward") { Some(24) }
    else if name.starts_with("Market 10 Big Poes") { Some(30) }
    else if name.starts_with("LW Deku Theater") { Some(33) }
    else if name.starts_with("Graveyard Dampe Gravedigging") { Some(26) }
    else if name.starts_with("Fortress HBA") { Some(7) }
    else { None }
}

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

/// The game's own word on a spot, over the hand-checked one: the icon it draws for it (place and
/// floor), the entrance of the grotto it lies in, the boss's room, the floors of its room. Whatever
/// is still off the picture (a room far under the ground) is brought back to its edge.
fn as_the_game_shows(index: &Value, row: &Row, p: &mut Place, floor_known: bool) {
    // The lake and the ranch are part of the plain in the game's files.
    let (base, age, _) = mi::split_banc(&p.map);
    let game_map = &match (INSIDE.iter().find(|i| i.0 == base), age) { (Some((_, around)), Some(a)) => with_age(around, if a == "adult" { "Adult" } else { "Child" }), _ => p.map.clone() };
    let (ax, az) = p.real.unwrap_or((p.x, p.z));
    let actor_y = p.y;
    let moved = p.real.is_some();
    let layout = &index["layouts"][&p.map];
    // The save's own number for a chest is not always the one the map knows it by.
    let hashes = [row.id.rsplit('#').next().unwrap_or(""), row.hash];
    let icon = [p.map.as_str(), game_map].iter().flat_map(|m| hashes.iter().map(move |h| &index["icons"][*m][*h])).find(|i| i.is_array());
    let marker = |is: &dyn Fn(&Value) -> bool| layout["markers"].as_array().into_iter().flatten().find(|m| is(m)).and_then(|m| Some((m["x"].as_f64()?, m["z"].as_f64()?, m["floor"].as_str().map(String::from))));
    let boss_room = || row.id.starts_with("boss#") || row.name.ends_with(" Heart")
        || index["rooms"][&p.map]["boss"].as_u64().is_some_and(|b| mi::room_of(index, &p.map, [ax, actor_y, az]) == Some(b as usize));
    let mut floor = None;
    if let Some((x, z)) = icon.and_then(|i| Some((i[0].as_f64()?, i[1].as_f64()?))) {
        (p.x, p.z) = (x, z);
        floor = icon.and_then(|i| i[2].as_str()).map(String::from);
    } else if let Some((x, z, f)) = marker(&|m| m["kind"] == "boss").filter(|_| boss_room()) {
        // The boss's room is far under or behind the door the map marks, and seldom on the picture.
        (p.x, p.z) = (x, z);
        floor = f;
    } else if let Some((x, z, _)) = marker(&|m| m["icon"] == 11 && m["kind"] == "facility").filter(|_| row.name.ends_with("Great Fairy Reward")) {
        (p.x, p.z) = (x, z);
    } else if let Some((x, z, _)) = facility_icon(row.name).and_then(|i| marker(&|m| m["icon"] == i && m["kind"] == "facility")) {
        (p.x, p.z) = (x, z);
    } else if !moved {
        if let Some((x, z)) = grotto(index, game_map, [ax, actor_y, az]) { (p.x, p.z) = (x, z); }
    }
    if floor.is_none() && !floor_known { floor = mi::floor_of(index, &p.map, [ax, actor_y, az]); }
    if let Some(f) = floor {
        let (low, high) = mi::floor_range(layout, &f);
        if !(low <= p.y && p.y < high) { if let Some(y) = floor_height(index, &p.map, &f) { p.y = y + 0.1; } }
    }
    if known(index, &p.map) {
        let f = mi::frame(layout);
        let edge = (f[2] - f[0]) * 0.02;
        (p.x, p.z) = (p.x.clamp(f[0] + edge, f[2] - edge), p.z.clamp(f[1] + edge, f[3] - edge));
    }
    p.real = if (p.x - ax).hypot(p.z - az) > 0.5 || moved { Some((ax, az)) } else { None };
}

/// The entrance of the grotto a spot lies in.
fn grotto(index: &Value, map: &str, at: [f64; 3]) -> Option<(f64, f64)> {
    let holes = index["holes"][map].as_array()?;
    // Dampé's tomb runs under the whole graveyard, and further than its picture.
    if map == "Graveyard_Adult" && at[1] < 84.5 { return holes.iter().find(|h| (h[0].as_f64().unwrap_or(0.0) + 4.0).hypot(h[1].as_f64().unwrap_or(0.0) + 10.9) < 2.0).and_then(|h| Some((h[0].as_f64()?, h[1].as_f64()?))); }
    holes.iter().filter_map(|h| {
        let (x, z, top, ground) = (h[0].as_f64()?, h[1].as_f64()?, h[2].as_f64()?, h[3].as_f64()?);
        let far = (at[0] - x).hypot(at[2] - z);
        (far < 24.0 && at[1] < top - 6.0 && (ground - 6.0..ground + 11.0).contains(&at[1])).then_some((far, x, z))
    }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|h| (h.1, h.2))
}

fn place_one(index: &Value, row: &Row) -> Vec<Place> {
    let mut places = from_index(index, row.id, row.zone);
    if places.is_empty() && !row.hash.is_empty() {
        places = index["loose"].get(row.hash).map(|v| from_index(&serde_json::json!({"checks": {"x": v}, "layouts": index["layouts"]}), "x", row.zone)).unwrap_or_default();
    }
    let short = row.name.split_once('#').map(|(_, n)| n).unwrap_or(row.name);
    let finish = |mut places: Vec<Place>, floor_known: bool| { for p in &mut places { as_the_game_shows(index, row, p, floor_known); } places };
    let Some(pin) = PINS.get(row.name).or_else(|| PINS.get(row.id)).or_else(|| PINS.get(short)) else { return finish(places, false) };
    if pin["hidden"] == true { return vec![]; }
    // « … (child) » is there for the child only, even where the pin does not say it.
    let named_age = ["child", "adult"].into_iter().find(|a| row.name.ends_with(&format!("({a})")));
    let mut pin = pin.clone();
    if let (Some(a), true) = (named_age, pin["age"].is_null()) { pin["age"] = a.into(); }
    let pin = &pin;
    if let Some(age) = pin["age"].as_str().filter(|a| *a != "both") { places.retain(|p| age_of(&p.map).map(|a| a == age).unwrap_or(true)); }
    let (Some(x), Some(z)) = (pin["x"].as_f64(), pin["z"].as_f64()) else { return finish(places, false) };
    // A pin is drawn on its own zone's map. The bridge of the Lost Woods is on the forest's map too, elsewhere.
    let area = picture_zone(pin["area"].as_str().unwrap_or(row.zone)).to_string();
    let ours = |p: &Place| { let base = mi::split_banc(&p.map).0; base == area || pin["maps"].as_array().into_iter().flatten().any(|m| m.as_str().is_some_and(|m| mi::split_banc(m).0 == base)) };
    let floor = pin["floor"].as_str();
    let mut extra = vec![];
    if !pin["maps"].is_null() || places.is_empty() {
        for map in pin_maps(index, pin, row.zone) { if !places.iter().any(|p| p.map == map) { extra.push(Place { map, x, y: 0.0, z, real: None }); } }
    }
    for p in places.iter_mut().filter(|p| ours(p)) { p.real = Some((p.x, p.z)); p.x = x; p.z = z; }
    places.extend(extra);
    for p in &mut places { if let Some(y) = floor.and_then(|f| floor_height(index, &p.map, f)) { p.y = y + 0.1; } }
    finish(places, floor.is_some())
}

/// Every check's spots, on every map that shows it.
pub fn build(index: &Value, rows: &[Row]) -> Places {
    let mut out: Places = rows.iter().map(|r| (r.id.to_string(), place_one(index, r))).collect();
    for r in rows {
        if !out[r.id].is_empty() { continue; }
        let twin = SAME_SPOT.iter().find(|s| s.0 == r.id).and_then(|s| out.get(s.1)).cloned().unwrap_or_default();
        let mut found = if twin.is_empty() { shop_spots(index, r) } else { twin };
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

/// A way the game's map shows without saying where it leads, or does not show at all: what waits
/// behind it would look missing.
struct Way { from: &'static str, age: Option<&'static str>, to: &'static str, at: [f64; 2], rotate: f64, kind: Kind }
#[derive(PartialEq)]
enum Kind {
    Exit,
    Dungeon,
    /// The way out of a dungeon the game has no map of, on its ground floor.
    Out,
    /// A dead end of the Lost Woods, which leads back to the forest: an arrow without words.
    DeadEnd,
}
const fn way(from: &'static str, age: Option<&'static str>, to: &'static str, at: [f64; 2], rotate: f64, kind: Kind) -> Way { Way { from, age, to, at, rotate, kind } }
const CHILD: Option<&str> = Some("child");
const ADULT: Option<&str> = Some("adult");

/// Places and destinations come from the game's own doors (FieldAndDungeonEntranceEventRequestActor)
/// and from the map's nameless arrows; `rotate` is that of the game, in degrees to the left from the top.
const WAYS: &[Way] = &[
    // The ranch lies inside the plain: no door, hence no arrow in the game.
    way("HyruleField", None, "LonLonRanch", [-60.2, 180.5], 170.0, Kind::Exit),
    way("GerudoFortress", None, "GerudoTrainingGround", [5.21, 3.21], 180.0, Kind::Dungeon),
    way("GerudoTrainingGround", None, "GerudoFortress", [-1.8, 6.9], 180.0, Kind::Out),
    way("InsideGanonCastle", None, "GanonCastle", [0.0, 97.1], 180.0, Kind::Out),
    way("ZoraFountain", CHILD, "InsideJabuJabuBelly", [18.08, -24.48], 270.0, Kind::Dungeon),
    way("ZoraFountain", ADULT, "IceCavern", [46.97, -66.04], 0.0, Kind::Dungeon),
    way("HountedWasteland", None, "DesertColossus", [-107.21, -55.8], 90.0, Kind::Exit),
    way("HountedWasteland", ADULT, "GerudoFortress", [122.94, 57.77], 270.0, Kind::Exit),
    way("LostWood", None, "KokiriForest", [0.0, 7.0], 180.0, Kind::Exit),
    way("LostWood", None, "SacredForestMeadow", [24.0, -83.7], 0.0, Kind::Exit),
    way("LostWood", None, "GoronCity", [24.0, -35.66], 0.0, Kind::Exit),
    way("LostWood", None, "ZoraRiver", [68.5, -25.6], 270.0, Kind::Exit),
    way("LostWood", None, "KokiriForest", [0.0, -9.5], 0.0, Kind::DeadEnd),
    way("LostWood", None, "KokiriForest", [24.0, 9.5], 180.0, Kind::DeadEnd),
    way("LostWood", None, "KokiriForest", [14.5, -24.0], 90.0, Kind::DeadEnd),
    way("LostWood", None, "KokiriForest", [47.9, -14.5], 180.0, Kind::DeadEnd),
    way("LostWood", None, "KokiriForest", [57.5, -48.1], 270.0, Kind::DeadEnd),
    way("LostWood", None, "KokiriForest", [57.5, -72.0], 270.0, Kind::DeadEnd),
    way("LostWood", None, "KokiriForest", [47.9, -81.5], 0.0, Kind::DeadEnd),
    way("LostWood", None, "KokiriForest", [14.5, -72.0], 90.0, Kind::DeadEnd),
    way("LostWood", None, "KokiriForest", [24.0, -62.5], 180.0, Kind::DeadEnd),
    // Shortcuts the game's map keeps to itself.
    way("ZoraRiver", None, "LostWood", [122.6, -11.8], 180.0, Kind::Exit),
    way("ZoraDomain", CHILD, "LakeHylia", [-1.8, -2.1], 180.0, Kind::Exit),
    way("LakeHylia", CHILD, "ZoraDomain", [-137.4, 445.2], 0.0, Kind::Exit),
    way("GerudoValley", None, "LakeHylia", [10.0, 65.8], 180.0, Kind::Exit),
];

/// The markers of a map, with the ways the game leaves out or leaves without a name.
pub fn signposts(key: &str, markers: &[Value]) -> Vec<Value> {
    let (base, age, _) = mi::split_banc(key);
    let mut out = markers.to_vec();
    for w in WAYS.iter().filter(|w| w.from == base && (w.age.is_none() || w.age == age)) {
        let label = format!("Vers {}", crate::gui::labels::zone_fr(w.to));
        // A later game file may name it itself.
        if markers.iter().any(|m| m["label"] == label.as_str()) { continue; }
        // The game's nameless arrow, or its plain icon of the place, gives way to the named one.
        let same = |m: &Value| (m["label"] == "Sortie" || m["label"] == crate::gui::labels::zone_fr(w.to).as_str())
            && (m["x"].as_f64().unwrap_or(f64::INFINITY) - w.at[0]).hypot(m["z"].as_f64().unwrap_or(f64::INFINITY) - w.at[1]) < 3.0;
        let dungeon = w.kind == Kind::Dungeon;
        out.retain(|m| !same(m));
        out.push(serde_json::json!({"kind": if dungeon { "dungeon" } else { "exit" }, "label": label, "x": w.at[0], "y": 0.0, "z": w.at[1], "floor": (w.kind == Kind::Out).then_some("1F"),
            "icon": i64::from(dungeon), "shop": null, "rotate": w.rotate, "quiet": w.kind == Kind::DeadEnd}));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn index() -> Value {
        let l = json!({"center": [0, 0], "height": 1500, "aspect": 1.4, "picture": "p", "floors": [], "markers": []});
        let mut layouts = Map::new();
        for k in ["KakarikoVillage_Child", "KakarikoVillage_Adult", "KokiriForest_Child", "KokiriForest_Adult", "HyruleField_Child", "HyruleField_Adult", "LakeHylia_Child", "LakeHylia_Adult",
            "Market_Child", "Market_Adult", "GerudoFortress_Adult", "GoronCity_Child", "GoronCity_Adult", "DeathMountainCrater_Child", "DeathMountainCrater_Adult"] { layouts.insert(k.into(), l.clone()); }
        let mut d = l.clone();
        d["floors"] = json!([{"label": "1F", "y": 0.0}, {"label": "B2", "y": -20.0}]);
        layouts.insert("InsideTheDekuTree".into(), d);
        layouts["Market_Child"]["markers"] = json!([{"kind": "facility", "icon": 22, "x": 30.0, "y": 0.0, "z": 40.0, "floor": null}, {"kind": "facility", "icon": 18, "x": -10.0, "y": 0.0, "z": 20.0, "floor": null, "shop": "Market Bazaar"}]);
        json!({"layouts": layouts, "maps": {}, "areas": {"HyruleField": [["LakeHylia", -200.0, 0.0, 500.0, 100.0, 50.0, 100.0]]},
            "loose": {"77": [["DeathMountainCrater_Child", 5.0, 1.0, 6.0]]},
            "checks": {
                "KokiriForest#1": [["KokiriForest_Child", -300.0, 2.0, 10.0], ["KokiriForest_Adult", -300.0, 2.0, 10.0]],
                "HyruleField#gs#9": [["HyruleField_Child", -210.0, 1.0, 520.0]],
                "ap#Hideout 1 Torch Jail Gerudo Key": [["GerudoFortress_Adult", 1.0, 2.0, 3.0]],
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
        // Both prizes stand on the game's own bowling icon.
        for name in ["Market Bombchu Bowling First Prize", "Market Bombchu Bowling Second Prize"] {
            assert!(at(&format!("npc#{name}"), name, "Market", "").iter().all(|p| (p.x, p.z) == (30.0, 40.0)));
        }
        // What has no icon of its own keeps its spot.
        assert_eq!(facility_icon("Market Lost Dog"), None);
        assert_eq!(facility_icon("GF HBA 1000 Points"), Some(7));
        assert_eq!(facility_icon("Kak 30 Gold Skulltula Reward"), Some(24));
        // Archipelago's shop lines stand around the game's icon of their shop, on the child's town only.
        let goods: Vec<Vec<Place>> = (1..=8).map(|n| { let name = format!("Market Bazaar Item {n}"); at(&format!("ap#{name}"), &name, "Market", "") }).collect();
        assert!(goods.iter().all(|g| maps(g) == ["Market_Child"] && g.iter().all(|p| (p.x + 10.0).hypot(p.z - 20.0) < 3.0)));
        assert_ne!((goods[0][0].x, goods[0][0].z), (goods[1][0].x, goods[1][0].z));
        assert!(at("ap#Market Bazaar Item 1", "Market Bazaar Item 1", "KakarikoVillage", "").is_empty());
    }
    /// Every nameless arrow of the game's maps says where it leads, and each map that lies behind
    /// no arrow of the game has its own.
    #[test]
    fn every_way_says_where_it_leads() {
        let m = |kind: &str, label: &str, x: f64, z: f64| json!({"kind": kind, "label": label, "x": x, "y": 0.0, "z": z, "floor": null, "icon": 0, "shop": null, "rotate": 0.0});
        let said = |v: &[Value]| { let mut l: Vec<String> = v.iter().filter(|m| m["quiet"] != true).map(|m| m["label"].as_str().unwrap().to_string()).collect(); l.sort(); l };
        for key in ["HyruleField_Child", "HyruleField_Adult"] {
            assert_eq!(said(&signposts(key, &[m("exit", "Vers Lac Hylia", -93.0, 398.0)])), ["Vers Lac Hylia", "Vers Ranch Lon Lon"]);
        }
        // The game's two arrows at one spot become one; the dead ends have no words.
        let woods: Vec<Value> = [(68.5, -25.6), (24.0, -35.66), (24.0, -35.66), (24.0, -83.7), (0.0, 7.0), (0.0, -9.5), (24.0, 9.5), (14.5, -24.0), (47.9, -14.5), (57.5, -48.1), (57.5, -72.0), (47.9, -81.5), (14.5, -72.0), (24.0, -62.5)]
            .iter().map(|p| m("exit", "Sortie", p.0, p.1)).collect();
        let v = signposts("LostWood_Child", &woods);
        assert_eq!((v.len(), said(&v)), (13, ["Vers Bosquet Sacré", "Vers Forêt Kokiri", "Vers Rivière Zora", "Vers Village Goron"].map(String::from).to_vec()));
        assert!(v.iter().all(|m| m["label"] != "Sortie"));
        // Jabu-Jabu for the child, the cavern for the adult, each in the place of the nameless arrow.
        assert_eq!(said(&signposts("ZoraFountain_Child", &[m("dungeon", "Sortie", 18.08, -24.48)])), ["Vers Ventre de Jabu-Jabu"]);
        assert_eq!(said(&signposts("ZoraFountain_Adult", &[m("dungeon", "Sortie", 46.97, -66.04)])), ["Vers Caverne de Glace"]);
        assert_eq!(said(&signposts("GerudoFortress_Adult", &[m("facility", "Gymnase Gerudo", 5.21, 3.21), m("facility", "Charpentier", 33.0, -67.0)])), ["Charpentier", "Vers Gymnase Gerudo"]);
        assert_eq!(said(&signposts("HountedWasteland_Child", &[m("exit", "Sortie", -107.21, -55.8)])), ["Vers Colosse du Désert"]);
        // What the game names itself stays as it is.
        let named = [m("exit", "Vers Ranch Lon Lon", 1.0, 2.0)];
        assert_eq!(signposts("HyruleField_Child", &named), named);
        for w in WAYS { assert!(crate::gui::labels::zone_of_arrow(&format!("Vers {}", crate::gui::labels::zone_fr(w.to))).is_some(), "{}", w.to); }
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
        let layout = json!({"center": [0, 0], "height": 1500, "aspect": 1.4, "picture": "p", "floors": [], "markers": []});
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
        let index = json!({"layouts": layouts, "checks": checks, "loose": {}});
        let zones: Vec<String> = list.iter().map(|c| zone_of(c["name"].as_str().unwrap(), c["zone"].as_str().unwrap())).collect();
        let rows: Vec<Row> = list.iter().zip(&zones).map(|(c, z)| { let id = c["id"].as_str().unwrap(); Row { id, name: c["name"].as_str().unwrap(), zone: z,
            hash: tracked[id]["collection"]["hash"].as_str().unwrap_or("") } }).collect();
        let places = build(&index, &rows);
        let mut without: Vec<&str> = rows.iter().filter(|r| !places.contains_key(r.id)).map(|r| r.id).collect();
        without.sort();
        // Read from the characters and loose actors of the game's maps (map_index).
        assert_eq!(without, ["ap#Bottom of the Well Freestanding Key", "ap#DMC GS Bean Patch", "ap#DMC GS Crate", "ap#GC Medigoron", "ap#GC Pot Freestanding PoH",
            "ap#GV Waterfall Freestanding PoH", "ap#HC Malon Egg",
            "ap#Hideout 1 Torch Jail Gerudo Key", "ap#Hideout 2 Torches Jail Gerudo Key", "ap#Hideout 3 Torches Jail Gerudo Key", "ap#Hideout 4 Torches Jail Gerudo Key", "ap#Shadow Temple Freestanding Key",
            "npc#GC Rolling Goron as Adult", "npc#GC Rolling Goron as Child", "npc#Graveyard Dampe Gravedigging Tour", "npc#Kak Man on Roof", "npc#LH Lab Dive"]);
        // Each one is on its own zone's picture, or where the game puts it (the chests in the
        // hands of the Spirit Temple's statue are outside, over the desert).
        for r in &rows {
            for p in places.get(r.id).into_iter().flatten() {
                let zone = mi::split_banc(&p.map).0;
                assert!(zone == picture_zone(r.zone) || r.id.starts_with(&format!("{zone}#")), "{} on {}", r.id, p.map);
            }
        }
    }
    /// What the game says of its own map wins: the icon and its floor, a grotto's entrance, the
    /// door of the boss, the floors of a room.
    #[test]
    fn spots_follow_the_game_s_own_map() {
        let mut i = index();
        i["layouts"]["ForestTemple"] = json!({"center": [0, 0], "height": 100, "aspect": 1.0, "picture": null,
            "floors": [{"label": "B1", "y": 0.0}, {"label": "1F", "y": 20.0}, {"label": "2F", "y": 40.0}],
            "markers": [{"kind": "boss", "icon": 0, "x": 5.0, "z": -5.0, "floor": "B1"}]});
        i["checks"]["ForestTemple#gs#1"] = json!([["ForestTemple", 10.0, 45.0, 10.0]]);
        i["checks"]["ForestTemple#2"] = json!([["ForestTemple", -20.0, 45.0, -20.0]]);
        i["checks"]["ForestTemple#heart#3"] = json!([["ForestTemple", 0.0, 90.0, -80.0]]);
        i["checks"]["HyruleField#pots#4"] = json!([["HyruleField_Child", 12.0, 80.0, 0.0]]);
        i["checks"]["HyruleField#pots#5"] = json!([["HyruleField_Child", 12.0, 95.0, 0.0]]);
        i["checks"]["HyruleField#pots#6"] = json!([["HyruleField_Child", 12.0, 95.0, 3000.0]]);
        i["icons"] = json!({"ForestTemple": {"1": [30.0, 12.0, "1F"]}});
        i["holes"] = json!({"HyruleField_Child": [[0.0, 2.0, 100.0, 78.0]]});
        i["rooms"] = json!({"ForestTemple": {"boss": 1, "floors": [["B1", "1F"], ["B1"]], "points": [[-20, 44, -19, 0], [0, 90, -79, 1]]}});
        let one = |id: &str, zone: &str| build(&i, &[Row { id, name: id, zone, hash: "" }]).remove(id).unwrap().remove(0);
        let floor = |p: &Place| mi::floor_at(&i["layouts"][&p.map], Some(p.y)).unwrap();
        let p = one("ForestTemple#gs#1", "ForestTemple");
        assert_eq!((p.x, p.z, p.real, floor(&p).as_str()), (30.0, 12.0, Some((10.0, 10.0)), "1F"));
        // Its height says 2F, its room is only on B1 and 1F.
        let p = one("ForestTemple#2", "ForestTemple");
        assert_eq!((p.x, p.z, p.real, floor(&p).as_str()), (-20.0, -20.0, None, "1F"));
        let p = one("ForestTemple#heart#3", "ForestTemple");
        assert_eq!((p.x, p.z, floor(&p).as_str()), (5.0, -5.0, "B1"));
        // In the grotto, then on the grass above it, then off the picture.
        assert_eq!((one("HyruleField#pots#4", "HyruleField").x, one("HyruleField#pots#5", "HyruleField").x), (0.0, 12.0));
        let f = mi::frame(&i["layouts"]["HyruleField_Child"]);
        assert!(one("HyruleField#pots#6", "HyruleField").z < f[3]);
        // Link too: in that room, never on 2F.
        assert_eq!(mi::floor_of(&i, "ForestTemple", [-20.0, 45.0, -20.0]).as_deref(), Some("1F"));
        assert_eq!(mi::floor_of(&i, "ForestTemple", [40.0, 45.0, 90.0]).as_deref(), Some("2F"));
    }
    #[test]
    fn ages_follow_the_names() {
        // Named for the child: not on the adult's map.
        assert_eq!(maps(&at("x", "KF GS Bean Patch (child)", "KokiriForest", "")), ["KokiriForest_Child"]);
        assert_eq!(maps(&at("scrub#DMC Deku Scrub", "scrub#DMC Deku Scrub", "DeathMountainCrater", "")), ["DeathMountainCrater_Child"]);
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
