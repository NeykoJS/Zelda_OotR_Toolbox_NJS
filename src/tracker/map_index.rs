//! Where each check sits on the game's own maps, and how the pause-menu pictures sit over the
//! world (map_index.py, map_layout.py, map_images.py, icon_extract.py). Read once from the
//! player's game file and kept in the state folder: map names, positions and check ids, then
//! the pictures decoded on the player's machine. No game asset is shipped.
use crate::game::gamefs::GameFs;
use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const FORMAT: &str = "oot-remake-map-index/v5";
const MAP_MENU: &str = "Game/MapMenuInfo/MapMenuInfo.game__ui__MapMenuInfo.bgyml";
const MAP_CAPTURE: &str = "Game/MapCaptureInfo/MapCaptureInfo.game__MapCaptureInfo.bgyml";
const MAP_PARAM: &str = "Banc/BancBasedResource/MapParam.byml.zs";
const FIELD_PICTURES: &str = "UI/CustomTex/Map/Field/";
const DUNGEON_PICTURES: &str = "UI/CustomTex/Map/Dungeon/";
pub const ASPECT: f64 = 2000.0 / 1440.0;
pub const PICTURE_WIDTH: u32 = 1400;

// ------------------------------------------------------------------ names
/// (base map, age, variant) of a map name or file: `KakarikoVillage_Adult_Alternative`.
pub fn split_banc(name: &str) -> (String, Option<&'static str>, String) {
    let mut n = name.rsplit('/').next().unwrap_or("").split('.').next().unwrap_or("").to_string();
    for s in ["_Dynamic", "_Static"] { if let Some(x) = n.strip_suffix(s) { n = x.to_string(); } }
    for (marker, age) in [("_Child", "child"), ("_Adult", "adult")] {
        if let Some(i) = n.find(marker) {
            let tail = &n[i + marker.len()..];
            if i > 0 && (tail.is_empty() || tail.starts_with('_')) { return (n[..i].to_string(), Some(age), tail.trim_start_matches('_').to_string()); }
        }
    }
    (n, None, String::new())
}

/// The map a name or file belongs to: `KokiriForest_Child`.
pub fn map_key(name: &str) -> String {
    let (base, age, variant) = split_banc(name);
    let mut parts = vec![base];
    if let Some(a) = age { let mut c = a.chars(); parts.push(c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()); }
    if !variant.is_empty() { parts.push(variant); }
    parts.join("_")
}

// ------------------------------------------------------------------ layouts
fn facility(icon: i64) -> Option<(&'static str, Option<&'static str>)> {
    Some(match icon {
        0 => ("Salle du boss", None), 1 => ("Foire aux masques", None), 3 => ("Gymnase Gerudo", None),
        4 => ("Boutique de Missiles", Some("Market Bombchu Shop")), 5 => ("Course d'Igor", None), 6 => ("Grenouilles", None),
        7 => ("Tir à cheval", None), 8 => ("Jeu des cocottes", None), 9 => ("Parcours d'obstacles", None),
        11 => ("Fontaine de la Grande Fée", None), 13 => ("Boutique Kokiri", Some("KF Shop")), 14 => ("Boutique Goron", Some("GC Shop")),
        15 => ("Boutique Zora", Some("ZD Shop")), 16 => ("Apothicaire", Some("Market Potion Shop")), 17 => ("Apothicaire", Some("Kak Potion Shop")),
        18 => ("Bazar", Some("Market Bazaar")), 19 => ("Bazar", Some("Kak Bazaar")), 20 => ("Jeu d'adresse", Some("Market Shooting Gallery")),
        21 => ("Jeu d'adresse", Some("Kak Shooting Gallery")), 22 => ("Bowling Teigneux", Some("Market Bombchu Bowling")),
        23 => ("Chasse aux trésors", Some("Market Treasure Chest Game")), 24 => ("Maison des Skulltulas", Some("Kak 10 Gold Skulltula")),
        26 => ("Fouilles d'Igor", None), 27 => ("Plongeon", Some("ZD Diving Minigame")), 28 => ("Étang", None),
        29 => ("Apothicaire de la vieille", Some("Kak Granny")), 30 => ("Acheteur d'Esprits", None), 31 => ("Skull Kid", None),
        32 => ("Coureur", None), 33 => ("Théâtre Mojo", None), 34 => ("Vendeur de haricots", Some("ZR Magic Bean Salesman")),
        35..=37 => ("Charpentier", None), 38 => ("Forteresse Gerudo", None),
        _ => return None,
    })
}

fn floor_label(n: i64) -> String { if n >= 0 { format!("{}F", n + 1) } else { format!("B{}", -n) } }

fn xyz(v: Option<&Value>) -> Option<[f64; 3]> {
    let a = v?.as_array()?;
    if a.len() != 3 { return None; }
    let mut o = [0.0; 3];
    for i in 0..3 { o[i] = (a[i].as_f64()? * 100.0).round() / 100.0; }
    Some(o)
}

fn markers(block: &Value, floor: Option<&str>) -> Vec<Value> {
    let mut out = vec![];
    for a in block.get("EntranceAnchor").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let Some(w) = xyz(a.get("Trans")) else { continue };
        if a.get("IsVisible").and_then(|v| v.as_bool()) == Some(false) { continue; }
        let to = a.get("Location").and_then(|v| v.as_str()).unwrap_or("");
        let icon = a.get("IconType").and_then(|v| v.as_i64()).unwrap_or(0);
        out.push(json!({"kind": if icon == 1 { "dungeon" } else { "exit" }, "label": if to.is_empty() { "Sortie".to_string() } else { format!("Vers {}", crate::gui::labels::zone_fr(to)) },
            "x": w[0], "y": w[1], "z": w[2], "floor": floor, "icon": icon, "shop": Value::Null, "rotate": a.get("IconRotate").and_then(|v| v.as_f64()).unwrap_or(0.0)}));
    }
    for f in block.get("Facility").and_then(|v| v.as_array()).cloned().unwrap_or_default() {
        let Some(w) = xyz(f.get("Trans")) else { continue };
        let icon = f.get("IconType").and_then(|v| v.as_i64()).unwrap_or(-1);
        let (label, shop) = match facility(icon) {
            Some((l, s)) => (l.to_string(), s),
            None => {
                let re1 = regex::Regex::new(r"^(HaveTalked(_Special)?\.|HavePlayedEvent\.)").unwrap();
                let re2 = regex::Regex::new(r"_(FirstTalk|Talked|MapIcon.*|MinigameIcon.*)$").unwrap();
                let n = re1.replace(f.get("GameDataHashName").and_then(|v| v.as_str()).unwrap_or(""), "").to_string();
                let l = re2.replace(&n, "").replace('_', " ");
                (if l.is_empty() { "Lieu".into() } else { l }, None)
            }
        };
        out.push(json!({"kind": if icon == 0 { "boss" } else { "facility" }, "label": label, "x": w[0], "y": w[1], "z": w[2], "floor": floor, "icon": icon, "shop": shop}));
    }
    out
}

fn dungeon_pictures(base: &str, label: &str, members: &[String]) -> (Option<String>, Option<String>) {
    let head = format!("{DUNGEON_PICTURES}{base}_{label}_");
    let mut mains: Vec<&String> = members.iter().filter(|m| m.starts_with(&head) && m.ends_with("_Main.bntx.zs")).collect();
    let mut backs: Vec<&String> = members.iter().filter(|m| m.starts_with(&head) && m.ends_with("_Back.bntx.zs")).collect();
    mains.sort(); backs.sort();
    (mains.first().map(|s| s.to_string()), backs.first().map(|s| s.to_string()))
}

/// (min x, min z, max x, max z) of the world a picture covers.
pub fn frame(layout: &Value) -> [f64; 4] {
    let cx = layout["center"][0].as_f64().unwrap_or(0.0);
    let cz = layout["center"][1].as_f64().unwrap_or(0.0);
    let w = layout["height"].as_f64().unwrap_or(1.0);
    let h = w / layout["aspect"].as_f64().unwrap_or(ASPECT);
    [cx - w / 2.0, cz - h / 2.0, cx + w / 2.0, cz + h / 2.0]
}

fn inside_count(layout: &Value) -> usize {
    let f = frame(layout);
    layout["markers"].as_array().map(|a| a.iter().filter(|m| {
        let (x, z) = (m["x"].as_f64().unwrap_or(0.0), m["z"].as_f64().unwrap_or(0.0));
        f[0] <= x && x <= f[2] && f[1] <= z && z <= f[3]
    }).count()).unwrap_or(0)
}

pub fn build_layouts(menu: &Value, capture: &Value, params: &Value, members: &[String]) -> Map<String, Value> {
    let areas = menu.get("MapMenuParamArray").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let cameras = capture.get("MapCaptureParamArray").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut layouts = Map::new();
    for (index, area) in areas.iter().enumerate() {
        let Some(camera) = cameras.get(index) else { continue };
        let Some(centre) = camera.get("CameraPos") else { continue };
        let height = camera.get("Height").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if height == 0.0 { continue; }
        let names: Vec<String> = area.get("BancName").and_then(|v| v.as_array()).map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
        let pictures: Vec<String> = area.get("TextureName").and_then(|v| v.as_array()).map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
        let extra: Vec<String> = area.get("ChangeBancInfo").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|i| i.get("BancName").and_then(|b| b.as_str()).filter(|s| !s.is_empty()).map(String::from)).collect()).unwrap_or_default();
        for (slot, banc) in names.iter().chain(extra.iter()).enumerate() {
            if banc.is_empty() { continue; }
            let key = map_key(banc);
            let picture_name = if pictures.is_empty() { String::new() } else { pictures[slot.min(1).min(pictures.len() - 1)].clone() };
            let pn = picture_name.as_bytes();
            let dungeon = camera.get("IsDungeon").and_then(|v| v.as_bool()).unwrap_or(false) || (!picture_name.is_empty() && !(pn.len() >= 3 && pn[pn.len() - 3] == b'_'));
            let mut layout = json!({"center": [centre.get("X").and_then(|v| v.as_f64()).unwrap_or(0.0), centre.get("Z").and_then(|v| v.as_f64()).unwrap_or(0.0)],
                "height": height, "aspect": ASPECT, "picture": Value::Null, "floors": [], "markers": []});
            let param = params.get(banc.as_str()).or_else(|| params.get(key.as_str())).cloned().unwrap_or(json!({}));
            if dungeon {
                let lowest = param.get("MinFloor").and_then(|v| v.as_i64()).unwrap_or(0);
                let mut floors = vec![]; let mut marks = vec![];
                for (i, floor) in param.get("Floor").and_then(|v| v.as_array()).cloned().unwrap_or_default().iter().enumerate() {
                    let label = floor_label(lowest + i as i64);
                    let base = if picture_name.is_empty() { banc.clone() } else { picture_name.clone() };
                    let (main, back) = dungeon_pictures(&base, &label, members);
                    floors.push(json!({"label": label, "y": floor.get("TransY").and_then(|v| v.as_f64()).unwrap_or(0.0), "picture": main, "back": back}));
                    marks.extend(markers(floor, Some(&label)));
                }
                layout["floors"] = Value::Array(floors);
                layout["markers"] = Value::Array(marks);
            } else {
                let member = if picture_name.is_empty() { None } else { Some(format!("{FIELD_PICTURES}{picture_name}.bntx.zs")) };
                layout["picture"] = member.filter(|m| members.is_empty() || members.contains(m)).map(Value::from).unwrap_or(Value::Null);
                layout["markers"] = Value::Array(markers(&param, None));
            }
            let has = !layout["picture"].is_null() || layout["floors"].as_array().map(|f| f.iter().any(|x| !x["picture"].is_null())).unwrap_or(false)
                || layout["markers"].as_array().map(|m| !m.is_empty()).unwrap_or(false);
            if !has { continue; }
            if !layouts.contains_key(&key) || inside_count(&layout) > inside_count(&layouts[&key]) { layouts.insert(key, layout); }
        }
    }
    layouts
}

pub fn read_layouts(game: &GameFs) -> Result<Map<String, Value>> {
    let doc = |p: &str| -> Result<Value> {
        let raw = game.read(p)?;
        let data = if p.ends_with(".zs") { game.decompress(&raw)? } else { raw };
        Ok(crate::pyv::node_value(&crate::formats::byml::root_of(&data)?))
    };
    let members: Vec<String> = game.members.keys().filter(|m| m.starts_with("UI/CustomTex/Map/")).cloned().collect();
    Ok(build_layouts(&doc(MAP_MENU)?, &doc(MAP_CAPTURE)?, &params(game)?, &members))
}

fn params(game: &GameFs) -> Result<Value> {
    Ok(crate::pyv::node_value(&crate::formats::byml::root_of(&game.decompress(&game.read(MAP_PARAM)?)?)?))
}

/// Where the game itself draws each chest, Skulltula and heart piece on its map, and on which
/// floor: map → hash → [x, z, floor]. What lies in a grotto is drawn at its entrance.
pub fn game_icons(params: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for (banc, param) in params.as_object().into_iter().flatten() {
        let mut found = Map::new();
        let lowest = param["MinFloor"].as_i64().unwrap_or(0);
        let floors = param["Floor"].as_array().into_iter().flatten().enumerate().map(|(i, f)| (Some(floor_label(lowest + i as i64)), f));
        for (floor, block) in std::iter::once((None, param)).chain(floors) {
            for list in ["TBox", "CollectSign", "CollectSignAll", "CollectHeart", "CollectHeartAll"] {
                for e in block[list].as_array().into_iter().flatten() {
                    let (Some(p), Some(hash)) = (xyz(e.get("Trans")), e.get("InstanceID").map(crate::pyv::int_str)) else { continue };
                    found.entry(hash).or_insert(json!([p[0], p[2], floor]));
                }
            }
        }
        if !found.is_empty() { out.insert(map_key(banc), Value::Object(found)); }
    }
    out
}

/// The floors each room of a dungeon belongs to, as labels, in the order of the rooms.
fn room_floors(param: &Value) -> Vec<Vec<String>> {
    param["Room"].as_array().into_iter().flatten().map(|r| r["Floor"].as_array().into_iter().flatten().filter_map(|f| f.as_i64()).map(floor_label).collect()).collect()
}

/// The two dungeons the game has no map of (the Gerudo Training Ground and the inside of Ganon's
/// Castle): their floors, and a plan made of the room each object belongs to.
fn plan_layout(param: &Value, points: &[Value]) -> Option<Value> {
    let lowest = param["MinFloor"].as_i64().unwrap_or(0);
    let floors: Vec<Value> = param["Floor"].as_array()?.iter().enumerate()
        .map(|(i, f)| json!({"label": floor_label(lowest + i as i64), "y": f["TransY"].as_f64().unwrap_or(0.0), "picture": null, "back": null})).collect();
    let rooms = room_floors(param);
    let mut spots: std::collections::BTreeMap<usize, (Vec<f64>, Vec<f64>)> = Default::default();
    for p in points {
        let (Some(x), Some(z), Some(r)) = (p[0].as_f64(), p[2].as_f64(), p[3].as_u64()) else { continue };
        let s = spots.entry(r as usize).or_default();
        s.0.push(x); s.1.push(z);
    }
    let mut plan = vec![];
    let mut all = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for (room, (mut xs, mut zs)) in spots {
        let Some(on) = rooms.get(room).filter(|f| !f.is_empty() && xs.len() > 3) else { continue };
        xs.sort_by(f64::total_cmp); zs.sort_by(f64::total_cmp);
        // A room is as large as what stands in it; a stray object does not stretch it.
        let ends = |v: &[f64]| { let cut = v.len() / 25; (v[cut] - 1.5, v[v.len() - 1 - cut] + 1.5) };
        let ((x0, x1), (z0, z1)) = (ends(&xs), ends(&zs));
        all = [all[0].min(x0), all[1].min(z0), all[2].max(x1), all[3].max(z1)];
        plan.push(json!([on, x0, z0, x1, z1]));
    }
    if plan.is_empty() || floors.is_empty() { return None; }
    let width = ((all[2] - all[0]) * 1.12).max((all[3] - all[1]) * 1.12 * ASPECT);
    Some(json!({"center": [(all[0] + all[2]) / 2.0, (all[1] + all[3]) / 2.0], "height": width, "aspect": ASPECT, "picture": null, "floors": floors, "markers": [], "plan": plan}))
}

/// Label of the floor at height `y` (dungeon), or None.
pub fn floor_at(layout: &Value, y: Option<f64>) -> Option<String> {
    let mut floors: Vec<&Value> = layout["floors"].as_array()?.iter().collect();
    if floors.is_empty() { return None; }
    floors.sort_by(|a, b| a["y"].as_f64().unwrap_or(0.0).total_cmp(&b["y"].as_f64().unwrap_or(0.0)));
    let Some(y) = y else {
        return floors.iter().find(|f| f["label"] == "1F").or(floors.first()).and_then(|f| f["label"].as_str()).map(String::from);
    };
    let mut chosen = floors[0];
    for f in &floors { if y >= f["y"].as_f64().unwrap_or(0.0) - 0.5 { chosen = f; } }
    chosen["label"].as_str().map(String::from)
}

pub fn floor_range(layout: &Value, label: &str) -> (f64, f64) {
    let mut floors: Vec<&Value> = layout["floors"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    floors.sort_by(|a, b| a["y"].as_f64().unwrap_or(0.0).total_cmp(&b["y"].as_f64().unwrap_or(0.0)));
    for (i, f) in floors.iter().enumerate() {
        if f["label"] == label {
            let top = floors.get(i + 1).map(|n| n["y"].as_f64().unwrap_or(0.0)).unwrap_or(f64::INFINITY);
            return (f["y"].as_f64().unwrap_or(0.0) - 0.5, top - 0.5);
        }
    }
    (f64::NEG_INFINITY, f64::INFINITY)
}

/// The room of a dungeon a spot is in: that of the closest object. Rooms lie on top of each other:
/// a metre up or down counts as three.
pub fn room_of(index: &Value, key: &str, at: [f64; 3]) -> Option<usize> {
    let near = |p: &Value| (0..3).map(|i| ((p[i].as_f64().unwrap_or(f64::INFINITY) - at[i]) * [1.0, 3.0, 1.0][i]).powi(2)).sum::<f64>();
    index["rooms"][key]["points"].as_array()?.iter().map(|p| (near(p), p)).filter(|p| p.0 < 900.0).min_by(|a, b| a.0.total_cmp(&b.0)).and_then(|p| p.1[3].as_u64()).map(|r| r as usize)
}

/// The floor of a dungeon a spot is on. The height alone is wrong in a tall room: the game ties
/// each room to its floors, so the room (that of the closest object) has the last word.
pub fn floor_of(index: &Value, key: &str, at: [f64; 3]) -> Option<String> {
    let layout = &index["layouts"][key];
    let by_height = floor_at(layout, Some(at[1]))?;
    let on: Vec<&str> = index["rooms"][key]["floors"][room_of(index, key, at).unwrap_or(usize::MAX)].as_array().into_iter().flatten().filter_map(|f| f.as_str()).collect();
    if on.is_empty() || on.contains(&by_height.as_str()) { return Some(by_height); }
    let mut order: Vec<&Value> = layout["floors"].as_array()?.iter().collect();
    order.sort_by(|a, b| a["y"].as_f64().unwrap_or(0.0).total_cmp(&b["y"].as_f64().unwrap_or(0.0)));
    let rank = |l: &str| order.iter().position(|f| f["label"] == l).map(|n| n as i64);
    let here = rank(&by_height)?;
    on.into_iter().filter_map(|l| Some(((rank(l)? - here).abs(), l))).min_by_key(|x| x.0).map(|x| x.1.to_string()).or(Some(by_height))
}

/// Where the map marks the boss's door, for a spot inside the boss's room off the picture.
pub fn boss_door(index: &Value, layout: &Value, key: &str, at: [f64; 3]) -> Option<[f64; 3]> {
    let boss = index["rooms"][key]["boss"].as_u64()? as usize;
    let f = frame(layout);
    if (f[0]..f[2]).contains(&at[0]) && (f[1]..f[3]).contains(&at[2]) || room_of(index, key, at) != Some(boss) { return None; }
    let m = layout["markers"].as_array()?.iter().find(|m| m["kind"] == "boss")?;
    let floor = layout["floors"].as_array()?.iter().find(|x| x["label"] == m["floor"])?;
    Some([m["x"].as_f64()?, floor["y"].as_f64()? + 0.1, m["z"].as_f64()?])
}

/// A floor in the words of the game's own French map: « RdC », « 1er », « -1 ».
pub fn floor_fr(label: &str) -> String {
    match label.strip_suffix('F').and_then(|n| n.parse::<i64>().ok()) {
        Some(1) => "RdC".into(),
        Some(2) => "1er".into(),
        Some(n) => format!("{}e", n - 1),
        None => label.replacen('B', "-", 1),
    }
}

// ------------------------------------------------------------------ index
fn spots(variants: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for v in variants {
        let (Some(res), Some(pos)) = (v.get("resource").and_then(|r| r.as_str()), v.get("position").and_then(|p| p.as_array())) else { continue };
        if pos.len() != 3 { continue; }
        let Some(p) = pos.iter().map(|x| x.as_f64().map(|f| (f * 100.0).round() / 100.0)).collect::<Option<Vec<f64>>>() else { continue };
        let spot = json!([map_key(res), p[0], p[1], p[2]]);
        if !out.contains(&spot) { out.push(spot); }
    }
    out
}

fn map_folders(variants: &[Value], folders: &mut Map<String, Value>) {
    for v in variants {
        let Some(res) = v.get("resource").and_then(|r| r.as_str()) else { continue };
        let parts: Vec<&str> = res.split('/').collect();
        if parts.len() >= 3 && parts[0] == "Banc" && !folders.contains_key(&map_key(res)) { folders.insert(map_key(res), Value::from(parts[1])); }
    }
}

fn source_of(nup: &Path) -> Result<Value> {
    let m = std::fs::metadata(nup)?;
    let mtime = m.modified()?.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    Ok(json!({"path": crate::paths::resolve(nup).to_string_lossy(), "size": m.len(), "mtime_ns": mtime}))
}

pub fn cache_path() -> PathBuf { crate::paths::state_dir().join("map_index.json") }
pub fn pictures_dir() -> PathBuf { crate::paths::state_dir().join("maps") }

pub fn load_cached(nup: Option<&Path>) -> Option<Value> {
    let data: Value = serde_json::from_slice(&std::fs::read(cache_path()).ok()?).ok()?;
    if data.get("format").and_then(|v| v.as_str()) != Some(FORMAT) || !data["checks"].is_object() { return None; }
    if let Some(n) = nup { if let Ok(src) = source_of(n) { if data.get("source") != Some(&src) { return None; } } }
    Some(data)
}

pub fn scan_game(nup: &Path, report: &dyn Fn(&str)) -> Result<Value> {
    let game = GameFs::open(nup)?;
    let (maps, groups, _) = crate::game::remake_world::scan_maps(&game, report)?;
    report("Positions des checks…");
    let extra = crate::game::extra_sources::collect(&game, &maps)?;
    let mut layouts = read_layouts(&game).unwrap_or_default();
    let params = params(&game).unwrap_or_default();
    let mut checks = Map::new();
    let mut folders = Map::new();
    for (gid, variants) in &groups {
        let found = spots(variants);
        map_folders(variants, &mut folders);
        if !found.is_empty() { checks.insert(gid.clone(), Value::Array(found)); }
    }
    for (gid, entry) in &extra {
        let variants = entry.get("variants").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let found = spots(&variants);
        map_folders(&variants, &mut folders);
        if found.is_empty() { continue; }
        let e = checks.entry(gid.clone()).or_insert(Value::Array(vec![]));
        let arr = e.as_array_mut().unwrap();
        for s in found { if !arr.contains(&s) { arr.push(s); } }
    }
    let mut seen = scan_actors(&maps);
    for (gid, entry) in &extra {
        if !EVENT_SOURCES.contains(&entry.get("source").and_then(|s| s.as_str()).unwrap_or("")) { continue; }
        let found = seen.event_spots(entry);
        if !found.is_empty() { checks.entry(gid.clone()).or_insert(Value::Array(found)); }
    }
    seen.add_people(&mut checks);
    let (icons, rooms) = (game_icons(&params), rooms_of(&params, std::mem::take(&mut seen.rooms), &mut layouts));
    let paths: Vec<Value> = maps.keys().map(|p| json!({"resource": p})).collect();
    map_folders(&paths, &mut folders);
    Ok(json!({"format": FORMAT, "source": source_of(nup)?, "checks": checks, "maps": folders, "layouts": layouts,
        "icons": icons, "rooms": rooms, "holes": seen.holes, "areas": seen.areas, "night": seen.night, "loose": seen.loose}))
}

/// The rooms of each dungeon (their floors, and spots known to be in each); adds the layouts the game lacks.
pub fn rooms_of(params: &Value, points: Map<String, Value>, layouts: &mut Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (key, points) in points {
        let floors = room_floors(&params[&key]);
        if floors.is_empty() { continue; }
        if !layouts.contains_key(&key) {
            if let Some(l) = plan_layout(&params[&key], points.as_array().map(|a| a.as_slice()).unwrap_or_default()) { layouts.insert(key.clone(), l); }
        }
        let boss = params[&key]["BossRoomId"].as_u64();
        out.insert(key, json!({"floors": floors, "points": points, "boss": boss}));
    }
    out
}

const EVENT_SOURCES: &[&str] = &["npc", "scrub", "fairy", "quest", "song"];
/// Conversations not named after who holds them: (script, character, map folder).
const EVENT_ACTORS: &[(&str, &str, Option<&str>)] = &[
    ("Goto_HyruleCastle", "Npc_Hylia_Malon_Child", Some("HyruleCastle")), ("Dm_HrlCastle_0050", "Npc_Hylia_Zelda_Child", Some("HyruleCastle")),
    ("Npc_Hylia_049_Adult", "Npc_Hylia_049_Adult", Some("KakarikoVillage")), ("Dm_DeathMtTrail_0050", "Npc_Goron_Biggoron_Adult", None),
];
/// Checks the shuffle leaves out, given by someone who stands on the maps.
const PEOPLE: &[(&str, &str, &str)] = &[
    ("ap#HC Malon Egg", "Npc_Hylia_Malon_Child", "HyruleCastle"), ("ap#Kak Anju as Adult", "Npc_Hylia_049_Adult", "KakarikoVillage"),
    ("ap#GV Cow", "Animal_Cow_GerudoValley", "GerudoValley"), ("ap#KF Links House Cow", "Animal_Cow_LinkHouse", "KokiriForest"),
];

/// The keys the game lets fall in a jail or a room: (object, map folder, check).
const KEYS: &[(&str, &str, &str)] = &[
    ("Obj_Dungeon_SmallKey_GerudoFortress_04", "GerudoFortress", "ap#Hideout 1 Torch Jail Gerudo Key"),
    ("Obj_Dungeon_SmallKey_GerudoFortress_03", "GerudoFortress", "ap#Hideout 2 Torches Jail Gerudo Key"),
    ("Obj_Dungeon_SmallKey_GerudoFortress_01", "GerudoFortress", "ap#Hideout 3 Torches Jail Gerudo Key"),
    ("Obj_Dungeon_SmallKey_GerudoFortress_02", "GerudoFortress", "ap#Hideout 4 Torches Jail Gerudo Key"),
    ("Obj_Dungeon_SmallKey", "BottomOfTheWell", "ap#Bottom of the Well Freestanding Key"),
    ("Obj_Dungeon_SmallKey", "ShadowTemple", "ap#Shadow Temple Freestanding Key"),
];

/// What the maps' actors tell besides the checks' own positions.
#[derive(Default)]
pub struct Seen {
    /// Characters: name → (map path, position).
    people: std::collections::BTreeMap<String, Vec<(String, [f64; 3])>>,
    /// Map folder → [[zone, centre x y z, half size x y z]].
    areas: Map<String, Value>,
    /// Hashes of the Gold Skulltulas that only come out at night.
    night: Vec<Value>,
    /// Skulltulas and heart pieces by their hash, for the checks the shuffle leaves out.
    loose: Map<String, Value>,
    /// Grottos: map → [[x and z of the entrance, its height, height of the ground inside]].
    pub holes: Map<String, Value>,
    /// Dungeons: map → [[x, y, z, room]].
    pub rooms: Map<String, Value>,
    /// Keys that are not among the shuffled places: check → its spot.
    pub keys: Map<String, Value>,
    entrances: Vec<(String, [f64; 3])>,
    grounds: Vec<(String, [f64; 3])>,
}

fn scan_actors(maps: &crate::game::remake_world::Maps) -> Seen {
    let mut seen = Seen::default();
    for (path, map) in maps {
        for a in map.root.get("Actors").and_then(|v| v.as_array()).into_iter().flatten() {
            let Some(name) = a.get("Gyaml").and_then(|v| v.as_str()) else { continue };
            let Some(p) = xyz(a.get("Translate")) else { continue };
            seen.add(path, name, &a.get("Hash").map(crate::pyv::int_str).unwrap_or_default(), p, xyz(a.get("Scale")), a.get("Dynamic"));
        }
    }
    seen.finish();
    seen
}

impl Seen {
    pub fn add(&mut self, path: &str, name: &str, hash: &str, p: [f64; 3], scale: Option<[f64; 3]>, dynamic: Option<&Value>) {
        let folder = path.split('/').nth(1).unwrap_or("").to_string();
        if name.starts_with("Npc_") || name.starts_with("Animal_Cow_") || name.contains("LargePot") { self.people.entry(name.to_string()).or_default().push((path.to_string(), p)); }
        if name == "LocationArea" {
            let Some(zone) = dynamic.and_then(|d| d.get("Location")).and_then(|v| v.as_str())
                .and_then(|l| match l { "LakeHylia" | "LonLonRanch" => Some(l), "TimeTemple" => Some("TempleOfTime"), _ => None }) else { return };
            let half = scale.unwrap_or([1.0; 3]);
            let row = json!([zone, p[0], p[1], p[2], half[0], half[1], half[2]]);
            let list = self.areas.entry(folder.clone()).or_insert(json!([])).as_array_mut().unwrap();
            if !list.contains(&row) { list.push(row); }
        }
        match name {
            "LookAttentionActor_HidingHoleEntrance" => self.entrances.push((map_key(path), p)),
            // Where Link lands in a grotto.
            "Obj_Plant_MagicBeanLeaf_A_02" => self.grounds.push((map_key(path), p)),
            _ => {}
        }
        if let Some((_, _, gid)) = KEYS.iter().find(|k| k.0 == name && k.1 == folder) {
            // The game has a second one of each jail key, below the ground.
            let spot = self.keys.entry(gid.to_string()).or_insert(json!([]));
            if spot[0][2].as_f64().is_none_or(|y| y < p[1]) { *spot = json!([[map_key(path), p[0], p[1], p[2]]]); }
        }
        if let Some(room) = dynamic.and_then(|d| d.get("DefaultDungeonRoomIndex")).and_then(|v| v.as_i64()).filter(|r| *r >= 0) {
            let point = json!([p[0].round(), p[1].round(), p[2].round(), room]);
            let list = self.rooms.entry(map_key(path)).or_insert(json!([])).as_array_mut().unwrap();
            if !list.contains(&point) { list.push(point); }
        }
        let gold = name == "Enemy_Skulltula_Gold";
        if gold && dynamic.and_then(|d| d.get(crate::patching::qol_patches::NOCTURNAL_FIELD)).and_then(|v| v.as_bool()) == Some(true) && !self.night.contains(&json!(hash)) {
            self.night.push(json!(hash));
        }
        if (gold || matches!(name, "Obj_Heart_Piece" | "Obj_GerudoValley_Heart_Piece")) && !hash.is_empty() {
            self.loose.entry(hash.to_string()).or_insert(json!([])).as_array_mut().unwrap().push(json!([map_key(path), p[0], p[1], p[2]]));
        }
    }
    /// The checks the shuffle leaves out: who gives them, and the keys that fall somewhere.
    pub fn add_people(&self, checks: &mut Map<String, Value>) {
        let mut add = |gid: &str, found: Vec<Value>| if !found.is_empty() { checks.entry(gid.to_string()).or_insert(Value::Array(found)); };
        for (gid, spot) in &self.keys { add(gid, spot.as_array().cloned().unwrap_or_default()); }
        for (gid, actor, folder) in PEOPLE { add(gid, self.person(&|n| n == *actor, Some(folder))); }
        add("ap#GC Medigoron", self.person(&|n| n.starts_with("Npc_") && n.contains("Medigoron"), Some("GoronCity")));
        // The pot is a heart piece's: the pot itself, not its lid.
        add("ap#GC Pot Freestanding PoH", self.person(&|n| n.contains("LargePot") && !n.contains("Lid"), Some("GoronCity")));
    }
    /// Each grotto's entrance lies right above its ground.
    pub fn finish(&mut self) {
        for (map, e) in std::mem::take(&mut self.entrances) {
            let under = self.grounds.iter().filter(|(m, g)| *m == map && (g[0] - e[0]).hypot(g[2] - e[2]) < 1.5 && g[1] < e[1] - 8.0).map(|g| g.1[1]).max_by(f64::total_cmp);
            let Some(ground) = under else { continue };
            let row = json!([e[0], e[2], e[1], ground]);
            let list = self.holes.entry(map).or_insert(json!([])).as_array_mut().unwrap();
            if !list.contains(&row) { list.push(row); }
        }
    }
    /// The one spot per map where someone stands, in one map folder only; none when it is unclear.
    fn person(&self, is: &dyn Fn(&str) -> bool, folder: Option<&str>) -> Vec<Value> {
        let of = |path: &str| path.split('/').nth(1).unwrap_or("").to_string();
        let mut per_map: std::collections::BTreeMap<String, Vec<[f64; 3]>> = Default::default();
        let mut folders = std::collections::BTreeSet::new();
        for (_, spots) in self.people.iter().filter(|(n, _)| is(n)) {
            for (path, p) in spots {
                let f = of(path);
                if folder.map(|w| w != f).unwrap_or(false) { continue; }
                folders.insert(f);
                let list = per_map.entry(map_key(path)).or_default();
                if !list.iter().any(|q| (0..3).all(|i| (q[i] - p[i]).abs() < 0.1)) { list.push(*p); }
            }
        }
        if folders.len() != 1 || per_map.values().any(|v| v.len() != 1) { return vec![]; }
        per_map.into_iter().map(|(m, v)| json!([m, v[0][0], v[0][1], v[0][2]])).collect()
    }
    /// A gift's conversation is named after who gives it: where that character stands.
    fn event_spots(&self, entry: &Value) -> Vec<Value> {
        let mut stems: Vec<&str> = entry["variants"].as_array().into_iter().flatten()
            .filter_map(|v| v["resource"].as_str()?.rsplit('/').next()?.split('.').next()).collect();
        stems.sort(); stems.dedup();
        let mut out: Vec<Value> = vec![];
        for stem in stems {
            let (actor, folder) = EVENT_ACTORS.iter().find(|e| e.0 == stem).map(|e| (e.1, e.2)).unwrap_or((stem, None));
            for s in self.person(&|n| n == actor, folder) { if !out.contains(&s) { out.push(s); } }
        }
        out
    }
}

pub fn ensure_index(nup: &Path, report: &dyn Fn(&str)) -> Result<Value> {
    if let Some(c) = load_cached(Some(nup)) { return Ok(c); }
    if !nup.is_file() { bail!(trf!("Choisis le fichier du jeu (.nup) dans Configuration pour placer les checks sur la carte.", "Choose the game file (.nup) in Setup to place the checks on the map.")); }
    let index = scan_game(nup, report)?;
    let file = cache_path();
    std::fs::create_dir_all(file.parent().unwrap())?;
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(&index)?)?;
    std::fs::rename(&tmp, &file)?;
    Ok(index)
}

// ------------------------------------------------------------------ pictures
const ASTC: &[(u32, (usize, usize))] = &[(0x2d, (4, 4)), (0x2e, (5, 4)), (0x2f, (5, 5)), (0x30, (6, 5)), (0x31, (6, 6)), (0x32, (8, 5)), (0x33, (8, 6)), (0x34, (8, 8))];

fn u16at(d: &[u8], o: usize) -> u16 { u16::from_le_bytes([d[o], d[o + 1]]) }
fn u32at(d: &[u8], o: usize) -> u32 { u32::from_le_bytes(d[o..o + 4].try_into().unwrap()) }
fn u64at(d: &[u8], o: usize) -> u64 { u64::from_le_bytes(d[o..o + 8].try_into().unwrap()) }

/// Tegra block-linear → rows of 16-byte ASTC blocks (icon_extract.deblock_linear).
fn deblock_linear(raw: &[u8], wb: usize, hb: usize, bh_log2: u32) -> Vec<u8> {
    let gob_h = 1usize << bh_log2;
    let width_gobs = (wb * 16).div_ceil(64);
    let mut out = vec![0u8; wb * hb * 16];
    for y in 0..hb {
        let gob_row = (y / (8 * gob_h)) * 512 * gob_h * width_gobs + ((y % (8 * gob_h)) / 8) * 512;
        let y_in = (y & 1) * 16 + ((y >> 1) & 1) * 32 + ((y >> 2) & 1) * 128;
        for x in 0..wb {
            let a = gob_row + (x / 4) * 512 * gob_h + y_in + (x & 1) * 64 + ((x >> 1) & 1) * 256;
            if a + 16 <= raw.len() { out[(y * wb + x) * 16..(y * wb + x + 1) * 16].copy_from_slice(&raw[a..a + 16]); }
        }
    }
    out
}

/// RGBA image of a `.bntx` texture (decompressed bytes).
pub fn decode_bntx(data: &[u8]) -> Result<image::RgbaImage> {
    if &data[..4] != b"BNTX" { bail!("not a BNTX"); }
    let at = data.windows(4).position(|w| w == b"BRTI").context("BRTI absent")?;
    if u16at(data, at + 0x12) != 0 { bail!("linear layout not supported"); }
    let fmt = u32at(data, at + 0x1C) >> 8;
    let (width, height) = (u32at(data, at + 0x24) as usize, u32at(data, at + 0x28) as usize);
    let layout = u32at(data, at + 0x34);
    let size = u32at(data, at + 0x50) as usize;
    let mips = u64at(data, at + 0x70) as usize;
    let start = u64at(data, mips) as usize;
    let raw = &data[start..(start + size).min(data.len())];
    let (bw, bh) = ASTC.iter().find(|a| a.0 == fmt).map(|a| a.1).with_context(|| format!("format {fmt:#x} not supported"))?;
    let (wb, hb) = (width.div_ceil(bw), height.div_ceil(bh));
    let linear = deblock_linear(raw, wb, hb, layout & 7);
    let mut pixels = vec![0u32; width * height];
    texture2ddecoder::decode_astc(&linear, width, height, bw, bh, &mut pixels).map_err(|e| anyhow::anyhow!("ASTC: {e}"))?;
    let mut img = image::RgbaImage::new(width as u32, height as u32);
    for (i, p) in pixels.iter().enumerate() {
        // texture2ddecoder gives 0xAARRGGBB.
        let (a, r, g, b) = ((p >> 24) as u8, (p >> 16) as u8, (p >> 8) as u8, *p as u8);
        img.put_pixel((i % width) as u32, (i / width) as u32, image::Rgba([r, g, b, a]));
    }
    Ok(img)
}

pub fn picture_name(member: &str, back: Option<&str>) -> String {
    let stem = member.rsplit('/').next().unwrap_or("").split('.').next().unwrap_or("");
    format!("{stem}{}.png", if back.is_some() { "+back" } else { "" })
}

pub fn picture_path(member: &str, back: Option<&str>) -> Option<PathBuf> {
    let p = pictures_dir().join(picture_name(member, back));
    p.is_file().then_some(p)
}

/// Decode a map picture from the game file into the state folder (a few seconds).
pub fn make_picture(game: &GameFs, member: &str, back: Option<&str>) -> Result<PathBuf> {
    let decode = |m: &str| -> Result<image::RgbaImage> { decode_bntx(&game.decompress(&game.read(m)?)?) };
    let mut pic = decode(member)?;
    if let Some(b) = back {
        if let Ok(below) = decode(b) {
            let mut below = image::imageops::resize(&below, pic.width(), pic.height(), image::imageops::FilterType::Triangle);
            image::imageops::overlay(&mut below, &pic, 0, 0);
            pic = below;
        }
    }
    if pic.width() > PICTURE_WIDTH {
        let h = (pic.height() as f64 * PICTURE_WIDTH as f64 / pic.width() as f64).round() as u32;
        pic = image::imageops::resize(&pic, PICTURE_WIDTH, h, image::imageops::FilterType::Lanczos3);
    }
    let dir = pictures_dir();
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(picture_name(member, back));
    let tmp = file.with_extension("tmp");
    pic.save_with_format(&tmp, image::ImageFormat::Png)?;
    std::fs::rename(&tmp, &file)?;
    Ok(file)
}

// ------------------------------------------------------------------ heading
/// Link's facing from his motion (heading.py without the rotation readings): radians in the
/// map's x→z plane, 0 = +x, π/2 = +z (down on the picture).
#[derive(Default)]
pub struct Heading { last: Option<(f64, f64)>, pub value: Option<f64> }
impl Heading {
    pub fn update(&mut self, pos: Option<[f32; 3]>) -> Option<f64> {
        let Some(p) = pos else { return self.value };
        let (x, z) = (p[0] as f64, p[2] as f64);
        match self.last {
            None => self.last = Some((x, z)),
            Some((lx, lz)) => {
                let step = (x - lx).hypot(z - lz);
                if step > 30.0 { self.last = Some((x, z)); }
                else if step >= 0.35 { self.value = Some((z - lz).atan2(x - lx)); self.last = Some((x, z)); }
            }
        }
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn people_are_found_only_when_sure() {
        let mut s = Seen::default();
        s.people.insert("Npc_SkullKid_Child".into(), vec![("Banc/LostWood/LostWood_Child_Dynamic.bcett.byml.zs".into(), [1.0, 2.0, 3.0])]);
        s.people.insert("Npc_Two".into(), vec![("Banc/LostWood/LostWood_Child_Dynamic.bcett.byml.zs".into(), [1.0, 2.0, 3.0]), ("Banc/LostWood/LostWood_Child_Static.bcett.byml.zs".into(), [9.0, 2.0, 3.0])]);
        let e = |stem: &str| json!({"variants": [{"resource": format!("Event/EventFlow/{stem}.bfevfl.zs")}, {"resource": format!("Event/EventFlow/{stem}.110.bfevfl.zs")}]});
        assert_eq!(s.event_spots(&e("Npc_SkullKid_Child")), vec![json!(["LostWood_Child", 1.0, 2.0, 3.0])]);
        assert!(s.event_spots(&e("Npc_Two")).is_empty());
    }
    #[test]
    fn floors_are_named_as_in_the_game() {
        assert_eq!(["B2", "B1", "1F", "2F", "3F"].map(floor_fr), ["-2", "-1", "RdC", "1er", "2e"]);
    }
    #[test]
    fn the_game_s_own_icons_rooms_and_grottos_are_read() {
        let params = json!({"GerudoTrainingGround": {"MinFloor": -1, "BossRoomId": -1, "Room": [{"Floor": [0]}, {"Floor": [-1]}],
                "Floor": [{"TransY": 0.0, "TBox": [{"InstanceID": 7, "Trans": [1.0, 2.0, 3.0]}]}, {"TransY": 10.0, "CollectSign": [{"InstanceID": 8, "Trans": [4.0, 5.0, 6.0]}]}]},
            "KokiriForest_Child": {"CollectHeart": [{"InstanceID": 9, "Trans": [7.0, 8.0, 9.0]}]}});
        let icons = game_icons(&params);
        assert_eq!(icons["GerudoTrainingGround"], json!({"7": [1.0, 3.0, "B1"], "8": [4.0, 6.0, "1F"]}));
        assert_eq!(icons["KokiriForest_Child"], json!({"9": [7.0, 9.0, null]}));
        let mut seen = Seen::default();
        let (gtg, kf, gf) = ("Banc/GerudoTrainingGround/GerudoTrainingGround_Static.bcett.byml.zs", "Banc/KokiriForest/KokiriForest_Child_Static.bcett.byml.zs", "Banc/GerudoFortress/GerudoFortress_Adult_Static.bcett.byml.zs");
        for n in 0..8 { seen.add(gtg, "Obj_Pot", "", [n as f64 * 4.0, 11.0, n as f64 * 2.0], None, Some(&json!({"DefaultDungeonRoomIndex": 0}))); }
        seen.add(kf, "LookAttentionActor_HidingHoleEntrance", "", [5.0, 30.0, 5.0], None, None);
        seen.add(kf, "Obj_Plant_MagicBeanLeaf_A_02", "", [5.2, 12.0, 5.0], None, None);
        // Each jail key has a double under the ground.
        seen.add(gf, "Obj_Dungeon_SmallKey_GerudoFortress_01", "", [1.0, 2.0, 3.0], None, None);
        seen.add(gf, "Obj_Dungeon_SmallKey_GerudoFortress_01", "", [4.0, 9.0, 6.0], None, None);
        seen.finish();
        assert_eq!(seen.holes["KokiriForest_Child"], json!([[5.0, 5.0, 30.0, 12.0]]));
        let mut checks = Map::new();
        seen.add_people(&mut checks);
        assert_eq!(checks["ap#Hideout 3 Torches Jail Gerudo Key"], json!([["GerudoFortress_Adult", 4.0, 9.0, 6.0]]));
        // A dungeon without a map of the game gets its floors and a plan of its rooms.
        let mut layouts = Map::new();
        let rooms = rooms_of(&params, seen.rooms, &mut layouts);
        assert_eq!(rooms["GerudoTrainingGround"]["floors"], json!([["1F"], ["B1"]]));
        let l = &layouts["GerudoTrainingGround"];
        assert_eq!((l["floors"].as_array().unwrap().len(), l["plan"].as_array().unwrap().len()), (2, 1));
        let f = frame(l);
        assert!(f[0] < 0.0 && f[2] > 28.0 && f[1] < 0.0 && f[3] > 14.0);
    }
}
