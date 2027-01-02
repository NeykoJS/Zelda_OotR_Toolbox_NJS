//! Developer checks against the Python reference (`--dev <command>`), not shown in the GUI.
use crate::formats::{byml, nup::Nup, resources};
use sha2::{Digest, Sha256};
use std::path::Path;

fn hexsha(b: &[u8]) -> String { hex::encode(Sha256::digest(b)) }

pub fn run(args: &[String]) -> i32 {
    let r = match args.first().map(|s| s.as_str()) {
        Some("byml") => byml_hashes(args),
        Some("evfl") => evfl_hashes(args),
        Some("ainb") => ainb_hashes(args),
        Some("msbt") => msbt_hashes(args),
        Some("ainbjson") => { let raw = std::fs::read(&args[1]).map_err(anyhow::Error::from); raw.and_then(|r| crate::ainb::load_dict(&r)).map(|d| println!("{}", crate::ainb::dumps(&d))) }
        Some("scan") => scan_dump(args),
        Some("trackdump") => track_dump(args),
        // lostitems <seed folder> <save account> <backups folder>: put the lost items of these saves back.
        Some("lostitems") if args.len() == 4 => crate::randomizer::lost_items::recover(Path::new(&args[1]), &[args[2].clone().into()], Path::new(&args[3]))
            .map(|n| println!("{n} source(s) remise(s)")),
        // adultmaps <seed folder> <save account> <backups folder>: put the maps of these adult starts back.
        Some("adultmaps") if args.len() == 4 => crate::randomizer::lost_items::recover_adult_maps(Path::new(&args[1]), &[args[2].clone().into()], Path::new(&args[3]))
            .map(|n| println!("{n} sauvegarde(s) réparée(s)")),
        // <seed folder or catalogue>: what decides every check of the tracker.
        Some("trackneeds") => (|| -> anyhow::Result<()> {
            let src = Path::new(&args[1]);
            let vanilla = if src.is_file() { Some(crate::pyjson::read(src)?) } else { None };
            let mut s = crate::tracker::auto_tracker::TrackerSession::new(src, "needs", "", None, Some(&std::env::temp_dir().join("trackdump-manual")), vanilla.as_ref())?;
            let rows: std::collections::HashMap<String, serde_json::Value> = s.checks.iter().map(|c| (c["id"].as_str().unwrap_or("").to_string(), c.clone())).collect();
            let kinds = s.metadata.as_ref().map(|m| m["checks"].clone()).unwrap_or_default();
            for (id, members, needs) in s.debug_needs() {
                println!("{id}\t{}\t{}\t{}\t{}\t{}", rows[&id]["name"].as_str().unwrap_or(""), rows[&id]["randomized"] == true, kinds[&id]["logic"].as_str().unwrap_or("-"), members.join(" + "), needs.join(", "));
            }
            Ok(())
        })(),
        Some("plan") => plan_dump(args),
        Some("zcheck") => zcheck(args),
        Some("patches") => patch_dump(args),
        Some("genfull") => gen_full(args),
        Some("gen") => gen_trace(args),
        Some("genck") => gen_checkpoint(args),
        Some("genseed") => gen_seed(args),
        Some("comfort") => comfort(args),
        Some("apmock") => ap_mock(),
        // deathlink <server> <.aprmk>...: each player's client over a made-up game, then each one dies in turn.
        Some("friend") => friend(&args[1], &args[2], &args[3..]),
        Some("deathlink") => death_link(&args[1], &args[2..]),
        Some("overlay") => crate::gui::ingame_window::dev(args),
        Some("minimap") => crate::gui::minimap::dev(args),
        Some("sim") => crate::dev_sim::run(args),
        Some("qol") => crate::randomizer::qol_install::install_qol(std::path::Path::new(&args[1]), std::path::Path::new(&args[2]), args[3] == "1", args[4] == "1", args[5] == "1", &|m| eprintln!("{m}")).map(|(d, w)| println!("{} {:?}", d.display(), w)),
        // stuck <seed folder> <save> [item=count ...]: the whole seed played as in Archipelago: every open check
        // done, and each time Link is stuck, what « Tu es bloqué » says, then that item given.
        Some("stuck") => (|| -> anyhow::Result<()> {
            let mut s = crate::tracker::auto_tracker::TrackerSession::new(Path::new(&args[1]), "stuck", &args[2], None, Some(&std::env::temp_dir().join("trackdump-manual")), None)?;
            s.ghosts = crate::gui::tracker::ghosts(&s.checks);
            println!("{}", s.refresh().status);
            let mut owned: std::collections::HashMap<String, usize> = args[3..].iter().filter_map(|a| a.split_once('=')).map(|(i, n)| (i.to_string(), n.parse().unwrap_or(1))).collect();
            let all: Vec<String> = s.checks.iter().filter(|c| c["randomized"] == true).filter_map(|c| c["id"].as_str().map(String::from)).collect();
            let mut left: Vec<&str> = all.iter().map(|g| g.as_str()).collect();
            loop {
                let t = std::time::Instant::now();
                let open = s.open_now(&left, Some(&owned));
                left.retain(|g| !open.contains(*g));
                let Some(unsure) = s.dead_end(&left, Some(&owned)) else { println!("{} done, {} left: not stuck", open.len(), left.len()); break };
                let best = s.best_missing(&left, Some(&owned));
                println!("{} done, {} left, {unsure} unsure, best {best:?} ({:.2} s)", open.len(), left.len(), t.elapsed().as_secs_f32());
                let Some((item, level, n)) = best else { break };
                owned.insert(item, level as usize);
                anyhow::ensure!(s.open_now(&left, Some(&owned)).len() >= n, "fewer checks open than told");
            }
            Ok(())
        })(),
        // alone <seed folder> <save>: a seed of Archipelago played without the other players: each check done on the way,
        // then what Link has (« = ») once nothing is left to do, for a save that shows « Tu es bloqué ».
        Some("alone") => (|| -> anyhow::Result<()> {
            let mut s = crate::tracker::auto_tracker::TrackerSession::new(Path::new(&args[1]), "alone", &args[2], None, Some(&std::env::temp_dir().join("trackdump-manual")), None)?;
            s.ghosts = crate::gui::tracker::ghosts(&s.checks);
            s.refresh();
            let mut owned: std::collections::HashMap<String, usize> = Default::default();
            let all: Vec<String> = s.checks.iter().filter(|c| c["randomized"] == true).filter_map(|c| c["id"].as_str().map(String::from)).collect();
            let mut left: Vec<&str> = all.iter().map(|g| g.as_str()).collect();
            loop {
                let open = s.open_now(&left, Some(&owned));
                if open.is_empty() { break; }
                left.retain(|g| !open.contains(*g));
                for g in &open {
                    println!("{g}");
                    let p = &s.manifest["settings"]["archipelago"]["placements"][g];
                    if p["own"] == true { *owned.entry(p["item"].as_str().unwrap_or("").into()).or_insert(0) += 1; }
                }
            }
            for (i, n) in &owned { println!("{i}={n}"); }
            eprintln!("{} left, unsure {:?}, best {:?}", left.len(), s.dead_end(&left, Some(&owned)), s.best_missing(&left, Some(&owned)));
            Ok(())
        })(),
        Some("unlocks") => (|| -> anyhow::Result<()> {
            use crate::tracker::auto_tracker::*;
            let dir = std::path::Path::new(&args[1]);
            let mut s = TrackerSession::new(dir, "bench", "x", None, Some(&std::env::temp_dir().join("oot-bench")), None)?;
            let marker = s.metadata.as_ref().and_then(|m| m.get("seed_marker")).map(|v| v.as_u64().or(v.as_i64().map(|x| x as u64)).or(v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0)).unwrap_or(0) as u32;
            s.loader = Box::new(move |_| { let mut sn = empty_snapshot(); sn.bools.insert(marker, true); sn.sha256 = "b".into(); Ok(sn) });
            let t = std::time::Instant::now();
            let sum = s.refresh();
            println!("refresh {:.2}s: {} available, {} blocked ({})", t.elapsed().as_secs_f32(), sum.available, sum.blocked, sum.status);
            for (item, gids) in s.unlocks().iter().take(10) { println!("  {item}: {}", gids.len()); }
            let night = s.checks.iter().filter(|c| s.is_night(c["id"].as_str().unwrap_or(""))).count();
            println!("night checks: {night}");
            Ok(())
        })(),
        // Every check of the 100 % catalogue: its state with nothing, then with every known item.
        Some("audit") => (|| -> anyhow::Result<()> {
            use crate::tracker::auto_tracker::*;
            let cat = crate::pyjson::read(std::path::Path::new(&args[1]))?;
            let mut runs = vec![];
            for full in [false, true] {
                let mut s = TrackerSession::new(&std::env::temp_dir(), "audit", "x", None, Some(&std::env::temp_dir().join("oot-audit")), Some(&cat))?;
                let inv: Vec<u32> = s.metadata.as_ref().and_then(|m| m["inventory"].as_array().cloned()).unwrap_or_default().iter()
                    .map(|r| r["hash"].as_u64().or(r["hash"].as_str().and_then(|x| x.parse().ok())).unwrap_or(0) as u32).collect();
                let num = |v: &serde_json::Value| v.as_u64().or(v.as_str().and_then(|x| x.parse().ok())).unwrap_or(0) as u32;
                let keys = s.metadata.as_ref().and_then(|m| m["keys"].as_array().cloned()).unwrap_or_default();
                // Every check done: their items are proven that way.
                let tokens: Vec<u64> = s.metadata.as_ref().and_then(|m| m["checks"].as_object().cloned()).unwrap_or_default().values()
                    .filter_map(|r| r["collection"]["hash"].as_str().and_then(|x| x.parse().ok())).collect();
                let counters: Vec<u32> = s.metadata.as_ref().and_then(|m| m["checks"].as_object().cloned()).unwrap_or_default().values()
                    .filter(|r| r["collection"]["type"] == "key_count").map(|r| num(&r["collection"]["found"])).collect();
                let done: Vec<u32> = s.metadata.as_ref().and_then(|m| m["checks"].as_object().cloned()).unwrap_or_default().values().flat_map(|r| {
                    let c = &r["collection"];
                    if c["type"] == "bool" { vec![num(&c["hash"])] } else { c["hashes"].as_array().map(|a| a.iter().map(num).collect()).unwrap_or_default() }
                }).collect();
                s.loader = Box::new(move |_| { let mut sn = empty_snapshot(); sn.ints_unknown = false;
                    for h in &done { sn.bools.insert(*h, full); }
                    for h in &counters { sn.ints.insert(*h, if full { 20 } else { 0 }); }
                    for k in &keys {
                        sn.ints.insert(num(&k["small"]["found"]), if full { 20 } else { 0 });
                        sn.bools.insert(num(&k["boss"]["hash"]), full);
                    }
                    if full { sn.bool64.extend(tokens.iter().copied()); }
                    for h in &inv { sn.bools.insert(*h, full); } sn.sha256 = if full { "f".into() } else { "e".into() }; Ok(sn) });
                eprintln!("{}", s.refresh().status);
                if full { for (k, l) in s.debug_regions() { let mut l = l; l.sort(); eprintln!("## {k} ({}): {}", l.len(), l.join(", ")); } }
                runs.push(s);
            }
            for c in runs[0].checks.clone() {
                let id = c["id"].as_str().unwrap_or("");
                let en = c["name"].as_str().unwrap_or("");
                let row = runs[0].metadata.as_ref().and_then(|m| m["checks"].get(id)).cloned().unwrap_or_default();
                println!("{id}\t{en}\t{}\t{}\t{}\t{}\t{}\t{}", c["zone"].as_str().unwrap_or(""), row["logic"].as_str().unwrap_or(""),
                    runs[0].check_state(id).access, runs[1].check_state(id).access, if runs[0].is_night(id) { "night" } else { "" }, TrackerSession::logic_location(id, Some(&row)).unwrap_or_default());
            }
            Ok(())
        })(),
        Some("play") => (|| -> anyhow::Result<()> {
            let ls = crate::longshot4::discover(std::path::Path::new(&args[1])).ok_or_else(|| anyhow::anyhow!("no Longshot"))?;
            println!("builder: {:?} profile {:?}", crate::longshot4::builder_exe(&ls), ls.profile_dir);
            let (tx, rx) = std::sync::mpsc::channel();
            crate::longshot4::play(&ls, move |e| { let _ = tx.send(e); })?;
            let t = std::time::Instant::now();
            while let Ok(e) = rx.recv() { println!("{:>6.1}s {e:?}", t.elapsed().as_secs_f32()); if matches!(e, crate::longshot4::PlayEvent::Ready | crate::longshot4::PlayEvent::Ended(..) | crate::longshot4::PlayEvent::Failed(_)) { break; } }
            Ok(())
        })(),
        Some("icons") => (|| -> anyhow::Result<()> {
            let t = std::time::Instant::now();
            let failed = crate::tracker::icons::extract(std::path::Path::new(&args[1]))?;
            let names = crate::tracker::icons::all_names();
            let missing: Vec<&str> = names.iter().copied().filter(|n| !crate::tracker::icons::path(n).is_file()).collect();
            println!("icons: {} names, {failed} failed in {:?}, missing {:?} -> {}", names.len(), t.elapsed(), missing, crate::tracker::icons::dir().display());
            Ok(())
        })(),
        // <map index> <catalogue or checks.json>: where the tracker puts every check.
        Some("placelist") => (|| -> anyhow::Result<()> {
            use crate::tracker::{map_index as mi, places};
            let index: serde_json::Value = serde_json::from_slice(&std::fs::read(&args[1])?)?;
            let cat = crate::pyjson::read(Path::new(&args[2]))?;
            let list = cat["checks"].as_array().cloned().unwrap_or_default();
            let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
            let zones: Vec<String> = list.iter().map(|c| places::zone_of(c["name"].as_str().unwrap_or(""), c["zone"].as_str().unwrap_or(""))).collect();
            let hashes: Vec<String> = list.iter().map(|c| text(&cat["tracking"]["checks"][c["id"].as_str().unwrap_or("")]["collection"]["hash"])).collect();
            let rows: Vec<places::Row> = list.iter().enumerate().map(|(i, c)| places::Row { id: c["id"].as_str().unwrap_or(""), name: c["name"].as_str().unwrap_or(""), zone: &zones[i], hash: &hashes[i] }).collect();
            let found = places::build(&index, &rows);
            for r in &rows {
                let Some(l) = found.get(r.id) else { println!("{}", serde_json::json!([r.id, r.name, r.zone])); continue };
                for p in l { println!("{}", serde_json::json!([r.id, r.name, r.zone, p.map, p.x, p.y, p.z, mi::floor_at(&index["layouts"][&p.map], Some(p.y)), p.real.map(|q| [q.0, q.1])])); }
            }
            Ok(())
        })(),
        // <game file> <folder>: what is needed to check the places off the PC (no picture leaves: masks only).
        Some("placedata") => place_data(args),
        // [seconds]: where the running game says Link is, twice a second, and every position that moved.
        Some("livepos") => live_pos(args),
        // <seconds> [the seed's folder in mods]: each change of what the DeathLink reads in the running game (life, pauses, game over, seed's mark).
        Some("deathwatch") => death_watch(args),
        // <game.nup> <flag, by its hash or its name>...: the flag's name, its place in the game's list, and every file and event that uses it.
        Some("flaguse") => flag_use(args),
        // <folder of placedata>: the index made again from it, off the PC.
        Some("placeindex") => (|| -> anyhow::Result<()> {
            use crate::tracker::map_index as mi;
            let doc = |n: &str| -> anyhow::Result<serde_json::Value> { Ok(serde_json::from_slice(&std::fs::read(Path::new(&args[1]).join(n))?)?) };
            let (mut index, raw, actors) = (doc("index.json")?, doc("raw.json")?, doc("actors.json")?);
            let xyz = |v: &serde_json::Value| Some([v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?]);
            let mut seen = mi::Seen::default();
            for (path, list) in actors.as_object().into_iter().flatten() {
                for a in list.as_array().into_iter().flatten() {
                    let Some(p) = xyz(&a[2]) else { continue };
                    seen.add(path, a[0].as_str().unwrap_or(""), &a[1].as_str().map(String::from).unwrap_or_else(|| a[1].to_string()), p, xyz(&a[3]), Some(&a[4]));
                }
            }
            seen.finish();
            seen.add_people(index["checks"].as_object_mut().unwrap());
            index["icons"] = mi::game_icons(&raw["param"]).into();
            let mut layouts = index["layouts"].as_object().cloned().unwrap_or_default();
            index["rooms"] = mi::rooms_of(&raw["param"], seen.rooms, &mut layouts).into();
            index["layouts"] = layouts.into();
            index["holes"] = seen.holes.into();
            index["format"] = mi::FORMAT.into();
            println!("{index}");
            Ok(())
        })(),
        Some("mapindex") => (|| -> anyhow::Result<()> {
            use crate::tracker::map_index as mi;
            let nup = std::path::Path::new(&args[1]);
            let t = std::time::Instant::now();
            let index = mi::ensure_index(nup, &|m| eprintln!("{m}"))?;
            println!("index {:.1}s: {} checks, {} maps, {} layouts", t.elapsed().as_secs_f32(), index["checks"].as_object().unwrap().len(),
                index["maps"].as_object().unwrap().len(), index["layouts"].as_object().unwrap().len());
            let game = crate::game::gamefs::GameFs::open(nup)?;
            for key in &args[2..] {
                let l = &index["layouts"][key.as_str()];
                let (m, b) = if let Some(p) = l["picture"].as_str() { (p.to_string(), None) } else {
                    let f = &l["floors"][0]; (f["picture"].as_str().unwrap_or("").to_string(), f["back"].as_str().map(String::from)) };
                let t = std::time::Instant::now();
                let p = mi::make_picture(&game, &m, b.as_deref())?;
                println!("{key}: {} in {:.1}s, frame {:?}", p.display(), t.elapsed().as_secs_f32(), mi::frame(l));
            }
            Ok(())
        })(),
        Some("apyaml") => (|| -> anyhow::Result<()> {
            let s = crate::randomizer::new_seed::page_settings(&args[1], "x")?;
            print!("{}", crate::archipelago::bridge::player_yaml(s.full.as_ref().unwrap(), s.open_forest, &args[2])?);
            Ok(())
        })(),
        Some("apworld") => (|| -> anyhow::Result<()> {
            let game = crate::game::gamefs::GameFs::open(Path::new(&args[1]))?;
            let t = std::time::Instant::now();
            crate::archipelago::apworld::build_apworld(&game, Path::new(&args[2]), None, &|m| eprintln!("{m}"))?;
            eprintln!("apworld {:.1}s", t.elapsed().as_secs_f64());
            Ok(())
        })(),
        Some(c) => Err(anyhow::anyhow!("unknown dev command {c}")),
        None => Err(anyhow::anyhow!("dev command expected")),
    };
    match r { Ok(()) => 0, Err(e) => { eprintln!("error: {e:#}"); 1 } }
}

/// `byml <nup> <filter> <limit>`: sha256 of dump(load(member)) for matching .byml.zs members.
fn byml_hashes(args: &[String]) -> anyhow::Result<()> {
    let nup = Nup::open(Path::new(&args[1]))?;
    let filter = args.get(2).cloned().unwrap_or_default();
    let limit: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(50);
    let dicts = resources::dictionaries(&nup)?;
    let mut n = 0;
    for path in &nup.order {
        if !path.ends_with(".byml.zs") || !path.contains(&filter) { continue; }
        let raw = resources::decompress(&nup.read(path)?, &dicts)?;
        let doc = byml::load(&raw)?;
        let out = byml::dump(&doc);
        println!("{path} {} {}", hexsha(&raw), hexsha(&out));
        n += 1;
        if n >= limit { break; }
    }
    Ok(())
}

/// `evfl <nup> <filter> <limit>`: sha256 of the re-written flow of each .bfevfl.zs member.
fn evfl_hashes(args: &[String]) -> anyhow::Result<()> {
    let nup = Nup::open(Path::new(&args[1]))?;
    let filter = args.get(2).cloned().unwrap_or_default();
    let limit: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(50);
    let dicts = resources::dictionaries(&nup)?;
    let mut n = 0;
    for path in &nup.order {
        if !path.ends_with(".bfevfl.zs") || !path.contains(&filter) { continue; }
        let raw = resources::decompress(&nup.read(path)?, &dicts)?;
        match crate::evfl::EventFlow::read(&raw).and_then(|f| f.write()) {
            Ok(out) => println!("{path} {}", hexsha(&out)),
            Err(e) => println!("{path} ERR {e}"),
        }
        n += 1;
        if n >= limit { break; }
    }
    Ok(())
}
/// `ainb <nup> <filter> <limit> [packs]`: sha256 of the dict (Python json form) and
/// of the re-written binary for each AINB, plain members or inside .pack.zs archives.
fn ainb_hashes(args: &[String]) -> anyhow::Result<()> {
    let nup = Nup::open(Path::new(&args[1]))?;
    let filter = args.get(2).cloned().unwrap_or_default();
    let limit: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(50);
    let packs = args.get(4).map(|s| s == "packs").unwrap_or(false);
    let mut n = 0;
    let mut one = |name: &str, raw: &[u8]| {
        let line = match crate::ainb::load_dict(raw) {
            Err(e) => format!("{name} ERR {e}"),
            Ok(d) => {
                let js = hexsha(crate::ainb::dumps(&d).as_bytes());
                match crate::ainb::dict_to_binary(&d) {
                    Ok(b) => format!("{name} {js} {}", hexsha(&b)),
                    Err(e) => format!("{name} {js} ERR {e}"),
                }
            }
        };
        println!("{line}");
    };
    if !packs {
        for path in &nup.order {
            if !path.ends_with(".ainb") || !path.contains(&filter) { continue; }
            one(path, &nup.read(path)?);
            n += 1;
            if n >= limit { break; }
        }
    } else {
        let dicts = resources::dictionaries(&nup)?;
        'outer: for path in &nup.order {
            if !path.ends_with(".pack.zs") || !path.contains(&filter) { continue; }
            let Ok(raw) = resources::decompress(&nup.read(path)?, &dicts) else { continue };
            let Ok(files) = byml::sarc(&raw) else { continue };
            for (name, data) in files {
                if !name.ends_with(".ainb") { continue; }
                one(&format!("{path}:{name}"), &data);
                n += 1;
                if n >= limit { break 'outer; }
            }
        }
    }
    Ok(())
}
/// `msbt <nup>`: sha256 of dump(load(m)) for every .msbt in the Mals archives.
fn msbt_hashes(args: &[String]) -> anyhow::Result<()> {
    let nup = Nup::open(Path::new(&args[1]))?;
    let dicts = resources::dictionaries(&nup)?;
    for path in &nup.order {
        let rel = path.split_once("romfs/").map(|(_, r)| r).unwrap_or(path);
        if !(rel.starts_with("Mals/") && path.ends_with(".zs")) { continue; }
        let raw = resources::decompress(&nup.read(path)?, &dicts)?;
        for (name, data) in byml::sarc(&raw)? {
            if !name.ends_with(".msbt") { continue; }
            match crate::formats::msbt::load(&data) {
                Ok(m) => println!("{path}:{name} {}", hexsha(&crate::formats::msbt::dump(&m))),
                Err(e) => println!("{path}:{name} ERR {e}"),
            }
        }
    }
    Ok(())
}
/// `scan <nup> <out>`: scan_world output, same line format as devpy/scan_dump.py.
fn scan_dump(args: &[String]) -> anyhow::Result<()> {
    use crate::ainb::pyval::dumps;
    use std::io::Write;
    let game = crate::game::gamefs::GameFs::open(Path::new(&args[1]))?;
    let t = std::time::Instant::now();
    let (maps, groups, enemies, extra) = crate::game::extra_sources::scan_world(&game, &|_| {})?;
    eprintln!("scan {:.1}", t.elapsed().as_secs_f64());
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[2])?);
    let names: Vec<serde_json::Value> = maps.keys().map(|k| serde_json::Value::String(k.clone())).collect();
    writeln!(out, "maps {}", dumps(&serde_json::Value::Array(names)))?;
    for (gid, variants) in &groups { writeln!(out, "group {gid} {}", dumps(&serde_json::Value::Array(variants.clone())))?; }
    for e in &enemies { writeln!(out, "enemy {}", dumps(e))?; }
    for (gid, entry) in &extra { writeln!(out, "extra {gid} {}", dumps(entry))?; }
    Ok(())
}
/// `plan <nup> <out> [case...]`: full_randomizer::plan of the golden cases, as devpy/plan_dump.py.
fn plan_dump(args: &[String]) -> anyhow::Result<()> {
    use crate::ainb::pyval::dumps;
    use crate::randomizer::randomizer_core::{settings_identity, Settings};
    use serde_json::{json, Value};
    use std::io::Write;
    let game = crate::game::gamefs::GameFs::open(Path::new(&args[1]))?;
    let (_maps, groups, enemies, extra) = crate::game::extra_sources::scan_world(&game, &|_| {})?;
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[2])?);
    let all = ["ap_defaults", "everything_qol", "prudent"];
    let cases: Vec<&str> = if args.len() > 3 { args[3..].iter().map(|s| s.as_str()).collect() } else { all.to_vec() };
    for name in cases {
        let mut spec = match name {
            "ap_defaults" => json!({"full": "ap_defaults"}),
            "prudent" => json!({"full": "prudent"}),
            _ => json!({"full": "everything", "skip_locked_cutscenes": true, "skip_auto_dialogues": true,
                        "skip_chest_cutscenes": true, "skulltulas_always_present": true}),
        };
        let preset = crate::logic::rando_options::preset(spec["full"].as_str().unwrap());
        spec["full"] = Value::Object(preset);
        spec["seed"] = json!(format!("golden-{name}"));
        spec["randomize_chests"] = json!(false);
        let settings = Settings::from_dict(&spec)?;
        let key = settings_identity(&settings)?;
        let t = std::time::Instant::now();
        let plan = crate::randomizer::full_randomizer::plan(&crate::logic::world::WORLD, settings.full.as_ref().unwrap(), &groups, &enemies,
                                                            &key, settings.open_forest, Some(&extra), &|_| {})?;
        eprintln!("{name} plan {:.1} {}", t.elapsed().as_secs_f64(), plan["attempts"]);
        writeln!(out, "case {name} {}", dumps(&json!(key)))?;
        let obj = plan.as_object().unwrap();
        let mut keys: Vec<&String> = obj.keys().collect();
        keys.sort();
        for k in keys { writeln!(out, "{name} {k} {}", dumps(&obj[k]))?; }
    }
    Ok(())
}
/// `zcheck <nup> <romfs>`: recompress every golden .zs (decompressed) and compare bytes.
fn zcheck(args: &[String]) -> anyhow::Result<()> {
    let nup = Nup::open(Path::new(&args[1]))?;
    let dicts = resources::dictionaries(&nup)?;
    let root = Path::new(&args[2]);
    let (mut same, mut diff) = (0, 0);
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir)? {
            let p = e?.path();
            if p.is_dir() { stack.push(p); continue; }
            if p.extension().and_then(|x| x.to_str()) != Some("zs") { continue; }
            let data = std::fs::read(&p)?;
            let raw = resources::decompress(&data, &dicts)?;
            let again = resources::recompress(&raw, &data, &dicts)?;
            if again == data { same += 1 } else { diff += 1; println!("DIFF {} {} {}", p.display(), data.len(), again.len()); }
        }
    }
    println!("same {same} diff {diff}");
    Ok(())
}
/// Python `json.dumps(v, ensure_ascii=False, sort_keys=True)`.
pub fn canon(v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => if *b { "true".into() } else { "false".into() },
        Value::Number(_) => crate::ainb::pyval::dumps(v),
        Value::String(_) => crate::ainb::pyval::dumps(v),
        Value::Array(a) => format!("[{}]", a.iter().map(canon).collect::<Vec<_>>().join(", ")),
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            format!("{{{}}}", keys.iter().map(|k| format!("{}: {}", crate::ainb::pyval::dumps(&serde_json::json!(k)), canon(&m[*k]))).collect::<Vec<_>>().join(", "))
        }
    }
}

/// `patches <nup> <out> [tests]`: same lines as devpy/patch_dump.py.
fn patch_dump(args: &[String]) -> anyhow::Result<()> {
    use crate::patching::qol_patches as q;
    use serde_json::{json, Value};
    use std::io::Write;
    let game = crate::game::gamefs::GameFs::open(Path::new(&args[1]))?;
    let only: Vec<&str> = args[3..].iter().map(|s| s.as_str()).collect();
    let test = |n: &str| only.is_empty() || only.contains(&n);
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[2])?);
    let raw = |p: &str| game.read(p);
    let dec = |p: &str| game.read_plain(p);
    let mut emit = |name: &str, data: Option<&[u8]>, report: &Value| -> anyhow::Result<()> {
        writeln!(out, "{name} {} {}", data.map(hexsha).unwrap_or_else(|| "-".into()), canon(report))?; Ok(())
    };
    let null = Value::Null;
    if test("forest") {
        let (s, d) = q::patch_forest(&dec(q::STATIC)?, &dec("Banc/KokiriForest/KokiriForest_Child_Dynamic.bcett.byml.zs")?)?;
        emit("forest:static", Some(&s), &null)?; emit("forest:dynamic", Some(&d), &null)?;
    }
    if test("wall") { let (b, r) = q::patch_baked_wall(&dec(q::PHYSICS)?)?; emit("wall", Some(&b), &r)?; }
    if test("cutscenes") {
        let (mut files, rep) = q::cutscene_files(&|p| raw(p))?;
        files.sort();
        for (p, b) in &files { emit(&format!("cutscenes:{p}"), Some(b), &null)?; }
        emit("cutscenes:report", None, &rep)?;
    }
    if test("dialogues") {
        let (b, r) = q::patch_dialogues(&dec(q::EVENT_SETTINGS)?, true, true)?; emit("dialogues:tt", Some(&b), &r)?;
        let (b, r) = q::patch_dialogues(&dec(q::EVENT_SETTINGS)?, false, true)?; emit("dialogues:ft", Some(&b), &r)?;
    }
    if test("shop") {
        for p in q::KOKIRI_SHOP_MAPS { let (b, n) = q::open_kokiri_shop(&dec(p)?, "RandoSeed.test")?; emit(&format!("shop:{p}"), Some(&b), &json!(n))?; }
        for p in q::KOKIRI_SHOP_PACKS { let (b, n) = q::release_kokiri_shop_goods(&dec(p)?)?; emit(&format!("goods:{p}"), Some(&b), &json!(n))?; }
        for p in q::BOMB_LIFT_PACKS { let (b, n) = q::free_bomb_lift(&dec(p)?)?; emit(&format!("bomb:{p}"), Some(&b), &json!(n))?; }
    }
    if test("ainb") {
        let (b, r) = q::let_bombs_break_dc_boulder(&raw(q::DC_BOULDER_MODULE)?)?; emit("ainb:dc", Some(&b), &r)?;
        let (b, r) = q::keep_night_skulltulas_by_day(&raw(q::NIGHT_SKULLTULA_MODULE)?)?; emit("ainb:night", Some(&b), &r)?;
    }
    if test("nocturnal") {
        for p in q::nocturnal_skulltula_maps() {
            let cur = dec(&p)?;
            let edits = q::nocturnal_skulltula_edits(&byml::root_of(&cur)?);
            emit(&format!("nocturnal:{p}"), Some(&byml::patch_strings(&cur, &edits)?), &null)?;
        }
    }
    if test("mido") { let (b, r) = q::keep_mido_at_post(&raw(q::MIDO_SCHEDULE)?)?; emit("mido", Some(&b), &r)?; }
    if test("flows") {
        let (b, r) = q::keep_one_scrub_good(&dec(q::SCRUB_FLOW)?)?; emit("flows:scrub", Some(&b), &r)?;
        let (b, r) = q::ocarina_guide_on_get(&dec(q::ACTION_GUIDE_FLOW)?)?; emit("flows:ocarina", Some(&b), &r)?;
        let (b, r) = q::skip_kokiri_sword_cutscene(&dec(q::SWORD_CHEST_FLOW)?)?; emit("flows:sword", Some(&b), &r)?;
        let (b, r) = q::quick_chest(&dec(q::CHEST_FLOW)?)?; emit("flows:chest", Some(&b), &r)?;
        let (b, r) = q::quick_small_chest(&dec(q::SMALL_CHEST_FLOW)?)?; emit("flows:small", Some(&b), &r)?;
        let (b, r) = q::saria_add_before_display(&dec(q::SARIA_GIFT_FLOW)?)?; emit("flows:saria", Some(&b), &r)?;
        let (b, r) = q::bypass_cutscene_gift(&dec("Event/EventFlow/Dm_Kokiri_0130.bfevfl.zs")?, "Event22")?; emit("flows:bypass", Some(&b), &r)?;
        let (b, r) = q::give_gift_after(&dec("Event/EventFlow/Dm_SY_BancChange_EscapeDungeon.bfevfl.zs")?, "Event138", "Item_Test", Some("Flag.Test"))?; emit("flows:gift", Some(&b), &r)?;
    }
    if test("areas") {
        for n in q::AREA_PRESENTATIONS { let (b, r) = q::add_skip_window(&dec(&q::flow_path(n))?, true)?; emit(&format!("areas:{n}"), Some(&b), &r)?; }
    }
    if test("windows") {
        let names: std::collections::BTreeSet<String> = game.members.keys().filter(|p| p.starts_with("Event/EventFlow/") && p.ends_with(".bfevfl.zs"))
            .map(|p| p["Event/EventFlow/".len()..p.len() - ".bfevfl.zs".len()].to_string()).collect();
        let cands = q::skip_window_candidates(&dec(q::EVENT_SETTINGS)?)?;
        let (mut files, rep) = q::cutscene_window_files(&|p| dec(p), &names, &cands)?;
        files.sort();
        for (p, b) in &files { let n = &p["Event/EventFlow/".len()..p.len() - ".bfevfl.zs".len()]; emit(&format!("windows:{p}"), Some(b), &rep[n])?; }
    }
    Ok(())
}
fn golden_settings(name: &str) -> anyhow::Result<crate::randomizer::randomizer_core::Settings> {
    use serde_json::{json, Value};
    if name == "gui_classic" { return crate::randomizer::new_seed::page_settings("ap_defaults", "gui-classic-1"); }
    if let Some(path) = name.strip_prefix("ap:") {
        let patch = crate::archipelago::bridge::load_patch(Path::new(path))?;
        return crate::randomizer::randomizer_core::settings_from_patch(patch.as_object().unwrap(), false);
    }
    if let Some(rest) = name.strip_prefix("page:") {
        // page:<preset>:<seed>:<overrides.json>
        let parts: Vec<&str> = rest.splitn(3, ':').collect();
        let overrides: serde_json::Map<String, Value> = serde_json::from_str(&std::fs::read_to_string(parts[2])?)?;
        return crate::randomizer::new_seed::page_settings_with(parts[0], parts[1], &overrides);
    }
    if name == "gui_everything" { return crate::randomizer::new_seed::page_settings("everything", "gui-everything-1"); }
    if name == "gui_prudent" { return crate::randomizer::new_seed::page_settings("prudent", "gui-prudent-1"); }
    let mut spec = match name {
        "ap_defaults" => json!({"full": "ap_defaults"}),
        "prudent" => json!({"full": "prudent"}),
        _ => json!({"full": "everything", "skip_locked_cutscenes": true, "skip_auto_dialogues": true,
                    "skip_chest_cutscenes": true, "skulltulas_always_present": true}),
    };
    let preset = crate::logic::rando_options::preset(spec["full"].as_str().unwrap());
    spec["full"] = Value::Object(preset);
    spec["seed"] = json!(format!("golden-{name}"));
    spec["randomize_chests"] = json!(false);
    crate::randomizer::randomizer_core::Settings::from_dict(&spec)
}

/// `genfull <nup> <out> <case>`: build_full trace lines, as devpy/gen_trace.py (full.*).
fn gen_full(args: &[String]) -> anyhow::Result<()> {
    use std::io::Write;
    let game = crate::game::gamefs::GameFs::open(Path::new(&args[1]))?;
    let settings = golden_settings(&args[3])?;
    let mut raw_maps = Default::default();
    let mut sources = Default::default();
    let t = std::time::Instant::now();
    let (plan, modified, new) = crate::randomizer::generate::build_full(&game, &settings, &mut raw_maps, &mut sources, &|_| {})?;
    eprintln!("build_full {:.1}s", t.elapsed().as_secs_f64());
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[2])?);
    for (p, b) in &modified { writeln!(out, "full.modified {p} {}", hexsha(b))?; }
    for (p, (b, tpl)) in &new { writeln!(out, "full.new {p} {} {tpl}", hexsha(b))?; }
    for key in ["repeatables", "key_items", "fake_traps", "progressive", "collection_markers", "song_flows", "gift_get", "song_models",
                "derived_actors", "master_sword_flows", "repeatable_flags", "fire_arrow_cutscene", "matches"] {
        if let Some(v) = plan.get(key) { writeln!(out, "full.plan {key} {}", canon(v))?; }
    }
    for (p, b) in &raw_maps { writeln!(out, "full.maps {p} {}", hexsha(b))?; }
    Ok(())
}
/// `gen <nup> <out> <case>`: extra/maps lines, as devpy/gen_trace.py (compress_changed inputs).
fn gen_trace(args: &[String]) -> anyhow::Result<()> {
    use std::io::Write;
    let game = crate::game::gamefs::GameFs::open(Path::new(&args[1]))?;
    let settings = golden_settings(&args[3])?;
    let t = std::time::Instant::now();
    let g = crate::randomizer::pipeline::compose(&game, &settings, &|_| {})?;
    eprintln!("compose {:.1}s, missing {:?}", t.elapsed().as_secs_f64(), g.missing);
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[2])?);
    for (p, b) in &g.extra { writeln!(out, "extra {p} {}", hexsha(b))?; }
    let mut files = g.files.clone();
    for (p, b) in &g.maps { files.insert(p.clone(), crate::formats::resources::recompress(b, &game.read(p)?, &game.dicts)?); }
    for (p, b) in &files { writeln!(out, "maps {p} {}", hexsha(b))?; }
    Ok(())
}
/// `genck <nup> <out> <case> <stop>`: as devpy/gen_checkpoint.py (extra / rawmap / file lines).
fn gen_checkpoint(args: &[String]) -> anyhow::Result<()> {
    use std::io::Write;
    let game = crate::game::gamefs::GameFs::open(Path::new(&args[1]))?;
    let settings = golden_settings(&args[3])?;
    let g = crate::randomizer::pipeline::compose_until(&game, &settings, &|_| {}, args[4].parse()?)?;
    let mut out = std::io::BufWriter::new(std::fs::File::create(&args[2])?);
    for (p, b) in &g.extra { writeln!(out, "extra {p} {}", hexsha(b))?; }
    for (p, b) in &g.maps { writeln!(out, "rawmap {p} {}", hexsha(b))?; }
    for (p, b) in &g.files { writeln!(out, "file {p} {}", hexsha(b))?; }
    for (p, b) in &g.plain { writeln!(out, "plain {p} {}", hexsha(b))?; }
    Ok(())
}
/// `genseed <nup> <outdir> <case>`: a complete seed folder, as randomizer_core.generate.
fn gen_seed(args: &[String]) -> anyhow::Result<()> {
    let game = crate::game::gamefs::GameFs::open(Path::new(&args[1]))?;
    let settings = golden_settings(&args[3])?;
    let t = std::time::Instant::now();
    // When each step starts, a counting step being told once.
    let last = std::cell::RefCell::new(String::new());
    let report = |m: &str| {
        let step = m.split(|c: char| c == ':' || c.is_ascii_digit()).next().unwrap_or("").to_string();
        if *last.borrow() != step { eprintln!("{:7.2} {m}", t.elapsed().as_secs_f64()); *last.borrow_mut() = step; }
    };
    let g = crate::randomizer::pipeline::compose(&game, &settings, &report)?;
    let seed = crate::randomizer::finish::finish(&g, &settings, &report)?;
    crate::randomizer::finish::publish(Path::new(&args[2]), &seed)?;
    eprintln!("seed {:.1}s", t.elapsed().as_secs_f64());
    Ok(())
}
/// `comfort <nup> <outdir> [preset] [patch.aprmk]`: one seed without comfort, one per option, one
/// with all, in <outdir>; each line says what the option changed. Fails on the first refusal.
fn comfort(args: &[String]) -> anyhow::Result<()> {
    use crate::randomizer::new_seed::{custom_settings, Extras};
    let game = crate::game::gamefs::GameFs::open(Path::new(&args[1]))?;
    let preset = crate::logic::rando_options::preset(args.get(3).map(|s| s.as_str()).unwrap_or("ap_defaults"));
    let base = Extras::default();
    let all = Extras { epona: true, scarecrow: true, auto_skip: true, gossip: 3, ..base };
    let cases = [("none", base), ("epona", Extras { epona: true, ..base }), ("scarecrow", Extras { scarecrow: true, ..base }), ("autoskip", Extras { auto_skip: true, ..base }), ("gossip", Extras { gossip: 3, ..base }), ("all", all)];
    let mut plain: Option<(Value2, std::collections::BTreeMap<String, String>)> = None;
    type Value2 = serde_json::Value;
    for (name, x) in cases {
        let settings = match args.get(4) {
            Some(p) => { let patch = crate::archipelago::bridge::load_patch(Path::new(p))?; let mut s = crate::randomizer::randomizer_core::settings_from_patch(patch.as_object().unwrap(), false)?; x.comfort(&mut s); s }
            None => custom_settings(&preset, "comfort-1", x)?,
        };
        let t = std::time::Instant::now();
        let g = crate::randomizer::pipeline::compose(&game, &settings, &|_| {})?;
        let files: std::collections::BTreeMap<String, String> = g.extra.iter().chain(&g.plain).chain(&g.maps).map(|(p, b)| (p.clone(), hexsha(b))).chain(g.new_files.iter().map(|(p, b)| (p.clone(), hexsha(&b.0)))).collect();
        let placed = g.plan.as_ref().map(|p| p["spoiler"].clone()).unwrap_or_default();
        let (changed, same) = match &plain { None => (vec![], true), Some((s, f)) => (files.iter().filter(|(p, h)| f.get(*p) != Some(h)).map(|(p, _)| p.clone()).collect::<Vec<_>>(), *s == placed) };
        let seed = crate::randomizer::finish::finish(&g, &settings, &|_| {})?;
        crate::randomizer::finish::publish(&Path::new(&args[2]).join(name), &seed)?;
        println!("{name}: {:.1}s, {} files differ, placements identical: {same}", t.elapsed().as_secs_f64(), changed.len());
        for k in ["free_epona", "free_scarecrow", "auto_skip_cutscenes", "gossip_hints"] { if let Some(v) = g.skips.get(k) { println!("  {k}: {v}"); } }
        for p in changed.iter().take(12) { println!("  {p}"); }
        if plain.is_none() { plain = Some((placed, files)); }
    }
    Ok(())
}
/// Plain-WebSocket mock of an Archipelago room: the client joins, sends checks and the goal.
fn ap_mock() -> anyhow::Result<()> {
    use serde_json::json;
    let listener = std::net::TcpListener::bind(if std::env::var("AP_MOCK_KEEP").is_ok() { "127.0.0.1:38999" } else { "127.0.0.1:0" })?;
    let port = listener.local_addr()?.port();
    let server = std::thread::spawn(move || -> anyhow::Result<Vec<serde_json::Value>> {
        let (stream, _) = listener.accept()?;
        let mut ws = tungstenite::accept(stream).map_err(|e| anyhow::anyhow!("{e}"))?;
        let send = |ws: &mut tungstenite::WebSocket<std::net::TcpStream>, v: serde_json::Value| ws.send(tungstenite::Message::Text(v.to_string().into()));
        send(&mut ws, json!([{"cmd": "RoomInfo", "seed_name": "x", "games": ["OoT Remake", "Other"]}]))?;
        let mut got = vec![];
        loop {
            let msg = ws.read()?;
            let tungstenite::Message::Text(t) = msg else { continue };
            let packets: serde_json::Value = serde_json::from_str(&t)?;
            for p in packets.as_array().unwrap() {
                got.push(p.clone());
                match p["cmd"].as_str().unwrap() {
                    "Connect" => {
                        send(&mut ws, json!([{"cmd": "DataPackage", "data": {"games": {"OoT Remake": {"item_name_to_id": {"Hover Boots": 7}, "location_name_to_id": {"Spot": 5}},
                            "Other": {"item_name_to_id": {"Sword": 1}, "location_name_to_id": {"Somewhere 0": 99}}}}}]))?;
                        send(&mut ws, json!([{"cmd": "Connected", "slot": 1, "team": 0, "players": [{"team": 0, "slot": 1, "name": "Moi"}, {"team": 0, "slot": 2, "name": "Ami"}],
                            "slot_info": {"1": {"name": "Moi", "game": "OoT Remake"}, "2": {"name": "Ami", "game": "Other"}}, "checked_locations": [11], "slot_data": {"seed_key": std::env::var("AP_MOCK_SEEDKEY").unwrap_or_else(|_| "k".into())}}]))?;
                        send(&mut ws, json!([{"cmd": "ReceivedItems", "index": 0, "items": [{"item": 7, "location": 99, "player": 2, "flags": 1}]}]))?;
                        send(&mut ws, json!([{"cmd": "PrintJSON", "data": [{"type": "player_id", "text": "2"}, {"text": " sent "}, {"type": "item_id", "text": "7", "player": 1}]}]))?;
                    }
                    "StatusUpdate" if std::env::var("AP_MOCK_KEEP").is_err() => return Ok(got),
                    _ if std::env::var("AP_MOCK_KEEP").is_ok() => println!("client -> {p}"),
                    _ => {}
                }
            }
        }
    });
    if std::env::var("AP_MOCK_KEEP").is_ok() { let r = server.join().unwrap(); println!("server end {:?}", r.map(|g| g.len())); return Ok(()); }
    let manifest = json!({"archipelago": {"slot_name": "Moi", "location_ids": {"g1": 10, "g2": 11, "g3": 12}}, "settings": {"archipelago": {"seed_key": "k"}}});
    let client = crate::archipelago::client::ArchipelagoClient::start(&manifest, &format!("ws://127.0.0.1:{port}"), "", "", std::sync::Arc::new(|| {}))
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    std::thread::sleep(std::time::Duration::from_millis(800));
    client.update(&["g1", "g2", "zz"].iter().map(|s| s.to_string()).collect(), true);
    let got = server.join().unwrap()?;
    std::thread::sleep(std::time::Duration::from_millis(300));
    for p in &got { println!("client -> {}", p); }
    let s = client.summary();
    println!("status: {} | checks {}/{} | received {} (other worlds {}) | goal {}", s.status, s.checks, s.total, s.received, s.from_other_worlds, s.goal);
    for l in s.log { println!("log: {l}"); }
    Ok(())
}
/// The time of day, to lay two trial logs side by side.
fn hour() -> String { chrono::Local::now().format("%H:%M:%S%.3f").to_string() }
/// `--dev friend <server> <his .aprmk> [seconds…]`: another player without a game, for a trial in the real one.
/// He dies at each of these seconds, and says what he hears for two minutes after the last.
fn friend(address: &str, patch: &str, at: &[String]) -> anyhow::Result<()> {
    use crate::archipelago::{client::ArchipelagoClient, deathlink::{LinkLife, Look, REQUEST}};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    #[derive(Clone)]
    struct Game(Arc<Mutex<Look>>);
    impl LinkLife for Game {
        fn look(&mut self, _: u32) -> Result<Option<Look>, String> { Ok(Some(*self.0.lock().unwrap())) }
        fn ask(&mut self, value: i32) -> Result<(), String> { self.0.lock().unwrap().request = value; Ok(()) }
    }
    let times: Vec<u64> = at.iter().map(|s| s.parse()).collect::<Result<_, _>>()?;
    let patch = crate::archipelago::bridge::load_patch(Path::new(patch))?;
    let m = serde_json::json!({"seed_id": patch["seed_key"], "archipelago": {"slot_name": patch["slot_name"], "location_ids": patch["location_ids"]}, "settings": {"archipelago": {"seed_key": patch["seed_key"]}}});
    let client = ArchipelagoClient::start_alone(&m, address).map_err(|e| anyhow::anyhow!("{e}"))?;
    let game = Game(Arc::new(Mutex::new(Look { life: 12, game_over: Some(false), busy: Some(false), request: 0, fairy: None })));
    client.set_death_link(true);
    client.follow_deaths(&m, Box::new(game.clone()), Arc::new(|| {})).map_err(|e| anyhow::anyhow!("{e}"))?;
    let set = |life: i32, over: bool| { let mut g = game.0.lock().unwrap(); (g.life, g.game_over) = (life, Some(over)); };
    let (start, end) = (Instant::now(), times.iter().max().copied().unwrap_or(0) + 120);
    let (mut next, mut up) = (0, None);
    while start.elapsed().as_secs() < end {
        let now = start.elapsed().as_secs_f64();
        if up.is_some_and(|t| now >= t) { set(12, false); up = None; }
        if up.is_none() && times.get(next).is_some_and(|t| now >= *t as f64) { println!("{} | {now:.1} s: {} dies", hour(), client.slot_name); set(0, true); next += 1; up = Some(now + 3.0); }
        if up.is_none() && game.0.lock().unwrap().request >= REQUEST { set(0, true); up = Some(now + 3.0); }
        for n in client.take_deaths() { println!("{} | {now:.1} s: {n:?}", hour()); }
        for e in client.take_events() { println!("{} | {now:.1} s: {e:?}", hour()); }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
fn death_link(address: &str, patches: &[String]) -> anyhow::Result<()> {
    use crate::archipelago::{bridge, client::ArchipelagoClient, deathlink::{LinkLife, Look, News, REQUEST}};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    #[derive(Clone)]
    struct Game(Arc<Mutex<Look>>);
    impl LinkLife for Game {
        fn look(&mut self, _: u32) -> Result<Option<Look>, String> { Ok(Some(*self.0.lock().unwrap())) }
        fn ask(&mut self, value: i32) -> Result<(), String> { self.0.lock().unwrap().request = value; Ok(()) }
    }
    let wait = |what: &str, ok: &dyn Fn() -> bool| -> anyhow::Result<()> {
        let start = Instant::now();
        while !ok() { if start.elapsed() > Duration::from_secs(15) { anyhow::bail!("never: {what}"); } std::thread::sleep(Duration::from_millis(50)); }
        Ok(())
    };
    let mut all = vec![];
    for path in patches {
        let patch = bridge::load_patch(Path::new(path))?;
        let on = patch["death_link"].as_bool().unwrap_or(false);
        let m = serde_json::json!({"seed_id": patch["seed_key"], "archipelago": {"slot_name": patch["slot_name"], "location_ids": patch["location_ids"]}, "settings": {"archipelago": {"seed_key": patch["seed_key"]}}});
        let client = ArchipelagoClient::start_alone(&m, address).map_err(|e| anyhow::anyhow!("{e}"))?;
        let game = Game(Arc::new(Mutex::new(Look { life: 12, game_over: Some(false), busy: Some(false), request: 250, fairy: None })));
        client.set_death_link(on);
        client.follow_deaths(&m, Box::new(game.clone()), Arc::new(|| {})).map_err(|e| anyhow::anyhow!("{e}"))?;
        println!("{}: DeathLink {}", client.slot_name, if on { "on" } else { "off" });
        all.push((client, game, on));
    }
    wait("everyone connected", &|| all.iter().all(|a| a.0.summary().connected))?;
    std::thread::sleep(Duration::from_secs(1));
    for dead in 0..all.len() {
        let set = |k: usize, life: i32, over: bool| { let mut g = all[k].1.0.lock().unwrap(); (g.life, g.game_over) = (life, Some(over)); };
        set(dead, 0, true);
        // The game with our mod: a request makes Link fall, then the game over screen comes.
        let start = Instant::now();
        let mut fell = vec![0; all.len()];
        while start.elapsed() < Duration::from_secs(3) {
            for k in 0..all.len() {
                let now = *all[k].1.0.lock().unwrap();
                if now.request >= REQUEST && now.life > 0 { fell[k] += 1; set(k, 0, true); }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        for k in 0..all.len() {
            let news = all[k].0.take_deaths();
            println!("  {} dies; {}: fell {} time(s), {:?}", all[dead].0.slot_name, all[k].0.slot_name, fell[k], news);
            let expected = k != dead && all[k].2 && all[dead].2;
            let ok = fell[k] == expected as i32 && news.len() == (expected || (k == dead && all[k].2)) as usize && (!expected || matches!(news[0], News::Followed(_)));
            if !ok { anyhow::bail!("not what was expected"); }
            if all[k].1.0.lock().unwrap().request != 250 { anyhow::bail!("the counter kept a request"); }
            set(k, 12, false);
        }
        std::thread::sleep(Duration::from_millis(600));
    }
    // The first two players who have it, both dead at once: nobody falls again. Then a fairy saves the
    // second from the first's death, and the second's own next death still reaches the first.
    let on: Vec<usize> = (0..all.len()).filter(|k| all[*k].2).collect();
    if let [a, b, ..] = on[..] {
        let set = |k: usize, life: i32, over: bool| { let mut g = all[k].1.0.lock().unwrap(); (g.life, g.game_over) = (life, Some(over)); };
        let asked = |k: usize| all[k].1.0.lock().unwrap().request >= REQUEST;
        let pause = |s: f64| std::thread::sleep(Duration::from_secs_f64(s));
        set(a, 0, true); set(b, 0, true);
        pause(2.0);
        set(a, 12, false); set(b, 12, false);
        pause(1.5);
        let news = [a, b].map(|k| all[k].0.take_deaths());
        println!("  both at once: {news:?}");
        if asked(a) || asked(b) || news.iter().any(|n| n.iter().any(|n| matches!(n, News::Followed(_)))) { anyhow::bail!("a second fall"); }
        set(a, 0, true);
        wait("the request", &|| asked(b))?;
        set(b, 0, false);
        pause(1.0);
        set(b, 40, false);
        set(a, 12, false);
        pause(1.5);
        let news = [a, b].map(|k| all[k].0.take_deaths());
        println!("  saved by a fairy: {news:?}");
        if asked(a) || asked(b) || news[1].contains(&News::Died) { anyhow::bail!("sent back"); }
        set(b, 0, true);
        wait("the next own death", &|| asked(a))?;
        println!("  the next own death: {:?}", all[b].0.take_deaths());
    }
    for a in &all { for l in a.0.summary().log.iter().filter(|l| l.contains("DeathLink")) { println!("{}: {l}", a.0.slot_name); } }
    println!("all as expected");
    Ok(())
}
/// `--dev trackdump <catalogue.json | seed dir> <save file> [state]`: the tracker's verdict for
/// every check from a save, offline (no live memory), with each check's logic kind.
fn track_dump(args: &[String]) -> anyhow::Result<()> {
    use crate::tracker::auto_tracker::TrackerSession;
    let src = Path::new(&args[1]);
    let vanilla = if src.is_file() { Some(crate::pyjson::read(src)?) } else { None };
    let dir = if vanilla.is_some() { std::env::temp_dir() } else { src.to_path_buf() };
    let mut s = TrackerSession::new(&dir, "trackdump", &args[2], None, Some(&std::env::temp_dir().join("trackdump-manual")), vanilla.as_ref())?;
    let summary = s.refresh();
    println!("status: {}", summary.status);
    let (counts, known, _) = s.inventory();
    let mut inv: Vec<String> = counts.iter().filter(|(_, n)| **n > 0).map(|(i, n)| format!("{i}={n}")).collect();
    inv.sort();
    println!("inventory ({} known): {}", known.len(), inv.join(", "));
    let want = args.get(3).map(|s| s.as_str());
    let mut tally: std::collections::BTreeMap<String, usize> = Default::default();
    for c in s.checks.clone() {
        let id = c["id"].as_str().unwrap_or("");
        let st = s.check_state(id);
        let state = if st.completed { "done".to_string() } else { st.access.clone() };
        let kind = s.metadata.as_ref().and_then(|m| m["checks"].get(id)).and_then(|r| r.get("logic")).and_then(|v| v.as_str()).unwrap_or("-").to_string();
        *tally.entry(format!("{state}/{kind}")).or_insert(0) += 1;
        // « all »: every check, what decides it and what opens it.
        if want == Some("all") {
            let need = if state == "blocked" { s.requirements(id).map(|r| r.iter().map(|(i, n)| s.asked_as(i, *n)).map(|(i, n)| if n > 1 { format!("{i} x{n}") } else { i.clone() }).collect::<Vec<_>>().join(", ")).unwrap_or("?".into()) } else { String::new() };
            println!("{state}\t{}\t{}\t{}\t{need}", c["name"].as_str().unwrap_or(""), c["randomized"] == true, id);
        }
        if want.map(|w| w == state).unwrap_or(false) {
            println!("{state:9} {kind:7} {} | {}", c["zone"].as_str().unwrap_or(""), c["name"].as_str().unwrap_or(""));
        }
    }
    for (k, n) in tally { println!("{k}: {n}"); }
    if std::env::var("TRACKDUMP_REGIONS").is_ok() { for (age, r) in s.debug_regions() { println!("{age}: {}", r.join(" | ")); } }
    Ok(())
}
fn place_data(args: &[String]) -> anyhow::Result<()> {
    use serde_json::{json, Map, Value};
    let (nup, out) = (Path::new(&args[1]), Path::new(&args[2]));
    std::fs::create_dir_all(out)?;
    let game = crate::game::gamefs::GameFs::open(nup)?;
    let doc = |p: &str| -> anyhow::Result<Value> { Ok(crate::pyv::node_value(&byml::root_of(&if p.ends_with(".zs") { game.decompress(&game.read(p)?)? } else { game.read(p)? })?)) };
    let raw = json!({"menu": doc("Game/MapMenuInfo/MapMenuInfo.game__ui__MapMenuInfo.bgyml")?, "capture": doc("Game/MapCaptureInfo/MapCaptureInfo.game__MapCaptureInfo.bgyml")?,
        "param": doc("Banc/BancBasedResource/MapParam.byml.zs")?});
    std::fs::write(out.join("raw.json"), serde_json::to_vec(&raw)?)?;
    let mut masks = Map::new();
    for m in game.members.keys().filter(|m| m.starts_with("UI/CustomTex/Map/") && m.ends_with(".bntx.zs") && !m.contains("/Mini_")) {
        let Ok(img) = game.read(m).and_then(|d| game.decompress(&d)).and_then(|d| crate::tracker::map_index::decode_bntx(&d)) else { eprintln!("not read: {m}"); continue };
        let (w, h) = (250u32, 180u32);
        // One hex digit per cell: its strongest opacity.
        let rows: Vec<String> = (0..h).map(|y| (0..w).map(|x| {
            let (x0, x1, y0, y1) = (x * img.width() / w, ((x + 1) * img.width() / w).max(x * img.width() / w + 1), y * img.height() / h, ((y + 1) * img.height() / h).max(y * img.height() / h + 1));
            let a = (y0..y1).flat_map(|py| (x0..x1).map(move |px| (px, py))).map(|(px, py)| img.get_pixel(px.min(img.width() - 1), py.min(img.height() - 1))[3]).max().unwrap_or(0);
            char::from_digit((a >> 4) as u32, 16).unwrap()
        }).collect()).collect();
        masks.insert(m.clone(), json!({"size": [img.width(), img.height()], "rows": rows}));
    }
    std::fs::write(out.join("masks.json"), serde_json::to_vec(&masks)?)?;
    let (maps, _, _) = crate::game::remake_world::scan_maps(&game, &|m| eprintln!("{m}"))?;
    let mut actors = Map::new();
    for (path, map) in &maps {
        let rows: Vec<Value> = map.root.get("Actors").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|a| {
            let round = |v: Option<&Value>| v.and_then(|v| v.as_array()).map(|l| l.iter().map(|x| (x.as_f64().unwrap_or(0.0) * 100.0).round() / 100.0).collect::<Vec<f64>>());
            Some(json!([a.get("Gyaml")?, a.get("Hash").map(crate::pyv::int_str), round(a.get("Translate")), round(a.get("Scale")), a.get("Dynamic")]))
        }).collect();
        actors.insert(path.clone(), Value::Array(rows));
    }
    std::fs::write(out.join("actors.json"), serde_json::to_vec(&actors)?)?;
    std::fs::write(out.join("index.json"), serde_json::to_vec(&crate::tracker::map_index::scan_game(nup, &|_| {})?)?)?;
    println!("{} pictures, {} maps", masks.len(), actors.len());
    Ok(())
}

/// Looks for save flags in the whole game: their entry in the game's own list, then every file that
/// names them, with the events around.
fn flag_use(args: &[String]) -> anyhow::Result<()> {
    use crate::catalog::hashing::murmur3;
    use crate::formats::byml::{self, Node};
    let game = crate::game::gamefs::GameFs::open(Path::new(&args[1]))?;
    let wanted: std::collections::HashMap<u32, String> = args[2..].iter().map(|a| (a.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or_else(|| murmur3(a)), a.clone())).collect();
    fn entries(n: &Node, path: &str, wanted: &std::collections::HashMap<u32, String>, out: &mut Vec<String>) {
        match n {
            Node::Map(m) => {
                if m.iter().any(|(k, v)| k == "Hash" && v.as_i64().is_some_and(|h| wanted.contains_key(&(h as u32)))) { out.push(format!("{path} {n:?}")); }
                for (k, v) in m { entries(v, &format!("{path}/{k}"), wanted, out); }
            }
            Node::Arr(a) => for v in a { entries(v, path, wanted, out); },
            _ => {}
        }
    }
    let list = game.read_plain(crate::patching::item_build::GAMEDATA)?;
    let mut found = vec![];
    entries(&byml::load(&list)?.root, "", &wanted, &mut found);
    for f in found { println!("liste du jeu | {f}"); }
    let look = |path: &str, raw: &[u8]| {
        let mut names = std::collections::BTreeSet::new();
        for word in raw.split(|c| !(c.is_ascii_alphanumeric() || b"_.".contains(c))).filter(|w| (4..=128).contains(&w.len())) {
            let word = std::str::from_utf8(word).unwrap_or("");
            if wanted.contains_key(&murmur3(word)) { names.insert(word.to_string()); }
        }
        for h in wanted.keys() {
            if raw.windows(4).any(|w| w == h.to_le_bytes()) { println!("nombre | {path} | {h:#010x}"); }
        }
        for name in &names { println!("nom | {path} | {name} = {:#010x}", murmur3(name)); }
        if names.is_empty() || !raw.starts_with(b"BFEVFL") { return; }
        let Ok(flow) = crate::evfl::parse_flow(raw) else { return };
        let Some(chart) = flow.flowchart.as_ref() else { return };
        for (i, e) in chart.events.iter().enumerate() {
            let Some(p) = e.params() else { continue };
            if p.data.iter().any(|(_, v)| names.iter().any(|n| format!("{v:?}").contains(&format!("\"{n}\"")))) {
                println!("   {} {:?}{:?} {:?} | avant : {:?} | après : {:?}", e.name, chart.action_name(i), chart.query_name(i), p.data,
                    chart.links_to(i).iter().map(|l| chart.events[l.0].name.clone()).collect::<Vec<_>>(), chart.next_events(i).iter().map(|n| chart.events[*n].name.clone()).collect::<Vec<_>>());
            }
        }
    };
    let kinds = [".bfevfl", ".ainb", ".byml", ".bgyml", ".pack", ".blarc", ".sarc", ".genvb"];
    let mut read = 0;
    for path in game.members.keys() {
        if !kinds.iter().any(|k| path.strip_suffix(".zs").unwrap_or(path).ends_with(k)) || path == crate::patching::item_build::GAMEDATA { continue; }
        let Ok(raw) = (if path.ends_with(".zs") { game.read(path).and_then(|r| game.decompress(&r)) } else { game.read(path) }) else { println!("illisible | {path}"); continue };
        read += 1;
        match byml::sarc(&raw) {
            Ok(inside) if raw.starts_with(b"SARC") => for (name, data) in inside.iter() { look(&format!("{path} > {name}"), data); },
            _ => look(path, &raw),
        }
    }
    println!("{read} fichiers lus");
    Ok(())
}

/// Follows the running game: its map, each position it keeps of Link, the one the tracker picks, the
/// floor found from it. At the end, every other Vector3 that changed meanwhile.
fn death_watch(args: &[String]) -> anyhow::Result<()> {
    let seconds: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(120);
    let marker = match args.get(2) {
        Some(p) => crate::catalog::hashing::murmur3(&crate::randomizer::randomizer_core::save_marker(&crate::randomizer::artifact::manifest_of(Path::new(p)))),
        None => 0,
    };
    let (mut game, start, mut before) = (crate::tracker::live_memory::LiveGameData::new(), std::time::Instant::now(), String::new());
    while start.elapsed().as_secs() < seconds {
        let now = game.death_state(marker).unwrap_or_else(|e| format!("illisible : {}", e.0));
        if now != before { println!("{} | {:7.2} s | {now}", hour(), start.elapsed().as_secs_f32()); before = now; }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok(())
}

fn live_pos(args: &[String]) -> anyhow::Result<()> {
    use crate::tracker::{live_memory as live, map_index as mi};
    let seconds: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20);
    let index = mi::load_cached(None);
    let mut game = live::LiveGameData::new();
    let mut before: std::collections::HashMap<u32, [f32; 3]> = Default::default();
    let mut changes: std::collections::BTreeMap<u32, (usize, [f32; 3])> = Default::default();
    let short = |v: Option<&[f32; 3]>| v.map(|v| format!("{:8.2} {:7.2} {:8.2}", v[0], v[1], v[2])).unwrap_or_else(|| "absent".into());
    println!("carte | etage | retenue | Player_Pos_For_Map | PlayerStatus.CurrentPos | World_PlayerPos");
    let start = std::time::Instant::now();
    let mut shown = 0;
    let mut map_flag = None;
    while start.elapsed().as_secs() < seconds {
        match (game.location(), game.all_vectors()) {
            (Ok((banc, pos)), Ok(all)) => {
                for (h, v) in &all { if before.get(h).is_some_and(|b| b != v) { let c = changes.entry(*h).or_insert((0, *v)); c.0 += 1; c.1 = *v; } }
                let key = banc.as_deref().map(mi::map_key).unwrap_or_default();
                let floor = pos.zip(index.as_ref()).and_then(|(p, i)| mi::floor_of(i, &key, p.map(|x| x as f64)));
                if start.elapsed().as_millis() >= shown * 500 {
                    shown += 1;
                    println!("{key} | {} | {} | {}", floor.as_deref().unwrap_or("-"), short(pos.as_ref()), live::POSITIONS.map(|h| short(all.get(&h))).join(" | "));
                }
                before = all;
                // Goes with the game's map being there or not, name unknown.
                let flag = game.read_snapshot().ok().and_then(|s| s.bools.get(&0x4608_0375).copied());
                if flag != map_flag { println!("drapeau 0x46080375 : {map_flag:?} -> {flag:?}"); map_flag = flag; }
            }
            (Err(e), _) | (_, Err(e)) => { println!("{e}"); std::thread::sleep(std::time::Duration::from_secs(1)); }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    println!("Positions qui ont change (hash, nombre de fois, derniere valeur) :");
    for (h, (n, v)) in changes { println!("{h:#010x} | {n} | {}", short(Some(&v))); }
    if let Ok(s) = game.read_snapshot() {
        for name in ["KokiriForest_Tutorial_BasicGuide", "HaveTalked.Npc_Navi", "HavePlayedEvent.Dm_Kokiri_0030", "HavePlayedEvent.Dm_Kokiri_0045", "HavePlayedEvent.Dm_Kokiri_0050"] {
            println!("{name} = {:?}", s.bools.get(&crate::catalog::hashing::murmur3(name)));
        }
    }
    Ok(())
}
