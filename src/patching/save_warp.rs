//! Save warp, as on the N64: a "Save Warp" button in the pause menu's System tab (patching/save_warp.py).
use crate::formats::byml::{self, Node};
use crate::formats::msbt;
use crate::patching::item_build::uuid5;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const SAVE_WARP_FLAG: &str = "RandoSaveWarp";
pub const ON_LOAD_MODULE: &str = "Sequence/OnLoadBancParam.module.ainb";
pub const SAVE_MODULE: &str = "Sequence/Save.module.ainb";
pub const PLUS_MENU_MODULE: &str = "Sequence/PlusMenu.module.ainb";
pub const MENU_LOAD_MODULE: &str = "Sequence/_LocalModule_bde133631675.module.ainb";
const MENU_LOAD_CALL: (usize, usize, usize) = (3, 0, 5);
const MENU_LOAD_NODE: usize = 68;
const SAVE_NODE: usize = 58;
const SYSTEM_BUTTONS: usize = 51;
const SYSTEM_BUTTONS_OTHER: usize = 65;
pub const LAYOUT_ARCHIVE: &str = "UI/Layout2Archive/Common.Product.100.Nin_Ounce_NVN2.blarc.zs";
const SYSTEM_LAYOUT: &str = "PaSystemMenu_00.buil";
const NEW_BUTTON: &str = "Pa_Button_05";
const MENU_TEXT: &str = "LayoutMsg/PlusMenu_00.msbt";
const BUTTON_LABEL: &str = "Pa_System_00-Pa_Button_05-T_Btn_00";
const BUTTON_TEXT: &str = "Save Warp";
const LOAD_MARKER: &str = "SavePos";
const CHILD_HOME: &str = "KokiriForest_Child";
const ADULT_HOME: (&str, &str) = ("Market_Adult", "LightPrelude");
const START_NAME: &str = "OverrideTraverseStartPosName";
const ALWAYS_START: &str = "IsAlwaysStartFromStartPos";
const DUNGEONS: [&str; 12] = ["InsideTheDekuTree", "DodongoCavern", "InsideJabuJabuBelly", "ForestTemple", "FireTemple",
    "WaterTemple", "ShadowTemple", "SpiritTemple", "BottomOfTheWell", "IceCavern", "GerudoTrainingGround", "InsideGanonCastle"];
const VANILLA_LOAD: [&str; 31] = ["GohmaStage", "DodongoStage", "LizalfosStage", "BarinadeStage", "BigOctoStage",
    "PhantomGanonStage", "StalfosWeakStage", "MegStage", "VolvagiaStage", "FlareDancerStage",
    "MorphaStage", "DarkLinkStage", "BongoBongoStage", "StalfosStage", "TwinrovaStage",
    "NaboruStage", "IronKnuckleWhiteStage", "DeadHandStage", "WolfosWhiteStage",
    "GanondorfStage", "IronKnuckleBlackStage", "DinolfosStage", "GerudoThiefStage", "WolfosStage",
    "GanonStage", "BossRushIntervalRoom", "EnemyMuseum", "CrumblingGanonCastle", "FinalBattleField",
    "SageRoom", "Demo_ShootingLocation_Tapestry_ED"];

fn zones() -> Vec<&'static str> { let mut z: Vec<&str> = DUNGEONS.to_vec(); z.push(CHILD_HOME); z }
pub fn banc_param(name: &str) -> String { format!("Banc/GameBancParam/{name}.game__banc__GameBancParam.bgyml") }

const ON_LOAD_REWIRING: [(usize, usize, i32, i32); 3] = [(14, 1, 42, 10), (76, 1, 28, 42), (42, 1, 10, 11)];
const ON_LOAD_NAMES: [(usize, &str); 10] = [(10, "Element_BoolSelector"), (11, "SeqOneShotSetTraverseBasePos"), (14, "Element_BoolSelector"),
    (28, "Element_Simultaneous"), (42, "Element_BoolSelector"), (43, "SeqQueryGetBoolFromGameBancParam"),
    (44, "Element_Simultaneous"), (71, "Element_StringSelector"), (75, "SeqQueryStartPosByName"), (76, "Element_BoolSelector")];

fn u16at(r: &[u8], a: usize) -> u16 { u16::from_le_bytes([r[a], r[a + 1]]) }
fn u32at(r: &[u8], a: usize) -> u32 { u32::from_le_bytes(r[a..a + 4].try_into().unwrap()) }
fn u64at(r: &[u8], a: usize) -> u64 { u64::from_le_bytes(r[a..a + 8].try_into().unwrap()) }
fn put32(r: &mut [u8], a: usize, v: u32) { r[a..a + 4].copy_from_slice(&v.to_le_bytes()); }
fn put64(r: &mut [u8], a: usize, v: u64) { r[a..a + 8].copy_from_slice(&v.to_le_bytes()); }

fn child_plug(raw: &[u8], index: usize, position: usize) -> Result<usize> {
    if &raw[..4] != b"AIB " || u32at(raw, 4) != 0x408 { bail!("Unexpected AINB module version."); }
    let nodes = 0x74 + 0x18 * u32at(raw, 12) as usize;
    let at = nodes + index * 0x3c;
    if u16at(raw, at + 2) as usize != index { bail!("AINB node table misread."); }
    let params = u32at(raw, at + 0x14) as usize;
    let (count, base) = (raw[params + 0x90 + 4] as usize, raw[params + 0x90 + 5] as usize);
    if position >= count { bail!("AINB child plug misread."); }
    Ok(u32at(raw, params + 0xa4 + (base + position) * 4) as usize)
}

// ---------------------------------------------------------------- node builders
fn guid(key: &str) -> String { uuid5(&uuid::Uuid::NAMESPACE_OID, &format!("oot-rando-save-warp-{key}")) }
fn nodes_of(doc: &mut Value) -> &mut Vec<Value> { doc["Nodes"].as_array_mut().unwrap() }

#[allow(clippy::too_many_arguments)]
fn node(doc: &mut Value, kind: &str, name: &str, key: &str, flags: Value, queries: Value, properties: Value, inputs: Value, outputs: Value, plugs: Value) -> usize {
    let index = doc["Nodes"].as_array().unwrap().len();
    let g = guid(&format!("{}-{key}", doc["Filename"].as_str().unwrap_or("")));
    nodes_of(doc).push(json!({"Node Type": kind, "Node Index": index, "Name": name, "GUID": g, "Flags": flags, "Queries": queries,
        "Attachments": [], "Properties": properties, "Parameters": {"Inputs": inputs, "Outputs": outputs}, "XLink Actions": [], "Plugs": plugs}));
    index
}
fn param(name: &str, value: Value, source: i64) -> Value {
    json!({"Name": name, "Default Value": value, "Node Index": source, "Output Index": 0, "Flags": if source != -1 { json!([]) } else { json!(["Uses Default"]) }})
}
fn once() -> Value { json!({"Bool": [{"Name": "ExecuteEveryFrame", "Default Value": false, "Flags": []}]}) }
fn query_props() -> Value { json!({"Bool": [{"Name": "OutputOnlyOnEnter", "Default Value": false, "Flags": []}]}) }
fn choose() -> Value {
    json!({"Int": [{"Name": "CalculateTiming", "Default Value": 0, "Flags": []}],
           "Bool": [{"Name": "ChildFrameSync", "Default Value": false, "Flags": []}, {"Name": "IsNoSelectWhenChildBusy", "Default Value": false, "Flags": []}]})
}
fn sequential_props() -> Value {
    let ints: Vec<Value> = ["BusyPolicy", "NumLoop", "PlayPolicy", "ResultPolicy"].iter().map(|n| json!({"Name": n, "Default Value": 0, "Flags": []})).collect();
    let bools: Vec<Value> = ["IsDelayJudge", "IsLoop", "IsUpdateNextInFrame"].iter().map(|n| json!({"Name": n, "Default Value": false, "Flags": []})).collect();
    json!({"Int": ints, "Bool": bools})
}
fn bool_query(doc: &mut Value, key: &str, name: &str) -> usize {
    node(doc, "UserDefined", "SeqQueryGetNonStructGameDataBool", key, json!(["Is Query"]), json!([]), query_props(),
         json!({"Int": [param("GameDataIndex", json!(-1), -1)], "Bool": [param("IsDirect", json!(false), -1)], "String": [param("GameDataFullName", json!(name), -1)]}),
         json!({"Bool": [{"Name": "Value", "Is Output": true}]}), json!({}))
}
fn bool_selector(doc: &mut Value, key: &str, query: usize, t: usize, f: usize) -> usize {
    let mut p = choose();
    p["Bool"].as_array_mut().unwrap().insert(1, json!({"Name": "InputValue", "Default Value": false, "Flags": []}));
    node(doc, "Element_BoolSelector", "", key, json!([]), json!([query]), p, json!({"Bool": [param("Input", json!(false), query as i64)]}), json!({}),
         json!({"Generic": [{"Node Index": query, "Name": "Input", "Unknown 1": 0, "Unknown 2": 0}],
                "Child": [{"Node Index": t, "Name": "True"}, {"Node Index": f, "Name": "False"}]}))
}
fn sequential(doc: &mut Value, key: &str, children: &[usize], transition: Option<usize>, root: bool) -> usize {
    let mut plugs = json!({"Child": children.iter().map(|c| json!({"Node Index": c, "Name": ""})).collect::<Vec<_>>()});
    if let Some(t) = transition { plugs["Transition"] = json!([{"Node Index": t, "Transition Type": 1, "Update Post Calc": false}]); }
    node(doc, "Element_Sequential", "", key, if root { json!(["Is Root Node"]) } else { json!([]) }, json!([]), sequential_props(), json!({}), json!({}), plugs)
}
fn set_bool(doc: &mut Value, key: &str, name: &str, value: bool, transition: Option<usize>) -> usize {
    let plugs = match transition { Some(t) => json!({"Transition": [{"Node Index": t, "Transition Type": 1, "Update Post Calc": true}]}), None => json!({}) };
    node(doc, "UserDefined", "SeqOneShotSetNonStructGameDataBool", key, json!([]), json!([]), once(),
         json!({"Int": [param("GameDataIndex", json!(-1), -1)], "Bool": [param("Value", json!(value), -1)], "String": [param("GameDataFullName", json!(name), -1)]}),
         json!({}), plugs)
}
fn one_shot_end(doc: &mut Value, key: &str, state: Option<usize>) -> usize {
    let plugs = match state { Some(s) => json!({"Transition": [{"Node Index": s, "Transition Type": 1, "Update Post Calc": true}]}), None => json!({}) };
    node(doc, "UserDefined", "SeqOneShotEnd", key, json!([]), json!([]), once(), json!({}), json!({}), plugs)
}

// ---------------------------------------------------------------- layout
const PANES: usize = 0x118;
const PARTS: usize = 0x1b8;
const POOL_OFFSET: usize = 0xd4;
const POOL_SIZE: usize = 0xd8;
const DEFAULT_SIZE: usize = 0xb0;
const PANE_SIZE: usize = 0x44;
const PART_SIZE: usize = 0x48;
const BUTTON_STEP: f32 = -188.0;
const NEW_BUTTON_HASH: u64 = 0x5361766557617270;

fn dictionary(raw: &[u8], at: usize) -> (Vec<String>, Vec<u64>, Vec<u64>) {
    let (names, values, hashes, count) = (u64at(raw, at) as usize, u64at(raw, at + 8) as usize, u64at(raw, at + 16) as usize, u32at(raw, at + 24) as usize);
    let mut keys = vec![];
    for i in 0..count {
        let o = u64at(raw, names + 8 * i) as usize;
        let end = raw[o..].iter().position(|b| *b == 0).unwrap() + o;
        keys.push(String::from_utf8_lossy(&raw[o..end]).into_owned());
    }
    (keys, (0..count).map(|i| u64at(raw, values + 8 * i)).collect(), (0..count).map(|i| u64at(raw, hashes + 8 * i)).collect())
}

pub fn add_system_button(raw: &[u8]) -> Result<Vec<u8>> {
    if &raw[..4] != b"BFFH" || u32at(raw, 8) as usize != raw.len() { bail!("Unexpected System menu layout."); }
    let pool = u32at(raw, POOL_OFFSET) as usize;
    let pool_size = u32at(raw, POOL_SIZE) as usize;
    if pool + pool_size != raw.len() || u64at(raw, 0x110) as usize != pool { bail!("Unexpected System menu string pool."); }
    let (pane_names, pane_values, pane_hashes) = dictionary(raw, PANES);
    let (part_names, part_values, part_hashes) = dictionary(raw, PARTS);
    let buttons: Vec<String> = (0..5).map(|i| format!("Pa_Button_0{i}")).collect();
    if pane_names.len() < 5 || pane_names[pane_names.len() - 5..] != buttons[..] || part_names[1..] != buttons[..]
        || pane_names.iter().any(|n| n == NEW_BUTTON) || pane_hashes.contains(&NEW_BUTTON_HASH) { bail!("Unexpected System menu panes."); }
    let last = *pane_values.last().unwrap() as usize;
    let index = pane_names.len();
    let mut record = raw[last..last + PANE_SIZE].to_vec();
    let parent = u32at(&record, 0x28);
    let subtree_end = u32at(&record, 0x34) as usize;
    let part_index = u16at(&record, 0x42) as usize;
    if subtree_end != index || part_index != part_names.len() - 1 { bail!("Unexpected System menu button record."); }
    let template = part_values[part_names.iter().position(|n| n == "Pa_Button_03").unwrap()] as usize;
    let mut part = raw[template..template + PART_SIZE].to_vec();
    if part[8..0x38].iter().any(|b| *b != 0) || u64at(raw, u64at(&part, 0x38) as usize + 8) != 0 { bail!("Unexpected System menu button part."); }
    let mut block: Vec<u8> = vec![0; (8 - pool % 8) % 8];
    let mut strings: Vec<usize> = vec![];
    let mut place = |block: &mut Vec<u8>, strings: &mut Vec<usize>, data: &[u8], string_at: &[usize]| -> usize {
        let pad = (8 - block.len() % 8) % 8;
        block.extend(std::iter::repeat(0).take(pad));
        let at = pool + block.len();
        strings.extend(string_at.iter().map(|o| block.len() + o));
        block.extend_from_slice(data);
        at
    };
    let y = f32::from_le_bytes(record[0x20..0x24].try_into().unwrap()) + BUTTON_STEP;
    record[0x20..0x24].copy_from_slice(&y.to_le_bytes());
    put32(&mut record, 0x34, (index + 1) as u32);
    record[0x42..0x44].copy_from_slice(&(part_names.len() as u16).to_le_bytes());
    let new_record = place(&mut block, &mut strings, &record, &[]);
    let empty = place(&mut block, &mut strings, &[0u8; 16], &[]);
    put64(&mut part, 0x38, empty as u64);
    put32(&mut part, 0x40, index as u32);
    let new_part = place(&mut block, &mut strings, &part, &[0]);
    let mut tables: BTreeMap<&str, (usize, usize, usize, usize)> = BTreeMap::new();
    for (key, values, hashes, extra) in [("panes", &pane_values, &pane_hashes, new_record), ("parts", &part_values, &part_hashes, new_part)] {
        let at = if key == "panes" { PANES } else { PARTS };
        let names_at = u64at(raw, at) as usize;
        let names: Vec<u64> = (0..values.len()).map(|i| u64at(raw, names_at + 8 * i)).collect();
        let pack = |v: &[u64]| -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() };
        let mut n2 = names.clone(); n2.push(0);
        let mut v2 = values.clone(); v2.push(extra as u64);
        let mut h2 = hashes.clone(); h2.push(NEW_BUTTON_HASH);
        let soffs: Vec<usize> = (0..names.len()).map(|i| 8 * i).collect();
        let a = place(&mut block, &mut strings, &pack(&n2), &soffs);
        let b = place(&mut block, &mut strings, &pack(&v2), &[]);
        let c = place(&mut block, &mut strings, &pack(&h2), &[]);
        tables.insert(key, (a, b, c, values.len() + 1));
    }
    let pad = (8 - block.len() % 8) % 8;
    block.extend(std::iter::repeat(0).take(pad));
    let shift = block.len();
    for at in strings { let v = u64at(&block, at) + shift as u64; put64(&mut block, at, v); }
    let mut name = NEW_BUTTON.as_bytes().to_vec(); name.push(0);
    let mut out = raw[..pool].to_vec();
    out.extend_from_slice(&block);
    out.extend_from_slice(&raw[pool..]);
    out.extend_from_slice(&name);
    let mut starts: BTreeSet<usize> = BTreeSet::new();
    starts.insert(pool);
    for i in pool..raw.len() - 1 { if raw[i] == 0 { starts.insert(i + 1); } }
    let mut at = 0;
    while at + 7 < pool {
        let value = u64at(raw, at) as usize;
        if pool <= value && value < raw.len() {
            if !starts.contains(&value) { bail!("Unexpected pointer into the System menu string pool."); }
            put64(&mut out, at, (value + shift) as u64);
        }
        at += 8;
    }
    let new_name = raw.len() + shift;
    for (key, at) in [("panes", PANES), ("parts", PARTS)] {
        let (names_at, values_at, hashes_at, count) = tables[key];
        put64(&mut out, names_at + 8 * (count - 1), new_name as u64);
        put64(&mut out, at, names_at as u64); put64(&mut out, at + 8, values_at as u64); put64(&mut out, at + 16, hashes_at as u64); put32(&mut out, at + 24, count as u32);
    }
    let mut ancestor = parent;
    while ancestor != 0xffffffff {
        let rec = pane_values[ancestor as usize] as usize;
        if u32at(&out, rec + 0x34) as usize != index { bail!("Unexpected System menu pane tree."); }
        put32(&mut out, rec + 0x34, (index + 1) as u32);
        ancestor = u32at(&out, rec + 0x28);
    }
    put32(&mut out, POOL_OFFSET, (pool + shift) as u32);
    put32(&mut out, POOL_SIZE, (pool_size + name.len()) as u32);
    let ds = u32at(raw, DEFAULT_SIZE) + shift as u32;
    put32(&mut out, DEFAULT_SIZE, ds);
    let len = out.len() as u32;
    put32(&mut out, 8, len);
    Ok(out)
}

fn patch_layout_archive(sarc_raw: &[u8]) -> Result<Vec<u8>> {
    let mut files = byml::sarc(sarc_raw)?;
    let f = files.iter_mut().find(|(n, _)| n == SYSTEM_LAYOUT).ok_or_else(|| anyhow!("System layout missing"))?;
    f.1 = add_system_button(&f.1)?;
    Ok(byml::build_sarc(&files, 8))
}

fn add_button_text(sarc_raw: &[u8]) -> Result<Vec<u8>> {
    let mut files = byml::sarc(sarc_raw)?;
    let f = files.iter_mut().find(|(n, _)| n == MENU_TEXT).ok_or_else(|| anyhow!("menu text missing"))?;
    let mut m = msbt::load(&f.1)?;
    if m.index("Pa_System_00-Pa_Button_04-T_Btn_00").is_none() { bail!("System menu button texts not found."); }
    m.add(BUTTON_LABEL, BUTTON_TEXT)?;
    f.1 = msbt::dump(&m);
    Ok(byml::build_sarc(&files, 8))
}

// ---------------------------------------------------------------- the patches
fn child_indices(v: &Value) -> Vec<i64> { v["Plugs"]["Child"].as_array().map(|a| a.iter().map(|p| p["Node Index"].as_i64().unwrap_or(-1)).collect()).unwrap_or_default() }

fn patch_menu_load(raw: &[u8]) -> Result<Vec<u8>> {
    let (call, sequence, banc_query) = MENU_LOAD_CALL;
    let mut doc = crate::ainb::load_dict(raw)?;
    let filename = doc["Filename"].as_str().unwrap_or("").to_string();
    let entry = doc["Nodes"][call].clone();
    let path = entry["Parameters"]["Inputs"]["String"].as_array().unwrap().iter().find(|p| p["Name"] == "BancParam").map(|p| p["Node Index"].as_i64().unwrap_or(-1)).unwrap_or(-1);
    {
        let nodes = doc["Nodes"].as_array().unwrap();
        let start = entry["Parameters"]["Inputs"]["String"].as_array().unwrap().iter().find(|p| p["Name"] == START_NAME).cloned().unwrap_or(json!({}));
        let bools = |n: &str| entry["Parameters"]["Inputs"]["Bool"].as_array().unwrap().iter().find(|p| p["Name"] == n).map(|p| p["Default Value"] == json!(true)).unwrap_or(false);
        let child_names: Vec<&str> = entry["Plugs"]["Child"].as_array().map(|a| a.iter().map(|p| p["Name"].as_str().unwrap_or("")).collect()).unwrap_or_default();
        let ok = entry["Name"] == "ChangeBanc.module" && start["Default Value"] == "" && start.get("Node Index").and_then(|v| v.as_i64()).unwrap_or(-1) == -1
            && bools("IsLoadFromSaveData") && bools("IsOverrideTraverseBasePos") && child_names == ["DoAfterDestroyBanc"]
            && nodes[entry["Plugs"]["Child"][0]["Node Index"].as_u64().unwrap() as usize]["Name"] == "OnLoadGameSaveData.module"
            && path != -1 && entry["Queries"].as_array().unwrap().contains(&json!(path)) && nodes[path as usize]["Name"] == "SeqQueryGenericConcatString"
            && nodes[path as usize]["Parameters"]["Inputs"]["String"].as_array().unwrap().iter().map(|p| p.get("Node Index").and_then(|v| v.as_i64()).unwrap_or(-1)).collect::<Vec<_>>() == vec![-1, banc_query as i64, -1]
            && nodes[sequence]["Node Type"] == "Element_Sequential" && child_indices(&nodes[sequence]).iter().filter(|c| **c == call as i64).count() == 1
            && nodes[2]["Node Type"] == "Element_StateEnd" && nodes[banc_query]["Name"] == "SeqQueryGetNonStructGameDataString64"
            && nodes[banc_query]["Parameters"]["Inputs"]["String"][0]["Default Value"] == "Sequence_CurrentBanc";
        if !ok { bail!("Unexpected plus menu load module."); }
    }
    let path = path as usize;
    let module_i = doc["Modules"].as_array().unwrap().iter().position(|m| m["Path"] == "ChangeBanc.module.ainb").unwrap();
    let load_i = doc["Modules"].as_array().unwrap().iter().position(|m| m["Path"] == "OnLoadGameSaveData.module.ainb").unwrap();
    let bump = |doc: &mut Value, i: usize| { let c = doc["Modules"][i]["Instance Count"].as_i64().unwrap_or(0); doc["Modules"][i]["Instance Count"] = json!(c + 1); };
    let mut change_banc = |doc: &mut Value, key: &str, start_name: &str, banc: Option<&str>| -> usize {
        let mut copied = entry.clone();
        if let Some(banc) = banc {
            let mut q = doc["Nodes"][path].clone();
            let at = doc["Nodes"].as_array().unwrap().len();
            q["Node Index"] = json!(at); q["GUID"] = json!(guid(&format!("{filename}-{key}-path"))); q["Queries"] = json!([]); q["Plugs"] = json!({});
            let s1 = &mut q["Parameters"]["Inputs"]["String"][1];
            s1["Default Value"] = json!(banc); s1["Node Index"] = json!(-1); s1["Output Index"] = json!(0); s1["Flags"] = json!(["Uses Default"]);
            nodes_of(doc).push(q);
            let source = at;
            if let Some(qs) = copied["Queries"].as_array_mut() { for x in qs.iter_mut() { if x.as_u64() == Some(path as u64) { *x = json!(source); } } }
            if let Some(ps) = copied["Plugs"]["String"].as_array_mut() { for p in ps.iter_mut() { if p["Node Index"].as_u64() == Some(path as u64) { p["Node Index"] = json!(source); } } }
            for p in copied["Parameters"]["Inputs"]["String"].as_array_mut().unwrap() { if p["Name"] == "BancParam" { p["Node Index"] = json!(source); } }
        }
        let after_i = entry["Plugs"]["Child"][0]["Node Index"].as_u64().unwrap() as usize;
        let mut after = doc["Nodes"][after_i].clone();
        let at = doc["Nodes"].as_array().unwrap().len();
        after["Node Index"] = json!(at); after["GUID"] = json!(guid(&format!("{filename}-{key}-load-save")));
        nodes_of(doc).push(after);
        bump(doc, load_i);
        copied["Plugs"]["Child"][0]["Node Index"] = json!(at);
        let ci = doc["Nodes"].as_array().unwrap().len();
        copied["Node Index"] = json!(ci); copied["GUID"] = json!(guid(&format!("{filename}-{key}")));
        for p in copied["Parameters"]["Inputs"]["String"].as_array_mut().unwrap() { if p["Name"] == START_NAME { p["Default Value"] = json!(start_name); } }
        for p in copied["Parameters"]["Inputs"]["Bool"].as_array_mut().unwrap() { if p["Name"] == "IsEnableFastLoad" { p["Default Value"] = json!(false); } }
        let vec3: Vec<usize> = copied["Parameters"]["Inputs"].get("Vector3F").and_then(|v| v.as_array()).map(|a| a.iter().map(|p| p["Node Index"].as_u64().unwrap() as usize).collect()).unwrap_or_default();
        nodes_of(doc).push(copied);
        for src in vec3 {
            if let Some(links) = doc["Nodes"][src]["Plugs"].get_mut("Generic").and_then(|v| v.as_array_mut()) {
                let extra: Vec<Value> = links.iter().filter(|l| l["Node Index"].as_u64() == Some(call as u64)).map(|l| { let mut l = l.clone(); l["Node Index"] = json!(ci); l }).collect();
                links.extend(extra);
            }
        }
        bump(doc, module_i);
        let state = sequential(doc, &format!("{key}-state"), &[ci], Some(2), true);
        one_shot_end(doc, &format!("{key}-start"), Some(state))
    };
    let in_place = change_banc(&mut doc, "change-banc-save-pos", LOAD_MARKER, None);
    let child_home = change_banc(&mut doc, "change-banc-home", LOAD_MARKER, Some(CHILD_HOME));
    let temple = change_banc(&mut doc, "change-banc-temple", ADULT_HOME.1, Some(ADULT_HOME.0));
    let q = bool_query(&mut doc, "childhood", "Sequence_IsChildhood");
    let age = bool_selector(&mut doc, "age", q, child_home, temple);
    let mut props = choose();
    props["String"] = json!([{"Name": "InputValue", "Default Value": "", "Flags": []}]);
    let mut children: Vec<Value> = DUNGEONS.iter().chain(VANILLA_LOAD.iter()).map(|n| json!({"Node Index": in_place, "Name": "", "Condition": n})).collect();
    children.push(json!({"Node Index": age, "Name": "", "Is Default": true}));
    let destination = node(&mut doc, "Element_StringSelector", "", "destination", json!([]), json!([banc_query]), props,
        json!({"String": [param("Input", json!(""), banc_query as i64)]}), json!({}),
        json!({"Child": children, "String": [{"Node Index": banc_query, "Name": "Input", "Unknown": 0, "Default Value": ""}]}));
    let normal = sequential(&mut doc, "normal-load-state", &[call], Some(2), true);
    let normal_start = one_shot_end(&mut doc, "normal-load-start", Some(normal));
    let fq = bool_query(&mut doc, "flag", SAVE_WARP_FLAG);
    let gate = bool_selector(&mut doc, "gate", fq, destination, normal_start);
    doc["Nodes"][gate]["Flags"].as_array_mut().unwrap().push(json!("Is Root Node"));
    let pos = child_indices(&doc["Nodes"][sequence]).iter().position(|c| *c == call as i64).unwrap();
    doc["Nodes"][sequence]["Plugs"]["Child"].as_array_mut().unwrap().remove(pos);
    doc["Nodes"][sequence]["Plugs"]["Transition"][0]["Node Index"] = json!(gate);
    crate::ainb::dict_to_binary(&doc)
}

fn module_call(doc: &mut Value, key: &str, name: &str, inputs: Value) -> usize {
    let path = format!("{name}.ainb");
    let mods = doc["Modules"].as_array_mut().unwrap();
    match mods.iter_mut().find(|m| m["Path"] == json!(path)) {
        Some(m) => { let c = m["Instance Count"].as_i64().unwrap_or(0); m["Instance Count"] = json!(c + 1); }
        None => mods.push(json!({"Path": path, "Category": "Sequence", "Instance Count": 1})),
    }
    node(doc, "UserDefined", name, key, json!(["Is Module"]), json!([]), json!({}), inputs, json!({}), json!({}))
}

fn simultaneous(doc: &mut Value, key: &str, children: &[usize]) -> usize {
    node(doc, "Element_Simultaneous", "", key, json!([]), json!([]),
         json!({"Int": [{"Name": "EndPolicy", "Default Value": 0, "Flags": []}, {"Name": "ResultPolicy", "Default Value": 0, "Flags": []}]}),
         json!({}), json!({}), json!({"Child": children.iter().map(|c| json!({"Node Index": c, "Name": ""})).collect::<Vec<_>>()}))
}

fn leave_menu(doc: &mut Value) -> usize {
    let overlay = node(doc, "UserDefined", "SeqOneShotCloseScreen", "close-overlay", json!([]), json!([]), once(),
        json!({"Bool": [param("IsDirect", json!(false), -1)], "String": [param("ScreenName", json!("SystemOverlay_00"), -1)]}), json!({}), json!({}));
    let paused = node(doc, "UserDefined", "SeqQueryGetNonStructGameDataBool", "pre-game-pause", json!(["Is Query"]), json!([]), query_props(),
        json!({"Int": [param("GameDataIndex", json!(-1), -1)], "Bool": [param("IsDirect", json!(true), -1)], "String": [param("GameDataFullName", json!("Sequence_IsPreGamePause"), -1)]}),
        json!({"Bool": [{"Name": "Value", "Is Output": true}]}), json!({}));
    let a = module_call(doc, "leave-pre-game-pause", "ChangePreGamePause.module", json!({"Bool": [param("IsPause", json!(false), -1)]}));
    let b = node(doc, "UserDefined", "SeqOneShotRequestCancelGameScreenCapture", "cancel-capture", json!([]), json!([]), once(),
        json!({"Int": [param("Target", json!(1), -1)], "Bool": [param("IsForce", json!(true), -1)]}), json!({}), json!({}));
    let c = module_call(doc, "game-pause-on", "GamePauseOn.module", json!({}));
    let pause = simultaneous(doc, "game-pause", &[a, b, c]);
    let no_pause = one_shot_end(doc, "no-pause", None);
    let sel = bool_selector(doc, "paused", paused, pause, no_pause);
    simultaneous(doc, "leave-menu", &[overlay, sel])
}

fn select_written_save(doc: &mut Value) -> Result<usize> {
    let caption = node(doc, "UserDefined", "SeqQueryGetNonStructGameDataStruct", "caption", json!(["Is Query"]), json!([]), query_props(),
        json!({"Int": [param("GameDataIndex", json!(-1), -1)], "Bool": [param("IsDirect", json!(false), -1)], "String": [param("GameDataFullName", json!("CaptionData"), -1)]}),
        json!({"Pointer": [{"Name": "Value", "Classname": "const void", "Is Output": true}]}), json!({}));
    let slot = doc["Nodes"][5]["Parameters"]["Inputs"]["Int"].as_array().unwrap().iter().find(|p| p["Name"] == "SlotIndex").and_then(|p| p["Node Index"].as_i64()).unwrap_or(-1);
    if slot < 0 || doc["Nodes"][slot as usize]["Name"] != "SeqQueryGameDataGetManualSaveIndex" { bail!("Unexpected manual save slot query."); }
    let n = doc["Nodes"].as_array().unwrap().len();
    doc["Nodes"][caption]["Plugs"] = json!({"Generic": [{"Node Index": n, "Name": "Value"}]});
    Ok(node(doc, "UserDefined", "SeqOneShotSetGameDataInt", "select", json!([]), json!([slot, caption]), once(),
        json!({"Int": [param("GameDataIndex", json!(-1), -1), param("Value", json!(0), slot)], "String": [param("GameDataName", json!("SelectedSavePathIndex"), -1)],
               "Pointer": [{"Name": "ParentStruct", "Classname": "const void", "Default Value": null, "Node Index": caption, "Output Index": 0, "Flags": []}]}),
        json!({}), json!({"Int": [{"Node Index": slot, "Name": "Value"}]})))
}

fn wait_saves(doc: &mut Value) -> (usize, usize) {
    let inputs = doc["Nodes"].as_array().unwrap().iter().find(|n| n["Name"] == "SeqExecuteWaitAutoSave").map(|n| n["Parameters"]["Inputs"].clone()).unwrap_or(json!({}));
    let auto = node(doc, "UserDefined", "SeqExecuteWaitAutoSave", "wait-auto-save", json!([]), json!([]), json!({}), inputs, json!({}), json!({}));
    let stable = node(doc, "UserDefined", "SeqExecuteWaitCaptionMgrStable", "wait-caption-stable", json!([]), json!([]), json!({}), json!({}), json!({}), json!({}));
    (simultaneous(doc, "wait-auto-save-any", &[auto]), stable)
}

fn patch_save(raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = crate::ainb::load_dict(raw)?;
    {
        let n = &doc["Nodes"];
        let choice = n[0]["Plugs"]["Child"].as_array().unwrap();
        let first: Vec<(Value, Value)> = choice[..2].iter().map(|p| (p.get("Condition").cloned().unwrap_or(Value::Null), p["Node Index"].clone())).collect();
        let ok = first == vec![(json!("Pa_CheckButton_00"), json!(1)), (json!("Pa_CheckButton_01"), json!(12))]
            && n[1]["Plugs"] == json!({"Transition": [{"Node Index": 10, "Transition Type": 1, "Update Post Calc": true}]})
            && child_indices(&n[10]) == vec![54, 25, 27] && child_indices(&n[11]) == vec![35, 23, 56] && child_indices(&n[24]) == vec![15, 31]
            && n[5]["Name"] == "SeqExecuteSaveGameData";
        if !ok { bail!("Unexpected Save module."); }
    }
    let end = node(&mut doc, "Element_StateEnd", "", "end-warp", json!(["Is Root Node"]), json!([]),
        json!({"String": [{"Name": "TransitionCommand", "Default Value": "Warp", "Flags": []}]}), json!({}), json!({}), json!({}));
    let (w1, w2) = wait_saves(&mut doc);
    let lm = leave_menu(&mut doc);
    let on = set_bool(&mut doc, "flag-on", SAVE_WARP_FLAG, true, None);
    let after = sequential(&mut doc, "after-save", &[35, 23, 56, w1, w2, lm, on], Some(end), true);
    let off = set_bool(&mut doc, "flag-off", SAVE_WARP_FLAG, false, None);
    let sel = select_written_save(&mut doc)?;
    let save = sequential(&mut doc, "save", &[off, 54, 25, sel, 27], Some(after), true);
    let start = one_shot_end(&mut doc, "start", Some(save));
    let q = bool_query(&mut doc, "flag", SAVE_WARP_FLAG);
    let warp = bool_selector(&mut doc, "warp", q, start, 1);
    doc["Nodes"][0]["Plugs"]["Child"][0]["Node Index"] = json!(warp);
    let cancel = set_bool(&mut doc, "cancel", SAVE_WARP_FLAG, false, None);
    doc["Nodes"][24]["Plugs"]["Child"].as_array_mut().unwrap().push(json!({"Node Index": cancel, "Name": ""}));
    crate::ainb::dict_to_binary(&doc)
}

fn patch_plus_menu(raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = crate::ainb::load_dict(raw)?;
    {
        let n = &doc["Nodes"];
        let (save, load) = (&n[SAVE_NODE], &n[MENU_LOAD_NODE]);
        let buttons = n[SYSTEM_BUTTONS]["Plugs"]["Child"].as_array().unwrap();
        let other = n[SYSTEM_BUTTONS_OTHER]["Plugs"]["Child"].as_array().unwrap();
        let expected: Vec<Value> = (0..5).map(|i| json!(format!("Pa_System_00/Pa_Button_0{i}"))).collect();
        let mut tn: Vec<String> = save["Plugs"]["Transition"].as_array().unwrap().iter().map(|p| p["Transition Name"].as_str().unwrap_or("").to_string()).collect();
        tn.sort();
        let conds = |v: &[Value]| -> Vec<Value> { v[..v.len() - 1].iter().map(|p| p.get("Condition").cloned().unwrap_or(Value::Null)).collect() };
        let ok = save["Name"] == "Save.module" && load["Name"] == "_LocalModule_bde133631675.module" && tn == ["No", "Yes"]
            && conds(buttons) == expected && buttons.last().unwrap()["Is Default"] == json!(true)
            && conds(other) == expected && other.last().unwrap()["Is Default"] == json!(true)
            && buttons[0]["Node Index"] == json!(53)
            && n[53]["Plugs"] == json!({"Transition": [{"Node Index": SAVE_NODE, "Transition Type": 1, "Update Post Calc": true}]});
        if !ok { bail!("Unexpected PlusMenu module."); }
    }
    doc["Nodes"][SAVE_NODE]["Plugs"]["Transition"].as_array_mut().unwrap()
        .push(json!({"Node Index": MENU_LOAD_NODE, "Transition Type": 0, "Update Post Calc": true, "Transition Name": "Warp"}));
    let request = set_bool(&mut doc, "request", SAVE_WARP_FLAG, true, None);
    doc["Nodes"][request]["Plugs"] = doc["Nodes"][53]["Plugs"].clone();
    let bp = format!("Pa_System_00/{NEW_BUTTON}");
    let b = doc["Nodes"][SYSTEM_BUTTONS]["Plugs"]["Child"].as_array_mut().unwrap();
    let l = b.len();
    b.insert(l - 1, json!({"Node Index": request, "Name": "", "Condition": bp}));
    let o = doc["Nodes"][SYSTEM_BUTTONS_OTHER]["Plugs"]["Child"].as_array_mut().unwrap();
    let first = o[0]["Node Index"].clone();
    let l = o.len();
    o.insert(l - 1, json!({"Node Index": first, "Name": "", "Condition": bp}));
    crate::ainb::dict_to_binary(&doc)
}

fn rewire_on_load(raw: &[u8]) -> Result<Vec<u8>> {
    let doc = crate::ainb::load_dict(raw)?;
    let nodes = doc["Nodes"].as_array().unwrap();
    let label = |i: usize| -> String { let n = nodes[i]["Name"].as_str().unwrap_or(""); if n.is_empty() { nodes[i]["Node Type"].as_str().unwrap_or("").into() } else { n.into() } };
    if nodes.len() != 131 || ON_LOAD_NAMES.iter().any(|(i, n)| label(*i) != *n) { bail!("Unexpected OnLoadBancParam module."); }
    let marker = nodes[71]["Plugs"]["Child"].as_array().unwrap();
    if nodes[43]["Parameters"]["Inputs"]["String"][0]["Default Value"] != ALWAYS_START || child_indices(&nodes[71]) != vec![11, 76]
        || marker[0].get("Condition") != Some(&json!("")) || nodes[76]["Queries"] != json!([75]) { bail!("Unexpected OnLoadBancParam wiring."); }
    let mut result = raw.to_vec();
    for (n, position, vanilla, new) in ON_LOAD_REWIRING {
        let plug = &nodes[n]["Plugs"]["Child"][position];
        let at = child_plug(raw, n, position)?;
        if plug["Name"] != "False" || plug["Node Index"] != json!(vanilla) || i32::from_le_bytes(raw[at..at + 4].try_into().unwrap()) != vanilla {
            bail!("Unexpected OnLoadBancParam wiring.");
        }
        result[at..at + 4].copy_from_slice(&new.to_le_bytes());
    }
    Ok(result)
}

fn set_always_start(raw: &[u8], value: bool) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    if doc.root.contains(ALWAYS_START) { bail!("GameBancParam already sets {ALWAYS_START}"); }
    doc.root.set(ALWAYS_START, Node::Bool(value));
    Ok(byml::dump(&doc))
}

/// Every resource of the save warp. `read`: raw resource; `read_archive`: decompressed archive.
pub fn patch_save_warp(read: &dyn Fn(&str) -> Result<Vec<u8>>, messages: &[String], read_archive: &(dyn Fn(&str) -> Result<Vec<u8>> + Sync)) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::new();
    files.insert(ON_LOAD_MODULE.to_string(), rewire_on_load(&read(ON_LOAD_MODULE)?)?);
    files.insert(SAVE_MODULE.to_string(), patch_save(&read(SAVE_MODULE)?)?);
    files.insert(PLUS_MENU_MODULE.to_string(), patch_plus_menu(&read(PLUS_MENU_MODULE)?)?);
    files.insert(MENU_LOAD_MODULE.to_string(), patch_menu_load(&read(MENU_LOAD_MODULE)?)?);
    files.insert(LAYOUT_ARCHIVE.to_string(), patch_layout_archive(&read_archive(LAYOUT_ARCHIVE)?)?);
    files.extend(crate::parallel::map(messages, |path| Ok::<_, anyhow::Error>((path.clone(), add_button_text(&read_archive(path)?)?)), |_| {})?);
    let zones = zones();
    let mut parents: BTreeMap<String, Option<String>> = BTreeMap::new();
    for name in zones.iter().chain(VANILLA_LOAD.iter()) {
        let doc = byml::load(&read(&banc_param(name))?)?;
        let parent = doc.root.get("$parent").and_then(|p| p.as_str()).filter(|p| !p.is_empty())
            .map(|p| p.rsplit('/').next().unwrap().split('.').next().unwrap().to_string());
        parents.insert(name.to_string(), parent);
    }
    for name in &zones { files.insert(banc_param(name), set_always_start(&read(&banc_param(name))?, true)?); }
    for name in VANILLA_LOAD {
        let mut ancestor = parents[name].clone();
        while let Some(a) = &ancestor { if zones.contains(&a.as_str()) { break; } ancestor = parents.get(a).cloned().flatten(); }
        if ancestor.is_some() { files.insert(banc_param(name), set_always_start(&read(&banc_param(name))?, false)?); }
    }
    Ok(files)
}
