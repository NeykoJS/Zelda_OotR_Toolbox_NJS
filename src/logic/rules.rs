//! Glitchless logic engine of the remake world (port of logic/rules.py).
//!
//! The rule language is the OoTR/AP Python-like expression language. Helpers are expanded as
//! macros, setting names are folded to constants and the result is compiled to a small rule tree
//! evaluated against a search state.
use super::engine::Engine;
use super::world::World;
use crate::logic::rando_options;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

pub const TRIALS: [&str; 6] = ["Forest", "Fire", "Water", "Shadow", "Spirit", "Light"];
pub const STONES: [&str; 3] = ["Kokiri Emerald", "Goron Ruby", "Zora Sapphire"];
pub const MEDALLIONS: [&str; 6] = ["Forest Medallion", "Fire Medallion", "Water Medallion", "Shadow Medallion", "Spirit Medallion", "Light Medallion"];

/// Values of the AP options that describe the unmodified remake.
pub fn ap_vanilla_settings() -> Map<String, Value> {
    let mut m: Map<String, Value> = serde_json::from_str(r#"{
        "logic_rules": "glitchless", "open_forest": "closed", "open_kakariko": "closed",
        "open_door_of_time": false, "spiritual_stones": null, "zora_fountain": "closed", "gerudo_fortress": "normal",
        "door_of_time_requirement": null,
        "open_gerudo_valley_bridge": false,
        "bridge": "vanilla", "bridge_stones": 3, "bridge_medallions": 6, "bridge_rewards": 9,
        "bridge_tokens": 100, "bridge_hearts": 20, "trials": 6,
        "lacs_condition": "vanilla", "lacs_stones": 3, "lacs_medallions": 6, "lacs_rewards": 9,
        "lacs_tokens": 100, "lacs_hearts": 20, "shuffle_ganon_bosskey": "vanilla",
        "ganon_bosskey_stones": 3, "ganon_bosskey_medallions": 6, "ganon_bosskey_rewards": 9,
        "ganon_bosskey_tokens": 100, "ganon_bosskey_hearts": 20, "triforce_goal_per_world": 20,
        "starting_age": "child", "bombchus_in_logic": false, "damage_multiplier": "normal",
        "deadly_bonks": "normal", "dungeon_shortcuts": [], "entrance_shuffle": false,
        "shuffle_dungeon_entrances": false, "shuffle_interior_entrances": false,
        "shuffle_overworld_entrances": false, "warp_songs": false, "plant_beans": false,
        "free_scarecrow": false, "big_poe_count": 10, "chicken_count": 7,
        "complete_mask_quest": false, "disable_trade_revert": false, "fix_broken_drops": false,
        "hints": "none", "keysanity": false, "shuffle_scrubs": "off", "shuffle_pots": "off",
        "shuffle_child_trade": "vanilla", "blue_fire_arrows": false, "had_night_start": false,
        "shuffle_master_sword": false, "shuffle_gerudo_card": false, "skip_child_zelda": false
    }"#).unwrap();
    // Same key order as Python's dict literal (placeholders above keep their position).
    m.insert("spiritual_stones".into(), rando_options::unrecorded("spiritual_stones").cloned().unwrap_or(Value::Null));
    m.insert("door_of_time_requirement".into(), rando_options::unrecorded("door_of_time_requirement").cloned().unwrap_or(Value::Null));
    m
}

/// Zelda's escape rules by value of `spiritual_stones`.
fn escape_rules(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "song" => &[("HF Ocarina of Time Item", "is_child"), ("Song from Ocarina of Time", "is_child")],
        "all" => &[("HF Ocarina of Time Item", "is_child and has_all_stones"),
                   ("Song from Ocarina of Time", "is_child and has_all_stones and 'Met Zelda'")],
        "vanilla" => &[("HF Ocarina of Time Item", "is_child and Goron_Ruby and Zora_Sapphire and 'Met Zelda'"),
                       ("Song from Ocarina of Time", "is_child and Goron_Ruby and Zora_Sapphire and 'Met Zelda'")],
        _ => &[],
    }
}

const SHOP_WALLET1: &[&str] = &["Buy Arrows (50)", "Buy Fish", "Buy Goron Tunic", "Buy Bombchu (20)", "Buy Bombs (30)"];
const SHOP_WALLET2: &[&str] = &["Buy Zora Tunic", "Buy Blue Fire"];
const SHOP_ADULT: &[&str] = &["Buy Goron Tunic", "Buy Zora Tunic"];
const SHOP_BOTTLE: &[&str] = &["Buy Blue Fire", "Buy Blue Potion", "Buy Bottle Bug", "Buy Fish", "Buy Green Potion", "Buy Poe",
    "Buy Red Potion [30]", "Buy Red Potion [40]", "Buy Red Potion [50]", "Buy Fairy's Spirit",
    "Buy Red Potion for 30 Rupees", "Buy Red Potion for 40 Rupees", "Buy Red Potion for 50 Rupees"];
const SHOP_BOMBCHU: &[&str] = &["Buy Bombchu (10)", "Buy Bombchu (20)", "Buy Bombchu (5)"];
pub const LOGIC_BOTTLES: &[&str] = &["Bottle", "Bottle with Milk", "Bottle with Red Potion", "Bottle with Green Potion",
    "Bottle with Blue Potion", "Bottle with Fairy", "Bottle with Fish", "Bottle with Blue Fire",
    "Bottle with Bugs", "Bottle with Poe", "Deliver Letter", "Sell Big Poe"];

/// AP `set_shop_rules` requirement for a location selling `item`.
pub fn shop_rule(item: Option<&str>) -> Option<String> {
    let item = item?;
    let mut parts = vec![];
    if SHOP_WALLET1.contains(&item) { parts.push("Progressive_Wallet"); }
    else if SHOP_WALLET2.contains(&item) { parts.push("(Progressive_Wallet, 2)"); }
    if SHOP_ADULT.contains(&item) { parts.push("is_adult"); }
    if SHOP_BOTTLE.contains(&item) { parts.push("has_bottle"); }
    if SHOP_BOMBCHU.contains(&item) { parts.push("found_bombchus"); }
    if parts.is_empty() { None } else { Some(parts.join(" and ")) }
}

pub fn escape_name(name: &str) -> String {
    name.replace(' ', "_").chars().filter(|c| !matches!(c, '\'' | '(' | ')' | '[' | ']' | '-')).collect()
}

pub fn age_member(age: &str, location: &str) -> String {
    format!("{}{}", if age == "child" { "Child|" } else { "Adult|" }, location)
}

/// `(age, AP location)` of a virtual location member; age None: either age.
pub fn split_age_member(member: &str) -> (Option<&'static str>, &str) {
    if let Some(rest) = member.strip_prefix("Child|") { return (Some("child"), rest); }
    if let Some(rest) = member.strip_prefix("Adult|") { return (Some("adult"), rest); }
    (None, member)
}

// ------------------------------------------------------------------ expressions

#[derive(Clone, Debug, PartialEq)]
pub enum CmpOp { Eq, NotEq, In, NotIn, Lt, Gt, LtE, GtE }

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Not(Box<Expr>),
    Compare(Box<Expr>, CmpOp, Box<Expr>),
    Name(String),
    Const(Value),
    Tuple(Box<Expr>, Box<Expr>),
    Subscript(Box<Expr>, String),
    Call(String, Vec<Expr>),
}

impl Expr {
    /// Text close to Python's `ast.unparse` (for messages and the `here()` bean test).
    pub fn unparse(&self) -> String {
        match self {
            Expr::And(v) => v.iter().map(|e| e.unparse()).collect::<Vec<_>>().join(" and "),
            Expr::Or(v) => v.iter().map(|e| e.unparse()).collect::<Vec<_>>().join(" or "),
            Expr::Not(e) => format!("not {}", e.unparse()),
            Expr::Compare(a, op, b) => format!("{} {} {}", a.unparse(), match op { CmpOp::Eq => "==", CmpOp::NotEq => "!=", CmpOp::In => "in", CmpOp::NotIn => "not in", CmpOp::Lt => "<", CmpOp::Gt => ">", CmpOp::LtE => "<=", CmpOp::GtE => ">=" }, b.unparse()),
            Expr::Name(n) => n.clone(),
            Expr::Const(v) => rando_options::py_repr(v),
            Expr::Tuple(a, b) => format!("({}, {})", a.unparse(), b.unparse()),
            Expr::Subscript(a, k) => format!("{}[{}]", a.unparse(), k),
            Expr::Call(n, args) => format!("{}({})", n, args.iter().map(|e| e.unparse()).collect::<Vec<_>>().join(", ")),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok { Name(String), Str(String), Int(i64), LParen, RParen, LBrack, RBrack, Comma, Op(String) }

fn tokenize(text: &str) -> Result<Vec<Tok>> {
    let c: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut out = vec![];
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() { i += 1; continue; }
        if ch.is_alphabetic() || ch == '_' {
            let s = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') { i += 1; }
            out.push(Tok::Name(c[s..i].iter().collect()));
            continue;
        }
        if ch.is_ascii_digit() {
            let s = i;
            while i < c.len() && c[i].is_ascii_digit() { i += 1; }
            out.push(Tok::Int(c[s..i].iter().collect::<String>().parse()?));
            continue;
        }
        if ch == '\'' || ch == '"' {
            let q = ch;
            i += 1;
            let mut s = String::new();
            while i < c.len() && c[i] != q {
                if c[i] == '\\' && i + 1 < c.len() { i += 1; }
                s.push(c[i]);
                i += 1;
            }
            if i >= c.len() { bail!("Generated rule does not parse: unterminated string"); }
            i += 1;
            out.push(Tok::Str(s));
            continue;
        }
        match ch {
            '(' => out.push(Tok::LParen), ')' => out.push(Tok::RParen), '[' => out.push(Tok::LBrack), ']' => out.push(Tok::RBrack),
            ',' => out.push(Tok::Comma),
            '=' | '!' | '<' | '>' => {
                if i + 1 < c.len() && c[i + 1] == '=' { out.push(Tok::Op(format!("{ch}="))); i += 1; }
                else if ch == '<' || ch == '>' { out.push(Tok::Op(ch.to_string())); }
                else { bail!("Rule does not parse near '{ch}'"); }
            }
            _ => bail!("Rule does not parse near '{ch}'"),
        }
        i += 1;
    }
    Ok(out)
}

struct Parser { toks: Vec<Tok>, pos: usize }

impl Parser {
    fn peek(&self) -> Option<&Tok> { self.toks.get(self.pos) }
    fn next(&mut self) -> Option<Tok> { let t = self.toks.get(self.pos).cloned(); self.pos += 1; t }
    fn is_kw(&self, kw: &str) -> bool { matches!(self.peek(), Some(Tok::Name(n)) if n == kw) }
    fn expect(&mut self, t: Tok) -> Result<()> {
        match self.next() { Some(x) if x == t => Ok(()), other => bail!("Rule does not parse: expected {t:?}, got {other:?}") }
    }
    fn or(&mut self) -> Result<Expr> {
        let mut v = vec![self.and()?];
        while self.is_kw("or") { self.pos += 1; v.push(self.and()?); }
        Ok(if v.len() == 1 { v.pop().unwrap() } else { Expr::Or(v) })
    }
    fn and(&mut self) -> Result<Expr> {
        let mut v = vec![self.not()?];
        while self.is_kw("and") { self.pos += 1; v.push(self.not()?); }
        Ok(if v.len() == 1 { v.pop().unwrap() } else { Expr::And(v) })
    }
    fn not(&mut self) -> Result<Expr> {
        if self.is_kw("not") { self.pos += 1; return Ok(Expr::Not(Box::new(self.not()?))); }
        self.compare()
    }
    fn compare(&mut self) -> Result<Expr> {
        let left = self.atom()?;
        let op = match self.peek() {
            Some(Tok::Op(o)) => Some(match o.as_str() { "==" => CmpOp::Eq, "!=" => CmpOp::NotEq, "<" => CmpOp::Lt, ">" => CmpOp::Gt, "<=" => CmpOp::LtE, ">=" => CmpOp::GtE, _ => bail!("bad operator") }),
            Some(Tok::Name(n)) if n == "in" => Some(CmpOp::In),
            Some(Tok::Name(n)) if n == "not" && matches!(self.toks.get(self.pos + 1), Some(Tok::Name(m)) if m == "in") => { self.pos += 1; Some(CmpOp::NotIn) }
            _ => None,
        };
        match op {
            None => Ok(left),
            Some(op) => {
                self.pos += 1;
                let right = self.atom()?;
                if matches!(self.peek(), Some(Tok::Op(_))) { bail!("Chained rule comparisons are not supported."); }
                Ok(Expr::Compare(Box::new(left), op, Box::new(right)))
            }
        }
    }
    fn atom(&mut self) -> Result<Expr> {
        let mut e = match self.next() {
            Some(Tok::Name(n)) => match n.as_str() {
                "True" => Expr::Const(Value::Bool(true)),
                "False" => Expr::Const(Value::Bool(false)),
                "None" => Expr::Const(Value::Null),
                _ => {
                    if matches!(self.peek(), Some(Tok::LParen)) {
                        self.pos += 1;
                        let mut args = vec![];
                        if !matches!(self.peek(), Some(Tok::RParen)) {
                            loop {
                                args.push(self.or()?);
                                if matches!(self.peek(), Some(Tok::Comma)) { self.pos += 1; continue; }
                                break;
                            }
                        }
                        self.expect(Tok::RParen)?;
                        Expr::Call(n, args)
                    } else { Expr::Name(n) }
                }
            },
            Some(Tok::Str(s)) => Expr::Const(Value::String(s)),
            Some(Tok::Int(i)) => Expr::Const(Value::from(i)),
            Some(Tok::LParen) => {
                let first = self.or()?;
                if matches!(self.peek(), Some(Tok::Comma)) {
                    self.pos += 1;
                    let second = self.or()?;
                    if matches!(self.peek(), Some(Tok::Comma)) { self.pos += 1; }
                    self.expect(Tok::RParen)?;
                    Expr::Tuple(Box::new(first), Box::new(second))
                } else { self.expect(Tok::RParen)?; first }
            }
            other => bail!("Rule does not parse near {other:?}"),
        };
        while matches!(self.peek(), Some(Tok::LBrack)) {
            self.pos += 1;
            let key = match self.next() { Some(Tok::Name(n)) => n, _ => bail!("Unsupported rule indexing.") };
            self.expect(Tok::RBrack)?;
            e = Expr::Subscript(Box::new(e), key);
        }
        Ok(e)
    }
}

/// Parse a rule (whitespace folded, like `' '.join(text.split())`).
pub fn parse(text: &str) -> Result<Expr> {
    let folded = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut p = Parser { toks: tokenize(&folded)?, pos: 0 };
    let e = p.or()?;
    if p.pos != p.toks.len() { bail!("Rule does not parse: trailing {:?}", p.peek()); }
    Ok(e)
}

// ------------------------------------------------------------------ compiled rules

#[derive(Clone, Debug)]
pub enum Rule {
    Const(bool),
    Has(Arc<str>, i64),
    And(Vec<Rule>),
    Or(Vec<Rule>),
    Not(Box<Rule>),
    HasBottle,
    /// `s.tod[a] or (Ocarina and Suns Song)`
    Time,
    /// Ocarina and Suns Song only (night skulltulas)
    SunsSong,
    Age(&'static str),
    Rewards(&'static [&'static str], i64),
    Hearts(i64),
    Beans,
    At(Arc<str>, Box<Rule>),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Age { Child, Adult }
impl Age {
    pub const BOTH: [Age; 2] = [Age::Child, Age::Adult];
    pub fn idx(self) -> usize { self as usize }
    pub fn name(self) -> &'static str { match self { Age::Child => "child", Age::Adult => "adult" } }
    pub fn from(name: &str) -> Option<Age> { match name { "child" => Some(Age::Child), "adult" => Some(Age::Adult), _ => None } }
}

#[derive(Clone)]
pub struct State {
    pub counts: HashMap<String, i64>,
    pub reached: [BTreeSet<String>; 2],
    pub tod: [bool; 2],
}

impl State {
    pub fn count(&self, item: &str) -> i64 { self.counts.get(item).copied().unwrap_or(0) }
    pub fn has(&self, item: &str, n: i64) -> bool { self.count(item) >= n }
}

const STONES_AND_MEDALLIONS: [&str; 9] = ["Kokiri Emerald", "Goron Ruby", "Zora Sapphire", "Forest Medallion", "Fire Medallion",
    "Water Medallion", "Shadow Medallion", "Spirit Medallion", "Light Medallion"];

pub struct CompiledRegion {
    pub exits: Vec<(String, Rule)>,
    pub locations: Vec<(String, Rule)>,
    pub events: Vec<(String, Rule)>,
}

/// Trial entered by the exit `region -> target` ("Forest"...).
pub fn medallion_trial(region: &str, target: &str) -> Option<&'static str> {
    if region != "Ganons Castle Lobby" { return None; }
    crate::patching::ganon_trials::DOORS.iter().map(|d| d.0).find(|t| target == format!("Ganons Castle {t} Trial"))
}

/// Compiled AP world. `extra_exit_requirements` gates region entries.
pub struct Logic {
    pub data: &'static World,
    pub settings: Map<String, Value>,
    helpers: HashMap<String, (Vec<String>, Expr)>,
    cache: HashMap<String, Expr>,
    compiled: HashMap<(String, Option<String>, bool), (Rule, BTreeSet<String>)>,
    pub names: HashMap<String, String>,
    pub bottles: Vec<String>,
    pub time_regions: HashSet<String>,
    pub regions: BTreeMap<String, CompiledRegion>,
    region_names: HashSet<String>,
    pub region_dungeon: HashMap<String, Option<String>>,
    pub extra_exit_requirements: HashMap<(String, String), BTreeSet<String>>,
    pub extra_location_requirements: HashMap<String, BTreeSet<String>>,
    pub location_region: indexmap_like::OrderedMap,
    pub location_rules: HashMap<String, Vec<(String, Rule)>>,
    /// Virtual locations: name → members (AP locations, `Child|`/`Adult|` members, `Souls|` guards).
    pub virtual_: Watched<indexmap::IndexMap<String, Vec<String>>>,
    /// item → (item it stands for, count): a key ring counts as all its keys.
    pub bundles: Watched<HashMap<String, (String, i64)>>,
    pub referenced: BTreeSet<String>,
    region: Option<String>,
    night_needs_song: bool,
    /// The search over numbers, compiled for the present `virtual_` and `bundles`.
    engine: parking_lot::Mutex<Option<(u64, u64, Option<Arc<Engine>>)>>,
}

/// A value that counts the times it was opened for writing: what was compiled from it knows when it is out of date.
#[derive(Default)]
pub struct Watched<T> { value: T, changes: u64 }
impl<T> Watched<T> { pub fn changes(&self) -> u64 { self.changes } }
impl<T> std::ops::Deref for Watched<T> { type Target = T; fn deref(&self) -> &T { &self.value } }
impl<T> std::ops::DerefMut for Watched<T> { fn deref_mut(&mut self) -> &mut T { self.changes += 1; &mut self.value } }

/// Insertion-ordered set of location → first region (Python dict `setdefault`).
pub mod indexmap_like {
    use std::collections::HashMap;
    #[derive(Default)]
    pub struct OrderedMap { pub keys: Vec<String>, pub map: HashMap<String, String> }
    impl OrderedMap {
        pub fn setdefault(&mut self, k: &str, v: &str) {
            if !self.map.contains_key(k) { self.keys.push(k.to_string()); self.map.insert(k.to_string(), v.to_string()); }
        }
        pub fn get(&self, k: &str) -> Option<&String> { self.map.get(k) }
        pub fn contains(&self, k: &str) -> bool { self.map.contains_key(k) }
    }
}

fn py_truthy_cmp(a: &Value, op: &CmpOp, b: &Value) -> Result<bool> {
    use rando_options::py_eq;
    let num = |v: &Value| -> Option<f64> { match v { Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }), Value::Number(n) => n.as_f64(), _ => None } };
    let contains = |a: &Value, b: &Value| -> Result<bool> {
        Ok(match b {
            Value::Array(items) => items.iter().any(|x| py_eq(x, a)),
            Value::Object(m) => a.as_str().map(|k| m.contains_key(k)).unwrap_or(false),
            Value::String(s) => match a { Value::String(x) => s.contains(x.as_str()), _ => bail!("'in <string>' requires string as left operand") },
            _ => bail!("argument of type is not iterable"),
        })
    };
    let order = |f: fn(f64, f64) -> bool| -> Result<bool> {
        match (num(a), num(b)) {
            (Some(x), Some(y)) => Ok(f(x, y)),
            _ => match (a, b) {
                (Value::String(x), Value::String(y)) => Ok(f(x.cmp(y) as i32 as f64, 0.0)),
                _ => bail!("Unresolved rule comparison"),
            },
        }
    };
    match op {
        CmpOp::Eq => Ok(py_eq(a, b)),
        CmpOp::NotEq => Ok(!py_eq(a, b)),
        CmpOp::In => contains(a, b),
        CmpOp::NotIn => Ok(!contains(a, b)?),
        CmpOp::Lt => order(|x, y| x < y),
        CmpOp::Gt => order(|x, y| x > y),
        CmpOp::LtE => order(|x, y| x <= y),
        CmpOp::GtE => order(|x, y| x >= y),
    }
}

fn mentions(e: &Expr, needle: &str) -> bool { e.unparse().contains(needle) }

impl Logic {
    pub fn new(data: &'static World, settings: Option<&Map<String, Value>>,
               extra_exit_requirements: HashMap<(String, String), BTreeSet<String>>,
               extra_location_requirements: HashMap<String, BTreeSet<String>>) -> Result<Logic> {
        let mut s = ap_vanilla_settings();
        if let Some(extra) = settings { for (k, v) in extra { s.insert(k.clone(), v.clone()); } }
        let trials = s.get("trials").and_then(|v| v.as_i64().or_else(|| v.as_bool().map(|b| b as i64))).unwrap_or(6);
        let skipped: Map<String, Value> = TRIALS.iter().enumerate().map(|(i, n)| (n.to_string(), Value::Bool(i as i64 >= trials))).collect();
        s.insert("skipped_trials".into(), Value::Object(skipped));
        let mut logic = Logic {
            data, settings: s, helpers: HashMap::new(), cache: HashMap::new(), compiled: HashMap::new(),
            names: HashMap::new(), bottles: vec![], time_regions: HashSet::new(), regions: BTreeMap::new(),
            region_names: HashSet::new(), region_dungeon: HashMap::new(),
            extra_exit_requirements, extra_location_requirements,
            location_region: Default::default(), location_rules: HashMap::new(), virtual_: Default::default(),
            bundles: Default::default(), referenced: BTreeSet::new(), region: None, night_needs_song: false, engine: Default::default(),
        };
        // The remake layer comes with the world: the generator's, or the tracker's newer one.
        let none = Map::new();
        let section = |n: &str| data.remake.get(n).and_then(|v| v.as_object()).unwrap_or(&none);
        let (exit_rules, location_rules, region_moves) = (section("exit_rules"), section("location_rules"), section("location_regions"));
        let region_move = |l: &str| region_moves.get(l).and_then(|v| Some((v[0].as_str()?, v[1].as_str()?)));
        let head = regex::Regex::new(r"^(\w+)(?:\((\w+(?:,\s*\w+)*)\))?$").unwrap();
        for (key, body) in &data.helpers {
            let m = head.captures(key).ok_or_else(|| anyhow!("Bad helper name: {key}"))?;
            let params: Vec<String> = m.get(2).map(|g| g.as_str().split(',').map(|p| p.trim().to_string()).collect()).unwrap_or_default();
            logic.helpers.insert(m[1].to_string(), (params, parse(body.as_str().unwrap_or(""))?));
        }
        // Comfort of a seed, for its tracker only: seeds are made without counting on it.
        let on = |k: &str| logic.settings.get(k) == Some(&Value::Bool(true));
        let (epona, pierre) = (on("free_epona"), on("free_scarecrow"));
        let mut own = vec![];
        if epona { own.push(("can_ride_epona", "is_adult and can_play(Eponas_Song)")); }
        if pierre { own.extend([("Scarecrow", "Progressive_Hookshot and Ocarina"), ("Distant_Scarecrow", "(Progressive_Hookshot, 2) and Ocarina")]); }
        for (name, body) in own { logic.helpers.insert(name.into(), (vec![], parse(body)?)); }
        let mut names: HashMap<String, String> = HashMap::new();
        for item in data.item_table.keys() { names.insert(escape_name(item), item.clone()); }
        // Remake-only events ({region: {event: rule}}).
        let mut remake_events: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        if let Some(Value::Object(ev)) = data.remake.get("events") {
            for (region, events) in ev {
                let list = events.as_object().map(|m| m.iter().map(|(e, r)| (e.clone(), r.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
                remake_events.insert(region.clone(), list);
            }
        }
        for region in ["Phantom Ganon Boss Room", "Twinrova Boss Room"] {
            if let Some(list) = remake_events.get_mut(region) {
                for (_, rule) in list.iter_mut() {
                    *rule = format!("({rule}) and (not shuffle_master_sword or has_adult_sword or can_use(Kokiri_Sword))");
                }
            }
        }
        if let Some(list) = remake_events.get_mut("Bongo Bongo Boss Room") {
            for (_, rule) in list.iter_mut() { *rule = rule.replace("is_adult", "has_adult_sword").replace("Kokiri_Sword", "can_use(Kokiri_Sword)"); }
        }
        let mut events: BTreeSet<String> = BTreeSet::new();
        for region in &data.regions {
            if let Some(Value::Object(ev)) = region.get("events") { events.extend(ev.keys().cloned()); }
        }
        for list in remake_events.values() { events.extend(list.iter().map(|(e, _)| e.clone())); }
        for event in &events { names.entry(escape_name(event)).or_insert_with(|| event.clone()); }
        logic.names = names;
        logic.bottles = LOGIC_BOTTLES.iter().filter(|b| data.item_table.contains_key(**b) || events.contains(**b)).map(|b| b.to_string()).collect();
        let rname = |r: &Value| r["region_name"].as_str().unwrap_or("").to_string();
        for region in &data.regions {
            let name = rname(region);
            logic.region_dungeon.insert(name.clone(), region.get("dungeon").and_then(|v| v.as_str()).map(String::from));
            if region.get("time_passes").map(crate::randomizer::save_patch::truthy).unwrap_or(false) { logic.time_regions.insert(name.clone()); }
            logic.region_names.insert(name);
        }
        // Locations the remake moves to another region: {target region: [(location, rule)]}.
        let mut moved: HashMap<String, Vec<(String, String)>> = HashMap::new();
        for region in &data.regions {
            if let Some(Value::Object(locs)) = region.get("locations") {
                for (location, rule) in locs {
                    if let Some((source, target)) = region_move(location) {
                        if source == rname(region) {
                            let list = moved.entry(target.to_string()).or_default();
                            match list.iter_mut().find(|(l, _)| l == location) { Some(e) => e.1 = rule.as_str().unwrap_or("").into(), None => list.push((location.clone(), rule.as_str().unwrap_or("").into())) }
                        }
                    }
                }
            }
        }
        let escape = rando_options::escape_requirement(&logic.settings);
        let escape = escape.as_str().unwrap_or("").to_string();
        let no_night = logic.settings.get("logic_no_night_tokens_without_suns_song").map(crate::randomizer::save_patch::truthy).unwrap_or(false);
        let trials_locked = logic.settings.get("medallion_locked_trials").map(crate::randomizer::save_patch::truthy).unwrap_or(false);
        for region in &data.regions {
            let name = rname(region);
            logic.region = Some(name.clone());
            let mut compiled = CompiledRegion { exits: vec![], locations: vec![], events: vec![] };
            if let Some(Value::Object(exits)) = region.get("exits") {
                for (target, rule) in exits {
                    let mut rule = exit_rules.get(&format!("{name} -> {target}")).and_then(|v| v.as_str()).unwrap_or(rule.as_str().unwrap_or("")).to_string();
                    // Seen in the game's files (25 Dec 2026): the ice before the adult's shop is scenery, no fire melts it.
                    // It goes once the Water Temple is done: no Zora Tunic to buy before. Same rule in rules.py of the apworld.
                    if name == "Zoras Domain" && target == "ZD Shop" { rule = "is_child or 'Water Temple Clear'".into(); }
                    if name == "Temple of Time" && target == "Beyond Door of Time" {
                        let req = logic.settings.get("door_of_time_requirement").and_then(|v| v.as_str()).unwrap_or("");
                        let stones = match req { "all" => "has_all_stones", "vanilla" => "Goron_Ruby and Zora_Sapphire", "song" => "True", other => bail!("door_of_time_requirement: {other}") };
                        rule = format!("open_door_of_time or (can_play(Song_of_Time) and ({stones}))");
                    }
                    if let (Some(trial), true) = (medallion_trial(&name, target), trials_locked) {
                        // Medallion locked trials: the trial door opens with its medallion only.
                        rule = format!("({rule}) and {trial}_Medallion");
                    }
                    let extra = logic.extra_exit_requirements.get(&(name.clone(), target.clone())).cloned();
                    let r = logic.compile(&rule, extra.as_ref())?;
                    compiled.exits.push((target.clone(), r));
                }
            }
            // own locations (not moved away), then the ones moved here (Python dict(own, **moved)).
            let mut locs: Vec<(String, String)> = vec![];
            if let Some(Value::Object(l)) = region.get("locations") {
                for (location, rule) in l {
                    if region_move(location).map(|(s, _)| s) != Some(name.as_str()) {
                        locs.push((location.clone(), rule.as_str().unwrap_or("").into()));
                    }
                }
            }
            for (location, rule) in moved.get(&name).cloned().unwrap_or_default() {
                match locs.iter_mut().find(|(l, _)| *l == location) { Some(e) => e.1 = rule, None => locs.push((location, rule)) }
            }
            for (location, mut rule) in locs {
                if location == "ToT Master Sword" {
                    if let Some(r) = location_rules.get("Master Sword Pedestal").and_then(|v| v.as_str()) { rule = r.to_string(); }
                }
                if let Some(r) = location_rules.get(&location).and_then(|v| v.as_str()) { rule = r.to_string(); }
                if let Some((_, r)) = escape_rules(&escape).iter().find(|(l, _)| *l == location) { rule = r.to_string(); }
                if let Some(extra) = shop_rule(data.vanilla_item(&location).as_deref()) { rule = format!("({rule}) and ({extra})"); }
                logic.night_needs_song = no_night && data.location_type(&location).as_deref() == Some("GS Token");
                let extra = logic.extra_location_requirements.get(&location).cloned();
                let r = logic.compile(&rule, extra.as_ref())?;
                logic.night_needs_song = false;
                compiled.locations.push((location.clone(), r.clone()));
                logic.location_region.setdefault(&location, &name);
                logic.location_rules.entry(location).or_default().push((name.clone(), r));
            }
            let mut evs: Vec<(String, String)> = vec![];
            if let Some(Value::Object(e)) = region.get("events") { for (k, v) in e { evs.push((k.clone(), v.as_str().unwrap_or("").into())); } }
            for (k, v) in remake_events.get(&name).cloned().unwrap_or_default() {
                match evs.iter_mut().find(|(e, _)| *e == k) { Some(x) => x.1 = v, None => evs.push((k, v)) }
            }
            for (event, rule) in evs {
                let r = logic.compile(&rule, None)?;
                compiled.events.push((event, r));
            }
            logic.regions.insert(name, compiled);
        }
        logic.region = None;
        let mut missing: BTreeSet<String> = logic.regions.values().flat_map(|r| r.exits.iter().map(|(t, _)| t.clone())).filter(|t| !logic.regions.contains_key(t)).collect();
        missing.extend(remake_events.keys().filter(|r| !logic.regions.contains_key(*r)).cloned());
        let known_exits: HashSet<String> = data.regions.iter().flat_map(|r| {
            let n = rname(r);
            r.get("exits").and_then(|e| e.as_object()).map(|e| e.keys().map(|t| format!("{n} -> {t}")).collect::<Vec<_>>()).unwrap_or_default()
        }).collect();
        missing.extend(exit_rules.keys().filter(|k| !known_exits.contains(*k)).cloned());
        if !missing.is_empty() { bail!("Unknown AP regions: {}", missing.into_iter().collect::<Vec<_>>().join(", ")); }
        Ok(logic)
    }

    fn setting(&self, name: &str) -> bool { self.settings.contains_key(name) }

    fn substitute(&self, node: &Expr, env: &HashMap<String, Expr>) -> Expr {
        fn sub(n: &Expr, env: &HashMap<String, Expr>) -> Expr {
            match n {
                Expr::Name(id) => env.get(id).cloned().unwrap_or_else(|| n.clone()),
                Expr::And(v) => Expr::And(v.iter().map(|e| sub(e, env)).collect()),
                Expr::Or(v) => Expr::Or(v.iter().map(|e| sub(e, env)).collect()),
                Expr::Not(e) => Expr::Not(Box::new(sub(e, env))),
                Expr::Compare(a, op, b) => Expr::Compare(Box::new(sub(a, env)), op.clone(), Box::new(sub(b, env))),
                Expr::Tuple(a, b) => Expr::Tuple(Box::new(sub(a, env)), Box::new(sub(b, env))),
                Expr::Subscript(a, k) => Expr::Subscript(Box::new(sub(a, env)), k.clone()),
                Expr::Call(f, args) => Expr::Call(f.clone(), args.iter().map(|e| sub(e, env)).collect()),
                Expr::Const(_) => n.clone(),
            }
        }
        fn fold(n: Expr, logic: &Logic) -> Expr {
            match n {
                Expr::Compare(a, op, b) => {
                    let a = fold(*a, logic);
                    let b = fold(*b, logic);
                    if let (Expr::Name(x), Expr::Name(y)) = (&a, &b) {
                        if !logic.setting(x) && !logic.setting(y) && matches!(op, CmpOp::Eq | CmpOp::NotEq) {
                            let same = x == y;
                            return Expr::Const(Value::Bool(if op == CmpOp::Eq { same } else { !same }));
                        }
                    }
                    Expr::Compare(Box::new(a), op, Box::new(b))
                }
                Expr::And(v) => Expr::And(v.into_iter().map(|e| fold(e, logic)).collect()),
                Expr::Or(v) => Expr::Or(v.into_iter().map(|e| fold(e, logic)).collect()),
                Expr::Not(e) => Expr::Not(Box::new(fold(*e, logic))),
                Expr::Tuple(a, b) => Expr::Tuple(Box::new(fold(*a, logic)), Box::new(fold(*b, logic))),
                Expr::Subscript(a, k) => Expr::Subscript(Box::new(fold(*a, logic)), k),
                Expr::Call(f, args) => Expr::Call(f, args.into_iter().map(|e| fold(e, logic)).collect()),
                other => other,
            }
        }
        fold(sub(node, env), self)
    }

    fn expand(&mut self, node: Expr, depth: u32) -> Result<Expr> {
        if depth > 60 { bail!("Rule expansion too deep."); }
        Ok(match node {
            Expr::And(v) => Expr::And(v.into_iter().map(|e| self.expand(e, depth)).collect::<Result<_>>()?),
            Expr::Or(v) => Expr::Or(v.into_iter().map(|e| self.expand(e, depth)).collect::<Result<_>>()?),
            Expr::Not(e) => Expr::Not(Box::new(self.expand(*e, depth)?)),
            Expr::Const(_) => node,
            Expr::Name(ref id) => {
                if let Some(body) = self.helpers.get(id).filter(|(p, _)| p.is_empty()).map(|(_, b)| b.clone()) {
                    {
                        let key = format!("alias|{id}");
                        if let Some(c) = self.cache.get(&key) { return Ok(c.clone()); }
                        let e = self.expand(body, depth + 1)?;
                        self.cache.insert(key, e.clone());
                        return Ok(e);
                    }
                }
                if let Some(v) = self.settings.get(id) { return Ok(Expr::Const(v.clone())); }
                if id.starts_with("logic_") {
                    let on = self.settings.get("logic_tricks").and_then(|v| v.as_array()).map(|a| a.iter().any(|x| x.as_str() == Some(id))).unwrap_or(false);
                    return Ok(Expr::Const(Value::Bool(on)));
                }
                if id == "True" || id == "False" { return Ok(Expr::Const(Value::Bool(id == "True"))); }
                node
            }
            Expr::Tuple(item, amount) => {
                let amount = self.expand(*amount, depth)?;
                let mut item = *item;
                if let Expr::Name(id) = &item {
                    if let Some((params, body)) = self.helpers.get(id) {
                        if params.is_empty() { if let Expr::Name(_) = body { item = body.clone(); } }
                    }
                }
                Expr::Tuple(Box::new(item), Box::new(amount))
            }
            Expr::Subscript(value, key) => {
                let value = self.expand(*value, depth)?;
                if let Expr::Const(Value::Object(m)) = &value {
                    return Ok(Expr::Const(m.get(&key).cloned().ok_or_else(|| anyhow!("KeyError: {key}"))?));
                }
                bail!("Unsupported rule indexing.")
            }
            Expr::Compare(left, op, right) => {
                let original = Expr::Compare(left.clone(), op.clone(), right.clone());
                let l = self.expand(*left, depth)?;
                let r = self.expand(*right, depth)?;
                if let (Expr::Const(a), Expr::Const(b)) = (&l, &r) {
                    return Ok(Expr::Const(Value::Bool(py_truthy_cmp(a, &op, b)?)));
                }
                bail!("Unresolved rule comparison: {}", original.unparse())
            }
            Expr::Call(name, args) => {
                if name == "here" {
                    let arg = args.into_iter().next().ok_or_else(|| anyhow!("here() needs an argument"))?;
                    if let Some(region) = self.region.clone() {
                        if mentions(&arg, "can_plant_bean") {
                            let inner = self.expand(arg, depth)?;
                            return Ok(Expr::Call("at".into(), vec![Expr::Const(Value::String(region)), inner]));
                        }
                    }
                    return self.expand(arg, depth);
                }
                if name == "at" {
                    let mut it = args.into_iter();
                    let region = it.next().ok_or_else(|| anyhow!("at() needs a region"))?;
                    let rule = it.next().ok_or_else(|| anyhow!("at() needs a rule"))?;
                    return Ok(Expr::Call(name, vec![region, self.expand(rule, depth)?]));
                }
                if name.starts_with("_oot_has_") {
                    let args = args.into_iter().map(|a| self.expand(a, depth)).collect::<Result<Vec<_>>>()?;
                    return Ok(Expr::Call(name, args));
                }
                if name == "region_has_shortcuts" { return Ok(Expr::Const(Value::Bool(false))); }
                if name == "at_night" { return Ok(Expr::Name(name)); }
                if let Some((params, body)) = self.helpers.get(&name).cloned() {
                    if params.len() != args.len() { bail!("Invalid rule call: {name}"); }
                    let key = format!("call|{name}|{}", args.iter().map(|a| format!("{a:?}")).collect::<Vec<_>>().join("|"));
                    if let Some(c) = self.cache.get(&key) { return Ok(c.clone()); }
                    let env: HashMap<String, Expr> = params.into_iter().zip(args).collect();
                    let substituted = self.substitute(&body, &env);
                    let e = self.expand(substituted, depth + 1)?;
                    self.cache.insert(key, e.clone());
                    return Ok(e);
                }
                bail!("Unknown rule function: {name}")
            }
        })
    }

    fn item(&self, name: &str, refs: &mut BTreeSet<String>) -> Result<String> {
        match self.names.get(name) {
            Some(item) => { refs.insert(item.clone()); Ok(item.clone()) }
            None => bail!("Unknown rule item or event: {name}"),
        }
    }

    fn code(&self, node: &Expr, refs: &mut BTreeSet<String>) -> Result<Rule> {
        Ok(match node {
            Expr::And(v) => Rule::And(v.iter().map(|e| self.code(e, refs)).collect::<Result<_>>()?),
            Expr::Or(v) => Rule::Or(v.iter().map(|e| self.code(e, refs)).collect::<Result<_>>()?),
            Expr::Not(e) => Rule::Not(Box::new(self.code(e, refs)?)),
            Expr::Const(Value::Bool(b)) => Rule::Const(*b),
            Expr::Const(Value::String(s)) => { refs.insert(s.clone()); Rule::Has(s.as_str().into(), 1) }
            Expr::Const(v) => bail!("Unexpected rule constant: {}", rando_options::py_repr(v)),
            Expr::Name(id) => match id.as_str() {
                "has_bottle" => { refs.extend(self.bottles.iter().cloned()); Rule::HasBottle }
                "at_night" | "at_day" | "at_dampe_time" => {
                    refs.insert("Ocarina".into()); refs.insert("Suns Song".into());
                    if id == "at_night" && self.night_needs_song { Rule::SunsSong } else { Rule::Time }
                }
                "_oot_has_beans" => { for b in ["Magic Bean", "Magic Bean Pack", "Buy Magic Bean"] { refs.insert(b.into()); } Rule::Beans }
                "current_spot_child_access" => Rule::Age("child"),
                "current_spot_adult_access" => Rule::Age("adult"),
                "current_spot_starting_age_access" => {
                    let a = self.settings.get("starting_age").and_then(|v| v.as_str()).unwrap_or("child");
                    match a { "adult" => Rule::Age("adult"), "child" => Rule::Age("child"), _ => Rule::Const(false) }
                }
                _ => Rule::Has(self.item(id, refs)?.into(), 1),
            },
            Expr::Tuple(item, amount) => {
                let n = match amount.as_ref() {
                    Expr::Const(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).unwrap_or(0),
                    Expr::Const(Value::Bool(b)) => *b as i64,
                    _ => bail!("Non-constant rule quantity."),
                };
                let name = match item.as_ref() {
                    Expr::Const(Value::String(s)) => s.clone(),
                    Expr::Name(id) => self.item(id, refs)?,
                    other => bail!("Cannot generate rule: {}", other.unparse()),
                };
                refs.insert(name.clone());
                Rule::Has(name.as_str().into(), n)
            }
            Expr::Call(name, args) => {
                if name == "at" {
                    let region = match args.first() { Some(Expr::Const(Value::String(s))) => s.clone(), _ => bail!("Unknown at() region") };
                    if !self.region_names.contains(&region) { bail!("Unknown at() region: {region}"); }
                    let inner = self.code(args.get(1).ok_or_else(|| anyhow!("at() needs a rule"))?, refs)?;
                    return Ok(Rule::At(region.as_str().into(), Box::new(inner)));
                }
                let amount = match args.first() {
                    Some(Expr::Const(Value::Number(n))) => n.as_i64().unwrap_or(0),
                    Some(Expr::Const(Value::Bool(b))) => *b as i64,
                    Some(_) => bail!("Cannot generate rule: {}", node.unparse()),
                    None => 0,
                };
                match name.as_str() {
                    "_oot_has_stones" => { refs.extend(STONES.iter().map(|s| s.to_string())); Rule::Rewards(&STONES, amount) }
                    "_oot_has_medallions" => { refs.extend(MEDALLIONS.iter().map(|s| s.to_string())); Rule::Rewards(&MEDALLIONS, amount) }
                    "_oot_has_dungeon_rewards" => { refs.extend(STONES_AND_MEDALLIONS.iter().map(|s| s.to_string())); Rule::Rewards(&STONES_AND_MEDALLIONS, amount) }
                    "_oot_has_hearts" => {
                        for h in ["Heart Container", "Piece of Heart", "Piece of Heart (Treasure Chest Game)"] { refs.insert(h.into()); }
                        Rule::Hearts(amount)
                    }
                    "_oot_has_beans" => Rule::Beans,
                    _ => bail!("Cannot generate rule: {}", node.unparse()),
                }
            }
            Expr::Compare(..) | Expr::Subscript(..) => bail!("Cannot generate rule: {}", node.unparse()),
        })
    }

    pub fn compile(&mut self, rule: &str, extra_items: Option<&BTreeSet<String>>) -> Result<Rule> {
        let key = (rule.to_string(), if rule.contains("here") { self.region.clone() } else { None }, self.night_needs_song);
        let (mut code, refs) = match self.compiled.get(&key) {
            Some(c) => c.clone(),
            None => {
                let folded = rule.split_whitespace().collect::<Vec<_>>().join(" ");
                let run = |logic: &mut Logic| -> Result<(Rule, BTreeSet<String>)> {
                    let e = logic.expand(parse(rule)?, 0)?;
                    let mut refs = BTreeSet::new();
                    let c = logic.code(&e, &mut refs)?;
                    Ok((c, refs))
                };
                let c = run(self).map_err(|e| anyhow!("{e} — rule: {}", folded.chars().take(200).collect::<String>()))?;
                self.compiled.insert(key, c.clone());
                c
            }
        };
        self.referenced.extend(refs);
        if let Some(extra) = extra_items.filter(|e| !e.is_empty()) {
            self.referenced.extend(extra.iter().cloned());
            let mut parts = vec![code];
            parts.extend(extra.iter().map(|i| Rule::Has(i.as_str().into(), 1)));
            code = Rule::And(parts);
        }
        Ok(code)
    }

    // ----------------------------------------------------------------- search
    pub fn new_state(&self, counts: HashMap<String, i64>) -> State {
        let mut counts = counts;
        let bundles: Vec<(String, (String, i64))> = self.bundles.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (item, (key, number)) in bundles {
            let n = counts.get(&item).copied().unwrap_or(0);
            if n != 0 { *counts.entry(key).or_insert(0) += number * n; }
        }
        State { counts, reached: [BTreeSet::new(), BTreeSet::new()], tod: [false, false] }
    }

    pub fn add(&self, state: &mut State, item: &str, count: i64) {
        *state.counts.entry(item.to_string()).or_insert(0) += count;
        if let Some((key, n)) = self.bundles.get(item) { *state.counts.entry(key.clone()).or_insert(0) += n * count; }
    }

    pub fn eval(&self, rule: &Rule, s: &State, age: Age) -> bool {
        match rule {
            Rule::Const(b) => *b,
            Rule::Has(item, n) => s.counts.get(&**item).copied().unwrap_or(0) >= *n,
            Rule::And(v) => v.iter().all(|r| self.eval(r, s, age)),
            Rule::Or(v) => v.iter().any(|r| self.eval(r, s, age)),
            Rule::Not(r) => !self.eval(r, s, age),
            Rule::HasBottle => self.bottles.iter().any(|b| s.count(b) != 0),
            Rule::Time => s.tod[age.idx()] || (s.has("Ocarina", 1) && s.has("Suns Song", 1)),
            Rule::SunsSong => s.has("Ocarina", 1) && s.has("Suns Song", 1),
            Rule::Age(a) => age.name() == *a,
            Rule::Rewards(names, n) => names.iter().filter(|x| s.count(x) != 0).count() as i64 >= *n,
            Rule::Hearts(n) => {
                let pieces = s.count("Piece of Heart") + s.count("Piece of Heart (Treasure Chest Game)");
                3 + s.count("Heart Container") + pieces.div_euclid(4) >= *n
            }
            Rule::Beans => s.has("Magic Bean", 1) || s.has("Magic Bean Pack", 1) || s.has("Buy Magic Bean", 1),
            Rule::At(region, inner) => Age::BOTH.iter().any(|a| s.reached[a.idx()].contains(&**region) && self.eval(inner, s, *a)),
        }
    }

    /// The search over numbers for the logic as it stands; None when its rules cannot be compiled to it.
    pub fn engine(&self) -> Option<Arc<Engine>> {
        let now = (self.virtual_.changes, self.bundles.changes);
        let mut kept = self.engine.lock();
        match &*kept {
            Some((v, b, e)) if (*v, *b) == now => e.clone(),
            _ => { let e = Engine::new(self).map(Arc::new); *kept = Some((now.0, now.1, e.clone())); e }
        }
    }

    /// Collect everything reachable. `placements` maps location → item (None: nothing).
    /// Returns (state, collected, spheres).
    pub fn sweep(&self, placements: &HashMap<String, Option<String>>, state: Option<State>, record_spheres: bool) -> (State, HashSet<String>, Vec<Vec<String>>) {
        let state = state.unwrap_or_else(|| self.new_state(HashMap::new()));
        let new = state.reached.iter().all(|r| r.is_empty()) && state.tod == [false, false];
        match self.engine().filter(|_| new) {
            Some(e) => e.sweep(placements, state),
            None => self.sweep_by_names(placements, Some(state), record_spheres),
        }
    }

    /// The same search straight from the rules: slow, the reference of the tests.
    pub fn sweep_by_names(&self, placements: &HashMap<String, Option<String>>, state: Option<State>, record_spheres: bool) -> (State, HashSet<String>, Vec<Vec<String>>) {
        let mut state = state.unwrap_or_else(|| self.new_state(HashMap::new()));
        let mut collected: HashSet<String> = HashSet::new();
        let mut spheres = vec![];
        loop {
            self.expand_regions(&mut state);
            let mut new: BTreeSet<String> = BTreeSet::new();
            let all: BTreeSet<&String> = state.reached[0].iter().chain(state.reached[1].iter()).collect();
            for region_name in all {
                let Some(region) = self.regions.get(region_name) else { continue };
                for (location, rule) in &region.locations {
                    if collected.contains(location) || !placements.contains_key(location) { continue; }
                    for age in Age::BOTH {
                        if state.reached[age.idx()].contains(region_name) && self.eval(rule, &state, age) { new.insert(location.clone()); break; }
                    }
                }
            }
            let mut access: HashMap<&str, bool> = HashMap::new();
            for (name, members) in self.virtual_.iter() {
                if collected.contains(name) || !placements.contains_key(name) { continue; }
                let mut all_ok = true;
                for m in members {
                    let ok = match access.get(m.as_str()) { Some(v) => *v, None => { let v = self.accessible(&state, m); access.insert(m.as_str(), v); v } };
                    if !ok { all_ok = false; break; }
                }
                if all_ok { new.insert(name.clone()); }
            }
            if new.is_empty() { break; }
            let new: Vec<String> = new.into_iter().collect();
            for location in &new {
                collected.insert(location.clone());
                if let Some(Some(item)) = placements.get(location) { if !item.is_empty() { self.add(&mut state, item, 1); } }
            }
            spheres.push(new);
        }
        let _ = record_spheres;
        (state, collected, spheres)
    }

    fn expand_regions(&self, state: &mut State) {
        if state.reached[0].is_empty() && state.reached[1].is_empty() {
            state.reached[0].insert("Root".into());
            state.reached[1].insert("Root".into());
        }
        let mut changed = true;
        while changed {
            changed = false;
            for age in Age::BOTH {
                let i = age.idx();
                let mut frontier: Vec<String> = state.reached[i].iter().cloned().collect();
                while let Some(region_name) = frontier.pop() {
                    if self.time_regions.contains(&region_name) { state.tod[i] = true; }
                    let Some(region) = self.regions.get(&region_name) else { continue };
                    for (target, rule) in &region.exits {
                        if !state.reached[i].contains(target) && self.eval(rule, state, age) {
                            state.reached[i].insert(target.clone());
                            frontier.push(target.clone());
                            changed = true;
                        }
                    }
                }
            }
            for age in Age::BOTH {
                let i = age.idx();
                let names: Vec<String> = state.reached[i].iter().cloned().collect();
                for region_name in names {
                    let Some(region) = self.regions.get(&region_name) else { continue };
                    for (event, rule) in &region.events {
                        if state.count(event) < 1 && self.eval(rule, state, age) {
                            state.counts.insert(event.clone(), 1);
                            changed = true;
                        }
                    }
                }
            }
            if changed { continue; }
            for age in Age::BOTH {
                let i = age.idx();
                let names: Vec<String> = state.reached[i].iter().cloned().collect();
                for region_name in names {
                    let Some(region) = self.regions.get(&region_name) else { continue };
                    for (target, rule) in &region.exits {
                        if !state.reached[i].contains(target) && self.eval(rule, state, age) {
                            state.reached[i].insert(target.clone());
                            changed = true;
                        }
                    }
                }
            }
        }
    }

    pub fn accessible(&self, state: &State, location: &str) -> bool {
        if let Some(rest) = location.strip_prefix("Souls|") {
            let waived = |item: &str| item == "Scarecrow Song" && self.settings.get("free_scarecrow") == Some(&Value::Bool(true));
            return rest.split('|').all(|item| state.count(item) >= 1 || waived(item));
        }
        let (only, location) = split_age_member(location);
        if let Some(region) = location.strip_prefix("Region|") {
            return Age::BOTH.iter().any(|a| only.map(|o| o == a.name()).unwrap_or(true) && state.reached[a.idx()].contains(region));
        }
        for (region_name, rule) in self.location_rules.get(location).map(|v| v.as_slice()).unwrap_or(&[]) {
            let ages: Vec<Age> = match only { Some(a) => vec![Age::from(a).unwrap()], None => Age::BOTH.to_vec() };
            for age in ages {
                if state.reached[age.idx()].contains(region_name) && self.eval(rule, state, age) { return true; }
            }
        }
        false
    }

    pub fn location_names(&self) -> HashSet<String> { self.location_region.keys.iter().cloned().collect() }
}

/// Vanilla items for every AP location present in the compiled regions.
pub fn vanilla_placements(data: &World, logic: &Logic, locations: Option<&[String]>) -> HashMap<String, Option<String>> {
    let names: Vec<String> = match locations { Some(l) => l.to_vec(), None => logic.location_region.keys.clone() };
    names.into_iter().map(|location| {
        let item = data.vanilla_item(&location);
        let kind = data.location_type(&location);
        let v = if matches!(kind.as_deref(), Some("HintStone") | Some("Hint")) || item.is_none() { None } else { item };
        (location, v)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every trial check waits for its own medallion, and only with the option on.
    #[test]
    fn medallion_locked_trials() {
        let world: &'static World = &crate::logic::world::WORLD;
        let reach = |locked: bool, without: &str| {
            let mut o = crate::logic::rando_options::defaults();
            o.insert("medallion_locked_trials".into(), Value::Bool(locked));
            o.insert("bridge".into(), Value::from("open"));
            let settings = crate::logic::rando_options::ap_settings(&crate::logic::rando_options::validate(&o, false).unwrap(), true);
            assert_eq!(settings.contains_key("medallion_locked_trials"), locked);
            let logic = Logic::new(world, Some(&settings), HashMap::new(), HashMap::new()).unwrap();
            let counts: HashMap<String, i64> = world.item_table.keys().filter(|i| **i != without).map(|i| (i.clone(), 9)).collect();
            let empty: HashMap<String, Option<String>> = logic.location_names().into_iter().map(|l| (l, None)).collect();
            logic.sweep(&empty, Some(logic.new_state(counts)), false).1
        };
        for (trial, chest) in [("Forest", "Ganons Castle Forest Trial Chest"), ("Water", "Ganons Castle Water Trial Left Chest"), ("Light", "Ganons Castle Light Trial First Left Chest")] {
            let medal = format!("{trial} Medallion");
            assert!(reach(false, &medal).contains(chest), "{chest}");
            assert!(!reach(true, &medal).contains(chest), "{chest}");
            assert!(reach(true, "").contains(chest), "{chest}");
        }
    }
    #[test]
    fn matches_python() {
        let v: Value = serde_json::from_str(include_str!("../../tests/vectors/logic.json")).unwrap();
        let world: &'static World = &crate::logic::world::WORLD;
        assert_eq!(world.fingerprint(), v["fingerprint"].as_str().unwrap());
        let mut last: Option<(Value, Logic)> = None;
        for case in v["cases"].as_array().unwrap() {
            let settings = case["settings"].as_object().unwrap().clone();
            if last.as_ref().map(|(s, _)| s != &case["settings"]).unwrap_or(true) {
                last = Some((case["settings"].clone(), Logic::new(world, Some(&settings), HashMap::new(), HashMap::new()).unwrap()));
            }
            let logic = &last.as_ref().unwrap().1;
            let counts: HashMap<String, i64> = case["counts"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_i64().unwrap())).collect();
            let empty: HashMap<String, Option<String>> = logic.location_names().into_iter().map(|l| (l, None)).collect();
            let (_, avail, _) = logic.sweep(&empty, Some(logic.new_state(counts.clone())), false);
            let mut avail: Vec<String> = avail.into_iter().collect(); avail.sort();
            let want: Vec<String> = case["available"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
            assert_eq!(avail, want, "available, settings {settings:?}");
            let placements = vanilla_placements(world, logic, None);
            let (_, full, spheres) = logic.sweep(&placements, Some(logic.new_state(counts)), true);
            let mut full: Vec<String> = full.into_iter().collect(); full.sort();
            let want: Vec<String> = case["vanilla"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
            assert_eq!(full, want, "vanilla sweep");
            assert_eq!(spheres.len() as u64, case["spheres"].as_u64().unwrap());
            if let Some(r) = case.get("referenced") {
                let want: Vec<String> = r.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
                assert_eq!(logic.referenced.iter().cloned().collect::<Vec<_>>(), want, "referenced");
            }
        }
    }
}
