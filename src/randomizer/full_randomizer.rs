//! Complete glitchless randomizer (randomizer/full_randomizer.py): pool, assumed fill,
//! verification, progressive tokens. Placement only. The RNG is SHA-256 counter based.
use crate::catalog::dungeons::{folder_ap_dungeon, folder_dungeon};
use crate::catalog::keys::{self, BOSS_KEY_DUNGEONS, RING_DUNGEONS};
use crate::catalog::songs::is_song_actor;
use crate::catalog::tokens::{progressive, token_actor};
use crate::catalog::traps::{is_trap_item, planned_traps};
use crate::game::extra_sources::{self as es, Entries};
use crate::game::item_forms::{can_take, form_actor, underwater_actor};
use crate::game::remake_world::{self as rw, Groups};
use crate::logic::rando_options;
use crate::logic::engine::{Engine, Run, Slot, GOAL, SECOND};
use crate::logic::rules::{split_age_member, age_member, vanilla_placements, Logic, State};
use crate::logic::world::World;
use crate::patching::soul_adapter::{chest_requirements, plan_souls, SoulPlan};
use crate::pyv::{gs, list_of, py_eq, truthy};
use anyhow::{anyhow, bail, Result};
use indexmap::{IndexMap, IndexSet};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const FILLER_PRIORITY: &[&str] = &["Rupee (1)", "Rupees (5)", "Deku Nuts (5)", "Deku Stick (1)", "Arrows (5)", "Bombs (5)",
    "Rupees (20)", "Arrows (10)", "Deku Seeds (30)", "Bombchus (5)", "Arrows (30)",
    "Remake: Scrub Seed", "Rupees (50)", "Remake: Magic Jar", "Rupees (200)"];
pub const MAX_ATTEMPTS: usize = 300;
/// Out of a hundred useful items, those free to land in the first places too (solo, but on « Hard »).
/// The user's choice: about three useful items at the start, so that two seeds rarely begin alike.
const FREE_SHARE: usize = 50;
pub const DEEP_GUARD: &str = "Souls|Iron Boots|Progressive Hookshot";
pub const SHOP_FILLER: &str = "Rupees (5)";
pub const POOL_FILLER: &str = "Rupees (5)";
pub const EMPTY_BOTTLES: &[&str] = &["Bottle", "Bottle with Milk"];
pub const HEARTS: &[&str] = &["Heart Container", "Piece of Heart"];
pub const MINIMAL_REMOVED: &[&str] = &["Heart Container", "Piece of Heart", "Double Defense", "Deku Nut Capacity", "Deku Stick Capacity"];
pub const GREEN_RUPEE: &str = "Rupee (1)";
pub const SAFE_JUNK: &[&str] = &["no_reliable_ap_match", "remake_only_area"];
pub const CHILD_TRADE_LOCKED: &[&str] = &["HC Zeldas Letter"];
pub const CASTLE_FOLDER: &str = "HyruleCastle";
pub const CASTLE_GIFTS: &[&str] = &["HC Zeldas Letter", "Song from Impa"];
pub const CASTLE_JUNK: &str = "Rupee (1)";
pub const CASTLE_SONG: &str = "Zeldas Lullaby";
pub const ADULT_START_CHECKS: &[&str] = &["Links Pocket", "ToT Master Sword"];
pub const KEY_FREE_SPOTS: &[&str] = &["Fire Temple Near Boss Chest", "Forest Temple First Room Chest"];
pub const MOVED_ITEMS: &[&str] = &["Zeldas Letter", "Zeldas Lullaby"];
pub const POSE_AFTER_CUTSCENE: &[&str] = &["Queen Gohma"];
pub const STARTING_UNSUPPORTED: &[&str] = &["Map (", "Compass (", "Small Key (", "Boss Key (", "Small Key Ring (", "Remake: "];
pub const FIXED_LEVEL_SOURCES: &[&str] = &["chest", "freestanding"];
pub const REPEATABLE: &[&str] = &["pots", "bushes", "rocks", "crates", "beehives", "trees"];
pub const UNTRACKED_LOCATIONS: &[&str] = &["Gift from Sages"];
pub const ORIGINAL_ONLY_TYPES: &[&str] = &["Freestanding", "Pot", "FlyingPot", "Crate", "SmallCrate", "Beehive", "RupeeTower"];
const JUNK_PREFIXES: &[&str] = &["Rupee", "Rupees", "Recovery Heart", "Deku Nuts", "Deku Stick", "Deku Seeds", "Arrows", "Bombs", "Bombchus", "Fairy", "Magic Jar"];
pub const SOURCE_LABELS: &[(&str, &str)] = &[("chest", "chest"), ("skulltula", "skulltula"), ("shop", "shop"), ("freestanding", "freestanding"),
    ("npc", "NPC"), ("boss", "dungeon reward"), ("bossheart", "boss heart container"), ("fairy", "great fairy"), ("quest", "quest reward"),
    ("scrub", "business scrub"), ("pots", "pot"), ("bushes", "bush"), ("rocks", "rock"), ("crates", "crate"), ("beehives", "beehive"),
    ("song", "song"), ("trees", "tree")];
const SHOP_EQUIVALENTS: &[(&str, &[&str])] = &[
    ("Buy Deku Nut", &["Buy Deku Nut (5)", "Buy Deku Nut (10)"]),
    ("Buy Bombchu", &["Buy Bombchu (5)", "Buy Bombchu (10)", "Buy Bombchu (20)"]),
    ("Buy Bombs", &["Buy Bombs (5)", "Buy Bombs (10)", "Buy Bombs (20)", "Buy Bombs (30)"]),
    ("Buy Arrows", &["Buy Arrows (10)", "Buy Arrows (30)", "Buy Arrows (50)"]),
];

pub type Counter = HashMap<String, i64>;

fn fill_rank(item: &str) -> Option<usize> { FILLER_PRIORITY.iter().position(|f| *f == item) }
fn opt<'a>(o: &'a Map<String, Value>, k: &str) -> &'a Value { o.get(k).unwrap_or(&Value::Null) }
fn opt_str<'a>(o: &'a Map<String, Value>, k: &str) -> &'a str { o.get(k).and_then(Value::as_str).unwrap_or("") }
fn strs(v: &Value) -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() }
fn vname(gid: &str) -> String { format!("Remake|{gid}") }
fn plus(c: &Counter) -> Counter { c.iter().filter(|(_, n)| **n > 0).map(|(k, n)| (k.clone(), *n)).collect() }
fn add(a: &Counter, b: &Counter) -> Counter {
    let mut r = a.clone();
    for (k, n) in b { *r.entry(k.clone()).or_insert(0) += n; }
    plus(&r)
}

// ------------------------------------------------------------------ RNG
pub struct DetRandom { key: Vec<u8>, counter: u64 }

impl DetRandom {
    pub fn new(key: &[u8]) -> DetRandom { DetRandom { key: key.to_vec(), counter: 0 } }
    pub fn derived(text: &str) -> DetRandom { DetRandom::new(&Sha256::digest(text.as_bytes())) }
    pub fn below(&mut self, n: usize) -> usize {
        assert!(n > 0, "Tirage vide.");
        let n = n as u128;
        // r = 2^256 mod n; accept a sample when (2^256 - 1 - sample) >= r.
        let r128 = (u128::MAX % n + 1) % n;
        let r = (r128 * r128) % n;
        loop {
            let mut h = Sha256::new();
            h.update(&self.key);
            h.update(self.counter.to_be_bytes());
            let d = h.finalize();
            self.counter += 1;
            let inv: Vec<u8> = d.iter().map(|b| !b).collect();
            let high_nonzero = inv[..16].iter().any(|b| *b != 0);
            let low = u128::from_be_bytes(inv[16..].try_into().unwrap());
            if r == 0 || high_nonzero || low >= r {
                let mut m: u128 = 0;
                for b in d.iter() { m = ((m << 8) | *b as u128) % n; }
                return m as usize;
            }
        }
    }
    /// An index, each with a chance proportional to its (positive) weight.
    pub fn weighted(&mut self, weights: &[usize]) -> usize {
        let mut pick = self.below(weights.iter().sum());
        for (i, w) in weights.iter().enumerate() { if pick < *w { return i; } pick -= w; }
        unreachable!()
    }
    pub fn choice<'a, T>(&mut self, values: &'a [T]) -> &'a T { let i = self.below(values.len()); &values[i] }
    pub fn shuffle<T: Clone>(&mut self, values: &[T]) -> Vec<T> {
        let mut v = values.to_vec();
        for index in (1..v.len()).rev() {
            let other = self.below(index + 1);
            v.swap(index, other);
        }
        v
    }
}

// ------------------------------------------------------------------ pool helpers
pub fn apply_item_pool(pool: &[String], value: &str, relevant: &HashSet<String>, never_extra: &HashSet<String>) -> Vec<String> {
    let mut pool = pool.to_vec();
    if value == "plentiful" {
        let items: BTreeSet<String> = pool.iter().filter(|i| relevant.contains(*i) && progressive(i).is_none() && !never_extra.contains(*i)).cloned().collect();
        for item in items {
            let best = pool.iter().filter_map(|i| fill_rank(i)).min();
            let Some(best) = best else { break };
            let target = FILLER_PRIORITY[best];
            let pos = pool.iter().position(|i| i == target).unwrap();
            pool.remove(pos);
            pool.push(item);
        }
        return pool;
    }
    let keep_at_most = |pool: &mut Vec<String>, items: &[&str], limit: i64| {
        let mut held = 0;
        for slot in pool.iter_mut() {
            if items.contains(&slot.as_str()) {
                held += 1;
                if held > limit { *slot = POOL_FILLER.to_string(); }
            }
        }
    };
    if value == "scarce" {
        keep_at_most(&mut pool, EMPTY_BOTTLES, 3);
        for heart in HEARTS {
            let n = pool.iter().filter(|i| i == heart).count() as i64;
            keep_at_most(&mut pool, &[heart], n / 2);
        }
    } else if value == "minimal" {
        keep_at_most(&mut pool, EMPTY_BOTTLES, 1);
        keep_at_most(&mut pool, MINIMAL_REMOVED, 0);
    }
    pool
}

pub fn add_fake_traps(pool: &[String], spare: &Counter, level: &str) -> Result<Vec<String>> {
    let mut pool = pool.to_vec();
    let mut spare = spare.clone();
    let rank = |i: &str| -> usize {
        if i == GREEN_RUPEE { return 1; }   // dict comprehension: the later index wins
        fill_rank(i).map(|r| r + 1).unwrap_or(FILLER_PRIORITY.len())
    };
    for trap in planned_traps(&pool, level)? {
        let mut fillers: Vec<String> = plus(&spare).into_keys().collect();
        fillers.sort_by(|a, b| (rank(a), a).cmp(&(rank(b), b)));
        let Some(cheapest) = fillers.first().cloned() else { break };
        *spare.get_mut(&cheapest).unwrap() -= 1;
        let pos = pool.iter().rposition(|i| *i == cheapest).unwrap();
        pool[pos] = trap;
    }
    Ok(pool)
}

pub fn balance_pool(pool: &[String], slots: usize, removable: &dyn Fn(&str) -> bool, keep: &Counter) -> Result<Vec<String>> {
    let mut pool = pool.to_vec();
    let excess = pool.len() as i64 - slots as i64;
    if excess > 0 {
        let mut excess = excess;
        let mut held: Counter = HashMap::new();
        for i in &pool { *held.entry(i.clone()).or_insert(0) += 1; }
        let rank = |item: &str| -> i64 { if item == GREEN_RUPEE { -1 } else { fill_rank(item).map(|r| r as i64).unwrap_or(FILLER_PRIORITY.len() as i64) } };
        // sorted(set): ties keep the set's iteration order; ranks are unique except the
        // last bucket, whose items are all removed before any of a lower bucket is needed.
        let set: BTreeSet<&String> = pool.iter().filter(|i| removable(i)).collect();
        let mut candidates: Vec<&String> = set.into_iter().collect();
        candidates.sort_by_key(|i| rank(i));
        let mut drop: Counter = HashMap::new();
        for item in candidates {
            let take = excess.min(held[item] - keep.get(item).copied().unwrap_or(0));
            if take > 0 { drop.insert(item.clone(), take); excess -= take; }
            if excess == 0 { break; }
        }
        if excess != 0 {
            bail!("{} items for {} checks and only {} filler items to remove: enable more checks or reduce the options.",
                  pool.len(), slots, pool.len() as i64 - slots as i64 - excess);
        }
        let mut kept = vec![];
        for item in pool.iter().rev() {
            match drop.get_mut(item) { Some(n) if *n > 0 => *n -= 1, _ => kept.push(item.clone()) }
        }
        kept.reverse();
        pool = kept;
    } else if excess < 0 {
        for _ in 0..(-excess) { pool.push(GREEN_RUPEE.to_string()); }
    }
    Ok(pool)
}

pub fn enabled_sources(options: &Map<String, Value>) -> IndexMap<String, String> {
    let table: &[(&str, &str, Value)] = &[
        ("skulltula", "tokensanity", json!("off")), ("freestanding", "shuffle_freestanding_items", json!("off")),
        ("shop", "shopsanity", json!("off")), ("pots", "shuffle_pots", json!("off")), ("crates", "shuffle_crates", json!("off")),
        ("beehives", "shuffle_beehives", json!(false)), ("bushes", "shuffle_bushes", json!(false)), ("rocks", "shuffle_rocks", json!(false)),
        ("trees", "shuffle_trees", json!(false)), ("npc", "shuffle_npc_gifts", json!(false)), ("boss", "shuffle_boss_rewards", json!(false)),
        ("bossheart", "shuffle_boss_hearts", json!("follow")), ("fairy", "shuffle_great_fairies", json!(false)),
        ("quest", "shuffle_quest_rewards", json!(false)), ("scrub", "shuffle_scrubs", json!("off")),
        ("master_sword", "shuffle_master_sword", json!(false)), ("gerudo_card", "shuffle_gerudo_card", json!(false)),
        ("song", "shuffle_song_items", json!("song")),
    ];
    let mut result = IndexMap::new();
    for (source, option, off) in table {
        let value = options.get(*option).cloned().unwrap_or_else(|| off.clone());
        if *source == "bossheart" {
            if rando_options::own_or_family(options, option) { result.insert(source.to_string(), "all".into()); }
            continue;
        }
        if !py_eq(&value, off) {
            let scope = match value.as_str() { Some(s @ ("dungeons" | "overworld")) => s.to_string(), _ => "all".to_string() };
            result.insert(source.to_string(), scope);
        }
    }
    // Trade quest checks have their own choice (see `trade_family`).
    let child_trade = options.get("shuffle_child_trade").and_then(Value::as_str) == Some("shuffle");
    if child_trade { result.insert(CHILD_TRADE.into(), "all".into()); }
    if child_trade || result.contains_key("quest") { result.insert(ZELDA_LETTER.into(), "all".into()); }
    // Pieces of heart lying on the ground: only when they do not follow the other lying items.
    match options.get("shuffle_freestanding_hearts").and_then(Value::as_str) { Some(v @ ("shuffled" | "vanilla")) => { result.insert(LYING_HEART.into(), if v == "shuffled" { "all" } else { "none" }.into()); } _ => {} }
    result
}
/// Source name of the lying pieces of heart in `enabled_sources`.
const LYING_HEART: &str = "freestanding_heart";
/// Source names of the child trade quest's checks in `enabled_sources`.
const CHILD_TRADE: &str = "child_trade";
const ZELDA_LETTER: &str = "zelda_letter";

/// Trade quest checks follow the child trade option, not the family of their source.
fn trade_family(entry: &Value) -> Option<&'static str> {
    if !matches!(entry.get("source").and_then(Value::as_str), Some("npc" | "quest")) { return None; }
    match list_of(entry, "ap") {
        [one] => match one.as_str() { Some("HC Malon Egg") => Some(CHILD_TRADE), Some("HC Zeldas Letter") => Some(ZELDA_LETTER), _ => None },
        _ => None,
    }
}

pub fn source_in_scope(entry: &Value, sources: &IndexMap<String, String>) -> bool {
    let mut source = entry.get("source").and_then(Value::as_str).unwrap_or("chest");
    if source == "freestanding" && gs(entry, "vanilla") == "Piece of Heart" && sources.contains_key(LYING_HEART) { source = LYING_HEART; }
    if let Some(family) = trade_family(entry) { source = family; }
    match sources.get(source).map(|s| s.as_str()) {
        None | Some("none") => false,
        Some("dungeons") => folder_dungeon(gs(entry, "folder")).is_some(),
        Some("overworld") => folder_dungeon(gs(entry, "folder")).is_none(),
        _ => true,
    }
}

pub fn letter_removed(options: &Map<String, Value>) -> bool { opt(options, "open_kakariko").as_str() == Some("open") }
pub fn ruto_letter_removed(options: &Map<String, Value>) -> bool { opt(options, "zora_fountain").as_str() == Some("open") }

pub fn adult_start_check(entry: &Value, options: &Map<String, Value>) -> bool {
    let ap = list_of(entry, "ap");
    opt(options, "starting_age").as_str() == Some("adult") && ap.len() == 1 && ADULT_START_CHECKS.contains(&ap[0].as_str().unwrap_or(""))
        && matches!(entry.get("source").and_then(Value::as_str), Some("boss") | Some("master_sword"))
}

pub fn skipped_castle_check(entry: &Value) -> bool {
    let ap = list_of(entry, "ap");
    gs(entry, "folder") == CASTLE_FOLDER || (matches!(entry.get("source").and_then(Value::as_str), Some("quest") | Some("song"))
        && ap.len() == 1 && CASTLE_GIFTS.contains(&ap[0].as_str().unwrap_or("")))
}

pub fn kept_for_child_trade(entry: &Value, options: &Map<String, Value>) -> bool {
    options.get("shuffle_child_trade").and_then(Value::as_str).unwrap_or("vanilla") == "vanilla" && !letter_removed(options)
        && gs(entry, "source") == "quest" && gs(entry, "kind") == "exact"
        && CHILD_TRADE_LOCKED.contains(&list_of(entry, "ap")[0].as_str().unwrap_or(""))
}

/// Hyrule Field, southeast pond grotto: in the game the golden crate goes away for good when child Link kills
/// the skulltula on the wall, and only then does the gold one come. If either is shuffled, both are always
/// there (`qol_patches::POND_MODULE`).
pub const POND_CRATE: &str = "HyruleField#crates#14654205574115276454";
pub const POND_SKULLTULA: &str = "HyruleField#gs#9047381233010434881";

pub fn key_ring_folders(options: &Map<String, Value>, seed_key: &str) -> Vec<String> {
    let mut folders: Vec<String> = RING_DUNGEONS.iter().map(|(f, _)| f.to_string()).collect();
    folders.sort();
    match opt_str(options, "key_rings") {
        "all" => folders,
        "choose" => {
            let list = opt(options, "key_rings_list");
            folders.into_iter().filter(|f| {
                let d = folder_dungeon(f).unwrap_or("");
                match list { Value::Array(a) => a.iter().any(|x| x.as_str() == Some(d)), Value::Object(m) => m.contains_key(d), Value::String(s) => s.contains(d), _ => false }
            }).collect()
        }
        "random" => {
            let mut rng = DetRandom::derived(&format!("{seed_key}\0key-rings-v1"));
            let chosen: Vec<String> = folders.iter().filter(|_| rng.below(2) != 0).cloned().collect();
            if chosen.is_empty() { vec![rng.choice(&folders).clone()] } else { chosen }
        }
        _ => vec![],
    }
}

pub fn start_logic_items(options: &Map<String, Value>) -> IndexMap<String, i64> {
    let mut items = IndexMap::new();
    if opt(options, "shuffle_smallkeys").as_str() == Some("remove") {
        for (folder, count) in RING_DUNGEONS { items.insert(keys::small_key_item(folder), *count); }
    }
    if opt(options, "shuffle_bosskeys").as_str() == Some("remove") {
        for folder in BOSS_KEY_DUNGEONS { items.insert(format!("Boss Key ({})", folder_dungeon(folder).unwrap()), 1); }
    }
    items
}

pub fn covered_by_start_values(item: &str, options: &Map<String, Value>) -> bool {
    if item.starts_with("Map (") || item.starts_with("Compass (") { return opt_str(options, "shuffle_mapcompass") == "startwith"; }
    if item.starts_with("Small Key (") { return opt_str(options, "shuffle_smallkeys") == "remove"; }
    if item.starts_with("Boss Key (") && !item.contains("Ganons Castle") { return opt_str(options, "shuffle_bosskeys") == "remove"; }
    false
}

pub fn starting_unsupported(item: &str) -> bool { STARTING_UNSUPPORTED.iter().any(|p| item.starts_with(p)) }

pub fn starting_actors(starting: &[String]) -> Result<Vec<String>> {
    let bad: BTreeSet<&String> = starting.iter().filter(|i| starting_unsupported(i)).collect();
    if !bad.is_empty() {
        bail!("Starting items that cannot be given at the start of the game: {}", bad.into_iter().cloned().collect::<Vec<_>>().join(", "));
    }
    let mut actors = vec![];
    let mut taken: Counter = HashMap::new();
    for item in starting {
        if let Some(tiers) = progressive(item) {
            let t = taken.entry(item.clone()).or_insert(0);
            if *t as usize >= tiers.len() { bail!("Too many {item} (starting items included)."); }
            actors.push(tiers[*t as usize].to_string());
            *t += 1;
        } else {
            actors.push(rw::item_actor(item, None)?);
        }
    }
    Ok(actors)
}

pub fn shop_purchase(item: &str) -> String {
    SHOP_EQUIVALENTS.iter().find(|(_, items)| items.contains(&item)).map(|(g, _)| g.to_string()).unwrap_or_else(|| item.to_string())
}

pub fn shop_count(value: &Value, rng: &mut DetRandom) -> i64 {
    match value.as_str() {
        Some("random") => rng.below(4) as i64 + 1,
        Some("all") => 8,
        Some(s) => s.trim().parse().unwrap_or(0),
        None => value.as_i64().unwrap_or(0),
    }
}

/// Where a native fixed-level source comes from (its entry is read at the end).
#[derive(Clone, Copy, PartialEq)]
pub enum NativeFrom { Matches, Extra }

/// Places the Toolbox keeps from vanishing for good, not seen in the game yet: filler only until then.
pub static CAREFUL: once_cell::sync::Lazy<Map<String, Value>> = once_cell::sync::Lazy::new(|| {
    let doc: Value = serde_json::from_str(include_str!("../../data/tables/careful_checks.json")).expect("careful checks");
    doc["checks"].as_object().cloned().unwrap_or_default()
});

// ------------------------------------------------------------------ prepare
pub struct FillContext<'a> {
    pub data: &'static World,
    pub options: Map<String, Value>,
    pub settings: Map<String, Value>,
    pub logic: Logic,
    pub matches: IndexMap<String, Value>,
    pub shuffled: IndexSet<String>,
    pub pool: Vec<String>,
    pub relevant: HashSet<String>,
    pub progression: Vec<String>,
    pub logic_locations: Vec<String>,
    pub restricted_dungeon: HashMap<String, (String, String)>,
    pub base: HashMap<String, Option<String>>,
    pub souls: SoulPlan,
    pub unmatched_ap: Vec<String>,
    pub natives: BTreeMap<String, NativeFrom>,
    pub extra: Option<&'a Entries>,
    pub starting: Counter,
    pub start_items: Vec<String>,
    pub start_actors: Vec<String>,
    pub castle_junk: Vec<String>,
    castle_junk_set: HashSet<String>,
    canonical_cache: std::cell::RefCell<HashMap<(String, String), String>>,
    search: std::cell::OnceCell<Option<Search>>,
}

/// What the many searches of a placement share: the generator's rules and the tracker's, which hold the newest
/// findings in the game, searched together (a place is open once both open it), and what the world holds before
/// the shuffled items.
struct Search { engine: Engine, base: Vec<Slot>, places: HashMap<String, u32>, ordered: Vec<u32>, before_adult: Vec<Slot> }

fn is_key(item: &str) -> bool { item.starts_with("Small Key (") || item.starts_with("Boss Key (") }
fn is_mapcompass(item: &str) -> bool { item.starts_with("Map (") || item.starts_with("Compass (") }

fn upd(entry: &mut Value, pairs: Vec<(&str, Value)>) { for (k, v) in pairs { entry[k] = v; } }
fn setdefault(entry: &mut Value, k: &str, v: Value) { if entry.get(k).is_none() { entry[k] = v; } }

#[allow(clippy::too_many_arguments)]
pub fn prepare<'a>(data: &'static World, options: &Map<String, Value>, groups: &Groups, enemies: &[Value], seed_key: &str,
                   open_forest: bool, forced: Option<&HashMap<String, String>>, extra: Option<&'a Entries>) -> Result<FillContext<'a>> {
    prepare_with(data, options, groups, enemies, seed_key, open_forest, forced, extra, false)
}

/// The dream lends Link another inventory and takes it back when he wakes up: what its ten chests give is lost
/// (seen in the game, 26 Dec 2026). They keep their own content, except in an Archipelago game made before (`dream`).
pub const DREAM_FOLDER: &str = "DreamWorld";

#[allow(clippy::too_many_arguments)]
fn prepare_with<'a>(data: &'static World, options: &Map<String, Value>, groups: &Groups, enemies: &[Value], seed_key: &str,
                    open_forest: bool, forced: Option<&HashMap<String, String>>, extra: Option<&'a Entries>, dream: bool) -> Result<FillContext<'a>> {
    let options = rando_options::validate(options, true)?;
    let settings = rando_options::ap_settings(&options, open_forest);
    let probe = Logic::new(data, Some(&settings), HashMap::new(), HashMap::new())?;
    let (mut matches, unmatched_ap) = rw::match_locations(groups, data, &probe, opt_str(&options, "chest_matching"))?;
    for entry in matches.values_mut() {
        setdefault(entry, "source", json!("chest"));
        setdefault(entry, "form", json!("chest"));
        setdefault(entry, "guards", json!([]));
    }
    let sources = enabled_sources(&options);
    if let Some(extra) = extra {
        let mut chosen: Entries = extra.iter().filter(|(_, e)| source_in_scope(e, &sources) || adult_start_check(e, &options))
            .map(|(g, e)| (g.clone(), e.clone())).collect();
        let used: Vec<String> = matches.values().filter(|e| matches!(gs(e, "kind"), "exact" | "group"))
            .flat_map(|e| strs(&e["ap"])).collect::<IndexSet<_>>().into_iter().collect();
        es::match_sources(&mut chosen, data, &probe, &used);
        for entry in chosen.values_mut() {
            if gs(entry, "kind") == "area" && !crate::pyv::opt_truthy(entry.get("spot")) {
                let ap = es::area_locations(data, &probe, gs(entry, "folder"));
                entry["ap"] = json!(ap);
                if ap.is_empty() { upd(entry, vec![("kind", json!("junk")), ("reason", json!("no_reliable_ap_match"))]); }
            }
            let deep = list_of(entry, "variants").iter().any(|v| crate::pyv::opt_truthy(v.get("deep")));
            if deep && !list_of(entry, "guards").iter().any(|g| g.as_str() == Some(DEEP_GUARD)) {
                entry["guards"].as_array_mut().unwrap().push(json!(DEEP_GUARD));
            }
        }
        for (g, e) in chosen { matches.insert(g, e); }
    }
    let souls = plan_souls(opt_str(&options, "shuffle_enemy_spawns"), enemies, &data.regions)?;
    let mut location_requirements: IndexMap<String, BTreeSet<String>> = souls.location_requirements.clone();
    for entry in matches.values_mut() {
        if gs(entry, "source") == "scrub" && gs(entry, "kind") != "junk" {
            let price = es::scrub_price(&match opt(&options, "shuffle_scrubs") { Value::String(s) => s.clone(), v => v.to_string() }, seed_key, entry);
            entry["price_after"] = json!(price);
            if price > es::CHILD_WALLET {
                for location in strs(&entry["ap"]) { location_requirements.entry(location).or_default().insert("Progressive Wallet".into()); }
            }
        }
    }
    if truthy(opt(&options, "shuffle_chests")) {
        let mut names: Vec<String> = probe.location_names().into_iter().collect();
        names.sort();
        for family in rw::BASE_REQUIRED {
            for location in &names {
                if data.vanilla_item(location).as_deref() == Some(*family) && data.location_type(location).as_deref() != Some("Chest") {
                    location_requirements.entry(location.clone()).or_default().insert(family.to_string());
                }
            }
        }
    }
    let ring_folders = key_ring_folders(&options, seed_key);
    // A ring kept at home needs the places before the first door: there, both logics' own locks say
    // which ones they are (the tracker's were checked against the game's chain locks).
    let rings_at_home = opt(&options, "shuffle_smallkeys").as_str() == Some("dungeon");
    for folder in ring_folders.iter().filter(|_| !rings_at_home) {
        for region in &data.regions {
            let dungeon_match = match (region.get("dungeon"), folder_ap_dungeon(folder)) {
                (Some(Value::String(d)), Some(f)) => d == f,
                (None | Some(Value::Null), None) => true,
                _ => false,
            };
            let boss_room = gs(region, "region_name").ends_with("Boss Room") && es::BOSS_HEARTS.iter().find(|(f, _)| f == folder)
                .map(|(_, l)| region.get("locations").and_then(Value::as_object).map(|m| m.contains_key(*l)).unwrap_or(false)).unwrap_or(false);
            if dungeon_match || boss_room {
                if let Some(locs) = region.get("locations").and_then(Value::as_object) {
                    for location in locs.keys() {
                        if !KEY_FREE_SPOTS.contains(&location.as_str()) {
                            location_requirements.entry(location.clone()).or_default().insert(keys::small_key_item(folder));
                        }
                    }
                }
            }
        }
    }
    let exit_reqs: HashMap<(String, String), BTreeSet<String>> = souls.exit_requirements.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let loc_reqs: HashMap<String, BTreeSet<String>> = location_requirements.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut logic = Logic::new(data, Some(&settings), exit_reqs, loc_reqs)?;
    let mut relevant: HashSet<String> = logic.referenced.iter().cloned().collect();
    relevant.extend(souls.items.iter().cloned());

    // --- which dungeons can shuffle their keys inside themselves
    let mut key_dungeons: HashSet<String> = HashSet::new();
    let logic_names = logic.location_names();
    for (kind_prefix, option) in [("Small Key (", "shuffle_smallkeys"), ("Boss Key (", "shuffle_bosskeys")] {
        if opt(&options, option).as_str() != Some("dungeon") { continue; }
        let mut by_dungeon: IndexMap<String, Vec<&Value>> = IndexMap::new();
        for entry in matches.values() {
            if gs(entry, "vanilla").starts_with(kind_prefix) { by_dungeon.entry(gs(entry, "vanilla").to_string()).or_default().push(entry); }
        }
        for (item, entries) in by_dungeon {
            let mapped: HashSet<String> = entries.iter().flat_map(|e| strs(&e["ap"])).collect();
            let ok_sources = logic_names.iter().filter(|l| data.vanilla_item(l).as_deref() == Some(item.as_str())).all(|l| mapped.contains(l));
            // The keys of these dungeons only move as a ring (see `in_scope`): the others stay in their chests.
            if RING_DUNGEONS.iter().any(|(f, _)| keys::small_key_item(f) == item) { continue; }
            if entries.iter().all(|e| gs(e, "kind") != "junk") && ok_sources { key_dungeons.insert(item); }
        }
    }
    // --- key rings and dungeon-specific boss keys
    let ring_keys: IndexMap<String, String> = ring_folders.iter().map(|f| (keys::small_key_item(f), keys::ring_item(f))).collect();
    let specific_boss = matches!(opt_str(&options, "shuffle_bosskeys"), "any_dungeon" | "keysanity");
    let boss_keys: HashSet<String> = if specific_boss { BOSS_KEY_DUNGEONS.iter().map(|f| format!("Boss Key ({})", folder_dungeon(f).unwrap())).collect() } else { HashSet::new() };
    for f in &ring_folders { logic.bundles.insert(keys::ring_item(f), (keys::small_key_item(f), keys::ring_count(f).unwrap())); }
    relevant.extend(ring_keys.values().cloned());
    let ring_dungeon_keys: HashSet<String> = RING_DUNGEONS.iter().map(|(f, _)| keys::small_key_item(f)).collect();
    let removed_keys = start_logic_items(&options);

    let in_scope = |entry: &Value| -> bool {
        let item = gs(entry, "vanilla");
        if gs(entry, "source") != "chest" {
            if kept_for_child_trade(entry, &options) { return false; }
            return gs(entry, "kind") != "junk" || entry["reason"].as_str().map(|r| SAFE_JUNK.contains(&r)).unwrap_or(false);
        }
        if !truthy(opt(&options, "shuffle_chests")) || (!dream && gs(entry, "folder") == DREAM_FOLDER) { return false; }
        if ring_keys.contains_key(item) { return true; }
        if ring_dungeon_keys.contains(item) { return removed_keys.contains_key(item); }
        if item.starts_with("Small Key (") { return key_dungeons.contains(item) || removed_keys.contains_key(item); }
        if boss_keys.contains(item) { return true; }
        if item.starts_with("Boss Key (") { return (key_dungeons.contains(item) || removed_keys.contains_key(item)) && !item.contains("Ganons Castle"); }
        if is_mapcompass(item) {
            return matches!(opt_str(&options, "shuffle_mapcompass"), "dungeon" | "remove" | "startwith" | "any_dungeon" | "overworld" | "keysanity");
        }
        if item == "Kokiri Sword" { return truthy(opt(&options, "shuffle_kokiri_sword")); }
        if item.starts_with("Remake: ") { return truthy(opt(&options, "shuffle_remake_items")); }
        true
    };
    let mut shuffled: IndexSet<String> = matches.iter().filter(|(_, e)| in_scope(e)).map(|(g, _)| g.clone()).collect();
    // --- shopsanity
    let mut shop_rng = DetRandom::derived(&format!("{seed_key}\0shops-v2"));
    let mut shop_slots: Vec<String> = shuffled.iter().filter(|g| gs(&matches[*g], "source") == "shop").cloned().collect();
    shop_slots.sort();
    let mut selected: HashSet<String> = HashSet::new();
    if !shop_slots.is_empty() {
        if let Some(forced) = forced {
            selected = shop_slots.iter().filter(|g| forced.contains_key(*g)).cloned().collect();
        } else {
            let keep_purchases = !py_eq(opt(&options, "shopsanity"), &json!("all"));
            let referenced: HashSet<String> = probe.referenced.iter().map(|i| shop_purchase(i)).collect();
            let mut copies: Counter = HashMap::new();
            for g in &shop_slots { *copies.entry(shop_purchase(gs(&matches[g], "vanilla"))).or_insert(0) += 1; }
            let slot_entries: Entries = shop_slots.iter().map(|g| (g.clone(), matches[g].clone())).collect();
            let shop_of = es::shop_groups(&slot_entries);
            let mut by_shop: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for g in &shop_slots { by_shop.entry(shop_of[g].clone()).or_default().push(g.clone()); }
            for (_shop, slots) in by_shop {
                let mut wanted = shop_count(opt(&options, "shopsanity"), &mut shop_rng);
                for g in shop_rng.shuffle(&slots) {
                    if wanted <= 0 { break; }
                    let purchase = shop_purchase(gs(&matches[&g], "vanilla"));
                    if keep_purchases && referenced.contains(&purchase) && copies.get(&purchase).copied().unwrap_or(0) <= 1 { continue; }
                    *copies.entry(purchase).or_insert(0) -= 1;
                    selected.insert(g);
                    wanted -= 1;
                }
            }
        }
    }
    for g in &shop_slots { if !selected.contains(g) { shuffled.shift_remove(g); } }
    let natives = native_sources(&matches, &shuffled, extra)?;

    // --- logic placements
    let mut base = vanilla_placements(data, &logic, None);
    let moved_boss: HashSet<String> = shuffled.iter().map(|g| gs(&matches[g], "vanilla").to_string()).filter(|v| boss_keys.contains(v)).collect();
    for entry in matches.values() {
        let vanilla = gs(entry, "vanilla");
        let mut vanilla_key = is_key(vanilla) && !key_dungeons.contains(vanilla);
        if ring_keys.contains_key(vanilla) || moved_boss.contains(vanilla) { vanilla_key = false; }
        let kind = gs(entry, "kind");
        if kind == "junk" || (vanilla_key && kind == "group") { continue; }
        if kind == "exact" || kind == "group" { for l in strs(&entry["ap"]) { base.insert(l, None); } }
        let mut members = rw::rule_members(entry);
        members.extend(strs(&entry["guards"]));
        let id = gs(entry, "id").to_string();
        logic.virtual_.insert(vname(&id), members);
        if !shuffled.contains(&id) { base.insert(vname(&id), Some(vanilla.to_string())); }
    }
    for location in &unmatched_ap {
        if let Some(Some(item)) = base.get(location) {
            if !item.is_empty() && relevant.contains(item) && !is_key(item) { base.insert(location.clone(), None); }
        }
    }
    let ring_values: HashSet<&String> = ring_keys.values().collect();
    let _ = ring_values;
    for v in base.values_mut() {
        if let Some(item) = v { if ring_keys.contains_key(item.as_str()) || moved_boss.contains(item.as_str()) { *v = None; } }
    }
    for (gid, entry) in matches.iter() {
        let name = vname(gid);
        if logic.virtual_.contains_key(&name) {
            let extra_souls = chest_requirements(&souls, entry, list_of(entry, "ap"));
            if !extra_souls.is_empty() {
                let joined = extra_souls.into_iter().collect::<Vec<_>>().join("|");
                logic.virtual_.get_mut(&name).unwrap().push(format!("Souls|{joined}"));
            }
        }
    }
    // Area fallbacks only keep members the logic can reach with every item.
    let everything: HashMap<String, i64> = relevant.iter().map(|i| (i.clone(), 9)).collect();
    let all_none: HashMap<String, Option<String>> = logic.location_names().into_iter().map(|l| (l, None)).collect();
    let (everything_state, reachable_all, _) = logic.sweep(&all_none, Some(logic.new_state(everything)), false);
    let gids: Vec<String> = matches.keys().cloned().collect();
    for gid in &gids {
        let name = vname(gid);
        let entry = matches.get_mut(gid).unwrap();
        let kind = gs(entry, "kind").to_string();
        if kind == "area" {
            let members: Vec<String> = strs(&entry["ap"]).into_iter().filter(|l| reachable_all.contains(l)).collect();
            if !members.is_empty() {
                entry["ap"] = json!(members);
                let mut v = members.clone();
                v.extend(logic.virtual_.get(&name).cloned().unwrap_or_default().into_iter().filter(|m| m.starts_with("Souls|")));
                logic.virtual_.insert(name.clone(), v);
            } else {
                upd(entry, vec![("kind", json!("junk")), ("ap", json!([])), ("reason", json!("no_reliable_ap_match"))]);
                logic.virtual_.shift_remove(&name);
                base.remove(&name);
            }
        } else if (kind == "exact" || kind == "group") && gs(entry, "source") != "chest" {
            let mut members = strs(&entry["ap"]);
            members.extend(strs(&entry["guards"]));
            if !members.iter().all(|l| reachable_all.contains(l)) {
                for l in strs(&entry["ap"]) { base.insert(l, None); }
                upd(entry, vec![("kind", json!("junk")), ("reason", json!("no_reliable_ap_match"))]);
                logic.virtual_.shift_remove(&name);
                if !shuffled.contains(gid) { base.remove(&name); }
            }
        }
    }
    for gid in &gids {
        let name = vname(gid);
        let entry = matches.get_mut(gid).unwrap();
        let Some(age) = rw::source_age(list_of(entry, "variants")) else { continue };
        let Some(current) = logic.virtual_.get(&name).cloned() else { continue };
        let members: Vec<String> = current.iter().map(|m| {
            if !m.starts_with("Souls|") && logic.accessible(&everything_state, &age_member(age, m)) { age_member(age, m) } else { m.clone() }
        }).collect();
        if members != current { logic.virtual_.insert(name, members); continue; }
        if gs(entry, "kind") == "area" { entry["ap"] = json!([]); } else { for l in strs(&entry["ap"]) { base.insert(l, None); } }
        upd(entry, vec![("kind", json!("junk")), ("reason", json!("no_reliable_ap_match"))]);
        logic.virtual_.shift_remove(&name);
        base.remove(&name);
    }
    // --- item pool
    let mut pool: Vec<String> = vec![];
    for g in &shuffled {
        let entry = &matches[g];
        let vanilla = gs(entry, "vanilla");
        let mut item = vanilla.to_string();
        if is_mapcompass(&item) && matches!(opt_str(&options, "shuffle_mapcompass"), "remove" | "startwith") { item = "Rupees (5)".into(); }
        if removed_keys.contains_key(&item) { item = "Rupees (5)".into(); }
        if gs(entry, "source") == "shop" {
            item = SHOP_FILLER.into();
            if py_eq(opt(&options, "shopsanity"), &json!("all")) {
                item = match vanilla { "Buy Goron Tunic" => "Goron Tunic", "Buy Zora Tunic" => "Zora Tunic", _ => SHOP_FILLER }.into();
            }
        }
        if ring_keys.contains_key(&item) { item = "Rupees (5)".into(); }
        if item == "Zeldas Letter" && letter_removed(&options) { item = POOL_FILLER.into(); }
        if item == "Rutos Letter" && ruto_letter_removed(&options) { item = "Bottle".into(); }
        if item == "Master Sword" && adult_start_check(entry, &options) && !truthy(opt(&options, "shuffle_master_sword")) { item = POOL_FILLER.into(); }
        pool.push(item);
    }
    let removable = |item: &str| -> bool { !relevant.contains(item) && !is_mapcompass(item) && !is_key(item) };
    let mut rings_sorted: Vec<String> = ring_keys.values().cloned().collect();
    rings_sorted.sort();
    pool.extend(rings_sorted);
    pool.extend(souls.items.iter().cloned());
    pool = balance_pool(&pool, shuffled.len(), &removable, &HashMap::new())?;
    let never_extra: HashSet<String> = ring_keys.values().cloned().chain(souls.items.iter().cloned()).collect();
    pool = apply_item_pool(&pool, opt_str(&options, "item_pool_value"), &relevant, &never_extra);
    let mut start_items: Vec<String> = vec![];
    if let Some(sip) = options.get("start_inventory_from_pool").and_then(Value::as_object) {
        let mut entries: Vec<(&String, &Value)> = sip.iter().collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        for (item, count) in entries {
            for _ in 0..count.as_i64().unwrap_or(0) {
                start_items.push(item.clone());
                if let Some(pos) = pool.iter().position(|i| i == item) { pool[pos] = POOL_FILLER.into(); }
            }
        }
    }
    let mut castle_junk: Vec<String> = vec![];
    if truthy(opt(&options, "skip_child_zelda")) {
        for location in CASTLE_GIFTS { base.insert(location.to_string(), None); }
        for (gid, entry) in matches.iter() {
            if list_of(entry, "ap").iter().any(|l| CASTLE_GIFTS.contains(&l.as_str().unwrap_or(""))) { base.insert(vname(gid), None); }
        }
        for item in MOVED_ITEMS {
            if *item == "Zeldas Letter" && letter_removed(&options) { continue; }
            if !pool.iter().any(|i| i == item) && !start_items.iter().any(|i| i == item) { pool.push(item.to_string()); }
        }
        castle_junk = shuffled.iter().filter(|g| skipped_castle_check(&matches[*g])).cloned().collect();
        castle_junk.sort();
        for _ in 0..castle_junk.len() { pool.push(CASTLE_JUNK.into()); }
    }
    let mut adult_junk: Vec<String> = shuffled.iter().filter(|g| adult_start_check(&matches[*g], &options)).cloned().collect();
    adult_junk.sort();
    for _ in 0..adult_junk.len() { pool.push(CASTLE_JUNK.into()); }
    castle_junk.extend(adult_junk);
    let keep: Counter = [(CASTLE_JUNK.to_string(), castle_junk.len() as i64)].into_iter().collect();
    pool = balance_pool(&pool, shuffled.len(), &removable, &keep)?;
    let traps = options.get("fake_item_traps").and_then(Value::as_str).unwrap_or("none");
    if traps != "none" {
        let mut spare: Counter = HashMap::new();
        for i in &pool {
            if (i == GREEN_RUPEE || fill_rank(i).is_some()) && removable(i) { *spare.entry(i.clone()).or_insert(0) += 1; }
        }
        *spare.entry(CASTLE_JUNK.into()).or_insert(0) -= castle_junk.len() as i64;
        let spare = plus(&spare);
        pool = add_fake_traps(&pool, &spare, traps)?;
    }
    let mut logic_locations: Vec<String> = shuffled.iter().filter(|g| logic.virtual_.contains_key(&vname(g))).cloned().collect();
    logic_locations.sort();
    let mut restricted_dungeon: HashMap<String, (String, String)> = HashMap::new();
    let pool_set: HashSet<&String> = pool.iter().collect();
    for item in pool_set {
        let rule = if ring_keys.values().any(|v| v == item) { opt_str(&options, "shuffle_smallkeys").to_string() }
            else if moved_boss.contains(item) { opt_str(&options, "shuffle_bosskeys").to_string() }
            else if is_key(item) || (is_mapcompass(item) && opt_str(&options, "shuffle_mapcompass") == "dungeon") { "dungeon".to_string() }
            else if is_mapcompass(item) && matches!(opt_str(&options, "shuffle_mapcompass"), "any_dungeon" | "overworld") { opt_str(&options, "shuffle_mapcompass").to_string() }
            else { continue };
        if rule != "keysanity" {
            let open = item.find('(').unwrap();
            restricted_dungeon.insert(item.clone(), (rule, item[open + 1..item.len() - 1].to_string()));
        }
    }
    let progression: Vec<String> = pool.iter().filter(|i| relevant.contains(*i)).cloned().collect();
    let start_actors = starting_actors(&start_items)?;
    let mut starting: Counter = HashMap::new();
    for (k, n) in &removed_keys { *starting.entry(k.clone()).or_insert(0) += n; }
    for i in &start_items { *starting.entry(i.clone()).or_insert(0) += 1; }
    let starting = plus(&starting);
    let mut starting = starting;
    let fk = "Small Key (Fire Temple)";
    if !key_dungeons.contains(fk) && !ring_keys.contains_key(fk) && !removed_keys.contains_key(fk) { *starting.entry(fk.into()).or_insert(0) += 1; }
    let castle_junk_set = castle_junk.iter().cloned().collect();
    let mut c = FillContext {
        data, options, settings, logic, matches, shuffled, pool, relevant, progression, logic_locations, restricted_dungeon, base,
        souls, unmatched_ap, natives, extra, starting, start_items, start_actors, castle_junk, castle_junk_set,
        canonical_cache: Default::default(), search: Default::default(),
    };
    open_unmatched(&mut c);
    if c.progression.len() > c.logic_locations.len() {
        bail!("{} progression items for {} chests in logic: enable zone matching or reduce the options.", c.progression.len(), c.logic_locations.len());
    }
    Ok(c)
}

/// The shuffled places the first logic has no match for (`kind` « junk »), when the tracker has a rule
/// of their own: they join the logic, so an important item can go there. The tracker's rule decides
/// (a place opens when both agree); the first logic asks for the part of its world the place is in.
/// Python twin: `archipelago/newest.py`, `open_unmatched`.
fn open_unmatched(c: &mut FillContext) {
    let mut unmatched: Vec<String> = c.shuffled.iter().filter(|g| !c.logic.virtual_.contains_key(&vname(g)) && !c.castle_junk_set.contains(*g)).cloned().collect();
    if unmatched.is_empty() { return; }
    unmatched.sort();
    let Ok(mut newest) = crate::randomizer::second_check::rules(c) else { return };
    let Some((second, _, nodes)) = newest.play_ground(&c.logic, &c.base, &mut unmatched.iter()) else { return };
    // Everything in hand, and enough tokens for every Skulltula reward.
    let everything: HashMap<String, i64> = c.relevant.iter().map(|i| (i.clone(), if i == "Gold Skulltula Token" { 100 } else { 9 })).collect();
    let nowhere: HashMap<String, Option<String>> = c.logic.location_names().into_iter().map(|l| (l, None)).collect();
    let (state, _, _) = c.logic.sweep(&nowhere, Some(c.logic.new_state(everything)), false);
    let mut opened = vec![];
    for (gid, node) in nodes {
        let Some(asked) = second.virtual_.get(&node).filter(|_| node.starts_with("Tracker|")) else { continue };
        let mut members: Vec<String> = vec![];
        for m in asked.iter().filter(|m| !m.starts_with("Souls|Soul (")) {
            let (age, place) = split_age_member(m);
            let place = place.strip_prefix("Souls|").unwrap_or(place);
            let own = match age { Some(a) => age_member(a, place), None => place.to_string() };
            let holds = |l: &Logic| l.location_region.get(place).cloned()
                .or_else(|| l.regions.iter().filter(|(_, r)| r.events.iter().any(|(e, _)| e == place)).map(|(n, _)| n.clone()).min());
            let around = holds(&c.logic).or_else(|| holds(second)).map(|r| format!("Region|{r}"))
                .map(|r| match age { Some(a) => age_member(a, &r), None => r });
            if let Some(m) = [Some(own), around].into_iter().flatten().find(|m| c.logic.accessible(&state, m)) { if !members.contains(&m) { members.push(m); } }
        }
        if !members.is_empty() { opened.push((gid, members)); }
    }
    for (gid, mut members) in opened {
        let entry = c.matches.get_mut(&gid).unwrap();
        let souls = chest_requirements(&c.souls, entry, list_of(entry, "ap"));
        if !souls.is_empty() { members.push(format!("Souls|{}", souls.into_iter().collect::<Vec<_>>().join("|"))); }
        upd(entry, vec![("kind", json!("area")), ("reason", Value::Null)]);
        c.base.insert(vname(&gid), None);
        c.logic.virtual_.insert(vname(&gid), members);
        c.logic_locations.push(gid);
    }
    c.logic_locations.sort();
}

impl<'a> FillContext<'a> {
    fn entry(&self, gid: &str) -> &Value { &self.matches[gid] }

    pub fn allowed(&self, item: &str, gid: &str) -> Result<bool> {
        if self.castle_junk_set.contains(gid) { return Ok(item == CASTLE_JUNK); }
        let entry = self.entry(gid);
        let folder = gs(entry, "folder");
        let fd = folder_dungeon(folder);
        if let Some((rule, dungeon)) = self.restricted_dungeon.get(item) {
            match rule.as_str() {
                "dungeon" if fd != Some(dungeon.as_str()) => return Ok(false),
                "any_dungeon" if fd.is_none() => return Ok(false),
                "overworld" if fd.is_some() => return Ok(false),
                _ => {}
            }
        }
        let key = (item.to_string(), folder.to_string());
        let actor = {
            let cached = self.canonical_cache.borrow().get(&key).cloned();
            match cached { Some(a) => a, None => { let a = rw::item_actor(item, Some(folder))?; self.canonical_cache.borrow_mut().insert(key, a.clone()); a } }
        };
        let mut song_mode = self.options.get("shuffle_song_items").and_then(Value::as_str).unwrap_or("song").to_string();
        if truthy(opt(&self.options, "skip_child_zelda")) && item == CASTLE_SONG { song_mode = "everywhere".into(); }
        let source = gs(entry, "source");
        let form = gs(entry, "form");
        if !song_allowed(&song_mode, source, &actor, Some(form)) { return Ok(false); }
        let ap = strs(&entry["ap"]);
        if is_song_actor(&actor) && ap.iter().any(|l| POSE_AFTER_CUTSCENE.contains(&l.as_str())) { return Ok(false); }
        Ok(can_take(&actor, form, &ap, gs(entry, "actor")))
    }

    pub fn sweep(&self, placed: &HashMap<String, String>, counts: Option<&Counter>, before_adult: bool) -> (State, HashSet<String>, Vec<Vec<String>>) {
        let mut placements = self.base.clone();
        for g in &self.logic_locations { placements.entry(vname(g)).or_insert(None); }
        for (g, item) in placed {
            let n = vname(g);
            if self.logic.virtual_.contains_key(&n) { placements.insert(n, Some(item.clone())); }
        }
        let mut inventory = add(&counts.cloned().unwrap_or_default(), &self.starting);
        if before_adult {
            for v in placements.values_mut() { if v.as_deref() == Some("Time Travel") { *v = None; } }
            inventory.remove("Time Travel");
        }
        let state = self.logic.new_state(inventory);
        self.logic.sweep(&placements, Some(state), true)
    }

    /// The part of the plan the tracker takes its rules from, without any placement.
    pub fn rules_plan(&self) -> Value {
        let matches: Map<String, Value> = self.matches.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        json!({"checks": tracker_checks(self.data, &self.matches, &self.shuffled), "matches": matches, "placements": [], "tracking_logic": tracking_logic(self)})
    }

    /// The search with both sets of rules; None if one of them cannot be compiled (the seed is still
    /// replayed with the tracker's rules at the end).
    fn search(&self) -> Option<&Search> {
        self.search.get_or_init(|| {
            let mut base = self.base.clone();
            for g in &self.logic_locations { base.entry(vname(g)).or_insert(None); }
            let mut newest = crate::randomizer::second_check::rules(self).ok()?;
            let (second, placements, nodes) = newest.play_ground(&self.logic, &self.base, &mut self.logic_locations.iter())?;
            let joint: Vec<(String, String)> = nodes.iter().map(|(g, n)| (vname(g), n.clone())).collect();
            let nodes: HashMap<&String, &String> = nodes.iter().map(|(g, n)| (g, n)).collect();
            if self.logic_locations.iter().any(|g| !nodes.contains_key(g)) { return None; }
            let engine = Engine::pair(&self.logic, second, &joint)?;
            // The item of a shuffled place comes from the first logic's place alone.
            let taken: HashSet<&String> = nodes.values().copied().collect();
            base.extend(placements.into_iter().filter(|(l, _)| !taken.contains(l)).map(|(l, i)| (format!("{SECOND}{l}"), i.map(|i| format!("{SECOND}{i}")))));
            let slots = engine.slots(&base);
            for v in base.values_mut() { if v.as_deref().is_some_and(|i| i.trim_start_matches(SECOND) == "Time Travel") { *v = None; } }
            let before_adult = engine.slots(&base);
            let places: HashMap<String, u32> = self.logic.virtual_.keys().filter_map(|n| Some((n.strip_prefix("Remake|")?.to_string(), engine.places[n]))).collect();
            Some(Search { base: slots, before_adult, ordered: self.logic_locations.iter().map(|g| places[g]).collect(), places, engine })
        }).as_ref()
    }

    fn run(&self, s: &Search, placed: &HashMap<String, String>, counts: Option<&Counter>, before_adult: bool) -> Run {
        let mut slots = if before_adult { &s.before_adult } else { &s.base }.clone();
        for (g, item) in placed { if let Some(p) = s.places.get(g) { slots[*p as usize] = s.engine.slot(Some(item)); } }
        let mut held = add(&counts.cloned().unwrap_or_default(), &self.starting);
        if before_adult { held.remove("Time Travel"); }
        s.engine.run(&slots, s.engine.counts(&held))
    }

    /// `sweep` with both sets of rules: the items held at the end, the places found, turn after turn.
    pub fn sweep_both(&self, placed: &HashMap<String, String>, counts: Option<&Counter>, before_adult: bool) -> (State, HashSet<String>, Vec<Vec<String>>) {
        let Some(s) = self.search() else { return self.sweep(placed, counts, before_adult) };
        let run = self.run(s, placed, counts, before_adult);
        let spheres: Vec<Vec<String>> = s.engine.sphere_names(&run).into_iter()
            .map(|t| t.into_iter().filter(|p| !p.starts_with(SECOND)).collect::<Vec<_>>()).filter(|t| !t.is_empty()).collect();
        let collected = spheres.iter().flatten().cloned().collect();
        let mut held = s.engine.held(&run);
        // Items no rule knows (some souls) are counted too.
        for item in spheres.iter().flatten().filter_map(|p| placed.get(p.strip_prefix("Remake|")?)).filter(|i| s.engine.item(i).is_none()) { *held.entry(item.clone()).or_insert(0) += 1; }
        (self.logic.new_state(held), collected, spheres)
    }

    /// The shuffled places of the logic (in the order of `logic_locations`) that `sweep_both` would collect.
    fn found(&self, placed: &HashMap<String, String>, counts: Option<&Counter>) -> Vec<bool> { self.found_with(placed, counts).1 }
    /// The same, and whether the goal is reached.
    fn found_with(&self, placed: &HashMap<String, String>, counts: Option<&Counter>) -> (bool, Vec<bool>) {
        let Some(s) = self.search() else {
            let (state, collected, _) = self.sweep(placed, counts, false);
            return (state.has(GOAL, 1), self.logic_locations.iter().map(|g| collected.contains(&vname(g))).collect());
        };
        let run = self.run(s, placed, counts, false);
        (s.engine.won(&run), s.ordered.iter().map(|p| run.collected[*p as usize]).collect())
    }

    pub fn child_door_missing(&self, placed: &HashMap<String, String>) -> Vec<String> {
        if truthy(opt(&self.settings, "open_door_of_time")) || opt(&self.settings, "starting_age").as_str() != Some("child") { return vec![]; }
        let stones: &[&str] = match opt(&self.settings, "door_of_time_requirement").as_str() {
            Some("vanilla") => &["Goron Ruby", "Zora Sapphire"],
            Some("all") => &["Kokiri Emerald", "Goron Ruby", "Zora Sapphire"],
            _ => &[],
        };
        let (state, _, _) = self.sweep_both(placed, None, true);
        ["Ocarina", "Song of Time"].iter().chain(stones.iter()).filter(|i| !state.has(i, 1)).map(|s| s.to_string()).collect()
    }
}

pub fn song_allowed(mode: &str, source: &str, actor: &str, form: Option<&str>) -> bool {
    let song = is_song_actor(actor);
    if !["shuffled", "dungeon", "any", "everywhere"].contains(&mode) { return !song && source != "song"; }
    if mode == "shuffled" { return song == (source == "song"); }
    if !song { return true; }
    if mode == "dungeon" { return source == "song" || source == "boss"; }
    if mode == "everywhere" && matches!(form, Some("chest") | Some("world")) { return true; }
    ["song", "boss", "fairy", "quest"].contains(&source)
}

pub fn native_sources(matches: &IndexMap<String, Value>, shuffled: &IndexSet<String>, extra: Option<&Entries>) -> Result<BTreeMap<String, NativeFrom>> {
    let mut natives = BTreeMap::new();
    for (gid, entry) in matches {
        let Some(tiers) = progressive(gs(entry, "vanilla")) else { continue };
        let source = entry.get("source").and_then(Value::as_str).unwrap_or("chest");
        if !shuffled.contains(gid) && entry["before"].as_str().map(|b| tiers.contains(&b)).unwrap_or(false)
            && FIXED_LEVEL_SOURCES.contains(&source) && !list_of(entry, "variants").is_empty() {
            natives.insert(gid.clone(), NativeFrom::Matches);
        }
    }
    for (location, (family, tier)) in rw::STATIC_TIER_SOURCES {
        let gid = rw::static_tier_gid(location);
        let Some(entry) = extra.and_then(|e| e.get(&gid)) else { continue };
        if shuffled.contains(&gid) || gs(entry, "kind") == "junk" { continue; }
        if gs(entry, "vanilla") != *family || gs(entry, "before") != progressive(family).unwrap()[*tier] {
            bail!("Unexpected fixed-level gift: {location}");
        }
        natives.insert(gid, NativeFrom::Extra);
    }
    Ok(natives)
}

/// How much the world depends on each important item (OotrR 13 December, `gating_profile` and
/// `major_items`): the places lost without it, how many items each place needs, and the major
/// ones, placed first and kept deep: the upper half, and all that the goal needs.
struct Gating { rank: HashMap<String, usize>, requires: HashMap<String, usize>, major: HashSet<String>, exponent: u32, free_level: usize }

fn gating(c: &FillContext) -> Option<Gating> {
    // Exponent of the depth weight, level a major item must exceed.
    let (exponent, free_level) = match opt_str(&c.options, "fill_hardness") { "medium" => (1, 0), "hard" => (3, 2), _ => return None };
    let mut everything: Counter = HashMap::new();
    for i in &c.progression { *everything.entry(i.clone()).or_insert(0) += 1; }
    let full = c.found(&HashMap::new(), Some(&everything));
    let reachable: Vec<usize> = (0..full.len()).filter(|x| full[*x]).collect();
    let (mut impact, mut requires, mut goal) = (HashMap::new(), HashMap::new(), HashSet::new());
    for item in c.progression.iter().collect::<BTreeSet<_>>() {
        let mut without = everything.clone();
        without.remove(item);
        let (won, got) = c.found_with(&HashMap::new(), Some(&without));
        let lost: Vec<&String> = reachable.iter().filter(|x| !got[**x]).map(|x| &c.logic_locations[*x]).collect();
        impact.insert(item.clone(), lost.len());
        for g in lost { *requires.entry(g.to_string()).or_insert(0) += 1; }
        if !won { goal.insert(item.clone()); }
    }
    let mut positive: Vec<usize> = impact.values().copied().filter(|v| *v > 0).collect();
    positive.sort();
    let threshold = positive.get(positive.len() / 2).copied().unwrap_or(1);
    let major = impact.iter().filter(|(i, v)| (**v > 0 && **v >= threshold) || goal.contains(*i)).map(|(i, _)| i.clone()).collect();
    let rank = impact.into_iter().map(|(i, v)| { let r = if goal.contains(&i) { v.max(threshold) } else { v }; (i, r) }).collect();
    Some(Gating { rank, requires, major, exponent, free_level })
}

/// Rupee Mania (OotrR 13 December), on the shuffled rupees only: what the item becomes.
/// The last rule turns green rupees into ammunition, one kind after the other.
pub fn rupee_target(mode: &str, item: &str, turn: usize) -> Option<&'static str> {
    const AMMO: [&str; 6] = ["Deku Nuts (5)", "Bombs (5)", "Deku Stick (1)", "Bombchus (5)", "Arrows (5)", "Deku Seeds (30)"];
    match (mode, item) {
        ("better", "Rupee (1)") => Some("Rupees (5)"),
        ("better", "Rupees (5)") => Some("Rupees (20)"),
        ("better", "Rupees (20)") => Some("Rupees (50)"),
        ("gold", "Rupee (1)" | "Rupees (5)" | "Rupees (20)" | "Rupees (50)") => Some("Rupees (200)"),
        ("ammo", "Rupee (1)") => Some(AMMO[turn % AMMO.len()]),
        _ => None,
    }
}

/// Once the seed is proven beatable: rupees open nothing, so the way to the end does not change.
/// Shops keep theirs, and so do the places where only a green rupee fits.
fn rupee_mania(c: &FillContext, placed: &mut HashMap<String, String>) -> Result<()> {
    let mode = opt_str(&c.options, "rupee_mania");
    if mode == "off" { return Ok(()); }
    let mut ids: Vec<String> = placed.keys().cloned().collect();
    ids.sort();
    let mut turn = 0;
    for g in ids {
        if gs(c.entry(&g), "source") == "shop" { continue; }
        let Some(target) = rupee_target(mode, &placed[&g], turn) else { continue };
        if c.allowed(target, &g)? { placed.insert(g, target.into()); turn += 1; }
    }
    Ok(())
}

/// The ways out of a closed start (Kokiri Forest shut: a Bomb Bag, a Scale, or the Slingshot with
/// the sword): the items, alone or two together, that open far more than the start itself. Empty
/// when the start is not a bottleneck.
fn ways_out(c: &FillContext) -> Vec<Vec<String>> {
    let open = |items: &[&String]| {
        let mut held: Counter = HashMap::new();
        for i in items { *held.entry(i.to_string()).or_insert(0) += 1; }
        c.found(&HashMap::new(), Some(&held)).into_iter().filter(|x| *x).count()
    };
    let start = open(&[]);
    let items: BTreeSet<&String> = c.progression.iter().filter(|i| !c.restricted_dungeon.contains_key(*i)).collect();
    let alone: Vec<(&String, usize)> = items.into_iter().map(|i| (i, open(&[i]))).filter(|(_, n)| *n > start).collect();
    // Half of what the best one opens, and at least as much again as the start.
    let wide = (alone.iter().map(|(_, n)| n - start).max().unwrap_or(0) / 2).max(start).max(1);
    let (big, small): (Vec<_>, Vec<_>) = alone.into_iter().partition(|(_, n)| n - start >= wide);
    let mut ways: Vec<Vec<String>> = big.into_iter().map(|(i, _)| vec![i.clone()]).collect();
    for (x, (a, _)) in small.iter().enumerate() {
        for (b, _) in &small[x + 1..] { if open(&[*a, *b]) - start >= wide { ways.push(vec![a.to_string(), b.to_string()]); } }
    }
    ways
}

// ------------------------------------------------------------------ plan
pub fn plan(data: &'static World, options: &Map<String, Value>, groups: &Groups, enemies: &[Value], seed_key: &str,
            open_forest: bool, extra: Option<&Entries>, report: &dyn Fn(&str)) -> Result<Value> {
    plan_within(MAX_ATTEMPTS, data, options, groups, enemies, seed_key, open_forest, extra, report)
}

/// `plan` giving up after `attempts` tries (the seed found does not depend on it).
pub fn plan_within(attempts: usize, data: &'static World, options: &Map<String, Value>, groups: &Groups, enemies: &[Value], seed_key: &str,
                   open_forest: bool, extra: Option<&Entries>, report: &dyn Fn(&str)) -> Result<Value> {
    plan_checked(true, attempts, data, options, groups, enemies, seed_key, open_forest, extra, report)
}

/// Without the second check (developer measures).
pub fn plan_unchecked(attempts: usize, data: &'static World, options: &Map<String, Value>, groups: &Groups, enemies: &[Value], seed_key: &str,
                      open_forest: bool, extra: Option<&Entries>, report: &dyn Fn(&str)) -> Result<Value> {
    plan_checked(false, attempts, data, options, groups, enemies, seed_key, open_forest, extra, report)
}

#[allow(clippy::too_many_arguments)]
fn plan_checked(second_check: bool, attempts: usize, data: &'static World, options: &Map<String, Value>, groups: &Groups, enemies: &[Value], seed_key: &str,
                open_forest: bool, extra: Option<&Entries>, report: &dyn Fn(&str)) -> Result<Value> {
    let c = prepare(data, options, groups, enemies, seed_key, open_forest, None, extra)?;
    let mut rng = DetRandom::derived(&format!("{seed_key}\0full-fill-v1"));
    let shuffled: Vec<String> = c.shuffled.iter().cloned().collect();
    let in_virtual = |g: &str| c.logic.virtual_.contains_key(&vname(g));
    // What opens with every item: a place that never does cannot be asked for.
    let mut everything: Counter = HashMap::new();
    for i in &c.progression { *everything.entry(i.clone()).or_insert(0) += 1; }
    let openable = c.found(&HashMap::new(), Some(&everything));
    // Rings kept at home: the places open before any key are theirs, maps and compasses go elsewhere.
    let before_keys: HashSet<&String> = if opt_str(&c.options, "shuffle_smallkeys") == "dungeon" {
        let without: Counter = everything.iter().filter(|(i, _)| !c.restricted_dungeon.contains_key(*i)).map(|(i, n)| (i.clone(), *n)).collect();
        c.logic_locations.iter().zip(c.found(&HashMap::new(), Some(&without))).filter(|(_, x)| *x).map(|(g, _)| g).collect()
    } else { HashSet::new() };
    let gating = gating(&c);
    let ways = if gating.is_some() { ways_out(&c) } else { vec![] };
    let generous = opt_str(&c.options, "fill_hardness") != "hard";
    let mut last_error = "no attempt".to_string();
    'attempts: for attempt in 0..attempts {
        let mut placed: HashMap<String, String> = c.castle_junk.iter().map(|g| (g.clone(), CASTLE_JUNK.to_string())).collect();
        let rest: Vec<String> = c.pool.iter().filter(|i| !c.relevant.contains(*i)).cloned().collect();
        let mut rest_counter: Counter = HashMap::new();
        for i in &rest { *rest_counter.entry(i.clone()).or_insert(0) += 1; }
        *rest_counter.entry(CASTLE_JUNK.into()).or_insert(0) -= c.castle_junk.len() as i64;
        let first: Vec<String> = rest.iter().filter(|i| c.restricted_dungeon.contains_key(*i)).cloned().collect();
        let mut order = rng.shuffle(&first);
        let traps: Vec<String> = rest.iter().filter(|i| is_trap_item(i)).cloned().collect();
        order.extend(rng.shuffle(&traps));
        for item in order {
            let mut free = vec![];
            for g in &shuffled { if !placed.contains_key(g) && c.allowed(&item, g)? { free.push(g.clone()); } }
            let junk_free: Vec<String> = free.iter().filter(|g| !in_virtual(g)).cloned().collect();
            if free.is_empty() { last_error = format!("no free dungeon chest for {item}"); continue 'attempts; }
            let late: Vec<String> = free.iter().filter(|g| !before_keys.contains(g)).cloned().collect();
            let pick = rng.choice(if !junk_free.is_empty() { &junk_free } else if !late.is_empty() { &late } else { &free }).clone();
            placed.insert(pick, item.clone());
            *rest_counter.entry(item).or_insert(0) -= 1;
        }
        let restricted: Vec<String> = c.progression.iter().filter(|i| c.restricted_dungeon.contains_key(*i)).cloned().collect();
        let others: Vec<String> = c.progression.iter().filter(|i| !c.restricted_dungeon.contains_key(*i)).cloned().collect();
        let mut ordered = rng.shuffle(&restricted);
        let mut body = rng.shuffle(&others);
        if let Some(g) = &gating {
            // What the world depends on most goes first: it sees the widest choice and ends up the
            // deepest. The noise (drawn for the bound items too, as OotrR does) keeps it random.
            for _ in &ordered { rng.below(1000); }
            let mut noisy: Vec<(usize, String)> = body.into_iter().map(|i| (g.rank.get(&i).copied().unwrap_or(0) * (500 + rng.below(1000)), i)).collect();
            noisy.sort_by(|a, b| b.0.cmp(&a.0));
            body = noisy.into_iter().map(|x| x.1).collect();
            // By weight alone the lightest way out of the start would come last, so be the one
            // found there in every seed: draw it instead, all the ways having the same chance.
            if ways.len() > 1 {
                let way = rng.choice(&ways);
                for item in way {
                    // Just after the other ways, not at the very end: the lighter items keep their turn.
                    let Some(at) = body.iter().rposition(|i| i == item) else { continue };
                    let last = body.iter().rposition(|i| !way.contains(i) && ways.iter().flatten().any(|w| w == i));
                    if let Some(last) = last.filter(|l| *l > at) { let item = body.remove(at); body.insert(last, item); }
                }
            }
        }
        ordered.extend(body);
        let mut remaining: Counter = HashMap::new();
        for i in &ordered { *remaining.entry(i.clone()).or_insert(0) += 1; }
        for item in &ordered {
            *remaining.get_mut(item).unwrap() -= 1;
            let collected = c.found(&placed, Some(&plus(&remaining)));
            let mut options_here = vec![];
            for (g, open) in c.logic_locations.iter().zip(collected) {
                if open && !placed.contains_key(g) && !CAREFUL.contains_key(g) && c.allowed(item, g)? { options_here.push(g.clone()); }
            }
            if options_here.is_empty() { last_error = format!("no reachable chest for {item}"); continue 'attempts; }
            // A free item goes to any place Link can reach, the start included.
            let free = generous && rng.below(100) < FREE_SHARE;
            if !free && attempt % 4 != 3 && remaining.values().sum::<i64>() != 0 {
                // Places Link reaches without the items still to place.
                let early: HashSet<&String> = c.logic_locations.iter().zip(c.found(&placed, None)).filter(|(_, x)| *x).map(|(g, _)| g).collect();
                let deep: Vec<String> = options_here.iter().filter(|g| !early.contains(g)).cloned().collect();
                if !deep.is_empty() { options_here = deep; }
            }
            let pick = match gating.as_ref().filter(|_| !free) {
                None => rng.choice(&options_here).clone(),
                Some(g) => {
                    let level = |x: &String| g.requires.get(x).copied().unwrap_or(0);
                    if g.major.contains(item) {
                        let deep: Vec<String> = options_here.iter().filter(|x| level(x) > g.free_level).cloned().collect();
                        if !deep.is_empty() { options_here = deep; }
                    }
                    let weights: Vec<usize> = options_here.iter().map(|x| (1 + level(x)).pow(g.exponent)).collect();
                    options_here[rng.weighted(&weights)].clone()
                }
            };
            placed.insert(pick, item.clone());
        }
        let free_list: Vec<String> = shuffled.iter().filter(|g| !placed.contains_key(*g)).cloned().collect();
        let free = rng.shuffle(&free_list);
        let mut filler: Vec<String> = vec![];
        for (k, n) in plus(&rest_counter) { for _ in 0..n { filler.push(k.clone()); } }
        filler.sort();
        let filler = rng.shuffle(&filler);
        if free.len() != filler.len() { bail!("Item and chest counts do not match."); }
        for (g, i) in free.into_iter().zip(filler) { placed.insert(g, i); }
        // --- independent verification
        let child_missing = c.child_door_missing(&placed);
        if !child_missing.is_empty() { last_error = format!("Door of Time items unavailable before adulthood: {}", child_missing.join(", ")); continue; }
        let (state, collected, spheres) = c.sweep_both(&placed, None, false);
        if !state.has("Triforce", 1) { last_error = "victory not guaranteed".into(); continue; }
        let soul_missing: Vec<String> = c.souls.items.iter().filter(|i| !state.has(i, 1)).cloned().collect();
        if !soul_missing.is_empty() { last_error = format!("Unreachable enemy souls: {}", soul_missing.join(", ")); continue; }
        if opt_str(&c.options, "accessibility") == "full" {
            let missing: Vec<&String> = c.logic_locations.iter().zip(&openable).filter(|(g, open)| **open && !collected.contains(&vname(g))).map(|(g, _)| g).collect();
            if !missing.is_empty() { last_error = format!("{} unreachable chests", missing.len()); continue; }
        }
        let sphere_of: HashMap<String, usize> = spheres.iter().enumerate().flat_map(|(i, s)| s.iter().map(move |l| (l.clone(), i))).collect();
        rupee_mania(&c, &mut placed)?;
        let mut result = result_of(&c, &placed, &sphere_of, &spheres, attempt + 1)?;
        if second_check && !crate::randomizer::second_check::play(&c, &result, &placed, &c.options)?.0 { last_error = "refused by the tracker's rules".into(); continue; }
        report(&format!("Beatable seed found (attempt {}, {} spheres).", attempt + 1, spheres.len()));
        result["starting"] = json!(c.start_items.iter().zip(c.start_actors.iter()).map(|(i, a)| json!({"item": i, "actor": a})).collect::<Vec<_>>());
        return Ok(result);
    }
    Err(anyhow!("No beatable seed in {attempts} attempts ({last_error}). Change the seed or the options."))
}

/// Plan with placements chosen elsewhere (Archipelago): gid -> item, every shuffled gid
/// (full_randomizer.plan_assigned). `labels`: spoiler label of each foreign item.
pub fn plan_assigned(data: &'static World, options: &Map<String, Value>, groups: &Groups, enemies: &[Value], seed_key: &str,
                     assigned: &BTreeMap<String, String>, open_forest: bool, extra: Option<&Entries>,
                     labels: &BTreeMap<String, String>, starting: &[String], report: &dyn Fn(&str)) -> Result<Value> {
    let dream = assigned.keys().any(|g| g.split('#').next() == Some(DREAM_FOLDER));
    let c = prepare_with(data, options, groups, enemies, seed_key, open_forest, None, extra, dream)?;
    let shuffled: BTreeSet<&String> = c.shuffled.iter().collect();
    let given: BTreeSet<&String> = assigned.keys().collect();
    if shuffled != given {
        let extra_ids: Vec<&&String> = given.difference(&shuffled).take(3).collect();
        let missing: Vec<&&String> = shuffled.difference(&given).take(3).collect();
        bail!("The Archipelago placements do not match this game and options (unknown: {extra_ids:?}, missing: {missing:?}).");
    }
    for (gid, item) in assigned { if !c.allowed(item, gid)? { bail!("{item} cannot be placed at {gid}."); } }
    let placed: HashMap<String, String> = assigned.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let starting: Vec<String> = starting.iter().filter(|i| !covered_by_start_values(i, &c.options)).cloned().collect();
    let start_actors = starting_actors(&starting)?;
    let mut counts: Counter = HashMap::new();
    for i in &starting { *counts.entry(i.clone()).or_insert(0) += 1; }
    let (_, _, spheres) = c.sweep(&placed, Some(&counts), false);
    let sphere_of: HashMap<String, usize> = spheres.iter().enumerate().flat_map(|(i, s)| s.iter().map(move |l| (l.clone(), i))).collect();
    report(&format!("Archipelago placements applied ({} local spheres).", spheres.len()));
    let mut result = result_of(&c, &placed, &sphere_of, &spheres, 0)?;
    if let Some(rows) = result["spoiler"].as_array_mut() {
        for row in rows {
            if let Some(label) = row["id"].as_str().and_then(|id| labels.get(id)) { row["item"] = json!(label); }
        }
    }
    result["starting"] = json!(starting.iter().zip(start_actors.iter()).map(|(i, a)| json!({"item": i, "actor": a})).collect::<Vec<_>>());
    Ok(result)
}
// ------------------------------------------------------------------ result
fn native_entry<'b>(c: &'b FillContext, gid: &str) -> &'b Value {
    match c.natives[gid] { NativeFrom::Matches => &c.matches[gid], NativeFrom::Extra => &c.extra.unwrap()[gid] }
}

fn underwater(entry: &Value) -> bool { list_of(entry, "variants").iter().any(|v| crate::pyv::opt_truthy(v.get("underwater"))) }
fn spot_actor(actor: String, entry: &Value) -> String { if underwater(entry) { underwater_actor(&actor) } else { actor } }
fn resources(entry: &Value) -> Vec<String> {
    let s: BTreeSet<String> = list_of(entry, "variants").iter().map(|v| gs(v, "resource").to_string()).collect();
    s.into_iter().collect()
}

pub fn progressive_plan(c: &FillContext, placed: &HashMap<String, String>) -> Result<Value> {
    let mut sorted_placed: Vec<(&String, &String)> = placed.iter().collect();
    sorted_placed.sort();
    let mut copies: Vec<(String, String)> = sorted_placed.into_iter().filter(|(_, i)| progressive(i).is_some()).map(|(g, i)| (g.clone(), i.clone())).collect();
    for gid in c.natives.keys() { copies.push((gid.clone(), gs(native_entry(c, gid), "vanilla").to_string())); }
    let mut numbers: HashMap<String, usize> = HashMap::new();
    let mut tokens: HashMap<String, String> = HashMap::new();
    for (key, family) in &copies {
        if tokens.contains_key(key) { bail!("Two progressive copies share a source: {key}"); }
        let n = numbers.entry(family.clone()).or_insert(0);
        *n += 1;
        tokens.insert(key.clone(), token_actor(family, *n));
    }
    let mut records = vec![];
    for gid in c.natives.keys() {
        let entry = native_entry(c, gid);
        let form = entry.get("form").and_then(Value::as_str).unwrap_or("chest");
        records.push(json!({"id": gid, "folder": entry["folder"], "source": entry.get("source").cloned().unwrap_or(json!("chest")),
            "form": form, "item": entry["vanilla"], "before": entry["before"], "token": tokens[gid],
            "after": spot_actor(form_actor(&tokens[gid], form, false)?, entry), "patches": patches(entry), "resources": resources(entry)}));
    }
    let mut tmap = Map::new();
    for (gid, _) in &copies { if placed.contains_key(gid) { tmap.insert(gid.clone(), json!(tokens[gid])); } }
    Ok(json!({"tokens": tmap, "natives": records}))
}

pub fn patches(entry: &Value) -> Vec<Value> {
    let mut result = vec![];
    for variant in list_of(entry, "variants") {
        if variant.get("event").is_some() {
            result.push(json!({"resource": variant["resource"], "event": variant["event"], "param": variant["param"], "before": variant["before"]}));
            if let Some(price) = variant.get("price") {
                let after = entry.get("price_after").unwrap_or(price);
                if !py_eq(after, price) {
                    result.push(json!({"resource": variant["resource"], "event": variant["event"], "param": "Price", "before": price, "after": entry["price_after"]}));
                }
            }
        } else if variant.get("field").and_then(Value::as_str).unwrap_or("Drop__DropActor") == "Gyaml" {
            result.push(json!({"resource": variant["resource"], "path": ["Actors", variant["index"], "Gyaml"], "before": variant["before"]}));
        } else {
            result.push(json!({"resource": variant["resource"], "path": ["Actors", variant["index"], "Dynamic", "Drop__DropActor"], "before": variant["before"]}));
            if gs(entry, "id") == rw::TREASURE_GAME_REWARD {
                result.push(json!({"resource": variant["resource"], "path": ["Actors", variant["index"], "Dynamic", "DropViewActor"],
                                   "before": variant["dynamic"]["DropViewActor"]}));
            }
        }
    }
    result
}

fn override_of(name: &str) -> String { crate::game::check_names::label_override(name).cloned().unwrap_or_else(|| name.to_string()) }

pub fn check_name(entry: &Value, gid: &str, zone: Option<&str>) -> String {
    let ap = strs(&entry["ap"]);
    if gs(entry, "kind") == "exact" && !ap.is_empty() { return override_of(&ap[0]); }
    if let Some(label) = crate::game::check_names::entry_label(entry) { return label; }
    if let Some(rest) = gid.strip_prefix("npc#") { return rest.to_string(); }
    if let Some(h) = entry.get("hash").filter(|h| truthy(h)) {
        let source = entry.get("source").and_then(Value::as_str).unwrap_or("chest");
        let kind = SOURCE_LABELS.iter().find(|(s, _)| *s == source).map(|(_, k)| *k).unwrap_or(source);
        let hs = crate::pyv::int_str(h);
        let tail: String = { let ch: Vec<char> = hs.chars().collect(); ch[ch.len().saturating_sub(6)..].iter().collect() };
        return format!("{} {kind} {tail}", zone.unwrap_or(gs(entry, "folder")));
    }
    gid.to_string()
}

fn zone_known(folder: &str) -> bool { rw::zone_index(folder).is_some() }

pub fn entry_zone(data: &World, entry: &Value, gid: &str) -> String {
    let ap = strs(&entry["ap"]);
    let folder = gs(entry, "folder");
    if !ap.is_empty() && (matches!(gs(entry, "kind"), "exact" | "group") || !zone_known(folder)) { return rw::location_zone(data, &ap[0]); }
    if zone_known(folder) { return folder.to_string(); }
    rw::location_zone(data, gid.splitn(2, '#').last().unwrap())
}

fn is_reward(item: Option<&str>) -> bool { item.map(|i| !i.is_empty() && !JUNK_PREFIXES.iter().any(|p| i.starts_with(p))).unwrap_or(false) }

pub fn tracker_checks(data: &World, matches: &IndexMap<String, Value>, shuffled: &IndexSet<String>) -> Vec<Value> {
    let mut checks = vec![];
    let mut covered: HashSet<String> = HashSet::new();
    let mut gids: Vec<&String> = matches.keys().collect();
    gids.sort();
    for gid in gids {
        let entry = &matches[gid];
        let source = entry.get("source").and_then(Value::as_str).unwrap_or("chest");
        if matches!(gs(entry, "kind"), "exact" | "group" | "area") { covered.extend(strs(&entry["ap"])); }
        if let Some(rest) = gid.strip_prefix("npc#") { covered.insert(rest.to_string()); }
        let zone = entry_zone(data, entry, gid);
        let ap = strs(&entry["ap"]);
        let name = if gs(entry, "kind") == "exact" && !ap.is_empty() { override_of(&ap[0]) } else {
            let mut n = check_name(entry, gid, Some(&rw::zone_label(&zone)));
            if let Some(age) = rw::source_age(list_of(entry, "variants")) { n += &format!(" ({age})"); }
            n
        };
        checks.push(json!({"id": gid, "zone": zone, "region": rw::zone_label(&zone),
            "category": format!("full_{}", if source == "chest" { "chests" } else { source }), "name": name,
            "randomized": shuffled.contains(gid), "repeatable": REPEATABLE.contains(&source),
            "collection_state": "unverified", "logic": entry["kind"]}));
    }
    let mut locations: Vec<&String> = data.location_table.keys().collect();
    locations.sort();
    for location in locations {
        let areas = data.location_areas(location);
        let ltype = data.location_type(location);
        if covered.contains(location) || UNTRACKED_LOCATIONS.contains(&location.as_str())
            || !ltype.as_deref().map(|t| rw::TRACKED_TYPES.contains(&t)).unwrap_or(false) { continue; }
        let ltype = ltype.unwrap();
        if ORIGINAL_ONLY_TYPES.contains(&ltype.as_str()) && !is_reward(data.vanilla_item(location).as_deref()) { continue; }
        if areas.iter().any(|a| a == "Master Quest") && !areas.iter().any(|a| a == "Vanilla") { continue; }
        let zone = rw::location_zone(data, location);
        checks.push(json!({"id": format!("ap#{location}"), "zone": zone, "region": rw::zone_label(&zone),
            "category": format!("vanilla_{}", ltype.to_lowercase().replace(' ', "_")), "name": location, "randomized": false,
            "repeatable": false, "collection_state": "unverified", "logic": "vanilla"}));
    }
    let n = rw::ZONE_LABELS.len();
    checks.sort_by(|a, b| {
        let ka = (rw::zone_index(gs(a, "zone")).unwrap_or(n), gs(a, "name"));
        let kb = (rw::zone_index(gs(b, "zone")).unwrap_or(n), gs(b, "name"));
        ka.cmp(&kb)
    });
    checks
}

fn result_of(c: &FillContext, placed: &HashMap<String, String>, sphere_of: &HashMap<String, usize>, spheres: &[Vec<String>], attempts: usize) -> Result<Value> {
    let mut placements = vec![];
    let mut spoiler = vec![];
    let progressive_v = progressive_plan(c, placed)?;
    let tokens = progressive_v["tokens"].as_object().unwrap().clone();
    let mut gids: Vec<&String> = c.shuffled.iter().collect();
    gids.sort();
    for gid in gids {
        let entry = &c.matches[gid];
        let item = &placed[gid];
        let source = entry.get("source").and_then(Value::as_str).unwrap_or("chest");
        let form = entry.get("form").and_then(Value::as_str).unwrap_or("chest");
        let folder = gs(entry, "folder");
        let mut canonical = match tokens.get(gid) { Some(t) => t.as_str().unwrap().to_string(), None => rw::item_actor(item, Some(folder))? };
        if item.starts_with("Boss Key (") && !item.contains("Ganons Castle") && matches!(opt_str(&c.options, "shuffle_bosskeys"), "any_dungeon" | "keysanity") {
            canonical = keys::boss_actor(keys::item_folder(item)?);
        }
        if is_mapcompass(item) && !item.contains("Ganons Castle") && matches!(opt_str(&c.options, "shuffle_mapcompass"), "any_dungeon" | "overworld" | "keysanity") {
            canonical = keys::specific_actor(item)?;
        }
        let actor = spot_actor(form_actor(&canonical, form, source == "skulltula")?, entry);
        let name = check_name(entry, gid, None);
        let sphere = sphere_of.get(&vname(gid)).map(|s| json!(s)).unwrap_or(Value::Null);
        let variants: Vec<Value> = list_of(entry, "variants").iter().filter(|v| v.get("index").is_some()).map(|v| json!([v["resource"], v["index"]])).collect();
        placements.push(json!({"id": gid, "folder": folder, "hash": entry["hash"], "kind": entry["kind"], "source": source, "form": form,
            "before": entry["before"], "after": actor, "item": item, "resources": resources(entry), "variants": variants,
            "patches": patches(entry), "ap_locations": entry["ap"], "sphere": sphere, "event": entry["event"], "underwater": underwater(entry)}));
        let label = if item.starts_with("Soul (") { crate::catalog::souls::soul_label(item) } else { item.clone() };
        spoiler.push(json!({"id": gid, "location": name, "item": label, "ap_item": item, "actor": actor, "before": entry["before"],
            "source": source, "sphere": sphere, "ap_locations": entry["ap"]}));
    }
    let location_names: HashMap<String, String> = spoiler.iter().map(|r| (gs(r, "id").to_string(), gs(r, "location").to_string())).collect();
    let soul_items: HashSet<&String> = c.souls.items.iter().collect();
    let mut playthrough = vec![];
    for (index, sphere) in spheres.iter().enumerate() {
        let mut names = vec![];
        for location in sphere {
            if let Some(gid) = location.strip_prefix("Remake|") {
                if let Some(item) = placed.get(gid).filter(|i| !i.is_empty()) {
                    if c.logic.referenced.contains(item) || soul_items.contains(item) || c.logic.bundles.contains_key(item) {
                        names.push(format!("{} : {item}", location_names.get(gid).cloned().unwrap_or_else(|| gid.to_string())));
                    }
                }
            }
        }
        if !names.is_empty() { names.sort(); playthrough.push(json!({"sphere": index, "items": names})); }
    }
    let checks = tracker_checks(c.data, &c.matches, &c.shuffled);
    let mut coverage = rw::coverage_summary(&c.matches);
    coverage["shuffled"] = json!(c.shuffled.len());
    coverage["in_logic"] = json!(c.shuffled.iter().filter(|g| gs(&c.matches[*g], "kind") != "junk").count());
    coverage["souls"] = json!(c.souls.items.len());
    coverage["soul_enemies"] = json!(c.souls.edits.len());
    coverage["soul_doors"] = json!(c.souls.door_edits.len());
    Ok(json!({"placements": placements, "checks": checks, "spoiler": spoiler, "playthrough": playthrough,
        "progressive": progressive_v, "souls": c.souls.to_value(), "matches": Value::Object(c.matches.iter().map(|(k, v)| (k.clone(), v.clone())).collect()),
        "unmatched_ap": c.unmatched_ap, "attempts": attempts, "coverage": coverage, "options": c.options,
        "tracking_logic": tracking_logic(c)}))
}

/// The rules of this seed, for the tracker.
fn tracking_logic(c: &FillContext) -> Value {
    let exits: Vec<Value> = c.souls.exit_requirements.iter().map(|((a, b), items)| json!([a, b, items.iter().collect::<Vec<_>>()])).collect();
    let mut locs: Vec<(&String, &BTreeSet<String>)> = c.logic.extra_location_requirements.iter().collect();
    locs.sort();
    let locations: Map<String, Value> = locs.into_iter().map(|(k, v)| (k.clone(), json!(v.iter().collect::<Vec<_>>()))).collect();
    let virtual_: Map<String, Value> = c.logic.virtual_.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    let tracking = c.logic.settings.clone();
    json!({"settings": tracking, "exits": exits, "locations": locations, "virtual": virtual_})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn child_trade_has_its_own_choice() {
        let check = |source: &str, ap: &str| json!({"source": source, "ap": [ap], "folder": "Npc", "kind": "exact"});
        let (egg, letter, saria, frogs) = (check("npc", "HC Malon Egg"), check("quest", "HC Zeldas Letter"), check("quest", "LW Gift from Saria"), check("npc", "LH Child Fishing"));
        let scope = |trade: &str, npc: bool, quest: bool| {
            let mut o = rando_options::defaults();
            for (k, v) in [("shuffle_child_trade", json!(trade)), ("shuffle_npc_gifts", json!(npc)), ("shuffle_quest_rewards", json!(quest))] { o.insert(k.into(), v); }
            let s = enabled_sources(&o);
            [&egg, &letter, &saria, &frogs].map(|e| source_in_scope(e, &s) && !kept_for_child_trade(e, &o))
        };
        assert_eq!(scope("shuffle", false, false), [true, true, false, false]);
        assert_eq!(scope("vanilla", true, true), [false, false, true, true]);
        assert_eq!(scope("shuffle", true, true), [true; 4]);
    }
}
