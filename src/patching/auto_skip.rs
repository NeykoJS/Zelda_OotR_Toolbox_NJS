//! Cutscenes and story dialogues pass by themselves (patching/auto_skip_cutscenes.py, OotrR of
//! 13 December): scenes are marked played instead of started, forced lines become a one-frame
//! wait. Item grants, quest steps, warps, shops, mini-games and the ending stay as they are.
use crate::evfl::{parse_flow, CValue, Container, EventData, Flowchart};
use crate::formats::byml::{self, Node};
use crate::patching::chart::Chart;
use crate::patching::flowedit::{action_of, actor_of, b, container, ensure_actor, gamedata_actor_params, i, param, param_str, push_action, query_of, s, subflow_of};
use crate::patching::qol_patches::{AREA_PRESENTATIONS, DIALOGUE_ACTIONS};
use anyhow::{anyhow, bail, Result};
use std::collections::{BTreeMap, BTreeSet, HashSet};

const EXCLUDED_TIMELINE_PREFIXES: &[&str] = &["Dm_Ending_", "Dm_StaffCredit_", "Dm_Title_"];
const EXCLUDED_DM_FLOW_PREFIXES: &[&str] = &["Dm_SY_", "Dm_Ending_", "Dm_StaffCredit_", "Dm_Title_"];
const SYSTEM_DIALOGUE_ONLY_FLOWS: &[&str] = &["Dm_SY_BancChangeArrive", "Dm_SY_BancChange_EscapeDungeon"];
const FULL_STORY_NON_DM_FLOWS: &[&str] = &["AllSage", "Defeat_Ganon", "LostWood_ScrubForestStageElder_SkullMaskFirst", "LostWood_ScrubForestStageElder_TrueMaskFirst", "Market_Adult_Field_AdultToChild", "Market_Child_Field_ChildToAdult", "Meet_DekuTree", "NaviChat", "NaviHint", "NaviTips", "PoeSpiritTalkEvent", "SacredForestMeadow", "SageOfForest", "SageOfShadow", "SageOfSpirit_RescueCarpenter", "SubEvent_GetEponaSong", "SubEvent_HitTargetOfDekuScrub"];
const EXCLUDED_QUEST_PREFIXES: &[&str] = &["ActionGuide", "Animal_", "Common_", "Default", "Diary_", "DisplayShop", "DmF_", "DreamBossStage", "Enemy_Dictionary", "Enemy_Scrub_Business", "Field_PlantMagicBean", "GossipStone", "HrlField_Note_", "LinkLendMask", "LinkSleepInBed", "MiniGame", "Minigame", "NPC_", "Navi_EnemyHint_", "Npc", "Obj_", "OpenActionGuide", "OpeningEvent", "RepairCuttableSignboard", "ShieldHylianNaviHintBootEvent", "ShowItem", "Signboard", "SimpleShop", "StoneBirdStatue", "SubEvent_AllBossBattle", "SubEvent_FindRichard", "SubEvent_MaskSalesman", "TitleEvent", "TriForcePoint", "TriggerSongOfTimeBlock", "WarpEvent"];
const VOLUNTARY_COMPONENT_LISTS: &[&str] = &["NPCTalk", "NPCTalkNoPause", "NPCNear", "NPCGatherNear", "NPCGatherTalkNoPause", "NPCEachFrame", "EnemyScrubBusinessTalk", "FlowchartEventNpcNoPause", "FlowchartEvent_GossipStoneAT"];
const DIALOGUE_ONLY_DM_FLOWS: &[&str] = &["Dm_DeathMtTrail_0010", "Dm_DeathMtTrail_0050", "Dm_FairyFountain_Courage", "Dm_FairyFountain_Din", "Dm_FairyFountain_Frore", "Dm_FairyFountain_Nayru", "Dm_FairyFountain_Power", "Dm_FairyFountain_Wisdom", "Dm_ForestTemple_0010", "Dm_ForestTemple_0011", "Dm_ForestTemple_0012", "Dm_ForestTemple_0015", "Dm_ForestTemple_0017", "Dm_ForestTemple_0021", "Dm_ForestTemple_0022", "Dm_ForestTemple_0031", "Dm_ForestTemple_0032", "Dm_Goron_0040", "Dm_Goron_0045", "Dm_InsideJabu_Jabu_0050"];
const WORLD_REQUEST_ACTORS: &[&str] = &["EventRequestActor", "EventProxyRequestActor"];
const COSMETIC_FAST_ACTIONS: &[&str] = &["EventDemoProductSupportComment", "EventNaviLookAtObject", "EventNaviMoveAroundToPlayer", "EventNaviMoveAtPos", "EventNaviMoveToTargetActor", "EventNaviMoveToTargetPos", "EventNPCTurnToTarget", "EventPlayAS", "EventPlayerPlayASForFlowchart", "EventPlayerTurnAndLook", "EventSetAdvancedDoFForFlowchart", "EventSetDoFForFlowchart", "EventSetDoFInNaviHintForFlowchart"];
const CHOICE_OVERRIDES: &[(&str, &[(&str, u32)])] = &[("Dm_DesertColossus_0025", &[("Event69", 0)]), ("Dm_Gerudo_0025", &[("Event28", 0), ("Event297", 0)]), ("Dm_HrlCastle_0035", &[("Event58", 0)]), ("Dm_HrlCastle_0050", &[("Event100", 0), ("Event15", 2), ("Event17", 3), ("Event53", 2)]), ("Dm_MelodyGet_Saria", &[("Event81", 0)]), ("Dm_Zora_0010", &[("Event56", 0)])];
/// Saved flags a new game starts with (all true): the house open, one-time scenes and area cards seen.
pub const START_FLAGS: &[&str] = &["HavePlayedEvent.Dm_Kokiri_0045", "HavePlayedEvent.Dm_Kokiri_0050", "KokiriForest_LinkHouseDoor_Open", "IsVisitLocation.KokiriForest", "HavePlayedEvent.Dm_TimeTemple_0000", "IsVisitLocation.TimeTemple", "HavePlayedEvent.Dm_TimeTemple_0065", "IsVisitLocation.Market", "HavePlayedEvent.Dm_DodongoCave_0000", "IsVisitLocation.DodongoCavern", "HavePlayedEvent.Dm_GerudoValley_0000", "IsVisitLocation.GerudoValley", "HavePlayedEvent.Goto_WaterTemple", "IsVisitLocation.WaterTemple", "HavePlayedEvent.Dm_TimeTemple_0020", "Market_Child_FoundMasterSword", "Market_Child_TimeTemple_DeleteLightShaft_FirstTime_00", "HavePlayedEvent.Dm_LonLon_0010", "LonLonRanch_IsVisited_Child", "IsVisitLocation.LonLonRanch", "HavePlayedEvent.Dm_LakeHrl_0000", "HavePlayedEvent.Dm_LakeHrl_0003", "HavePlayedEvent.Dm_LakeHrl_0005", "IsVisitLocation.LakeHylia", "HavePlayedEvent.Dm_Deku_0000", "IsVisitLocation.InsideTheDekuTree", "HavePlayedEvent.Dm_Kokiri_0000", "HavePlayedEvent.Dm_HrlCastle_0005", "HavePlayedEvent.Dm_Kakariko_0000", "IsVisitLocation.KakarikoVillage", "KokiriForest_Kokiri_011_NaviAttentionFirstZL", "KokiriForest_Kokiri_011_StopInFrontOfShop_00", "HavePlayedEvent.KokiriForest_Kokiri_011_StopInFrontOfShop_00", "HavePlayedEvent.SubEvent_Kokiri_011_FocusOnNPC", "KokiriForest_Npc_Kokiri_011_Child_LockOnAttentionFlag", "Area_InterestDisplay_01", "KokiriForest_Tutorial_BasicGuide"];
/// Area presentations seen from the start, on top of the usual ones.
pub const PREMARKED: &[&str] = &["Dm_TimeTemple_0000", "Dm_TimeTemple_0065", "Dm_DodongoCave_0000", "Dm_GerudoValley_0000", "Goto_WaterTemple"];
/// Scenes that carry Link or Epona across a place: they must play in full.
const PHYSICAL_FLOWS: &[&str] = &["Dm_Kokiri_0045", "Dm_GerudoValley_0010", "Dm_GerudoValley_0020"];
const RECORD_MOVIE: i64 = 1346686053;
const FLOWS: &str = "Event/EventFlow/";
const SUFFIX: &str = ".bfevfl.zs";

fn starts(name: &str, list: &[&str]) -> bool { list.iter().any(|p| name.starts_with(p)) }
fn text<'a>(r: &'a Node, k: &str) -> &'a str { r.get(k).and_then(|v| v.as_str()).unwrap_or("") }

/// Scenes (timelines and films) that can be passed.
pub fn timeline_ids(settings: &Node) -> HashSet<String> {
    settings.as_arr().into_iter().flatten().filter(|r| {
        let id = text(r, "__RowId");
        id.starts_with("Dm_") && !starts(id, EXCLUDED_TIMELINE_PREFIXES)
            && (!text(r, "TimelineFileName").is_empty() || !text(r, "TimelineFileNameSyncMovie").is_empty() || r.get("EventFileType").and_then(|v| v.as_i64()) == Some(RECORD_MOVIE))
    }).map(|r| text(r, "__RowId").to_string()).collect()
}

type Entries = BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)>;
/// Quest flow -> (entries that start by themselves, entries the player asks for).
pub fn mixed_entries(settings: &Node) -> Entries {
    let mut out = Entries::new();
    for r in settings.as_arr().into_iter().flatten() {
        let Some(name) = text(r, "FlowchartFileName").strip_prefix("Work/Event/EventFlow/").and_then(|x| x.strip_suffix(".evfc")) else { continue };
        if name.starts_with("Dm_") || AREA_PRESENTATIONS.contains(&name) || starts(name, EXCLUDED_QUEST_PREFIXES) { continue; }
        if FULL_STORY_NON_DM_FLOWS.contains(&name) && name != "NaviHint" { continue; }
        let entry = match text(r, "EntryPointName") { "" => name, e => e }.to_string();
        let list = text(r, "EventSettingComponentList").rsplit('/').next().unwrap_or("").split('.').next().unwrap_or("");
        let e = out.entry(name.to_string()).or_default();
        if VOLUNTARY_COMPONENT_LISTS.contains(&list) { e.1.insert(entry); } else { e.0.insert(entry); }
    }
    out.retain(|_, e| !e.0.is_empty());
    out
}

fn is_story_dm(name: &str) -> bool { name.starts_with("Dm_") && !starts(name, EXCLUDED_DM_FLOW_PREFIXES) }
fn is_full_story(name: &str) -> bool {
    !AREA_PRESENTATIONS.contains(&name) && (SYSTEM_DIALOGUE_ONLY_FLOWS.contains(&name) || (FULL_STORY_NON_DM_FLOWS.contains(&name) && name != "NaviHint") || is_story_dm(name))
}
fn allows_fast(name: &str, fc: &Flowchart) -> bool {
    if ["OpeningEvent", "NaviChat", "NaviHint", "NaviTips"].contains(&name) { return true; }
    is_story_dm(name) && !AREA_PRESENTATIONS.contains(&name) && !DIALOGUE_ONLY_DM_FLOWS.contains(&name)
        && !fc.actors.iter().any(|a| WORLD_REQUEST_ACTORS.contains(&a.name.as_str()))
}

fn reachable(fc: &Flowchart, entries: &BTreeSet<String>) -> HashSet<usize> {
    let main = |n: &str| crate::patching::flowedit::entry(fc, n).and_then(|e| fc.entry_points[e].main_event);
    let mut stack: Vec<usize> = entries.iter().filter_map(|e| main(e)).collect();
    let mut seen = HashSet::new();
    while let Some(e) = stack.pop() {
        if !seen.insert(e) { continue; }
        if let Some(("", entry)) = subflow_of(fc, e) { stack.extend(main(entry)); }
        stack.extend(fc.next_events(e));
    }
    seen
}

/// "Was the scene skipped?" switches that belong to a scene that no longer plays.
fn skip_switches(fc: &Flowchart, start: Option<usize>, scenes: &HashSet<usize>) -> Vec<usize> {
    let (mut found, mut seen, mut stack) = (vec![], HashSet::new(), Vec::from_iter(start));
    while let Some(e) = stack.pop() {
        if !seen.insert(e) || scenes.contains(&e) { continue; }
        if matches!(action_of(fc, e), Some("EventTransition" | "EventTriggerSkipEnd" | "EventTriggerSkipAcceptStart")) { continue; }
        if query_of(fc, e) == Some("EventQueryIsEventSkipedMostRecent") {
            if fc.events[e].case(0).is_some() { found.push(e); }
            continue;
        }
        stack.extend(fc.next_events(e));
    }
    found
}

fn set_action(fc: &mut Flowchart, e: usize, actor: usize, act: &str, with: Container) {
    let id = fc.ensure_action(actor, act);
    if let EventData::Action { actor: a, action, params, .. } = &mut fc.events[e].data { *a = actor; *action = id; *params = Some(with); }
}
fn system(fc: &mut Flowchart, name: &str) -> usize { ensure_actor(fc, name, gamedata_actor_params()) }
/// The event becomes a wait of one frame.
fn neutralize(fc: &mut Flowchart, e: usize) {
    let a = system(fc, "EventSystemActor");
    set_action(fc, e, a, "EventWait", container(&[("Frames", i(1)), ("IsWaitEnd", b(false))]));
}
fn truthy(v: Option<&CValue>) -> bool { match v { Some(CValue::Int(x)) => *x != 0, Some(CValue::Bool(x)) => *x, Some(CValue::Float(x)) => *x != 0.0, Some(CValue::Str(x)) => !x.is_empty(), Some(_) => true, None => false } }

/// What a flow lost: scenes, lines, cosmetic waits.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Count { pub scenes: usize, pub lines: usize, pub waits: usize, pub other: usize }

pub fn patch_flow(name: &str, raw: &[u8], scenes: &HashSet<String>, mixed: &Entries) -> Result<Option<(Vec<u8>, Count)>> {
    let base = name.strip_suffix(".110").unwrap_or(name);
    if PHYSICAL_FLOWS.contains(&base) { return Ok(None); }
    let Ok(flow) = parse_flow(raw) else { return Ok(None) };
    if flow.flowchart.is_none() { return Ok(None); }
    let mut c = Chart { flow };
    let mut n = Count::default();
    let own = |c: &Chart, e: usize| !c.name(e).starts_with("Rando");

    // Scenes: marked played, never started.
    let found: Vec<(usize, String, bool)> = (0..c.fc().events.len()).filter(|&e| own(&c, e) && action_of(c.fc(), e) == Some("EventTransition"))
        .filter_map(|e| param_str(c.fc(), e, "EventName").filter(|t| scenes.contains(*t)).map(|t| (e, t.to_string(), truthy(param(c.fc(), e, "FadeInTypeEventEnd"))))).collect();
    let set: HashSet<usize> = found.iter().map(|x| x.0).collect();
    for (e, scene, fade) in found {
        for sw in skip_switches(c.fc(), c.nxt(e), &set) {
            let to = c.case(sw, 0).unwrap();
            let links = c.links_to(sw);
            c.redirect(&links, to)?;
            n.other += links.len().min(1);
        }
        let gd = system(c.fc_mut(), "GameDataActor");
        set_action(c.fc_mut(), e, gd, "EventTriggerSetGameDataBool", container(&[("GameDataName", s(&format!("HavePlayedEvent.{scene}"))), ("Index", i(-1)), ("Value", b(true))]));
        n.scenes += 1;
        let ev = c.name(e).to_string();
        // The scene opened the screen at its end: do it here (the opening has its own fade).
        if fade && !(base == "OpeningEvent" && ev == "Event3") {
            let fade_name = format!("RandoAutoFadeIn_{ev}");
            if c.find(&fade_name).is_none() {
                let ui = system(c.fc_mut(), "UISystemActor");
                let next = c.nxt(e);
                let f = push_action(c.fc_mut(), &fade_name, ui, "EventEventFadeIn", Some(container(&[("IsNoPlayAnime", b(true)), ("Color", i(0)), ("Length", i(1)), ("IsWaitEnd", b(true))])), next);
                c.set_nxt(e, Some(f))?;
            }
        }
    }

    // Story lines.
    let region: Option<HashSet<usize>> = if is_full_story(base) { Some((0..c.fc().events.len()).collect()) } else {
        mixed.get(base).map(|(auto, asked)| { let v = reachable(c.fc(), asked); reachable(c.fc(), auto).into_iter().filter(|e| !v.contains(e)).collect::<HashSet<_>>() }).filter(|r| !r.is_empty())
    };
    let choices = CHOICE_OVERRIDES.iter().find(|(k, _)| *k == base).map(|(_, v)| *v).unwrap_or(&[]);
    for (sw, case) in choices {
        let e = c.ev(sw, "switch")?;
        let to = c.case(e, *case).ok_or_else(|| anyhow!("Missing case {case} on {name}::{sw}"))?;
        let links = c.links_to(e);
        c.redirect(&links, to)?;
        n.other += links.len().min(1);
    }
    if let Some(region) = &region {
        let mut events: Vec<usize> = region.iter().copied().filter(|&e| action_of(c.fc(), e).map(|a| DIALOGUE_ACTIONS.contains(&a)).unwrap_or(false)).collect();
        events.sort();
        let asks = |c: &Chart, e: usize| choices.is_empty() && truthy(param(c.fc(), e, "ChoiceNumber"));
        let keeps = events.iter().any(|&e| asks(&c, e));
        for e in events {
            if !own(&c, e) || asks(&c, e) || (keeps && action_of(c.fc(), e) == Some("EventCloseMessageDialog")) { continue; }
            neutralize(c.fc_mut(), e);
            n.lines += 1;
        }
    }

    // Waits, camera moves and poses of pure story scenes.
    if allows_fast(base, c.fc()) {
        for e in 0..c.fc().events.len() {
            if !own(&c, e) || (base == "NaviHint" && region.as_ref().map(|r| !r.contains(&e)).unwrap_or(false)) { continue; }
            if fast_forward(c.fc_mut(), e, base) { n.waits += 1; }
        }
    }
    if n == Count::default() { return Ok(None); }
    guard_banc_changes(&mut c)?;
    let out = c.write()?;
    let again = parse_flow(&out)?;
    let same = again.flowchart.as_ref().map(|f| f.events.len()) == Some(c.fc().events.len());
    if !same || crate::evfl::params_by_event(&again) != crate::evfl::params_by_event(&c.flow) { bail!("Automatic skip altered unexpected parameters in {name}."); }
    Ok(Some((out, n)))
}

fn fast_forward(fc: &mut Flowchart, e: usize, base: &str) -> bool {
    if subflow_of(fc, e) == Some(("NpcCommon", "NpcCommon_PlayerEvtTalking_NpcWait")) {
        let Some(Some(p)) = fc.events[e].params_mut() else { return false };
        if p.get("Player_IsWaitEnd") != Some(&b(true)) { return false; }
        p.set("Player_IsWaitEnd", b(false));
        return true;
    }
    let (Some(act), Some(actor)) = (action_of(fc, e).map(String::from), actor_of(fc, e).map(String::from)) else { return false };
    let Some(mut p) = fc.events[e].params().cloned() else { return false };
    let before = p.clone();
    let no_wait = |p: &mut Container| if p.get("IsWaitEnd") == Some(&b(true)) { p.set("IsWaitEnd", b(false)); };
    let zero = |p: &mut Container, keys: &[&str]| for k in keys {
        match p.get(k) { Some(CValue::Float(x)) if *x != 0.0 => p.set(k, CValue::Float(0.0)), Some(CValue::Int(x)) if *x != 0 => p.set(k, i(0)), _ => {} }
    };
    match act.as_str() {
        "EventWait" if actor == "EventSystemActor" || actor == "GameSystemActor" => {
            if matches!(p.get("Frames"), Some(CValue::Int(x)) if *x > 1) { p.set("Frames", i(1)); }
            no_wait(&mut p);
        }
        "EventEventFadeIn" if actor == "UISystemActor" => {
            // Closed at once: a fade-out may follow right away on the same screen.
            if p.get("IsNoPlayAnime") == Some(&b(false)) { p.set("IsNoPlayAnime", b(true)); }
            if p.get("IsWaitEnd") == Some(&b(false)) { p.set("IsWaitEnd", b(true)); }
        }
        "EventMoveCameraAnimationInstructionsForFlowchart" => {
            if base == "Dm_FireTemple_0020" && matches!(param_str(fc, e, "SceneName"), Some("C02-03" | "C02-04")) { neutralize(fc, e); return true; }
            no_wait(&mut p);
        }
        "EventMoveToTargetPosCamera" => { zero(&mut p, &["MoveTime", "MoveTimeLater", "DelayLater"]); no_wait(&mut p); }
        a if COSMETIC_FAST_ACTIONS.contains(&a) => {
            let is = |k: &str, v: &str| param_str(fc, e, k) == Some(v);
            if base == "Dm_Zora_0010" && fc.events[e].name == "Event67" && actor == "Npc_Zora_KingZora_child" && a == "EventPlayAS" && is("ASName", "C10") {
                // King Zora's slide moves him off the passage: put him at its end instead.
                let owner = match &fc.events[e].data { EventData::Action { actor, .. } => *actor, _ => return false };
                set_action(fc, e, owner, "EventAIScheduleWarpToAnchor", container(&[("AnchorType", i(2)), ("ArrivalState", i(1)), ("ClothWarpMode", i(-1)),
                    ("ForceGetUpDuringSleep", b(true)), ("InstanceName", s("")), ("IsWaitEnd", b(true))]));
                return true;
            }
            if is("ASCommand", "DemoGet") { return false; }
            zero(&mut p, &["DispTime", "RequiredFrame"]);
            no_wait(&mut p);
        }
        _ => return false,
    }
    if p == before { return false; }
    if let Some(slot) = fc.events[e].params_mut() { *slot = Some(p); }
    true
}

/// A map change waits for the loading screen of the last one to close (qol_patches.guard_banc_changes).
fn guard_banc_changes(c: &mut Chart) -> Result<()> {
    let events: Vec<usize> = (0..c.fc().events.len()).filter(|&e| !c.name(e).starts_with("Rando") && action_of(c.fc(), e) == Some("EventReserveBancChange")).collect();
    for e in events {
        let name = c.name(e).to_string();
        let wait = format!("RandoWaitCloseLoading_{name}");
        let links = c.links_to(e);
        if links.is_empty() || c.find(&wait).is_some() { continue; }
        let ui = system(c.fc_mut(), "UISystemActor");
        c.fc_mut().ensure_action(ui, "EventWaitCloseLoadingFade");
        let sys = system(c.fc_mut(), "EventSystemActor");
        let settle = c.fc().events.len() + 1;
        push_action(c.fc_mut(), &wait, ui, "EventWaitCloseLoadingFade", Some(container(&[("IsWaitEnd", b(true))])), Some(settle));
        push_action(c.fc_mut(), &format!("RandoLoadingUnloadSettle_{name}"), sys, "EventWait", Some(container(&[("Frames", i(2)), ("IsWaitEnd", b(true))])), Some(e));
        c.redirect(&links, settle - 1)?;
    }
    Ok(())
}

/// Every flow changed: ({path: bytes}, totals, flow count).
pub fn files(paths: &[String], current: &(dyn Fn(&str) -> Result<Vec<u8>> + Sync), settings_raw: &[u8]) -> Result<(BTreeMap<String, Vec<u8>>, Count)> {
    let settings = byml::root_of(settings_raw)?;
    let (scenes, mixed) = (timeline_ids(&settings), mixed_entries(&settings));
    let (mut out, mut total) = (BTreeMap::new(), Count::default());
    let patched = crate::parallel::map(paths, |path| {
        let Some(name) = path.strip_prefix(FLOWS).and_then(|x| x.strip_suffix(SUFFIX)) else { return Ok(None) };
        patch_flow(name, &current(path)?, &scenes, &mixed).map_err(|e| anyhow!("{name}: {e}"))
    }, |_| {})?;
    for (path, patched) in paths.iter().zip(patched) {
        if let Some((bytes, n)) = patched {
            total.scenes += n.scenes; total.lines += n.lines; total.waits += n.waits; total.other += n.other;
            out.insert(path.clone(), bytes);
        }
    }
    if total.scenes == 0 || total.lines == 0 { bail!("No cutscene or dialogue found to pass."); }
    Ok((out, total))
}
