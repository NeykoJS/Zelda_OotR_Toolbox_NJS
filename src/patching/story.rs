//! Story locks broken by items found in any order (patching/story_fixes.py).
use crate::evfl::{CValue, EntryPoint};
use crate::formats::byml::{self, ix, k, After, Before, Change, Node};
use crate::patching::chart::{self, bool_input, edit_ainb, edit_ainb_doc, guard_requests, m, params_eq, Chart, Steps};
use crate::patching::flowedit::{b, container, i, s};
use crate::patching::story_extra::{self as extra, ainb_flag, Fix};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

pub const FIRE_STONE_FLOW: &str = "Event/EventFlow/Get_StoneOfFire.bfevfl.zs";
const DARUNIA_GIFT_FLOW: &str = "Event/EventFlow/Dm_Goron_0030.bfevfl.zs";
const EPONA_FLOW: &str = "Event/EventFlow/SubEvent_GetEponaSong.bfevfl.zs";
const FAIRY_CALL_FLOW: &str = "Event/EventFlow/TriForcePoint.bfevfl.zs";
const GREAT_FAIRIES: [(&str, &str, &str); 6] = [("Din", "Event212", "Item_DinFire"), ("Power", "Event141", "Item_FairyBless_MP"),
    ("Frore", "Event174", "Item_FaroreWind"), ("Nayru", "Event163", "Item_NayruLove"),
    ("Wisdom", "Event144", "Item_FairyBless_MPDouble"), ("Courage", "Event144", "Item_FairyBless_DefenseDouble")];
const GREAT_FAIRY_FLAG_PREFIX: &str = "RandoGreatFairy_";
const DARUNIA_GIFT_PLAYED: &str = "HavePlayedEvent.Dm_Goron_0030";
const AFTER_SARIA_PLAY: &str = "Get_StoneOfFire_IsAfter_SariaMelodyPlay_Exp";
const TALON_AWAKE: &str = "HavePlayedEvent.Dm_HrlCastle_0020";
const SECOND_MALON: &str = "IsMalonAppear_HyruleCastleSecondTime";

fn fairy_flow(name: &str) -> String { format!("Event/EventFlow/Dm_FairyFountain_{name}.bfevfl.zs") }
fn fairy_flag_of(game_data: &str) -> Option<String> {
    GREAT_FAIRIES.iter().find(|(_, _, a)| format!("IsGet.{a}") == game_data).map(|(n, _, _)| format!("{GREAT_FAIRY_FLAG_PREFIX}{n}"))
}
/// great_fairy_saved_flags + dampe_saved_flags.
pub fn saved_flags() -> Vec<String> {
    let mut v: Vec<String> = GREAT_FAIRIES.iter().map(|(n, _, _)| format!("{GREAT_FAIRY_FLAG_PREFIX}{n}")).collect();
    v.push(DAMPE_FIRST_PRIZE.into());
    v
}
fn gd(flag: &str) -> crate::evfl::Container { container(&[("GameDataName", s(flag)), ("Index", i(-1))]) }
fn gdx(expr: &str) -> crate::evfl::Container { container(&[("GameDataName", s(expr))]) }
const BOOL: &str = "EventQueryIsGameDataBool";
const BOOLX: &str = "EventQueryIsGameDataBoolExp";

fn darunia_gift_after_dungeon(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let check = f.ev("Event39", "switch")?;
    let (gift, done) = (f.case(check, 1), f.case(check, 0));
    if gift.is_none() || done.is_none() { bail!("Unexpected Darunia dance continuation."); }
    let given = f.switch("RandoDaruniaGiftGiven", BOOL, gd(DARUNIA_GIFT_PLAYED), done, gift)?;
    f.set_case(check, 0, given)?;
    let prompt = f.ev("Event82", "switch")?;
    let (late, early) = (f.case(prompt, 0), f.case(prompt, 1));
    if late.map(|e| f.name(e) != "Event278").unwrap_or(true) || early.map(|e| f.name(e) != "Event193").unwrap_or(true) { bail!("Unexpected Darunia ocarina prompt dispatch."); }
    let pg = f.switch("RandoDaruniaOcarinaGiftGiven", BOOL, gd(DARUNIA_GIFT_PLAYED), late, early)?;
    f.set_case(prompt, 0, pg)?;
    f.write()
}
fn keep_fire_quest_forward(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let step = f.ev("Event121", "action")?;
    let ui = f.nxt(step).ok_or_else(|| anyhow!("Unexpected Darunia gift step continuation."))?;
    if f.action_name(ui).as_deref() != Some(chart::PROGRESS_UI) { bail!("Unexpected Darunia gift step continuation."); }
    let resume = f.nxt(ui);
    let links = f.links_to(step);
    if resume.is_none() || links.len() != 1 || links[0].1 != "nxt" { bail!("Unexpected Darunia gift step links."); }
    let guard = f.switch("RandoFireQuestForward", BOOLX, gdx(AFTER_SARIA_PLAY), resume, Some(step))?;
    f.set_nxt(links[0].0, Some(guard))?;
    f.write()
}
fn second_malon_after_talon(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let jabu = f.ev("Event38", "switch")?;
    let appear = f.case(jabu, 1);
    if appear.map(|e| f.name(e) != "Event36").unwrap_or(true) { bail!("Unexpected Malon second visit check."); }
    let away = f.set_bool("RandoMalonNotYetBack", SECOND_MALON, false, None)?;
    let awake = f.switch("RandoTalonAwake", BOOL, gd(TALON_AWAKE), appear, Some(away))?;
    f.set_case(jabu, 1, awake)?;
    f.write()
}
const MALON_CASTLE_GIFT_GIVEN: &str = "HaveTalked_Special.Goto_HyruleCastle_Goto_HyruleCastle_AfterMalonAppear_Event38";
/// Malon at the castle gives her gift once, by her own saved talk flag instead of the quest's step:
/// a shuffled egg that hatched first moved the quest on and her gift was lost.
pub(crate) fn malon_castle_egg_once(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let (gate, marker) = (f.ev("Event41", "switch")?, f.ev("Event76", "action")?);
    let named = |f: &Chart, key: u32| f.case(gate, key).map(|e| f.name(e).to_string());
    let given = [("GameDataName", s(MALON_CASTLE_GIFT_GIVEN)), ("Index", i(-1))];
    let mark = [given[0].clone(), given[1].clone(), ("Value", b(true))];
    if !params_eq(&f.params(gate), &[("GameDataName", s("Goto_HyruleCastle_IsAfter_Step02_01_Exp"))]) || !params_eq(&f.params(marker), &mark)
        || named(&f, 0).as_deref() != Some("Event89") || named(&f, 1).as_deref() != Some("Event189") { bail!("Unexpected Hyrule Castle Malon gift dispatch."); }
    f.set_query(gate, BOOL)?;
    f.set_params(gate, container(&given))?;
    f.write()
}
fn open_bombchu_bowling(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let gate = f.ev("Event137", "switch")?;
    let opened = f.case(gate, 0).ok_or_else(|| anyhow!("Unexpected Bombchu Bowling gate."))?;
    f.set_case(gate, 1, opened)?;
    f.write()
}
fn read_fairy_flags(f: &mut Chart) -> Result<Vec<String>> {
    let mut seen: Vec<String> = Vec::new();
    let mut replaced = Vec::new();
    let names: Vec<String> = f.fc().events.iter().map(|e| e.name.clone()).collect();
    for name in names {
        if seen.contains(&name) { continue; }
        seen.push(name.clone());
        let e = f.find(&name).unwrap();
        if f.fc().events[e].kind() != "switch" || name.starts_with("Rando") || f.query_name(e).as_deref() != Some(BOOL) { continue; }
        let Some(target) = f.param_str(e, "GameDataName").and_then(|g| fairy_flag_of(&g)) else { continue };
        if f.params(e).get("Index") != Some(&i(-1)) { bail!("Unexpected Great Fairy item query: {name}"); }
        f.set_param(e, "GameDataName", s(&target))?;
        replaced.push(name);
    }
    replaced.sort();
    Ok(replaced)
}
fn fairy_reward_flag(raw: &[u8], name: &str, reward: &str) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let gift = f.ev(reward, "subflow")?;
    let links = f.links_to(gift);
    if links.is_empty() || links.iter().any(|l| l.1 == "entry") { bail!("Unexpected Great Fairy reward links: {name}"); }
    let flag = format!("{GREAT_FAIRY_FLAG_PREFIX}{name}");
    let marker = f.set_bool("RandoGreatFairyGiven", &flag, true, Some(gift))?;
    f.redirect(&links, marker)?;
    read_fairy_flags(&mut f)?;
    f.write()
}
fn open_and_count_great_fairies(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let gate = f.ev("Event8", "switch")?;
    let called = f.case(gate, 0).ok_or_else(|| anyhow!("Unexpected Great Fairy call gate."))?;
    f.set_case(gate, 1, called)?;
    let opened = f.write()?;
    let mut f = Chart::new(&opened)?;
    let replaced = read_fairy_flags(&mut f)?;
    let mut want = vec!["Event8", "Event136", "Event137", "Event138", "Event139", "Event140", "Event141"];
    want.sort();
    if replaced != want { bail!("Unexpected Great Fairy count in TriForcePoint."); }
    f.write()
}

// --- maps
pub const ZORA_RIVER_MAP: &str = "Banc/ZoraRiver/ZoraRiver_Adult_Static.bcett.byml.zs";
pub const ZORA_RIVER_CHILD_MAP: &str = "Banc/ZoraRiver/ZoraRiver_Child_Static.bcett.byml.zs";
const ZORA_RIVER_WALL: &str = "FldObj_AirWall_Player_GenerateNavMesh";
const ZORA_RIVER_WALLS: [u64; 7] = [4565321854739336115, 7850395794748438732, 7982339630050931435, 9371429508151251838,
    11266001672277786960, 13781426553798151043, 14077907143773739344];
const ZORA_RIVER_CHILD_WALLS: [u64; 7] = [1671256346243721333, 2863011381430310501, 4942866467657729468, 8855423962460166888,
    12374977777450469396, 14519305071033520687, 15623121253783701078];
pub const LAKE_TREE_MAP: &str = "Banc/HyruleField/HyruleField_Adult_Dynamic.bcett.byml.zs";
const LAKE_TREE_WALL_HASH: u64 = 9829790505452123995;
const CHILDHOOD: &str = "Sequence_IsChildhood";

fn actors(root: &Node) -> &[Node] { root.get("Actors").and_then(|a| a.as_arr()).map(|a| a.as_slice()).unwrap_or(&[]) }
fn presence_edits(root: &Node, walls: &[u64], negation: bool) -> Result<Vec<Change>> {
    let mut edits = Vec::new();
    for ident in walls {
        let idx = actors(root).iter().position(|a| a.get("Hash").and_then(|h| h.as_u64()) == Some(*ident)).ok_or_else(|| anyhow!("Zora's River mouth walls not found."))?;
        let actor = &actors(root)[idx];
        if actor.get("Gyaml").and_then(|v| v.as_str()) != Some(ZORA_RIVER_WALL) || actor.contains("Presence") { bail!("Unexpected Zora's River mouth wall."); }
        let base = |key: &str| vec![k("Actors"), ix(idx), k("Presence"), k(key)];
        edits.push(Change { path: base("FlagName"), before: Before::Absent, after: After::Str(CHILDHOOD.into()) });
        edits.push(Change { path: base("IsCheckLazy"), before: Before::Absent, after: After::Bool(false) });
        edits.push(Change { path: base("IsNegation"), before: Before::Absent, after: After::Bool(negation) });
    }
    Ok(edits)
}
pub fn zora_river_wall_edits(root: &Node) -> Result<Vec<Change>> { presence_edits(root, &ZORA_RIVER_WALLS, false) }
pub fn zora_river_child_wall_edits(root: &Node) -> Result<Vec<Change>> { presence_edits(root, &ZORA_RIVER_CHILD_WALLS, true) }
pub fn lake_tree_wall_edits(root: &Node) -> Result<Vec<Change>> {
    let found: Vec<usize> = actors(root).iter().enumerate().filter(|(_, a)| a.get("Hash").and_then(|h| h.as_u64()) == Some(LAKE_TREE_WALL_HASH)).map(|(i, _)| i).collect();
    if found.len() != 1 { bail!("Lake Hylia tree wall not found."); }
    let p = actors(root)[found[0]].get("Presence");
    if p.and_then(|p| p.get("FlagName")).and_then(|v| v.as_str()) != Some("WaterTemple_Room07_00") { bail!("Unexpected Lake Hylia tree wall."); }
    let base = |key: &str| vec![k("Actors"), ix(found[0]), k("Presence"), k(key)];
    Ok(vec![Change { path: base("FlagName"), before: Before::Str("WaterTemple_Room07_00".into()), after: After::Str(CHILDHOOD.into()) },
            Change { path: base("IsNegation"), before: Before::Bool(true), after: After::Bool(false) }])
}
pub const BOMBCHU_SHOP_ACTORS: [(&str, &[(u64, &str, bool)]); 2] = [
    ("Banc/Market/Market_Child_Dynamic.bcett.byml.zs", &[(7765672504758317189, "Land_HrlCity_ShopSign_A_01", true)]),
    ("Banc/Market/Market_Child_Static.bcett.byml.zs", &[(13279196239484838949, "Npc_Hylia_021_Shop_Child", false), (14705828610563193869, "BGM_Shop_Market_Bombchu", false)]),
];
const BOMBCHU_SHOP_QUEST: &str = "Get_StoneOfFire_IsCompleted_Exp";
pub fn bombchu_shop_actor_edits(root: &Node, list: &[(u64, &str, bool)]) -> Result<Vec<Change>> {
    let mut edits = Vec::new();
    for (ident, gyaml, _) in list {
        let found: Vec<usize> = actors(root).iter().enumerate().filter(|(_, a)| a.get("Hash").and_then(|h| h.as_u64()) == Some(*ident)).map(|(i, _)| i).collect();
        if found.len() != 1 { bail!("Bombchu Shop actor not found: {gyaml}"); }
        edits.push(Change::string(vec![k("Actors"), ix(found[0]), k("Presence"), k("FlagName")], Some(BOMBCHU_SHOP_QUEST), CHILDHOOD));
    }
    Ok(edits)
}

// --- Zelda's escape on the stones held
pub const ACTION_GUIDE_FLOW: &str = "Event/EventFlow/ActionGuide.bfevfl.zs";
const DOOR_FLOW: &str = "Event/EventFlow/DoorOfTime.bfevfl.zs";
const DOOR_STARTED: &str = "DoorOfTime_IsAfter_Step01_Exp";
const DOOR_BEFORE_ESCAPE: &str = "DoorOfTime_IsAfter_Step2_2_Exp";
pub const BRIDGE_CLOSED: &str = "IsHyruleFieldBridgeClose";
const FIRE_QUEST_STARTED: &str = "Get_StoneOfFire_IsAfter_Ready_Exp";

pub fn stone_set(requirement: &str) -> Result<Vec<&'static str>> {
    Ok(match requirement {
        "all" => vec!["Item_Stone_Forest", "Item_Stone_Fire", "Item_Stone_Water"],
        "vanilla" => vec!["Item_Stone_Fire", "Item_Stone_Water"],
        "song" => vec![],
        other => bail!("Unknown stone requirement: {other}"),
    })
}
fn step03_params() -> crate::evfl::Container {
    container(&[("IsIgnoreCompletedChallenge", b(false)), ("IsIgnoreChallengeProgressUI", b(false)), ("ChallengeName", s("DoorOfTime")),
        ("IsWaitEnd", b(true)), ("StepName", s("Step03"))])
}
fn stone_check(f: &mut Chart, prefix: &str, stones: &[&str], following: Option<usize>, done: Option<Option<usize>>) -> Result<usize> {
    let done = done.unwrap_or(following);
    let step = f.action(&format!("{prefix}Step03"), "ChallengeSystemActor", chart::STEP_ACTION, step03_params(), None)?;
    let bridge = f.set_bool(&format!("{prefix}Bridge"), BRIDGE_CLOSED, true, None)?;
    let count = f.action(&format!("{prefix}Count"), "GameDataActor", "EventTriggerSetGameDataInt",
        container(&[("GameDataName", s("DoorOfTime_GetStoneCount")), ("Value", i(0)), ("Index", i(-1))]), done)?;
    f.set_nxt(step, Some(bridge))?;
    f.set_nxt(bridge, Some(count))?;
    let mut check = step;
    for (index, stone) in stones.iter().enumerate().rev() {
        check = f.switch(&format!("{prefix}Stone{index}"), BOOL, gd(&format!("IsGet.{stone}")), Some(check), following)?;
    }
    let before = f.switch(&format!("{prefix}BeforeEscape"), BOOLX, gdx(DOOR_BEFORE_ESCAPE), following, Some(check))?;
    f.switch(&format!("{prefix}Started"), BOOLX, gdx(DOOR_STARTED), Some(before), following)
}
pub fn zelda_escape_on_item_get(raw: &[u8], stones: &[&str]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let entry = f.entry("ActionGuide").ok_or_else(|| anyhow!("Unexpected ActionGuide flow."))?;
    let first = f.main(entry).ok_or_else(|| anyhow!("Unexpected ActionGuide flow."))?;
    let start = stone_check(&mut f, "RandoDoorStones", stones, Some(first), None)?;
    f.set_main(entry, Some(start));
    f.write()
}
fn zelda_escape_door_flow(raw: &[u8], stones: &[&str]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let native = f.entry("DoorOfTime_CheckStoneNum").ok_or_else(|| anyhow!("Unexpected DoorOfTime stone check."))?;
    let main = f.main(native).filter(|e| f.name(*e) == "Event38").ok_or_else(|| anyhow!("Unexpected DoorOfTime stone check."))?;
    let dungeon_end = stone_check(&mut f, "RandoDungeonEndStones", stones, Some(main), Some(None))?;
    let guard = f.switch("RandoDoorCheckForward", BOOLX, gdx(DOOR_BEFORE_ESCAPE), None, Some(dungeon_end))?;
    f.set_main(native, Some(guard));
    let both = f.ev("Event39", "switch")?;
    let step03 = f.ev("Event37", "action")?;
    if f.case(both, 0) != Some(step03) { bail!("Unexpected native DoorOfTime Step03."); }
    f.del_case(both, 0)?;
    let (step02, fire) = (f.ev("Event7", "action")?, f.ev("Event62", "action")?);
    if f.nxt(step02) != Some(fire) || f.nxt(fire).is_some() { bail!("Unexpected Impa send-off end."); }
    let send_off = stone_check(&mut f, "RandoSendOffStones", stones, None, None)?;
    f.set_nxt(fire, Some(send_off))?;
    let started = f.switch("RandoFireQuestStarted", BOOLX, gdx(FIRE_QUEST_STARTED), Some(send_off), Some(fire))?;
    f.set_nxt(step02, Some(started))?;
    f.write()
}
fn zelda_escape_on_talk(raw: &[u8], stones: &[&str]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let entry = f.entry("Talk").ok_or_else(|| anyhow!("Unexpected Zelda talk flow."))?;
    let first = f.main(entry).filter(|e| f.name(*e) == "Event99").ok_or_else(|| anyhow!("Unexpected Zelda talk flow."))?;
    let start = stone_check(&mut f, "RandoTalkStones", stones, Some(first), None)?;
    f.set_main(entry, Some(start));
    f.write()
}
fn skip_stone_menu_presentation(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let (wait, menu) = (f.ev("Event56", "action")?, f.ev("Event52", "action")?);
    if f.nxt(wait) != Some(menu) || f.nxt(menu).is_some() { bail!("Unexpected Gohma stone scene end (already patched?)."); }
    f.set_nxt(wait, None)?;
    f.write()
}

// --- Master Sword pedestal, temple Sheik, Light Arrows, Prelude, Kakariko
pub const PEDESTAL_MODULE: &str = "Logic/Market_Adult_Prefab_89da.logic.module.ainb";
const PEDESTAL_BEFORE: &str = "SageOfForest_IsCompleted_Exp";
const PEDESTAL_GATE: &str = "AllSage_IsAfter_Ready_Exp";
pub const SHEIK_TEMPLE_MODULE: &str = "Logic/Market_Adult_Prefab_7f43.logic.module.ainb";
const SHEIK_TEMPLE_PRELUDE: &str = "Market_Adult_GetLightPrelude";
const SHEIK_TEMPLE_GONE: &str = "RandoSheikTemple_Gone";
pub const LIGHT_ARROWS_MODULE: &str = "Logic/Market_Adult_Prefab_c668.logic.module.ainb";
const LIGHT_ARROWS_MEDALS: [&str; 2] = ["IsGet.Item_Medal_Shadow", "IsGet.Item_Medal_Spirit"];
const LIGHT_ARROWS_PLAYED: &str = "HavePlayedEvent.Dm_TimeTemple_0135";
pub const PRELUDE_MODULE: &str = "Logic/Market_Adult_Prefab_edc2.logic.module.ainb";
const PRELUDE_MEDAL: &str = "IsGet.Item_Medal_Forest";

pub fn sheik_temple_expression(raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    if chart::all_hashes(&doc).contains(&m(SHEIK_TEMPLE_GONE)) { bail!("Temple Sheik condition already present."); }
    let program = vec![vec![0, m(SHEIK_TEMPLE_PRELUDE)], vec![10, m(PEDESTAL_GATE)], vec![0, m(PRELUDE_MEDAL)], vec![5], vec![3], vec![4]];
    chart::add_bool_exp(&mut doc, SHEIK_TEMPLE_GONE, &program)?;
    Ok(byml::dump(&doc))
}
pub fn sheik_leaves_the_pedestal(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        let names: Vec<&str> = nodes.iter().map(|n| n["Name"].as_str().unwrap_or("")).collect();
        if names != ["ActorLogicNpc", "HoldGameDataGetBoolSimple", "HoldGameDataGetBoolExpSimple"] { bail!("Unexpected temple Sheik logic module."); }
        bool_input(&mut nodes[0], "Logic_Delete")?["Node Index"] = json!(2);
        nodes[0]["Queries"] = json!([2]);
        nodes[0]["Plugs"] = json!({"Generic": [{"Node Index": 2, "Name": "Logic_Delete"}]});
        nodes[2]["Parameters"]["Inputs"]["String"][0]["Default Value"] = json!(SHEIK_TEMPLE_GONE);
        nodes[2]["Parameters"]["Outputs"]["Bool"][0]["Is Output"] = json!(true);
        nodes[1]["Parameters"]["Outputs"]["Bool"][0]["Is Output"] = json!(false);
        Ok(())
    })
}
fn prelude_keeps_later_sage_progress(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let teaching = f.ev("Event37", "action")?;
    let rollback = f.ev("Event34", "action")?;
    if f.nxt(teaching) != Some(rollback) || f.action_name(rollback).as_deref() != Some("EventExecuteRollbackChallengeStep") { bail!("Unexpected Prelude quest rollback (already patched?)."); }
    let gate = f.switch("RandoPreludeLaterSages", BOOLX, gdx("AllSage_IsAfter_Step01_01_Exp"), None, Some(rollback))?;
    f.set_nxt(teaching, Some(gate))?;
    f.write()
}
pub fn prelude_on_forest_medallion(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        if nodes.len() != 5 || nodes[3]["Name"] != "HoldGameDataGetBoolExpSimple" { bail!("Unexpected Prelude trigger module (already patched?)."); }
        let node = &mut nodes[3];
        if node["Parameters"]["Inputs"]["String"][0]["Default Value"] != PEDESTAL_BEFORE { bail!("Unexpected Prelude story gate."); }
        node["Name"] = json!("HoldGameDataGetBoolSimple");
        node["Parameters"]["Inputs"]["String"][0]["Name"] = json!("GameDataNameBool");
        node["Parameters"]["Inputs"]["String"][0]["Default Value"] = json!(PRELUDE_MEDAL);
        node["Parameters"]["Inputs"]["Int"] = json!([{"Name": "GameDataArrayIndex", "Default Value": -1, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default", "Is Output"]}]);
        Ok(())
    })
}
const KAKARIKO_SAGES: u64 = 1813060025;
pub fn kakariko_burning_on_medallions(raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    let medals = ["IsGet.Item_Medal_Forest", "IsGet.Item_Medal_Fire", "IsGet.Item_Medal_Water"];
    let bools = chart::hashes(&doc, "Bool");
    if medals.iter().any(|n| !bools.contains(&m(n))) { bail!("Medallion flag missing from the game data."); }
    let adult = vec![vec![0, m(CHILDHOOD)], vec![5]];
    let sages = vec![vec![10, KAKARIKO_SAGES]];
    let mut med: Vec<Vec<u64>> = medals.iter().map(|n| vec![0, m(n)]).collect();
    med.extend([vec![3], vec![3]]);
    let not_played = vec![vec![0, m("HavePlayedEvent.Dm_Kakariko_0030")], vec![5], vec![3]];
    let cat = |parts: &[&Vec<Vec<u64>>], tail: bool| -> Vec<Vec<u64>> { let mut v: Vec<Vec<u64>> = parts.iter().flat_map(|p| p.iter().cloned()).collect(); if tail { v.push(vec![3]); } v };
    chart::set_program(&mut doc, "SageOfShadow_BurningEventShouldPlayed", Some(&cat(&[&adult, &sages, &not_played], true)), &cat(&[&adult, &med, &not_played], true))?;
    chart::set_program(&mut doc, "Sequence_IsAlternative_KakarikoAdult", Some(&cat(&[&adult, &sages], true)), &cat(&[&adult, &med], true))?;
    Ok(byml::dump(&doc))
}
pub fn light_arrows_on_medallions(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb_doc(raw, |doc| {
        let nodes = doc["Nodes"].as_array_mut().unwrap();
        let names: Vec<&str> = nodes.iter().map(|n| n["Name"].as_str().unwrap_or("")).collect();
        if names != ["ActorLogicEventRequestActor", "ActorLogicAreaActor", "HoldChallengeCurrentStepCheckOrder", "HoldActorObserverBySensorHitInfo", "OperateAND"] {
            bail!("Unexpected Light Arrows trigger module (already patched?).");
        }
        let url = uuid::Uuid::NAMESPACE_URL;
        let query = |index: i64, name: &str, inputs: Value, outputs: Value, queries: Value| json!({"Node Type": "UserDefined", "Node Index": index, "Name": name,
            "GUID": crate::patching::item_build::uuid5(&url, &format!("oot-rando/light-arrows/{index}")),
            "Flags": ["Is Query"], "Queries": queries, "Attachments": [], "Properties": {},
            "Parameters": {"Inputs": inputs, "Outputs": outputs}, "XLink Actions": [], "Plugs": {}});
        let flag = |index: i64, name: &str| { let p = ainb_flag(name); query(index, "HoldGameDataGetBoolSimple", p["Inputs"].clone(), p["Outputs"].clone(), json!([])) };
        nodes[2] = flag(2, LIGHT_ARROWS_PLAYED);
        nodes.push(flag(5, LIGHT_ARROWS_MEDALS[0]));
        nodes.push(flag(6, LIGHT_ARROWS_MEDALS[1]));
        let mut inverse = query(7, "InvBool.module", json!({"Bool": [
            {"Name": "BoolMulti", "Default Value": false, "Node Index": 2, "Output Index": 0, "Flags": []},
            {"Name": "UpdateOnce", "Default Value": false, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default", "Is Output"]}]}),
            json!({"Bool": [{"Name": "InvBool", "Is Output": true}]}), json!([2]));
        inverse["Flags"].as_array_mut().unwrap().push(json!("Is Module"));
        inverse["Plugs"] = json!({"Generic": [{"Node Index": 2, "Name": "BoolMulti"}]});
        nodes.push(inverse);
        let mut ready = nodes[4].clone();
        ready["Node Index"] = json!(8);
        ready["GUID"] = json!(crate::patching::item_build::uuid5(&url, "oot-rando/light-arrows/8"));
        ready["Queries"] = json!([5, 6, 7]);
        ready["Plugs"] = json!({"Generic": [{"Node Index": 5, "Name": "BoolMulti"}]});
        ready["Parameters"]["Inputs"]["Bool"][0]["Sources"] = json!([{"Node Index": 5, "Output Index": 0, "Flags": []}, {"Node Index": 6, "Output Index": 0, "Flags": []}, {"Node Index": 7, "Output Index": 0, "Flags": []}]);
        nodes.push(ready);
        let area = bool_input(&mut nodes[1], "Logic_Create")?;
        area["Node Index"] = json!(8);
        area["Output Index"] = json!(1);
        nodes[1]["Queries"] = json!([8]);
        nodes[1]["Plugs"]["Generic"][1]["Node Index"] = json!(8);
        nodes[4]["Queries"] = json!([3, 8]);
        let src = &mut nodes[4]["Parameters"]["Inputs"]["Bool"][0]["Sources"][1];
        src["Node Index"] = json!(8);
        src["Output Index"] = json!(1);
        doc["Modules"].as_array_mut().ok_or_else(|| anyhow!("Modules"))?.push(json!({"Path": "InvBool.module.ainb", "Category": "Logic", "Instance Count": 1}));
        Ok(())
    })
}
pub fn pedestal_after_first_adult_arrival(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        if nodes.len() != 4 || nodes[0]["Parameters"]["Inputs"]["String"][0]["Default Value"] != PEDESTAL_BEFORE { bail!("Unexpected Master Sword pedestal gate (already patched?)."); }
        nodes[0]["Parameters"]["Inputs"]["String"][0]["Default Value"] = json!(PEDESTAL_GATE);
        Ok(())
    })
}

// --- Dampé's race
const DAMPE_FLOW: &str = "Event/EventFlow/MiniGame_DampeRace.bfevfl.zs";
const DAMPE_FIRST_PRIZE: &str = "RandoDampeFirstPrize";
const DAMPE_CHECKS: [&str; 11] = ["Event129", "Event18", "Event0", "Event61", "Event98", "Event157", "Event443", "Event442", "Event444", "Event262", "Event260"];
fn dampe_first_race_until_prize(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let opened = f.ev("Event201", "action")?;
    if f.nxt(opened).is_none() { bail!("Unexpected Dampé race prize step."); }
    for name in DAMPE_CHECKS {
        let check = f.ev(name, "switch")?;
        let (c0, c1) = (f.case(check, 0), f.case(check, 1));
        let new = f.switch(&format!("RandoDampe{name}"), BOOL, gd(DAMPE_FIRST_PRIZE), c0, c1)?;
        let links = f.links_to(check);
        if links.is_empty() { bail!("Dampé race check {name} unreached."); }
        if links.iter().any(|l| l.1 == "fork") { bail!("Unexpected link to Dampé race check {name}."); }
        f.redirect(&links, new)?;
    }
    let result_switch = f.ev("Event275", "switch")?;
    let first = f.case(result_switch, 0).filter(|e| f.name(*e) == "Event277").ok_or_else(|| anyhow!("Unexpected Dampé race result step."))?;
    let gate = f.switch("RandoDampeResult", BOOL, gd(DAMPE_FIRST_PRIZE), Some(result_switch), Some(first))?;
    let links: Vec<_> = f.links_to(result_switch).into_iter().filter(|l| !(l.1 != "entry" && l.0 == gate)).collect();
    f.redirect(&links, gate)?;
    let nxt = f.nxt(opened);
    let mark = f.set_bool("RandoDampeFirstPrizeOpened", DAMPE_FIRST_PRIZE, true, nxt)?;
    f.set_nxt(opened, Some(mark))?;
    f.write()
}

// --- Kokiri exit guard
fn kokiri_exit_guard_steps_aside(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let end = f.entry("KokiriForest_Npc_Kokiri_007_Child_BlockEnd_Talk").ok_or_else(|| anyhow!("Unexpected Kokiri exit guard flow."))?;
    let lower = f.entry("Get_StoneOfForest_IsCompleted_Exp_Talk").ok_or_else(|| anyhow!("Unexpected Kokiri exit guard flow."))?;
    let usual = f.main(end).filter(|e| f.name(*e) == "Event60").ok_or_else(|| anyhow!("Unexpected Kokiri exit guard flow."))?;
    let talk = f.main(lower).filter(|e| f.name(*e) == "Event10").ok_or_else(|| anyhow!("Unexpected Kokiri exit guard flow."))?;
    let done = f.switch("RandoExitDekuTreeDone", BOOLX, gdx("Get_StoneOfForest_IsCompleted_Exp"), Some(talk), Some(usual))?;
    let wall = f.switch("RandoExitWallUp", BOOL, gd("KokiriForest_Npc_Kokiri_007_Child_Blocker_00"), Some(done), Some(usual))?;
    f.set_main(end, Some(wall));
    f.write()
}

const DOOR_STEPS: [&str; 10] = ["Ready", "Step01", "Step02", "Step2_1", "Srep2_1_1", "Step2_2", "Step03", "Step04", "Step05", "Step06"];
const ZELDA_FLOW: &str = "Event/EventFlow/Npc_Hylia_Zelda_Child.bfevfl.zs";
const SARIA_SONG_FLOW: &str = "Event/EventFlow/Dm_SY_Ocarina_SariaSong.bfevfl.zs";
fn steps_of(challenge: &str, order: &[&str]) -> Steps { let mut st = Steps::new(); st.insert(challenge.into(), order.iter().map(|x| x.to_string()).collect()); st }
fn door_of_time_forward(raw: &[u8]) -> Result<Vec<u8>> {
    let (r, g) = guard_requests(raw, "DoorOfTime", &steps_of("DoorOfTime", &DOOR_STEPS), &["Srep2_1_1"], "DoorOfTime_IsAfter_Step2_1_Exp", true, "RandoDoorForward_")?;
    if g.is_empty() { bail!("No Srep2_1_1 request to guard."); }
    Ok(r)
}

/// story_fixes.story_start_values.
pub const CLOCK_FLAG: &str = "HavePlayedEvent.Dm_HrlField_0020";
pub fn story_start_values() -> Vec<(String, bool)> {
    let mut v = vec![(CLOCK_FLAG.to_string(), true)];
    v.extend(extra::owl_start_values());
    v
}

// --- First arrivals never move a quest back
const ARRIVE_FLOW: &str = "Event/EventFlow/Dm_SY_BancChangeArrive.bfevfl.zs";
const CASTLE_FLOW: &str = "Event/EventFlow/Goto_HyruleCastle.bfevfl.zs";
const TALON_FLOWS: [&str; 2] = ["Event/EventFlow/Dm_HrlCastle_0020.bfevfl.zs", "Event/EventFlow/Dm_HrlCastle_0020.110.bfevfl.zs"];
const WATER_FLOW: &str = "Event/EventFlow/Get_StoneOfWater.bfevfl.zs";
fn first_arrival_requests() -> Vec<(&'static str, Vec<(&'static str, Vec<&'static str>)>)> {
    vec![(ARRIVE_FLOW, vec![("Get_StoneOfWater", vec!["Step03", "Step03_Impa"]), ("SageOfSpirit", vec!["Step04"])]),
         (WATER_FLOW, vec![("Get_StoneOfWater", vec!["Step01", "Step02", "Step04", "Step05", "Step05_01", "Step06"])]),
         (FIRE_STONE_FLOW, vec![("Get_StoneOfFire", vec!["DeathMtTrailNpc"])]),
         // A shuffled egg may hatch, and move the castle quest on, before any of these scenes.
         (extra::ESCAPE_FLOW, vec![("Goto_HyruleCastle", vec!["Step01"])]),
         (CASTLE_FLOW, vec![("Goto_HyruleCastle", vec!["Step02", "Step02_01", "Step03", "Step03_02"])]),
         (TALON_FLOWS[0], vec![("Goto_HyruleCastle", vec!["Step04"])]), (TALON_FLOWS[1], vec![("Goto_HyruleCastle", vec!["Step04"])])]
}
pub fn keep_first_arrivals_forward(read_flow: &dyn Fn(&str) -> Result<Vec<u8>>, challenges_raw: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let steps = chart::challenge_steps(challenges_raw)?;
    if steps.get("DoorOfTime").map(|v| v.iter().map(|s| s.as_str()).collect::<Vec<_>>()) != Some(DOOR_STEPS.to_vec()) { bail!("Unexpected DoorOfTime steps in the challenge table."); }
    let mut files = Vec::new();
    for (path, requests) in first_arrival_requests() {
        let mut raw = read_flow(path)?;
        let mut index = 0;
        for (challenge, wanted) in requests {
            let mut guards: Vec<(Option<&str>, String)> = wanted.iter().map(|st| (Some(*st), chart::after_expression(challenge, st))).collect();
            guards.push((None, format!("{challenge}_IsCompleted_Exp")));
            for (step, expression) in guards {
                let w: Vec<&str> = match step { Some(st) => vec![st], None => wanted.clone() };
                let (r, g) = guard_requests(&raw, challenge, &steps, &w, &expression, true, &format!("RandoArrivalForward{index}_"))?;
                index += 1;
                if g.is_empty() { bail!("First arrival guard: no {challenge} request to guard in {path}"); }
                raw = r;
            }
        }
        files.push((path.to_string(), raw));
    }
    Ok(files)
}

// --- Link the Goron's tunic
const LINK_GORON_FLOW: &str = "Event/EventFlow/Npc_Goron_DaruniaJr_Adult.bfevfl.zs";
#[derive(Clone)]
pub struct Gift { pub actor: String, pub flag: String }
fn link_goron_gives_tunic(raw: &[u8], reward: Option<&Gift>) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let entry = f.fc().entry_points.iter().position(|e| e.name == "Talk").ok_or_else(|| anyhow!("Unexpected Link the Goron's talk flow."))?;
    let usual = f.main(entry).filter(|e| f.name(*e) == "Event99").ok_or_else(|| anyhow!("Unexpected Link the Goron's talk flow."))?;
    if f.fc().events.iter().any(|e| e.name.starts_with("RandoGoronTunic")) { bail!("Story fix already applied: RandoGoronTunic"); }
    let actor = reward.map(|r| r.actor.clone()).unwrap_or_else(|| "Obj_Armor_Goron".into());
    let give = f.subflow("RandoGoronTunicGive", "Dm_SY_GetInEvent", "GetInEvent_NotTurn_NotNpc",
        Some(container(&[("ActorName", s(&actor)), ("IsNpcEventStarter", b(false))])), None);
    let mut following = usual;
    if let Some(r) = reward {
        following = f.action_raw("RandoGoronTunicCollected", "GameDataActor", "EventTriggerSetGameDataBool",
            Some(container(&[("GameDataName", s(&r.flag)), ("Index", i(-1)), ("Value", b(true))])), Some(usual))?;
    }
    f.set_nxt(give, Some(following))?;
    let has = match reward {
        Some(r) => f.switch_raw("RandoGoronTunicHas", "GameDataActor", BOOL, Some(gd(&r.flag)), Some(usual), Some(give))?,
        None => f.switch_raw("RandoGoronTunicHas", "PouchSystemActor", "EventQueryIsExistInPouch",
            Some(container(&[("Actor", s("Armor_Adult_Goron")), ("Num", i(1))])), Some(usual), Some(give))?,
    };
    f.set_main(entry, Some(has));
    let mut result = f.write()?;
    if let Some(r) = reward {
        if crate::catalog::tokens::is_token(&r.actor) {
            result = crate::patching::progressive::add_converter_calls(&result, &["RandoGoronTunicGive".to_string()], "Npc_Goron_DaruniaJr_Adult")?;
        }
    }
    Ok(result)
}
fn link_goron_shuffled_gift(raw: &[u8], flag: &str) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let give = f.ev("Event18", "subflow")?;
    let join = f.ev("Event36", "join")?;
    if f.nxt(join) != Some(give) { bail!("Unexpected Darunia Jr. gift entrance."); }
    let nxt = f.nxt(give);
    let guard = f.switch("RandoGoronGiftCollected", BOOL, gd(flag), nxt, Some(give))?;
    f.set_nxt(join, Some(guard))?;
    f.write()
}

// --- Three scenes no longer required
pub const WATER_GATE_MODULE: &str = "Logic/HyruleField_LakeHylia_Common_Prefab_6a9d.logic.module.ainb";
const WATER_GATE_OPEN: &str = "RandoWaterTempleGate_Open";
const WATER_GATE_STEP: &str = "SageOfWater_IsAfter_Step05_Exp";
const SAGE_OF_WATER_FLOW: &str = "Event/EventFlow/SageOfWater.bfevfl.zs";
const SAGE_OF_WATER_STEPS: [&str; 13] = ["Ready", "Step00", "Step01", "Step03", "Step04", "Step05", "Step06", "Step07", "Step07_00", "Step07_1", "Step07_1_Safety", "Step07_2", "Step08"];
pub const BOMBCHU_SHOP_MODULE: &str = "Logic/Market_Child_Prefab_0c76.logic.module.ainb";
pub const DOOR_MODULE: &str = "Logic/Market_Common_f252.logic.module.ainb";
pub const DOOR_OPENED: &str = "Market_Child_TimeTempleDoor_Opened";
const DOOR_SONG_INVALID: &str = "Market_Child_TimeTempleDoor_OcarinaReacts";
const DOOR_SONG_STEP: &str = "DoorOfTime_IsAfter_Step04_Exp";
pub const BRIDGE_MODULE: &str = "Logic/GanonCastle_Level_Field_00_Prefab_14ba.logic.module.ainb";
const BRIDGE_READY: &str = "RandoGanonBridge_Ready";
const BRIDGE_VANILLA: &str = "Defeat_Ganon_IsAfter_Ready_Exp";
const BRIDGE_PLAYED: &str = "HavePlayedEvent.GanonCastle_Adult_Field_Rainbow";
const ALL_SAGE_FLOW: &str = "Event/EventFlow/AllSage.bfevfl.zs";
const DEFEAT_GANON_STEPS: [&str; 10] = ["Ready", "Step01", "Step02", "Step03", "Step04", "Step05", "Step06", "Step07", "Step08", "Step09"];

pub fn door_song_condition(raw: &[u8], requirement: &str) -> Result<Vec<u8>> {
    let mut program = vec![vec![0, m(DOOR_OPENED)]];
    if requirement != "song" {
        let stones = stone_set(requirement)?;
        program.push(vec![0, m(&format!("IsGet.{}", stones[0]))]);
        for st in &stones[1..] { program.push(vec![0, m(&format!("IsGet.{st}"))]); program.push(vec![3]); }
        program.push(vec![5]);
        program.push(vec![4]);
    } else if !["song"].contains(&requirement) { bail!("Unknown Door of Time requirement"); }
    let mut doc = byml::load(raw)?;
    let native = vec![vec![1, 931730378], vec![2, 1558058783], vec![5], vec![0, 1920740541], vec![4]];
    chart::set_program(&mut doc, DOOR_SONG_INVALID, Some(&native), &program)?;
    Ok(byml::dump(&doc))
}
pub fn scene_expressions(raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    let medals = vec![vec![0, m("IsGet.Item_Medal_Shadow")], vec![0, m("IsGet.Item_Medal_Spirit")], vec![3]];
    let water = vec![vec![10, m(WATER_GATE_STEP)], vec![0, m(CHILDHOOD)], vec![5], vec![4]];
    let mut bridge = vec![vec![10, m(BRIDGE_VANILLA)]];
    bridge.extend(medals);
    bridge.extend([vec![0, m(BRIDGE_PLAYED)], vec![5], vec![3], vec![4]]);
    let known = chart::all_hashes(&doc);
    if known.contains(&m(WATER_GATE_OPEN)) || known.contains(&m(BRIDGE_READY)) { bail!("Scene conditions already present."); }
    chart::add_bool_exp(&mut doc, WATER_GATE_OPEN, &water)?;
    chart::add_bool_exp(&mut doc, BRIDGE_READY, &bridge)?;
    Ok(byml::dump(&doc))
}
fn water_gate_for_adult(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        if nodes.len() <= 7 || nodes[3]["Name"] != "HoldChallengeCurrentStepCheckOrder" || nodes[7]["Name"] != "ActorLogicGateDoor" { bail!("Unexpected Water Temple gate module (already patched?)."); }
        nodes[3]["Name"] = json!("HoldGameDataGetBoolExpSimple");
        nodes[3]["Parameters"] = json!({"Inputs": {"String": [{"Name": "GameDataNameBoolExp", "Default Value": WATER_GATE_OPEN, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default"]}]},
            "Outputs": {"Bool": [{"Name": "Bool", "Is Output": true}]}});
        Ok(())
    })
}
fn serenade_keeps_water_temple(raw: &[u8]) -> Result<Vec<u8>> {
    let (r, g) = guard_requests(raw, "SageOfWater", &steps_of("SageOfWater", &SAGE_OF_WATER_STEPS), &["Step04", "Step05"], WATER_GATE_STEP, true, "RandoWaterForward_")?;
    if g.len() < 2 { bail!("Serenade requests not found."); }
    Ok(r)
}
fn door_opens_on_saved_flag(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        if nodes.len() < 9 || nodes[5]["Name"] != "OperateORFixInputTrue" || nodes[5]["Queries"] != json!([4, 8, 8]) { bail!("Unexpected Door of Time module (already patched?)."); }
        nodes[5]["Parameters"]["Inputs"]["Bool"][0]["Sources"].as_array_mut().unwrap().push(json!({"Node Index": 6, "Output Index": 0, "Flags": []}));
        nodes[5]["Queries"] = json!([4, 8, 8, 6]);
        nodes[6]["Parameters"]["Outputs"]["Bool"][0]["Is Output"] = json!(true);
        Ok(())
    })
}
pub fn bombchu_shop_open_from_start(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        if nodes.len() < 6 || nodes[1]["Parameters"]["Inputs"]["String"][0]["Default Value"] != BOMBCHU_SHOP_QUEST { bail!("Unexpected Bombchu Shop door module (already patched?)."); }
        for (node, queries) in [(0usize, json!([2, 2])), (4, json!([5, 5]))] {
            let gate = &mut nodes[node];
            let time = gate["Parameters"]["Inputs"]["Bool"][0]["Sources"][1].clone();
            gate["Parameters"]["Inputs"]["Bool"][0]["Sources"] = json!([time.clone(), time]);
            gate["Queries"] = queries;
        }
        Ok(())
    })
}
fn door_song_before_escape(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let (gate, opened) = (f.ev("Event60", "switch")?, f.ev("Event69", "switch")?);
    let (step06, step05) = (f.ev("Event57", "action")?, f.ev("Event14", "action")?);
    if f.case(gate, 0) != Some(opened) || f.case(gate, 1).is_some() || f.nxt(step05).is_none() { bail!("Unexpected Door of Time song flow (already patched?)."); }
    f.set_case(gate, 1, opened)?;
    let after = f.nxt(step05);
    let p = f.params(step06);
    let follow = f.action("RandoDoorOpenedStep06", "ChallengeSystemActor", chart::STEP_ACTION, p, after)?;
    let check = f.switch("RandoDoorOpenedBefore", BOOL, gd(DOOR_OPENED), Some(follow), after)?;
    f.set_nxt(step05, Some(check))?;
    let result = f.write()?;
    let steps = steps_of("DoorOfTime", &DOOR_STEPS);
    let (result, song) = guard_requests(&result, "DoorOfTime", &steps, &["Step06"], DOOR_SONG_STEP, false, "RandoDoorSongStep06_")?;
    let (result, complete) = guard_requests(&result, "DoorOfTime", &steps, &["Complete"], "DoorOfTime_IsAfter_Step05_Exp", false, "RandoDoorComplete_")?;
    if song.len() != 2 || complete.len() != 1 { bail!("Door of Time song: unexpected step requests."); }
    Ok(result)
}
fn bridge_on_medallions(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        if nodes.len() <= 5 || nodes[4]["Parameters"]["Inputs"]["String"][0]["Default Value"] != BRIDGE_VANILLA { bail!("Unexpected rainbow bridge module (already patched?)."); }
        nodes[4]["Parameters"]["Inputs"]["String"][0]["Default Value"] = json!(BRIDGE_READY);
        Ok(())
    })
}
fn revelation_keeps_ganon_quest(raw: &[u8]) -> Result<Vec<u8>> {
    let (r, g) = guard_requests(raw, "Defeat_Ganon", &steps_of("Defeat_Ganon", &DEFEAT_GANON_STEPS), &["Step01"], "Defeat_Ganon_IsAfter_Step01_Exp", true, "RandoGanonForward_")?;
    if g.len() != 1 { bail!("Zelda revelation: expected one Defeat_Ganon request."); }
    Ok(r)
}

// --- world_openings modules used by every seed
pub const KAKARIKO_CLOSED_MODULE: &str = "Logic/KakarikoVillage_Child_OpenGate_Prefab_1fcc.logic.module.ainb";
pub const KAKARIKO_OPEN_MODULE: &str = "Logic/KakarikoVillage_Child_GateClose_Prefab_6b8b.logic.module.ainb";
pub const CHILD_PEDESTAL: &str = "Logic/Market_Child_Prefab_e700.logic.module.ainb";
fn kakariko_gate_on_letter(raw: &[u8], opened: bool) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        if nodes.len() != 3 || nodes[2]["Name"] != "HoldChallengeCurrentStepCheckOrder" { bail!("Unexpected Kakariko gate node count"); }
        let step = if opened { "KakarikoVillageLetter" } else { "DeathMtTrailIn" };
        let mut flag = nodes[2].clone();
        flag["Node Index"] = json!(3);
        flag["Name"] = json!("HoldGameDataGetBoolSimple");
        flag["GUID"] = json!(crate::patching::item_build::uuid5(&uuid::Uuid::NAMESPACE_URL, &format!("oot-rando/kakariko-gate/{step}")));
        flag["Queries"] = json!([]);
        flag["Plugs"] = json!({});
        flag["Parameters"] = ainb_flag("Npc_Hylia_Soldier_003_GateOpen");
        nodes.push(flag);
        let check = &mut nodes[2];
        check["Name"] = json!("OperateAND");
        check["Queries"] = json!([3]);
        check["Plugs"] = json!({"Generic": [{"Node Index": 3, "Name": "BoolMulti"}]});
        check["Parameters"] = json!({"Inputs": {"Bool": [
            {"Name": "BoolMulti", "Default Value": false, "Node Index": 3, "Output Index": 0, "Flags": []},
            {"Name": "UpdateOnce", "Default Value": false, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default", "Is Output"]}]},
            "Outputs": {"Bool": [{"Name": "False", "Is Output": !opened}, {"Name": "True", "Is Output": opened}]}});
        let entry = bool_input(&mut nodes[1], "Logic_Create")?;
        if entry["Node Index"] != 2 { bail!("Unexpected Kakariko gate wiring"); }
        entry["Output Index"] = json!(if opened { 1 } else { 0 });
        Ok(())
    })
}
pub fn pedestal_before_sages(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb_doc(raw, |doc| {
        let nodes = doc["Nodes"].as_array_mut().unwrap();
        if nodes[1]["Name"] != "OperateAND" || nodes[2]["Name"] != "HoldChallengeCurrentStepCheckOrder" { bail!("Unexpected pedestal module"); }
        let inverse = &mut nodes[2];
        inverse["Name"] = json!("InvBool.module");
        inverse["Flags"] = json!(["Is Query", "Is Module"]);
        inverse["Queries"] = json!([5]);
        inverse["Parameters"] = json!({"Inputs": {"Bool": [
            {"Name": "BoolMulti", "Default Value": false, "Node Index": 5, "Output Index": 0, "Flags": []},
            {"Name": "UpdateOnce", "Default Value": false, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default", "Is Output"]}]},
            "Outputs": {"Bool": [{"Name": "InvBool", "Is Output": true}]}});
        inverse["Plugs"] = json!({"Generic": [{"Node Index": 5, "Name": "BoolMulti"}]});
        bool_input(&mut nodes[1], "BoolMulti")?["Sources"][0]["Output Index"] = json!(0);
        doc["Modules"].as_array_mut().ok_or_else(|| anyhow!("Modules"))?.push(json!({"Path": "InvBool.module.ainb", "Category": "Logic", "Instance Count": 1}));
        Ok(())
    })
}

/// story_fixes.scene_module_fixes (path, fix), in order.
pub fn scene_module_fixes() -> Vec<(String, Fix)> {
    let mut v = extra::shop_module_fixes();
    v.push((extra::LOST_DOG_MODULE.into(), Box::new(extra::lost_dog_map_from_start)));
    v.push((extra::LOST_DOG_POOL_MODULE.into(), Box::new(extra::lost_dog_pool_from_start)));
    v.push((extra::LINK_GORON_MODULE.into(), Box::new(extra::spawn_from_first_entry)));
    v.push((WATER_GATE_MODULE.into(), Box::new(water_gate_for_adult)));
    v.push((KAKARIKO_CLOSED_MODULE.into(), Box::new(|r: &[u8]| kakariko_gate_on_letter(r, false))));
    v.push((KAKARIKO_OPEN_MODULE.into(), Box::new(|r: &[u8]| kakariko_gate_on_letter(r, true))));
    v.push((BOMBCHU_SHOP_MODULE.into(), Box::new(extra::bombchu_from_start)));
    v.push((DOOR_MODULE.into(), Box::new(door_opens_on_saved_flag)));
    v.push((CHILD_PEDESTAL.into(), Box::new(pedestal_before_sages)));
    v.push((BRIDGE_MODULE.into(), Box::new(bridge_on_medallions)));
    v
}

// --- King Zora
const KING_ZORA_FLOW: &str = "Event/EventFlow/Npc_Zora_KingZora_adult.bfevfl.zs";
const KING_ZORA_GIFT_FLAG: &str = "SageOfWater_KingZora_adult_Talk_Event198";
const KING_ZORA_GIFT_ENTRY: &str = "RandoKingZoraGift";
fn king_zora_gift_entry(raw: &[u8], shuffled: bool) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let gift = f.ev("Event242", "subflow")?;
    let e69 = f.find("Event69").ok_or_else(|| anyhow!("Event69"))?;
    if f.param_str(e69, "GameDataName").as_deref() != Some(KING_ZORA_GIFT_FLAG) || f.entry(KING_ZORA_GIFT_ENTRY).is_some() {
        bail!("Unexpected King Zora gift sequence or fix already applied.");
    }
    if shuffled {
        for (name, parent) in [("Event136", "Event137"), ("Event243", "Event127")] {
            let node = f.find(name).ok_or_else(|| anyhow!("{name}"))?;
            let p = f.find(parent).ok_or_else(|| anyhow!("{parent}"))?;
            let c1 = f.case(node, 1).ok_or_else(|| anyhow!("Unexpected King Zora ownership gate."))?;
            f.set_case(p, 1, c1)?;
        }
    }
    let init = f.subflow("RandoKingZoraGiftInit", "Get_StoneOfWater", "Test_InitTalk_KingZora", Some(container(&[("Arg_Turn", i(4)), ("Arg_Greeting", i(4))])), Some(gift));
    f.fc_mut().entry_points.push(EntryPoint { name: KING_ZORA_GIFT_ENTRY.into(), main_event: Some(init), variable_defs: vec![], sub_flow_event_indices: vec![] });
    f.write()
}
fn king_zora_gift_after_morpha(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    for (name, root) in [("Talk", "Event38"), ("IrregularTalk", "Event113")] {
        let entry = f.entry(name).ok_or_else(|| anyhow!("entry {name}"))?;
        let usual = f.main(entry).filter(|e| f.name(*e) == root).ok_or_else(|| anyhow!("Unexpected King Zora talk entry: {name}"))?;
        let give = f.subflow(&format!("RandoKingZoraGift{name}"), "SageOfWater", KING_ZORA_GIFT_ENTRY, None, None);
        let received = f.switch_raw(&format!("RandoKingZoraGiftReceived{name}"), "GameDataActor", BOOL, Some(gd(KING_ZORA_GIFT_FLAG)), Some(usual), Some(give))?;
        let completed = f.switch_raw(&format!("RandoKingZoraGiftCompleted{name}"), "GameDataActor", BOOLX, Some(gdx("SageOfWater_IsCompleted_Exp")), Some(received), Some(usual))?;
        f.set_main(entry, Some(completed));
    }
    f.write()
}

/// story_fixes.flow_fixes(stones, npc_gifts): (flow, fix), in order.
pub fn flow_fixes(stones: Vec<&'static str>, goron: Option<Gift>, zora: bool) -> Vec<(String, Fix)> {
    let mut v = extra::shop_flow_fixes();
    v.push((extra::LOST_DOG_FLOW.into(), Box::new(extra::lost_dog_reward_until_received)));
    v.push((extra::SAGE_OF_FIRE_FLOW.into(), Box::new(extra::link_goron_keep_quest_forward)));
    v.push((extra::SPIRIT_FLOW.into(), Box::new(|r: &[u8]| extra::membership_flow(r, &["Event123", "Event99", "Event389"]))));
    v.push((extra::GUARD_FLOW.into(), Box::new(|r: &[u8]| extra::membership_flow(r, &["Event20"]))));
    v.extend(extra::owl_flow_fixes());
    v.extend(extra::minigame_fixes());
    v.push((ALL_SAGE_FLOW.into(), Box::new(prelude_keeps_later_sage_progress)));
    v.push((FIRE_STONE_FLOW.into(), Box::new(darunia_gift_after_dungeon)));
    v.push((DARUNIA_GIFT_FLOW.into(), Box::new(keep_fire_quest_forward)));
    v.push((EPONA_FLOW.into(), Box::new(second_malon_after_talon)));
    v.push((CASTLE_FLOW.into(), Box::new(malon_castle_egg_once)));
    v.push((extra::BOWLING_FLOW.into(), Box::new(open_bombchu_bowling)));
    v.push((FAIRY_CALL_FLOW.into(), Box::new(open_and_count_great_fairies)));
    for (name, reward, _) in GREAT_FAIRIES {
        v.push((fairy_flow(name), Box::new(move |r: &[u8]| fairy_reward_flag(r, name, reward))));
    }
    let st = stones.clone();
    v.push((DOOR_FLOW.into(), Box::new(move |r: &[u8]| zelda_escape_door_flow(r, &st))));
    v.push((ZELDA_FLOW.into(), Box::new(door_of_time_forward)));
    let st = stones.clone();
    v.push((ZELDA_FLOW.into(), Box::new(move |r: &[u8]| zelda_escape_on_talk(r, &st))));
    v.push(("Event/EventFlow/Dm_Kokiri_0130.bfevfl.zs".into(), Box::new(skip_stone_menu_presentation)));
    v.push(("Event/EventFlow/Npc_Kokiri_007_Child.bfevfl.zs".into(), Box::new(kokiri_exit_guard_steps_aside)));
    v.push((DAMPE_FLOW.into(), Box::new(dampe_first_race_until_prize)));
    v.push((SARIA_SONG_FLOW.into(), Box::new(door_of_time_forward)));
    let g = goron.clone();
    v.push((LINK_GORON_FLOW.into(), Box::new(move |r: &[u8]| link_goron_gives_tunic(r, g.as_ref()))));
    if let Some(g) = goron {
        v.push((extra::SAGE_OF_FIRE_FLOW.into(), Box::new(move |r: &[u8]| link_goron_shuffled_gift(r, &g.flag))));
    }
    v.push((SAGE_OF_WATER_FLOW.into(), Box::new(serenade_keeps_water_temple)));
    v.push((SAGE_OF_WATER_FLOW.into(), Box::new(move |r: &[u8]| king_zora_gift_entry(r, zora))));
    v.push((KING_ZORA_FLOW.into(), Box::new(king_zora_gift_after_morpha)));
    v.push((DOOR_FLOW.into(), Box::new(door_song_before_escape)));
    v.push((ALL_SAGE_FLOW.into(), Box::new(revelation_keeps_ganon_quest)));
    v
}

#[allow(dead_code)]
fn _unused(_: CValue) { let _ = params_eq; }
