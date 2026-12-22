//! Readable names for the remake's own checks (game/check_names.py).
use crate::game::remake_world::{Groups, Maps};
use crate::pyv::{dict_of, gs, list_of, num};
use indexmap::IndexMap;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};

pub const ZONE_CODES: &[(&str, &str)] = &[
    ("KokiriForest", "KF"), ("LostWood", "LW"), ("SacredForestMeadow", "SFM"), ("HyruleField", "HF"),
    ("Market", "Market"), ("HyruleCastle", "HC"), ("GanonCastle", "OGC"), ("KakarikoVillage", "Kak"),
    ("Graveyard", "Graveyard"), ("DeathMountainTrail", "DMT"), ("GoronCity", "GC"), ("DeathMountainCrater", "DMC"),
    ("ZoraRiver", "ZR"), ("ZoraDomain", "ZD"), ("ZoraFountain", "ZF"), ("LakeHylia", "LH"), ("GerudoValley", "GV"),
    ("GerudoFortress", "GF"), ("HountedWasteland", "Wasteland"), ("DesertColossus", "Colossus"),
    ("InsideTheDekuTree", "DT"), ("DodongoCavern", "DC"), ("InsideJabuJabuBelly", "Jabu"), ("ForestTemple", "FoT"),
    ("FireTemple", "FiT"), ("WaterTemple", "WT"), ("ShadowTemple", "ShT"), ("SpiritTemple", "SpT"),
    ("BottomOfTheWell", "BotW"), ("IceCavern", "IC"), ("GerudoTrainingGround", "GTG"), ("InsideGanonCastle", "GCastle"),
];
const SUBZONE_CODES: &[(&str, &str)] = &[("LakeHylia", "LH"), ("LonLonRanch", "LLR"), ("TimeTemple", "ToT")];
const KIND_CODES: &[(&str, &str)] = &[("chest", "chest"), ("skulltula", "gs"), ("shop", "shop"), ("pots", "pot"), ("bushes", "bush"),
    ("rocks", "rock"), ("crates", "crate"), ("beehives", "beehive"), ("trees", "tree"), ("bossheart", "heart_container")];
const FREESTANDING_KINDS: &[(&str, &str)] = &[("Obj_Heart_Piece", "heart_piece"), ("Obj_Heart", "heart")];
static INTERIOR_FAMILIES: Lazy<Vec<(Regex, Option<&'static str>)>> = Lazy::new(|| vec![
    (Regex::new(r"^Land_Kokiri_(Interior|House_Inside)").unwrap(), Some("house")),
    (Regex::new(r"^Land_LonLon_Interior").unwrap(), Some("ranch_house")),
    (Regex::new(r"^Land_LakeHrl_HouseInside").unwrap(), Some("lab")),
    (Regex::new(r"^Land_GerudoValley_Tent_Interior").unwrap(), Some("tent")),
    (Regex::new(r"^Land_Kakariko_(House|WindmillHouse)(_|$)").unwrap(), Some("house")),
    (Regex::new(r"^Land_Graveyard_Interior").unwrap(), Some("house")),
    (Regex::new(r"^Land_DampeGrave_Room").unwrap(), Some("dampe_grave")),
    (Regex::new(r"^Land_RoyalFamilyTomb_Room").unwrap(), Some("royal_tomb")),
    (Regex::new(r"^Land_Zora_Shop").unwrap(), Some("shop")),
    (Regex::new(r"^Land_HrlCity_Shop([A-Z][A-Za-z]*)_Inside").unwrap(), None),
    (Regex::new(r"^Land_TempleOfTime_Inside").unwrap(), Some("temple_of_time")),
    (Regex::new(r"^Land_Gerudo_Fortress(PotRoom|Room|HousePrison)").unwrap(), Some("fortress_room")),
]);
const MARKET_SHOPS: &[(&str, &str)] = &[("TreasureBox", "treasure_chest_game"), ("Mask", "mask_shop"), ("Medicine", "potion_shop"),
    ("Bombchu", "bombchu_shop"), ("Bazaar", "bazaar"), ("Shooting", "shooting_gallery"),
    ("Bowling", "bombchu_bowling"), ("BombBoring", "bombchu_bowling"), ("Target", "shooting_gallery")];
const OWNER_PROPS: &[(&str, &str)] = &[("Animal_Cow_LinkHouse", "links_house")];
const ROOM_NAMES: &[((&str, &str), &str)] = &[(("KokiriForest", "house_1"), "know_it_all_house"), (("KokiriForest", "house_2"), "midos_house"),
    (("KokiriForest", "house_3"), "sarias_house"), (("KokiriForest", "house_4"), "twins_house")];
const CLUSTER_LINK: f64 = 10.0;
const CLUSTER_MARGIN: f64 = 1.5;
const CLUSTER_HEIGHT: f64 = 5.0;
const NEAR: f64 = 10.0;
static NAMED_NPC: Lazy<Regex> = Lazy::new(|| Regex::new(r"^Npc_[A-Za-z]+_([A-Z][a-z]+(?:[A-Z][a-z]+)*)_(Child|Adult)$").unwrap());
const NOT_A_NAME: &[&str] = &["RunningMan", "Invisible", "Shop"];

/// 'DodongoCavernSide' -> 'dodongo_cavern_side'.
pub fn snake(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut spaced = String::new();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && c.is_ascii_uppercase() && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit()) { spaced.push('_'); }
        spaced.push(*c);
    }
    let lower = spaced.to_lowercase();
    let mut out = String::new();
    let mut gap = false;
    for c in lower.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap { out.push('_'); gap = false; }
            out.push(c);
        } else { gap = true; }
    }
    if gap { out.push('_'); }
    out.trim_matches('_').to_string()
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    let mut s = 0.0;
    for (x, y) in a.iter().zip(b.iter()) { s += (x - y) * (x - y); }
    s.sqrt()
}

type Point = (Vec<f64>, String);

fn clusters(points: &[Point]) -> Vec<Vec<Point>> {
    let mut groups = vec![];
    let mut left: Vec<Point> = points.to_vec();
    while let Some(first) = left.pop() {
        let mut group = vec![first.clone()];
        let mut frontier = vec![first];
        while !frontier.is_empty() {
            let current = std::mem::take(&mut frontier);
            for point in &current {
                let near: Vec<Point> = left.iter().filter(|p| distance(&p.0, &point.0) <= CLUSTER_LINK).cloned().collect();
                for p in &near {
                    if let Some(i) = left.iter().position(|q| q == p) { left.remove(i); }
                }
                group.extend(near.iter().cloned());
                frontier.extend(near);
            }
        }
        groups.push(group);
    }
    groups
}

fn entrance_label(name: &str) -> Option<String> {
    static FROM: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(From|To)").unwrap());
    static SIDE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(Side|Entrance|_Under|UnderWater)$").unwrap());
    let tail = if name.contains('_') { name.splitn(2, '_').nth(1).unwrap() } else { name };
    let tail = FROM.replace(tail, "").to_string();
    let tail = SIDE.replace(&tail, "").to_string();
    let label = snake(&tail);
    if label.is_empty() { None } else { Some(format!("{label}_entrance")) }
}

#[derive(Default, Clone)]
pub struct Marks {
    pub rooms: Vec<(String, Vec<f64>, Vec<f64>)>,
    pub points: Vec<(String, Vec<f64>)>,
    pub areas: Vec<(String, Vec<f64>, Vec<f64>)>,
}

fn floats(v: &Value) -> Vec<f64> { v.as_array().map(|a| a.iter().map(|x| num(x).unwrap_or(f64::NAN)).collect()).unwrap_or_default() }

pub fn landmarks(maps: &Maps) -> IndexMap<String, Marks> {
    #[derive(Default)]
    struct Found { interior: BTreeMap<String, Vec<Point>>, points: Vec<(String, Vec<f64>, &'static str)>, areas: Vec<(String, Vec<f64>, Vec<f64>)>, owners: Vec<(String, Vec<f64>)> }
    let mut by_folder: IndexMap<String, Found> = IndexMap::new();
    for (path, map) in maps {
        let folder = path.split('/').nth(1).unwrap_or("").to_string();
        let found = by_folder.entry(folder).or_default();
        for actor in list_of(&map.root, "Actors") {
            let gyaml = gs(actor, "Gyaml");
            let Some(position) = actor.get("Translate").filter(|p| crate::pyv::truthy(p)) else { continue };
            let position = floats(position);
            let empty = Map::new();
            let dynamic = dict_of(actor, "Dynamic").unwrap_or(&empty);
            if gyaml == "LocationArea" {
                if let Some(code) = dynamic.get("Location").and_then(Value::as_str).and_then(|l| SUBZONE_CODES.iter().find(|(k, _)| *k == l)) {
                    let scale = actor.get("Scale").filter(|s| crate::pyv::truthy(s)).cloned().unwrap_or(serde_json::json!([1, 1, 1]));
                    let scale = if scale.is_array() { floats(&scale) } else { vec![num(&scale).unwrap_or(f64::NAN); 3] };
                    found.areas.push((code.1.to_string(), position, scale));
                    continue;
                }
            }
            let mut matched = false;
            for (pattern, kind) in INTERIOR_FAMILIES.iter() {
                if let Some(m) = pattern.captures(gyaml) {
                    let kind = match kind {
                        Some(k) => k.to_string(),
                        None => {
                            let g = m.get(1).unwrap().as_str();
                            MARKET_SHOPS.iter().find(|(k, _)| *k == g).map(|(_, v)| v.to_string()).unwrap_or_else(|| format!("{}_shop", snake(g)))
                        }
                    };
                    found.interior.entry(kind).or_default().push((position.clone(), gyaml.to_string()));
                    matched = true;
                    break;
                }
            }
            if matched { continue; }
            if let Some((_, owner)) = OWNER_PROPS.iter().find(|(g, _)| *g == gyaml) { found.owners.push((owner.to_string(), position.clone())); }
            let npc = NAMED_NPC.captures(gyaml);
            let no_name = !crate::pyv::opt_truthy(actor.get("Name"));
            if let Some(npc) = npc.filter(|n| !NOT_A_NAME.contains(&n.get(1).unwrap().as_str()) && no_name) {
                found.points.push((snake(npc.get(1).unwrap().as_str()), position, "npc"));
            } else if gyaml.starts_with("BGM_Shop") {
                let parts: Vec<&str> = gyaml.split('_').collect();
                let kind = if parts.len() > 3 { parts[3] } else { "" };
                let label = match kind { "Medicine" => "potion_shop", "Bombchu" => "bombchu_shop", "Mask" => "mask_shop", _ => "shop" };
                found.points.push((label.to_string(), position, "shop"));
            } else if gyaml == "Land_HidingHole_Base" {
                found.points.push(("grotto".into(), position, "grotto"));
            } else if gyaml == "FieldAndDungeonEntranceEventRequestActor" && crate::pyv::opt_truthy(actor.get("Name")) {
                if let Some(label) = entrance_label(gs(actor, "Name")) { found.points.push((label, position, "entrance")); }
            }
        }
    }
    let mut result = IndexMap::new();
    for (folder, found) in by_folder {
        let mut rooms: Vec<(String, Vec<f64>, Vec<f64>, String)> = vec![];
        for (kind, props) in &found.interior {
            for cluster in clusters(props) {
                let mut low: Vec<f64> = (0..3).map(|i| cluster.iter().map(|p| p.0[i]).fold(f64::INFINITY, f64::min) - CLUSTER_MARGIN).collect();
                let mut high: Vec<f64> = (0..3).map(|i| cluster.iter().map(|p| p.0[i]).fold(f64::NEG_INFINITY, f64::max) + CLUSTER_MARGIN).collect();
                low[1] -= CLUSTER_HEIGHT;
                high[1] += CLUSTER_HEIGHT;
                if cluster.len() < 3 && kind == "house" { continue; }
                let inside = |p: &[f64]| (0..3).all(|i| low[i] <= p[i] && p[i] <= high[i]);
                let owner = found.owners.iter().find(|(_, pos)| inside(pos)).map(|(l, _)| l.clone())
                    .or_else(|| found.points.iter().find(|(_, pos, what)| *what == "npc" && inside(pos)).map(|(l, _, _)| format!("{l}_house")));
                let shop = found.points.iter().find(|(_, pos, what)| *what == "shop" && inside(pos)).map(|(l, _, _)| l.clone());
                rooms.push((owner.or(shop).unwrap_or_else(|| kind.clone()), low, high, kind.clone()));
            }
        }
        let mut plain: IndexMap<String, Vec<usize>> = IndexMap::new();
        for (i, room) in rooms.iter().enumerate() { if room.0 == room.3 { plain.entry(room.0.clone()).or_default().push(i); } }
        for (kind, same) in &plain {
            if same.len() > 1 {
                let mut order = same.clone();
                order.sort_by(|a, b| (rooms[*a].1[0], rooms[*a].1[2]).partial_cmp(&(rooms[*b].1[0], rooms[*b].1[2])).unwrap());
                for (index, r) in order.iter().enumerate() { rooms[*r].0 = format!("{kind}_{}", index + 1); }
            }
        }
        for room in rooms.iter_mut() {
            if let Some((_, n)) = ROOM_NAMES.iter().find(|((f, r), _)| *f == folder && *r == room.0) { room.0 = n.to_string(); }
        }
        result.insert(folder, Marks {
            rooms: rooms.into_iter().map(|r| (r.0, r.1, r.2)).collect(),
            points: found.points.into_iter().map(|(l, p, _)| (l, p)).collect(),
            areas: found.areas,
        });
    }
    result
}

pub fn zone_code(folder: &str, position: &[f64], marks: Option<&Marks>) -> String {
    if let Some(m) = marks {
        for (code, centre, half) in &m.areas {
            if (0..3).all(|i| (position[i] - centre[i]).abs() <= half[i]) { return code.clone(); }
        }
    }
    ZONE_CODES.iter().find(|(f, _)| *f == folder).map(|(_, c)| c.to_string()).unwrap_or_else(|| folder.to_string())
}

pub fn place_of(position: &[f64], marks: Option<&Marks>, room: Option<&Value>) -> Option<String> {
    if let Some(r) = room.filter(|r| !r.is_null()) { return Some(format!("room{}", crate::pyv::int_str(r))); }
    let m = marks?;
    for (label, low, high) in &m.rooms {
        if (0..3).all(|i| low[i] <= position[i] && position[i] <= high[i]) { return Some(label.clone()); }
    }
    let mut best = None;
    let mut best_distance = NEAR;
    for (label, point) in &m.points {
        let d = distance(point, position);
        if d <= best_distance { best = Some(label.clone()); best_distance = d; }
    }
    best
}

fn kind_of(source: Option<&str>, before: Option<&str>) -> String {
    if source == Some("freestanding") {
        if let Some((_, k)) = FREESTANDING_KINDS.iter().find(|(b, _)| Some(*b) == before) { return k.to_string(); }
        return if before.unwrap_or("").starts_with("Obj_Rupee") { "rupee".into() } else { "item".into() };
    }
    let s = source.unwrap_or("");
    KIND_CODES.iter().find(|(k, _)| *k == s).map(|(_, v)| v.to_string())
        .unwrap_or_else(|| snake(if s.is_empty() { "item" } else { s }))
}

/// Set `label` on every variant of the positioned checks (chest groups and map sources).
pub fn label_entries(maps: &Maps, groups: &mut Groups, extra: &mut IndexMap<String, Value>) {
    let marks = landmarks(maps);
    // (is_group, gid)
    let mut rows: Vec<(bool, String)> = groups.keys().map(|g| (true, g.clone())).collect();
    for (gid, entry) in extra.iter() {
        let v = list_of(entry, "variants");
        if !v.is_empty() && v[0].get("position").is_some() && v[0].get("resource").is_some() { rows.push((false, gid.clone())); }
    }
    let mut named: IndexMap<String, Vec<(f64, f64, f64, String, bool)>> = IndexMap::new();
    for (is_group, gid) in &rows {
        let (variants, source, before): (&[Value], Option<&str>, Option<&str>) = if *is_group {
            let v = &groups[gid];
            (v.as_slice(), Some("chest"), v[0].get("before").and_then(Value::as_str))
        } else {
            let e = &extra[gid];
            (list_of(e, "variants"), e.get("source").and_then(Value::as_str), e.get("before").and_then(Value::as_str))
        };
        let first = &variants[0];
        let Some(position) = first.get("position").filter(|p| crate::pyv::truthy(p)) else { continue };
        let position = floats(position);
        let folder = first.get("folder").and_then(Value::as_str).filter(|f| !f.is_empty()).map(String::from)
            .unwrap_or_else(|| gs(first, "resource").split('/').nth(1).unwrap_or("").to_string());
        let dynamic: Option<Value> = match first.get("dynamic") {
            Some(d) if !d.is_null() => Some(d.clone()),
            _ => {
                let actors = maps.get(gs(first, "resource")).map(|m| list_of(&m.root, "Actors")).unwrap_or(&[]);
                first.get("index").and_then(Value::as_u64).filter(|i| (*i as usize) < actors.len())
                    .and_then(|i| actors[i as usize].get("Dynamic").cloned())
            }
        };
        let dynamic = dynamic.filter(|d| d.is_object());
        let room = dynamic.as_ref().and_then(|d| d.get("DefaultDungeonRoomIndex"));
        let m = marks.get(&folder);
        let code = zone_code(&folder, &position, m);
        let stem = if source == Some("shop") {
            let shop_item = if gid.matches('#').count() >= 3 { gid.split('#').nth(2).unwrap().to_string() } else { before.unwrap_or("item").to_string() };
            let item = match crate::game::extra_sources::shop_item(&shop_item) {
                Some(i) => i.to_string(),
                None => {
                    static TAIL: Lazy<Regex> = Lazy::new(|| Regex::new(r"_0?(\d)$").unwrap());
                    TAIL.replace(shop_item.strip_prefix("Shop_").unwrap_or(&shop_item), "_$1").to_string()
                }
            };
            let item = item.strip_prefix("Buy ").unwrap_or(&item).to_string();
            let place = place_of(&position, m, room).unwrap_or_else(|| "shop".into());
            format!("{code}_{place}_{}", snake(&item))
        } else {
            let place = place_of(&position, m, room);
            [Some(code), place, Some(kind_of(source, before))].into_iter().flatten().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_")
        };
        named.entry(stem).or_default().push((position[0], position[2], position[1], gid.clone(), *is_group));
    }
    for (stem, mut members) in named {
        members.sort_by(|a, b| (a.0, a.1, a.2).partial_cmp(&(b.0, b.1, b.2)).unwrap().then_with(|| a.3.cmp(&b.3)));
        for (index, (_, _, _, gid, is_group)) in members.into_iter().enumerate() {
            let label = Value::String(format!("{stem}_{}", index + 1));
            let variants: &mut Vec<Value> = if is_group { groups.get_mut(&gid).unwrap() }
                else { extra.get_mut(&gid).unwrap().get_mut("variants").unwrap().as_array_mut().unwrap() };
            for v in variants.iter_mut() { crate::pyv::set_key(v, "label", label.clone()); }
        }
    }
}

pub static LABEL_OVERRIDES: Lazy<HashMap<String, String>> = Lazy::new(|| {
    serde_json::from_str::<HashMap<String, String>>(include_str!("../../data/label_overrides.json")).unwrap_or_default()
});

pub fn label_override(key: &str) -> Option<&'static String> { LABEL_OVERRIDES.get(key) }

/// The readable name of a positioned check, or None (events, NPC gifts...).
pub fn entry_label(entry: &Value) -> Option<String> {
    let label = list_of(entry, "variants").iter().find_map(|v| v.get("label").and_then(Value::as_str).filter(|l| !l.is_empty()))?;
    for key in [label.to_string(), format!("{label} (child)"), format!("{label} (adult)")] {
        if let Some(o) = LABEL_OVERRIDES.get(&key) { return Some(o.clone()); }
    }
    Some(label.to_string())
}
