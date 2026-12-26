//! The comfort options on small flows made here: the game's own files are only on the player's PC
//! (`--dev comfort` runs the same patches on them).
use super::{auto_skip, free_calls, gossip_hints as gh};
use crate::evfl::{parse_flow, CValue, Container, EntryPoint, EventData, EventFlow, Flowchart};
use crate::patching::flowedit::{b, container, ensure_actor, event, gamedata_actor_params, i, param_str, push_action, push_subflow, push_switch, s, subflow_of};
use serde_json::json;
use std::collections::HashMap;

fn actor(fc: &mut Flowchart, name: &str) -> usize { ensure_actor(fc, name, gamedata_actor_params()) }
fn start(name: &str, main: usize) -> EntryPoint { EntryPoint { name: name.into(), main_event: Some(main), variable_defs: vec![], sub_flow_event_indices: vec![] } }
fn write(name: &str, mut fc: Flowchart) -> Vec<u8> {
    fc.name = name.into();
    EventFlow { name: name.into(), version: crate::evfl::V3, flowchart: Some(fc), has_timeline: false }.write().unwrap()
}

/// What the game's data would answer, and what the flow did.
#[derive(Default)]
struct Game { flags: HashMap<String, bool>, nums: HashMap<String, f64>, area: u32, said: Vec<String> }

fn play(raw: &[u8], entry: &str, game: &mut Game) {
    let flow = parse_flow(raw).unwrap();
    let fc = flow.chart();
    let mut at = fc.entry_points.iter().find(|e| e.name == entry).unwrap().main_event;
    let mut steps = 0;
    while let Some(e) = at {
        steps += 1;
        assert!(steps < 5000, "the flow never ends");
        let p = fc.events[e].params().cloned().unwrap_or_default();
        let name = match p.get("GameDataName") { Some(CValue::Str(x)) => x.clone(), _ => String::new() };
        let num = |v: Option<&CValue>| match v { Some(CValue::Int(x)) => *x as f64, Some(CValue::Float(x)) => *x as f64, _ => 0.0 };
        if let Some((_, _, q)) = fc.query_name(e) {
            let case = match q {
                "EventQueryIsGameDataBool" | "EventQueryIsGameDataBoolExp" => !*game.flags.get(&name).unwrap_or(&false) as u32,
                "EventQueryIsGameDataInt" | "EventQueryIsGameDataFloat" => {
                    let (have, want) = (*game.nums.get(&name).unwrap_or(&0.0), num(p.get("Value")));
                    if have < want { 0 } else if have == want { 1 } else { 2 }
                }
                "EventQueryCheckContactAreaCanCallPierre" => game.area,
                "EventQueryPlayerIsEquipArmor" => 1,
                other => panic!("{other}"),
            };
            at = fc.events[e].case(case);
            continue;
        }
        match fc.action_name(e).map(|x| x.2) {
            Some("EventTalk") => if let Some(CValue::Str(m)) = p.get("MessageId") { game.said.push(m.rsplit(':').next().unwrap().into()); },
            Some("EventTriggerSetGameDataInt" | "EventTriggerSetGameDataFloat") => { game.nums.insert(name, num(p.get("Value"))); }
            Some("EventTransition") => if let Some(CValue::Str(m)) = p.get("EventName") { game.said.push(m.clone()); },
            Some(_) => {}
            None => if let Some((_, x)) = subflow_of(fc, e) { game.said.push(x.into()); },
        }
        at = fc.events[e].nxt();
    }
}

fn plan() -> serde_json::Value {
    let row = |id: &str, loc: &str, item: &str, actor: &str, sphere: i64| json!({"id": id, "location": loc, "item": item, "actor": actor, "source": "chest", "sphere": sphere});
    json!({
        "spoiler": [row("K#1", "KF Kokiri Sword Chest", "Kokiri Sword", "Item_Sword_Kokiri", 0), row("D#2", "Deku Tree Compass Chest", "Piece of Heart", "Obj_Heart_Piece", 1),
            row("F#3", "Forest Temple Bow Chest", "Bow", "Item_Prog_Bow_1", 2), row("W#4", "Water Temple Longshot Chest", "Bow", "Item_Prog_Bow_2", 3),
            row("Z#5", "Not needed", "Lens of Truth", "Item_Lens", 1)],
        "checks": [{"id": "K#1", "region": "Kokiri Forest", "name": "KF Kokiri Sword Chest", "zone": "KokiriForest"}, {"id": "F#3", "region": "Forest Temple", "name": "Forest Temple Bow Chest", "zone": "ForestTemple"}],
        "playthrough": [{"sphere": 0, "items": ["KF Kokiri Sword Chest : Kokiri Sword"]}, {"sphere": 1, "items": ["Deku Tree Compass Chest : Piece of Heart"]},
            {"sphere": 2, "items": ["Forest Temple Bow Chest : Bow"]}, {"sphere": 3, "items": ["Water Temple Longshot Chest : Bow"]}],
        "matches": {"K#1": {"tracking_flag": "RandoCheck.1"}, "F#3": {"tracking_flag": "RandoCheck.3"}, "W#4": {"tracking_flag": "RandoCheck.4"}},
        "progressive": {"tokens": {"F#3": "Item_Prog_Bow_1", "W#4": "Item_Prog_Bow_2"}}
    })
}
fn options() -> serde_json::Map<String, serde_json::Value> { crate::logic::rando_options::preset("ap_defaults") }

/// Same steps as OotrR's own test: no filler, no second quiver, spheres in order.
#[test]
fn hints_follow_the_seed() {
    let steps = gh::plan_steps(&plan(), &options(), true, None);
    let items: Vec<&str> = steps.iter().map(|s| s.done.1.as_str()).filter(|f| f.starts_with("RandoCheck")).collect();
    assert_eq!(items, ["RandoCheck.1", "RandoCheck.3"]);
    let bow = steps.iter().find(|s| s.done.1 == "RandoCheck.3").unwrap();
    assert_eq!(bow.satisfied, ["IsGet.Weapon_Range_Bow"]);
    let at = |f: &str| steps.iter().position(|s| s.done.1 == f).unwrap_or_else(|| panic!("{f}"));
    assert!(at("RandoCheck.1") < at("Goto_HyruleCastle_IsCompleted_Exp") && at("Goto_HyruleCastle_IsCompleted_Exp") < at("RandoCheck.3"));
    for t in ["Forest", "Fire", "Water", "Shadow", "Spirit", "Light"] { at(&format!("InsideGanonCastle_Dungeon_BarrierRemove_{t}")); }
    // Archipelago: only this player's own progression found here, whatever the playthrough.
    let patch = json!({"placements": {"K#1": {"own": true, "progression": true}, "F#3": {"own": false, "progression": true}, "Z#5": {"own": true, "progression": false}}});
    let steps = gh::plan_steps(&plan(), &options(), true, Some(&patch));
    assert_eq!(steps.iter().filter(|s| s.done.1.starts_with("RandoCheck")).count(), 1);
}

#[test]
fn a_stone_speaks_after_the_time_set() {
    let steps = gh::plan_steps(&plan(), &options(), true, None);
    let mut fc = Flowchart::default();
    for x in ["Npc_EventStarter", "Player_Event", "GameDataActor"] { actor(&mut fc, x); }
    let a = actor(&mut fc, "EventSystemActor");
    let rumor = push_action(&mut fc, "Event90", a, "EventWait", Some(Container::default()), None);
    let init = push_action(&mut fc, "Event6", a, "EventWait", Some(Container::default()), Some(rumor));
    fc.entry_points.push(start("Talk", init));
    let raw = write("GossipStone", fc);
    let sword = steps.iter().position(|s| s.done.1 == "RandoCheck.1").unwrap() + 1;
    for stages in 1..=3u32 {
        let flow = gh::patch_flow(&raw, &steps, gh::Config { stages, minutes: 30 }).unwrap();
        let mut g = Game::default();
        let mut talk = |g: &mut Game, minutes: f64| {
            *g.nums.entry("RandoHint.StallTicks".into()).or_default() += minutes * 1800.0;
            g.said.clear();
            play(&flow, "Talk", g);
            g.said.join(",")
        };
        assert_eq!(talk(&mut g, 29.0), "RandoHint_NotYet");
        assert_eq!(talk(&mut g, 1.0), format!("RandoHint_S{sword}_1"));
        assert_eq!(talk(&mut g, 14.0), format!("RandoHint_S{sword}_1"));
        assert_eq!(talk(&mut g, 1.0), format!("RandoHint_S{sword}_{}", stages.min(2)));
        assert_eq!(talk(&mut g, 15.0), format!("RandoHint_S{sword}_{}", stages.min(3)));
        // The sword found: another step, its own 30 minutes.
        g.flags.insert("RandoCheck.1".into(), true);
        g.nums.insert("RandoHint.StallTicks".into(), 0.0);
        assert_eq!(talk(&mut g, 5.0), "RandoHint_NotYet");
        // A bow already owned from elsewhere is never told.
        g.flags.insert("Goto_HyruleCastle_IsCompleted_Exp".into(), true);
        g.flags.insert("IsGet.Weapon_Range_Bow".into(), true);
        assert_eq!(talk(&mut g, 90.0), "RandoHint_AllClear");
        assert!(gh::patch_flow(&flow, &steps, gh::Config { stages, minutes: 30 }).is_err(), "applied twice");
    }
}

#[test]
fn the_ocarina_calls_pierre_where_he_can_stand() {
    let mut fc = Flowchart::default();
    let (g, e) = (actor(&mut fc, "GameSystemActor"), actor(&mut fc, "EventSystemActor"));
    let free = crate::patching::flowedit::push_subflow(&mut fc, "Event0", "", "PlayOcarinaFree", None, None);
    let mut cases = vec![(0, free)];
    for (n, (name, _)) in free_calls::SPOTS.iter().enumerate() {
        cases.push((n as u32 + 1, push_action(&mut fc, &format!("Spot{n}"), e, "EventTransition", Some(container(&[("EventName", s(name))])), None)));
    }
    push_switch(&mut fc, "Event109", g, "EventQueryCheckContactAreaCanCallPierre", None, cases[1..].to_vec());
    fc.entry_points.push(start("EntryPoint0", free));
    let out = free_calls::free_scarecrow(&write("Dm_SY_Ocarina", fc)).unwrap();
    let mut game = Game::default();
    play(&out, "EntryPoint0", &mut game);
    for (n, (name, flag)) in free_calls::SPOTS.iter().enumerate() {
        game.area = n as u32 + 1;
        play(&out, "EntryPoint0", &mut game);
        assert_eq!(game.said.last().unwrap(), name);
        game.flags.insert(flag.to_string(), true);
        play(&out, "EntryPoint0", &mut game);
        assert_eq!(game.said.last().unwrap(), "PlayOcarinaFree");
    }
    assert_eq!(game.said[0], "PlayOcarinaFree");
    assert!(free_calls::free_scarecrow(&out).is_err(), "applied twice");
}

#[test]
fn eponas_song_is_enough() {
    let mut fc = Flowchart::default();
    let (g, pl) = (actor(&mut fc, "GameSystemActor"), actor(&mut fc, "Player_Event"));
    let act = |fc: &mut Flowchart, n: &str, a: &str| push_action(fc, n, g, a, Some(Container::default()), None);
    let (e8, e11, e23) = (act(&mut fc, "Event8", "Call"), act(&mut fc, "Event11", "EventTriggerStartToPrepareForCallOwnedHorse"), act(&mut fc, "Event23", "Nothing"));
    let e9 = push_switch(&mut fc, "Event9", pl, "EventQueryCheckPlayerState", Some(container(&[("State", i(3))])), vec![(0, e8), (1, e23)]);
    fc.events[e8].set_nxt(Some(e11));
    let e5 = push_switch(&mut fc, "Event5", g, "EventQueryIsCurrentSceneEnableRide", None, vec![(0, e9), (1, e23)]);
    let e1 = push_switch(&mut fc, "Event1", g, "EventQueryHasOwnedHorse", None, vec![(0, e5), (1, e23)]);
    fc.entry_points.push(start("EponaSong", e1));
    let raw = write("Dm_SY_Ocarina_EponaSong", fc);
    let out = parse_flow(&free_calls::song_owns_epona(&raw).unwrap()).unwrap();
    let fc = out.chart();
    let at = |n: &str| event(fc, n).unwrap();
    assert_eq!(fc.events[at("Event1")].case(0), Some(at("Event5")), "a horse already owned: unchanged");
    let ride = fc.events[at("Event1")].case(1).unwrap();
    assert_eq!(fc.events[ride].case(1), Some(at("Event23")), "no riding here: unchanged");
    let here = fc.events[ride].case(0).unwrap();
    assert_eq!((fc.events[here].case(1), fc.events[here].params()), (Some(at("Event23")), fc.events[at("Event9")].params()));
    let own = fc.events[here].case(0).unwrap();
    assert_eq!(fc.events[fc.events[own].nxt().unwrap()].nxt(), Some(at("Event5")));
    free_calls::own_flow(&raw).unwrap();
}

#[test]
fn scenes_pass_by_themselves() {
    let mut fc = Flowchart::default();
    let (e, n) = (actor(&mut fc, "EventSystemActor"), actor(&mut fc, "Npc_Test"));
    let give = push_action(&mut fc, "Event3", n, "EventGiveItem", Some(container(&[("Item", s("Sword"))])), None);
    let ask = push_action(&mut fc, "Event2", n, "EventTalk", Some(container(&[("ChoiceNumber", i(2)), ("MessageId", s("a:b"))])), Some(give));
    let line = push_action(&mut fc, "Event1", n, "EventTalk", Some(container(&[("ChoiceNumber", i(0)), ("MessageId", s("a:c"))])), Some(ask));
    let scene = push_action(&mut fc, "Event0", e, "EventTransition", Some(container(&[("EventName", s("Dm_Test_0010")), ("FadeInTypeEventEnd", i(1)), ("IsWaitEnd", b(true))])), Some(line));
    fc.entry_points.push(start("Dm_Test_0000", scene));
    let raw = write("Dm_Test_0000", fc);
    let scenes = ["Dm_Test_0010".to_string()].into();
    let (out, count) = auto_skip::patch_flow("Dm_Test_0000", &raw, &scenes, &Default::default()).unwrap().unwrap();
    assert_eq!((count.scenes, count.lines), (1, 1));
    let mut g = Game::default();
    play(&out, "Dm_Test_0000", &mut g);
    assert_eq!(g.said, ["b"], "the question stays, the scene and the line pass");
    let flow = parse_flow(&out).unwrap();
    assert_eq!(flow.chart().action_name(event(flow.chart(), "Event3").unwrap()).unwrap().2, "EventGiveItem");
    // Ganon's end and the player's own ocarina are never touched.
    for name in ["Dm_Ending_0000", "Dm_SY_Ocarina", "Npc_Test"] { assert!(auto_skip::patch_flow(name, &raw, &Default::default(), &Default::default()).unwrap().is_none(), "{name}"); }
}

#[test]
fn comfort_is_off_unless_asked() {
    use crate::randomizer::new_seed::{custom_settings, Extras};
    use crate::randomizer::randomizer_core::Settings;
    let o = options();
    let plain = custom_settings(&o, "test", Extras::default()).unwrap();
    let d = plain.to_dict().unwrap();
    for k in ["free_epona", "free_scarecrow", "auto_skip_cutscenes", "gossip_hints", "gossip_minutes"] { assert!(!d.contains_key(k), "{k}"); }
    let x = Extras { epona: true, scarecrow: true, auto_skip: true, gossip: 2, gossip_minutes: 45, ..Default::default() };
    let on = custom_settings(&o, "test", x).unwrap();
    let back = Settings::from_dict(&serde_json::Value::Object(on.to_dict().unwrap())).unwrap();
    assert!(back.free_epona && back.free_scarecrow && back.auto_skip_cutscenes);
    assert_eq!((back.gossip_hints, back.gossip_minutes), (2, 45));
    let mut y = Extras::default();
    y.read_comfort(&x.comfort_json());
    assert!(y.epona && y.scarecrow && y.auto_skip && y.gossip == 2 && y.gossip_minutes == 45);
    y.read_comfort(&serde_json::Value::Null);
    assert!(!y.epona && !y.scarecrow && !y.auto_skip && y.gossip == 0, "an older code");
}

/// The game's global sequence, cut down to the three nodes the patch copies.
#[test]
fn the_sequence_counts_and_forgets() {
    let node = |n: usize, kind: &str, name: &str, flags: serde_json::Value, plugs: serde_json::Value| json!({"Node Type": kind, "Node Index": n, "Name": name,
        "GUID": format!("0a9a9d00-0000-4000-9000-{n:012x}"), "Flags": flags, "Queries": [], "Attachments": [], "Properties": {}, "Parameters": {"Inputs": {}, "Outputs": {}}, "XLink Actions": [], "Plugs": plugs});
    let child = |n: usize, name: &str| json!({"Node Index": n, "Name": name});
    let doc = json!({"Version": 0x408, "Filename": "MainUpdate.module", "Category": "Sequence", "Blackboard ID": 0, "Parent Blackboard ID": 0,
        "Commands": [{"Name": "Root", "GUID": "0a9a9d00-0000-4000-9000-00000000ffff", "Root Node Index": 0}],
        "Nodes": [node(0, "Element_Simultaneous", "", json!(["Is Root Node"]), json!({"Child": [child(2, "")]})),
            node(1, "UserDefined", "SeqExecuteGenericDummyAction", json!([]), json!({})),
            node(2, "Element_BoolSelector", "", json!([]), json!({"Child": [child(1, "True"), child(1, "False")]}))],
        "Blackboard": {}, "Expressions": {}, "Replacement Table": [], "Modules": [], "Unknown Section 0x58": {}, "Has Section 0x6C": true});
    let raw = crate::ainb::dict_to_binary(&doc).unwrap();
    let steps = gh::plan_steps(&plan(), &options(), true, None);
    let out = crate::ainb::load_dict(&gh::patch_main_update(&raw, &steps).unwrap()).unwrap();
    let nodes = out["Nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 3 + 5 + 1 + 9 * steps.len());
    let count = |name: &str| nodes.iter().filter(|n| n["Name"] == name).count();
    assert_eq!(count("SeqExecuteAddNonStructGameDataFloat"), 1);
    assert_eq!(count("SeqOneShotSetNonStructGameDataFloat"), steps.len());
    for (n, node) in nodes.iter().enumerate() {
        assert_eq!(node["Node Index"], n);
        for c in node["Plugs"]["Child"].as_array().into_iter().flatten() { assert!((c["Node Index"].as_u64().unwrap() as usize) < nodes.len()); }
    }
}

/// The give entry already opens the get window: the item is announced once. A bare pouch action needs the added window.
#[test]
fn a_song_place_announces_its_item_once() {
    let mut fc = Flowchart::default();
    let pouch = actor(&mut fc, "PouchSystemActor");
    push_subflow(&mut fc, "Give", "GetPouchContent", "GetPouchContentByActorName", Some(container(&[("ActorName", s("Item_Melody_SunSong"))])), None);
    push_subflow(&mut fc, "Pose", "Dm_SY_GetInEvent", "GetInEvent", Some(container(&[("ActorName", s("Item_Stone_Forest"))])), None);
    push_action(&mut fc, "Bare", pouch, "EventTriggerAddOrRemovePouchContent", Some(container(&[("Actor", s("Item_Melody_SunSong"))])), None);
    let ops = json!({"text_get": [["Give", "Obj_Rupee_Blue", true], ["Pose", "Item_Melody_SunSong", true], ["Bare", "Item_Melody_SunSong", true]]});
    let out = parse_flow(&super::song_adapter::patch_flow(&write("Song", fc), &ops).unwrap()).unwrap();
    let fc = out.chart();
    for (name, item) in [("Give", "Item_Melody_SunSong"), ("Pose", "Item_Melody_SunSong")] {
        let e = event(fc, name).unwrap();
        assert_eq!(subflow_of(fc, e), Some(("GetPouchContent", "GetPouchContentByActorName")));
        assert_eq!(param_str(fc, e, "ActorName"), Some(item));
        assert_eq!(fc.events[e].nxt(), None);
    }
    let shown = fc.events[event(fc, "Bare").unwrap()].nxt().expect("a window");
    assert_eq!(subflow_of(fc, shown), Some(("GetPouchContent", "DisplayGetByActorName")));
}

/// The collector's quest ends with his second reward: the check must come at an earlier sale, whatever the count.
#[test]
fn the_big_poe_check_comes_before_the_end() {
    use super::adult_start::{patch_big_poes, poe_points};
    assert_eq!(poe_points(10), (400, 900));
    for count in 1..=10 {
        let (first, second) = poe_points(count);
        assert!(first < second && first <= 100 * (count as i32 - 1), "{count}");
    }
    const FIRST: [&str; 7] = ["Event265", "Event2", "Event21", "Event258", "Event259", "Event261", "Event262"];
    let shop = |offer: i32, end: i32| {
        let mut fc = Flowchart::default();
        let data = actor(&mut fc, "GameDataActor");
        for (name, value) in FIRST.iter().map(|n| (*n, if *n == "Event265" { offer } else { 400 })).chain([("Event70", end)]) {
            push_switch(&mut fc, name, data, "EventQueryIsGameDataInt", Some(container(&[("GameDataName", s("GhostShop_CouponNum")), ("Index", i(-1)), ("Value", i(value))])), vec![]);
        }
        write("Shop", fc)
    };
    let values = |raw: &[u8]| {
        let out = parse_flow(raw).unwrap();
        let fc = out.chart();
        FIRST.iter().chain(&["Event70"]).map(|n| fc.events[event(fc, n).unwrap()].params().unwrap().get("Value").cloned().unwrap()).collect::<Vec<_>>()
    };
    let expected = |first: i32, end: i32| { let mut v = vec![i(first); 7]; v.push(i(end)); v };
    assert_eq!(values(&patch_big_poes(&shop(400, 900), 1).unwrap()), expected(0, 100));
    // The flow of a seed made before 1.3.0, then the same once more.
    let old = patch_big_poes(&shop(100, 200), 3).unwrap();
    assert_eq!(values(&old), expected(200, 300));
    assert_eq!(patch_big_poes(&old, 3).unwrap(), old);
    assert_eq!(values(&patch_big_poes(&shop(400, 900), 7).unwrap()), expected(400, 600));
}
