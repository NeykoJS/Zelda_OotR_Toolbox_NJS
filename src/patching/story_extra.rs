//! Story modules used by story_fixes: shop_hours, minigame_rewards, owl_advice, lost_dog,
//! link_goron, gerudo_fortress and shop_bottles (Python patching/*.py).
use crate::catalog::hashing::murmur3;
use crate::evfl::{CValue, EventData};
use crate::formats::byml::{self, build_sarc, sarc, Node};
use crate::patching::chart::{self, bool_input, edit_ainb, guard_requests, params_eq, Chart, Steps};
use crate::patching::flowedit::{b, container, i, s};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

pub type Fix = Box<dyn Fn(&[u8]) -> Result<Vec<u8>>>;

fn steps_of(challenge: &str, order: &[&str]) -> Steps {
    let mut st = Steps::new();
    st.insert(challenge.to_string(), order.iter().map(|x| x.to_string()).collect());
    st
}
pub fn ainb_flag(name: &str) -> Value {
    json!({"Inputs": {
        "Int": [{"Name": "GameDataArrayIndex", "Default Value": -1, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default", "Is Output"]}],
        "String": [{"Name": "GameDataNameBool", "Default Value": name, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default"]}]},
        "Outputs": {"Bool": [{"Name": "Bool", "Is Output": true}]}})
}
fn str0(node: &Value) -> &str { node["Parameters"]["Inputs"]["String"][0]["Default Value"].as_str().unwrap_or("") }
fn remove_first(list: &mut Value, v: i64) {
    if let Some(a) = list.as_array_mut() { if let Some(p) = a.iter().position(|x| x.as_i64() == Some(v)) { a.remove(p); } }
}
fn filter_plugs(node: &mut Value, name: &str, drop_empty: bool) {
    let keep: Vec<Value> = node["Plugs"]["Generic"].as_array().map(|a| a.iter().filter(|p| p["Name"] != name).cloned().collect()).unwrap_or_default();
    if keep.is_empty() && drop_empty { if let Some(p) = node["Plugs"].as_object_mut() { p.remove("Generic"); } } else { node["Plugs"]["Generic"] = Value::Array(keep); }
}
fn update(entry: &mut Value, items: Value) { for (k, v) in items.as_object().unwrap() { entry[k] = v.clone(); } }

// ---------------------------------------------------------------- shop_hours.py
fn shop_module(name: &str) -> String { format!("Logic/{name}.logic.module.ainb") }
const DOORS: &[(&str, &[(usize, &str, i64, i64)])] = &[
    ("Market_Child_Prefab_8c1c", &[(1, "EnableOpen", 0, 0)]),
    ("Market_Child_Prefab_971c", &[(6, "EnableOpen", 5, 1)]),
    ("KakarikoVillage_Adult_Common_d447", &[(1, "EnableOpen", 0, 0)]),
    ("KakarikoVillage_Adult_Common_426e", &[(1, "EnableOpen", 0, 0), (2, "EnableOpen", 0, 0)]),
    ("MiniGame_SequentialChoiceTreasure_cbde", &[(18, "EnableOpen", 16, 1)]),
    ("Market_Child_Prefab_0c76", &[(3, "EnableOpen", 0, 1)]),
];
const GATES: &[(&str, usize, usize)] = &[("Market_Child_Prefab_7c39", 2, 1), ("MiniGame_HitTarget_cab0", 4, 0), ("MiniGame_HitTarget_2921", 5, 0)];

pub fn doors_all_hours(raw: &[u8], name: &str) -> Result<Vec<u8>> {
    let doors = DOORS.iter().find(|(n, _)| *n == name).map(|(_, d)| *d).unwrap_or(&[]);
    let gate = GATES.iter().find(|(n, _, _)| *n == name);
    if doors.is_empty() && gate.is_none() { bail!("Unknown shop door: {name}"); }
    edit_ainb(raw, |nodes| {
        for (index, param, source, _) in doors {
            let node = &mut nodes[*index];
            update(bool_input(node, param)?, json!({"Default Value": true, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default", "Is Output"]}));
            filter_plugs(node, param, true);
            let mut remaining = std::collections::HashSet::new();
            if let Some(inputs) = node["Parameters"]["Inputs"].as_object() {
                for (_, vals) in inputs { for v in vals.as_array().map(|a| a.as_slice()).unwrap_or(&[]) { remaining.insert(v.get("Node Index").and_then(|x| x.as_i64())); } }
            }
            if !remaining.contains(&Some(*source)) {
                let q: Vec<Value> = node["Queries"].as_array().map(|a| a.iter().filter(|x| x.as_i64() != Some(*source)).cloned().collect()).unwrap_or_default();
                node["Queries"] = Value::Array(q);
            }
        }
        if let Some((_, index, keep)) = gate {
            let node = &mut nodes[*index];
            let entry = &mut node["Parameters"]["Inputs"]["Bool"][0];
            let retained = entry["Sources"][*keep].clone();
            entry["Sources"] = json!([retained.clone(), retained.clone()]);
            let entry_name = entry["Name"].clone();
            let ni = retained["Node Index"].clone();
            node["Queries"] = json!([ni.clone(), ni.clone()]);
            node["Plugs"]["Generic"] = json!([{"Node Index": ni, "Name": entry_name}]);
        }
        Ok(())
    })
}

pub fn bombchu_from_start(raw: &[u8]) -> Result<Vec<u8>> {
    let raw = crate::patching::story::bombchu_shop_open_from_start(raw)?;
    doors_all_hours(&raw, "Market_Child_Prefab_0c76")
}

pub fn shop_module_fixes() -> Vec<(String, Fix)> {
    let mut out: Vec<(String, Fix)> = Vec::new();
    for name in DOORS.iter().map(|d| d.0).chain(GATES.iter().map(|g| g.0)) {
        if name == "Market_Child_Prefab_0c76" { continue; }
        let n = name.to_string();
        out.push((shop_module(name), Box::new(move |raw| doors_all_hours(raw, &n))));
    }
    out
}

const SERVICES: &[(&str, &str, usize, &str, &str)] = &[
    ("MiniGame_HitTarget", "Event209", 1, "Event95", "Event310"),
    ("MiniGame_SequentialChoiceTreasure", "Event2", 0, "Event68", "Event216"),
    ("Npc_Hylia_020_Shop_Child", "Event2", 0, "Event107", "Event90"),
    ("Npc_Hylia_023_Shop_Child", "Event36", 0, "Event134", "Event69"),
    ("Npc_Hylia_021_Shop_Child", "Event2", 1, "Event57", "Event72"),
];
fn service_all_hours(raw: &[u8], spec: (&str, &str, usize, &str, &str)) -> Result<Vec<u8>> {
    let (name, event, normal, target, closed) = spec;
    let mut f = Chart::new(raw)?;
    let gate = f.ev(event, "switch")?;
    let to = f.case(gate, normal as u32).ok_or_else(|| anyhow!("Unexpected shop service gate: {name}"))?;
    if f.name(to) != target || f.case(gate, 1 - normal as u32).map(|c| f.name(c) != closed).unwrap_or(true) { bail!("Unexpected shop service gate: {name}"); }
    f.set_case(gate, 1 - normal as u32, to)?;
    f.write()
}
pub fn shop_flow_fixes() -> Vec<(String, Fix)> {
    SERVICES.iter().map(|spec| {
        let spec = *spec;
        (format!("Event/EventFlow/{}.bfevfl.zs", spec.0), Box::new(move |raw: &[u8]| service_all_hours(raw, spec)) as Fix)
    }).collect()
}

// ---------------------------------------------------------------- minigame_rewards.py
pub const BOWLING_FLOW: &str = "Event/EventFlow/MiniGame_BombchuBowling.bfevfl.zs";
const SKULL_KID_FLOW: &str = "Event/EventFlow/Npc_SkullKid_Child_02.bfevfl.zs";
const ARCHERY_FLOW: &str = "Event/EventFlow/Minigame_HorsebackArchery.bfevfl.zs";
const BOWLING_FLAGS: [&str; 3] = ["MiniGame_BombchuBowling_ClearFirstTime", "MiniGame_BombchuBowling_ClearSecondTime", "MiniGame_BombchuBowling_ClearThirdTime"];

fn tail(f: &Chart, give: usize, continuation: usize) -> Result<usize> {
    let mut event = give;
    for _ in 0..8 {
        let following = f.nxt(event);
        if following == Some(continuation) { return Ok(event); }
        match following {
            Some(n) if f.fc().events[n].kind() == "action" && f.name(n).starts_with("Rando") => event = n,
            _ => break,
        }
    }
    bail!("Unexpected continuation of the gift: {}", f.name(give))
}
fn bowling_all_prizes(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let bundle = f.ev("Event309", "subflow")?;
    let choice = f.ev("Event76", "switch")?;
    let heart = f.ev("Event143", "subflow")?;
    let done = f.ev("Event93", "subflow")?;
    let bags = [f.ev("Event304", "subflow")?, f.ev("Event306", "subflow")?];
    let flag = f.ev("Event89", "action")?;
    for (gives, continuation, following) in [(vec![bundle], done, choice), (bags.to_vec(), done, heart)] {
        for give in gives { let t = tail(&f, give, continuation)?; f.set_nxt(t, Some(following))?; }
    }
    let fin = f.nxt(flag).ok_or_else(|| anyhow!("Unexpected Bombchu Bowling clear count."))?;
    let third = f.set_bool("RandoBowlingClearThird", BOWLING_FLAGS[2], true, Some(fin))?;
    let second = f.set_bool("RandoBowlingClearSecond", BOWLING_FLAGS[1], true, Some(third))?;
    f.set_nxt(flag, Some(second))?;
    f.write()
}
fn skull_kid_all_rewards(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let promote = f.ev("Event11", "action")?;
    let red = f.ev("Event23", "subflow")?;
    let (after_blue, after_red) = (f.ev("Event204", "action")?, f.ev("Event202", "action")?);
    let heart_check = f.ev("Event64", "switch")?;
    if f.param_str(promote, "GameDataName").as_deref() != Some("Minigame_SkullKidSession_CurrentGradeSoundNumForSession") { bail!("Unexpected Skull Kid rewards."); }
    f.set_param(promote, "Value", i(8))?;
    f.set_nxt(after_blue, Some(red))?;
    f.set_nxt(after_red, Some(heart_check))?;
    f.write()
}
fn archery_all_prizes(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let heart = f.ev("Event117", "subflow")?;
    let double = f.ev("Event110", "subflow")?;
    f.set_nxt(heart, Some(double))?;
    f.write()
}
pub fn minigame_fixes() -> Vec<(String, Fix)> {
    vec![(BOWLING_FLOW.into(), Box::new(bowling_all_prizes) as Fix), (SKULL_KID_FLOW.into(), Box::new(skull_kid_all_rewards)),
         (ARCHERY_FLOW.into(), Box::new(archery_all_prizes))]
}

// ---------------------------------------------------------------- owl_advice.py
pub const ADVICE_EVENTS: [&str; 8] = ["Dm_HrlCastle_0000", "Dm_HrlField_0030", "Dm_HrlField_0040", "Dm_HrlField_0050",
    "Dm_LostWood_0000", "Dm_LostWood_0010", "Dm_ZoraRiver_0000", "Dm_ZoraRiver_0005"];
pub const FIELD_ARRIVAL_EVENTS: [&str; 3] = ["Dm_HrlField_0000", "Dm_HrlField_0005", "Dm_HrlField_0010"];
pub const ESCAPE_FLOW: &str = "Event/EventFlow/Dm_SY_BancChange_EscapeDungeon.bfevfl.zs";

/// owl_advice.start_values (dict order).
pub fn owl_start_values() -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = ADVICE_EVENTS.iter().chain(FIELD_ARRIVAL_EVENTS.iter()).map(|e| (format!("HavePlayedEvent.{e}"), true)).collect();
    v.push(("HyruleField_ArriveEntrance".into(), true));
    v.push(("UI_IsFinishChallengeMenuOpenEvent".into(), true));
    v.push(("NaviHint_Disp_FieldHint_01".into(), false));
    v
}

pub fn field_step_after_escape(raw: &[u8], steps: &Steps) -> Result<Vec<u8>> {
    const FIELD_STEP: &str = "RandoOwlFieldStep02";
    let mut f = Chart::new(raw)?;
    f.fresh(FIELD_STEP)?;
    let escape = f.ev("Event4", "action")?;
    let mut params = f.params(escape);
    if f.action_name(escape).as_deref() != Some(chart::STEP_ACTION) || params.get("StepName") != Some(&s("Step01")) {
        bail!("Unexpected Deku Tree escape request.");
    }
    params.set("StepName", s("Step02"));
    params.set("IsIgnoreCompletedChallenge", b(true));
    params.set("IsIgnoreChallengeProgressUI", b(true));
    let actor = f.actor_name(escape).unwrap();
    let nxt = f.nxt(escape);
    let request = f.action(FIELD_STEP, &actor, chart::STEP_ACTION, params, nxt)?;
    f.set_nxt(escape, Some(request))?;
    let result = f.write()?;
    let (result, guarded) = guard_requests(&result, "Goto_HyruleCastle", steps, &["Step02"], "Goto_HyruleCastle_IsAfter_Step01_Exp", true, "RandoOwlFieldStep02Guard_")?;
    if guarded.iter().map(|g| g.0.as_str()).collect::<Vec<_>>() != [FIELD_STEP] { bail!("Kaepora field step wrongly guarded."); }
    Ok(result)
}

fn skip_first_field_advice(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    for (name, scene, following) in [("Event59", "Dm_HrlField_0005", "Event217"), ("Event12", "Dm_HrlField_0010", "Event96")] {
        let old = f.ev(name, "action")?;
        if f.nxt(old).map(|n| f.name(n) != following).unwrap_or(true) { bail!("Unexpected first owl scene: {name}"); }
        let links = f.links_to(old);
        if links.is_empty() { bail!("First owl scene already bypassed: {name}"); }
        let nxt = f.nxt(old);
        let seen = f.set_bool(&format!("RandoOwlSeen{name}"), &format!("HavePlayedEvent.{scene}"), true, nxt)?;
        if links.iter().any(|l| l.1 == "fork") { bail!("Unexpected first owl scene predecessor"); }
        f.redirect(&links, seen)?;
    }
    f.write()
}
fn short_ride(raw: &[u8], lake: bool) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    f.fresh("RandoOwlRideInit")?;
    let question = f.ev("Event13", "action")?;
    let talk = f.entry("Talk").ok_or_else(|| anyhow!("owl Talk"))?;
    let near = f.entry("Near").ok_or_else(|| anyhow!("owl Near"))?;
    let first = if lake { f.ev("Event15", "action")? } else { question };
    let init = f.subflow("RandoOwlRideInit", "InitTalk", "InitTalk", Some(container(&[("Arg_Greeting", i(4)), ("Arg_Turn", i(4))])), Some(first));
    f.set_main(talk, Some(init));
    f.set_main(near, None);
    let (yes, resume, no) = if lake {
        let participate = f.ev("Event15", "action")?;
        f.set_nxt(participate, Some(question))?;
        ("Event39", "Event2", "Event40")
    } else { ("Event0", "Event24", "Event54") };
    let accept = f.ev(yes, "subflow")?;
    let r = f.find(resume).ok_or_else(|| anyhow!("owl resume"))?;
    f.set_nxt(accept, Some(r))?;
    let decline = f.ev(no, "action")?;
    f.set_nxt(decline, None)?;
    f.write()
}
fn skip_dream_advice(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    f.fresh("RandoOwlDreamReady")?;
    let entry = f.fc().entry_points.iter().position(|e| e.name == "EntryPoint0").ok_or_else(|| anyhow!("owl entry"))?;
    let wait = f.ev("Event72", "action")?;
    let reset = f.ev("Event35", "action")?;
    let ready = f.set_bool("RandoOwlDreamReady", "DreamWorld_Open", true, Some(wait))?;
    f.set_nxt(wait, Some(reset))?;
    f.set_main(entry, Some(ready));
    f.write()
}
pub fn owl_flow_fixes() -> Vec<(String, Fix)> {
    vec![("Event/EventFlow/Goto_HyruleCastle.bfevfl.zs".into(), Box::new(skip_first_field_advice) as Fix),
         ("Event/EventFlow/Npc_Kaepora_DeathMountainTrail.bfevfl.zs".into(), Box::new(|r: &[u8]| short_ride(r, false))),
         ("Event/EventFlow/Npc_Kaepora_LakeHylia.bfevfl.zs".into(), Box::new(|r: &[u8]| short_ride(r, true))),
         ("Event/EventFlow/Dm_HrlField_0080.bfevfl.zs".into(), Box::new(skip_dream_advice))]
}

// ---------------------------------------------------------------- lost_dog.py
pub const LOST_DOG_FLOW: &str = "Event/EventFlow/SubEvent_FindRichard.bfevfl.zs";
pub const LOST_DOG_MODULE: &str = "Logic/Market_Child_Prefab_f3a2.logic.module.ainb";
pub const LOST_DOG_POOL_MODULE: &str = "Logic/HrlMarket_Child_Dog_Prefab_7574.logic.module.ainb";
const CHILDHOOD: &str = "Sequence_IsChildhood";
const KAKARIKO_GATE: &str = "Npc_Hylia_Soldier_003_GateOpen";

pub fn lost_dog_quest_from_start(raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    let rows = doc.root.as_arr_mut().ok_or_else(|| anyhow!("Challenge table"))?;
    let mut found: Vec<&mut Node> = rows.iter_mut().filter(|r| r.get("__RowId").and_then(|v| v.as_str()).map(|v| v.ends_with("/SubEvent_FindRichard.game__challenge__Challenge.gyml")).unwrap_or(false)).collect();
    if found.len() != 1 || found[0].get("DependFlagName").and_then(|v| v.as_str()) != Some(KAKARIKO_GATE) { bail!("Unexpected lost dog challenge dependency (already patched?)."); }
    found[0].set("DependFlagName", Node::str(CHILDHOOD));
    Ok(byml::dump(&doc))
}
fn set_str0(node: &mut Value, v: &str) { node["Parameters"]["Inputs"]["String"][0]["Default Value"] = json!(v); }
pub fn lost_dog_map_from_start(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        for index in [7, 14] {
            if nodes[index]["Name"] != "HoldGameDataGetBoolSimple" || str0(&nodes[index]) != KAKARIKO_GATE { bail!("Unexpected lost dog map gate (already patched?)."); }
            set_str0(&mut nodes[index], CHILDHOOD);
        }
        Ok(())
    })
}
pub fn lost_dog_pool_from_start(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        if nodes[2]["Name"] != "HoldGameDataGetBoolSimple" || str0(&nodes[2]) != KAKARIKO_GATE { bail!("Unexpected lost dog spawn gate (already patched?)."); }
        set_str0(&mut nodes[2], CHILDHOOD);
        Ok(())
    })
}
pub fn lost_dog_reward_until_received(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let check = f.ev("Event50", "switch")?;
    if !params_eq(&f.params(check), &[("GameDataName", s("SubEvent_FindRichard_IsCompleted_Exp"))]) { bail!("Unexpected lost dog reward gate (already patched?)."); }
    f.set_query(check, "EventQueryIsGameDataBool")?;
    f.set_params(check, container(&[("GameDataName", s("SubEvent_FindRichard_GetHeartPiece")), ("Index", i(-1))]))?;
    f.write()
}

// ---------------------------------------------------------------- link_goron.py
pub const LINK_GORON_MODULE: &str = "Logic/GoronCity_Adult_Prefab_118a.logic.module.ainb";
pub const SCHEDULES: &str = "Pack/AIScheduleParam.pack.zs";
const READY: &str = "Component/AIScheduleParam/SageOfFire_Ready_Npc_Goron_DaruniaJr_Adult.game__component__AIScheduleParam.bgyml";
const STOP: &str = "Component/AIScheduleParam/SageOfFire_StopDaruniaJr_Npc_Goron_DaruniaJr_Adult.game__component__AIScheduleParam.bgyml";
pub const SAGE_OF_FIRE_FLOW: &str = "Event/EventFlow/SageOfFire.bfevfl.zs";
const FIRE_STEPS: [&str; 12] = ["Ready", "StopDaruniaJr", "TalkDaruniaJr", "MoveStatue", "EnterCrater", "MeetSheik", "EnterTemple",
    "MeetDarunia", "GetBossKey", "MeetBoss", "DefeatBoss", "GoToWarpPoint"];

pub fn spawn_from_first_entry(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        let flags = json!({"Node Index": -1, "Default Value": true, "Flags": ["Uses Default", "Is Output"]});
        {
            let create = &nodes[0]["Parameters"]["Inputs"]["Bool"][4];
            if create["Name"] != "Logic_Create" || create["Node Index"] != 13 { bail!("Unexpected Darunia Jr. spawn gate (already patched?)."); }
        }
        update(&mut nodes[0]["Parameters"]["Inputs"]["Bool"][4], flags.clone());
        remove_first(&mut nodes[0]["Queries"], 13);
        filter_plugs(&mut nodes[0], "Logic_Create", false);
        for index in [10, 11] {
            let node = &mut nodes[index];
            if node["Parameters"]["Inputs"]["Bool"][5]["Name"] != "Logic_Delete" { bail!("Unexpected Darunia Jr. cinematic double."); }
            update(&mut node["Parameters"]["Inputs"]["Bool"][5], flags.clone());
            remove_first(&mut node["Queries"], 12);
            filter_plugs(node, "Logic_Delete", true);
        }
        Ok(())
    })
}
pub fn stunnable_before_intro(raw: &[u8]) -> Result<Vec<u8>> {
    let mut files = sarc(raw)?;
    let get = |files: &Vec<(String, Vec<u8>)>, p: &str| files.iter().position(|(n, _)| n == p).ok_or_else(|| anyhow!("missing {p}"));
    let rp = get(&files, READY)?;
    let mut ready = byml::load(&files[rp].1)?;
    let stop = byml::load(&files[get(&files, STOP)?].1)?.root;
    let default = stop.get("DefaultSchedule").cloned().ok_or_else(|| anyhow!("StopDaruniaJr schedule"))?;
    {
        let action = ready.root.get("DefaultSchedule").and_then(|d| d.get("ActionSchedule")).and_then(|a| a.idx(0)).ok_or_else(|| anyhow!("Ready schedule"))?;
        if action.get("Setting").and_then(|s| s.get("MovingAS")).and_then(|v| v.as_str()) != Some("Run_GoronRoll_02") { bail!("Unexpected Darunia Jr. rolling schedules (already patched?)."); }
    }
    ready.root.set("DefaultSchedule", default);
    files[rp].1 = byml::dump(&ready);
    Ok(build_sarc(&files, 8))
}
pub fn link_goron_keep_quest_forward(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    let e4 = f.find("Event4");
    let intro = f.action("RandoGoronIntroPlayed", "GameDataActor", "EventTriggerSetGameDataBool",
        container(&[("GameDataName", s("HavePlayedEvent.SageOfFire_CityIn")), ("Index", i(-1)), ("Value", b(true))]), e4)?;
    let start = f.action("RandoGoronIntroSpawn", "GameDataActor", "EventTriggerSetGameDataBool",
        container(&[("GameDataName", s("SageOfFire_GenerateDaruniaJr")), ("Index", i(-1)), ("Value", b(true))]), Some(intro))?;
    for (name, original) in [("SageOfFire_CityIn", "Event294"), ("SageOfFire_CityIn_CrackWall", "Event444")] {
        let entry = f.fc().entry_points.iter().position(|e| e.name == name).ok_or_else(|| anyhow!("entry {name}"))?;
        if f.main(entry).map(|e| f.name(e) != original).unwrap_or(true) { bail!("Unexpected Darunia Jr. introduction entry: {name}"); }
        f.set_main(entry, Some(start));
    }
    let mut raw = f.write()?;
    let steps = steps_of("SageOfFire", &FIRE_STEPS);
    for (index, step) in FIRE_STEPS[1..4].iter().enumerate() {
        let (r, g) = guard_requests(&raw, "SageOfFire", &steps, &[step], &format!("SageOfFire_IsAfter_{step}_Exp"), true, &format!("RandoGoronForward_{index}_"))?;
        if g.len() != 1 { bail!("Unexpected Darunia Jr. quest requests: {step}"); }
        raw = r;
    }
    Ok(raw)
}

// ---------------------------------------------------------------- gerudo_fortress.py
const CARD: &str = "IsGet.Item_Token_Gerudo";
const RESCUED: &str = "SageOfSpirit_IsAfter_Step01_Exp";
const NOT_STARTED: &str = "SageOfSpirit_IsNotAfter_Ready_EXP";
const STEP_CHALLENGE: &str = "Work/Challenge/SageOfSpirit.game__challenge__Challenge.gyml";
pub const SPIRIT_FLOW: &str = "Event/EventFlow/SageOfSpirit.bfevfl.zs";
pub const GUARD_FLOW: &str = "Event/EventFlow/Npc_Gerudo_013.bfevfl.zs";
const MEMBERSHIP_MODULES: [&str; 13] = ["GerudoFortress_Common_178b", "GerudoFortress_Common_1d80", "GerudoFortress_Common_58a8",
    "GerudoFortress_Common_Level_CarpenterSet_01_e139", "GerudoFortress_Common_Level_CarpenterSet_02_9477",
    "GerudoFortress_Common_Level_CarpenterSet_03_c7f2", "GerudoFortress_Common_Level_CarpenterSet_04_e9a4",
    "GerudoFortress_Level_Exterior_01_a401", "GerudoFortress_Level_Room_02_5d06", "GerudoFortress_Level_Room_05_ee1c",
    "GerudoFortress_Level_Room_06_1561", "GerudoFortress_Level_Room_06_ade9", "MiniGame_HorsebackArchery_8380"];
const SCHEDULE_IDS: [&str; 14] = ["003_Adult", "004", "006", "007", "009", "010", "011", "012", "013", "014", "015", "016", "017", "018"];
const GUARD_IDS: [&str; 22] = ["001", "002", "002_Adult", "003_Adult", "004", "005", "006", "007", "008", "009", "010", "011", "012",
    "013", "014", "015", "016", "017", "018", "020", "FortressGuard", "GEN_SecurityGuard"];

fn membership_schedule(raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    let mut changed = 0;
    if let Some(list) = doc.root.get_mut("ConditionalSchedule").and_then(|v| v.as_arr_mut()) {
        for sch in list.iter_mut() {
            if sch.get("ConditionFlag").and_then(|v| v.as_str()) == Some(RESCUED) { sch.set("ConditionFlag", Node::str(CARD)); changed += 1; }
        }
    }
    if changed != 1 { bail!("Unexpected Gerudo membership schedule (already patched?)."); }
    Ok(byml::dump(&doc))
}
fn archery_schedule_pack(raw: &[u8]) -> Result<Vec<u8>> {
    let mut files = sarc(raw)?;
    let path = "Component/AIScheduleParam/Minigame_HorsebackArchery_Ready_Npc_Gerudo_008.game__component__AIScheduleParam.bgyml";
    let p = files.iter().position(|(n, _)| n == path).ok_or_else(|| anyhow!("archery schedule"))?;
    files[p].1 = membership_schedule(&files[p].1)?;
    Ok(build_sarc(&files, 8))
}
fn last_part(v: &str) -> &str { v.rsplit('?').next().unwrap_or(v) }
fn guard_pack(raw: &[u8]) -> Result<Vec<u8>> {
    let mut files = sarc(raw)?;
    let base = "GameParameter/SecurityGuardParam/Npc_Gerudo_W_Normal_SecurityGuard.game__npc__SecurityGuardParam.bgyml";
    let reference = format!("Work/GameData/Entity/{CARD}.gmdentity.json?{CARD}");
    let has_base = files.iter().any(|(n, _)| n == base);
    if let Some(p) = files.iter().position(|(n, _)| n == base) {
        let mut doc = byml::load(&files[p].1)?;
        let alert = doc.root.get_mut("AlertMode").ok_or_else(|| anyhow!("AlertMode"))?;
        if last_part(alert.get("FoundPlayerWhenSmallHitGDName").and_then(|v| v.as_str()).unwrap_or("")) != RESCUED { bail!("Unexpected Gerudo guard card condition (already patched?)."); }
        alert.set("FoundPlayerWhenSmallHitGDName", Node::str(&reference));
        files[p].1 = byml::dump(&doc);
    }
    let mut changed = 0;
    let mut names: Vec<String> = files.iter().map(|(n, _)| n.clone()).collect();
    names.sort();
    for name in names {
        let p = files.iter().position(|(n, _)| *n == name).unwrap();
        if !name.contains("/InterestReceiveParam/") || !crate::patching::qol_patches::contains_bytes(&files[p].1, NOT_STARTED.as_bytes()) { continue; }
        let mut doc = byml::load(&files[p].1)?;
        let mut count = 0;
        for entry in doc.root.get_mut("StrongInterests").and_then(|v| v.as_arr_mut()).ok_or_else(|| anyhow!("StrongInterests"))? {
            if entry.get("ExcludeConditionGdName").and_then(|v| v.as_str()).map(|v| last_part(v) == NOT_STARTED).unwrap_or(false) {
                entry.set("ExcludeConditionGdName", Node::str(&reference));
                count += 1;
            }
        }
        if count != 11 { bail!("Unexpected Gerudo guard interests."); }
        files[p].1 = byml::dump(&doc);
        changed += count;
    }
    if !has_base && changed == 0 { bail!("Unexpected Gerudo guard pack (already patched?)."); }
    Ok(build_sarc(&files, 8))
}

fn strings_of(node: &Value) -> Vec<(String, Value)> {
    node.get("Parameters").and_then(|p| p.get("Inputs")).and_then(|i| i.get("String")).and_then(|s| s.as_array())
        .map(|a| a.iter().map(|p| (p["Name"].as_str().unwrap_or("").to_string(), p["Default Value"].clone())).collect()).unwrap_or_default()
}
fn strings_eq(node: &Value, want: &[(&str, &str)]) -> bool {
    let mut got: std::collections::BTreeMap<String, Value> = std::collections::BTreeMap::new();
    for (k, v) in strings_of(node) { got.insert(k, v); }
    got.len() == want.len() && want.iter().all(|(k, v)| got.get(*k) == Some(&json!(v)))
}

pub fn membership_module(raw: &[u8]) -> Result<Vec<u8>> {
    edit_ainb(raw, |nodes| {
        let targets: Vec<usize> = (0..nodes.len()).filter(|&n| {
            let node = &nodes[n];
            (node["Name"] == "HoldChallengeCurrentStepCheckOrder" && strings_eq(node, &[("ChallengeName", STEP_CHALLENGE), ("ChallengeStepName", "Step01")]))
                || (node["Name"] == "HoldGameDataGetBoolExpSimple" && strings_eq(node, &[("GameDataNameBoolExp", RESCUED)]))
        }).map(|n| nodes[n]["Node Index"].as_i64().unwrap() as usize).collect();
        if targets.is_empty() { bail!("Unexpected Gerudo membership module (already patched?)."); }
        for index in targets {
            let steps = nodes[index]["Name"] == "HoldChallengeCurrentStepCheckOrder";
            // (node position, input kind, entry index, source index or None)
            let mut negated: Vec<(usize, String, usize, Option<usize>)> = Vec::new();
            for (np, node) in nodes.iter().enumerate() {
                let Some(inputs) = node.get("Parameters").and_then(|p| p.get("Inputs")).and_then(|i| i.as_object()) else { continue };
                for (kind, entries) in inputs {
                    for (ei, entry) in entries.as_array().map(|a| a.as_slice()).unwrap_or(&[]).iter().enumerate() {
                        let multi = entry.get("Sources").and_then(|s| s.as_array()).filter(|a| !a.is_empty());
                        let list: Vec<(Option<usize>, &Value)> = match multi { Some(a) => a.iter().enumerate().map(|(i, s)| (Some(i), s)).collect(), None => vec![(None, entry)] };
                        for (si, src) in list {
                            if src.get("Node Index").and_then(|v| v.as_i64()) == Some(index as i64)
                                && steps && matches!(src.get("Output Index").and_then(|v| v.as_i64()), Some(1) | Some(2)) {
                                negated.push((np, kind.clone(), ei, si));
                            }
                        }
                    }
                }
            }
            nodes[index]["Name"] = json!("HoldGameDataGetBoolSimple");
            nodes[index]["Parameters"] = ainb_flag(CARD);
            if negated.is_empty() { continue; }
            let inverse = nodes.len();
            let parent = uuid::Uuid::parse_str(nodes[index]["GUID"].as_str().unwrap_or(""))?;
            let guid = crate::patching::item_build::uuid5(&parent, &format!("fortress-card-{inverse}"));
            nodes.push(json!({"Node Type": "UserDefined", "Node Index": inverse, "Name": "OperateOR", "GUID": guid,
                "Flags": ["Is Query"], "Queries": [index], "Attachments": [], "Properties": {},
                "Parameters": {"Inputs": {"Bool": [
                    {"Name": "BoolMulti", "Default Value": false, "Sources": [{"Node Index": index, "Output Index": 0, "Flags": []}]},
                    {"Name": "UpdateOnce", "Default Value": false, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default", "Is Output"]}]},
                    "Outputs": {"Bool": [{"Name": "False", "Is Output": true}, {"Name": "True", "Is Output": false}]}},
                "XLink Actions": [], "Plugs": {"Generic": [{"Node Index": index, "Name": "BoolMulti"}]}}));
            let mut owners: Vec<usize> = Vec::new();
            for (np, kind, ei, si) in &negated {
                let entry = &mut nodes[*np]["Parameters"]["Inputs"][kind.as_str()][*ei];
                let src = match si { Some(si) => &mut entry["Sources"][*si], None => entry };
                src["Node Index"] = json!(inverse);
                src["Output Index"] = json!(0);
                if !owners.contains(np) { owners.push(*np); }
            }
            for np in owners {
                let node = &mut nodes[np];
                let q: Vec<Value> = node["Queries"].as_array().map(|a| a.iter().map(|x| if x.as_i64() == Some(index as i64) { json!(inverse) } else { x.clone() }).collect()).unwrap_or_default();
                node["Queries"] = Value::Array(q);
                let plugs = node.get("Plugs").cloned().unwrap_or(json!({}));
                let mut out = serde_json::Map::new();
                for (kind, list) in plugs.as_object().cloned().unwrap_or_default() {
                    let l: Vec<Value> = list.as_array().map(|a| a.iter().map(|p| {
                        if p["Node Index"].as_i64() == Some(index as i64) { let mut p = p.clone(); p["Node Index"] = json!(inverse); p } else { p.clone() }
                    }).collect()).unwrap_or_default();
                    out.insert(kind, Value::Array(l));
                }
                node["Plugs"] = Value::Object(out);
            }
        }
        Ok(())
    })
}

/// gerudo_fortress.resource_fixes: (path, compressed?, fix).
pub fn gerudo_resource_fixes() -> Vec<(String, Fix)> {
    let mut out: Vec<(String, Fix)> = Vec::new();
    for id in SCHEDULE_IDS { out.push((format!("Component/AIScheduleParam/Npc_Gerudo_{id}.game__component__AIScheduleParam.bgyml"), Box::new(membership_schedule))); }
    out.push((SCHEDULES.into(), Box::new(archery_schedule_pack)));
    for id in GUARD_IDS { out.push((format!("Pack/Actor/Npc_Gerudo_{id}.pack.zs"), Box::new(guard_pack))); }
    for m in MEMBERSHIP_MODULES { out.push((format!("Logic/{m}.logic.module.ainb"), Box::new(membership_module))); }
    out
}

fn compound_programs() -> Vec<(&'static str, Vec<Vec<u64>>, Vec<Vec<u64>>)> {
    let (r, c) = (chart::m(RESCUED), chart::m(CARD));
    vec![("GerudoFortress_GoToPrison_AND_Step01_Exp", vec![vec![0, 1034948124], vec![10, r], vec![5], vec![3]], vec![vec![0, 1034948124], vec![0, c], vec![5], vec![3]]),
         ("GerudoFortress_Npc_Gerudo_018_LookPrison_After_Step01", vec![vec![0, 1816465633], vec![10, r], vec![3]], vec![vec![0, 1816465633], vec![0, c], vec![3]])]
}
pub fn membership_expressions(raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    if !chart::hashes(&doc, "Bool").contains(&chart::m(CARD)) { bail!("Gerudo Membership Card flag missing."); }
    for (name, original, patched) in compound_programs() { chart::set_program(&mut doc, name, Some(&original), &patched)?; }
    Ok(byml::dump(&doc))
}
pub fn membership_flow(raw: &[u8], names: &[&str]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    for name in names {
        let e = f.ev(name, "switch")?;
        if !params_eq(&f.params(e), &[("GameDataName", s(RESCUED))]) || f.query_name(e).as_deref() != Some("EventQueryIsGameDataBoolExp") {
            bail!("Unexpected Gerudo membership dialogue: {name}");
        }
        f.set_query(e, "EventQueryIsGameDataBool")?;
        f.set_params(e, container(&[("GameDataName", s(CARD)), ("Index", i(-1))]))?;
    }
    f.write()
}

// ---------------------------------------------------------------- shop_bottles.py
pub const DISPLAY_SHOP_FLOW: &str = "Event/EventFlow/DisplayShop.bfevfl.zs";
pub fn patch_display_shop(raw: &[u8]) -> Result<Vec<u8>> {
    let mut f = Chart::new(raw)?;
    for (name, plain_name, contents_name) in [("Event318", "Event310", "Event325"), ("Event27", "Event77", "Event47")] {
        let switch = f.ev(name, "switch")?;
        let contents = f.case(switch, 5).ok_or_else(|| anyhow!("Unexpected bottle branch in the shop flow: {name}"))?;
        let plain = f.find(plain_name).ok_or_else(|| anyhow!("plain branch"))?;
        if f.name(contents) != contents_name { bail!("Unexpected bottle branch in the shop flow: {name}"); }
        let mut following = contents;
        for actor in ["Item_Bottle", "Item_Bottle_Letter", "Item_Bottle_Milk"].iter().rev() {
            following = f.switch(&format!("RandoFullBottle_{name}_{actor}"), "EventQueryIsGameDataString64",
                container(&[("GameDataName", s("Shop_SelectItemName")), ("Index", i(-1)), ("Value", s(actor))]), Some(plain), Some(following))?;
        }
        f.set_case(switch, 5, following)?;
    }
    f.write()
}

#[allow(dead_code)]
fn _unused(_: CValue, _: EventData) { let _ = murmur3; }
