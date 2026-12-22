//! Comfort of the ocarina: Pierre comes without his song (patching/free_scarecrow.py) and
//! Epona's Song alone makes her Link's horse (patching/free_epona.py). OotrR, 13 December.
use crate::evfl::{parse_flow, CValue, Container, EntryPoint, EventData, Flowchart};
use crate::formats::byml::{self, Node};
use crate::patching::chart::Chart;
use crate::patching::flowedit::{b, container, ensure_actor, f, gamedata_actor_params, i, push_action, s};
use crate::patching::progressive::sort_rows;
use anyhow::{anyhow, bail, Result};
use std::collections::BTreeSet;

// ------------------------------------------------------------------ scarecrow
pub const OCARINA_FLOW: &str = "Event/EventFlow/Dm_SY_Ocarina.bfevfl.zs";
const PIERRE: &str = "RandoFreePierre";
/// Spot event -> flag set once Pierre stands there.
pub const SPOTS: [(&str, &str); 16] = [
    ("AppearPierre_ByScarecrowSong", "Appear_SCARECROW_LAKE_HYLIA_01"),
    ("AppearPierre_GerudoTrainingGround_01", "Appear_SCARECROW_GERUDO_TRAINING_GROUND_01"),
    ("AppearPierre_GerudoFortress_01", "Appear_SCARECROW_GERUDO_FORTRESS_01"),
    ("AppearPierre_ZoraFountain_01", "Appear_SCARECROW_ZORA_FOUNTAIN_01"),
    ("AppearPierre_DeathMountainCrater_01", "Appear_SCARECROW_DEATH_MOUNTAIN_CRATER_01"),
    ("AppearPierre_DeathMountainCrater_02", "Appear_SCARECROW_DEATH_MOUNTAIN_CRATER_02"),
    ("AppearPierre_DodongoCavern_01", "Appear_SCARECROW_DODONGO_CAVERN_01"),
    ("AppearPierre_LakeHylia_02", "Appear_SCARECROW_LAKE_HYLIA_02"),
    ("AppearPierre_LakeHylia_03", "Appear_SCARECROW_LAKE_HYLIA_03"),
    ("AppearPierre_ForestTemple_01", "Appear_SCARECROW_FOREST_TEMPLE_01"),
    ("AppearPierre_SacredForestMeadow_01", "Appear_SCARECROW_SACRED_FOREST_MEADOW_01"),
    ("AppearPierre_WaterTemple_01", "Appear_SCARECROW_WATER_TEMPLE_01"),
    ("AppearPierre_FireTemple_01", "Appear_SCARECROW_FIRE_TEMPLE_01"),
    ("AppearPierre_ShadowTemple_01", "Appear_SCARECROW_SHADOW_TEMPLE_01"),
    ("AppearPierre_ShadowTemple_02", "Appear_SCARECROW_SHADOW_TEMPLE_02"),
    ("AppearPierre_SpiritTemple_01", "Appear_SCARECROW_SPIRIT_TEMPLE_01"),
];

/// The player's own ocarina calls Pierre at once in his areas; elsewhere, and once he stands
/// there, it plays as usual.
pub fn free_scarecrow(raw: &[u8]) -> Result<Vec<u8>> {
    let mut c = Chart::new(raw)?;
    let entry = c.entry("EntryPoint0").ok_or_else(|| anyhow!("Dm_SY_Ocarina entry missing"))?;
    let first = c.main(entry).ok_or_else(|| anyhow!("Dm_SY_Ocarina entry empty"))?;
    if c.fc().events.iter().any(|e| e.name.starts_with(PIERRE)) { bail!("Free scarecrow already applied."); }
    if c.subflow_of(first) != Some((String::new(), "PlayOcarinaFree".into())) { bail!("Unexpected Dm_SY_Ocarina entry."); }
    let area = c.ev("Event109", "switch")?;
    const QUERY: &str = "EventQueryCheckContactAreaCanCallPierre";
    if c.actor_name(area).as_deref() != Some("GameSystemActor") || c.query_name(area).as_deref() != Some(QUERY) { bail!("Unexpected scarecrow area switch."); }
    let mut spots = c.fc().events[area].cases().cloned().unwrap_or_default();
    spots.sort();
    let mut cases = vec![(0u32, first)];
    let mut found = BTreeSet::new();
    for (case, transition) in spots {
        let name = c.param_str(transition, "EventName").unwrap_or_default();
        let flag = SPOTS.iter().find(|(n, _)| *n == name).map(|(_, f)| *f);
        let (Some(flag), Some("EventTransition")) = (flag, c.action_name(transition).as_deref()) else { bail!("Unexpected scarecrow spot {case}: {name}") };
        found.insert(name);
        let guard = c.switch(&format!("{PIERRE}_Spot{case}"), "EventQueryIsGameDataBool", container(&[("GameDataName", s(flag)), ("Index", i(-1))]), Some(first), Some(transition))?;
        match cases.iter_mut().find(|(k, _)| *k == case) { Some(x) => x.1 = guard, None => cases.push((case, guard)) }
    }
    if found.len() != SPOTS.len() { bail!("Scarecrow spots differ from the game."); }
    let actor = c.actor("GameSystemActor");
    let query = c.fc_mut().ensure_query(actor, QUERY);
    let start = c.fc_mut().push_event(PIERRE, EventData::Switch { actor, query, params: None, cases });
    c.set_main(entry, Some(start));
    let out = c.write()?;
    let check = Chart::new(&out)?;
    let main = check.entry("EntryPoint0").and_then(|e| check.main(e));
    if main.map(|e| check.name(e) == PIERRE) != Some(true) { bail!("Free scarecrow entry wrongly rewritten."); }
    Ok(out)
}

// ------------------------------------------------------------------ Epona
pub const SONG_FLOW: &str = "Event/EventFlow/Dm_SY_Ocarina_EponaSong.bfevfl.zs";
pub const OWN_EVENT: &str = "RandoEponaOwn";
pub const OWN_FLOW: &str = "Event/EventFlow/RandoEponaOwn.bfevfl.zs";
const TEMPLATE_ROW: &str = "AppearPierre_ByScarecrowSong";
const PLAYER_BASE: &str = "Work/Event/EventSetting/EventSettingComponent/GameEventBaseSetting/PlayerPos.game__event__GameEventBaseSetting.gyml";
const EPONA: &str = "Animal_Epona_Adult";

fn transition() -> Container {
    container(&[("EventName", s(OWN_EVENT)), ("IsWaitEnd", b(true)), ("SpecialEventActionType", i(1)), ("FadeInTypeEventEnd", i(0))])
}

/// Epona's Song by an adult without a horse, where the game would call an owned one: the event
/// of our own makes her Link's horse, then the song goes on to the owned-horse call.
pub fn song_owns_epona(raw: &[u8]) -> Result<Vec<u8>> {
    let mut c = Chart::new(raw)?;
    let owned = c.ev("Event1", "switch")?;
    let (has, lacks) = (c.case(owned, 0), c.case(owned, 1));
    let is = |c: &Chart, e: Option<usize>, n: &str| e.map(|e| c.name(e) == n).unwrap_or(false);
    if c.query_name(owned).as_deref() != Some("EventQueryHasOwnedHorse") || !is(&c, has, "Event5") || !is(&c, lacks, "Event23") { bail!("Unexpected Epona's Song flow (already patched?)."); }
    let ride = c.ev("Event5", "switch")?;
    if c.query_name(ride).as_deref() != Some("EventQueryIsCurrentSceneEnableRide") { bail!("Unexpected owned-horse path in Epona's Song."); }
    let spot = c.ev("Event9", "switch")?;
    let prepare = c.ev("Event11", "action")?;
    if c.query_name(spot).as_deref() != Some("EventQueryCheckPlayerState") || !is(&c, c.case(spot, 0), "Event8")
        || c.action_name(prepare).as_deref() != Some("EventTriggerStartToPrepareForCallOwnedHorse") { bail!("Unexpected horse call in Epona's Song."); }
    let (spot_params, prepare_params) = (c.params(spot), c.params(prepare));
    let ready = c.action("RandoFreeEpona_Prepare", "GameSystemActor", "EventTriggerStartToPrepareForCallOwnedHorse", prepare_params, has)?;
    let start = c.action("RandoFreeEpona_Own", "EventSystemActor", "EventTransition", transition(), Some(ready))?;
    let here = c.switch_on("RandoFreeEpona_CanCallHere", "Player_Event", "EventQueryCheckPlayerState", spot_params, Some(start), lacks)?;
    c.fresh("RandoFreeEpona_CanRide")?;
    let check = c.switch_raw("RandoFreeEpona_CanRide", "GameSystemActor", "EventQueryIsCurrentSceneEnableRide", None, Some(here), lacks)?;
    c.set_case(owned, 1, check)?;
    let out = c.write()?;
    parse_flow(&out)?;
    Ok(out)
}

fn epona_params() -> Container {
    let mut p = gamedata_actor_params();
    p.set("EventMemberCreateMethod", i(1));
    for k in ["Weapon", "SubWeapon", "Shield", "Bow"] {
        p.set(&format!("EquipmentUser_{k}"), s(""));
        p.set(&format!("EquipmentUser_{k}_EquipmentState"), i(0));
    }
    for k in ["Tool", "SubTool", "Accessory1", "Accessory2", "Accessory3", "Accessory4"] { p.set(&format!("EquipmentUser_{k}"), s("")); }
    p
}

/// The new event: quest done, this Epona registered, sent offstage, Link's horse moved to a spot
/// the game itself uses. `template` is any flow of the game (only its version is kept).
pub fn own_flow(template: &[u8]) -> Result<Vec<u8>> {
    let mut flow = parse_flow(template)?;
    flow.name = OWN_EVENT.into();
    flow.has_timeline = false;
    let mut fc = Flowchart { name: OWN_EVENT.into(), ..Default::default() };
    let steps = [
        ("Quest", "ChallengeSystemActor", "EventExecuteProgressChallengeStep", container(&[("ChallengeName", s("Get_Epona")), ("StepName", s("Complete")),
            ("IsWaitEnd", b(true)), ("IsIgnoreCompletedChallenge", b(true)), ("IsIgnoreChallengeProgressUI", b(false))])),
        ("Register", EPONA, "EventCopyAndRegisterOwnedHorse", container(&[("IsWaitEnd", b(true))])),
        ("Offstage", EPONA, "EventGoOffstageForUser", container(&[("IsWaitEnd", b(true)), ("IsSleepXLink", b(true)), ("ExecuteSetSpeedZeroEveryFrame", b(false)),
            ("IsRidingTargetGoOffstage", b(false))])),
        ("SafeSpot", "GameSystemActor", "EventTriggerRequestOwnedHorseForceChangeBanc", container(&[("Banc", s("GerudoValley")),
            ("Position", CValue::FloatArr(vec![-46.12677001953125, 101.66840362548828, -9.52242374420166])), ("RotY", f(-31.0))])),
    ];
    let mut before: Option<usize> = None;
    for (name, actor, act, params) in steps {
        let a = ensure_actor(&mut fc, actor, if actor == EPONA { epona_params() } else { gamedata_actor_params() });
        let e = push_action(&mut fc, &format!("{OWN_EVENT}_{name}"), a, act, Some(params), None);
        if let Some(p) = before { fc.events[p].set_nxt(Some(e)); }
        before = Some(e);
    }
    fc.entry_points.push(EntryPoint { name: OWN_EVENT.into(), main_event: Some(0), variable_defs: vec![], sub_flow_event_indices: vec![] });
    flow.flowchart = Some(fc);
    let out = flow.write()?;
    let c = Chart::new(&out)?;
    if c.fc().events.len() != 4 || c.fc().actors.len() != 3 || c.entry(OWN_EVENT).and_then(|e| c.main(e)).map(|e| c.name(e) == "RandoEponaOwn_Quest") != Some(true) { bail!("Free Epona event wrongly written."); }
    Ok(out)
}

fn add_row(raw: &[u8], edit: impl FnOnce(&mut Node)) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    let rows = doc.root.as_arr_mut().ok_or_else(|| anyhow!("event table"))?;
    let id = |r: &Node| r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if rows.iter().any(|r| id(r) == OWN_EVENT) { bail!("Event row already present: {OWN_EVENT}"); }
    let mut row = rows.iter().find(|r| id(r) == TEMPLATE_ROW).cloned().ok_or_else(|| anyhow!("Event row missing: {TEMPLATE_ROW}"))?;
    row.set("__RowId", Node::str(OWN_EVENT));
    edit(&mut row);
    rows.push(row);
    sort_rows(rows);
    Ok(byml::dump(&doc))
}
/// The event table (`EventSetting`) with our event, set like Pierre's but around Link.
pub fn event_row(raw: &[u8]) -> Result<Vec<u8>> {
    add_row(raw, |r| {
        r.set("EntryPointName", Node::str(OWN_EVENT));
        r.set("EventBaseSetting", Node::str(PLAYER_BASE));
        r.set("FlowchartFileName", Node::str(&format!("Work/Event/EventFlow/{OWN_EVENT}.evfc")));
    })
}
/// Its `GameAnalyzedEventInfo` row: it calls no other flow and starts no other event.
pub fn analyzed_row(raw: &[u8]) -> Result<Vec<u8>> { add_row(raw, |r| { r.remove("SubFlowList"); r.remove("ChildEventList"); }) }
