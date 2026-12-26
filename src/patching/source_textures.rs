//! Per-check gold source models, vanilla appearance after collection (patching/source_textures.py).
use crate::formats::byml::{self, Node};
use crate::game::item_forms::{pack_path, resolve_components, Pack};
use crate::game::item_packs::{dump_root, map, ReadPack, Tables};
use crate::game::remake_world::Maps;
use crate::patching::item_build::{ainb_default, get, put, stable_guid, NewFiles, ReadRaw};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const EVENT_PACK: &str = "Pack/AI.Global.Product.111.pack.zs";
const EVENT_MEMBER: &str = "AI/PouchContent.event.root.ainb";

fn remaps() -> Vec<(String, &'static str)> {
    let mut v = vec![("Rock_Pot_A_Alb".to_string(), "random_pot_Alb")];
    for i in 2..9 { v.push((format!("Rock_Pot_A_{i:02}_Alb"), "random_pot_Alb")); }
    for (a, b) in [("Plant_LiftGrass_A_02_Alb", "random_bush_00000010_Alb"), ("Obj_Plant_Grass_A_03_Alb", "random_grass_0000004_Alb"),
        ("MT_Rock_LiftRock_A_01_Alb", "random_rock_000000002_Alb"), ("Obj_BrokenRock_A_01_A_Alb", "random_rock_000000002_Alb"),
        ("Obj_BrokenRock_A_02_A_Alb", "random_rock_000000002_Alb"), ("Obj_BrokenBox_A_04_Alb", "random_crate_gold2_Alb"),
        ("Stone_BrokenBox_A_Alb", "random_crate_gold_Alb"), ("Obj_HidingHole_Beehive_A_Alb", "random_beehive_000000001_Alb"),
        ("Tree_SpruceTrunk_B_01_Alb", "random_tree_trunk_v01_Alb")] {
        v.push((a.to_string(), b));
    }
    v
}

/// Original gold materials (tools/source_textures); far trees keep the game's own picture.
fn asset(name: &str) -> Result<&'static [u8]> {
    Ok(match name {
        "random_beehive_000000001_Alb" => include_bytes!("../../assets/source_textures/random_beehive_000000001_Alb.bntx.zstd"),
        "random_bush_00000010_Alb" => include_bytes!("../../assets/source_textures/random_bush_00000010_Alb.bntx.zstd"),
        "random_crate_gold2_Alb" => include_bytes!("../../assets/source_textures/random_crate_gold2_Alb.bntx.zstd"),
        "random_crate_gold_Alb" => include_bytes!("../../assets/source_textures/random_crate_gold_Alb.bntx.zstd"),
        "random_grass_0000004_Alb" => include_bytes!("../../assets/source_textures/random_grass_0000004_Alb.bntx.zstd"),
        "random_pot_Alb" => include_bytes!("../../assets/source_textures/random_pot_Alb.bntx.zstd"),
        "random_rock_000000002_Alb" => include_bytes!("../../assets/source_textures/random_rock_000000002_Alb.bntx.zstd"),
        "random_tree_trunk_v01_Alb" => include_bytes!("../../assets/source_textures/random_tree_trunk_v01_Alb.bntx.zstd"),
        _ => bail!("texture asset {name}"),
    })
}

fn u16_at(d: &[u8], o: usize) -> usize { u16::from_le_bytes([d[o], d[o + 1]]) as usize }
fn u32_at(d: &[u8], o: usize) -> usize { u32::from_le_bytes(d[o..o + 4].try_into().unwrap()) as usize }
fn pointer(d: &[u8], o: usize) -> Result<usize> {
    let v = u64::from_le_bytes(d[o..o + 8].try_into().unwrap()) as usize;
    if !(0 < v && v < d.len()) { bail!("BFRES: pointer outside the file."); }
    Ok(v)
}
fn name_at(d: &[u8], o: usize) -> String { let n = u16_at(d, o); String::from_utf8_lossy(&d[o + 2..o + 2 + n]).into_owned() }

pub fn material_names(raw: &[u8]) -> Result<Vec<String>> {
    if &raw[..4] != b"FRES" { bail!("Expected a native BFRES source model."); }
    let mut names = std::collections::BTreeSet::new();
    let models = pointer(raw, 0x28)?;
    for i in 0..u16_at(raw, 0xdc) {
        let model = models + i * 0x78;
        let materials = pointer(raw, model + 0x38)?;
        let count = u32_at(raw, pointer(raw, model + 0x40)? + 4);
        for j in 0..count { names.insert(name_at(raw, pointer(raw, materials + j * 0xb0 + 8)?)); }
    }
    Ok(names.into_iter().collect())
}

fn find(h: &[u8], n: &[u8], from: usize) -> Option<usize> {
    if from > h.len() { return None; }
    h[from..].windows(n.len()).position(|w| w == n).map(|p| p + from)
}

/// Remap albedo strings in place: (model, [(old, new)]).
pub fn gold_model(raw: &[u8]) -> Result<(Vec<u8>, Vec<(String, String)>)> {
    let mut result = raw.to_vec();
    let mut used = vec![];
    for (old, new) in remaps() {
        let mut needle = (old.len() as u16).to_le_bytes().to_vec();
        needle.extend_from_slice(old.as_bytes());
        needle.push(0);
        let Some(offset) = find(raw, &needle, 0) else { continue };
        if new.len() > old.len() || find(raw, &needle, offset + 1).is_some() { bail!("Unexpected source texture string: {old}"); }
        let mut rep = (new.len() as u16).to_le_bytes().to_vec();
        rep.extend_from_slice(new.as_bytes());
        rep.extend(std::iter::repeat(0).take(old.len() - new.len() + 1));
        result[offset..offset + needle.len()].copy_from_slice(&rep);
        match used.iter_mut().find(|(o, _): &&mut (String, String)| *o == old) { Some(x) => x.1 = new.to_string(), None => used.push((old.clone(), new.to_string())) }
    }
    Ok((result, used))
}

fn merged(pack: &Pack, r: &str) -> Result<Node> {
    let mut chain = vec![];
    let mut r = Some(r.to_string());
    while let Some(x) = r.filter(|x| !x.is_empty()) {
        let p = pack_path(&x).ok_or_else(|| anyhow!("ref {x}"))?;
        let root = byml::load(get(pack, &p).ok_or_else(|| anyhow!("missing {p}"))?)?.root;
        r = root.get("$parent").and_then(|v| v.as_str()).map(String::from);
        chain.push(root);
    }
    let mut out = Node::Map(vec![]);
    for root in chain.iter().rev() {
        if let Node::Map(m) = root { for (k, v) in m { if k != "$parent" { out.set(k, v.clone()); } } }
    }
    Ok(out)
}

fn ni(n: &Value) -> i64 { n["Node Index"].as_i64().unwrap_or(-1) }

fn visibility_ai(raw: Option<&[u8]>, flag: &str, filename: &str, materials: &[String], templates: &BTreeMap<&str, Value>) -> Result<Vec<u8>> {
    let mut document = match raw {
        None => {
            let mut hold = templates["hold"].clone();
            hold["Node Index"] = json!(0);
            hold["Flags"] = json!(["Is Root Node"]);
            json!({"Version": 0x408, "Filename": "", "Category": "AI", "Blackboard ID": 0, "Parent Blackboard ID": 0,
                "Commands": [{"Name": "Root", "GUID": stable_guid(&format!("{flag}/texture/command")), "Root Node Index": 0}],
                "Nodes": [hold], "Blackboard": {}, "Expressions": {}, "Replacement Table": [], "Modules": [],
                "Unknown Section 0x58": {}, "Has Section 0x6C": true})
        }
        Some(r) => crate::ainb::load_dict(r)?,
    };
    let commands = document["Commands"].as_array().cloned().unwrap_or_default();
    if commands.len() != 1 || commands[0]["Name"] != "Root" { bail!("Unexpected source AI commands."); }
    let old_root = commands[0]["Root Node Index"].as_i64().unwrap_or(0);
    let mut nodes = document["Nodes"].as_array().cloned().unwrap_or_default();
    let flags: Vec<Value> = nodes[old_root as usize]["Flags"].as_array().cloned().unwrap_or_default().into_iter().filter(|f| f != "Is Root Node").collect();
    nodes[old_root as usize]["Flags"] = Value::Array(flags);
    let add = |nodes: &mut Vec<Value>, template: &Value, purpose: &str| -> usize {
        let mut node = template.clone();
        let o = node.as_object_mut().unwrap();
        for (k, v) in [("Node Index", json!(nodes.len())), ("GUID", json!(stable_guid(&format!("{flag}/texture/{purpose}")))),
            ("Flags", json!([])), ("Queries", json!([])), ("Attachments", json!([])), ("XLink Actions", json!([])), ("Plugs", json!({}))] {
            o.insert(k.to_string(), v);
        }
        nodes.push(node);
        nodes.len() - 1
    };
    let set_prop = |node: &mut Value, name: &str, value: bool| {
        if let Some(props) = node["Properties"].get_mut("Bool").and_then(|b| b.as_array_mut()) {
            for p in props { if p["Name"] == name { p["Default Value"] = json!(value); } }
        }
    };
    let q = add(&mut nodes, &templates["query"], "query");
    nodes[q]["Flags"] = json!(["Is Query"]);
    nodes[q]["Parameters"]["Inputs"]["String"] = json!([ainb_default("GameDataFullName", json!(flag))]);
    set_prop(&mut nodes[q], "OutputOnlyOnEnter", false);
    let inv = add(&mut nodes, &templates["invert"], "inverse");
    nodes[inv]["Flags"] = json!(["Is Query"]);
    nodes[inv]["Queries"] = json!([q]);
    nodes[inv]["Parameters"] = json!({"Inputs": {"Bool": [{"Name": "Bool", "Default Value": false, "Node Index": q, "Output Index": 0, "Flags": []}]},
        "Outputs": {"Bool": [{"Name": "Bool", "Is Output": true}]}});
    nodes[inv]["Plugs"] = json!({"Generic": [{"Node Index": q, "Name": "Bool"}]});
    set_prop(&mut nodes[inv], "OutputOnlyOnEnter", false);
    let mut children = vec![json!({"Node Index": old_root, "Name": ""})];
    for (access, signal) in [(0, q), (1, inv)] {
        for material in materials {
            let a = add(&mut nodes, &templates["visible"], &format!("{access}/{material}"));
            set_prop(&mut nodes[a], "ExecuteEveryFrame", true);
            nodes[a]["Queries"] = json!([signal]);
            nodes[a]["Parameters"] = json!({"Inputs": {"Int": [ainb_default("ModelAccessIndex", json!(access))],
                "Bool": [{"Name": "IsVisible", "Default Value": false, "Node Index": signal, "Output Index": 0, "Flags": []}],
                "String": [ainb_default("MaterialName", json!(material))]}, "Outputs": {}});
            nodes[a]["Plugs"] = json!({"Generic": [{"Node Index": signal, "Name": "IsVisible"}]});
            children.push(json!({"Node Index": a, "Name": ""}));
        }
    }
    let root = add(&mut nodes, &templates["parallel"], "root");
    nodes[root]["Flags"] = json!(["Is Root Node"]);
    nodes[root]["Parameters"] = json!({"Inputs": {}, "Outputs": {}});
    nodes[root]["Plugs"] = json!({"Child": children});
    let _ = ni;
    document["Nodes"] = Value::Array(nodes);
    document["Commands"][0]["Root Node Index"] = json!(root);
    document["Filename"] = json!(filename);
    let mut script = crate::ainb::Ainb::from_dict(&document)?;
    if script.blackboard.is_none() { script.blackboard = Some(crate::ainb::Blackboard::default()); }
    script.to_binary()
}

fn row_id(r: &Node) -> &str { r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("") }

/// What the packs of a source actor share, read once: pack, components, model and the project it names.
struct Source { pack: Pack, components: Vec<(String, Node)>, model: Node, project: String, fmdb: String }
impl Source {
    fn read(source: &str, read_pack: ReadPack) -> Result<Source> {
        let pack = read_pack(source)?.ok_or_else(|| anyhow!("pack {source}"))?;
        let components = resolve_components(&pack, source)?;
        let model_ref = components.iter().find(|(k, _)| k == "ModelInfoRef").and_then(|(_, v)| v.as_str()).unwrap_or("");
        let model = merged(&pack, model_ref)?;
        let text = |k: &str| model.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let (project, fmdb) = (text("ModelProjectName"), text("FmdbName"));
        Ok(Source { pack, components, model, project, fmdb })
    }
    fn gold_project(&self) -> String { format!("Rando_{}", self.project) }
    fn text(&self, key: &str) -> &str { self.components.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.as_str()).unwrap_or("") }
    /// What the game writes in the save once this source is broken.
    fn setting(&self) -> &str { self.text("ActorGameDataSetting") }
    /// Trees and a few bushes save nothing: they already come back with their item.
    fn recorded(&self) -> bool { !self.setting().is_empty() && !self.setting().contains("AlwaysRespawn") }
}
/// A model file: with its gold materials, what was renamed in it, all its materials.
struct Gold { model: Vec<u8>, remaps: Vec<(String, String)>, materials: Vec<String> }

/// The pack of `actor`: the source, back with its item until `flag` is set, and until then with a
/// gold copy of its model when one exists (`materials`: those of the model).
fn source_pack(actor: &str, source: &str, flag: &str, from: &Source, materials: Option<&[String]>, respawn: Option<&Pack>, global_ai: &Pack, templates: &BTreeMap<&str, Value>) -> Result<Vec<u8>> {
    let mut cloned: Pack = from.pack.clone();
    let mut overrides = if from.recorded() { respawn_overrides(&mut cloned, from.text("DeathRef"), respawn)? } else { vec![] };
    if let Some(materials) = materials {
        let mut model = from.model.clone();
        model.set("SubModels", Node::Arr(vec![map(vec![("FmdbName", Node::str(&from.fmdb)), ("ModelProjectName", Node::str(&from.gold_project()))])]));
        model.set("IsExclusiveControl", Node::Bool(false));
        let model_ref = format!("Component/ModelInfo/{actor}.engine__component__ModelInfo.bgyml");
        put(&mut cloned, &model_ref, dump_root(model));
        let ai_ref = Some(from.text("AIInfoRef")).filter(|s| !s.is_empty());
        let mut info = match ai_ref { Some(r) => merged(&from.pack, r)?, None => Node::Map(vec![]) };
        let native_ai = info.get("RootAIRef").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
            .map(|r| format!("AI/{}b", r.rsplit('/').next().unwrap()));
        let filename = format!("{actor}.root");
        let native_raw = match &native_ai {
            Some(n) => Some(get(&from.pack, n).or_else(|| get(global_ai, n)).ok_or_else(|| anyhow!("Cannot build source texture AI for {source}"))?),
            None => None,
        };
        let ai = visibility_ai(native_raw.map(|r| r.as_slice()), flag, &filename, materials, templates)
            .map_err(|e| anyhow!("Cannot build source texture AI for {source}: {e}"))?;
        put(&mut cloned, &format!("AI/{filename}.ainb"), ai);
        info.set("RootAIRef", Node::str(&format!("Work/AI/Root/{filename}.ain")));
        let info_ref = format!("AI/AIInfo/{actor}.engine__actor__AIInfo.bgyml");
        put(&mut cloned, &info_ref, dump_root(info));
        overrides.push(("ModelInfoRef", Node::str(&format!("?{model_ref}"))));
        overrides.push(("AIInfoRef", Node::str(&format!("?{info_ref}"))));
        overrides.push(("PreActorSettingRef", Node::str("?ActorSystem/PreActorSetting/ActorOnly.game__actor__PreActorSetting.bgyml")));
    }
    put(&mut cloned, &format!("Actor/{actor}.engine__actor__ActorParam.bgyml"), dump_root(map(vec![
        ("$parent", Node::str(&format!("Work/Actor/{source}.engine__actor__ActorParam.gyml"))), ("Components", map(overrides))])));
    Ok(byml::build_sarc(&cloned, 8))
}

/// The game writes every broken source in the save (`IsRespawn`), even when its item was never
/// picked up: the item would be lost for good. A shuffled source gets the settings of the game's
/// own "_Respawn" variants instead: it comes back, and drops its item again, until the check is
/// recorded. A source that the game never shows again (NoRespawn) disappears with its check
/// (`Presence` on the map actor).
const ALWAYS_RESPAWN: &str = "?Component/ActorGameDataSetting/AlwaysRespawn.game__component__ActorGameDataSetting.bgyml";
const RESPAWN_MODEL: &str = "Obj_Pot_A_02_Respawn";
const RESPAWN_DEATH: &str = "Component/DeathParam/Obj_AllowDeathDuringEventIfNotAffiliationAIGroup_AlwaysRespawn.game__component__DeathParam.bgyml";
/// The two death settings that the game itself replaces in its "_Respawn" pots and bushes.
const REPLACED_DEATHS: [&str; 2] = ["Obj_Pot_A_01", "Obj_AllowDeathDuringEventIfNotAffiliationAIGroup"];

fn respawn_overrides(pack: &mut Pack, death: &str, respawn: Option<&Pack>) -> Result<Vec<(&'static str, Node)>> {
    let mut overrides = vec![("ActorGameDataSetting", Node::str(ALWAYS_RESPAWN))];
    let name = death.rsplit('/').next().and_then(|d| d.split('.').next()).unwrap_or("");
    if REPLACED_DEATHS.contains(&name) {
        let model = respawn.ok_or_else(|| anyhow!("pack {RESPAWN_MODEL}"))?;
        let mut path = Some(RESPAWN_DEATH.to_string());
        while let Some(p) = path {
            // The last parent (Default) belongs to the whole game: no pack holds it.
            let Some(raw) = get(model, &p).cloned() else {
                if p == RESPAWN_DEATH { bail!("missing {p}"); }
                break;
            };
            path = byml::load(&raw)?.root.get("$parent").and_then(|v| v.as_str()).and_then(pack_path);
            put(pack, &p, raw);
        }
        overrides.push(("DeathRef", Node::str(&format!("?{RESPAWN_DEATH}"))));
    }
    Ok(overrides)
}

/// Build source packs/models/textures and repoint only shuffled map instances.
pub fn build_files(records: &mut [Value], maps: &Maps, raw_maps: &mut BTreeMap<String, Vec<u8>>, read_pack: ReadPack, read_raw: ReadRaw, tables: &mut Tables) -> Result<NewFiles> {
    let mut files = NewFiles::new();
    if !records.iter().any(|r| r["kind"] == "pickup" && r["variants"].as_array().map(|a| !a.is_empty()).unwrap_or(false)) { return Ok(files); }
    let global_ai = byml::sarc(&read_raw(EVENT_PACK)?)?;
    let gnodes = |m: &str| -> Result<Vec<Value>> { Ok(crate::ainb::load_dict(get(&global_ai, m).ok_or_else(|| anyhow!("{m}"))?)?["Nodes"].as_array().cloned().unwrap_or_default()) };
    let event = gnodes(EVENT_MEMBER)?;
    let stalchild = gnodes("AI/Enemy_Stalchild.utility.root.ainb")?;
    let pick = |nodes: &[Value], name: &str| -> Result<Value> { nodes.iter().find(|n| n["Name"] == name || n["Node Type"] == name).cloned().ok_or_else(|| anyhow!("template {name}")) };
    let mut templates = BTreeMap::new();
    templates.insert("query", pick(&event, "QueryGetNonStructGameDataBool")?);
    templates.insert("invert", pick(&event, "QueryInvertBool")?);
    templates.insert("parallel", pick(&event, "Element_Simultaneous")?);
    templates.insert("hold", pick(&event, "ExecuteGenericDummyAction")?);
    templates.insert("visible", pick(&stalchild, "OneshotModelSetMaterialVisible")?);
    let mut documents: BTreeMap<String, byml::Document> = BTreeMap::new();
    let mut golds: BTreeMap<String, Gold> = BTreeMap::new();
    let mut sources: BTreeMap<String, Source> = BTreeMap::new();
    // Packs to build once the list is known: path, actor, source, flag, model file.
    let mut wanted: Vec<(String, String, String, String, String)> = vec![];
    let mut listed = std::collections::HashSet::new();
    let mut places: Vec<(String, BTreeMap<String, usize>)> = vec![];
    for name in ["ActorInfo", "GameActorInfo"] {
        let rows = &tables.iter().find(|(n, _)| n == name).ok_or_else(|| anyhow!("table {name}"))?.1;
        places.push((name.to_string(), rows.iter().enumerate().map(|(i, r)| (row_id(r).to_string(), i)).collect()));
    }
    for record in records.iter_mut() {
        let flag = record["flag"].as_str().unwrap_or("").to_string();
        let kind = record["kind"].as_str().unwrap_or("").to_string();
        let count = record["variants"].as_array().map(|a| a.len()).unwrap_or(0);
        for vi in 0..count {
            let variant = &mut record["variants"][vi];
            let source = variant["source"].as_str().unwrap_or("").to_string();
            if source.is_empty() || kind != "pickup" { continue; }
            if !sources.contains_key(&source) { sources.insert(source.clone(), Source::read(&source, read_pack)?); }
            let from = &sources[&source];
            let (project, fmdb) = (&from.project, &from.fmdb);
            let model_path = format!("Model/{project}.{fmdb}.bfres.zs");
            if !golds.contains_key(&model_path) {
                let raw = read_raw(&model_path)?;
                let (model, remaps) = gold_model(&raw)?;
                golds.insert(model_path.clone(), Gold { model, remaps, materials: material_names(&raw)? });
            }
            let gold = &golds[&model_path];
            let textured = !gold.remaps.is_empty();
            if !textured { variant["texture_skip"] = json!(format!("No compatible supplied texture for {fmdb}")); }
            if !textured && !from.recorded() { continue; }
            if textured && from.model.get("SubModels").map(|v| match v { Node::Arr(a) => !a.is_empty(), Node::Map(m) => !m.is_empty(), Node::Null => false, _ => true }).unwrap_or(false) {
                bail!("Source already has submodels: {source}");
            }
            let gold_file = format!("Model/{}.{fmdb}.bfres.zs", from.gold_project());
            if textured && !files.contains_key(&gold_file) { files.insert(gold_file, (gold.model.clone(), model_path.clone())); }
            for (old, new) in &gold.remaps {
                let dest = format!("Tex/{new}.bntx.zs");
                if !files.contains_key(&dest) {
                    files.insert(dest, (zstd::stream::decode_all(asset(new)?)?, format!("Tex/{old}.bntx.zs")));
                }
            }
            let key = hex::encode(Sha256::digest(format!("{flag}/{source}").as_bytes()))[..16].to_string();
            let actor = format!("Obj_RandoSource_{key}");
            let path = format!("Pack/Actor/{actor}.pack.zs");
            if listed.insert(path.clone()) {
                wanted.push((path, actor.clone(), source.clone(), flag.clone(), model_path));
                for (name, places) in &places {
                    let rows = &mut tables.iter_mut().find(|(n, _)| n == name).ok_or_else(|| anyhow!("table {name}"))?.1;
                    let base = *places.get(&source).ok_or_else(|| anyhow!("row {name} {source}"))?;
                    let mut row = rows[base].clone();
                    row.set("__RowId", Node::str(&actor));
                    if name == "GameActorInfo" { row.remove("IsRespawn"); }
                    if name == "ActorInfo" && textured {
                        let heap = row.get("InstanceHeapSize").and_then(|v| v.as_i64()).unwrap_or(0);
                        row.set("InstanceHeapSize", Node::Int((heap * 2 + 0x10000) as i32));
                        row.set("ModelProjectName", Node::str(project));
                        row.set("UsePreActorRenderer", Node::Bool(false));
                    }
                    rows.push(row);
                }
            }
            let resource = variant["resource"].as_str().unwrap_or("").to_string();
            let index = variant["index"].as_u64().unwrap_or(0) as usize;
            if !documents.contains_key(&resource) {
                let raw = match raw_maps.get(&resource) { Some(r) => r.clone(), None => maps.get(&resource).ok_or_else(|| anyhow!("map {resource}"))?.raw.clone() };
                documents.insert(resource.clone(), byml::load(&raw)?);
            }
            let original = documents.get_mut(&resource).unwrap().root.get_mut("Actors").and_then(|a| a.idx_mut(index)).ok_or_else(|| anyhow!("actor"))?;
            if original.get("Gyaml").and_then(|v| v.as_str()) != Some(source.as_str()) { bail!("Source actor changed before texture selection."); }
            original.set("Gyaml", Node::str(&actor));
            if from.setting().contains("NoRespawn") || crate::pyv::truthy(&variant["native_once"]) {
                original.set("Presence", map(vec![("FlagName", Node::str(&flag)), ("IsNegation", Node::Bool(true))]));
            }
            variant["textured_actor"] = json!(actor);
        }
    }
    let respawn = read_pack(RESPAWN_MODEL)?;
    let packs = crate::parallel::map(&wanted, |(_, actor, source, flag, model)| {
        let materials = Some(&golds[model]).filter(|g| !g.remaps.is_empty()).map(|g| g.materials.as_slice());
        source_pack(actor, source, flag, &sources[source], materials, respawn.as_ref(), &global_ai, &templates)
    }, |_| {})?;
    for ((path, _, source, ..), pack) in wanted.iter().zip(packs) { files.insert(path.clone(), (pack, format!("Pack/Actor/{source}.pack.zs"))); }
    let documents: Vec<(String, byml::Document)> = documents.into_iter().collect();
    let dumped = crate::parallel::map(&documents, |(_, document)| Ok::<_, anyhow::Error>(byml::dump(document)), |_| {})?;
    raw_maps.extend(documents.into_iter().map(|(resource, _)| resource).zip(dumped));
    for (_, rows) in tables.iter_mut() { rows.sort_by(|a, b| row_id(a).cmp(row_id(b))); }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn param(components: Vec<(&str, Node)>) -> Vec<u8> { dump_root(map(vec![("Components", map(components))])) }
    fn pack_of(actor: &str, files: Vec<(&str, Vec<u8>)>) -> Pack {
        let mut pack: Pack = vec![(format!("Actor/{actor}.engine__actor__ActorParam.bgyml"), param(vec![("ActorGameDataSetting", Node::str("?X/NoRespawn.bgyml"))]))];
        for (p, raw) in files { put(&mut pack, p, raw); }
        pack
    }
    const PARENT: &str = "Component/DeathParam/Obj_AllowDeathDuringEventIfNotAffiliationAIGroup.game__component__DeathParam.bgyml";
    fn respawn_model() -> Pack {
        pack_of(RESPAWN_MODEL, vec![
            (RESPAWN_DEATH, dump_root(map(vec![("$parent", Node::str(&format!("Work/{}", PARENT.replace(".bgyml", ".gyml"))))]))),
            (PARENT, dump_root(map(vec![("$parent", Node::str("Work/Component/DeathParam/Default.game__component__DeathParam.gyml")), ("IfNotAffiliationAIGroup", Node::Bool(true))])))])
    }

    #[test]
    fn broken_sources_come_back() {
        let mut pack: Pack = vec![];
        let refs = |o: &[(&str, Node)]| o.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>();
        let pot = respawn_overrides(&mut pack, "?Component/DeathParam/Obj_Pot_A_01.game__component__DeathParam.bgyml", Some(&respawn_model())).unwrap();
        assert_eq!(refs(&pot), ["ActorGameDataSetting", "DeathRef"]);
        assert!(get(&pack, RESPAWN_DEATH).is_some() && get(&pack, PARENT).is_some());
        let mut crate_pack: Pack = vec![];
        let wood = respawn_overrides(&mut crate_pack, "?Component/DeathParam/Default.game__component__DeathParam.bgyml", None).unwrap();
        assert_eq!(refs(&wood), ["ActorGameDataSetting"]);
        assert!(crate_pack.is_empty());
    }
}
