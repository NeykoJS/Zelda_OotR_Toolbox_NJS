//! Simulated games, without the game: `--dev sim options|room <catalog.json>`. The catalogue is the
//! one shipped in an apworld: the real chests, characters and enemies of the remake.
//! `options`: a complete seed for every value of every option of the page, one change at a time.
//! `room`: an Archipelago game of several worlds, filled then played to the end through the real
//! client, a local server that drops connections, and a game that sometimes misses an item.
use crate::archipelago::{bridge, client::{ArchipelagoClient, GameMemory, LiveDelivery}};
use crate::game::{extra_sources::Entries, remake_world::Groups};
use crate::logic::{rando_options as ro, world::WORLD};
use crate::randomizer::full_randomizer::{plan_unchecked, plan_within, prepare, DetRandom, FillContext};
use crate::randomizer::second_check::{self, flag, owned, session};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{atomic::{AtomicUsize, Ordering}, Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Scan { groups: Groups, enemies: Vec<Value>, extra: Entries, ids: BTreeMap<String, String>, items: Vec<String> }

pub fn load(path: &str) -> Result<Scan> {
    let c = crate::pyjson::read(std::path::Path::new(path))?;
    if c["world"].as_str() != Some(WORLD.fingerprint().as_str()) { bail!("the logic of this build is not the catalogue's"); }
    let obj = |k: &str| c[k].as_object().cloned().unwrap_or_default();
    let mut s = Scan { groups: obj("groups").into_iter().map(|(k, v)| (k, v.as_array().cloned().unwrap_or_default())).collect(),
        enemies: c["enemies"].as_array().cloned().unwrap_or_default(), extra: obj("extra").into_iter().collect(),
        ids: obj("locations").into_iter().map(|(k, v)| (k, v.as_str().unwrap_or("").to_string())).collect(),
        items: c["items"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect() };
    // A catalogue made before 0.20.0 lacks Malon's egg: add it as the scan of the game does.
    const EGG: &str = "npc#HC Malon Egg";
    if !s.extra.contains_key(EGG) {
        s.extra.insert(EGG.into(), json!({"id": EGG, "source": "npc", "form": "event", "folder": "Npc", "hash": "", "actor": "Item_WeirdEgg", "before": "Item_WeirdEgg",
            "vanilla": "Weird Egg", "variants": [{"resource": "Event/EventFlow/Goto_HyruleCastle.bfevfl.zs", "event": "Event35", "param": "ActorName", "before": "Item_WeirdEgg"}],
            "event": null, "dungeon": null, "kind": "exact", "ap": ["HC Malon Egg"], "guards": [], "reason": null, "actors": ["Item_WeirdEgg"]}));
        let made = crate::archipelago::apworld::build_catalog(&WORLD, &s.groups, &s.enemies, &s.extra, "simulated", &|_| {})?;
        s.ids = made["locations"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect();
        s.items = made["items"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        println!("Malon's egg added to an older catalogue");
    }
    let scan = bridge::scan_fingerprint(&s.groups, &s.enemies, &s.extra);
    println!("catalogue: {} locations, same logic, scan {}", s.ids.len(), if c["scan"] == json!(scan) { "identical" } else { "DIFFERENT" });
    Ok(s)
}

pub fn run(args: &[String]) -> Result<()> {
    let scan = load(&args[2])?;
    match args[1].as_str() {
        "options" => options(&scan, &args[3..]),
        // <out.apworld>: the apworld of this build for the same scan of the game, without the game.
        "apworld" => {
            let build = crate::pyjson::read(std::path::Path::new(&args[2]))?["game_build"].as_str().unwrap_or("").to_string();
            let catalog = crate::archipelago::apworld::build_catalog(&WORLD, &scan.groups, &scan.enemies, &scan.extra, &build, &|_| {})?;
            crate::archipelago::apworld::write_apworld(&catalog, std::path::Path::new(&args[3]))?;
            Ok(())
        }
        // [players] [seed] [preset of the first two players]
        "room" => room(&scan, args.get(5).and_then(|n| n.parse().ok()).unwrap_or(3), args.get(3).and_then(|n| n.parse().ok()).unwrap_or(2), args.get(4).map(|s| s.as_str()).unwrap_or("a")),
        // [preset indexes]: the tracker beside the generator, item after item.
        "tracker" => tracker(&scan, &args[3..]),
        // <preset index> <number of draws> [option=json]…: places the generator opens sooner than the tracker.
        "both" => both(&scan, args[3].parse()?, args[4].parse()?, &args[5..]),
        "careful" => careful(&scan, args[3].parse()?, args[4].parse()?, &args[5..]),
        // <preset index> <number of seeds> [option=json]…: seeds of the generator finished with the tracker's rules?
        "finish" => finish(&scan, args[3].parse()?, args[4].parse()?, &args[5..]),
        // <trial.json> <number of seeds>: seeds whose near places hold the wanted items, for the tries in the game.
        "find" => find(&scan, &args[3], args[4].parse()?),
        // [option=json]… on the « everything » card: what decides every check of the tracker.
        "needs" => {
            let (options, forest) = changed(2, &args[3..])?;
            let plan = plan_within(15, &WORLD, &options, &scan.groups, &scan.enemies, "needs", forest, Some(&scan.extra), &|_| {})?;
            let names: HashMap<&str, &str> = plan["checks"].as_array().into_iter().flatten().map(|p| (p["id"].as_str().unwrap_or(""), p["name"].as_str().unwrap_or(""))).collect();
            for (id, members, needs) in session("needs", &plan, &[], &options)?.debug_needs() { println!("{id}\t{}\t{}\t{}", names.get(id.as_str()).unwrap_or(&""), members.join(" + "), needs.join(", ")); }
            Ok(())
        }
        // <preset index> <number of seeds> <file> [option=json]…: where every item falls, one line of JSON a seed.
        "variety" => variety(&scan, args[3].parse()?, args[4].parse()?, &args[5], &args[6..]),
        // <catalog> <folder>: the apworld and one YAML per Archipelago card, for a real Archipelago.
        "make" => make(&scan, std::path::Path::new(&args[3])),
        // <catalog> <patch>…: the patches of a real Archipelago, imported as the Toolbox does.
        "import" => { for p in &args[3..] { import(&scan, p)?; } Ok(()) }
        // <catalog> <address> <patch>…: these players, played to the end on a real server.
        "play" => play(&scan, &args[3], &args[4..]),
        o => bail!("unknown simulation {o}"),
    }
}

fn options(scan: &Scan, only: &[String]) -> Result<()> {
    let mut jobs: Vec<(String, Map<String, Value>, bool)> = vec![];
    // `sim options <catalogue> "ap;shopsanity=4;…" …`: only these.
    for spec in only.iter().filter(|s| *s != "presets") {
        let mut parts = spec.split(';');
        let (mut v, x) = crate::gui::newseed::preset_pick(if parts.next() == Some("ap") { 3 } else { 0 });
        for p in parts { let (k, t) = p.split_once('=').ok_or_else(|| anyhow!("name=value expected: {p}"))?; v.insert(k.into(), serde_json::from_str(t).unwrap_or_else(|_| json!(t))); }
        jobs.push((spec.clone(), v, x.open_forest));
    }
    if only.is_empty() || only == ["presets"] {
    for (i, n) in ["default", "hundred+", "everything", "archipelago", "archipelago+", "hundred"].iter().enumerate() {
        let (v, x) = crate::gui::newseed::preset_pick(i);
        for s in 0..3 { jobs.push((format!("{n}#{s}"), v.clone(), x.open_forest)); }
        // The same card in Archipelago: without the choices its generator does not know.
        if (2..=4).contains(&i) {
            let mut v = v.clone();
            for k in ro::LOCAL_ONLY { v.remove(k); }
            for s in 0..3 { jobs.push((format!("ap {n}#{s}"), v.clone(), x.open_forest)); }
        }
    }
    for i in if only.is_empty() { vec![0, 3] } else { vec![] } {
        let (base, x) = crate::gui::newseed::preset_pick(i);
        let tag = if i == 0 { "solo" } else { "ap" };
        jobs.push((format!("{tag}: forest switched"), base.clone(), !x.open_forest));
        for o in ro::options() {
            let values: Vec<Value> = if o.kind == "int" { o.supported_ints.iter().map(|n| json!(n)).collect() } else { o.allowed().into_iter().filter(|v| o.supported(v)).collect() };
            if o.kind == "items" || o.kind == "list" { continue; }
            for v in values {
                if ro::py_eq(&v, &base[&o.name]) { continue; }
                let mut m = base.clone();
                m.insert(o.name.clone(), v.clone());
                jobs.push((format!("{tag}: {} = {}", o.name, v), m, x.open_forest));
            }
        }
    }
    }
    let next = AtomicUsize::new(0);
    let out = Mutex::new(vec![]);
    std::thread::scope(|s| for _ in 0..4 { s.spawn(|| loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some((name, v, forest)) = jobs.get(i) else { break };
        let t = Instant::now();
        let r = ro::validate(v, true).and_then(|v| plan_within(15, &WORLD, &v, &scan.groups, &scan.enemies, name, *forest, Some(&scan.extra), &|_| {}));
        let warned = crate::gui::newseed::warnings(v);
        // OOT_SIM_DUMP: the whole plans, to compare two versions.
        if let (Ok(p), Ok(dir)) = (&r, std::env::var("OOT_SIM_DUMP")) { let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{i}.json")), crate::pyjson::dumps(p, Default::default())); }
        // Finished with the tracker's rules too?
        let r = r.and_then(|p| { let o = ro::validate(v, true)?; if !replay(scan, &p, &o, name, *forest)?.2 { bail!("stuck with the tracker's rules"); } Ok(p) });
        out.lock().unwrap().push((i, match r {
            Ok(p) => format!("ok\t{name}\t{}\tattempts {}\t{} checks\t{:.1}s", &format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(crate::pyjson::dumps(&p, Default::default()).as_bytes()))[..12], p["attempts"], p["placements"].as_array().map(|a| a.len()).unwrap_or(0), t.elapsed().as_secs_f32()),
            Err(e) => format!("FAIL\t{name}\t{e}\twarned: {warned:?}"),
        }));
    }); });
    let mut out = out.into_inner().unwrap();
    out.sort();
    for (_, l) in &out { println!("{l}"); }
    println!("{} seeds, {} failed", out.len(), out.iter().filter(|(_, l)| l.starts_with("FAIL")).count());
    Ok(())
}

/// A card's options with changes « option=json » (open_forest is one of the world's extras).
fn changed(card: usize, changes: &[String]) -> Result<(Map<String, Value>, bool)> {
    let (mut v, x) = crate::gui::newseed::preset_pick(card);
    let mut forest = x.open_forest;
    for c in changes {
        let (k, j) = c.split_once('=').ok_or_else(|| anyhow::anyhow!("option=json expected: {c}"))?;
        let j: Value = serde_json::from_str(j)?;
        if k == "open_forest" { forest = j == json!(true); } else { v.insert(k.into(), j); }
    }
    Ok((ro::validate(&v, true)?, forest))
}

/// Trial seeds: {"card", "values": {option: value}, "x": [forest, skulltulas by day, skip locked], "c": comfort, "name",
/// "near": [check], "want": [item]} → the seeds with the most wanted items at the near places. The plan is the one the
/// Toolbox makes for the same seed text, settings and game.
fn find(scan: &Scan, file: &str, seeds: usize) -> Result<()> {
    let t: Value = serde_json::from_slice(&std::fs::read(file)?)?;
    let (mut v, _) = crate::gui::newseed::preset_pick(t["card"].as_u64().unwrap_or(0) as usize);
    for (k, x) in t["values"].as_object().into_iter().flatten() { v.insert(k.clone(), x.clone()); }
    let on = |i: usize| t["x"][i].as_bool().unwrap_or(false);
    let list = |k: &str| t[k].as_array().into_iter().flatten().filter_map(|x| regex::Regex::new(&format!("^({})$", x.as_str()?)).ok()).collect::<Vec<_>>();
    let (near, want) = (list("near"), list("want"));
    let pins: Vec<(regex::Regex, regex::Regex)> = t["pins"].as_object().into_iter().flatten()
        .filter_map(|(p, i)| Some((regex::Regex::new(&format!("^({p})$")).ok()?, regex::Regex::new(&format!("^({})$", i.as_str()?)).ok()?))).collect();
    let mut x = crate::randomizer::new_seed::Extras { open_forest: on(0), skulltulas_day: on(1), fast_chests: true, skip_locked: on(2), skip_dialogues: on(2), ..Default::default() };
    x.read_comfort(&t["c"]);
    let code = crate::gui::newseed::code_of(t["card"].as_u64().unwrap_or(0) as usize, 0, &v, x, &json!(50));
    println!("code: {code}");
    // Typed in the app, the code must give the very same seed.
    let (read, extras, _) = crate::gui::newseed::settings_of(&code)?;
    let id = |v: &Map<String, Value>, x| crate::randomizer::randomizer_core::settings_identity(&crate::randomizer::new_seed::custom_settings(v, "code", x)?);
    if id(&v, x)? != id(&read, extras)? { bail!("the code does not give back these settings"); }
    // The page must accept these choices too.
    let refused = crate::gui::newseed::warnings(&read);
    if !refused.is_empty() { bail!("the page refuses these choices: {}", refused.join(" ")); }
    let best: Mutex<Vec<(usize, String, Vec<String>)>> = Mutex::new(vec![]);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || -> Result<()> { loop {
        let n = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n >= seeds { return Ok(()); }
        let n = t["first"].as_u64().unwrap_or(0) as usize + n;
        let seed = format!("{}-{n}", t["name"].as_str().unwrap_or("essai"));
        let settings = crate::randomizer::new_seed::custom_settings(&v, &seed, x)?;
        let key = crate::randomizer::randomizer_core::settings_identity(&settings)?;
        let options = settings.full.clone().unwrap();
        let plan = match plan_within(5, &WORLD, &options, &scan.groups, &scan.enemies, &key, x.open_forest, Some(&scan.extra), &|_| {}) {
            Ok(p) => p, Err(e) => { println!("{seed}: {e:#}"); continue }
        };
        let names: HashMap<&str, &str> = plan["checks"].as_array().into_iter().flatten().map(|p| (p["id"].as_str().unwrap_or(""), p["name"].as_str().unwrap_or(""))).collect();
        let mut held: Vec<(String, String)> = plan["placements"].as_array().into_iter().flatten().filter_map(|p| Some((names.get(p["id"].as_str()?)?.to_string(), p["item"].as_str()?.to_string())))
            .filter(|(c, _)| near.iter().any(|r| r.is_match(c))).collect();
        held.sort();
        // « pins »: this place, that item.
        let pinned = pins.iter().filter(|(p, i)| plan["placements"].as_array().into_iter().flatten().any(|x| {
            let name = x["id"].as_str().and_then(|g| names.get(g)).copied().unwrap_or("");
            p.is_match(name) && i.is_match(x["item"].as_str().unwrap_or(""))
        })).count();
        let score = pinned + want.iter().filter(|r| held.iter().any(|(_, i)| r.is_match(i))).count();
        if let Some(folder) = t["out"].as_str() {
            let rows: BTreeMap<String, Value> = plan["placements"].as_array().into_iter().flatten().map(|x| (x["id"].as_str().unwrap_or("").to_string(), json!([names.get(x["id"].as_str().unwrap_or("")), x["item"], x["sphere"]]))).collect();
            std::fs::write(std::path::Path::new(folder).join(format!("{seed}.json")), json!({"seed": seed, "identity": key, "score": score, "placements": rows}).to_string())?;
        }
        best.lock().unwrap().push((score, seed, held.into_iter().map(|(c, i)| format!("{c} = {i}")).collect()));
    } };
    let failed: Vec<String> = std::thread::scope(|t| (0..4).map(|_| t.spawn(work)).collect::<Vec<_>>().into_iter().filter_map(|h| h.join().unwrap().err().map(|e| e.to_string())).collect());
    if !failed.is_empty() { bail!("{}", failed.join("; ")); }
    let mut best = best.into_inner().unwrap();
    best.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for (score, seed, held) in best.into_iter().take(3) { println!("{seed}: {score} of {} wanted\n  {}", want.len() + pins.len(), held.join("\n  ")); }
    Ok(())
}

/// Random inventories: what both sets of rules open together, a line each, to compare with the apworld's Python.
fn both(scan: &Scan, card: usize, draws: usize, changes: &[String]) -> Result<()> {
    let (options, forest) = changed(card, changes)?;
    let key = format!("both|{card}");
    let c = prepare(&WORLD, &options, &scan.groups, &scan.enemies, &key, forest, None, Some(&scan.extra))?;
    println!("{}", json!({"options": options, "open_forest": forest, "seed_key": key}));
    for n in 0..draws {
        let mut rng = DetRandom::derived(&format!("{key}|{n}"));
        let share = 100 + 100 * (n % 10);
        let mut counts: BTreeMap<String, i64> = BTreeMap::new();
        for i in c.pool.iter().filter(|i| c.relevant.contains(*i)) { if rng.below(1000) < share { *counts.entry(i.clone()).or_insert(0) += 1; } }
        let (state, open, _) = c.sweep_both(&HashMap::new(), Some(&counts.clone().into_iter().collect()), false);
        let open: BTreeSet<&str> = open.iter().filter_map(|l| l.strip_prefix("Remake|")).filter(|g| c.shuffled.contains(*g)).collect();
        println!("{}", json!({"counts": counts, "open": open, "won": state.has("Triforce", 1)}));
    }
    Ok(())
}

/// Random inventories, both logics: the places the generator opens although the tracker does not.
fn careful(scan: &Scan, card: usize, draws: usize, changes: &[String]) -> Result<()> {
    let (options, forest) = changed(card, changes)?;
    let key = format!("careful|{card}");
    let plan = plan_within(15, &WORLD, &options, &scan.groups, &scan.enemies, &key, forest, Some(&scan.extra), &|_| {})?;
    let names: HashMap<&str, &str> = plan["checks"].as_array().into_iter().flatten().map(|p| (p["id"].as_str().unwrap_or(""), p["name"].as_str().unwrap_or(""))).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let sum: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());
    let work = || -> Result<()> {
        let c = prepare(&WORLD, &options, &scan.groups, &scan.enemies, &key, forest, None, Some(&scan.extra))?;
        let placed: HashMap<String, String> = c.shuffled.iter().map(|g| (g.clone(), "Rupee (1)".to_string())).collect();
        let mut s = session(&format!("careful-{card}"), &plan, &[], &options)?;
        loop {
            let n = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n >= draws { return Ok(()); }
            let mut rng = DetRandom::derived(&format!("{key}|{n}"));
            // One item in ten to nine in ten.
            let share = 100 + 100 * (n % 9);
            let mut counts: Counts = HashMap::new();
            for i in c.pool.iter().filter(|i| c.relevant.contains(*i)) { if rng.below(1000) < share { *counts.entry(i.clone()).or_insert(0) += 1; } }
            let open = c.sweep(&placed, Some(&counts), false).1;
            let mut start = c.starting.clone();
            for (k, n) in &counts { *start.entry(k.clone()).or_insert(0) += n; }
            let (_, shut) = s.debug_play(&c.logic, &c.base, &placed, start);
            let mut sum = sum.lock().unwrap();
            for g in shut.iter().filter(|g| open.contains(&format!("Remake|{g}"))) { *sum.entry(g.clone()).or_insert(0) += 1; }
        }
    };
    let failed: Vec<String> = std::thread::scope(|t| (0..4).map(|_| t.spawn(work)).collect::<Vec<_>>().into_iter().filter_map(|h| h.join().unwrap().err().map(|e| e.to_string())).collect());
    if !failed.is_empty() { bail!("{}", failed.join("; ")); }
    for (g, n) in sum.into_inner().unwrap() { println!("{n}\t{g}\t{}", names.get(g.as_str()).unwrap_or(&"")); }
    Ok(())
}

/// A plan played to the end with the tracker's rules: context, items by place, finished?, places left closed.
#[allow(clippy::type_complexity)]
fn replay<'a>(scan: &'a Scan, plan: &Value, options: &Map<String, Value>, key: &str, forest: bool) -> Result<(FillContext<'a>, HashMap<String, String>, bool, Vec<String>)> {
    let c = prepare(&WORLD, options, &scan.groups, &scan.enemies, key, forest, None, Some(&scan.extra))?;
    let placed: HashMap<String, String> = plan["placements"].as_array().into_iter().flatten().map(|p| (p["id"].as_str().unwrap_or("").to_string(), p["item"].as_str().unwrap_or("").to_string())).collect();
    let (won, shut) = second_check::play(&c, plan, &placed, options)?;
    Ok((c, placed, won, shut))
}

/// The placements of many solo seeds: [place, name, zone, item, sphere] a check, to count what comes back.
fn variety(scan: &Scan, card: usize, seeds: usize, out: &str, changes: &[String]) -> Result<()> {
    let (options, forest) = changed(card, changes)?;
    let c = prepare(&WORLD, &options, &scan.groups, &scan.enemies, "variety", forest, None, Some(&scan.extra))?;
    // What is open with nothing found yet, and the pool: what an even draw would give.
    let mut start: Vec<String> = c.sweep(&HashMap::new(), None, false).1.iter().filter_map(|l| l.strip_prefix("Remake|").map(String::from)).filter(|g| c.shuffled.contains(g)).collect();
    start.sort();
    let mut important: Vec<&String> = c.relevant.iter().collect();
    important.sort();
    let careful: Vec<&String> = c.shuffled.iter().filter(|g| crate::randomizer::full_randomizer::CAREFUL.contains_key(*g)).collect();
    let head = json!({"start": start, "pool": c.pool, "important": important, "careful": careful, "shuffled": c.shuffled.len()}).to_string();
    let (next, lines, errors) = (AtomicUsize::new(0), Mutex::new(vec![head]), Mutex::new(0usize));
    let t = Instant::now();
    std::thread::scope(|s| for _ in 0..4 { s.spawn(|| loop {
        let n = next.fetch_add(1, Ordering::Relaxed);
        if n >= seeds { break; }
        let key = format!("variety|{n}");
        match plan_within(60, &WORLD, &options, &scan.groups, &scan.enemies, &key, forest, Some(&scan.extra), &|_| {}) {
            Ok(p) => {
                let rows: HashMap<&str, &Value> = p["checks"].as_array().into_iter().flatten().map(|c| (c["id"].as_str().unwrap_or(""), c)).collect();
                let list: Vec<Value> = p["placements"].as_array().into_iter().flatten().map(|x| {
                    let id = x["id"].as_str().unwrap_or("");
                    json!([id, rows.get(id).map(|c| c["name"].clone()), rows.get(id).map(|c| c["zone"].clone()), x["item"], x["sphere"]])
                }).collect();
                lines.lock().unwrap().push(json!({"attempts": p["attempts"], "placements": list}).to_string());
            }
            Err(_) => *errors.lock().unwrap() += 1,
        }
    }); });
    let lines = lines.into_inner().unwrap();
    println!("card {card}: {} seeds, {} failed, {:.1}s", lines.len(), errors.into_inner().unwrap(), t.elapsed().as_secs_f32());
    std::fs::write(out, lines.join("\n"))?;
    Ok(())
}

/// Seeds the generator calls beatable, played with the tracker's rules (the newest in-game findings).
fn finish(scan: &Scan, card: usize, seeds: usize, changes: &[String]) -> Result<()> {
    let (options, forest) = changed(card, changes)?;
    let (next, closed) = (std::sync::atomic::AtomicUsize::new(0), Mutex::new((0usize, BTreeMap::<String, usize>::new(), 0usize)));
    let one = |n: usize| -> Result<()> {
        let key = format!("finish|{card}|{n}");
        // The first plan the generator would keep alone, then the one it gives once the tracker's rules have their say.
        let plan = plan_unchecked(15, &WORLD, &options, &scan.groups, &scan.enemies, &key, forest, Some(&scan.extra), &|_| {})?;
        let (c, placed, won, shut) = replay(scan, &plan, &options, &key, forest)?;
        let again = if won { true } else {
            let plan = plan_within(crate::randomizer::full_randomizer::MAX_ATTEMPTS, &WORLD, &options, &scan.groups, &scan.enemies, &key, forest, Some(&scan.extra), &|_| {})?;
            replay(scan, &plan, &options, &key, forest)?.2
        };
        let names: HashMap<&str, &str> = plan["checks"].as_array().into_iter().flatten().map(|p| (p["id"].as_str().unwrap_or(""), p["name"].as_str().unwrap_or(""))).collect();
        // The first places the generator counts on although the tracker keeps them closed.
        let spheres = c.sweep(&placed, None, false).2;
        let order: Vec<String> = spheres.iter().flatten().filter_map(|l| l.strip_prefix("Remake|")).filter(|g| shut.iter().any(|x| x == g) && c.relevant.contains(&placed[*g])).take(4).map(String::from).collect();
        println!("seed {n}: {}\t{} closed\t{}", if won { "won" } else if again { "drawn again" } else { "STUCK" }, shut.len(),
            if won { String::new() } else { order.iter().map(|g| format!("{} = {}", names.get(g.as_str()).unwrap_or(&""), placed[g])).collect::<Vec<_>>().join("; ") });
        let mut l = closed.lock().unwrap();
        if !won { l.2 += 1; }
        if !again { l.0 += 1; }
        if won { for g in shut { *l.1.entry(names.get(g.as_str()).unwrap_or(&"").to_string()).or_insert(0) += 1; } }
        Ok(())
    };
    let errors: Mutex<Vec<String>> = Mutex::new(vec![]);
    std::thread::scope(|t| for _ in 0..4 { let (next, one, errors) = (&next, &one, &errors); t.spawn(move || loop {
        let n = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n >= seeds { break; }
        if let Err(e) = one(n) { errors.lock().unwrap().push(format!("{n}: {e}")); }
    }); });
    let (stuck, shut, redrawn) = closed.into_inner().unwrap();
    println!("card {card}: {stuck} stuck of {seeds}, {redrawn} drawn again; closed at the end of a won seed: {shut:?}");
    for e in errors.into_inner().unwrap() { println!("error {e}"); }
    Ok(())
}

/// Plays solo seeds of every card a few places at a time and compares, at each step, what the
/// tracker says with what the generator knows. « strict »: reachable for the generator, not shown as
/// possible. « loose »: shown as possible although the (more careful) generator does not count on it.
fn tracker(scan: &Scan, only: &[String]) -> Result<()> {
    use crate::tracker::auto_tracker::empty_snapshot;
    let cards: Vec<usize> = if only.is_empty() { (0..6).collect() } else { only.iter().filter_map(|a| a.parse().ok()).collect() };
    let lines: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());
    let failed: Mutex<Vec<String>> = Mutex::new(vec![]);
    let play = |card: usize| -> Result<String> {
        let (v, x) = crate::gui::newseed::preset_pick(card);
        let options = ro::validate(&v, true)?;
        let key = format!("tracker|{card}");
        let plan = plan_within(15, &WORLD, &options, &scan.groups, &scan.enemies, &key, x.open_forest, Some(&scan.extra), &|_| {})?;
        let c = prepare(&WORLD, &options, &scan.groups, &scan.enemies, &key, x.open_forest, None, Some(&scan.extra))?;
        let item_of: HashMap<String, String> = plan["placements"].as_array().into_iter().flatten().map(|p| (p["id"].as_str().unwrap_or("").to_string(), p["item"].as_str().unwrap_or("").to_string())).collect();
        let names: HashMap<String, String> = plan["checks"].as_array().into_iter().flatten().map(|p| (p["id"].as_str().unwrap_or("").to_string(), p["name"].as_str().unwrap_or("").to_string())).collect();
        let real: Vec<String> = c.logic.referenced.iter().filter(|i| WORLD.item_table.get(*i).and_then(|e| e.get("type")).and_then(|v| v.as_str()).is_some_and(|t| !matches!(t, "Event" | "Shop" | "Drop"))).cloned().collect();
        let mut s = session(&card.to_string(), &plan, &real, &options)?;
        let nodes: HashMap<String, Vec<String>> = s.debug_needs().into_iter().map(|(g, m, _)| (g, m)).collect();
        let mut rng = DetRandom::derived(&key);
        let (mut counts, mut done, mut steps, mut strict, mut loose): (Counts, HashSet<String>, usize, usize, usize) = Default::default();
        loop {
            let (state, found, _) = c.sweep(&HashMap::new(), Some(&counts), false);
            let reach: HashSet<String> = found.into_iter().filter_map(|l| l.strip_prefix("Remake|").map(String::from)).collect();
            let (held, got, all) = (state.counts.clone(), done.clone(), real.clone());
            s.loader = Box::new(move |_| {
                let mut sn = empty_snapshot();
                sn.bools.insert(100, true);
                for g in &got { sn.bools.insert(flag(g), true); }
                for i in &all {
                    let has = held.get(i).copied().unwrap_or(0) as i64;
                    for n in 1..=100 { sn.bools.insert(owned(i, n), n <= has); }
                }
                sn.sha256 = got.len().to_string();
                Ok(sn)
            });
            let sum = s.refresh();
            if !s.logic_error().is_empty() || !sum.status.starts_with("Synced") { bail!("{} {}", sum.status, s.logic_error()); }
            steps += 1;
            for g in &c.shuffled {
                if done.contains(g) { continue; }
                let st = s.check_state(g).access;
                let (open, shown) = (reach.contains(g), st == "available" || st == "partial");
                if open == shown { continue; }
                if open { strict += 1 } else { loose += 1 }
                *lines.lock().unwrap().entry(format!("{}\t{st}\t{}\t{g}\t{}\t{}", if open { "strict" } else { "loose" }, names.get(g).cloned().unwrap_or_default(),
                    c.logic.virtual_.get(&format!("Remake|{g}")).map(|m| m.join(" + ")).unwrap_or_default(), nodes.get(g).map(|m| m.join(" + ")).unwrap_or_default())).or_insert(0) += 1;
            }
            let mut new: Vec<String> = reach.iter().filter(|g| item_of.contains_key(*g) && !done.contains(*g)).cloned().collect();
            if new.is_empty() { break; }
            new.sort();
            // The items that matter come a few at a time.
            let mut room = 2;
            for g in rng.shuffle(&new) {
                let item = &item_of[&g];
                let matters = c.relevant.contains(item);
                if matters && room == 0 { continue; }
                if matters { room -= 1; }
                *counts.entry(item.clone()).or_insert(0) += 1;
                done.insert(g);
            }
        }
        Ok(format!("card {card}: {} places, {} found in {steps} steps, {strict} strict, {loose} loose", c.shuffled.len(), done.len()))
    };
    std::thread::scope(|t| for card in &cards { let (play, failed) = (&play, &failed); t.spawn(move || match play(*card) { Ok(l) => println!("{l}"), Err(e) => failed.lock().unwrap().push(format!("card {card}: {e}")) }); });
    for (l, n) in lines.into_inner().unwrap() { println!("{n}\t{l}"); }
    let failed = failed.into_inner().unwrap();
    if !failed.is_empty() { bail!("{}", failed.join("; ")); }
    Ok(())
}

// ------------------------------------------------------------------ an Archipelago room
type Counts = HashMap<String, i64>;
#[derive(Clone, Debug)]
struct Placed { item: String, owner: usize, advancement: bool }
/// One player: a remake (context, names, pool) or the last one, another game: 60 places, one more
/// row of ten per « Clef » found.
struct Player<'a> { name: String, c: Option<FillContext<'a>>, seed_key: String, options: Map<String, Value>, forest: bool, names: BTreeMap<String, String>, progression: HashSet<String> }
const OTHER_GAME: &str = "Other Game";

impl Player<'_> {
    /// Places in reach with these items, and victory.
    fn reach(&self, counts: &Counts) -> (HashSet<String>, bool) {
        match &self.c {
            Some(c) => {
                let (state, collected, _) = c.sweep(&HashMap::new(), Some(counts), false);
                (c.shuffled.iter().filter(|g| collected.contains(&format!("Remake|{g}"))).cloned().collect(), state.has("Triforce", 1))
            }
            None => { let k = *counts.get("Clef").unwrap_or(&0); (self.names.keys().filter(|g| g[1..].parse::<i64>().unwrap() / 10 <= k).cloned().collect(), k >= 5) }
        }
    }
    fn holds(&self, gid: &str, item: Option<&str>) -> bool {
        match &self.c { Some(c) => c.allowed(&item.map(String::from).unwrap_or_else(|| crate::catalog::ap_items::ap_item("?")), gid).unwrap_or(false), None => true }
    }
    fn in_logic(&self, gid: &str) -> bool { self.c.as_ref().map(|c| c.logic.virtual_.contains_key(&format!("Remake|{gid}"))).unwrap_or(true) }
}

type Placement = HashMap<(usize, String), Placed>;
/// Everything reachable by all the players together from `pool` items in hand.
fn sweep_all(players: &[Player], placed: &Placement, pool: &[Counts]) -> (Vec<HashSet<String>>, Vec<bool>, usize) {
    let mut counts = pool.to_vec();
    let mut done: HashSet<(usize, String)> = HashSet::new();
    let mut last: Vec<(HashSet<String>, bool)> = vec![Default::default(); players.len()];
    let mut dirty = vec![true; players.len()];
    let mut spheres = 0;
    loop {
        for (i, p) in players.iter().enumerate() { if dirty[i] { last[i] = p.reach(&counts[i]); dirty[i] = false; } }
        let mut moved = false;
        for (i, (locs, _)) in last.iter().enumerate() { for g in locs {
            let key = (i, g.clone());
            if done.contains(&key) { continue; }
            if let Some(p) = placed.get(&key) { if p.advancement { *counts[p.owner].entry(p.item.clone()).or_insert(0) += 1; dirty[p.owner] = true; moved = true; } done.insert(key); }
        } }
        if !moved { break; }
        spheres += 1;
    }
    let (a, b) = last.into_iter().unzip();
    (a, b, spheres)
}

/// Archipelago's order: items bound to their dungeon, then the important ones over every world, then the rest.
fn fill(players: &[Player], rng: &mut DetRandom) -> Result<Placement> {
    // Songs shuffled between song places stay in their world (vendored bridge.py).
    let songs = ["Zeldas Lullaby", "Eponas Song", "Sarias Song", "Suns Song", "Song of Time", "Song of Storms", "Minuet of Forest", "Bolero of Fire", "Serenade of Water", "Requiem of Spirit", "Nocturne of Shadow", "Prelude of Light"];
    let mut placed: Placement = HashMap::new();
    let mut bound: Vec<(usize, String)> = vec![];
    let mut main: Vec<(usize, String)> = vec![];
    let mut rest: Vec<(usize, String)> = vec![];
    for (i, p) in players.iter().enumerate() {
        match &p.c {
            Some(c) => for item in &c.pool {
                if c.restricted_dungeon.contains_key(item) || (p.options["shuffle_song_items"] == "shuffled" && songs.contains(&item.as_str())) { bound.push((i, item.clone())); }
                else if p.progression.contains(item) { main.push((i, item.clone())); } else { rest.push((i, item.clone())); }
            },
            None => { for _ in 0..5 { main.push((i, "Clef".into())); } for _ in 0..55 { rest.push((i, "Babiole".into())); } }
        }
    }
    let mut pool: Vec<Counts> = vec![HashMap::new(); players.len()];
    for (i, item) in bound.iter().chain(&main) { if players[*i].progression.contains(item) { *pool[*i].entry(item.clone()).or_insert(0) += 1; } }
    let bound = rng.shuffle(&bound);
    let main = rng.shuffle(&main);
    for (n, (i, item)) in bound.iter().chain(&main).enumerate() {
        let local = n < bound.len();
        let adv = players[*i].progression.contains(item);
        if adv { *pool[*i].get_mut(item).unwrap() -= 1; }
        let (reach, _, _) = if adv { sweep_all(players, &placed, &pool) } else { (players.iter().map(|p| p.names.keys().cloned().collect()).collect(), vec![], 0) };
        let mut free: Vec<(usize, String)> = vec![];
        for (w, p) in players.iter().enumerate() {
            if local && w != *i { continue; }
            for g in &reach[w] { if !placed.contains_key(&(w, g.clone())) && (!adv || p.in_logic(g)) && p.holds(g, if w == *i { Some(item) } else { None }) { free.push((w, g.clone())); } }
        }
        free.sort();
        if free.is_empty() { bail!("no place left for {item} of {}", players[*i].name); }
        let spot = rng.choice(&free).clone();
        placed.insert(spot, Placed { item: item.clone(), owner: *i, advancement: adv });
    }
    let mut free: Vec<(usize, String)> = players.iter().enumerate().flat_map(|(w, p)| p.names.keys().map(move |g| (w, g.clone()))).filter(|k| !placed.contains_key(k)).collect();
    free.sort();
    let mut free = rng.shuffle(&free);
    // As Archipelago's `remaining_fill`: an item without a place takes that of another one, which is
    // placed again (twice at most).
    let mut queue = rng.shuffle(&rest);
    let mut late: Vec<((usize, String), (usize, String))> = vec![];
    let mut swapped: HashMap<(usize, String), usize> = HashMap::new();
    let fits = |k: &(usize, String), it: &(usize, String)| players[k.0].holds(&k.1, if k.0 == it.0 { Some(&it.1) } else { None });
    let mut swaps = 0;
    while let Some(it) = queue.pop() {
        if let Some(at) = free.iter().position(|k| fits(k, &it)) { late.push((free.remove(at), it)); continue; }
        let at = late.iter().position(|(k, old)| swapped.get(old).copied().unwrap_or(0) <= 1 && fits(k, &it)).ok_or_else(|| anyhow!("no place left for {} of {} ({} more); empty: {:?}", it.1, players[it.0].name, queue.len(), free.iter().map(|(w, g)| format!("{} {}", players[*w].name, players[*w].names[g])).collect::<Vec<_>>()))?;
        let (spot, old) = late.remove(at);
        *swapped.entry(old.clone()).or_insert(0) += 1;
        swaps += 1;
        late.push((spot, it));
        queue.push(old);
    }
    if swaps > 0 { println!("{swaps} items moved to make room"); }
    for (spot, (i, item)) in late { placed.insert(spot, Placed { item, owner: i, advancement: false }); }
    if !free.is_empty() { bail!("{} empty places", free.len()); }
    Ok(placed)
}

/// Patch of one player, as the apworld writes it.
fn patch_of(players: &[Player], placed: &Placement, w: usize, scan: &Scan, spheres_of: &HashSet<String>) -> Value {
    let p = &players[w];
    let game = |i: usize| if players[i].c.is_some() { bridge::GAME } else { OTHER_GAME };
    let placements: Map<String, Value> = p.names.keys().map(|g| { let x = &placed[&(w, g.clone())];
        (g.clone(), json!({"item": x.item, "own": x.owner == w, "player": players[x.owner].name, "game": game(x.owner), "progression": x.advancement, "sphere": if spheres_of.contains(g) { json!(1) } else { Value::Null }})) }).collect();
    let mut remote: Vec<(String, Value)> = placed.iter().filter(|((i, _), x)| *i != w && x.owner == w)
        .map(|((i, g), x)| (format!("{i}{g}"), json!({"item": x.item, "location": players[*i].names[g], "player": players[*i].name}))).collect();
    remote.sort_by(|a, b| a.0.cmp(&b.0));
    let ids: Map<String, Value> = p.names.iter().map(|(g, n)| (g.clone(), json!(bridge::stable_id("location", n)))).collect();
    json!({"format": bridge::PATCH_FORMAT, "version": 1, "game": bridge::GAME, "game_build": "x", "world": WORLD.fingerprint(), "scan": bridge::scan_fingerprint(&scan.groups, &scan.enemies, &scan.extra),
        "seed_name": "sim", "slot_name": p.name, "player": w + 1, "seed_key": p.seed_key, "options": p.options, "open_forest": p.forest, "placements": placements,
        "remote": remote.into_iter().map(|r| r.1).collect::<Vec<_>>(), "precollected": [], "location_ids": ids})
}

#[derive(Default)]
struct Room { checked: Vec<HashSet<i64>>, items: Vec<Vec<Value>>, goals: HashSet<usize>, messages: usize, drops: usize, invalid: Vec<String> }
struct Server { room: Mutex<Room>, /// (slot, location id) -> (item id, owner)
    data: HashMap<(usize, i64), (i64, usize)>, names: Vec<String>, games: Vec<&'static str>, keys: Vec<String>, package: Value, drop_every: usize }

impl Server {
    fn check(&self, slot: usize, id: i64) {
        let mut r = self.room.lock().unwrap();
        let Some((item, owner)) = self.data.get(&(slot, id)) else { r.invalid.push(format!("unknown location {id} of {}", self.names[slot])); return };
        if r.checked[slot].insert(id) { r.items[*owner].push(json!({"item": item, "location": id, "player": slot + 1, "flags": 1, "class": "NetworkItem"})); }
    }
    /// One connection, as Archipelago's MultiServer answers it.
    fn serve(&self, stream: std::net::TcpStream) -> Result<()> {
        let mut ws = tungstenite::accept(stream).map_err(|e| anyhow!("{e}"))?;
        ws.get_ref().set_read_timeout(Some(Duration::from_millis(20)))?;
        let send = |ws: &mut tungstenite::WebSocket<std::net::TcpStream>, v: Value| ws.send(tungstenite::Message::Text(v.to_string().into()));
        send(&mut ws, json!([{"cmd": "RoomInfo", "seed_name": "sim", "games": [bridge::GAME, OTHER_GAME], "password": false}]))?;
        let (mut slot, mut index): (Option<usize>, usize) = (None, 0);
        loop {
            if let Some(s) = slot {
                let fresh = { let r = self.room.lock().unwrap(); r.items[s][index..].to_vec() };
                if !fresh.is_empty() { let n = fresh.len(); send(&mut ws, json!([{"cmd": "ReceivedItems", "index": index, "items": fresh}]))?; index += n; }
            }
            let text = match ws.read() {
                Ok(tungstenite::Message::Text(t)) => t,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                Ok(_) => continue,
                Err(e) => return Err(e.into()),
            };
            for p in serde_json::from_str::<Value>(&text)?.as_array().unwrap() {
                match p["cmd"].as_str().unwrap_or("") {
                    "GetDataPackage" => send(&mut ws, json!([{"cmd": "DataPackage", "data": {"games": self.package}}]))?,
                    "Connect" => {
                        let Some(s) = self.names.iter().position(|n| p["name"] == json!(n)) else { send(&mut ws, json!([{"cmd": "ConnectionRefused", "errors": ["InvalidSlot"]}]))?; continue };
                        let players: Vec<Value> = self.names.iter().enumerate().map(|(i, n)| json!({"team": 0, "slot": i + 1, "alias": n, "name": n})).collect();
                        let info: Map<String, Value> = self.names.iter().enumerate().map(|(i, n)| ((i + 1).to_string(), json!({"name": n, "game": self.games[i], "type": 1, "group_members": []}))).collect();
                        let checked: Vec<i64> = self.room.lock().unwrap().checked[s].iter().copied().collect();
                        send(&mut ws, json!([{"cmd": "Connected", "team": 0, "slot": s + 1, "players": players, "missing_locations": [], "checked_locations": checked,
                            "slot_info": info, "hint_points": 0, "slot_data": {"seed_key": self.keys[s]}}]))?;
                        slot = Some(s); index = 0;
                    }
                    "Sync" => index = 0,
                    "LocationChecks" => {
                        let Some(s) = slot else { bail!("checks before Connect") };
                        let n = { let mut r = self.room.lock().unwrap(); r.messages += 1; r.messages };
                        let cut = self.drop_every > 0 && n % self.drop_every == 0;
                        // The line is cut before the message counts, or just after it (no answer).
                        if cut && (n / self.drop_every) % 2 == 0 { self.room.lock().unwrap().drops += 1; return Ok(()); }
                        for id in p["locations"].as_array().unwrap() { self.check(s, id.as_i64().unwrap()); }
                        if cut { self.room.lock().unwrap().drops += 1; return Ok(()); }
                        let ids = p["locations"].clone();
                        send(&mut ws, json!([{"cmd": "RoomUpdate", "checked_locations": ids}]))?;
                    }
                    "StatusUpdate" => if p["status"] == 30 { if let Some(s) = slot { self.room.lock().unwrap().goals.insert(s); } },
                    _ => {}
                }
            }
        }
    }
}

/// The game's side of the mailbox: MainUpdate clears the signal and asks for the event; the event
/// is refused now and then (Link busy), else gives every waiting item once.
#[derive(Clone)]
struct FakeGame(Arc<Mutex<FakeState>>);
struct FakeState { bools: HashMap<u32, bool>, rng: DetRandom, given: HashMap<String, usize>, refused: usize }
impl GameMemory for FakeGame {
    fn bools(&mut self) -> Result<HashMap<u32, bool>, String> {
        let mut s = self.0.lock().unwrap();
        if s.rng.below(40) == 0 { return Err("lecture ratée".into()); }
        Ok(s.bools.clone())
    }
    fn set(&mut self, key: u32, value: bool) -> Result<bool, String> { self.0.lock().unwrap().bools.insert(key, value); Ok(true) }
}

fn room(scan: &Scan, preset: usize, remakes: usize, seed: &str) -> Result<()> {
    let clock = Instant::now();
    let mut rng = DetRandom::derived(&format!("sim|{seed}"));
    let catalogue_items: HashSet<&String> = scan.items.iter().collect();
    let mut players = vec![];
    for i in 0..remakes {
        // The recommended preset for the first two, then the wildest one.
        let (v, x) = crate::gui::newseed::preset_pick(if i == 2 { 2 } else { preset });
        let mut v = v;
        for k in ro::LOCAL_ONLY { v.remove(k); }
        let v = ro::validate(&v, true)?;
        let seed_key = format!("archipelago|{seed}|{}", i + 1);
        let c = prepare(&WORLD, &v, &scan.groups, &scan.enemies, &seed_key, x.open_forest, None, Some(&scan.extra))?;
        let names: BTreeMap<String, String> = c.shuffled.iter().map(|g| Ok((g.clone(), scan.ids.get(g).cloned().ok_or_else(|| anyhow!("{g} is not in the catalogue"))?))).collect::<Result<_>>()?;
        if let Some(bad) = c.pool.iter().find(|i| !catalogue_items.contains(i)) { bail!("{bad} is not in the catalogue"); }
        let progression = c.pool.iter().filter(|i| c.relevant.contains(*i)).cloned().collect();
        players.push(Player { name: format!("Link{}", i + 1), options: v, forest: x.open_forest, seed_key, names, progression, c: Some(c) });
    }
    players.push(Player { name: "Ami".into(), c: None, seed_key: "other".into(), options: Map::new(), forest: false, names: (0..60).map(|n| (format!("o{n:02}"), format!("Coin {n}"))).collect(), progression: ["Clef".to_string()].into() });

    // Fill (Archipelago tries again the same way), then the proof that every world can be finished.
    let mut attempt = 0;
    let placed = loop { attempt += 1; match fill(&players, &mut rng) { Ok(p) => break p, Err(e) if attempt < 10 => println!("fill {attempt}: {e}"), Err(e) => return Err(e) } };
    let none = vec![HashMap::new(); players.len()];
    let (reach, won, spheres) = sweep_all(&players, &placed, &none);
    for (i, p) in players.iter().enumerate() {
        let hidden: Vec<&String> = p.names.keys().filter(|g| p.in_logic(g) && !reach[i].contains(*g)).collect();
        println!("{}: {} places, {} of its important items elsewhere, victory {}, {} out of reach", p.name, p.names.len(),
            placed.iter().filter(|((w, _), x)| *w != i && x.owner == i && x.advancement).count(), won[i], hidden.len());
        if !won[i] || !hidden.is_empty() { bail!("{} is blocked: {hidden:?}", p.name); }
    }
    println!("filled in {attempt} attempt(s), {spheres} spheres, {:.1}s", clock.elapsed().as_secs_f32());

    // What each player imports: the patch, checked and turned back into a seed.
    let mut manifests = vec![];
    for w in 0..remakes {
        let p = &players[w];
        let patch: Value = serde_json::from_str(&patch_of(&players, &placed, w, scan, &reach[w]).to_string())?;
        bridge::check_patch(&patch)?;
        crate::randomizer::full_randomizer::plan_assigned(&WORLD, &p.options, &scan.groups, &scan.enemies, &p.seed_key, &bridge::assigned_items(&patch), p.forest, Some(&scan.extra), &bridge::foreign_labels(&patch), &[], &|_| {})?;
        let records = crate::patching::ap_mailbox::records(patch["remote"].as_array().unwrap())?;
        println!("{}: patch accepted, {} items to receive", p.name, records.len());
        manifests.push(json!({"seed_id": p.seed_key, "archipelago": {"slot_name": p.name, "location_ids": patch["location_ids"]}, "settings": {"archipelago": {"seed_key": p.seed_key}},
            "skips": {"ap_mailbox": {"items": records, "signal": crate::patching::ap_mailbox::SIGNAL}}}));
    }

    let item_id = |i: usize, n: &str| if players[i].c.is_some() { bridge::stable_id("item", n) as i64 } else if n == "Clef" { 1 } else { 2 };
    let loc_id = |i: usize, n: &str| if players[i].c.is_some() { bridge::stable_id("location", n) as i64 } else { 100 + n[5..].parse::<i64>().unwrap() };
    let package = json!({bridge::GAME: {"item_name_to_id": scan.items.iter().map(|n| (n.clone(), json!(bridge::stable_id("item", n)))).collect::<Map<_, _>>(),
            "location_name_to_id": scan.ids.values().map(|n| (n.clone(), json!(bridge::stable_id("location", n)))).collect::<Map<_, _>>()},
        OTHER_GAME: {"item_name_to_id": {"Clef": 1, "Babiole": 2}, "location_name_to_id": players[remakes].names.values().map(|n| (n.clone(), json!(loc_id(remakes, n)))).collect::<Map<_, _>>()}});
    let server = Server { room: Mutex::new(Room { checked: vec![HashSet::new(); players.len()], items: vec![vec![]; players.len()], ..Default::default() }),
        data: placed.iter().map(|((w, g), x)| ((*w, loc_id(*w, &players[*w].names[g])), (item_id(x.owner, &x.item), x.owner))).collect(),
        names: players.iter().map(|p| p.name.clone()).collect(), games: players.iter().map(|p| if p.c.is_some() { bridge::GAME } else { OTHER_GAME }).collect(),
        keys: players.iter().map(|p| p.seed_key.clone()).collect(), package, drop_every: 5 };
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let address = format!("ws://{}", listener.local_addr()?);
    let over = std::sync::atomic::AtomicBool::new(false);
    let limit = Duration::from_secs(150);
    let mut games: Vec<FakeGame> = vec![];
    let mut clients: Vec<ArchipelagoClient> = vec![];
    let mut deliveries: Vec<LiveDelivery> = vec![];
    for (w, m) in manifests.iter().enumerate() {
        let mut bools = HashMap::new();
        bools.insert(crate::catalog::hashing::murmur3(&crate::randomizer::randomizer_core::save_marker(m)), true);
        bools.insert(crate::catalog::hashing::murmur3(crate::patching::ap_mailbox::SIGNAL), false);
        for r in m["skips"]["ap_mailbox"]["items"].as_array().unwrap() { for k in ["recv", "got"] { bools.insert(crate::catalog::hashing::murmur3(r[k].as_str().unwrap()), false); } }
        let game = FakeGame(Arc::new(Mutex::new(FakeState { bools, rng: DetRandom::derived(&format!("game|{seed}|{w}")), given: HashMap::new(), refused: 0 })));
        let mut d = LiveDelivery::new(m, Box::new(game.clone()));
        d.speed = 60.0;
        deliveries.push(d); games.push(game);
        clients.push(ArchipelagoClient::start(m, &address, "", "", Arc::new(|| {})).map_err(|e| anyhow!("{e}"))?);
    }
    std::thread::scope(|scope| -> Result<()> {
        scope.spawn(|| while !over.load(Ordering::Relaxed) {
            match listener.accept() { Ok((s, _)) => { s.set_nonblocking(false).ok(); let sv = &server; scope.spawn(move || { let _ = sv.serve(s); }); } Err(_) => std::thread::sleep(Duration::from_millis(20)) }
        });
        let result = (|| -> Result<()> {
            let signal = crate::catalog::hashing::murmur3(crate::patching::ap_mailbox::SIGNAL);
            let mut done: Vec<HashSet<String>> = vec![HashSet::new(); players.len()];
            let mut have: Vec<Counts> = vec![HashMap::new(); players.len()];
            let mut reach: Vec<(HashSet<String>, bool)> = players.iter().enumerate().map(|(i, p)| p.reach(&have[i])).collect();
            let mut asides = 0;
            let start = Instant::now();
            loop {
                for w in 0..remakes {
                    // The delivery turn of the client, then the game's.
                    let _ = deliveries[w].step(&clients[w].received_keys());
                    asides += deliveries[w].deliverer.take_stuck().len();
                    let mut got = vec![];
                    { let mut g = games[w].0.lock().unwrap();
                        if g.bools.get(&signal) == Some(&true) {
                            g.bools.insert(signal, false);
                            if g.rng.below(3) == 0 { g.refused += 1; } else {
                                for r in manifests[w]["skips"]["ap_mailbox"]["items"].as_array().unwrap() {
                                    let (rk, gk) = (crate::catalog::hashing::murmur3(r["recv"].as_str().unwrap()), crate::catalog::hashing::murmur3(r["got"].as_str().unwrap()));
                                    if g.bools[&rk] { g.bools.insert(rk, false); if !g.bools[&gk] { g.bools.insert(gk, true); *g.given.entry(r["key"].as_str().unwrap().into()).or_insert(0) += 1; got.push(r["item"].as_str().unwrap().to_string()); } }
                                }
                            }
                        }
                    }
                    // Link opens a few of the places in reach.
                    let mut free: Vec<String> = reach[w].0.iter().filter(|g| !done[w].contains(*g)).cloned().collect();
                    free.sort();
                    for g in rng.shuffle(&free).into_iter().take(rng.below(6)) {
                        let x = &placed[&(w, g.clone())];
                        if x.owner == w { got.push(x.item.clone()); }
                        done[w].insert(g);
                    }
                    if !got.is_empty() { for i in got { *have[w].entry(i).or_insert(0) += 1; } reach[w] = players[w].reach(&have[w]); }
                    if reach[w].1 { for g in players[w].names.keys().filter(|g| !players[w].in_logic(g)) { done[w].insert(g.clone()); } }
                    clients[w].update(&done[w], reach[w].1);
                }
                // The friend's game answers to the server directly.
                { let w = remakes;
                    let keys = server.room.lock().unwrap().items[w].iter().filter(|i| i["item"] == 1).count() as i64;
                    let (r, _) = players[w].reach(&[("Clef".to_string(), keys)].into());
                    let next: Vec<String> = r.into_iter().filter(|g| !done[w].contains(g)).take(1).collect();
                    for g in next { server.check(w, loc_id(w, &players[w].names[&g])); done[w].insert(g); }
                }
                let r = server.room.lock().unwrap();
                let all = (0..players.len()).all(|w| r.checked[w].len() == players[w].names.len()) && r.goals.len() == remakes;
                drop(r);
                let delivered = (0..remakes).all(|w| games[w].0.lock().unwrap().given.len() == deliveries[w].deliverer.records.len());
                if all && delivered { println!("game finished by everyone in {:.0}s", start.elapsed().as_secs_f32()); break; }
                if start.elapsed() > limit { println!("STUCK after {limit:?}"); break; }
                std::thread::sleep(Duration::from_millis(40));
            }
            let r = server.room.lock().unwrap();
            let mut bad = r.invalid.clone();
            for w in 0..players.len() { println!("{}: {}/{} checks known by the server", players[w].name, r.checked[w].len(), players[w].names.len()); if r.checked[w].len() != players[w].names.len() { bad.push(format!("{} lacks checks", players[w].name)); } }
            for w in 0..remakes {
                let g = games[w].0.lock().unwrap();
                let twice = g.given.values().filter(|n| **n > 1).count();
                println!("{}: {}/{} received items in the game, {twice} given twice, {} refused at first, goal {}", players[w].name, g.given.len(), deliveries[w].deliverer.records.len(), g.refused, r.goals.contains(&w));
                if twice > 0 || g.given.len() != deliveries[w].deliverer.records.len() || !r.goals.contains(&w) { bad.push(format!("{}: delivery or goal", players[w].name)); }
            }
            println!("{} check messages, line cut {} times, {asides} items set aside then given", r.messages, r.drops);
            if bad.is_empty() { println!("NO BLOCKING POINT"); Ok(()) } else { bail!("problems: {bad:?}") }
        })();
        over.store(true, Ordering::Relaxed);
        for c in &clients { c.stop(); }
        if result.is_err() { for c in &clients { for l in c.summary().log.iter().rev().take(6) { println!("log: {l}"); } } }
        // Open connections end when their client leaves.
        clients.clear();
        result
    })
}

// ------------------------------------------------------------------ a real Archipelago
fn make(scan: &Scan, folder: &std::path::Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let catalog = crate::archipelago::apworld::build_catalog(&WORLD, &scan.groups, &scan.enemies, &scan.extra, crate::randomizer::randomizer_core::BUILD, &|_| {})?;
    crate::archipelago::apworld::write_apworld(&catalog, &folder.join("oot_remake.apworld"))?;
    for (i, name) in [(3, "Archi"), (4, "ArchiPlus"), (2, "Melange")] {
        let (mut v, x) = crate::gui::newseed::preset_pick(i);
        for k in ro::LOCAL_ONLY { v.remove(k); }
        std::fs::write(folder.join(format!("{name}.yaml")), bridge::player_yaml(&v, x.open_forest, name)? + "  progression_balancing: 50\n")?;
    }
    println!("{} locations, {} items", catalog["locations"].as_object().unwrap().len(), catalog["items"].as_array().unwrap().len());
    Ok(())
}

/// The checks `build_full` makes before composing, then the plan. Returns the patch and its manifest.
fn import(scan: &Scan, path: &str) -> Result<(Value, Value)> {
    let patch = bridge::load_patch(std::path::Path::new(path))?;
    let settings = crate::randomizer::randomizer_core::settings_from_patch(patch.as_object().unwrap(), false)?;
    settings.validate_supported()?;
    if patch["game_build"] != crate::randomizer::randomizer_core::BUILD || patch["world"].as_str() != Some(WORLD.fingerprint().as_str())
        || patch["scan"].as_str() != Some(bridge::scan_fingerprint(&scan.groups, &scan.enemies, &scan.extra).as_str()) { bail!("{path}: made with another apworld"); }
    let starting: Vec<String> = patch["precollected"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
    let plan = crate::randomizer::full_randomizer::plan_assigned(&WORLD, settings.full.as_ref().unwrap(), &scan.groups, &scan.enemies, patch["seed_key"].as_str().unwrap(),
        &bridge::assigned_items(&patch), settings.open_forest, Some(&scan.extra), &bridge::foreign_labels(&patch), &starting, &|_| {})?;
    let records = crate::patching::ap_mailbox::records(patch["remote"].as_array().unwrap())?;
    let checks = patch["placements"].as_object().unwrap().len();
    println!("{}: patch accepted, {checks} checks, {} planned, {} items of other players here, {} to receive", patch["slot_name"].as_str().unwrap_or("?"),
        plan["placements"].as_array().map(|a| a.len()).unwrap_or(0), bridge::foreign_labels(&patch).len(), records.len());
    let manifest = json!({"seed_id": patch["seed_key"], "archipelago": {"slot_name": patch["slot_name"], "location_ids": patch["location_ids"]},
        "settings": {"archipelago": {"seed_key": patch["seed_key"]}}, "skips": {"ap_mailbox": {"items": records, "signal": crate::patching::ap_mailbox::SIGNAL}}});
    Ok((patch, manifest))
}

fn play(scan: &Scan, address: &str, paths: &[String]) -> Result<()> {
    if paths.is_empty() { bail!("no patch"); }
    use crate::catalog::hashing::murmur3;
    struct One<'a> { patch: Value, records: Vec<Value>, c: FillContext<'a>, game: FakeGame, delivery: LiveDelivery, client: ArchipelagoClient, have: Counts, done: HashSet<String>, connected: bool }
    let signal = murmur3(crate::patching::ap_mailbox::SIGNAL);
    let mut rng = DetRandom::derived(address);
    let mut all = vec![];
    for (w, path) in paths.iter().enumerate() {
        let (patch, m) = import(scan, path)?;
        let options = ro::validate(patch["options"].as_object().unwrap(), true)?;
        let c = prepare(&WORLD, &options, &scan.groups, &scan.enemies, patch["seed_key"].as_str().unwrap(), patch["open_forest"].as_bool().unwrap(), None, Some(&scan.extra))?;
        let records = m["skips"]["ap_mailbox"]["items"].as_array().unwrap().clone();
        let mut bools: HashMap<u32, bool> = [(murmur3(&crate::randomizer::randomizer_core::save_marker(&m)), true), (signal, false)].into();
        for r in &records { for k in ["recv", "got"] { bools.insert(murmur3(r[k].as_str().unwrap()), false); } }
        let game = FakeGame(Arc::new(Mutex::new(FakeState { bools, rng: DetRandom::derived(&format!("game|{w}")), given: HashMap::new(), refused: 0 })));
        let mut delivery = LiveDelivery::new(&m, Box::new(game.clone()));
        delivery.speed = 60.0;
        let mut have = Counts::new();
        for i in patch["precollected"].as_array().unwrap() { *have.entry(i.as_str().unwrap().into()).or_insert(0) += 1; }
        let client = ArchipelagoClient::start(&m, address, "", "", Arc::new(|| {})).map_err(|e| anyhow!("{e}"))?;
        all.push(One { patch, records, c, game, delivery, client, have, done: HashSet::new(), connected: false });
    }
    let start = Instant::now();
    let finished = loop {
        let mut over = true;
        for p in all.iter_mut() {
            let s = p.client.summary();
            if s.fatal { bail!("{}: {}", p.client.slot_name, s.status); }
            p.connected |= s.connected;
            let _ = p.delivery.step(&p.client.received_keys());
            let mut got = vec![];
            { let mut g = p.game.0.lock().unwrap();
                if g.bools.get(&signal) == Some(&true) {
                    g.bools.insert(signal, false);
                    if g.rng.below(3) == 0 { g.refused += 1; } else { for r in &p.records {
                        let (rk, gk) = (murmur3(r["recv"].as_str().unwrap()), murmur3(r["got"].as_str().unwrap()));
                        if g.bools[&rk] { g.bools.insert(rk, false); if !g.bools[&gk] { g.bools.insert(gk, true); *g.given.entry(r["key"].as_str().unwrap().into()).or_insert(0) += 1; got.push(r["item"].as_str().unwrap().to_string()); } }
                    } }
                }
            }
            for i in got { *p.have.entry(i).or_insert(0) += 1; }
            let (state, collected, _) = p.c.sweep_both(&HashMap::new(), Some(&p.have), false);
            let won = state.has("Triforce", 1);
            let mut free: Vec<String> = p.c.shuffled.iter().filter(|g| !p.done.contains(*g) && (won || collected.contains(&format!("Remake|{g}")))).cloned().collect();
            free.sort();
            for g in rng.shuffle(&free).into_iter().take(12) {
                let x = &p.patch["placements"][&g];
                if x["own"] == true { *p.have.entry(x["item"].as_str().unwrap().into()).or_insert(0) += 1; }
                p.done.insert(g);
            }
            p.client.update(&p.done, won);
            let given = p.game.0.lock().unwrap().given.len();
            over &= p.connected && won && s.goal && p.done.len() == p.c.shuffled.len() && s.checks == s.total && given == p.records.len();
        }
        if over { break true; }
        if start.elapsed() > Duration::from_secs(100) { break false; }
        std::thread::sleep(Duration::from_millis(60));
    };
    std::thread::sleep(Duration::from_secs(1));
    for p in &all {
        let (s, g) = (p.client.summary(), p.game.0.lock().unwrap());
        println!("{}: {}; {}/{} checks sent, {}/{} items received in the game, {} twice, {} refused at first, goal {}", p.client.slot_name, s.status, p.done.len(), p.c.shuffled.len(),
            g.given.len(), p.records.len(), g.given.values().filter(|n| **n > 1).count(), g.refused, s.goal);
        println!("  sees: {}", s.players.iter().map(|x| format!("{} {:?} {:?}", x.name, x.checks, x.presence)).collect::<Vec<_>>().join(", "));
        for l in s.log.iter().filter(|l| l.contains("refus") || l.contains("Déconnecté") || l.contains("Warning")).take(5) { println!("  log: {l}"); }
        for l in s.log.iter().rev().take(3) { println!("  last: {l}"); }
        if g.given.values().any(|n| *n > 1) { bail!("an item was given twice"); }
    }
    println!("{} in {:.0}s", if finished { "finished by everyone" } else { "STUCK" }, start.elapsed().as_secs_f32());
    if finished { Ok(()) } else { bail!("not finished") }
}
