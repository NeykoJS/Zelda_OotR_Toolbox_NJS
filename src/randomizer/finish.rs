//! End of randomizer_core.generate: compression, RESTBL, manifest, checks, spoiler, tracking, publish.
use crate::catalog::hashing::murmur3;
use crate::formats::byml::{self, Node};
use crate::formats::resources::recompress;
use crate::game::item_forms::{pack_path, resolve_components};
use crate::game::remake_world::{actor_item, zone_label, ACTOR_ITEMS};
use crate::patching::item_build::GAMEDATA;
use crate::patching::qol_patches as q;
use crate::randomizer::pipeline::{Gen, OPENING};
use crate::randomizer::randomizer_core::{settings_identity, Settings, ADAPTER_VERSION, BUILD, GENERATOR_VERSION, RESTBL, TITLE};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

fn sha256(b: &[u8]) -> String { crate::randomizer::generate::sha256(b) }
fn s(v: &Value) -> &str { v.as_str().unwrap_or("") }

// ---------------------------------------------------------------- RESTBL (game/resource_allocations.py)
fn u32_at(r: &[u8], o: usize) -> u32 { u32::from_le_bytes(r[o..o + 4].try_into().unwrap()) }
fn header(raw: &[u8]) -> Result<(u32, usize, usize, usize)> {
    if raw.len() < 22 || &raw[..6] != b"RESTBL" { bail!("Invalid RESTBL table."); }
    let (version, block, count, names) = (u32_at(raw, 6), u32_at(raw, 10) as usize, u32_at(raw, 14) as usize, u32_at(raw, 18) as usize);
    if version != 1 || block != 160 || raw.len() != 22 + count * 8 + names * (block + 4) { bail!("Unsupported RESTBL format."); }
    Ok((version, block, count, names))
}
fn entry_name(raw: &[u8], position: usize, block: usize) -> String {
    let bytes = &raw[position..position + block];
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(block);
    String::from_utf8_lossy(&bytes[..end]).to_string()
}
fn target_of(path: &str) -> &str { path.strip_suffix(".zs").unwrap_or(path) }

/// Current RESTBL allocation of a resource, or None.
pub fn allocation(raw: &[u8], path: &str) -> Option<u32> {
    let (_, block, count, names) = header(raw).ok()?;
    let target = target_of(path);
    for index in 0..names {
        let position = 22 + count * 8 + index * (block + 4);
        if entry_name(raw, position, block) == target { return Some(u32_at(raw, position + block)); }
    }
    let crc = crc32fast::hash(target.as_bytes());
    (0..count).map(|i| 22 + i * 8).find(|p| u32_at(raw, *p) == crc).map(|p| u32_at(raw, p + 4))
}

fn grow_resources(raw: &[u8], growths: &BTreeMap<String, i64>) -> Result<(Vec<u8>, Vec<Value>)> {
    let (_, block, count, names) = header(raw)?;
    let mut hashes: HashMap<u32, Vec<usize>> = HashMap::new();
    for index in 0..count { let p = 22 + index * 8; hashes.entry(u32_at(raw, p)).or_default().push(p + 4); }
    let mut named: HashMap<String, Vec<usize>> = HashMap::new();
    for index in 0..names { let p = 22 + count * 8 + index * (block + 4); named.entry(entry_name(raw, p, block)).or_default().push(p + block); }
    let mut result = raw.to_vec();
    let mut records = vec![];
    let mut used = HashSet::new();
    for (path, growth) in growths {
        if *growth < 0 { bail!("Invalid resource growth."); }
        if *growth == 0 { continue; }
        let target = target_of(path);
        let digest = crc32fast::hash(target.as_bytes());
        let empty = vec![];
        let slots = named.get(target).or_else(|| hashes.get(&digest)).unwrap_or(&empty);
        if slots.len() != 1 || used.contains(&slots[0]) { bail!("Missing or ambiguous allocation: {target}"); }
        let offset = slots[0];
        used.insert(offset);
        let before = u32_at(raw, offset) as i64;
        let after = (before + growth + 4095) & !4095;
        if after >= 1 << 32 { bail!("Resource allocation too large."); }
        result[offset..offset + 4].copy_from_slice(&(after as u32).to_le_bytes());
        records.push(json!({"path": target, "crc32": format!("{digest:08x}"), "before": before, "after": after}));
    }
    Ok((result, records))
}

fn add_resources(raw: &[u8], sizes: &BTreeMap<String, u64>) -> Result<(Vec<u8>, Vec<Value>)> {
    let (version, block, count, names) = header(raw)?;
    let mut entries: Vec<(u32, u32)> = (0..count).map(|i| (u32_at(raw, 22 + i * 8), u32_at(raw, 26 + i * 8))).collect();
    let mut known: HashSet<u32> = entries.iter().map(|e| e.0).collect();
    let named: HashSet<String> = (0..names).map(|i| entry_name(raw, 22 + count * 8 + i * (block + 4), block)).collect();
    let mut records = vec![];
    for (path, size) in sizes {
        let target = target_of(path);
        let digest = crc32fast::hash(target.as_bytes());
        if known.contains(&digest) || named.contains(target) || *size == 0 || *size >= 1 << 32 { bail!("Existing RESTBL entry or invalid size: {target}"); }
        entries.push((digest, *size as u32));
        known.insert(digest);
        records.push(json!({"path": target, "crc32": format!("{digest:08x}"), "before": null, "after": size}));
    }
    entries.sort();
    let mut out = raw[..6].to_vec();
    for v in [version, block as u32, entries.len() as u32, names as u32] { out.extend_from_slice(&v.to_le_bytes()); }
    for (crc, size) in &entries { out.extend_from_slice(&crc.to_le_bytes()); out.extend_from_slice(&size.to_le_bytes()); }
    out.extend_from_slice(&raw[22 + count * 8..]);
    Ok((out, records))
}

fn pack_member_growths(source: &[u8], result: &[u8]) -> Result<Vec<(String, i64)>> {
    let before: HashMap<String, usize> = byml::sarc(source)?.into_iter().map(|(n, d)| (n, d.len())).collect();
    Ok(byml::sarc(result)?.into_iter().filter_map(|(n, d)| before.get(&n).filter(|b| d.len() > **b).map(|b| (n.clone(), d.len() as i64 - *b as i64))).collect())
}

/// Compressed files and RESTBL allocations (generate: growths, compress_changed, plain, new files, RESTBL).
pub fn compress_all(g: &Gen, skip_locked_cutscenes: bool, report: crate::randomizer::generate::Report) -> Result<(BTreeMap<String, Vec<u8>>, Vec<Value>)> {
    let game = g.game;
    let d = &game.dicts;
    let mut files = g.files.clone();
    let mut growths: BTreeMap<String, i64> = BTreeMap::new();
    let mut new_sizes: BTreeMap<String, u64> = BTreeMap::new();
    let rest_raw = game.read_plain(RESTBL)?;
    // Reading the game is quick and stays on this thread; compressing is not.
    #[derive(Clone, Copy, PartialEq)]
    enum Kind { Map, Extra, Plain, New }
    let mut work: Vec<(Kind, &String, &Vec<u8>, Vec<u8>)> = vec![];
    for (path, raw) in &g.maps { work.push((Kind::Map, path, raw, game.read(path)?)); }
    for (path, raw) in &g.extra {
        work.push((if path.ends_with(".zs") { Kind::Extra } else { Kind::Plain }, path, raw, game.read(path)?));
    }
    for (path, (raw, template)) in &g.new_files {
        work.push((Kind::New, path, raw, game.read(template)?));
        let size = ((raw.len() as u64 + 0x1000 + 4095) & !4095).max(allocation(&rest_raw, template).unwrap_or(0) as u64);
        new_sizes.insert(path.clone(), size);
    }
    let total = work.len();
    let done = crate::parallel::map(&work, |(kind, path, raw, source)| -> Result<(Vec<u8>, i64, Vec<(String, i64)>)> {
        if *kind == Kind::Plain { return Ok((raw.to_vec(), (raw.len() as i64 - source.len() as i64).max(0), vec![])); }
        let packed = recompress(raw, source, d)?;
        if *kind == Kind::New { return Ok((packed, 0, vec![])); }
        let plain = crate::formats::resources::decompress(source, d)?;
        let growth = raw.len() as i64 - plain.len() as i64;
        if *kind == Kind::Map {
            if growth < 0 { bail!("A composed map shrank unexpectedly."); }
            return Ok((packed, growth, vec![]));
        }
        let mut members = vec![];
        if path.ends_with(".pack.zs") {
            for (member, growth) in pack_member_growths(&plain, raw)? { if allocation(&rest_raw, &member).is_some() { members.push((member, growth)); } }
        }
        Ok((packed, growth.max(0), members))
    }, |count| if count % 20 == 0 { report(&format!("Compression des fichiers : {count}/{total}")); })?;
    // In the order of the work: a pack may ask for a member that is also a file of its own.
    for ((kind, path, _, _), (packed, growth, members)) in work.iter().zip(done) {
        if *kind != Kind::New { growths.insert((*path).clone(), growth); }
        files.insert((*path).clone(), packed);
        for (member, growth) in members { let e = growths.entry(member).or_insert(0); *e = (*e).max(growth); }
    }
    for (path, raw) in &g.plain {
        growths.insert(path.clone(), (raw.len() as i64 - game.read(path)?.len() as i64).max(0));
        files.insert(path.clone(), raw.clone());
    }
    let mut allocations = vec![];
    if growths.values().any(|v| *v != 0) || !new_sizes.is_empty() {
        let rest_source = game.read(RESTBL)?;
        let (mut rest, mut records) = grow_resources(&rest_raw, &growths)?;
        if !new_sizes.is_empty() { let (r, added) = add_resources(&rest, &new_sizes)?; rest = r; records.extend(added); }
        files.insert(RESTBL.into(), recompress(&rest, &rest_source, d)?);
        allocations = records;
    }
    if skip_locked_cutscenes {
        let (cutscenes, _) = q::cutscene_files(&|p| game.read(p))?;
        files.extend(cutscenes);
    }
    Ok((files, allocations))
}

// ---------------------------------------------------------------- labels (game/tracking_metadata.py)
const ITEM_LABELS: &[(&str, &str)] = &[
    ("Rupee (1)", "Green Rupee"), ("Rupees (5)", "Blue Rupee"), ("Rupees (20)", "Red Rupee"),
    ("Rupees (50)", "Purple Rupee"), ("Rupees (200)", "Gold Rupee"), ("Kokiri Sword", "Kokiri Sword"),
    ("Deku Shield", "Deku Shield"), ("Hylian Shield", "Hylian Shield"), ("Mirror Shield", "Mirror Shield"),
    ("Boomerang", "Boomerang"), ("Megaton Hammer", "Megaton Hammer"), ("Iron Boots", "Iron Boots"),
    ("Hover Boots", "Hover Boots"), ("Lens of Truth", "Lens of Truth"),
    ("Bomb Bag", "Bomb Bag"), ("Bow", "Bow / Quiver"), ("Slingshot", "Slingshot / Bullet Bag"),
    ("Progressive Hookshot", "Hookshot"), ("Progressive Strength Upgrade", "Strength Upgrade"),
    ("Progressive Scale", "Scale"), ("Progressive Wallet", "Wallet"), ("Magic Meter", "Magic"),
    ("Ocarina", "Ocarina"), ("Bottle", "Bottle"), ("Bottle with Milk", "Bottle with Milk"),
    ("Heart Container", "Heart Container"), ("Piece of Heart", "Piece of Heart"),
    ("Gold Skulltula Token", "Gold Skulltula Token"), ("Recovery Heart", "Recovery Heart"),
    ("Dins Fire", "Din's Fire"), ("Farores Wind", "Farore's Wind"), ("Nayrus Love", "Nayru's Love"),
    ("Light Arrows", "Light Arrows"), ("Ice Arrows", "Ice Arrows"),
    ("Zeldas Letter", "Zelda's Letter"), ("Weird Egg", "Weird Egg"), ("Biggoron Sword", "Biggoron's Sword"), ("Master Sword", "Master Sword"),
    ("Fire Arrows", "Fire Arrows"), ("Stone of Agony", "Stone of Agony"),
    ("Double Defense", "Double Defense"), ("Magic Jar", "Magic Jar"),
    ("Deku Stick Capacity", "Deku Stick Capacity"), ("Deku Nut Capacity", "Deku Nut Capacity"),
    ("Deku Stick (1)", "Deku Stick"), ("Deku Nuts (5)", "Deku Nuts (5)"), ("Deku Nuts (10)", "Deku Nuts (10)"),
    ("Deku Seeds (30)", "Deku Seeds (30)"), ("Bombs (5)", "Bombs (5)"), ("Bombs (10)", "Bombs (10)"),
    ("Bombs (20)", "Bombs (20)"), ("Bombchus (5)", "Bombchus (5)"),
    ("Bombchus (10)", "Bombchus (10)"), ("Bombchus (20)", "Bombchus (20)"),
    ("Arrows (5)", "Arrows (5)"), ("Arrows (10)", "Arrows (10)"), ("Arrows (30)", "Arrows (30)"),
    ("Scrub Seed", "Business Scrub Seed"), ("Gerudo Membership Card", "Gerudo Membership Card"),
    ("Kokiri Emerald", "Kokiri Emerald"), ("Goron Ruby", "Goron Ruby"), ("Zora Sapphire", "Zora Sapphire"),
    ("Forest Medallion", "Forest Medallion"), ("Fire Medallion", "Fire Medallion"),
    ("Water Medallion", "Water Medallion"), ("Spirit Medallion", "Spirit Medallion"),
    ("Shadow Medallion", "Shadow Medallion"), ("Light Medallion", "Light Medallion"),
    ("Rutos Letter", "Ruto's Letter"), ("Weird Egg", "Weird Egg"), ("Claim Check", "Claim Check"),
    ("Goron Tunic", "Goron Tunic"), ("Zora Tunic", "Zora Tunic"), ("Fairy Ocarina", "Fairy Ocarina"),
    ("Ocarina of Time", "Ocarina of Time"),
];
const DUNGEON_ITEM_KINDS: &[(&str, &str)] = &[("Small Key Ring", "Key Ring"), ("Small Key", "Small Key"), ("Boss Key", "Boss Key"), ("Map", "Map"), ("Compass", "Compass")];
const DUNGEON_LABELS: &[(&str, &str)] = &[
    ("Deku Tree", "Deku Tree"), ("Dodongos Cavern", "Dodongo's Cavern"), ("Jabu Jabus Belly", "Jabu-Jabu's Belly"),
    ("Forest Temple", "Forest Temple"), ("Fire Temple", "Fire Temple"), ("Water Temple", "Water Temple"),
    ("Shadow Temple", "Shadow Temple"), ("Spirit Temple", "Spirit Temple"),
    ("Bottom of the Well", "Bottom of the Well"), ("Ice Cavern", "Ice Cavern"),
    ("Gerudo Training Ground", "Gerudo Training Ground"), ("Ganons Castle", "Ganon's Castle"),
    ("Thieves Hideout", "Thieves' Hideout"),
];
const TIERS: &[(&str, &str)] = &[("Item_Hookshot", "Hookshot"), ("Item_Longshot", "Longshot"),
    ("Item_Gauntlet_Goron", "Goron's Bracelet"), ("Item_Gauntlet_Silver", "Silver Gauntlets"),
    ("Item_Gauntlet_Gold", "Golden Gauntlets"), ("Item_Range_Bow", "Fairy Bow"),
    ("Item_Quiver_Medium", "Big Quiver"), ("Item_Quiver_Large", "Biggest Quiver"),
    ("Item_BombBag_Small", "Bomb Bag"), ("Item_BombBag_Medium", "Big Bomb Bag"),
    ("Item_BombBag_Large", "Biggest Bomb Bag"),
    ("Item_Ocarina_Fairy", "Fairy Ocarina"), ("Item_Ocarina_Time", "Ocarina of Time"),
    ("Item_FairyBless_MPDouble", "Double Magic"), ("Item_Scale_Silver", "Silver Scale"),
    ("Item_Scale_Gold", "Golden Scale")];
fn lookup<'a>(table: &'a [(&str, &str)], key: &str) -> Option<&'a str> { table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v) }

pub fn reward_label(item: &str, actor: &str) -> String {
    if item.starts_with("Soul (") { return crate::catalog::souls::soul_label(item); }
    let canonical = actor.strip_prefix("Obj_Rando_").unwrap_or(actor);
    let canonical = canonical.strip_prefix("Obj_RandoWater_").unwrap_or(canonical);
    let canonical = canonical.strip_prefix("Shop_Rando_").unwrap_or(canonical);
    if let Some(t) = lookup(TIERS, canonical) { return t.to_string(); }
    for (kind, label) in DUNGEON_ITEM_KINDS {
        let prefix = format!("{kind} (");
        if item.starts_with(&prefix) && item.ends_with(')') {
            let dungeon = &item[prefix.len()..item.len() - 1];
            return format!("{label} — {}", lookup(DUNGEON_LABELS, dungeon).unwrap_or(dungeon));
        }
    }
    let plain = item.strip_prefix("Remake: ").unwrap_or(item);
    lookup(ITEM_LABELS, item).or_else(|| lookup(ITEM_LABELS, plain)).unwrap_or(plain).to_string()
}

/// Python `d.get(key, default)`: the stored value even when null.
fn get_or(v: &Value, key: &str, default: Value) -> Value { v.get(key).cloned().unwrap_or(default) }
fn py_str(v: &Value) -> String { match v { Value::String(x) => x.clone(), Value::Null => "None".into(), other => other.to_string() } }

fn pouch_actor(actor: &str, read_raw: &dyn Fn(&str) -> Result<Vec<u8>>) -> String {
    let inner = || -> Result<String> {
        let pack = byml::sarc(&read_raw(&format!("Pack/Actor/{actor}.pack.zs"))?)?;
        let components = resolve_components(&pack, actor)?;
        let mut r = components.iter().find(|(k, _)| k == "PouchContentRef").and_then(|(_, v)| v.as_str()).map(String::from);
        let mut merged: Vec<(String, Node)> = vec![];
        let mut seen = HashSet::new();
        while let Some(rf) = r.filter(|x| !x.is_empty()) {
            let Some(path) = pack_path(&rf) else { break };
            if !seen.insert(path.clone()) { break; }
            let data = match pack.iter().find(|(p, _)| *p == path) { Some((_, d)) => d.clone(), None => read_raw(&path)? };
            let document = byml::root_of(&data)?;
            if let Node::Map(m) = &document { for (k, v) in m { if !merged.iter().any(|(x, _)| x == k) { merged.push((k.clone(), v.clone())); } } }
            r = document.get("$parent").and_then(|v| v.as_str()).map(String::from);
        }
        let pa = merged.iter().find(|(k, _)| k == "PouchActor").and_then(|(_, v)| v.as_str()).unwrap_or("").to_string();
        Ok(if pa.is_empty() { actor.to_string() } else { pa.rsplit('/').next().unwrap().split('.').next().unwrap().to_string() })
    };
    inner().unwrap_or_else(|_| actor.to_string())
}

fn key_tracking(options: &Value, saved: &HashMap<String, HashSet<u64>>) -> Vec<Value> {
    use crate::catalog::keys::{BOSS_KEY_DUNGEONS, RING_DUNGEONS, TRACKED_BOSS_KEYS, APPLIED_PREFIX};
    let removed_small = options.get("shuffle_smallkeys").and_then(|v| v.as_str()) == Some("remove");
    let removed_boss = options.get("shuffle_bosskeys").and_then(|v| v.as_str()) == Some("remove");
    let empty = HashSet::new();
    let ints = saved.get("Int").unwrap_or(&empty);
    let bools = saved.get("Bool").unwrap_or(&empty);
    let mut folders: Vec<&str> = vec![];
    for f in RING_DUNGEONS.iter().map(|(f, _)| *f).chain(TRACKED_BOSS_KEYS.iter().copied()) { if !folders.contains(&f) { folders.push(f); } }
    let mut rows = vec![];
    for folder in folders {
        let base = format!("DungeonInfo.{folder}.");
        let mut row = json!({"folder": folder, "dungeon": zone_label(folder), "small": null, "boss": null});
        if let Some((_, total)) = RING_DUNGEONS.iter().find(|(f, _)| *f == folder) {
            let (found, held) = (murmur3(&format!("{base}SmallKeyTotalNum")), murmur3(&format!("{base}SmallKeyNum")));
            if ints.contains(&(found as u64)) && ints.contains(&(held as u64)) {
                let ring = murmur3(&format!("{APPLIED_PREFIX}{folder}"));
                row["small"] = json!({"total": total, "found": found.to_string(), "held": held.to_string(),
                    "ring": if bools.contains(&(ring as u64)) { Value::from(ring.to_string()) } else { Value::Null }, "all": removed_small});
            }
        }
        if TRACKED_BOSS_KEYS.contains(&folder) {
            let boss = murmur3(&format!("{base}IsGetBossKey"));
            if bools.contains(&(boss as u64)) { row["boss"] = json!({"hash": boss.to_string(), "all": removed_boss && BOSS_KEY_DUNGEONS.contains(&folder)}); }
        }
        if !row["small"].is_null() || !row["boss"].is_null() { rows.push(row); }
    }
    rows
}

pub fn build_tracking(seed_id: &str, checks: &[Value], full: &Value, read_raw: &dyn Fn(&str) -> Result<Vec<u8>>) -> Result<Value> {
    let schema = byml::root_of(&read_raw(GAMEDATA)?)?;
    let mut keys: HashMap<String, HashSet<u64>> = HashMap::new();
    if let Some(Node::Map(m)) = schema.get("Data") {
        for (typ, entries) in m {
            let set = entries.as_arr().map(|a| a.iter().filter(|e| e.get("SaveFileIndex").and_then(|v| v.as_i64()) == Some(0) && e.contains("Hash"))
                .filter_map(|e| e.get("Hash").and_then(|h| h.as_u64())).collect()).unwrap_or_default();
            keys.insert(typ.clone(), set);
        }
    }
    let empty = HashSet::new();
    let b64 = keys.get("Bool64bitKey").unwrap_or(&empty);
    let bools = keys.get("Bool").unwrap_or(&empty);
    let placements: HashMap<String, &Value> = full["placements"].as_array().map(|a| a.iter().map(|p| (s(&p["id"]).to_string(), p)).collect()).unwrap_or_default();
    let empty_obj = json!({});
    let mut rows = Map::new();
    for check in checks {
        let gid = s(&check["id"]).to_string();
        let entry = full["matches"].get(&gid).unwrap_or(&empty_obj);
        let placement = placements.get(&gid).copied().unwrap_or(&empty_obj);
        let ident_v = entry.get("hash").filter(|v| crate::pyv::truthy(v)).cloned()
            .unwrap_or_else(|| Value::from(if gid.contains('#') { gid.rsplit('#').next().unwrap().to_string() } else { gid.clone() }));
        let ident = py_str(&ident_v);
        let digit = !ident.is_empty() && ident.chars().all(|c| c.is_ascii_digit());
        let repeatable = check.get("repeatable").map(crate::pyv::truthy).unwrap_or(false);
        let mut collection = Value::Null;
        if digit && ident.parse::<u64>().map(|n| b64.contains(&n)).unwrap_or(false) && !repeatable {
            collection = json!({"type": "bool64", "hash": ident});
        }
        if digit {
            let opened = murmur3(&format!("IsTreasureBoxOpen.{ident}"));
            if bools.contains(&(opened as u64)) && !repeatable { collection = json!({"type": "bool", "hash": opened.to_string()}); }
        }
        if let Some(flag) = entry.get("tracking_flag").filter(|v| crate::pyv::truthy(v)) {
            collection = json!({"type": "bool", "hash": murmur3(s(flag)).to_string()});
        }
        let item = get_or(placement, "item", get_or(entry, "vanilla", json!("")));
        let actor = get_or(placement, "reward_actor", get_or(placement, "after", get_or(entry, "before", json!(""))));
        let reward = if crate::pyv::truthy(&item) { reward_label(s(&item), s(&actor)) } else { String::new() };
        let has_entry = entry.as_object().map(|o| !o.is_empty()).unwrap_or(false);
        rows.insert(gid.clone(), json!({"collection": collection, "reward": reward, "item": item, "actor": actor,
            "logic": get_or(check, "logic", json!("unknown")), "location": if has_entry { Value::from(format!("Remake|{gid}")) } else { Value::Null }}));
    }
    let mut actors: BTreeMap<String, String> = ACTOR_ITEMS.iter().map(|(a, i)| (a.to_string(), i.to_string())).collect();
    if let Some(items) = full["souls"]["items"].as_array() {
        for it in items { actors.insert(crate::catalog::souls::soul_actor(s(it)), s(it).to_string()); }
    }
    let counted = ["Gold Skulltula Token", "Heart Container", "Piece of Heart"];
    let aliases: &[(&str, &[&str])] = &[("Item_Sword_Kokiri", &["Weapon_Sword_Kokiri"]), ("Item_Sword_Biggoron", &["Weapon_Sword_Biggoron"]),
        ("TBox_Shield_Deku", &["Weapon_Shield_Deku"]), ("TBox_Shield_Hylian", &["Weapon_Shield_Hylian"]), ("Item_Shield_Mirror", &["Weapon_Shield_Mirror"]),
        ("Item_Range_Bow", &["Weapon_Range_Bow"]), ("Item_Range_SlingShot", &["Weapon_Range_SlingShot"]),
        ("Item_HeavyBoot", &["Armor_Adult_HeavyBoot"]), ("Item_HoverBoot", &["Armor_Adult_HoverBoot"]),
        ("Item_GlassTruth", &["Armor_Child_GlassTruth", "Armor_Adult_GlassTruth"])];
    let mut inventory = vec![];
    for (actor, item) in &actors {
        if item.starts_with("Rupee") || item.starts_with("Remake:") || counted.contains(&item.as_str()) || item == "Recovery Heart" { continue; }
        let canonical = pouch_actor(actor, read_raw);
        let level = crate::catalog::tokens::PROGRESSIVE.iter().find(|(f, _)| *f == item).and_then(|(_, a)| a.iter().position(|x| x == actor)).map(|p| p + 1).unwrap_or(1);
        let mut candidates = vec![canonical];
        for a in aliases.iter().find(|(k, _)| *k == actor).map(|(_, v)| *v).unwrap_or(&[]) { if !candidates.iter().any(|c| c == a) { candidates.push(a.to_string()); } }
        for c in candidates {
            let key = murmur3(&format!("IsGet.{c}"));
            if bools.contains(&(key as u64)) { inventory.push(json!({"item": item, "hash": key.to_string(), "count": level})); }
        }
    }
    let mut souls = vec![];
    if let Some(fam) = full["souls"]["families"].as_object() {
        let mut ks: Vec<&String> = fam.keys().collect();
        ks.sort();
        for k in ks { souls.push(json!({"item": crate::catalog::souls::soul_item(k), "zones": fam[k].clone()})); }
    }
    let mut known: Vec<u64> = b64.iter().copied().collect();
    known.sort();
    Ok(json!({"schema_version": 1, "seed_id": seed_id, "checks": rows, "inventory": inventory, "souls": souls,
        "keys": key_tracking(&full["options"], &keys),
        "logic": get_or(full, "tracking_logic", Value::Null),
        "event_markers": get_or(full, "collection_markers", json!({})),
        "repeatables": get_or(full, "repeatables", json!([])),
        "logic_world_sha256": get_or(full, "logic_world_sha256", Value::Null),
        "known_bool64": known.iter().map(|h| h.to_string()).collect::<Vec<_>>()}))
}

// ---------------------------------------------------------------- spoiler.txt (randomizer/spoiler_report.py)
const KIND_LABELS: &[(&str, &str)] = &[("chest", "Chest"), ("skulltula", "Gold Skulltula"), ("freestanding", "Freestanding item"), ("shop", "Shop"),
    ("pots", "Pot"), ("crates", "Crate"), ("beehives", "Beehive"), ("bushes", "Bush"), ("rocks", "Rock"), ("trees", "Tree"),
    ("npc", "NPC"), ("boss", "Dungeon reward"), ("bossheart", "Boss heart container"),
    ("fairy", "Great fairy"), ("quest", "Quest reward"), ("scrub", "Business scrub")];
const EXTRA_ORIGINALS: &[(&str, &str)] = &[("Item_Dungeon_Compass", "Compass"), ("Item_Dungeon_Map", "Dungeon Map"),
    ("Item_Dungeon_BossKey", "Boss Key"), ("Shop_Heart", "Recovery Heart"), ("Shop_DekuStick", "Deku Stick"),
    ("Shop_Bottle_Fish", "Bottled Fish"), ("Shop_Bottle_RedPotion", "Red Potion"),
    ("Shop_Weapon_Shield_Hylian", "Hylian Shield"), ("Shop_Weapon_Shield_Deku", "Deku Shield")];
const SHOP_PREFIXES: &[(&str, &str)] = &[("Shop_BombBundle", "Bombs"), ("Shop_BombchuBundle", "Bombchus"),
    ("Shop_ArrowBundle", "Arrows"), ("Shop_DekuNutBundle", "Deku Nuts"),
    ("Shop_DekuSeedBundle", "Deku Seeds"), ("Shop_DekuStickBundle", "Deku Sticks")];

fn original(before: &str, zone: &str) -> String {
    if before.is_empty() { return String::new(); }
    if let Some(v) = lookup(EXTRA_ORIGINALS, before) { return v.to_string(); }
    for (p, l) in SHOP_PREFIXES { if before.starts_with(p) { return l.to_string(); } }
    for cand in [before.to_string(), before.replacen("Obj_", "TBox_", 1), before.replacen("Obj_", "Item_", 1)] {
        let item = actor_item(&cand, zone);
        if !item.starts_with("Remake: ") { return reward_label(&item, &cand); }
    }
    reward_label(&actor_item(before, zone), before)
}
fn item_label(item: &str, actor: &str) -> String { if item.is_empty() { String::new() } else { reward_label(item, actor) } }

pub fn spoiler_text(spoiler: &Value, checks: &Value, seed: &str) -> String {
    let catalogue: HashMap<String, &Value> = checks["checks"].as_array().map(|a| a.iter().map(|c| (s(&c["id"]).to_string(), c)).collect()).unwrap_or_default();
    let empty = json!({});
    let mut rows: Vec<(String, String, String, String, Value, String, String)> = vec![];
    let mut renamed: HashMap<String, String> = HashMap::new();
    for p in spoiler["placements"].as_array().cloned().unwrap_or_default() {
        let ident = match p.get("id").or_else(|| p.get("hash")) { Some(Value::String(x)) => x.clone(), Some(v) => v.to_string(), None => String::new() };
        let check = catalogue.get(&ident).copied().unwrap_or(&empty);
        let zone = check.get("zone").and_then(|v| v.as_str()).filter(|z| !z.is_empty()).map(String::from).unwrap_or_else(|| ident.split('#').next().unwrap().to_string());
        let region = check.get("region").and_then(|v| v.as_str()).filter(|z| !z.is_empty()).map(String::from)
            .unwrap_or_else(|| { let l = zone_label(&zone); if l.is_empty() { "Autres".into() } else { l } });
        let (item, source) = if p.get("category").and_then(|v| v.as_str()) == Some("kokiri_chests") || p.get("item").is_none() {
            let after = p.get("after").and_then(|v| v.as_str()).unwrap_or("");
            (if after.is_empty() { String::new() } else { reward_label(&actor_item(after, if zone.is_empty() { "KokiriForest" } else { &zone }), after) }, "chest".to_string())
        } else {
            let actor = p.get("reward_actor").filter(|v| crate::pyv::truthy(v)).or_else(|| p.get("actor")).and_then(|v| v.as_str()).unwrap_or("");
            (item_label(s(&p["item"]), actor), p.get("source").and_then(|v| v.as_str()).unwrap_or("").to_string())
        };
        let name = check.get("name").and_then(|v| v.as_str()).filter(|x| !x.is_empty()).or_else(|| p.get("location").and_then(|v| v.as_str()).filter(|x| !x.is_empty())).map(String::from).unwrap_or_else(|| ident.clone());
        if let Some(loc) = p.get("location").and_then(|v| v.as_str()).filter(|x| !x.is_empty()) { renamed.insert(loc.to_string(), name.clone()); }
        let kind = lookup(KIND_LABELS, &source).map(String::from).unwrap_or_else(|| if source.is_empty() { "Chest".into() } else { source.clone() });
        rows.push((region, name, item, original(p.get("before").and_then(|v| v.as_str()).unwrap_or(""), &zone), p.get("sphere").cloned().unwrap_or(Value::Null), kind, zone));
    }
    rows.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let identity = spoiler["seed_id"].as_str().unwrap_or("");
    let mut lines = vec!["OoT Randomizer — spoiler".to_string(), "=".repeat(40), format!("Seed: {}", if seed.is_empty() { "?" } else { seed }),
        format!("Identity: {}", &identity[..identity.len().min(16)]), format!("{} shuffled locations", rows.len()), String::new()];
    let playthrough = spoiler["playthrough"].as_array().cloned().unwrap_or_default();
    if !playthrough.is_empty() {
        lines.push("PROGRESSION PLAYTHROUGH".into());
        lines.push("-".repeat(40));
        for sphere in &playthrough {
            lines.push(format!("Sphere {}", crate::pyjson::dumps(&sphere["sphere"], Default::default())));
            for text in sphere["items"].as_array().cloned().unwrap_or_default() {
                let t = s(&text);
                let (location, item) = match t.rfind(" : ") { Some(i) => (t[..i].to_string(), item_label(&t[i + 3..], "")), None => (String::new(), t.to_string()) };
                let location = renamed.get(&location).cloned().unwrap_or(location);
                lines.push(if location.is_empty() { format!("    {item}") } else { format!("    {location}: {item}") });
            }
        }
        lines.push(String::new());
    }
    lines.push("LOCATIONS BY ZONE".into());
    lines.push("-".repeat(40));
    let mut region: Option<String> = None;
    for (r, name, item, orig, sphere, kind, _) in &rows {
        if region.as_ref() != Some(r) { region = Some(r.clone()); lines.push(String::new()); lines.push(format!("[{r}]")); }
        let sp = if sphere.is_null() { String::new() } else { format!("  (sphere {})", crate::pyjson::dumps(sphere, Default::default())) };
        let og = if orig.is_empty() { String::new() } else { format!("  — originally: {orig}") };
        lines.push(format!("  {name} [{kind}]: {item}{sp}{og}"));
    }
    lines.join("\n") + "\n"
}

// ---------------------------------------------------------------- manifest and publish
pub struct Seed { pub files: BTreeMap<String, Vec<u8>>, pub manifest: Value, pub checks: Value, pub spoiler: Value, pub tracking: Vec<u8>, pub spoiler_text: String }

fn counter(values: impl Iterator<Item = String>) -> Map<String, Value> {
    let mut m: BTreeMap<String, u64> = BTreeMap::new();
    for v in values { *m.entry(v).or_insert(0) += 1; }
    m.into_iter().map(|(k, v)| (k, Value::from(v))).collect()
}

pub fn finish(g: &Gen, settings: &Settings, report: crate::randomizer::generate::Report) -> Result<Seed> {
    report("Compressing and checking generated resources…");
    let (files, allocations) = compress_all(g, settings.skip_locked_cutscenes || settings.auto_skip_cutscenes, report)?;
    let seed_id = settings_identity(settings)?;
    let full = g.plan.clone().ok_or_else(|| anyhow!("Only full seeds are generated by the Rust port."))?;
    let game = g.game;
    // Every resource read through `read` (pipeline::compose starts the log), before the tracking reads.
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
    for p in game.take_log() { sources.insert(p.clone(), sha256(&game.read(&p)?)); }
    let listed: Vec<(&String, &Vec<u8>)> = files.iter().collect();
    let sums = crate::parallel::map(&listed, |(_, v)| anyhow::Ok(sha256(v)), |_| {})?;
    let listed: Map<String, Value> = listed.iter().zip(sums).map(|((p, v), sum)| (p.to_string(), json!({"size": v.len(), "sha256": sum}))).collect();
    let mut manifest = json!({"schema_version": 1, "generator_version": GENERATOR_VERSION, "adapter_version": ADAPTER_VERSION,
        "app_version": crate::paths::VERSION, "seed_id": seed_id, "title_id": TITLE, "build_id": BUILD,
        "settings": Value::Object(settings.to_dict()?),
        "scope": "", "files": listed,
        "source_files": sources, "resource_allocations": allocations, "coverage": {}, "skips": g.skips.clone(),
        "progression_randomized": true, "complete_randomizer": false,
        "validation": "Static checks done; this composed seed is still to be tested in game."});
    if !g.start_values.is_empty() { manifest["start_values"] = Value::Object(g.start_values.iter().map(|(k, v)| (k.clone(), v.clone())).collect()); }
    let placements = full["placements"].as_array().cloned().unwrap_or_default();
    let families: BTreeSet<String> = placements.iter().map(|p| s(&p["source"]).to_string()).collect();
    manifest["scope"] = Value::from(format!("Full glitchless randomizer: sources shuffled together ({}) placed by the remake glitchless solver and checked by a second playthrough; other sources unchanged.",
        families.into_iter().collect::<Vec<_>>().join(", ")));
    let souls = full["souls"]["items"].clone();
    manifest["full_randomizer"] = json!({"logic_world_version": full["logic_world_version"], "logic_world_sha256": full["logic_world_sha256"],
        "coverage": full["coverage"], "attempts": full["attempts"],
        "experimental": crate::logic::rando_options::experimental_choices(settings.full.as_ref().unwrap()),
        "souls": souls, "new_save_required": crate::pyv::truthy(&full["souls"]["items"]),
        "derived_actors": full["derived_actors"], "sources": counter(placements.iter().map(|p| s(&p["source"]).to_string()))});
    if full.get("archipelago").map(crate::pyv::truthy).unwrap_or(false) { manifest["archipelago"] = full["archipelago"].clone(); }
    else if full.get("starting").map(crate::pyv::truthy).unwrap_or(false) { manifest["starting"] = full["starting"].clone(); }
    let checks = json!({"schema_version": 1, "seed_id": seed_id, "checks": full["checks"]});
    let spoiler_placements: Vec<Value> = full["spoiler"].as_array().cloned().unwrap_or_default().into_iter().map(|mut p| {
        let src = s(&p["source"]).to_string();
        p["category"] = Value::from(format!("full_{}", if src == "chest" { "chests".to_string() } else { src }));
        p
    }).collect();
    let spoiler = json!({"schema_version": 1, "seed_id": seed_id, "placements": spoiler_placements, "playthrough": full["playthrough"]});
    let read_raw = |p: &str| -> Result<Vec<u8>> {
        if let Some(b) = g.extra.get(p) { return Ok(b.clone()); }
        if let Some((b, _)) = g.new_files.get(p) { return Ok(b.clone()); }
        game.read_plain(p)
    };
    let mut tracking = build_tracking(&seed_id, checks["checks"].as_array().map(|a| a.as_slice()).unwrap_or(&[]), &full, &read_raw)?;
    tracking["seed_marker"] = Value::from(murmur3(&format!("{}{seed_id}", crate::randomizer::pipeline::SEED_MARKER_PREFIX)).to_string());
    if !tracking["event_markers"].is_object() { tracking["event_markers"] = json!({}); }
    tracking["event_markers"][OPENING] = Value::Array(g.seed_markers.clone());
    if let Some((goal, markers)) = &g.goal {
        tracking["goal_marker"] = Value::from(murmur3(goal).to_string());
        tracking["event_markers"]["Event/EventFlow/Defeat_Ganon.bfevfl.zs"] = Value::Array(markers.clone());
    }
    let tracking_bytes = crate::pyjson::pretty(&tracking).into_bytes();
    manifest["tracking"] = json!({"schema_version": 1, "sha256": sha256(&tracking_bytes), "new_save_required": true, "mode": "save"});
    if manifest["settings"]["full"]["shuffle_master_sword"] == true {
        manifest["pedestal_action"] = Value::from(crate::patching::master_sword_item::PEDESTAL_ACTION);
    }
    let seed = settings.seed.clone();
    let text = spoiler_text(&spoiler, &checks, &seed);
    Ok(Seed { files, manifest, checks, spoiler, tracking: tracking_bytes, spoiler_text: text })
}

/// Python text-mode write on Windows: "\n" becomes "\r\n".
pub fn text_bytes(text: &str) -> Vec<u8> { text.replace('\n', "\r\n").into_bytes() }

/// publish_mod: romfs files, then the documents, written in a staging folder renamed at the end.
pub fn publish(output: &Path, seed: &Seed) -> Result<()> {
    if output.exists() { bail!("The output folder already exists. Choose a new folder."); }
    let parent = output.parent().ok_or_else(|| anyhow!("output parent"))?;
    std::fs::create_dir_all(parent)?;
    let staging_root = parent.join(format!(".oot-stage-{}", uuid::Uuid::new_v4().simple()));
    let staging = staging_root.join("ready");
    let result = (|| -> Result<()> {
        let romfs = staging.join("romfs");
        let folders: BTreeSet<std::path::PathBuf> = seed.files.keys().filter_map(|p| romfs.join(p).parent().map(|p| p.to_path_buf())).collect();
        for folder in folders { std::fs::create_dir_all(folder)?; }
        let files: Vec<(&String, &Vec<u8>)> = seed.files.iter().collect();
        crate::parallel::each(&files, |(path, data)| std::fs::write(romfs.join(path), data))?;
        std::fs::write(staging.join("manifest.json"), text_bytes(&crate::pyjson::pretty(&seed.manifest)))?;
        std::fs::write(staging.join("checks.json"), text_bytes(&crate::pyjson::pretty(&seed.checks)))?;
        std::fs::write(staging.join("spoiler.json"), text_bytes(&crate::pyjson::pretty(&seed.spoiler)))?;
        std::fs::write(staging.join("tracking.json"), &seed.tracking)?;
        std::fs::write(staging.join("spoiler.txt"), text_bytes(&seed.spoiler_text))?;
        std::fs::rename(&staging, output)?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&staging_root);
    result
}
