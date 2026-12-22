//! First-collection rewards of repeatable sources (pots, grass, rocks, crates, hives, trees),
//! shuffled shop shelves and the Lake Hylia letter (patching/repeatable_adapter.py).
use crate::catalog::hashing::murmur3;
use crate::formats::byml::{self, Node};
use crate::game::item_forms::*;
use crate::game::item_packs::{add_rsdb_rows, dump_root, map, ReadPack, Tables};
use crate::game::remake_world::Maps;
use crate::patching::item_build::{bump, ainb_default, copy_ref, get, instrument_pickup_event, put, stable_guid, ReadRaw};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const REPEATABLE: [&str; 6] = ["pots", "bushes", "rocks", "crates", "beehives", "trees"];
const EVENT_PACK: &str = "Pack/AI.Global.Product.111.pack.zs";
const EVENT_MEMBER: &str = "AI/PouchContent.event.root.ainb";
const DROP_AI_MEMBER: &str = "AI/DropItem.root.ainb";
const DROP_AI_INFO: &str = "?AI/AIInfo/DropItem.engine__actor__AIInfo.bgyml";
const HANDOVER_AI_MEMBER: &str = "AI/Weapon_PoeCantera.root.ainb";
const DROP_BLACKBOARD: &str = "Component/Blackboard/BlackboardParamTable/Drop.engine__component__BlackboardParamTable.bgyml";
const DROP_PARAM_DEFAULT: &str = "Work/Component/DropParam/Default.game__component__DropParam.gyml";
const RUPEE_DROP_TYPE: u32 = 995674644;
const ACTOR_DROP_TYPE: u32 = 126134492;
const LARGE_GET_TYPE: u32 = 1746592023;
const MEDIUM_GET_TYPE: u32 = 1027255402;
const MINOR_LARGE_PREFIXES: &[&str] = &["Item_BombchuBundle_"];
const MINOR_PREFIXES: &[&str] = &["TBox_Rupee_", "TBox_ArrowBundle_", "TBox_DekuNutBundle", "TBox_DekuSeedBundle",
    "Item_BombBundle_", "Item_DekuStickBundle_", "Item_BombchuBundle_", "Tbox_MagicJar_", "Item_ScrubBusinessSeed"];
const MINOR_ACTORS: &[&str] = &["Obj_Heart"];
pub const SHOP_ONCE_PREFIX: &str = "Shop_RandoOnce_";
const SHOP_AI_MEMBER: &str = "AI/Shop_Item_Base.root.ainb";
const SHOP_EVENT_MEMBER: &str = "AI/NpcCommon.event.root.ainb";
const SOLD_OUT_BOARD: &str = "Shop_Board_SoldOut";
const BOARD_BACK: f64 = 0.25;

fn s(v: &Value) -> &str { v.as_str().unwrap_or("") }
fn arr(v: &Value) -> &[Value] { v.as_array().map(|a| a.as_slice()).unwrap_or(&[]) }
fn has(v: &Value, k: &str) -> bool { v.as_object().map(|o| o.contains_key(k)).unwrap_or(false) }
fn sha_hex(t: &str) -> String { hex::encode(Sha256::digest(t.as_bytes())) }

pub fn is_minor_reward(canonical: &str) -> bool { MINOR_ACTORS.contains(&canonical) || MINOR_PREFIXES.iter().any(|p| canonical.starts_with(p)) }
fn get_type(canonical: &str) -> Option<u32> {
    if is_minor_reward(canonical) { return if MINOR_LARGE_PREFIXES.iter().any(|p| canonical.starts_with(p)) { Some(MEDIUM_GET_TYPE) } else { None }; }
    Some(LARGE_GET_TYPE)
}

// ---------------------------------------------------------------- records
/// Give repeatable rewards and the shuffled letter their own saved checks (before the map patches).
pub fn prepare_repeatables(plan: &mut Value, maps: &Maps) -> Result<Vec<Value>> {
    let mut records = vec![];
    let count = arr(&plan["placements"]).len();
    for i in 0..count {
        let placement = plan["placements"][i].clone();
        let previous = s(&placement["after"]).to_string();
        let source = s(&placement["source"]);
        let shop = source == "shop" && previous.starts_with(SHOP_PREFIX);
        let placed = source == "quest" && s(&placement["before"]) == "Obj_Bottle_Letter";
        if !REPEATABLE.contains(&source) && !shop && !placed { continue; }
        let canonical = if is_derived(&previous) { Some(canonical_of(&previous)?) } else { world_canonical(&previous).map(String::from) };
        let Some(canonical) = canonical else { bail!("Repeatable reward without a known native form: {previous}") };
        let id = s(&placement["id"]).to_string();
        let key = sha_hex(&id)[..16].to_string();
        let actor = format!("{}{key}", if shop { SHOP_ONCE_PREFIX } else { "Obj_RandoOnce_" });
        let flag = format!("Rando.Check.{key}");
        let mut variants = vec![];
        if !shop {
            for patch in arr(&placement["patches"]) {
                if has(patch, "event") || arr(&patch["path"]).first().map(s) != Some("Actors") { bail!("Repeatable source without a proven physical actor."); }
                let resource = s(&patch["resource"]);
                let index = patch["path"][1].as_u64().unwrap_or(0) as usize;
                let original = &maps.get(resource).ok_or_else(|| anyhow!("map {resource}"))?.root["Actors"][index];
                let presence = &original["Presence"];
                let native_once = crate::pyv::truthy(presence) && presence["IsNegation"] == json!(true)
                    && s(&presence["FlagName"]).ends_with("_IsCrushed");
                if crate::pyv::truthy(presence) && !native_once { bail!("Conditional presence cannot be combined for {id}"); }
                let dynamic = if original["Dynamic"].is_object() { original["Dynamic"].clone() } else { json!({}) };
                variants.push(json!({"resource": resource, "index": index, "native_once": native_once,
                    "source": original["Gyaml"], "drop_actor": dynamic["Drop__DropActor"], "drop_table": dynamic["Drop__DropTable"]}));
            }
        }
        let mut record = json!({"id": id, "actor": actor, "canonical": canonical,
            "kind": if shop { "shop" } else if placed { "placed" } else { "pickup" },
            "underwater": crate::pyv::truthy(&placement["underwater"]) && !shop,
            "original_reward_actor": previous, "flag": flag, "flag_hash": murmur3(&flag),
            "event_filename": format!("RandoOnce_{key}.event.root"), "variants": variants});
        if shop {
            let mut shelves = vec![];
            for patch in arr(&placement["patches"]) {
                if has(patch, "event") || arr(&patch["path"]).first().map(s) != Some("Actors") { continue; }
                let resource = s(&patch["resource"]);
                let index = patch["path"][1].as_u64().unwrap_or(0);
                let digest = Sha256::digest(format!("{id}/sold-out/{resource}/{index}").as_bytes());
                let board = u64::from_le_bytes(digest[..8].try_into().unwrap());
                shelves.push(json!({"resource": resource, "index": index, "shelf": placement["before"], "board_hash": board}));
            }
            record["shelves"] = Value::Array(shelves);
        }
        plan["placements"][i]["after"] = json!(actor);
        plan["placements"][i]["reward_actor"] = json!(previous);
        plan["placements"][i]["first_collect_flag"] = json!(flag);
        if plan.get("matches").and_then(|m| m.get(&id)).is_some() { plan["matches"][&id]["first_collect_flag"] = json!(flag); }
        records.push(record);
    }
    Ok(records)
}

// ---------------------------------------------------------------- AINB instrumentation
fn ni(n: &Value) -> i64 { n["Node Index"].as_i64().unwrap_or(-1) }
fn upd(target: &mut Value, items: Value) { if let (Some(t), Value::Object(m)) = (target.as_object_mut(), items) { for (k, v) in m { t.insert(k, v); } } }

fn flag_setter(index: usize, flag: &str, guid: &str) -> Value {
    json!({"Node Type": "UserDefined", "Node Index": index, "Name": "OneShotSetNonStructGameDataBool", "GUID": guid,
        "Flags": [], "Queries": [], "Attachments": [],
        "Properties": {"Bool": [{"Name": "ExecuteEveryFrame", "Default Value": false, "Flags": []}]},
        "Parameters": {"Inputs": {"Int": [ainb_default("GameDataIndex", json!(-1))], "Bool": [ainb_default("Value", json!(true))],
            "String": [ainb_default("GameDataFullName", json!(flag))]}, "Outputs": {}},
        "XLink Actions": [], "Plugs": {}})
}

fn retarget(value: &mut Value, old: i64, new: i64) {
    match value {
        Value::Object(m) => for (k, item) in m.iter_mut() {
            if k == "Node Index" && item.as_i64() == Some(old) && !item.is_boolean() { *item = json!(new); } else { retarget(item, old, new); }
        },
        Value::Array(a) => for item in a.iter_mut() {
            if item.is_i64() && item.as_i64() == Some(old) { *item = json!(new); } else { retarget(item, old, new); }
        },
        _ => {}
    }
}

fn refers(value: &Value, index: i64) -> bool {
    match value {
        Value::Object(m) => m.get("Node Index").and_then(|v| v.as_i64()) == Some(index) || m.values().any(|v| refers(v, index)),
        Value::Array(a) => a.iter().any(|v| refers(v, index)),
        _ => false,
    }
}

fn as_command(node: &Value) -> Option<String> {
    let mut values: Vec<&Value> = arr(&node["Properties"]["String"]).iter().collect();
    values.extend(arr(&node["Parameters"]["Inputs"]["String"]).iter());
    values.into_iter().find(|p| p["Name"] == "ASCommand").map(|p| s(&p["Default Value"]).to_string())
}

/// Python `from_dict(document)` then the original blackboard restored, written.
fn build_with_blackboard(document: &Value, raw: &[u8]) -> Result<Vec<u8>> {
    let original = crate::ainb::Ainb::from_binary(raw)?;
    let mut out = crate::ainb::Ainb::from_dict(document)?;
    out.blackboard = original.blackboard;
    out.to_binary()
}

fn shop_stock_restore(raw: &[u8], nodes: &mut Vec<Value>, flag: &str, seller: i64, slot: i64) -> Result<i64> {
    let doc = crate::ainb::load_dict(raw)?;
    let source = arr(&doc["Nodes"]).to_vec();
    let entries: Vec<&Value> = source.iter().filter(|n| n["Name"] == "EventTriggerAddShopItemSoldNum").collect();
    if entries.len() != 1 { bail!("Unexpected native shop sold counter graph."); }
    let children = arr(&entries[0]["Plugs"]["Child"]);
    if children.len() != 1 { bail!("Unexpected native shop sold counter graph."); }
    let action = ni(&children[0]);
    let mut replacements: Vec<(i64, i64)> = vec![];
    let mut pending = vec![action];
    let mut reachable: Vec<(i64, Value)> = vec![];
    while let Some(index) = pending.pop() {
        if reachable.iter().any(|(i, _)| *i == index) || replacements.iter().any(|(i, _)| *i == index) { continue; }
        let node = &source[index as usize];
        if node["Name"] == "QueryGenericGetOwnActorLink" { replacements.push((index, seller)); }
        else if node["Name"] == "QueryGetNonStructGameDataInt" {
            if node["Parameters"]["Inputs"]["String"][0]["Default Value"] != "Shop_SelectItemIndex" { bail!("Unexpected shop sold counter index."); }
            replacements.push((index, slot));
        } else {
            reachable.push((index, node.clone()));
            for q in arr(&node["Queries"]) { pending.push(q.as_i64().unwrap_or(-1)); }
        }
    }
    let names: BTreeSet<String> = reachable.iter().map(|(_, n)| s(&n["Name"]).to_string()).collect();
    let want: BTreeSet<String> = ["OneShotAddGameDataInt", "QueryFormatStringFromInt", "QueryGetGameDataStruct", "QueryGenericGetActorName", "QueryGetNonStructGameDataStruct"].iter().map(|x| x.to_string()).collect();
    if names != want || replacements.len() != 2 { bail!("Unexpected native shop sold counter graph."); }
    let base = nodes.len() as i64;
    let indices: Vec<(i64, i64)> = reachable.iter().enumerate().map(|(i, (old, _))| (*old, base + i as i64)).collect();
    let mut mapping: Vec<(i64, i64)> = indices.clone();
    for (k, v) in &replacements { match mapping.iter_mut().find(|(a, _)| a == k) { Some(x) => x.1 = *v, None => mapping.push((*k, *v)) } }
    for (old, template) in &reachable {
        let mut node = template.clone();
        node["Plugs"] = json!({});
        for part in ["Queries", "Parameters"] {
            for (before, after) in &mapping { retarget(&mut node[part], *before, -after - 1000); }
            for (_, after) in &mapping { retarget(&mut node[part], -after - 1000, *after); }
        }
        node["Node Index"] = json!(indices.iter().find(|(o, _)| o == old).unwrap().1);
        node["GUID"] = json!(stable_guid(&format!("{flag}/restore-stock/{old}")));
        nodes.push(node);
    }
    Ok(indices.iter().find(|(o, _)| *o == action).unwrap().1)
}

/// Clone the shop item AI so that a shelf is bought once.
pub fn instrument_shop_ai(raw: &[u8], flag: &str, filename: &str, shop_event_raw: &[u8]) -> Result<Vec<u8>> {
    let original = crate::ainb::load_dict(raw)?;
    let mut document = original.clone();
    if document["Version"].as_i64() != Some(0x408) { bail!("Unexpected AINB version for the shop item AI."); }
    let mut nodes = arr(&document["Nodes"]).to_vec();
    let only = |nodes: &Vec<Value>, name: &str| -> Result<i64> {
        let f: Vec<&Value> = nodes.iter().filter(|n| n["Name"] == name).collect();
        if f.len() != 1 { bail!("Shop item AI: {name} ambiguous or missing."); }
        Ok(ni(f[0]))
    };
    let put_ix = only(&nodes, "ExecuteShopItemPutInPouch")?;
    let sold_out = only(&nodes, "QueryShopItemIsSoldOut")?;
    let template = nodes[only(&nodes, "QueryGetNonStructGameDataBool")? as usize].clone();
    let parent_of = |nodes: &Vec<Value>, index: i64| -> Result<usize> {
        let f: Vec<usize> = nodes.iter().enumerate().filter(|(_, n)| arr(&n["Plugs"]["Child"]).iter().any(|p| ni(p) == index)).map(|(i, _)| i).collect();
        if f.len() != 1 || nodes[f[0]]["Node Type"] != "Element_Simultaneous" { bail!("Shop item AI: purchase step without a simultaneous parent."); }
        Ok(f[0])
    };
    let demo: Vec<i64> = nodes.iter().filter(|n| n["Name"] == "ExecuteASPlay" && as_command(n).as_deref() == Some("Rotate_GetDemo")).map(ni).collect();
    if demo.len() != 1 { bail!("Shop item AI: get demo ambiguous or missing."); }
    let parents = [parent_of(&nodes, demo[0])?, parent_of(&nodes, put_ix)?];
    let (setter_index, query_index) = (nodes.len(), nodes.len() + 1);
    let setter = flag_setter(setter_index, flag, &stable_guid(&format!("{flag}/bought")));
    let readers: Vec<usize> = nodes.iter().enumerate().filter(|(_, n)| ni(n) != sold_out
        && (arr(&n["Queries"]).iter().any(|q| q.as_i64() == Some(sold_out)) || refers(&n["Parameters"], sold_out))).map(|(i, _)| i).collect();
    if readers.is_empty() { bail!("Shop item AI: sold out state not read."); }
    for &r in &readers {
        for part in ["Queries", "Parameters", "Plugs"] {
            if nodes[r].get(part).is_some() { retarget(&mut nodes[r][part], sold_out, query_index as i64); }
        }
    }
    let mut query = template.clone();
    upd(&mut query, json!({"Node Index": query_index, "GUID": stable_guid(&format!("{flag}/sold-out")), "Queries": [], "Plugs": {}}));
    query["Parameters"]["Inputs"]["String"] = json!([ainb_default("GameDataFullName", json!(flag))]);
    for &p in &parents { nodes[p]["Plugs"]["Child"].as_array_mut().unwrap().push(json!({"Node Index": setter_index, "Name": ""})); }
    let selectors: Vec<usize> = readers.iter().copied().filter(|r| nodes[*r]["Node Type"] == "Element_BoolSelector").collect();
    if selectors.len() != 1 { bail!("Shop item AI: sold out visibility ambiguous or missing."); }
    let sel = selectors[0];
    let branch_pos = arr(&nodes[sel]["Plugs"]["Child"]).iter().position(|p| p["Name"] == "True");
    let Some(branch_pos) = branch_pos.filter(|bp| nodes[ni(&nodes[sel]["Plugs"]["Child"][*bp]) as usize]["Name"] == "OneShotGameModelControllerSetVisible") else { bail!("Shop item AI: sold out branch not recognised.") };
    let sel_index = ni(&nodes[sel]);
    let put_parent = parents[1];
    let kept: Vec<Value> = arr(&nodes[put_parent]["Plugs"]["Child"]).iter().filter(|p| ni(p) != sel_index).cloned().collect();
    nodes[put_parent]["Plugs"]["Child"] = Value::Array(kept);
    let native_index = nodes.len() + 2;
    nodes.push(setter);
    nodes.push(query);
    let mut native = nodes[sel].clone();
    upd(&mut native, json!({"Node Index": native_index, "GUID": stable_guid(&format!("{flag}/native-sold-out")), "Queries": [sold_out],
        "Attachments": [], "Flags": [], "XLink Actions": []}));
    native["Parameters"] = json!({"Inputs": {"Bool": [{"Name": "Input", "Default Value": false, "Node Index": sold_out, "Output Index": 0, "Flags": []}]}, "Outputs": {}});
    let hidden_index = ni(&nodes[sel]["Plugs"]["Child"][branch_pos]);
    nodes[sel]["Plugs"]["Child"][branch_pos]["Node Index"] = json!(native_index);
    nodes.push(native);
    let seller = only(&nodes, "QueryActorGetReferenceLinkSrcActor")?;
    let slot = only(&nodes, "QueryBlackboardGetS32")?;
    let restore = shop_stock_restore(shop_event_raw, &mut nodes, flag, seller, slot)?;
    let sequence_index = nodes.len();
    nodes.push(json!({"Node Type": "Element_Sequential", "Node Index": sequence_index, "Name": "",
        "GUID": stable_guid(&format!("{flag}/restore-and-hide")), "Flags": [], "Queries": [], "Attachments": [],
        "Properties": {}, "Parameters": {"Inputs": {}, "Outputs": {}}, "XLink Actions": [],
        "Plugs": {"Child": [{"Node Index": restore, "Name": ""}, {"Node Index": hidden_index, "Name": ""}]}}));
    nodes[native_index]["Plugs"] = json!({"Generic": [{"Node Index": sold_out, "Name": "Input", "Unknown 1": 0, "Unknown 2": 0}],
        "Child": [{"Node Index": hidden_index, "Name": "True"}, {"Node Index": sequence_index, "Name": "False"}]});
    document["Nodes"] = Value::Array(nodes);
    document["Filename"] = json!(filename);
    let binary = build_with_blackboard(&document, raw)?;
    if crate::ainb::load_dict(&binary)?["Commands"] != original["Commands"] { bail!("Shop item AI commands changed unexpectedly."); }
    Ok(binary)
}

fn bool_selector(template: &Value, index: usize, guid: &str, query_index: usize, true_index: usize, false_index: usize) -> Value {
    let mut selector = template.clone();
    upd(&mut selector, json!({"Node Index": index, "GUID": guid, "Queries": [query_index], "Attachments": [], "Flags": [], "XLink Actions": []}));
    selector["Parameters"] = json!({"Inputs": {"Bool": [{"Name": "Input", "Default Value": false, "Node Index": query_index, "Output Index": 0, "Flags": []}]}, "Outputs": {}});
    selector["Plugs"] = json!({"Generic": [{"Node Index": query_index, "Name": "Input", "Unknown 1": 0, "Unknown 2": 0}],
        "Child": [{"Node Index": true_index, "Name": "True"}, {"Node Index": false_index, "Name": "False"}]});
    selector
}

/// Clone the native drop AI so that a pickup spawned after its check is not a reward.
pub fn instrument_drop_ai(raw: &[u8], flag: &str, filename: &str, event_raw: &[u8], mark_on_spawn: Option<&str>, restore_raw: Option<&[u8]>) -> Result<Vec<u8>> {
    let original = crate::ainb::load_dict(raw)?;
    let mut document = original.clone();
    if document["Version"].as_i64() != Some(0x408) { bail!("Unexpected AINB version for the drop AI."); }
    let mut nodes = arr(&document["Nodes"]).to_vec();
    let roots: Vec<i64> = arr(&document["Commands"]).iter().filter(|c| c["Name"] == "Root").map(|c| c["Root Node Index"].as_i64().unwrap_or(-1)).collect();
    if roots.len() != 1 || nodes[roots[0] as usize]["Node Type"] != "Element_Simultaneous" { bail!("Drop AI: root not recognised."); }
    let starts: Vec<usize> = arr(&nodes[roots[0] as usize]["Plugs"]["Child"]).iter().map(|p| ni(p) as usize).filter(|i| nodes[*i]["Node Type"] == "Element_Sequential").collect();
    if starts.len() != 1 || arr(&nodes[starts[0]]["Properties"]["Bool"]).iter().any(|p| p["Name"] == "IsLoop" && p["Default Value"] == true) {
        bail!("Drop AI: start-up sequence ambiguous or missing.");
    }
    let start = starts[0];
    let templates = arr(&crate::ainb::load_dict(event_raw)?["Nodes"]).to_vec();
    let native = |source: &[Value], name: &str| -> Result<Value> {
        let f: Vec<&Value> = source.iter().filter(|n| n["Name"] == name).collect();
        if f.len() != 1 { bail!("Drop AI: {name} ambiguous or missing."); }
        Ok(f[0].clone())
    };
    let n0 = nodes.len();
    let (query_index, gone_index, noop_index, selector_index) = (n0, n0 + 1, n0 + 2, n0 + 3);
    let mut query = native(&templates, "QueryGetNonStructGameDataBool")?;
    upd(&mut query, json!({"Node Index": query_index, "GUID": stable_guid(&format!("{flag}/drop-collected")), "Queries": [], "Plugs": {}}));
    query["Parameters"]["Inputs"]["String"] = json!([ainb_default("GameDataFullName", json!(flag))]);
    if let Some(props) = query["Properties"]["Bool"].as_array_mut() { for p in props { if p["Name"] == "OutputOnlyOnEnter" { p["Default Value"] = json!(true); } } }
    let mut handover = vec![];
    let gone;
    let mut reserve_t = Value::Null;
    match restore_raw {
        None => {
            let mut g = native(&templates, "OneShotGenericDeleteThisActor")?;
            upd(&mut g, json!({"Node Index": gone_index, "GUID": stable_guid(&format!("{flag}/drop-delete"))}));
            if let Some(props) = g["Properties"]["Bool"].as_array_mut() { for p in props { if p["Name"] == "IsFade" { p["Default Value"] = json!(false); } } }
            gone = g;
        }
        Some(rr) => {
            let restore = arr(&crate::ainb::load_dict(rr)?["Nodes"]).to_vec();
            let mut reserve = native(&restore, "OneShotDropReserveDropItemCreate")?;
            let mut death = native(&restore, "OneShotDeathRequestDeath")?;
            if death["Parameters"]["Inputs"]["Int"][0].get("Node Index").and_then(|v| v.as_i64()).unwrap_or(-1) != -1 { bail!("Drop AI: the native death request has no fixed reason."); }
            let (reserve_index, death_index) = (selector_index + 1, selector_index + 2);
            let mut g = nodes[start].clone();
            upd(&mut g, json!({"Node Index": gone_index, "GUID": stable_guid(&format!("{flag}/drop-vanilla")), "Queries": [],
                "Attachments": [], "Flags": [], "XLink Actions": [],
                "Plugs": {"Child": [{"Node Index": reserve_index, "Name": ""}, {"Node Index": death_index, "Name": ""}]}}));
            reserve_t = reserve.clone();
            upd(&mut reserve, json!({"Node Index": reserve_index, "GUID": stable_guid(&format!("{flag}/drop-reserve"))}));
            upd(&mut death, json!({"Node Index": death_index, "GUID": stable_guid(&format!("{flag}/drop-death"))}));
            handover = vec![reserve, death];
            gone = g;
        }
    }
    let noop_template = nodes.iter().find(|n| n["Name"] == "OneshotDoNothing").cloned().ok_or_else(|| anyhow!("Drop AI: no noop"))?;
    let selector_template = nodes.iter().find(|n| n["Node Type"] == "Element_BoolSelector").cloned().ok_or_else(|| anyhow!("Drop AI: no selector"))?;
    let mut noop = noop_template.clone();
    upd(&mut noop, json!({"Node Index": noop_index, "GUID": stable_guid(&format!("{flag}/drop-keep"))}));
    if restore_raw.is_some() {
        // The reserve node copy: the same one-shot properties, renamed to the setter.
        noop = reserve_t.clone();
        upd(&mut noop, json!({"Node Index": noop_index, "Name": "OneShotDropSetDropValid", "GUID": stable_guid(&format!("{flag}/drop-disable")), "Queries": [], "Plugs": {}}));
        noop["Parameters"] = json!({"Inputs": {"Bool": [ainb_default("IsValid", json!(false))]}, "Outputs": {}});
    }
    let selector = bool_selector(&selector_template, selector_index, &stable_guid(&format!("{flag}/drop-once")), query_index, gone_index, noop_index);
    nodes[start]["Plugs"]["Child"].as_array_mut().unwrap().insert(0, json!({"Node Index": selector_index, "Name": ""}));
    nodes.extend([query, gone, noop, selector]);
    nodes.extend(handover);
    if let Some(canonical) = mark_on_spawn {
        let n = nodes.len();
        let (can_index, setter_index, skip_index, mark_index) = (n, n + 1, n + 2, n + 3);
        let mut can_add = native(&templates, "QueryPouchMgrIsEnablePushToPouch")?;
        upd(&mut can_add, json!({"Node Index": can_index, "GUID": stable_guid(&format!("{flag}/drop-can-add")), "Queries": [], "Plugs": {}}));
        can_add["Parameters"]["Inputs"] = json!({"String": [ainb_default("ActorName", json!(canonical))]});
        let mut skip = noop_template.clone();
        upd(&mut skip, json!({"Node Index": skip_index, "GUID": stable_guid(&format!("{flag}/drop-mark-later"))}));
        nodes.push(can_add);
        nodes.push(flag_setter(setter_index, flag, &stable_guid(&format!("{flag}/drop-mark"))));
        nodes.push(skip);
        nodes.push(bool_selector(&selector_template, mark_index, &stable_guid(&format!("{flag}/drop-mark-if-room")), can_index, setter_index, skip_index));
        nodes[start]["Plugs"]["Child"].as_array_mut().unwrap().insert(1, json!({"Node Index": mark_index, "Name": ""}));
    }
    document["Nodes"] = Value::Array(nodes);
    document["Filename"] = json!(filename);
    let binary = build_with_blackboard(&document, raw)?;
    if crate::ainb::load_dict(&binary)?["Commands"] != original["Commands"] { bail!("Drop AI commands changed unexpectedly."); }
    Ok(binary)
}

// ---------------------------------------------------------------- packs
fn drop_item(actor: &str, kind: u32) -> Node {
    map(vec![("BadLuckValueRate", Node::Float(1.0)), ("DropActorName", Node::str(&format!("Work/Actor/{actor}.engine__actor__ActorParam.gyml"))),
        ("DropCreateCount", Node::U32(1)), ("DropProbability", Node::Int(100)), ("IsReplace", Node::Bool(true)),
        ("MostDepletedResource", Node::Arr(vec![])), ("Type", Node::U32(kind))])
}

/// Drop component giving what the record's source drops in the game: (files, DropRef).
fn vanilla_drop_files(record: &Value, read_pack: ReadPack) -> Result<(Pack, Option<String>)> {
    let variants: Vec<&Value> = arr(&record["variants"]).iter().filter(|v| crate::pyv::truthy(&v["source"])).collect();
    let Some(vanilla) = variants.first() else { return Ok((vec![], None)) };
    if !(vanilla["drop_table"].is_null() || vanilla["drop_table"] == "") { return Ok((vec![], None)); }
    let source_name = s(&vanilla["source"]);
    let Some(source) = read_pack(source_name)? else { return Ok((vec![], None)) };
    let components = resolve_components(&source, source_name)?;
    let Some(r) = components.iter().find(|(k, _)| k == "DropRef").and_then(|(_, v)| v.as_str()).map(String::from) else { return Ok((vec![], None)) };
    if pack_path(&r).map(|p| get(&source, &p).is_none()).unwrap_or(true) || get(&source, DROP_BLACKBOARD).is_none() { return Ok((vec![], None)); }
    let mut files: Pack = vec![(DROP_BLACKBOARD.to_string(), get(&source, DROP_BLACKBOARD).unwrap().clone())];
    let actor = s(&vanilla["drop_actor"]);
    if actor.is_empty() {
        copy_ref(&source, &r, &mut files)?;
        let mut path = pack_path(&r);
        while let Some(p) = path.filter(|p| get(&source, p).is_some()) {
            let document = byml::load(get(&source, &p).unwrap())?.root;
            for table in document.get("DropTableResourceList").and_then(|v| v.as_arr()).cloned().unwrap_or_default() {
                let t = table.as_str().unwrap_or("");
                let Some(tp) = pack_path(t).filter(|tp| get(&source, tp).is_some()) else { return Ok((vec![], None)) };
                copy_ref(&source, t, &mut files)?;
                for sub in byml::load(get(&source, &tp).unwrap())?.root.get("SubTableList").and_then(|v| v.as_arr()).cloned().unwrap_or_default() {
                    if let Some(sr) = sub.as_str() { copy_ref(&source, sr, &mut files)?; }
                }
            }
            path = document.get("$parent").and_then(|v| v.as_str()).and_then(pack_path);
        }
        return Ok((files, Some(r)));
    }
    copy_ref(&source, DROP_PARAM_DEFAULT, &mut files)?;
    let name = format!("RandoVanilla_{actor}");
    let sub = format!("Work/Drop/DropSubTable/{name}.game__drop__DropSubTable.gyml");
    let table = format!("Work/Drop/DropTable/{name}.game__drop__DropTable.gyml");
    let param = format!("Component/DropParam/{name}.game__component__DropParam.bgyml");
    let kind = if actor.starts_with("Obj_Rupee_") { RUPEE_DROP_TYPE } else { ACTOR_DROP_TYPE };
    put(&mut files, &pack_path(&sub).unwrap(), dump_root(map(vec![("Items", Node::Arr(vec![drop_item(actor, kind)]))])));
    put(&mut files, &pack_path(&table).unwrap(), dump_root(map(vec![("DropTableName", Node::str("")), ("SubTableList", Node::Arr(vec![Node::str(&sub)]))])));
    put(&mut files, &param, dump_root(map(vec![("$parent", Node::str(DROP_PARAM_DEFAULT)), ("DropTableResourceList", Node::Arr(vec![Node::str(&table)]))])));
    Ok((files, Some(format!("?{param}"))))
}

fn components_of(document: &mut byml::Document) -> &mut Node { document.root.get_mut("Components").expect("Components") }

/// Unique pickups and event graphs of the records, with their RSDB rows appended to `tables`.
pub fn build_repeatable_packs(records: &[Value], read_pack: ReadPack, read_raw: ReadRaw, tables: &mut Tables, progress: &dyn Fn(&str))
    -> Result<BTreeMap<String, (Vec<u8>, String)>> {
    let mut new = BTreeMap::new();
    if records.is_empty() { return Ok(new); }
    let mut ai: Option<(Vec<u8>, Vec<u8>, Vec<u8>)> = None;
    let mut shop_event: Option<Vec<u8>> = None;
    for (index, record) in records.iter().enumerate() {
        if index % 20 == 0 { progress(&format!("Building first-collection actors: {}/{}", index + 1, records.len())); }
        let actor = s(&record["actor"]);
        let flag = s(&record["flag"]);
        if s(&record["kind"]) == "shop" {
            let standard = s(&record["original_reward_actor"]);
            let (raw, template) = crate::game::item_packs::build_pack(standard, read_pack)?;
            let mut files = byml::sarc(&raw)?;
            let param = format!("Actor/{standard}.engine__actor__ActorParam.bgyml");
            let pos = files.iter().position(|(k, _)| *k == param).ok_or_else(|| anyhow!("shop param"))?;
            let mut document = byml::load(&files.remove(pos).1)?;
            let shop_ai = get(&files, SHOP_AI_MEMBER).cloned().ok_or_else(|| anyhow!("Shop item AI missing from the shop model."))?;
            let root = format!("{actor}.root");
            let ai_info = format!("AI/AIInfo/{actor}.engine__actor__AIInfo.bgyml");
            if shop_event.is_none() { shop_event = Some(get(&byml::sarc(&read_raw(EVENT_PACK)?)?, SHOP_EVENT_MEMBER).cloned().ok_or_else(|| anyhow!("shop event"))?); }
            put(&mut files, &format!("AI/{root}.ainb"), instrument_shop_ai(&shop_ai, flag, &root, shop_event.as_ref().unwrap())?);
            put(&mut files, &ai_info, dump_root(map(vec![("RootAIRef", Node::str(&format!("Work/AI/Root/{root}.ain")))])));
            components_of(&mut document).set("AIInfoRef", Node::str(&format!("?{ai_info}")));
            put(&mut files, &format!("Actor/{actor}.engine__actor__ActorParam.bgyml"), byml::dump(&document));
            new.insert(format!("Pack/Actor/{actor}.pack.zs"), (byml::build_sarc(&files, 8), template));
            alias_rows(tables, standard, actor)?;
            continue;
        }
        if ai.is_none() {
            let global = byml::sarc(&read_raw(EVENT_PACK)?)?;
            let g = |m: &str| get(&global, m).cloned().ok_or_else(|| anyhow!("{m} missing"));
            ai = Some((g(EVENT_MEMBER)?, g(DROP_AI_MEMBER)?, g(HANDOVER_AI_MEMBER)?));
        }
        let (event, drop_ai, handover_ai) = ai.as_ref().unwrap();
        let canonical = s(&record["canonical"]);
        let mut standard = format!("{DROP_PREFIX}{canonical}");
        if crate::pyv::truthy(&record["underwater"]) { standard = underwater_actor(&standard); }
        let (raw, template) = crate::game::item_packs::build_pack(&standard, read_pack)?;
        let mut files = byml::sarc(&raw)?;
        let old_path = format!("Actor/{standard}.engine__actor__ActorParam.bgyml");
        let pos = files.iter().position(|(k, _)| *k == old_path).ok_or_else(|| anyhow!("drop param"))?;
        let mut document = byml::load(&files.remove(pos).1)?;
        let pouch_path = components_of(&mut document).get("PouchContentRef").and_then(|v| v.as_str()).map(|r| r[1..].to_string()).ok_or_else(|| anyhow!("pouch ref"))?;
        let mut pouch = byml::load(get(&files, &pouch_path).ok_or_else(|| anyhow!("pouch"))?)?;
        pouch.root.set("PlayGetEventManyTimes", Node::Bool(!is_minor_reward(canonical)));
        pouch.root.set("IsAutoSaveAfterPlayGet", Node::Bool(true));
        if let Some(t) = get_type(canonical) { pouch.root.set("GetType", Node::U32(t)); }
        let placed = s(&record["kind"]) == "placed";
        if placed {
            pouch.root.set("PlayGetEventManyTimes", Node::Bool(true));
            pouch.root.set("GetType", Node::U32(LARGE_GET_TYPE));
        }
        put(&mut files, &pouch_path, byml::dump(&pouch));
        let event_name = s(&record["event_filename"]);
        let event_member = format!("AI/{event_name}.ainb");
        let event_param = format!("Component/EventPerformerParam/{actor}.engine__component__EventPerformerParam.bgyml");
        put(&mut files, &event_param, dump_root(map(vec![
            ("$parent", Node::str("Work/Component/EventPerformerParam/PouchContent_PickUpItem.engine__component__EventPerformerParam.gyml")),
            ("AlwaysEventMember", Node::Bool(true)), ("UseEventUniqueAin", Node::Bool(true)),
            ("EventUniqueAin", Node::str(&format!("Work/AI/Root/Event/{event_name}.ain")))])));
        components_of(&mut document).set("EventPerformerRef", Node::str(&format!("?{event_param}")));
        let also: Vec<String> = if canonical.starts_with("Item_Soul_") { vec![format!("{}{canonical}", crate::catalog::souls::flag_prefix())] } else { vec![] };
        let minor = is_minor_reward(canonical) && !placed;
        put(&mut files, &event_member, instrument_pickup_event(event, flag, event_name, Some(canonical), &also, !minor)?);
        let mut with_doc = files.clone();
        put(&mut with_doc, &old_path, byml::dump(&document));
        let behaviour = resolve_components(&with_doc, &standard)?;
        if behaviour.iter().find(|(k, _)| k == "AIInfoRef").and_then(|(_, v)| v.as_str()) != Some(DROP_AI_INFO) {
            bail!("First-collection pickup without the native drop AI: {actor}");
        }
        let (drop_files, drop_ref) = vanilla_drop_files(record, read_pack)?;
        for (k, v) in drop_files { put(&mut files, &k, v); }
        if let Some(r) = &drop_ref { components_of(&mut document).set("DropRef", Node::str(r)); }
        let root = format!("{actor}.root");
        let ai_info = format!("AI/AIInfo/{actor}.engine__actor__AIInfo.bgyml");
        put(&mut files, &format!("AI/{root}.ainb"), instrument_drop_ai(drop_ai, flag, &root, event, if minor { Some(canonical) } else { None },
            if drop_ref.is_some() { Some(handover_ai) } else { None })?);
        put(&mut files, &ai_info, dump_root(map(vec![("RootAIRef", Node::str(&format!("Work/AI/Root/{root}.ain")))])));
        components_of(&mut document).set("AIInfoRef", Node::str(&format!("?{ai_info}")));
        put(&mut files, &format!("Actor/{actor}.engine__actor__ActorParam.bgyml"), byml::dump(&document));
        new.insert(format!("Pack/Actor/{actor}.pack.zs"), (byml::build_sarc(&files, 8), template));
        alias_rows(tables, &standard, actor)?;
    }
    Ok(new)
}

fn row_id(r: &Node) -> &str { r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("") }

/// RSDB rows of `actor`: those of the derived reward `standard`, renamed.
fn alias_rows(tables: &mut Tables, standard: &str, actor: &str) -> Result<()> {
    let present = tables.iter().any(|(_, rows)| rows.iter().any(|r| row_id(r) == standard));
    if present {
        let mut scratch: Tables = tables.iter().map(|(n, rows)| (n.clone(), rows.iter().filter(|r| row_id(r) != standard).cloned().collect())).collect();
        add_rsdb_rows(&mut scratch, &[standard.to_string()])?;
        for (name, rows) in &scratch {
            let mut row = rows.iter().find(|r| row_id(r) == standard).cloned().ok_or_else(|| anyhow!("alias row"))?;
            row.set("__RowId", Node::str(actor));
            tables.iter_mut().find(|(n, _)| n == name).unwrap().1.push(row);
        }
    } else {
        add_rsdb_rows(tables, &[standard.to_string()])?;
        for (_, rows) in tables.iter_mut() {
            let row = rows.iter_mut().find(|r| row_id(r) == standard).ok_or_else(|| anyhow!("alias row"))?;
            row.set("__RowId", Node::str(actor));
        }
    }
    for (_, rows) in tables.iter_mut() { rows.sort_by(|a, b| row_id(a).cmp(row_id(b))); }
    Ok(())
}

// ---------------------------------------------------------------- shops and maps
fn hash_of(n: &Node) -> Option<u64> { n.get("Hash").and_then(|v| v.as_u64()) }

/// Put a native sold-out board behind shelf `actors[index]`, linked to it.
fn add_sold_out_board(actors: &mut Vec<Node>, index: usize, ident: u64) -> Result<()> {
    let boards: BTreeSet<u64> = actors.iter().filter(|a| a.get("Gyaml").and_then(|v| v.as_str()) == Some(SOLD_OUT_BOARD)).filter_map(hash_of).collect();
    let shelf = actors[index].clone();
    let links = shelf.get("Links").and_then(|v| v.as_arr()).cloned().unwrap_or_default();
    if links.iter().any(|l| l.get("Name").and_then(|v| v.as_str()) == Some("Reference") && l.get("Dst").and_then(|v| v.as_u64()).map(|d| boards.contains(&d)).unwrap_or(false)) { return Ok(()); }
    let used: BTreeSet<u64> = actors.iter().filter_map(hash_of).collect();
    if used.contains(&ident) { bail!("Sold out board hash collision."); }
    let rotate: Vec<f64> = shelf.get("Rotate").and_then(|v| v.as_arr()).map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or(vec![0.0, 0.0, 0.0]);
    let t = shelf.get("Translate").and_then(|v| v.as_arr()).ok_or_else(|| anyhow!("shelf translate"))?;
    let (x, y, z) = (t[0].as_f64().unwrap_or(0.0), t[1].clone(), t[2].as_f64().unwrap_or(0.0));
    let yaw = rotate[1];
    let f32n = |v: f64| Node::Float(v as f32);
    let mut board = vec![("Gyaml", Node::str(SOLD_OUT_BOARD)), ("Hash", Node::U64(ident)),
        ("Translate", Node::Arr(vec![f32n(x - yaw.sin() * BOARD_BACK), y, f32n(z - yaw.cos() * BOARD_BACK)]))];
    if let Some(r) = shelf.get("Rotate") { board.push(("Rotate", r.clone())); }
    if let Some(h) = shelf.get("SRTHash") { board.push(("SRTHash", h.clone())); }
    if let Some(p) = shelf.get("Presence") { board.push(("Presence", p.clone())); }
    let link = map(vec![("Dst", Node::U64(ident)), ("Gyaml", Node::str("Reference")), ("Name", Node::str("Reference")), ("Src", shelf.get("Hash").cloned().unwrap_or(Node::Null))]);
    let target = &mut actors[index];
    if target.get("Links").is_none() { target.set("Links", Node::Arr(vec![])); }
    target.get_mut("Links").unwrap().as_arr_mut().unwrap().push(link);
    actors.push(map(board));
    Ok(())
}

/// {shopkeeper actor: {ShopItemIndex: vanilla shelf actor}} of the shuffled shelves.
pub fn shop_stock_edits(records: &[Value], maps: &Maps) -> Result<BTreeMap<String, BTreeMap<i64, String>>> {
    let mut edits: BTreeMap<String, BTreeMap<i64, String>> = BTreeMap::new();
    for record in records {
        for shelf in arr(&record["shelves"]) {
            let actors = arr(&maps.get(s(&shelf["resource"])).ok_or_else(|| anyhow!("shop map"))?.root["Actors"]);
            let target = &actors[shelf["index"].as_u64().unwrap_or(0) as usize];
            let sellers: BTreeSet<String> = actors.iter().filter(|a| arr(&a["Links"]).iter().any(|l|
                s(&l["Name"]) == "ForSale" && l["Dst"] == target["Hash"])).map(|a| s(&a["Gyaml"]).to_string()).collect();
            if sellers.is_empty() { bail!("Shop shelf without a shopkeeper: {}", s(&record["id"])); }
            let slot = target["Dynamic"]["ShopItemIndex"].as_i64().unwrap_or(0);
            for seller in sellers {
                let old = edits.entry(seller.clone()).or_default().entry(slot).or_insert_with(|| s(&shelf["shelf"]).to_string()).clone();
                if old != s(&shelf["shelf"]) { bail!("Two shelves share slot {slot} of {seller}."); }
            }
        }
    }
    Ok(edits)
}
/// Shopkeeper pack whose goods at `slots` are sold once (StockNum 1).
pub fn limit_shop_stock(pack_raw: &[u8], slots: &BTreeMap<i64, String>) -> Result<Vec<u8>> {
    let mut files = byml::sarc(pack_raw)?;
    let mut changed = BTreeSet::new();
    let mut names: Vec<String> = files.iter().map(|(k, _)| k.clone()).collect();
    names.sort();
    for name in names {
        if !(name.starts_with("Component/ShopParam/") && name.ends_with(".bgyml")) { continue; }
        let mut document = byml::load(get(&files, &name).unwrap())?;
        let mut touched = false;
        if let Some(goods) = document.root.get_mut("GoodsList").and_then(|g| g.as_arr_mut()) {
            for (slot, shelf) in slots {
                let i = *slot as usize;
                if *slot >= 0 && i < goods.len() && goods[i].get("Actor").and_then(|v| v.as_str()).unwrap_or("").ends_with(&format!("/{shelf}.engine__actor__ActorParam.gyml")) {
                    goods[i].set("StockNum", Node::Int(1));
                    changed.insert(*slot);
                    touched = true;
                }
            }
        }
        if touched { put(&mut files, &name, byml::dump(&document)); }
    }
    let missing: Vec<&i64> = slots.keys().filter(|k| !changed.contains(*k)).collect();
    if !missing.is_empty() { bail!("Shop goods not found for slots {missing:?}."); }
    Ok(byml::build_sarc(&files, 8))
}

/// Add the sold-out boards of shuffled shelves to the maps.
pub fn patch_repeatable_sources(records: &[Value], maps: &Maps, raw_maps: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    let mut documents: BTreeMap<String, byml::Document> = BTreeMap::new();
    let mut order: Vec<String> = vec![];
    for record in records {
        for shelf in arr(&record["shelves"]) {
            let resource = s(&shelf["resource"]).to_string();
            if !documents.contains_key(&resource) {
                let raw = match raw_maps.get(&resource) { Some(r) => r.clone(), None => maps.get(&resource).ok_or_else(|| anyhow!("map"))?.raw.clone() };
                documents.insert(resource.clone(), byml::load(&raw)?);
                order.push(resource.clone());
            }
            let doc = documents.get_mut(&resource).unwrap();
            let actors = doc.root.get_mut("Actors").and_then(|a| a.as_arr_mut()).ok_or_else(|| anyhow!("actors"))?;
            add_sold_out_board(actors, shelf["index"].as_u64().unwrap_or(0) as usize, shelf["board_hash"].as_u64().unwrap_or(0))?;
        }
    }
    for (resource, document) in documents { raw_maps.insert(resource, byml::dump(&document)); }
    Ok(())
}

/// Add the saved collection flag of each record (an 8-byte typed Bool).
pub fn register_repeatable_flags(raw: &[u8], records: &[Value]) -> Result<(Vec<u8>, Value)> {
    if records.is_empty() { return Ok((raw.to_vec(), json!({"bools": [], "saved_bytes_added": 0}))); }
    let mut document = byml::load(raw)?;
    let root = &mut document.root;
    let mut known: BTreeSet<u64> = BTreeSet::new();
    if let Some(Node::Map(data)) = root.get("Data") { for (_, entries) in data { for e in entries.as_arr().map(|a| a.as_slice()).unwrap_or(&[]) { if let Some(h) = hash_of(e) { known.insert(h); } } } }
    let template = root.get("Data").and_then(|d| d.get("Bool")).and_then(|b| b.as_arr()).and_then(|a| a.iter().find(|e|
        e.get("SaveFileIndex").and_then(|v| v.as_i64()) == Some(0) && e.get("ResetTypeValue").and_then(|v| v.as_i64()) == Some(8)
        && e.get("DefaultValue").and_then(|v| v.as_bool()) == Some(false)).cloned()).ok_or_else(|| anyhow!("Saved collection flag template missing."))?;
    let previous = root.get("MetaData").and_then(|m| m.get("AllDataSaveSize")).and_then(|v| v.as_i64()).unwrap_or(0);
    let mut added = vec![];
    for record in records {
        let value = record["flag_hash"].as_u64().unwrap_or(0);
        if value != murmur3(s(&record["flag"])) as u64 || known.contains(&value) { bail!("Collection flag collision: {}", s(&record["flag"])); }
        let mut entry = template.clone();
        entry.set("Hash", Node::U32(value as u32));
        root.get_mut("Data").unwrap().get_mut("Bool").unwrap().as_arr_mut().unwrap().push(entry);
        known.insert(value);
        let index = template.get("SaveFileIndex").and_then(|v| v.as_i64()).unwrap_or(0) as usize;
        let meta = root.get_mut("MetaData").unwrap();
        bump(meta, "SaveDataSize", Some(index), 8)?;
        bump(meta, "SaveDataOffsetPos", Some(index), 8)?;
        bump(meta, "AllDataSaveSize", None, 8)?;
        bump(meta, "AllDataSaveOffset", None, 8)?;
        added.push(value);
    }
    let now = root.get("MetaData").and_then(|m| m.get("AllDataSaveSize")).and_then(|v| v.as_i64()).unwrap_or(0);
    Ok((byml::dump(&document), json!({"bools": added, "saved_bytes_added": now - previous})))
}

