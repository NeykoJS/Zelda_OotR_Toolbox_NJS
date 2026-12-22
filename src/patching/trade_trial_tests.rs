//! Shuffled child trade and medallion locked trials, on small files made here: the game's own are
//! only on the player's PC.
use super::{ganon_trials as gt, late_fixes, story};
use crate::evfl::{parse_flow, CValue, Container, EntryPoint, EventFlow, Flowchart};
use crate::formats::byml::{self, Document, Node};
use crate::patching::flowedit::{b, container, ensure_actor, gamedata_actor_params, i, push_action, push_switch, s, subflow_of};
use std::collections::HashMap;

fn map(pairs: &[(&str, Node)]) -> Node { Node::Map(pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()) }
fn write(name: &str, mut fc: Flowchart) -> Vec<u8> {
    fc.name = name.into();
    EventFlow { name: name.into(), version: crate::evfl::V3, flowchart: Some(fc), has_timeline: false }.write().unwrap()
}
fn entry(name: &str, main: usize) -> EntryPoint { EntryPoint { name: name.into(), main_event: Some(main), variable_defs: vec![], sub_flow_event_indices: vec![] } }
fn switch_flag(fc: &Flowchart, e: usize) -> String { match fc.events[e].params().unwrap().get("GameDataName") { Some(CValue::Str(x)) => x.clone(), _ => String::new() } }

#[test]
fn trial_doors_wait_for_their_medallion() {
    let door = |hash: u64| map(&[("Dynamic", map(&[("Other", Node::str("x"))])), ("Gyaml", Node::str("Obj_InsideGanonCastle_SwitchShutter_A_01")), ("Hash", Node::U64(hash))]);
    let mut actors = vec![door(12)];
    actors.extend(gt::DOORS.iter().map(|d| door(d.1)));
    let raw_map = byml::dump(&Document { big_endian: false, version: 7, root: map(&[("Actors", Node::Arr(actors))]) });
    let base = "Common_Dungeon_OpenShutterMoveToPlusZ";
    let row = map(&[("EntryPointName", Node::str("ToPlusZ")), ("FlowchartFileName", Node::str("Work/Event/Common_Dungeon_OpenShutterMove.evfc")), ("__RowId", Node::str(base))]);
    let rows: HashMap<String, Node> = [(base.to_string(), row)].into();
    let records = gt::door_records(&byml::root_of(&raw_map).unwrap(), &rows).unwrap();
    assert_eq!(records.len(), 6);
    assert_eq!((records[0].event.as_str(), records[0].flag.as_str(), records[0].variants[0].index), ("RandoTrialDoor_Forest", "IsGet.Item_Medal_Forest", 1));
    assert!(records.iter().all(|r| r.flow == "Event/EventFlow/Common_Dungeon_OpenShutterMove.bfevfl.zs"));
    let edited = byml::root_of(&byml::patch_strings(&raw_map, &gt::map_edits(&records)).unwrap()).unwrap();
    let actors = edited.get("Actors").unwrap().as_arr().unwrap();
    assert!(actors[0].get("Dynamic").unwrap().get("NomralEvent").is_none(), "the other doors stay as they are");
    assert_eq!(actors[6].get("Dynamic").unwrap().get("NomralEvent").unwrap().as_str(), Some("RandoTrialDoor_Light"));
    assert!(gt::door_records(&edited, &rows).is_err(), "never twice");

    let mut fc = Flowchart::default();
    let a = ensure_actor(&mut fc, "EventSystemActor", gamedata_actor_params());
    let open = push_action(&mut fc, "Event0", a, "EventWait", Some(Container::default()), None);
    fc.entry_points.push(entry("ToPlusZ", open));
    let out = gt::add_entries(&write("Common_Dungeon_OpenShutterMove", fc), &records.iter().collect::<Vec<_>>()).unwrap();
    let flow = parse_flow(&out).unwrap();
    let fc = flow.chart();
    assert_eq!(fc.entry_points.len(), 7);
    for (trial, _) in gt::DOORS {
        let e = &fc.entry_points[fc.entry_index(&format!("RandoTrialDoor_{trial}")).unwrap()];
        let check = e.main_event.unwrap();
        assert_eq!(switch_flag(fc, check), format!("IsGet.Item_Medal_{trial}"));
        assert_eq!(fc.events[check].case(1), None, "without the medallion the door stays shut");
        assert_eq!(subflow_of(fc, fc.events[check].case(0).unwrap()).unwrap().1, "ToPlusZ");
    }
}

#[test]
fn the_egg_is_never_hidden_by_the_letter() {
    let rows = |names: &[&str]| Node::Arr(names.iter().map(|n| map(&[("ActorShort", Node::str(n))])).collect());
    let slot = |btn: &str, names: &[&str]| map(&[("Actor", rows(names)), ("BtnName", Node::str(btn))]);
    let adult = ["Item_ClaimCheck", "Item_EyeDrop", "Item_EyeballFrog", "Item_Prescription", "Item_BrokenSword", "Item_PoacherSaw", "Item_OddPowder",
        "Item_OddMushroom", "Item_CojiroCucco", "Item_PocketCucco", "Item_PocketEgg"];
    let mut all = adult.to_vec();
    all.extend(["Item_ZeldaLetter", "Item_AlarmCucco", "Item_WeirdEgg"]);
    let raw = byml::dump(&Document { big_endian: false, version: 7, root: map(&[("ItemArray", Node::Arr(vec![slot("Pa_ItemIcon_23", &all), slot("Pa_ItemIcon_24", &["Pouch_Amiibo"])]))]) });
    let once = late_fixes::trade_slots(&raw).unwrap();
    let names = |raw: &[u8], n: usize| -> Vec<String> { byml::root_of(raw).unwrap().get("ItemArray").unwrap().as_arr().unwrap()[n].get("Actor").unwrap().as_arr().unwrap()
        .iter().map(|r| r.get("ActorShort").unwrap().as_str().unwrap().to_string()).collect() };
    assert_eq!(names(&once, 0), adult);
    assert_eq!(names(&once, 1), ["Item_AlarmCucco", "Item_WeirdEgg", "Item_ZeldaLetter", "Pouch_Amiibo"]);
    assert_eq!(late_fixes::trade_slots(&once).unwrap(), once);
}

#[test]
fn malon_gives_her_gift_once_whatever_the_quest() {
    let flag = "HaveTalked_Special.Goto_HyruleCastle_Goto_HyruleCastle_AfterMalonAppear_Event38";
    let mut fc = Flowchart::default();
    let a = ensure_actor(&mut fc, "GameDataActor", gamedata_actor_params());
    let mark = push_action(&mut fc, "Event76", a, "EventTriggerSetGameDataBool", Some(container(&[("GameDataName", s(flag)), ("Index", i(-1)), ("Value", b(true))])), None);
    let give = push_action(&mut fc, "Event189", a, "EventWait", Some(Container::default()), Some(mark));
    let after = push_action(&mut fc, "Event89", a, "EventWait", Some(Container::default()), None);
    let gate = push_switch(&mut fc, "Event41", a, "EventQueryIsGameDataBoolExp", Some(container(&[("GameDataName", s("Goto_HyruleCastle_IsAfter_Step02_01_Exp"))])), vec![(0, after), (1, give)]);
    fc.entry_points.push(entry("Talk", gate));
    let out = story::malon_castle_egg_once(&write("Goto_HyruleCastle", fc)).unwrap();
    let flow = parse_flow(&out).unwrap();
    let fc = flow.chart();
    let gate = fc.event_index("Event41").unwrap();
    assert_eq!(switch_flag(fc, gate), flag);
    assert_eq!(fc.query_name(gate).unwrap().2, "EventQueryIsGameDataBool");
    assert_eq!(fc.events[fc.events[gate].case(1).unwrap()].name, "Event189");
    assert!(story::malon_castle_egg_once(&out).is_err());
}
