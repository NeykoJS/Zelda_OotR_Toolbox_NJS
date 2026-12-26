//! The search of `rules.rs` over numbers instead of names. The rules are compiled once per logic to a graph of
//! gates: an item, a region or a rule that becomes true wakes the gates that wait for it, each one once. What a
//! sweep collects, turn after turn, is what `Logic::sweep_by_names` (the reference) collects: tests compare them.
use super::rules::{split_age_member, Age, Logic, Rule, State};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

type Node = u32;
/// Held once the game is won.
pub const GOAL: &str = "Triforce";
const NEVER: Node = 0;
const ALWAYS: Node = 1;

/// What a gate does once open, besides waking the gates that wait for it.
#[derive(Clone, Copy)]
enum Effect { Nothing, Event(u32), Place(u32) }

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slot { Absent, Empty, Item(u32) }

pub struct Engine {
    /// Inputs a gate still waits for (more than its inputs: never).
    need: Vec<u32>,
    effect: Vec<Effect>,
    /// Gates woken by a gate: `wakes[from[n]..from[n + 1]]`.
    from: Vec<u32>,
    wakes: Vec<Node>,
    /// Gates open at the start.
    seeds: Vec<Node>,
    /// Item → gates opened by holding this many of it, fewest first.
    levels: Vec<Vec<(i64, Node)>>,
    /// Gates waiting for this many hearts, and the items that make them (one line a logic).
    hearts: Vec<(Vec<(i64, Node)>, [u32; 3])>,
    items: HashMap<String, u32>,
    names: Vec<String>,
    bundle: Vec<Option<(u32, i64)>>,
    /// The same item in the second logic (`Engine::pair`); nothing with one logic alone.
    twin: Vec<Option<u32>>,
    /// Places both logics must open: their item is found in both.
    joint: Vec<bool>,
    pub places: HashMap<String, u32>,
    place_names: Vec<String>,
    /// Alphabetical rank of each place: the order inside a sphere.
    rank: Vec<u32>,
    regions: Vec<(String, [Node; 2])>,
    tod: [Node; 2],
}

/// A search under way.
pub struct Run { pub counts: Vec<i64>, need: Vec<u32>, open: Vec<bool>, pub collected: Vec<bool>, pub spheres: Vec<Vec<u32>> }

#[derive(PartialEq, Eq, Hash, Clone)]
enum Key { Gate(u32, Vec<Node>), Has(u32, i64), Hearts(usize, i64) }

#[derive(Default)]
struct Builder {
    need: Vec<u32>, inputs: Vec<Vec<Node>>, effect: Vec<Effect>, known: HashMap<Key, Node>,
    items: HashMap<String, u32>, names: Vec<String>, levels: Vec<Vec<(i64, Node)>>, hearts: Vec<(Vec<(i64, Node)>, [u32; 3])>,
    regions: HashMap<String, [Node; 2]>, region_list: Vec<String>, tod: [Node; 2],
    place_names: Vec<String>, places: HashMap<String, u32>, doors: Vec<Vec<Node>>, bundles: Vec<(u32, u32, i64)>,
    /// Put before every name of the logic being added.
    prefix: &'static str,
}

impl Default for Effect { fn default() -> Self { Effect::Nothing } }

impl Builder {
    fn node(&mut self, need: u32, inputs: Vec<Node>) -> Node {
        self.need.push(need); self.inputs.push(inputs); self.effect.push(Effect::Nothing);
        self.need.len() as Node - 1
    }
    fn item(&mut self, name: &str) -> u32 {
        let named = format!("{}{name}", self.prefix);
        let name = named.as_str();
        if let Some(i) = self.items.get(name) { return *i; }
        let i = self.names.len() as u32;
        self.items.insert(name.into(), i); self.names.push(name.into()); self.levels.push(vec![]);
        i
    }
    fn region(&mut self, name: &str) -> [Node; 2] {
        let named = format!("{}{name}", self.prefix);
        let name = named.as_str();
        if let Some(r) = self.regions.get(name) { return *r; }
        let r = [self.node(1, vec![]), self.node(1, vec![])];
        self.regions.insert(name.into(), r); self.region_list.push(name.into());
        r
    }
    fn has(&mut self, name: &str, n: i64) -> Node {
        if n <= 0 { return ALWAYS; }
        let i = self.item(name);
        if let Some(k) = self.known.get(&Key::Has(i, n)) { return *k; }
        let k = self.node(1, vec![]);
        self.known.insert(Key::Has(i, n), k); self.levels[i as usize].push((n, k));
        k
    }
    /// Open once `n` of `inputs` are.
    fn gate(&mut self, n: usize, inputs: Vec<Node>) -> Node {
        let mut n = n;
        let mut kept = Vec::with_capacity(inputs.len());
        for i in inputs { match i { NEVER => {} ALWAYS => n = n.saturating_sub(1), i => kept.push(i) } }
        if n == 0 { return ALWAYS; }
        if kept.len() < n { return NEVER; }
        let all = n == kept.len();
        // The same input twice counts twice in « n of »; in « all » and « any » once is enough.
        if all || n == 1 { kept.sort_unstable(); kept.dedup(); if all { n = kept.len(); } }
        if kept.len() == 1 { return kept[0]; }
        let key = Key::Gate(n as u32, kept.clone());
        if let Some(k) = self.known.get(&key) { return *k; }
        let k = self.node(n as u32, kept);
        self.known.insert(key, k);
        k
    }
    fn all(&mut self, inputs: Vec<Node>) -> Node { self.gate(inputs.len(), inputs) }
    fn any(&mut self, inputs: Vec<Node>) -> Node { self.gate(1, inputs) }
    /// None: a rule that an item can close, which gates cannot tell.
    fn rule(&mut self, rule: &Rule, age: Age, bottles: &[String]) -> Option<Node> {
        Some(match rule {
            Rule::Const(b) => *b as Node,
            Rule::Has(item, n) => self.has(item, *n),
            Rule::And(v) => { let v = v.iter().map(|r| self.rule(r, age, bottles)).collect::<Option<Vec<_>>>()?; self.all(v) }
            Rule::Or(v) => { let v = v.iter().map(|r| self.rule(r, age, bottles)).collect::<Option<Vec<_>>>()?; self.any(v) }
            Rule::Not(r) => match self.rule(r, age, bottles)? { NEVER => ALWAYS, ALWAYS => NEVER, _ => return None },
            Rule::HasBottle => { let v = bottles.iter().map(|b| self.has(b, 1)).collect(); self.any(v) }
            Rule::Time => { let song = self.rule(&Rule::SunsSong, age, bottles)?; let t = self.tod[age.idx()]; self.any(vec![t, song]) }
            Rule::SunsSong => { let v = vec![self.has("Ocarina", 1), self.has("Suns Song", 1)]; self.all(v) }
            Rule::Age(a) => (age.name() == *a) as Node,
            Rule::Rewards(names, n) => { let v = names.iter().map(|x| self.has(x, 1)).collect(); self.gate((*n).max(0) as usize, v) }
            Rule::Hearts(n) => {
                if *n <= 3 { return Some(ALWAYS); }
                let side = self.hearts.len() - 1;
                if let Some(k) = self.known.get(&Key::Hearts(side, *n)) { return Some(*k); }
                let k = self.node(1, vec![]);
                self.known.insert(Key::Hearts(side, *n), k); self.hearts[side].0.push((*n, k));
                k
            }
            Rule::Beans => { let v = ["Magic Bean", "Magic Bean Pack", "Buy Magic Bean"].iter().map(|b| self.has(b, 1)).collect(); self.any(v) }
            Rule::At(region, inner) => {
                let r = self.region(region);
                let mut v = vec![];
                for a in Age::BOTH { let i = self.rule(inner, a, bottles)?; v.push(self.all(vec![r[a.idx()], i])); }
                self.any(v)
            }
        })
    }
    /// One more way to a place, a new one or not.
    fn place(&mut self, name: &str, ways: Vec<Node>) {
        let name = format!("{}{name}", self.prefix);
        match self.places.get(&name) {
            Some(p) => self.doors[*p as usize].extend(ways),
            None => { self.places.insert(name.clone(), self.place_names.len() as u32); self.place_names.push(name); self.doors.push(ways); }
        }
    }
    /// A whole logic, its names behind `prefix`. None when an item can close one of its rules.
    fn logic(&mut self, logic: &Logic, prefix: &'static str) -> Option<[Node; 2]> {
        self.prefix = prefix;
        self.tod = [self.node(1, vec![]), self.node(1, vec![])];
        let hearts = ["Heart Container", "Piece of Heart", "Piece of Heart (Treasure Chest Game)"].map(|h| self.item(h));
        self.hearts.push((vec![], hearts));
        let mut events: HashMap<u32, Vec<Node>> = HashMap::new();
        for (name, region) in &logic.regions {
            let here = self.region(name);
            for age in Age::BOTH {
                let i = age.idx();
                if logic.time_regions.contains(name) { let t = self.tod[i]; self.inputs[t as usize].push(here[i]); }
                for (target, rule) in &region.exits {
                    let r = self.rule(rule, age, &logic.bottles)?;
                    let way = self.all(vec![here[i], r]);
                    let to = self.region(target)[i];
                    if way != NEVER { self.inputs[to as usize].push(way); }
                }
                for (event, rule) in &region.events {
                    let r = self.rule(rule, age, &logic.bottles)?;
                    let way = self.all(vec![here[i], r]);
                    let e = self.item(event);
                    events.entry(e).or_default().push(way);
                }
            }
        }
        let mut events: Vec<(u32, Vec<Node>)> = events.into_iter().collect();
        events.sort();
        for (e, ways) in events {
            let ways: Vec<Node> = ways.into_iter().filter(|w| *w != NEVER).collect();
            // A gate of its own: its effect is not shared with a rule.
            let k = self.node(1, ways);
            self.effect[k as usize] = Effect::Event(e);
        }
        // Places: the locations, then the virtual ones over them.
        let mut sides: HashMap<&str, [Node; 2]> = HashMap::new();
        for name in &logic.location_region.keys {
            let mut side = [NEVER; 2];
            for age in Age::BOTH {
                let mut ways = vec![];
                for (region, rule) in logic.location_rules.get(name).map(|v| v.as_slice()).unwrap_or(&[]) {
                    let here = self.region(region)[age.idx()];
                    let r = self.rule(rule, age, &logic.bottles)?;
                    ways.push(self.all(vec![here, r]));
                }
                side[age.idx()] = self.any(ways);
            }
            sides.insert(name, side);
            self.place(name, side.to_vec());
        }
        let free_scarecrow = logic.settings.get("free_scarecrow") == Some(&Value::Bool(true));
        for (name, members) in logic.virtual_.iter() {
            let mut v = vec![];
            for m in members {
                if let Some(rest) = m.strip_prefix("Souls|") {
                    for item in rest.split('|') { if !(free_scarecrow && item == "Scarecrow Song") { v.push(self.has(item, 1)); } }
                    continue;
                }
                let (only, location) = split_age_member(m);
                let side = match location.strip_prefix("Region|") {
                    Some(r) => if self.regions.contains_key(&format!("{}{r}", self.prefix)) { self.region(r) } else { [NEVER; 2] },
                    None => sides.get(location).copied().unwrap_or([NEVER; 2]),
                };
                v.push(match only.and_then(Age::from) { Some(a) => side[a.idx()], None => self.any(side.to_vec()) });
            }
            let way = self.all(v);
            self.place(name, vec![way]);
        }
        for (item, (key, n)) in logic.bundles.iter() { let (i, k) = (self.item(item), self.item(key)); self.bundles.push((i, k, *n)); }
        // The goal: no rule asks for it, those who search do.
        self.item(GOAL);
        Some(self.region("Root"))
    }
}

/// Before the names of the second logic of a pair.
pub const SECOND: &str = "\u{1}";

impl Engine {
    /// None when a rule of this logic can be closed by an item: only the search by names handles it.
    pub fn new(logic: &Logic) -> Option<Engine> { Engine::build(logic, None) }

    /// Two logics of the same world searched together: a place of `joint` (its name in each) is only found
    /// once both open it, and its item then counts in both. Everything else stays apart: the second logic's
    /// names (items, regions, events, other places) are behind [`SECOND`].
    pub fn pair(first: &Logic, second: &Logic, joint: &[(String, String)]) -> Option<Engine> { Engine::build(first, Some((second, joint))) }

    fn build(first: &Logic, second: Option<(&Logic, &[(String, String)])>) -> Option<Engine> {
        let mut b = Builder::default();
        b.node(u32::MAX, vec![]); // NEVER
        b.node(0, vec![]); // ALWAYS
        let mut roots = b.logic(first, "")?.to_vec();
        let tod = b.tod;
        let mut twins: Vec<(u32, u32)> = vec![];
        let mut both: Vec<u32> = vec![];
        if let Some((second, pairs)) = second {
            roots.extend(b.logic(second, SECOND)?);
            b.prefix = "";
            let mut names: Vec<String> = b.names.iter().map(|n| n.trim_start_matches(SECOND).to_string()).collect();
            names.sort(); names.dedup();
            for n in names { twins.push((b.item(&n), b.item(&format!("{SECOND}{n}")))); }
            for (one, two) in pairs {
                // A place one of them does not know is never found.
                let Some(p) = b.places.get(one).copied() else { continue };
                let q = b.places.get(&format!("{SECOND}{two}")).copied();
                let here = b.any(b.doors[p as usize].clone());
                let there = match q { Some(q) => b.any(b.doors[q as usize].clone()), None => NEVER };
                let way = b.all(vec![here, there]);
                b.doors[p as usize] = vec![way];
                both.push(p);
            }
        }
        let mut twin = vec![None; b.names.len()];
        for (i, k) in twins { twin[i as usize] = Some(k); }
        let mut joint = vec![false; b.place_names.len()];
        for p in both { joint[p as usize] = true; }
        for (p, ways) in std::mem::take(&mut b.doors).into_iter().enumerate() {
            let k = b.node(1, ways.into_iter().filter(|w| *w != NEVER).collect());
            b.effect[k as usize] = Effect::Place(p as u32);
        }
        let n = b.need.len();
        let mut wakes_of: Vec<Vec<Node>> = vec![vec![]; n];
        let mut need = std::mem::take(&mut b.need);
        for (k, inputs) in b.inputs.iter().enumerate() { for i in inputs { wakes_of[*i as usize].push(k as Node); } }
        need[NEVER as usize] = u32::MAX;
        let mut from = vec![0u32];
        let mut wakes = vec![];
        for w in wakes_of { wakes.extend(w); from.push(wakes.len() as u32); }
        let mut order: Vec<u32> = (0..b.place_names.len() as u32).collect();
        order.sort_by(|x, y| b.place_names[*x as usize].cmp(&b.place_names[*y as usize]));
        let mut rank = vec![0; order.len()];
        for (r, p) in order.into_iter().enumerate() { rank[p as usize] = r as u32; }
        for l in &mut b.levels { l.sort_unstable(); }
        let mut bundle = vec![None; b.names.len()];
        for (i, k, n) in &b.bundles { bundle[*i as usize] = Some((*k, *n)); }
        let regions = std::mem::take(&mut b.region_list).into_iter().map(|r| { let k = b.regions[&r]; (r, k) }).collect();
        Some(Engine { need, effect: b.effect, from, wakes, seeds: std::iter::once(ALWAYS).chain(roots).collect(), levels: b.levels, hearts: b.hearts, twin, joint,
            items: b.items, names: b.names, bundle, places: b.places, place_names: b.place_names, rank, regions, tod })
    }

    pub fn item(&self, name: &str) -> Option<u32> { self.items.get(name).copied() }

    /// What each place holds, from names. An item no rule knows opens nothing.
    pub fn slots(&self, placements: &HashMap<String, Option<String>>) -> Vec<Slot> {
        let mut v = vec![Slot::Absent; self.place_names.len()];
        for (name, item) in placements { if let Some(p) = self.places.get(name) { v[*p as usize] = self.slot(item.as_deref()); } }
        v
    }
    pub fn slot(&self, item: Option<&str>) -> Slot { item.and_then(|i| self.item(i)).map(Slot::Item).unwrap_or(Slot::Empty) }

    /// Items held, the key rings counted as their keys too (`Logic::new_state`).
    pub fn counts(&self, held: &HashMap<String, i64>) -> Vec<i64> {
        let mut c = vec![0; self.names.len()];
        for (item, n) in held { if let Some(i) = self.item(item) { c[i as usize] = *n; if let Some(t) = self.twin[i as usize] { c[t as usize] = *n; } } }
        let rings: Vec<(u32, i64)> = self.bundle.iter().enumerate().filter_map(|(i, b)| b.map(|(k, n)| (k, n * c[i]))).collect();
        for (k, n) in rings { c[k as usize] += n; }
        c
    }

    fn hearts_of(items: &[u32; 3], c: &[i64]) -> i64 {
        let [full, piece, prize] = items.map(|i| c[i as usize]);
        3 + full + (piece + prize).div_euclid(4)
    }

    /// Everything reachable. `counts` comes from `counts()`, `slots` says what each place holds.
    pub fn run(&self, slots: &[Slot], counts: Vec<i64>) -> Run {
        let mut r = Run { counts, need: self.need.clone(), open: vec![false; self.need.len()], collected: vec![false; self.place_names.len()], spheres: vec![] };
        let mut todo: Vec<Node> = Vec::with_capacity(256);
        let mut fresh: Vec<u32> = vec![];
        let open = |r: &mut Run, todo: &mut Vec<Node>, k: Node| { if !r.open[k as usize] { r.open[k as usize] = true; todo.push(k); } };
        for k in &self.seeds { open(&mut r, &mut todo, *k); }
        for (i, levels) in self.levels.iter().enumerate() {
            for (n, k) in levels { if r.counts[i] < *n { break; } open(&mut r, &mut todo, *k); }
        }
        for (gates, items) in &self.hearts {
            let hearts = Self::hearts_of(items, &r.counts);
            for (n, k) in gates { if hearts >= *n { open(&mut r, &mut todo, *k); } }
        }
        loop {
            while let Some(k) = todo.pop() {
                match self.effect[k as usize] {
                    Effect::Nothing => {}
                    Effect::Event(e) => { let held = r.counts[e as usize]; if held < 1 { self.gain(&mut r, &mut todo, e, 1 - held); } }
                    Effect::Place(p) => if slots[p as usize] != Slot::Absent { fresh.push(p); },
                }
                for w in &self.wakes[self.from[k as usize] as usize..self.from[k as usize + 1] as usize] {
                    let n = &mut r.need[*w as usize];
                    if *n == 0 { continue; }
                    *n -= 1;
                    if *n == 0 && !r.open[*w as usize] { r.open[*w as usize] = true; todo.push(*w); }
                }
            }
            if fresh.is_empty() { return r; }
            for p in &fresh {
                r.collected[*p as usize] = true;
                if let Slot::Item(i) = slots[*p as usize] {
                    for i in [Some(i), self.twin[i as usize].filter(|_| self.joint[*p as usize])].into_iter().flatten() {
                        self.gain(&mut r, &mut todo, i, 1);
                        if let Some((k, n)) = self.bundle[i as usize] { self.gain(&mut r, &mut todo, k, n); }
                    }
                }
            }
            r.spheres.push(std::mem::take(&mut fresh));
        }
    }

    fn gain(&self, r: &mut Run, todo: &mut Vec<Node>, item: u32, n: i64) {
        let i = item as usize;
        let before = r.counts[i];
        r.counts[i] += n;
        for (level, k) in &self.levels[i] {
            if *level > r.counts[i] { break; }
            if *level > before && !r.open[*k as usize] { r.open[*k as usize] = true; todo.push(*k); }
        }
        for (gates, items) in self.hearts.iter().filter(|(g, i)| !g.is_empty() && i.contains(&item)) {
            let hearts = Self::hearts_of(items, &r.counts);
            for (n, k) in gates { if hearts >= *n && !r.open[*k as usize] { r.open[*k as usize] = true; todo.push(*k); } }
        }
    }

    /// The game is won, by both logics if there are two.
    pub fn won(&self, run: &Run) -> bool {
        self.item(GOAL).is_some_and(|i| run.counts[i as usize] >= 1 && self.twin[i as usize].is_none_or(|t| run.counts[t as usize] >= 1))
    }
    /// What Link holds at the end; with two logics, what both agree on.
    pub fn held(&self, run: &Run) -> HashMap<String, i64> {
        self.names.iter().enumerate().filter(|(_, n)| !n.starts_with(SECOND))
            .map(|(i, n)| (n.clone(), self.twin[i].map_or(run.counts[i], |t| run.counts[i].min(run.counts[t as usize])))).filter(|(_, n)| *n > 0).collect()
    }

    /// The names of what was collected, turn after turn, in the order of the search by names.
    pub fn sphere_names(&self, run: &Run) -> Vec<Vec<String>> {
        run.spheres.iter().map(|s| {
            let mut s = s.clone();
            s.sort_unstable_by_key(|p| self.rank[*p as usize]);
            s.into_iter().map(|p| self.place_names[p as usize].clone()).collect()
        }).collect()
    }

    /// `Logic::sweep` with its names. `state`: a new one, nothing reached yet.
    pub fn sweep(&self, placements: &HashMap<String, Option<String>>, state: State) -> (State, HashSet<String>, Vec<Vec<String>>) {
        let mut counts = vec![0; self.names.len()];
        for (item, n) in &state.counts { if let Some(i) = self.item(item) { counts[i as usize] = *n; } }
        let run = self.run(&self.slots(placements), counts);
        let spheres = self.sphere_names(&run);
        let collected = spheres.iter().flatten().cloned().collect();
        let mut state = state;
        // Items no rule knows are counted too.
        for place in spheres.iter().flatten() {
            if let Some(Some(item)) = placements.get(place) { if !item.is_empty() && self.item(item).is_none() { *state.counts.entry(item.clone()).or_insert(0) += 1; } }
        }
        for (i, n) in run.counts.iter().enumerate() { if *n != 0 { state.counts.insert(self.names[i].clone(), *n); } }
        for (name, nodes) in &self.regions { for a in 0..2 { if run.open[nodes[a] as usize] { state.reached[a].insert(name.clone()); } } }
        state.tod = self.tod.map(|t| run.open[t as usize]);
        (state, collected, spheres)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{rando_options as ro, world::{TRACKER_WORLD, WORLD}};
    use crate::randomizer::full_randomizer::DetRandom;

    /// Both searches, on both worlds, with items held and hidden at random: same items, same places, same turns.
    #[test]
    fn finds_what_the_rules_say() {
        let mut rng = DetRandom::derived("engine");
        for world in [&*WORLD, &*TRACKER_WORLD] {
            for (option, value) in [("bridge", "open"), ("starting_age", "adult"), ("door_of_time_requirement", "all")] {
                let mut o = ro::defaults();
                o.insert(option.into(), Value::from(value));
                let settings = ro::ap_settings(&ro::validate(&o, false).unwrap(), false);
                let mut logic = Logic::new(world, Some(&settings), HashMap::new(), HashMap::new()).unwrap();
                let mut names: Vec<String> = logic.location_names().into_iter().collect();
                names.sort();
                let mut items: Vec<String> = logic.referenced.iter().cloned().chain(["Rupees (5)".to_string(), "Ring".to_string()]).collect();
                items.sort();
                logic.bundles.insert("Ring".into(), ("Small Key (Fire Temple)".into(), 8));
                for i in 0..200 {
                    let mut members: Vec<String> = (0..1 + rng.below(3)).map(|_| rng.choice(&names).clone()).collect();
                    if i % 5 == 0 { members[0] = format!("Child|{}", members[0]); }
                    if i % 7 == 0 { members[0] = "Adult|Region|Kakariko Village".into(); }
                    if i % 11 == 0 { members.push(format!("Souls|{}|{}", rng.choice(&items), rng.choice(&items))); }
                    logic.virtual_.insert(format!("Remake|{i}"), members);
                }
                assert!(logic.engine().is_some());
                let places: Vec<String> = names.iter().cloned().chain(logic.virtual_.keys().cloned()).collect();
                for round in 0..12 {
                    let mut held: HashMap<String, i64> = HashMap::new();
                    for i in &items { if rng.below(12) < round { held.insert(i.clone(), 1 + rng.below(4) as i64); } }
                    let mut placed: HashMap<String, Option<String>> = HashMap::new();
                    for p in &places { match rng.below(6) { 0 => {} 1 | 2 => { placed.insert(p.clone(), None); } _ => { placed.insert(p.clone(), Some(rng.choice(&items).clone())); } } }
                    let (a, b) = (logic.sweep(&placed, Some(logic.new_state(held.clone())), true), logic.sweep_by_names(&placed, Some(logic.new_state(held)), true));
                    assert_eq!(a.2, b.2);
                    assert_eq!(a.1, b.1);
                    let held = |s: &State| { let mut v: Vec<(String, i64)> = s.counts.iter().filter(|(_, n)| **n != 0).map(|(k, n)| (k.clone(), *n)).collect(); v.sort(); v };
                    assert_eq!(held(&a.0), held(&b.0));
                    assert_eq!((a.0.reached, a.0.tod), (b.0.reached, b.0.tod));
                }
            }
        }
    }

    /// Two logics searched together find what asking each of them in turn finds, until nothing more opens.
    #[test]
    fn a_pair_agrees_place_by_place() {
        let mut rng = DetRandom::derived("pair");
        let settings = ro::ap_settings(&ro::defaults(), false);
        let new = |world| Logic::new(world, Some(&settings), HashMap::new(), HashMap::new()).unwrap();
        let (mut one, mut two) = (new(&*WORLD), new(&*TRACKER_WORLD));
        for l in [&mut one, &mut two] { l.bundles.insert("Ring".into(), ("Small Key (Fire Temple)".into(), 8)); }
        let mut names: Vec<String> = one.location_names().into_iter().collect();
        names.sort();
        let mut items: Vec<String> = one.referenced.iter().cloned().chain(["Rupees (5)".to_string(), "Ring".to_string(), GOAL.to_string()]).collect();
        items.sort();
        let mut differ = 0;
        for round in 0..16 {
            // Three places in four are shuffled: both must open them. The others hold something in each logic.
            let (joint, alone): (Vec<String>, Vec<String>) = names.iter().cloned().partition(|_| rng.below(4) > 0);
            let engine = Engine::pair(&one, &two, &joint.iter().map(|n| (n.clone(), n.clone())).collect::<Vec<_>>()).unwrap();
            let held: HashMap<String, i64> = items.iter().filter(|i| *i != GOAL).filter_map(|i| (rng.below(16) < round).then(|| (i.clone(), 1))).collect();
            let shuffled: HashMap<String, String> = joint.iter().map(|n| (n.clone(), rng.choice(&items).clone())).collect();
            let fixed: HashMap<String, Option<String>> = alone.iter().map(|n| (n.clone(), Some(rng.choice(&items).clone()))).collect();
            let mut all: HashMap<String, Option<String>> = fixed.iter().flat_map(|(n, i)| [(n.clone(), i.clone()), (format!("{SECOND}{n}"), i.as_ref().map(|i| format!("{SECOND}{i}")))]).collect();
            all.extend(shuffled.iter().map(|(n, i)| (n.clone(), Some(i.clone()))));
            let run = engine.run(&engine.slots(&all), engine.counts(&held));
            let got: HashSet<String> = engine.sphere_names(&run).into_iter().flatten().filter(|n| shuffled.contains_key(n)).collect();

            let mut places = fixed;
            places.extend(joint.iter().map(|n| (n.clone(), None)));
            let mut found: HashSet<String> = HashSet::new();
            let won = loop {
                let mut now = held.clone();
                for n in &found { *now.entry(shuffled[n].clone()).or_insert(0) += 1; }
                let (a, b) = (one.sweep_by_names(&places, Some(one.new_state(now.clone())), false), two.sweep_by_names(&places, Some(two.new_state(now)), false));
                let more: Vec<String> = joint.iter().filter(|n| a.1.contains(*n) && b.1.contains(*n) && !found.contains(*n)).cloned().collect();
                differ += joint.iter().filter(|n| a.1.contains(*n) != b.1.contains(*n)).count();
                if more.is_empty() { break a.0.has(GOAL, 1) && b.0.has(GOAL, 1); }
                found.extend(more);
            };
            assert_eq!(got, found, "round {round}");
            assert_eq!(engine.won(&run), won, "round {round}");
        }
        assert!(differ > 0, "the two logics never disagreed: nothing tried");
    }
}
