//! Fake item traps: an item that looks real but freezes Link (patching/fake_traps.py).
use super::flowedit::*;
use super::item_build::{add_saved_flags, build_item_files, get, put, uuid5, Files, ItemSpec, NewFiles, ReadRaw, GAMEDATA};
use crate::catalog::traps::{actor_trap, is_trap_actor, model_actor, sprung_flag, trap_actor, ACTOR_PREFIX, SENSOR_ACTOR};
use crate::evfl::parse_flow;
use crate::formats::{byml::{self, Node}, msbt};
use crate::game::item_forms::{canonical_of, is_derived};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const SENSOR_TEMPLATE: &str = "SongOfTheSunSensorActor";
const TRAP_CHEST: &str = "Obj_TBox_A_04";
const PLAYER_CONTACT: &str = "Phive/ContactCollectionSensorParam/EnemyAttackReceipt.phive__ContactCollectionSensorParam.bgyml";
const CONTACT_LENDER: &str = "Enemy_BabyDodongo";
const AFFILIATION: &str = "?Component/AffiliationParam/ObjectCommon.game__component__AffiliationParam.bgyml";
const TEMPLATE_CONTACT: &str = "Phive/ContactCollectionSensorParam/HitToCharacterAndObject.phive__ContactCollectionSensorParam.bgyml";
const DEATH: &str = "?Component/DeathParam/Default.game__component__DeathParam.bgyml";
const FROZEN_ELEMENT: u64 = 2817341698;
const CREATE_SENSOR: &str = "EventTriggerRequestCreateConditionSensor";
const HOOK_PREFIX: &str = "RandoTrap";
const CHILD_PACK: &str = "Pack/Actor/Player_Child.pack.zs";
const CHILD_CONDITION: &str = "Component/ConditionParam/Player_Child.game__component__ConditionParam.bgyml";
const CHILD_CONDITION_PARENT: &str = "Work/Component/ConditionParam/Player.game__component__ConditionParam.gyml";
const ELINK: &str = "ELink2/elink2.Product.110.belnk.zs";
const MESSAGE_FILE: &str = "ActorMsg/PouchContent.msbt";
const ACTOR_INFO: &str = "RSDB/ActorInfo.Product.111.rstbl.byml.zs";
const SENSOR_RADIUS: f32 = 2.0;
const SENSOR_HALF_HEIGHT: f32 = 1.5;

fn attack_param(a: &str) -> String { format!("GameBalance/AttackParam/{a}.game__gamebalance__AttackParam.bgyml") }
fn sensor_param(a: &str) -> String { format!("Phive/RigidBodySensorParam/{a}_Atk.phive__RigidBodySensorParam.bgyml") }
fn shape_param(a: &str) -> String { format!("Phive/ShapeParam/{a}.phive__ShapeParam.bgyml") }
fn controller_set(a: &str) -> String { format!("Phive/ControllerSetParam/{a}.phive__ControllerSetParam.bgyml") }
fn elink_param(a: &str) -> String { format!("Component/ELink/{a}.engine__component__ELinkParam.bgyml") }
fn sensor_ai_path(a: &str) -> String { format!("AI/{a}.root.ainb") }
fn sensor_ai_info(a: &str) -> String { format!("AI/AIInfo/{a}.engine__actor__AIInfo.bgyml") }
const TEMPLATE_AI: &str = "AI/ConditionSensorActor.root.ainb";

fn trap_texts(language: &str) -> (&'static str, &'static str) {
    if language.ends_with("fr") { ("Dommage, c’est un piège !", "Brrr… Link est gelé !") } else { ("Too bad, it’s a trap!", "Brrr… Link is frozen!") }
}

fn pouch_name(read_raw: ReadRaw, actor: &str) -> Result<String> {
    let doc = byml::load(&read_raw(ACTOR_INFO)?)?;
    let rows = doc.root.as_arr().cloned().unwrap_or_default();
    rows.iter().find(|r| r.get("__RowId").and_then(|v| v.as_str()) == Some(actor)).and_then(|r| r.get("ActorName")).and_then(|v| v.as_str()).map(String::from)
        .ok_or_else(|| anyhow!("Item actor not found for a trap: {actor}"))
}

fn model_lender(read_raw: ReadRaw, actor: &str) -> Result<String> {
    for candidate in [actor.to_string(), pouch_name(read_raw, actor)?] {
        let Ok(raw) = read_raw(&format!("Pack/Actor/{candidate}.pack.zs")) else { continue };
        let Ok(pack) = byml::sarc(&raw) else { continue };
        if get(&pack, &format!("Component/ModelInfo/{candidate}.engine__component__ModelInfo.bgyml")).is_some() { return Ok(candidate); }
    }
    bail!("No model for a trap: {actor}")
}

fn trap_specs(read_raw: ReadRaw, traps: &[String]) -> Result<Vec<ItemSpec>> {
    let mut sorted = traps.to_vec();
    sorted.sort();
    let mut specs = vec![];
    for trap in &sorted {
        let actor = trap_actor(trap)?;
        let lender = model_actor(trap)?;
        let name = format!("{HOOK_PREFIX}_{}.event.root", &actor[ACTOR_PREFIX.len()..]);
        let mut spec = ItemSpec { actor: actor.clone(), model: model_lender(read_raw, lender)?, event_name: name.clone(), event_member: format!("AI/{name}.ainb"),
            event_ain: format!("Work/AI/Root/Event/{name}.ain"), texts: Box::new(|_| vec![]), model_info: vec![], files: vec![], components: vec![], actor_info: vec![] };
        if let Some((files, components, actor_info)) = crate::patching::progressive::actor_pose_parts(read_raw, lender)? {
            spec.files = files;
            spec.components = components;
            spec.actor_info = actor_info;
        }
        specs.push(spec);
    }
    Ok(specs)
}

fn patch_trap_messages(raw: &[u8], language: &str, names: &BTreeMap<String, String>) -> Result<Vec<u8>> {
    let mut files = byml::sarc(raw)?;
    let mut message = msbt::load(get(&files, MESSAGE_FILE).ok_or_else(|| anyhow!("Item messages missing from the archive {language}"))?)?;
    let (gm, gc) = trap_texts(language);
    for (actor, pouch) in names {
        message.add_copy(&format!("{actor}_Name"), &format!("{pouch}_Name"))?;
        let caption = if message.get(&format!("{pouch}_Caption")).is_some() { format!("{pouch}_Caption") } else { format!("{pouch}_Name") };
        message.add_copy(&format!("{actor}_Caption"), &caption)?;
        message.add(&format!("{actor}_GetMessage"), gm)?;
        message.add(&format!("{actor}_GetCaption"), gc)?;
    }
    put(&mut files, MESSAGE_FILE, msbt::dump(&message));
    Ok(byml::build_sarc(&files, 8))
}

fn renamed(n: &Node, old: &str, new: &str) -> Node {
    match n {
        Node::Str(s) => Node::Str(s.replace(old, new)),
        Node::Map(m) => Node::Map(m.iter().map(|(k, v)| (k.replace(old, new), renamed(v, old, new))).collect()),
        Node::Arr(a) => Node::Arr(a.iter().map(|v| renamed(v, old, new)).collect()),
        other => other.clone(),
    }
}

fn node(index: usize, kind: &str, name: &str, properties: Value, plugs: Value, inputs: Value, flags: &[&str]) -> Value {
    json!({"Node Type": kind, "Node Index": index, "Name": name,
        "GUID": uuid5(&uuid::Uuid::NAMESPACE_URL, &format!("oot-rando/{SENSOR_ACTOR}/{index}")),
        "Flags": flags, "Queries": [], "Attachments": [], "Properties": properties,
        "Parameters": {"Inputs": inputs, "Outputs": {}}, "XLink Actions": [], "Plugs": plugs})
}

fn counter(index: usize, frames: f64) -> Value {
    node(index, "UserDefined", "ExecuteGenericCounter", json!({
        "Int": [{"Name": "ResultBeforeFinish", "Default Value": 0, "Flags": []}, {"Name": "ResultOnFinish", "Default Value": 2, "Flags": []}],
        "Float": [{"Name": "BaseFrameTime", "Default Value": frames, "Flags": []}, {"Name": "RandomTimeMax", "Default Value": 0.0, "Flags": []}]}),
        json!({}), json!({}), &[])
}

fn sensor_ai(template_raw: &[u8]) -> Result<Vec<u8>> {
    let mut document = crate::ainb::load_dict(template_raw)?;
    let nodes = document["Nodes"].as_array().cloned().unwrap_or_default();
    if nodes.len() != 1 || nodes[0]["Name"] != "ExecuteSensorHitSetupAttack" { bail!("Unexpected condition sensor AI."); }
    let mut attack = nodes[0].clone();
    attack["Node Index"] = json!(4);
    attack["Flags"] = json!([]);
    let sequential = json!({"Int": (["BusyPolicy", "NumLoop", "PlayPolicy", "ResultPolicy"]).iter().map(|n| json!({"Name": n, "Default Value": 0, "Flags": []})).collect::<Vec<_>>(),
        "Bool": (["IsDelayJudge", "IsLoop", "IsUpdateNextInFrame"]).iter().map(|n| json!({"Name": n, "Default Value": false, "Flags": []})).collect::<Vec<_>>()});
    let simultaneous = json!({"Int": [{"Name": "EndPolicy", "Default Value": 0, "Flags": []}, {"Name": "ResultPolicy", "Default Value": 1, "Flags": []}]});
    let death = json!({"Int": [{"Name": "DeathReson", "Default Value": 5, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default"]}]});
    document["Filename"] = json!(format!("{SENSOR_ACTOR}.root"));
    document["Nodes"] = json!([
        node(0, "Element_Sequential", "", sequential, json!({"Child": ([1, 2, 5]).iter().map(|i| json!({"Node Index": i, "Name": ""})).collect::<Vec<_>>()}), json!({}), &["Is Root Node"]),
        counter(1, 30.0),
        node(2, "Element_Simultaneous", "", simultaneous, json!({"Child": ([3, 4]).iter().map(|i| json!({"Node Index": i, "Name": ""})).collect::<Vec<_>>()}), json!({}), &[]),
        counter(3, 30.0),
        attack,
        node(5, "UserDefined", "OneShotDeathRequestDeath", json!({"Bool": [{"Name": "ExecuteEveryFrame", "Default Value": false, "Flags": []}]}), json!({}), death, &[]),
    ]);
    crate::ainb::Ainb::from_dict(&document)?.to_binary()
}

fn load_doc(files: &[(String, Vec<u8>)], path: &str) -> Result<byml::Document> { byml::load(get(&files.to_vec(), path).ok_or_else(|| anyhow!("missing {path}"))?) }

fn build_sensor_pack(read_raw: ReadRaw) -> Result<Vec<u8>> {
    let template = byml::sarc(&read_raw(&format!("Pack/Actor/{SENSOR_TEMPLATE}.pack.zs"))?)?;
    let chest = byml::sarc(&read_raw(&format!("Pack/Actor/{TRAP_CHEST}.pack.zs"))?)?;
    let info_template = sensor_ai_info("ConditionSensorActor");
    for path in [attack_param(SENSOR_TEMPLATE), sensor_param(SENSOR_TEMPLATE), shape_param(SENSOR_TEMPLATE), controller_set(SENSOR_TEMPLATE),
        TEMPLATE_CONTACT.to_string(), TEMPLATE_AI.to_string(), info_template.clone()] {
        if get(&template, &path).is_none() { bail!("Unexpected Sun's Song sensor: {path}"); }
    }
    let attack = load_doc(&chest, &attack_param(TRAP_CHEST))?;
    let params = attack.root.get("AttackParams").and_then(|v| v.as_arr()).cloned().unwrap_or_default();
    let elements_ok = params.len() == 1 && params[0].get("DamageElements").and_then(|v| v.as_arr())
        .map(|a| a.len() == 1 && a[0].as_u64() == Some(FROZEN_ELEMENT)).unwrap_or(false);
    if !elements_ok { bail!("Unexpected ice trap chest attack."); }
    let lender = byml::sarc(&read_raw(&format!("Pack/Actor/{CONTACT_LENDER}.pack.zs"))?)?;
    let contact = get(&lender, PLAYER_CONTACT).cloned().ok_or_else(|| anyhow!("Player attack contacts not found."))?;
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    for (path, raw) in &template {
        if *path == elink_param(SENSOR_TEMPLATE) { continue; }
        let target = path.replace(SENSOR_TEMPLATE, SENSOR_ACTOR);
        let data = if path.ends_with(".bgyml") {
            let mut d = byml::load(raw)?;
            d.root = renamed(&d.root, SENSOR_TEMPLATE, SENSOR_ACTOR);
            byml::dump(&d)
        } else { raw.clone() };
        put(&mut files, &target, data);
    }
    let actor_param = format!("Actor/{SENSOR_ACTOR}.engine__actor__ActorParam.bgyml");
    let mut document = load_doc(&files, &actor_param)?;
    let components = document.root.get_mut("Components").ok_or_else(|| anyhow!("Components"))?;
    if components.remove("ELinkRef").is_none() { bail!("Sun's Song sensor effects not found."); }
    components.set("AffiliationRef", Node::str(AFFILIATION));
    components.set("DeathRef", Node::str(DEATH));
    components.set("AIInfoRef", Node::str(&format!("?{}", sensor_ai_info(SENSOR_ACTOR))));
    put(&mut files, &sensor_ai_path(SENSOR_ACTOR), sensor_ai(get(&template, TEMPLATE_AI).unwrap())?);
    let mut info = load_doc(&template, &info_template)?;
    info.root = Node::Map(vec![("RootAIRef".into(), Node::str(&format!("Work/AI/Root/{SENSOR_ACTOR}.root.ain")))]);
    put(&mut files, &sensor_ai_info(SENSOR_ACTOR), byml::dump(&info));
    put(&mut files, &actor_param, byml::dump(&document));
    put(&mut files, &attack_param(SENSOR_ACTOR), byml::dump(&attack));
    let path = sensor_param(SENSOR_ACTOR);
    let mut document = load_doc(&files, &path)?;
    if document.root.get("EnableLayerHitMask").and_then(|v| v.as_str()) != Some("HitToEnemy") { bail!("Unexpected Sun's Song sensor mask."); }
    document.root.remove("SubLayerSensor");
    document.root.set("EnableLayerHitMask", Node::str("HitToPlayer"));
    document.root.set("LayerSensor", Node::str("EnemyAttack"));
    put(&mut files, &path, byml::dump(&document));
    put(&mut files, PLAYER_CONTACT, contact);
    let path = controller_set(SENSOR_ACTOR);
    let mut document = load_doc(&files, &path)?;
    let old = format!("Work/{}.gyml", &TEMPLATE_CONTACT[..TEMPLATE_CONTACT.len() - 6]);
    let new = format!("Work/{}.gyml", &PLAYER_CONTACT[..PLAYER_CONTACT.len() - 6]);
    let contacts = document.root.get_mut("CColSensorNamePathAry").and_then(|v| v.as_arr_mut()).ok_or_else(|| anyhow!("contacts"))?;
    if contacts.len() != 1 || contacts[0].get("FilePath").and_then(|v| v.as_str()) != Some(old.as_str()) { bail!("Unexpected Sun's Song sensor contacts."); }
    contacts[0].set("FilePath", Node::str(&new));
    put(&mut files, &path, byml::dump(&document));
    files.retain(|(p, _)| p != TEMPLATE_CONTACT);
    let path = shape_param(SENSOR_ACTOR);
    let mut document = load_doc(&files, &path)?;
    {
        let cylinders = document.root.get_mut("Cylinder").and_then(|v| v.as_arr_mut()).ok_or_else(|| anyhow!("Unexpected Sun's Song sensor shape."))?;
        if cylinders.len() != 1 { bail!("Unexpected Sun's Song sensor shape."); }
        let c = &mut cylinders[0];
        c.set("Radius", Node::Float(SENSOR_RADIUS));
        c.get_mut("CenterA").ok_or_else(|| anyhow!("CenterA"))?.set("Y", Node::Float(SENSOR_HALF_HEIGHT));
        c.get_mut("CenterB").ok_or_else(|| anyhow!("CenterB"))?.set("Y", Node::Float(-SENSOR_HALF_HEIGHT));
    }
    let xyz = |x: f32, y: f32, z: f32| Node::Map(vec![("X".into(), Node::Float(x)), ("Y".into(), Node::Float(y)), ("Z".into(), Node::Float(z))]);
    let calc = document.root.get_mut("AutoCalc").ok_or_else(|| anyhow!("AutoCalc"))?;
    calc.set("Max", xyz(SENSOR_RADIUS, SENSOR_HALF_HEIGHT, SENSOR_RADIUS));
    calc.set("Min", xyz(-SENSOR_RADIUS, -SENSOR_HALF_HEIGHT, -SENSOR_RADIUS));
    put(&mut files, &path, byml::dump(&document));
    Ok(byml::build_sarc(&files, 8))
}

fn enable_child_freeze(raw: &[u8]) -> Result<Vec<u8>> {
    let mut files = byml::sarc(raw)?;
    let mut document = load_doc(&files, CHILD_CONDITION).map_err(|_| anyhow!("Child Link condition parameters not found."))?;
    let shape = |v: bool| Node::Map(vec![("$parent".into(), Node::str(CHILD_CONDITION_PARENT)), ("IsEnableFrozen".into(), Node::Bool(v))]);
    let same = |a: &Node, b: &Node| -> bool {
        match (a, b) { (Node::Map(x), Node::Map(y)) => x.len() == y.len() && y.iter().all(|(k, v)| x.iter().any(|(k2, v2)| k2 == k && format!("{v2:?}") == format!("{v:?}"))), _ => false }
    };
    if same(&document.root, &shape(true)) { return Ok(raw.to_vec()); }
    if !same(&document.root, &shape(false)) { bail!("Unexpected child Link condition parameters."); }
    document.root.set("IsEnableFrozen", Node::Bool(true));
    put(&mut files, CHILD_CONDITION, byml::dump(&document));
    Ok(byml::build_sarc(&files, 8))
}

fn child_ice_shell(raw: &[u8]) -> Result<Vec<u8>> {
    let mut out = raw.to_vec();
    out = crate::formats::xlink::graft_call(&out, "Player_Adult", "Player", "Condition_Frozen", Some(&["Condition_Frozen", "全身凍結"]))?;
    out = crate::formats::xlink::graft_call(&out, "Player_Adult", "Player", "Condition_Frozen_End", Some(&["Condition_Frozen_End"]))?;
    Ok(out)
}

fn row_id(r: &Node) -> &str { r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("") }

fn add_sensor_rows(read_raw: &dyn Fn(&str) -> Result<Vec<u8>>, modified: &mut Files) -> Result<()> {
    for table in ["ActorInfo", "GameActorInfo"] {
        let path = format!("RSDB/{table}.Product.111.rstbl.byml.zs");
        let raw = match modified.get(&path) { Some(r) => r.clone(), None => read_raw(&path)? };
        let mut document = byml::load(&raw)?;
        let rows = document.root.as_arr_mut().ok_or_else(|| anyhow!("rows"))?;
        let base = rows.iter().rposition(|r| row_id(r) == SENSOR_TEMPLATE);
        if base.is_none() || rows.iter().any(|r| row_id(r) == SENSOR_ACTOR) { bail!("Unexpected {table} table for the trap sensor."); }
        let mut row = rows[base.unwrap()].clone();
        row.set("__RowId", Node::str(SENSOR_ACTOR));
        row.remove("ELinkUserName");
        rows.push(row);
        rows.sort_by(|a, b| row_id(a).cmp(row_id(b)));
        modified.insert(path, byml::dump(&document));
    }
    Ok(())
}

pub fn trap_records(traps: &[String]) -> Result<Vec<Value>> {
    let mut set: Vec<(String, String)> = vec![];
    for t in traps.iter().collect::<BTreeSet<_>>() { set.push((trap_actor(t)?, t.clone())); }
    set.sort();
    Ok(set.into_iter().map(|(actor, trap)| json!({"actor": actor, "item": trap, "flag": sprung_flag(&actor)})).collect())
}

pub fn placed_traps(placements: &[Value]) -> Result<Vec<String>> {
    let mut out = BTreeSet::new();
    for p in placements {
        // The reward, also for first-collection sources (their pickup actor is their own).
        let a = p.get("reward_actor").and_then(|v| v.as_str()).unwrap_or_else(|| p["after"].as_str().unwrap_or(""));
        let actor = if is_derived(a) { canonical_of(a)? } else { a.to_string() };
        if is_trap_actor(&actor) { out.insert(actor_trap(&actor)?); }
    }
    Ok(out.into_iter().collect())
}

pub fn build_trap_files(read_raw: ReadRaw, traps: &[String], messages: &[String]) -> Result<(Files, NewFiles)> {
    if traps.is_empty() { return Ok((Files::new(), NewFiles::new())); }
    let (mut modified, mut new) = build_item_files(read_raw, trap_specs(read_raw, traps)?, &[])?;
    let mut names = BTreeMap::new();
    for t in traps { names.insert(trap_actor(t)?, pouch_name(read_raw, model_actor(t)?)?); }
    let named = crate::parallel::map(messages, |path| {
        let language = crate::patching::item_build::language_of(path);
        let cur = match modified.get(path) { Some(r) => r.clone(), None => read_raw(path)? };
        Ok::<_, anyhow::Error>((path.clone(), patch_trap_messages(&cur, &language, &names)?))
    }, |_| {})?;
    modified.extend(named);
    let flags: BTreeMap<String, bool> = trap_records(traps)?.iter().map(|r| (r["flag"].as_str().unwrap_or("").to_string(), false)).collect();
    let cur = match modified.get(GAMEDATA) { Some(r) => r.clone(), None => read_raw(GAMEDATA)? };
    modified.insert(GAMEDATA.into(), add_saved_flags(&cur, &flags)?);
    add_sensor_rows(read_raw, &mut modified)?;
    let cur = match modified.get(CHILD_PACK) { Some(r) => r.clone(), None => read_raw(CHILD_PACK)? };
    modified.insert(CHILD_PACK.into(), enable_child_freeze(&cur)?);
    let cur = match modified.get(ELINK) { Some(r) => r.clone(), None => read_raw(ELINK)? };
    modified.insert(ELINK.into(), child_ice_shell(&cur)?);
    new.insert(format!("Pack/Actor/{SENSOR_ACTOR}.pack.zs"), (build_sensor_pack(read_raw)?, format!("Pack/Actor/{SENSOR_TEMPLATE}.pack.zs")));
    Ok((modified, new))
}

/// Prepend the trap checks to ActionGuide/ActionGuide. Returns (bytes, report).
pub fn add_trap_hook(raw: &[u8], records: &[Value]) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let e = entry(fc, "ActionGuide").filter(|e| fc.entry_points[*e].main_event.is_some()).ok_or_else(|| anyhow!("Unexpected ActionGuide flow."))?;
    if fc.events.iter().any(|e| e.name.starts_with(HOOK_PREFIX)) { bail!("ActionGuide flow already has the traps."); }
    let gamedata = ensure_actor(fc, "GameDataActor", gamedata_actor_params());
    let system = ensure_actor(fc, "GameSystemActor", gamedata_actor_params());
    fc.ensure_query(gamedata, "EventQueryIsGameDataBool");
    fc.ensure_action(gamedata, "EventTriggerSetGameDataBool");
    fc.ensure_action(system, CREATE_SENSOR);
    let mut following = fc.entry_points[e].main_event.unwrap();
    let mut report = vec![];
    for record in records.iter().rev() {
        let actor = record["actor"].as_str().unwrap_or("");
        let flag = record["flag"].as_str().unwrap_or("");
        let stem = &actor[ACTOR_PREFIX.len()..];
        let freeze = push_action(fc, &format!("{HOOK_PREFIX}Freeze_{stem}"), system, CREATE_SENSOR, Some(container(&[("ActorName", s(SENSOR_ACTOR))])), Some(following));
        let mark = push_action(fc, &format!("{HOOK_PREFIX}Sprung_{stem}"), gamedata, "EventTriggerSetGameDataBool",
            Some(container(&[("GameDataName", s(flag)), ("Value", b(true)), ("Index", i(-1))])), Some(freeze));
        let done = push_switch(fc, &format!("{HOOK_PREFIX}Done_{stem}"), gamedata, "EventQueryIsGameDataBool",
            Some(container(&[("GameDataName", s(flag)), ("Index", i(-1))])), vec![(0, following), (1, mark)]);
        let first = push_switch(fc, &format!("{HOOK_PREFIX}Got_{stem}"), gamedata, "EventQueryIsGameDataBool",
            Some(container(&[("GameDataName", s(&crate::patching::key_adapter::got_flag(actor))), ("Index", i(-1))])), vec![(0, done), (1, following)]);
        report.push(json!({"actor": actor, "start": fc.events[first].name.clone()}));
        following = first;
    }
    fc.entry_points[e].main_event = Some(following);
    report.reverse();
    Ok((write(&flow)?, Value::Array(report)))
}
