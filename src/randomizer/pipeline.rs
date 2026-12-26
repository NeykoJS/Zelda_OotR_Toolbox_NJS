//! randomizer_core.generate: every edit of a seed, in the Python order, before compression.
use crate::formats::byml;
use crate::formats::resources::recompress;
use crate::game::gamefs::GameFs;
use crate::patching::chart::{self, CHALLENGES};
use crate::patching::item_build::{add_saved_flags, Files, NewFiles, GAMEDATA};
use crate::patching::story::{self, Gift};
use crate::patching::story_extra as extra;
use crate::patching::{area_presentations, auto_skip, free_calls, event_info, event_patch, progressive, qol_patches as q, save_warp, title_badge};
use crate::randomizer::generate::{build_full, messages, Report};
use crate::randomizer::randomizer_core::{settings_identity, Settings};
use anyhow::{anyhow, bail, Result};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub const KOKIRI_MAP: &str = "Banc/KokiriForest/KokiriForest_Child_Dynamic.bcett.byml.zs";
pub const SEED_MARKER_PREFIX: &str = "RandoSeed.";
pub const GOAL_MARKER_PREFIX: &str = "RandoGoal.";
pub const OPENING: &str = "Event/EventFlow/OpeningEvent.bfevfl.zs";
pub const STARTING_ITEMS: [&str; 3] = ["Item_BulletBag_Small", "Item_Quiver_Small", "Pouch_Amiibo"];

pub struct Gen<'a> {
    pub game: &'a GameFs,
    pub extra: Files,
    pub maps: BTreeMap<String, Vec<u8>>,
    pub plain: Files,
    pub files: Files,
    pub new_files: NewFiles,
    pub sources: BTreeMap<String, String>,
    pub plan: Option<Value>,
    /// Steps of the Python generation not ported yet (left out).
    pub missing: Vec<String>,
    pub start_values: BTreeMap<String, Value>,
    pub chest_records: Vec<crate::patching::chest_flags::Record>,
    pub skips: Value,
    pub seed_markers: Vec<Value>,
    /// Archipelago goal: (flag name, markers of Defeat_Ganon).
    pub goal: Option<(String, Vec<Value>)>,
    pub extra_sources: Vec<String>,
}

impl<'a> Gen<'a> {
    /// `extra_raw.get(path) or decompress(read(path))` (`.zs`) / `or read(path)` (raw files).
    pub fn cur(&self, path: &str) -> Result<Vec<u8>> {
        if let Some(b) = self.extra.get(path) { return Ok(b.clone()); }
        if path.ends_with(".zs") { self.game.read_plain(path) } else { self.game.read(path) }
    }
    pub fn cur_map(&self, path: &str) -> Result<Vec<u8>> {
        match self.maps.get(path) { Some(b) => Ok(b.clone()), None => self.game.read_plain(path) }
    }
    pub fn fix(&mut self, path: &str, f: impl FnOnce(&[u8]) -> Result<Vec<u8>>) -> Result<()> {
        let cur = self.cur(path)?;
        let out = f(&cur).map_err(|e| anyhow!("{path}: {e}"))?;
        self.extra.insert(path.to_string(), out);
        Ok(())
    }
    pub fn fix_map(&mut self, path: &str, f: impl FnOnce(&[u8]) -> Result<Vec<u8>>) -> Result<()> {
        let cur = self.cur_map(path)?;
        let out = f(&cur).map_err(|e| anyhow!("{path}: {e}"))?;
        self.maps.insert(path.to_string(), out);
        Ok(())
    }
    /// `fix` with the same edit on many files.
    pub fn fix_all(&mut self, paths: &[String], f: impl Fn(&str, &[u8]) -> Result<Vec<u8>> + Sync) -> Result<()> {
        let (game, extra) = (self.game, &self.extra);
        let fixed = crate::parallel::map(paths, |path| {
            let cur = match extra.get(path) { Some(b) => b.clone(), None if path.ends_with(".zs") => game.read_plain(path)?, None => game.read(path)? };
            f(path, &cur).map_err(|e| anyhow!("{path}: {e}"))
        }, |_| {})?;
        self.extra.extend(paths.iter().cloned().zip(fixed));
        Ok(())
    }
    fn compress_into_files(&mut self, path: &str, raw: &[u8]) -> Result<()> {
        let source = self.game.read(path)?;
        self.files.insert(path.to_string(), recompress(raw, &source, &self.game.dicts)?);
        Ok(())
    }
}

fn opt<'v>(full: &'v Map<String, Value>, key: &str) -> Option<&'v Value> { full.get(key) }

/// Everything `generate` edits before `compress_changed`.
pub fn compose<'a>(game: &'a GameFs, settings: &Settings, report: Report) -> Result<Gen<'a>> { compose_until(game, settings, report, 99) }
/// `stop`: 1 = before the first saved flags (the story checkpoint).
pub fn compose_until<'a>(game: &'a GameFs, settings: &Settings, report: Report, stop: u32) -> Result<Gen<'a>> {
    game.start_log();
    let mut g = Gen { game, extra: Files::new(), maps: BTreeMap::new(), plain: Files::new(), files: Files::new(),
        new_files: NewFiles::new(), sources: BTreeMap::new(), plan: None, missing: vec![], start_values: BTreeMap::new(), chest_records: vec![], skips: Value::Object(Map::new()), seed_markers: vec![], goal: None, extra_sources: vec![] };
    if settings.categories.values().any(|v| v.as_bool().unwrap_or(false)) { bail!("Category randomizer: not ported yet."); }
    if let Some(_) = &settings.full {
        let mut maps = std::mem::take(&mut g.maps);
        let mut sources = std::mem::take(&mut g.sources);
        let (plan, modified, new) = build_full(game, settings, &mut maps, &mut sources, report)?;
        g.maps = maps; g.sources = sources;
        g.extra = modified; g.new_files = new; g.plan = Some(plan);
    }
    let active = settings.randomize_chests && settings.excluded_checks.len() < crate::catalog::kokiri_chests::CHESTS.len();
    if active { bail!("Kokiri chest randomizer: not ported yet."); }
    if settings.open_forest {
        report("Opening the way to Hyrule and fixing collision…");
        let raw = g.cur_map(KOKIRI_MAP)?;
        let (st, raw) = q::patch_forest(&g.cur_map(q::STATIC)?, &raw)?;
        g.maps.insert(q::STATIC.into(), st);
        let (physics, _) = q::patch_baked_wall(&game.read_plain(q::PHYSICS)?)?;
        g.compress_into_files(q::PHYSICS, &physics)?;
        g.maps.insert(KOKIRI_MAP.into(), raw);
    }
    if settings.skulltulas_always_present {
        report("Night skulltulas present day and night…");
        let mut nocturnal = 0;
        for path in q::nocturnal_skulltula_maps() {
            let cur = g.cur_map(&path)?;
            let edits = q::nocturnal_skulltula_edits(&byml::root_of(&cur)?);
            if !edits.is_empty() { nocturnal += edits.len(); g.maps.insert(path.clone(), byml::patch_strings(&cur, &edits)?); }
        }
        if nocturnal == 0 { bail!("Night skulltulas not found in the maps."); }
        g.fix(q::NIGHT_SKULLTULA_MODULE, |r| Ok(q::keep_night_skulltulas_by_day(r)?.0))?;
    }
    if g.plan.is_some() {
        for (path, edits) in q::FLAG_MODULES { g.fix(path, |r| q::keep_flagged_checks(r, edits))?; }
        let shuffled = |id: &str| g.plan.as_ref().and_then(|p| p["placements"].as_array()).is_some_and(|a| a.iter().any(|p| p["id"] == id));
        let (letter, sun) = (shuffled(q::LETTER_CHECK), shuffled(q::SUN_CHECK));
        let pond = shuffled(super::full_randomizer::POND_CRATE) || shuffled(super::full_randomizer::POND_SKULLTULA);
        if pond { g.fix(q::POND_MODULE.0, |r| q::keep_flagged_checks(r, q::POND_MODULE.1))?; }
        if letter { g.fix(q::LETTER_MODULE.0, |r| q::keep_flagged_checks(r, q::LETTER_MODULE.1))?; }
        if sun { for path in q::GET_FLOWS { g.fix(path, q::keep_sun_quest)?; } }
    }
    report("Save Warp button in the pause menu…");
    {
        let ex = &g.extra;
        let read = |p: &str| -> Result<Vec<u8>> { match ex.get(p) { Some(b) => Ok(b.clone()), None => game.read(p) } };
        let read_archive = |p: &str| -> Result<Vec<u8>> { match ex.get(p) { Some(b) => Ok(b.clone()), None => game.read_plain(p) } };
        let mut msgs = messages(game);
        msgs.sort();
        let out = save_warp::patch_save_warp(&read, &msgs, &read_archive)?;
        g.extra.extend(out);
    }
    let identity = settings_identity(settings)?;
    let marker_name = format!("{SEED_MARKER_PREFIX}{identity}");
    let full_opts = settings.full.clone();
    let mut stones: Vec<&'static str> = vec![];
    if let Some(fo) = &full_opts {
        let plan = g.plan.clone().unwrap();
        report("Opening the full Kokiri shop…");
        let mut opened = 0;
        for path in q::KOKIRI_SHOP_MAPS {
            let (patched, count) = q::open_kokiri_shop(&g.cur_map(path)?, &marker_name)?;
            if count > 0 { g.maps.insert(path.to_string(), patched); opened += count; }
        }
        if opened == 0 { bail!("Kokiri shop not found in the maps."); }
        let mut released = 0;
        for path in q::KOKIRI_SHOP_PACKS {
            let (patched, count) = q::release_kokiri_shop_goods(&g.cur(path)?)?;
            if count > 0 { g.extra.insert(path.to_string(), patched); released += count; }
        }
        if released == 0 { bail!("Kokiri shop sale conditions not found."); }
        let mut freed = 0;
        for path in q::BOMB_LIFT_PACKS {
            let (patched, count) = q::free_bomb_lift(&g.cur(path)?)?;
            if count > 0 { g.extra.insert(path.to_string(), patched); freed += count; }
        }
        if freed == 0 { bail!("Bomb lift parameter not found."); }
        g.fix(q::DC_BOULDER_MODULE, |r| Ok(q::let_bombs_break_dc_boulder(r)?.0))?;
        g.fix(q::SCRUB_FLOW, |r| Ok(q::keep_one_scrub_good(r)?.0))?;
        g.fix(q::ACTION_GUIDE_FLOW, |r| Ok(q::ocarina_guide_on_get(r)?.0))?;
        if let Some(records) = plan.get("key_items").and_then(|v| v.as_array()).filter(|a| !a.is_empty()).cloned() {
            let mut hook = Value::Null;
            g.fix(q::ACTION_GUIDE_FLOW, |r| { let (b, h) = crate::patching::key_adapter::add_key_hook(r, &records)?; hook = h; Ok(b) })?;
            g.skips["key_items"] = serde_json::json!({"records": records, "hook": hook});
        }
        if let Some(records) = plan.get("fake_traps").and_then(|v| v.as_array()).filter(|a| !a.is_empty()).cloned() {
            let mut hook = Value::Null;
            g.fix(q::ACTION_GUIDE_FLOW, |r| { let (b, h) = crate::patching::fake_traps::add_trap_hook(r, &records)?; hook = h; Ok(b) })?;
            g.skips["fake_traps"] = serde_json::json!({"records": records, "hook": hook});
        }
        let tokens: Vec<String> = plan["progressive"]["actors"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        if !tokens.is_empty() {
            g.fix(q::ACTION_GUIDE_FLOW, |r| Ok(crate::patching::progressive::add_converter(r, &tokens)?.0))?;
        }
        g.fix(q::SWORD_CHEST_FLOW, |r| Ok(q::skip_kokiri_sword_cutscene(r)?.0))?;
        // Story locks (patching/story_fixes.py).
        g.fix(CHALLENGES, extra::lost_dog_quest_from_start)?;
        for (path, fix) in extra::gerudo_resource_fixes() { g.fix(&path, |r| fix(r))?; }
        let requirement = crate::logic::rando_options::escape_requirement(fo);
        stones = story::stone_set(requirement.as_str().unwrap_or("all"))?;
        g.fix(extra::SCHEDULES, extra::stunnable_before_intro)?;
        let mut goron = None;
        let mut zora = false;
        for (key, location) in [("goron", "GC Rolling Goron as Adult"), ("zora", "ZD King Zora Thawed")] {
            let gid = format!("npc#{location}");
            if let Some(p) = plan["placements"].as_array().and_then(|a| a.iter().find(|p| p["id"] == gid.as_str())) {
                let flag = plan["matches"][&gid]["tracking_flag"].as_str().unwrap_or("").to_string();
                if key == "goron" { goron = Some(Gift { actor: p["after"].as_str().unwrap_or("").to_string(), flag }); } else { zora = true; }
            }
        }
        for (path, fix) in story::flow_fixes(stones.clone(), goron, zora) { g.fix(&path, |r| fix(r))?; }
        let steps = chart::challenge_steps(&game.read_plain(CHALLENGES)?)?;
        g.fix(extra::ESCAPE_FLOW, |r| extra::field_step_after_escape(r, &steps))?;
        g.fix(extra::DISPLAY_SHOP_FLOW, extra::patch_display_shop)?;
        if crate::patching::child_castle_skip::enabled(Some(fo)) {
            use crate::patching::child_castle_skip as ccs;
            let castle_steps = chart::challenge_steps(&game.read_plain(CHALLENGES)?)?;
            let mut report = serde_json::Map::new();
            for path in ccs::guarded_flows() {
                let mut rep = Value::Null;
                g.fix(path, |r| { let (b, x) = ccs::guard_flow(path, r, &castle_steps)?; rep = x; Ok(b) })?;
                report.insert(path.into(), rep);
            }
            let members: Vec<String> = game.members.keys().cloned().collect();
            let (schedules, talks) = ccs::kokiri_paths(&members);
            let mut kokiri = serde_json::Map::new();
            for path in schedules {
                let (raw, count) = ccs::kokiri_schedule(&g.cur(&path)?)?;
                if count > 0 { g.extra.insert(path.clone(), raw); kokiri.insert(path, serde_json::json!(count)); }
            }
            for path in talks {
                let (raw, changed) = ccs::kokiri_talk(&g.cur(&path)?)?;
                if !changed.is_empty() { g.extra.insert(path.clone(), raw); kokiri.insert(path, serde_json::json!(changed)); }
            }
            if kokiri.is_empty() { bail!("No Kokiri state waiting for Zelda found."); }
            g.fix(ccs::SARIA_MODULE, ccs::saria_waits_for_deku_tree)?;
            g.skips["child_castle"] = serde_json::json!({"guards": report, "kokiri": kokiri});
        }
        {
            let ex = &g.extra;
            let read_flow = |p: &str| -> Result<Vec<u8>> { match ex.get(p) { Some(b) => Ok(b.clone()), None => game.read_plain(p) } };
            let arrivals = story::keep_first_arrivals_forward(&read_flow, &game.read_plain(CHALLENGES)?)?;
            for (p, b) in arrivals { g.extra.insert(p, b); }
        }
        g.fix_map(story::ZORA_RIVER_MAP, |r| { let e = story::zora_river_wall_edits(&byml::root_of(r)?)?; byml::patch_strings(r, &e) })?;
        g.fix_map(story::ZORA_RIVER_CHILD_MAP, |r| { let e = story::zora_river_child_wall_edits(&byml::root_of(r)?)?; byml::patch_strings(r, &e) })?;
        g.fix_map(story::LAKE_TREE_MAP, |r| { let e = story::lake_tree_wall_edits(&byml::root_of(r)?)?; byml::patch_strings(r, &e) })?;
        for (path, list) in story::BOMBCHU_SHOP_ACTORS {
            g.fix_map(path, |r| { let e = story::bombchu_shop_actor_edits(&byml::root_of(r)?, list)?; byml::patch_strings(r, &e) })?;
        }
        g.fix(story::PEDESTAL_MODULE, story::pedestal_after_first_adult_arrival)?;
        g.fix(story::LIGHT_ARROWS_MODULE, story::light_arrows_on_medallions)?;
        g.fix(story::PRELUDE_MODULE, story::prelude_on_forest_medallion)?;
        g.fix(GAMEDATA, story::kakariko_burning_on_medallions)?;
        g.fix(GAMEDATA, story::sheik_temple_expression)?;
        g.fix(story::SHEIK_TEMPLE_MODULE, story::sheik_leaves_the_pedestal)?;
        g.fix(GAMEDATA, story::scene_expressions)?;
        g.fix(GAMEDATA, extra::membership_expressions)?;
        let door = crate::logic::rando_options::stored_value(fo, "door_of_time_requirement");
        g.fix(GAMEDATA, |r| story::door_song_condition(r, door.as_str().unwrap_or("song")))?;
        for (path, fix) in story::scene_module_fixes() { g.fix(&path, |r| fix(r))?; }
        let st = stones.clone();
        g.fix(q::ACTION_GUIDE_FLOW, |r| story::zelda_escape_on_item_get(r, &st))?;
        let options = plan.get("options").and_then(|o| o.as_object()).cloned().unwrap_or_default();
        let openings = [("zora_fountain", Value::from("open")), ("open_kakariko", Value::from("open")), ("open_door_of_time", Value::from(true)),
            ("gerudo_fortress", Value::from("fast")), ("open_gerudo_valley_bridge", Value::from(true))];
        if openings.iter().any(|(o, v)| options.get(*o) == Some(v)) || crate::logic::rando_options::escape_requirement(&options) == "song" {
            let gref = &g;
            let current = |p: &str| -> Result<Vec<u8>> { gref.cur(p) };
            let gamedata = current(GAMEDATA)?;
            let (gd, files, reports) = crate::patching::world_openings::apply_openings(&options, &current, &gamedata, &game.read_plain(CHALLENGES)?)?;
            g.extra.insert(GAMEDATA.into(), gd);
            g.extra.extend(files);
            g.skips["openings"] = reports;
        }
    }
    if stop == 1 { return Ok(g); }
    // Saved flags of every seed.
    let goal_name = settings.archipelago.as_ref().map(|_| format!("{GOAL_MARKER_PREFIX}{identity}"));
    let mut flags: BTreeMap<String, bool> = BTreeMap::new();
    flags.insert(marker_name.clone(), false);
    flags.insert(save_warp::SAVE_WARP_FLAG.into(), false);
    if full_opts.is_some() { for f in story::saved_flags() { flags.insert(f, false); } }
    if let Some(gn) = &goal_name { flags.insert(gn.clone(), false); }
    g.fix(GAMEDATA, |r| add_saved_flags(r, &flags))?;
    let mut markers = BTreeMap::new();
    markers.insert("Event3".to_string(), marker_name.clone());
    let (opening, seed_markers) = event_patch::add_collection_markers(&game.read_plain(OPENING)?, &markers)?;
    g.seed_markers = seed_markers;
    g.extra.insert(OPENING.into(), opening);
    let mut badges = Map::new();
    for badge in title_badge::BADGE_FILES { let (b, r) = title_badge::add_title_badge(&game.read_plain(badge)?, settings.archipelago.is_some())?; g.extra.insert(badge.into(), b); badges.insert(badge.into(), r); }
    g.skips["title_badge"] = Value::Object(badges);
    if let Some(gn) = &goal_name {
        // Set once Ganon's defeat completes the native challenge, just before the ending.
        const GOAL_FLOW: &str = "Event/EventFlow/Defeat_Ganon.bfevfl.zs";
        let mut markers = BTreeMap::new();
        markers.insert("Event37".to_string(), gn.clone());
        let mut goal_markers = vec![];
        g.fix(GOAL_FLOW, |r| { let (b, m) = event_patch::add_collection_markers(r, &markers)?; goal_markers = m; Ok(b) })?;
        g.goal = Some((gn.clone(), goal_markers));
    }
    if let Some(_fo) = &full_opts {
        let plan = g.plan.clone().unwrap();
        let mut pouch: Vec<String> = STARTING_ITEMS.iter().map(|s| s.to_string()).collect();
        if crate::patching::adult_start::enabled(full_opts.as_ref()) && !full_opts.as_ref().unwrap().get("shuffle_master_sword").map(crate::pyv::truthy).unwrap_or(false) {
            pouch.extend(crate::patching::adult_start::START_ACTORS.iter().map(|s| s.to_string()));
        }
        if let Some(st) = plan.get("starting").and_then(|v| v.as_array()) { for s in st { pouch.push(s["actor"].as_str().unwrap_or("").to_string()); } }
        g.fix(OPENING, |r| event_patch::add_pouch_items(r, "RandoCollected_Event3", &pouch))?;
        let fo = full_opts.as_ref().unwrap();

        if crate::patching::adult_start::enabled(Some(fo)) {
            let mut rep = Value::Null;
            g.fix(OPENING, |r| { let (b, x) = crate::patching::adult_start::patch_opening(r)?; rep = x; Ok(b) })?;
            g.skips["adult_start"] = rep;
        }
        let mut values: BTreeMap<String, Value> = BTreeMap::new();
        for (k, v) in start_dungeon_values(fo) { values.insert(k, v); }
        for (k, v) in story::story_start_values() { values.insert(k, Value::Bool(v)); }
        for (k, v) in area_presentations::start_values() { values.insert(k, v); }
        if crate::patching::adult_start::enabled(Some(fo)) {
            for k in crate::patching::adult_start::MAP_VALUES { values.insert(k.into(), Value::Bool(true)); }
        }
        let trials = crate::patching::ganon_trials::start_values(fo.get("trials").and_then(|v| v.as_i64()).unwrap_or(6));
        if !trials.is_empty() {
            let known = chart::all_hashes(&byml::load(&g.cur(GAMEDATA)?)?);
            for (k, v) in trials {
                if !known.contains(&(crate::catalog::hashing::murmur3(&k) as u64)) { bail!("Ganon's Castle trials: unknown game flag {k}"); }
                values.insert(k, v);
            }
        }
        if settings.auto_skip_cutscenes {
            let known = chart::all_hashes(&byml::load(&g.cur(GAMEDATA)?)?);
            for k in auto_skip::START_FLAGS {
                if !known.contains(&(crate::catalog::hashing::murmur3(k) as u64)) { bail!("Automatic skip: unknown game flag {k}"); }
                values.insert(k.to_string(), Value::Bool(true));
            }
        }
        let castle_skip = crate::patching::child_castle_skip::enabled(Some(fo));
        if castle_skip { for (k, v) in crate::patching::child_castle_skip::START_VALUES { values.insert(k.into(), Value::Bool(v)); } }
        let visited = area_presentations::with_area_visits(&values.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
        let values: BTreeMap<String, Value> = visited.into_iter().collect();
        if !values.is_empty() {
            let typed: BTreeMap<String, event_patch::StartValue> = values.iter().map(|(k, v)| Ok((k.clone(), event_patch::StartValue::from_json(v)?))).collect::<Result<_>>()?;
            g.fix(OPENING, |r| event_patch::add_start_values(r, "RandoCollected_Event3", &typed))?;
        }
        g.start_values = values;
        if castle_skip {
            let door_ready = stones.is_empty();
            let read = |p: &str| -> Result<Vec<u8>> { game.read_plain(p) };
            let params = crate::patching::child_castle_skip::start_step_params(&read, door_ready)?;
            let mut rep = Value::Null;
            g.fix(OPENING, |r| { let (b, x) = crate::patching::child_castle_skip::add_start_steps(r, &params)?; rep = x; Ok(b) })?;
            g.skips["child_castle_start"] = rep;
        }
        if settings.free_scarecrow {
            g.fix(free_calls::OCARINA_FLOW, free_calls::free_scarecrow)?;
            g.skips["free_scarecrow"] = Value::Bool(true);
        }
        if settings.free_epona {
            g.fix(free_calls::SONG_FLOW, free_calls::song_owns_epona)?;
            let own = free_calls::own_flow(&game.read_plain(free_calls::SONG_FLOW)?)?;
            g.new_files.insert(free_calls::OWN_FLOW.into(), (own, free_calls::SONG_FLOW.into()));
            g.skips["free_epona"] = Value::Bool(true);
        }
        let poe_count = fo.get("big_poe_count").and_then(|v| v.as_i64()).unwrap_or(10);
        if poe_count != 10 {
            for path in crate::randomizer::generate::event_paths(game, crate::patching::adult_start::POE_FLOW) {
                g.fix(&path, |r| crate::patching::adult_start::patch_big_poes(r, poe_count))?;
            }
            g.skips["big_poes"] = serde_json::json!(poe_count);
            g.skips["big_poe_points"] = serde_json::json!(crate::patching::adult_start::poe_points(poe_count));
        }
        let cucco_count = fo.get("chicken_count").and_then(|v| v.as_i64()).unwrap_or(7);
        if cucco_count != 7 {
            use crate::patching::cuccos;
            let flows = crate::randomizer::generate::event_paths(game, cuccos::FLOW);
            if flows.is_empty() { bail!("Cucco minigame flow not found."); }
            for path in flows { g.fix(&path, |r| cuccos::patch_flow(r, cucco_count))?; }
            g.fix(cuccos::LOGIC_MODULE, |r| cuccos::patch_logic(r, cucco_count))?;
            let mut paths = crate::randomizer::generate::messages(game);
            paths.sort();
            g.fix_all(&paths, |_, r| cuccos::patch_messages(r, cucco_count))?;
            g.skips["cuccos"] = serde_json::json!(cucco_count);
        }
    }
    report("Area presentations skipped…");
    {
        let ex = &g.extra;
        let current = |p: &str| -> Result<Vec<u8>> { match ex.get(p) { Some(b) => Ok(b.clone()), None => game.read_plain(p) } };
        let (flows, _) = area_presentations::presentation_files(&current, full_opts.is_some(), settings.auto_skip_cutscenes)?;
        g.extra.extend(flows);
    }
    let fast_chests = full_opts.as_ref().and_then(|f| f.get("fast_chests")).map(crate::pyv::truthy).unwrap_or(false);
    if settings.skip_chest_cutscenes || fast_chests {
        g.fix(q::CHEST_FLOW, |r| Ok(q::quick_chest(r)?.0))?;
        g.fix(q::SMALL_CHEST_FLOW, |r| Ok(q::quick_small_chest(r)?.0))?;
    }
    if settings.auto_skip_cutscenes {
        report("Cinématiques et dialogues passés automatiquement…");
        let paths: Vec<String> = game.members.keys().filter(|p| p.starts_with("Event/EventFlow/") && p.ends_with(".bfevfl.zs")).cloned().collect();
        let (files, n) = {
            let ex = &g.extra;
            let current = |p: &str| -> Result<Vec<u8>> { match ex.get(p) { Some(b) => Ok(b.clone()), None => game.read_plain(p) } };
            let settings_raw = game.read_plain(q::EVENT_SETTINGS)?;
            game.unlogged(|| auto_skip::files(&paths, &current, &settings_raw))?
        };
        for p in files.keys() { if !g.extra.contains_key(p) { game.read(p)?; } }
        g.skips["auto_skip_cutscenes"] = serde_json::json!({"flows": files.len(), "scenes": n.scenes, "lines": n.lines, "waits": n.waits, "links": n.other});
        g.extra.extend(files);
    }
    if settings.skip_locked_cutscenes {
        let names: std::collections::BTreeSet<String> = game.members.keys().filter(|p| p.starts_with("Event/EventFlow/") && p.ends_with(".bfevfl.zs"))
            .map(|p| p["Event/EventFlow/".len()..p.len() - ".bfevfl.zs".len()].to_string()).collect();
        let candidates: Vec<String> = q::skip_window_candidates(&game.read_plain(q::EVENT_SETTINGS)?)?.into_iter()
            .filter(|n| !g.extra.contains_key(&format!("Event/EventFlow/{n}.bfevfl.zs"))).collect();
        let (files, _) = game.unlogged(|| q::cutscene_window_files(&|p| game.read_plain(p), &names, &candidates))?;
        g.extra.extend(files);
    }
    if settings.free_epona && full_opts.is_some() { g.fix(event_info::GAME_ANALYZED_EVENT_INFO, free_calls::analyzed_row)?; }
    complete_event_info(&mut g)?;
    let (dialogues, _) = q::patch_dialogues(&game.read_plain(q::EVENT_SETTINGS)?, settings.skip_auto_dialogues, true)?;
    g.extra.insert(q::EVENT_SETTINGS.into(), dialogues);
    if settings.free_epona && full_opts.is_some() { g.fix(q::EVENT_SETTINGS, free_calls::event_row)?; }
    // Items of other worlds: the client sets a Bool in the game's memory, the global sequence
    // starts the dispatcher event (patching/ap_mailbox).
    let remote: Vec<serde_json::Value> = settings.archipelago.as_ref().and_then(|a| a.get("remote")).and_then(|r| r.as_array()).cloned().unwrap_or_default();
    let mailbox_items = crate::patching::ap_mailbox::records(&remote)?;
    if !mailbox_items.is_empty() {
        use crate::patching::ap_mailbox as mb;
        report("Archipelago item reception…");
        let flow = mb::add_entries(&g.cur(mb::FLOW_PATH)?, &mailbox_items)?;
        g.extra.insert(mb::FLOW_PATH.into(), flow);
        g.fix(mb::EVENT_SETTINGS, |raw| mb::add_event_rows(raw, &mailbox_items))?;
        let info = event_info::GAME_ANALYZED_EVENT_INFO;
        let (row, mailbox_row) = {
            let ex = &g.extra;
            let flows = |name: &str| -> Option<Vec<u8>> {
                let p = event_info::flow_path(name);
                if name != mb::FLOW && !game.has(&p) { return None; }
                match ex.get(&p) { Some(b) => Some(b.clone()), None => game.read_plain(&p).ok() }
            };
            let charts = event_info::Charts::new(flows);
            mb::add_analyzed_rows(&g.cur(info)?, &mailbox_items, &charts)?
        };
        g.extra.insert(info.into(), row);
        g.plain.insert(mb::MAIN_UPDATE.into(), mb::patch_main_update(&game.read(mb::MAIN_UPDATE)?, &mailbox_items)?);
        let mut flags = std::collections::BTreeMap::new();
        flags.insert(mb::SIGNAL.to_string(), false);
        for r in &mailbox_items { for k in ["recv", "got"] { flags.insert(r[k].as_str().unwrap().to_string(), false); } }
        g.fix(GAMEDATA, |raw| add_saved_flags(raw, &flags))?;
        g.skips["ap_mailbox"] = serde_json::json!({"items": mailbox_items, "row": mailbox_row, "signal": mb::SIGNAL});
    }
    if let Some(plan) = g.plan.clone() {
        let tokens: Vec<String> = plan["progressive"]["actors"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        if !tokens.is_empty() {
            g.fix(progressive::EVENT_SETTINGS, progressive::watch_event_row)?;
            let info = event_info::GAME_ANALYZED_EVENT_INFO;
            let (row, _) = {
                let ex = &g.extra;
                let watch = |name: &str| -> Option<Vec<u8>> {
                    let p = event_info::flow_path(name);
                    if !game.has(&p) { return None; }
                    match ex.get(&p) { Some(b) => Some(b.clone()), None => game.read_plain(&p).ok() }
                };
                let charts = event_info::Charts::new(watch);
                progressive::watch_analyzed_row(&g.cur(info)?, &charts)?
            };
            g.extra.insert(info.into(), row);
            let main = match g.plain.get(progressive::MAIN_UPDATE) { Some(b) => b.clone(), None => game.read(progressive::MAIN_UPDATE)? };
            g.plain.insert(progressive::MAIN_UPDATE.into(), progressive::patch_main_update(&main, &tokens)?);
        }
    }
    if stop == 2 { return Ok(g); }
    if full_opts.as_ref().map(|f| crate::patching::ganon_trials::enabled(f)).unwrap_or(false) {
        report("Trial doors locked by their medallion…");
        use crate::patching::{chest_flags as cf, ganon_trials as gt};
        let settings_raw = g.cur(cf::EVENT_SETTINGS)?;
        let rows: std::collections::HashMap<String, byml::Node> = byml::root_of(&settings_raw)?.as_arr().map(|a| a.iter()
            .map(|r| (r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("").to_string(), r.clone())).collect()).unwrap_or_default();
        let records = gt::door_records(&byml::root_of(&g.cur_map(gt::MAP)?)?, &rows)?;
        g.fix_map(gt::MAP, |r| byml::patch_strings(r, &gt::map_edits(&records)))?;
        for (path, recs) in cf::by_flow(&records) { g.fix(&path, |r| gt::add_entries(r, &recs))?; }
        g.extra.insert(cf::EVENT_SETTINGS.into(), cf::add_rows(&settings_raw, &records)?);
        let (analyzed, count) = cf::add_analyzed_rows(&g.cur(cf::ANALYZED)?, &records)?;
        g.extra.insert(cf::ANALYZED.into(), analyzed);
        g.skips["ganon_trials"] = serde_json::json!({"doors": records.iter().map(|r| r.json()).collect::<Vec<_>>(), "analyzed_rows": count});
    }
    if let Some(plan) = g.plan.clone() {
        report("Opening flags of the chests…");
        use crate::patching::chest_flags as cf;
        let settings_raw = g.cur(cf::EVENT_SETTINGS)?;
        let rows_node = byml::root_of(&settings_raw)?;
        let settings_rows: std::collections::HashMap<String, byml::Node> = rows_node.as_arr().map(|a| a.iter()
            .map(|r| (r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("").to_string(), r.clone())).collect()).unwrap_or_default();
        let placements = plan["placements"].as_array().cloned().unwrap_or_default();
        let mut flagged: Vec<(String, String, Vec<(String, usize)>)> = placements.iter().map(|p| (
            p["id"].as_str().unwrap_or("").to_string(), p["source"].as_str().unwrap_or("").to_string(), pairs_of(&p["variants"]))).collect();
        for (gid, vars) in cf::vanilla_placements(&plan["matches"], &placements) { flagged.push((gid, "chest".into(), vars)); }
        let (records, _skipped) = {
            let maps = &g.maps;
            let map_root = |path: &str| -> Result<byml::Node> { match maps.get(path) { Some(b) => byml::root_of(b), None => byml::root_of(&game.read_plain(path)?) } };
            cf::plan_records(&flagged, &map_root, &identity, &settings_rows)?
        };
        for (resource, edits) in cf::map_edits(&records) {
            g.fix_map(&resource, |r| byml::patch_strings(r, &edits))?;
        }
        for (path, recs) in cf::by_flow(&records) { g.fix(&path, |r| cf::add_entries(r, &recs))?; }
        g.extra.insert(cf::EVENT_SETTINGS.into(), cf::add_rows(&settings_raw, &records)?);
        let (analyzed, analyzed_count) = cf::add_analyzed_rows(&g.cur(cf::ANALYZED)?, &records)?;
        g.extra.insert(cf::ANALYZED.into(), analyzed);
        let flags: BTreeMap<String, bool> = records.iter().map(|r| (r.flag.clone(), false)).collect();
        g.fix(GAMEDATA, |r| add_saved_flags(r, &flags))?;
        if let Some(p) = g.plan.as_mut() { for r in &records { p["matches"][&r.id]["tracking_flag"] = Value::from(r.flag.clone()); } }
        g.skips["chest_flags"] = serde_json::json!({"records": records.iter().map(|r| r.json()).collect::<Vec<_>>(), "skipped": _skipped, "analyzed_rows": analyzed_count});
        g.chest_records = records;
        let (mido, _) = q::keep_mido_at_post(&game.read(q::MIDO_SCHEDULE)?)?;
        g.plain.insert(q::MIDO_SCHEDULE.into(), mido);
    }
    if stop == 3 { return Ok(g); }
    if let (Some(fo), Some(plan), true) = (&full_opts, g.plan.clone(), settings.gossip_hints > 0) {
        use crate::patching::gossip_hints as gh;
        report("Indices des Pierres à potins…");
        let cfg = gh::Config { stages: settings.gossip_hints, minutes: settings.gossip_minutes };
        let patch = settings.archipelago.clone().map(Value::Object);
        let steps = gh::plan_steps(&plan, fo, settings.open_forest, patch.as_ref());
        g.fix(GAMEDATA, |r| gh::register(r, &steps))?;
        g.fix(gh::FLOW, |r| gh::patch_flow(r, &steps, cfg))?;
        let main = match g.plain.get(gh::MAIN_UPDATE) { Some(b) => b.clone(), None => game.read(gh::MAIN_UPDATE)? };
        g.plain.insert(gh::MAIN_UPDATE.into(), gh::patch_main_update(&main, &steps)?);
        g.fix_all(&messages(game), |path, r| {
            let language = path["Mals/".len()..].split('.').next().unwrap_or("");
            gh::patch_messages(r, language, &steps, cfg)
        })?;
        g.skips["gossip_hints"] = serde_json::json!({"stages": cfg.stages, "minutes": cfg.minutes, "steps": steps.len()});
    }
    {
        use crate::patching::late_fixes as lf;
        let read = |p: &str| game.read_plain(p);
        lf::bomb_refills(&mut g.extra, &mut g.new_files, &read)?;
        for (path, fix) in lf::elemental_arrow_fixes() {
            if path.ends_with(".zs") { g.fix(path, fix)?; }
            else {
                let raw = match g.plain.get(path) { Some(b) => b.clone(), None => game.read(path)? };
                g.plain.insert(path.into(), fix(&raw)?);
            }
        }
        if full_opts.as_ref().and_then(|f| f.get("blue_fire_arrows")).map(crate::pyv::truthy).unwrap_or(false) {
            use crate::patching::blue_fire_arrows as bf;
            g.fix("Pack/Actor/NormalArrow.pack.zs", bf::patch_arrow)?;
            for p in bf::ice_packs() { g.fix(&p, bf::patch_ice)?; }
            g.skips["blue_fire_arrows"] = Value::Bool(true);
        }
        lf::magic_capacity(&mut g.extra, &mut g.new_files, &read)?;
    }
    if stop == 4 { return Ok(g); }    let _ = opt;
    Ok(g)
}

/// key_adapter.start_dungeon_values.
pub fn start_dungeon_values(options: &Map<String, Value>) -> Vec<(String, Value)> {
    use crate::catalog::keys::{BOSS_KEY_DUNGEONS, MAP_DUNGEONS, RING_DUNGEONS};
    let mut v = Vec::new();
    let is = |k: &str, want: &str| options.get(k).and_then(|x| x.as_str()) == Some(want);
    if is("shuffle_mapcompass", "startwith") {
        for f in MAP_DUNGEONS { v.push((format!("DungeonInfo.{f}.IsGetMap"), Value::Bool(true))); v.push((format!("DungeonInfo.{f}.IsGetCompass"), Value::Bool(true))); }
    }
    if is("shuffle_smallkeys", "remove") {
        for (f, n) in RING_DUNGEONS { v.push((format!("DungeonInfo.{f}.SmallKeyNum"), Value::from(*n))); v.push((format!("DungeonInfo.{f}.SmallKeyTotalNum"), Value::from(*n))); }
    }
    if is("shuffle_bosskeys", "remove") {
        for f in BOSS_KEY_DUNGEONS { v.push((format!("DungeonInfo.{f}.IsGetBossKey"), Value::Bool(true))); }
    }
    v
}

/// randomizer_core.complete_event_info.
/// Returns the summary of what was added (the `skips` entries), like Python.
pub fn complete_event_info(g: &mut Gen) -> Result<Map<String, Value>> {
    use crate::patching::event_info::*;
    let game = g.game;
    let mut skips = Map::new();
    let changed: BTreeMap<String, Vec<u8>> = g.extra.iter().filter_map(|(p, b)| flow_name(p).map(|n| (n, b.clone()))).collect();
    let vanilla = |name: &str| -> Option<Vec<u8>> { let p = flow_path(name); if game.has(&p) { game.unlogged(|| game.read_plain(&p)).ok() } else { None } };
    let added = new_subflows(&changed, &vanilla);
    let current = |name: &str| -> Option<Vec<u8>> { changed.get(name).cloned().or_else(|| vanilla(name)) };
    if !added.is_empty() {
        let charts = Charts::new(current);
        let info = if g.skips.get("free_epona").is_some() { g.cur(GAME_ANALYZED_EVENT_INFO)? } else { game.read_plain(GAME_ANALYZED_EVENT_INFO)? };
        let settings_root = byml::root_of(&game.read_plain(q::EVENT_SETTINGS)?)?;
        let (b, summary) = add_subflow_dependencies(&info, &settings_root, &added, &charts)?;
        g.extra.insert(GAME_ANALYZED_EVENT_INFO.into(), b);
        skips.insert("subflow_dependencies".into(), summary);
    }
    let events = new_transitions(&changed, &vanilla);
    if !events.is_empty() {
        let charts = Charts::new(current);
        let source = g.cur(GAME_ANALYZED_EVENT_INFO)?;
        let settings_root = byml::root_of(&game.read_plain(q::EVENT_SETTINGS)?)?;
        let (b, summary) = add_child_events(&source, &settings_root, &events, &charts)?;
        g.extra.insert(GAME_ANALYZED_EVENT_INFO.into(), b);
        skips.insert("child_events".into(), summary);
    }
    Ok(skips)
}
fn pairs_of(v: &Value) -> Vec<(String, usize)> {
    v.as_array().map(|a| a.iter().filter_map(|x| match x {
        Value::Array(p) if p.len() == 2 => Some((p[0].as_str()?.to_string(), p[1].as_u64()? as usize)),
        Value::Object(o) => Some((o.get("resource")?.as_str()?.to_string(), o.get("index")?.as_u64()? as usize)),
        _ => None,
    }).collect()).unwrap_or_default()
}