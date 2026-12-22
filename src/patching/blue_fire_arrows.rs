//! Let ice-arrow hits enter red ice's native melt sequence (patching/blue_fire_arrows.py).
use crate::catalog::hashing::murmur3;
use crate::formats::byml::{self, Node};
use crate::patching::item_build::{ainb_default, get, put, stable_guid};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

const ARROW_PACK: &str = "Pack/Actor/NormalArrow.pack.zs";
const ATTACK: &str = "GameBalance/AttackParam/NormalArrow.game__gamebalance__AttackParam.bgyml";
const AI: &str = "AI/Obj_RedIce_A_01.root.ainb";
const IDENTIFIER: &str = "Rando_BlueFireIceArrow";

pub fn ice_packs() -> Vec<String> { ["01", "02", "04", "06", "07", "08", "09"].iter().map(|v| format!("Pack/Actor/Obj_RedIce_A_{v}.pack.zs")).collect() }

pub fn patch_arrow(raw: &[u8]) -> Result<Vec<u8>> {
    let mut files = byml::sarc(raw)?;
    let mut document = byml::load(get(&files, ATTACK).ok_or_else(|| anyhow!("attack param"))?)?;
    let ice = murmur3("IceArrow") as u64;
    let rows = document.root.get_mut("AttackParams").and_then(|v| v.as_arr_mut()).ok_or_else(|| anyhow!("AttackParams"))?;
    let found: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| r.get("AttackType").and_then(|v| v.as_u64()) == Some(ice)).map(|(i, _)| i).collect();
    if found.len() != 1 { bail!("Missing unique ice-arrow attack."); }
    let row = &mut rows[found[0]];
    let ident = row.get("AttackIdentifier").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let hash = row.get("AttackIdentifierHash").and_then(|v| v.as_u64()).unwrap_or(0);
    if ident == IDENTIFIER && hash == murmur3(IDENTIFIER) as u64 { return Ok(raw.to_vec()); }
    if !ident.is_empty() || hash != 0 { bail!("Unexpected ice-arrow attack identifier."); }
    row.set("AttackIdentifier", Node::str(IDENTIFIER));
    row.set("AttackIdentifierHash", Node::U32(murmur3(IDENTIFIER)));
    put(&mut files, ATTACK, byml::dump(&document));
    Ok(byml::build_sarc(&files, 8))
}

fn selector_input(node: &mut Value, query: usize, output: usize) {
    node["Queries"] = json!([query]);
    node["Parameters"]["Inputs"]["Bool"][0]["Node Index"] = json!(query);
    node["Parameters"]["Inputs"]["Bool"][0]["Output Index"] = json!(output);
    node["Plugs"]["Generic"][0]["Node Index"] = json!(query);
}

fn patched(document: &Value) -> Value {
    let mut result = document.clone();
    let nodes = result["Nodes"].as_array_mut().unwrap();
    let add = |nodes: &mut Vec<Value>, template: usize, purpose: &str| -> usize {
        let mut node = nodes[template].clone();
        node["Node Index"] = json!(nodes.len());
        node["GUID"] = json!(stable_guid(&format!("{IDENTIFIER}/{purpose}")));
        nodes.push(node);
        nodes.len() - 1
    };
    let hit = add(nodes, 3, "hit");
    nodes[hit]["Name"] = json!("QuerySensorHitIsHitAttackIdentifier");
    nodes[hit]["Parameters"] = json!({"Inputs": {"String": [ainb_default("AttackIdentifier", json!(IDENTIFIER))]}, "Outputs": {"Bool": [{"Name": "Bool", "Is Output": true}]}});
    let disjunction = |nodes: &mut Vec<Value>, left: usize, output: usize, right: Option<usize>, purpose: &str| -> usize {
        let n = add(nodes, 10, purpose);
        let node = &mut nodes[n];
        node["Queries"] = match right { Some(r) => json!([left, r]), None => json!([left]) };
        node["Parameters"]["Inputs"]["Bool"][0]["Node Index"] = json!(left);
        node["Parameters"]["Inputs"]["Bool"][0]["Output Index"] = json!(output);
        node["Parameters"]["Inputs"]["Bool"][1]["Node Index"] = json!(right.map(|r| r as i64).unwrap_or(-1));
        node["Parameters"]["Inputs"]["Bool"][1]["Output Index"] = json!(0);
        if right.is_none() { node["Parameters"]["Inputs"]["Bool"][1]["Blackboard Index"] = json!(0); }
        let mut generic = vec![json!({"Node Index": left, "Name": "ValueA"})];
        if let Some(r) = right { generic.push(json!({"Node Index": r, "Name": "ValueB"})); }
        node["Plugs"] = json!({"Generic": generic});
        n
    };
    let latched = disjunction(nodes, hit, 0, None, "latched");
    let received = disjunction(nodes, 51, 1, Some(latched), "received");
    let targeted = disjunction(nodes, 48, 0, Some(latched), "targeted");
    let position = add(nodes, 45, "position");
    selector_input(&mut nodes[position], latched, 0);
    nodes[position]["Plugs"]["Child"] = json!([{"Node Index": 5, "Name": "True"}, {"Node Index": 27, "Name": "False"}]);
    nodes[31]["Plugs"]["Child"][0]["Node Index"] = json!(position);
    selector_input(&mut nodes[28], received, 0);
    selector_input(&mut nodes[45], targeted, 0);
    result
}

fn patch_ai(raw: &[u8]) -> Result<Vec<u8>> {
    let document = crate::ainb::load_dict(raw)?;
    let count = document["Nodes"].as_array().map(|a| a.len()).unwrap_or(0);
    if count == 67 { return Ok(raw.to_vec()); }
    if count != 62 { bail!("Unexpected red-ice AI; refusing to replace native behavior."); }
    let expected = patched(&document);
    crate::ainb::Ainb::from_dict(&expected)?.to_binary()
}

pub fn patch_ice(raw: &[u8]) -> Result<Vec<u8>> {
    let mut files = byml::sarc(raw)?;
    let ai = get(&files, AI).cloned().ok_or_else(|| anyhow!("red ice AI"))?;
    let result = patch_ai(&ai)?;
    if result == ai { return Ok(raw.to_vec()); }
    put(&mut files, AI, result);
    Ok(byml::build_sarc(&files, 8))
}
