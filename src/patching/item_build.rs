//! Generated key-item actors and saved flags (soul_adapter.build_item_files, tracking_metadata.add_saved_flags,
//! repeatable_adapter.instrument_pickup_event, item_forms.copy_ref).
use crate::catalog::hashing::murmur3;
use crate::formats::byml::{self, Document, Node};
use crate::formats::msbt;
use crate::game::item_forms::{pack_path, Pack};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const GAMEDATA: &str = "GameData/GameDataList.Product.110.byml.zs";
pub const TEMPLATE: &str = "Item_Medal_Forest";
pub const MODEL: &str = "Obj_Spirit_Poe";
pub const FLAG_PREFIX: &str = "IsGet.";
pub const MAX_ACTOR_NAME: usize = 25;
pub const MESSAGE_FILE: &str = "ActorMsg/PouchContent.msbt";
pub const RSDB_FILES: &[(&str, &str)] = &[("ActorInfo", "RSDB/ActorInfo.Product.111.rstbl.byml.zs"),
    ("GameActorInfo", "RSDB/GameActorInfo.Product.111.rstbl.byml.zs"), ("PouchActorInfo", "RSDB/PouchActorInfo.Product.111.rstbl.byml.zs")];
pub const EVENT_PACK: &str = "Pack/AI.Global.Product.111.pack.zs";
pub const EVENT_MEMBER: &str = "AI/PouchContent.event.root.ainb";

pub type ReadRaw<'a> = &'a (dyn Fn(&str) -> Result<Vec<u8>> + Sync);
pub type Files = BTreeMap<String, Vec<u8>>;
/// New resources: path → (raw, template path giving the compression dictionary).
pub type NewFiles = BTreeMap<String, (Vec<u8>, String)>;

pub fn rsdb_path(table: &str) -> &'static str { RSDB_FILES.iter().find(|(t, _)| *t == table).unwrap().1 }

pub fn put(files: &mut Pack, path: &str, data: Vec<u8>) {
    match files.iter_mut().find(|(p, _)| p == path) { Some(slot) => slot.1 = data, None => files.push((path.to_string(), data)) }
}
pub fn get<'a>(files: &'a Pack, path: &str) -> Option<&'a Vec<u8>> { files.iter().find(|(p, _)| p == path).map(|(_, d)| d) }

fn hash_of(e: &Node) -> Option<u64> { e.get("Hash").and_then(|h| h.as_u64()) }
pub fn bump(meta: &mut Node, key: &str, index: Option<usize>, grown: i64) -> Result<()> {
    let slot = match index { Some(i) => meta.get_mut(key).and_then(|v| v.idx_mut(i)), None => meta.get_mut(key) }.ok_or_else(|| anyhow!("MetaData {key}"))?;
    *slot = match slot {
        Node::Int(v) => Node::Int(*v + grown as i32), Node::U32(v) => Node::U32((*v as i64 + grown) as u32),
        Node::I64(v) => Node::I64(*v + grown), Node::U64(v) => Node::U64((*v as i64 + grown) as u64),
        other => bail!("MetaData {key}: {other:?}"),
    };
    Ok(())
}

/// Register saved Bools (progress.sav) and their eight-byte records.
pub fn add_saved_flags(raw: &[u8], flags: &BTreeMap<String, bool>) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    let root = &mut doc.root;
    let mut known: std::collections::HashSet<u64> = std::collections::HashSet::new();
    for (_, entries) in root.get("Data").and_then(|d| d.as_map()).ok_or_else(|| anyhow!("GameData"))? {
        for e in entries.as_arr().map(|a| a.as_slice()).unwrap_or(&[]) { if let Some(h) = hash_of(e) { known.insert(h); } }
    }
    let template = root.get("Data").and_then(|d| d.get("Bool")).and_then(|b| b.as_arr()).unwrap().iter()
        .find(|e| e.get("SaveFileIndex").and_then(|v| v.as_i64()) == Some(0) && e.get("ResetTypeValue").and_then(|v| v.as_i64()) == Some(8))
        .cloned().ok_or_else(|| anyhow!("no saved Bool template"))?;
    let bools = root.get_mut("Data").and_then(|d| d.get_mut("Bool")).and_then(|b| b.as_arr_mut()).unwrap();
    for (name, default) in flags {
        let key = murmur3(name);
        if !known.insert(key as u64) { bail!("Tracking flag collision: {name}"); }
        let mut entry = template.clone();
        entry.set("Hash", Node::U32(key));
        entry.set("DefaultValue", Node::Bool(*default));
        bools.push(entry);
    }
    let grown = 8 * flags.len() as i64;
    let meta = root.get_mut("MetaData").unwrap();
    bump(meta, "SaveDataSize", Some(0), grown)?;
    bump(meta, "SaveDataOffsetPos", Some(0), grown)?;
    bump(meta, "AllDataSaveSize", None, grown)?;
    bump(meta, "AllDataSaveOffset", None, grown)?;
    Ok(byml::dump(&doc))
}

/// Copy a pack-local resource and its `$parent` chain.
pub fn copy_ref(source: &Pack, r: &str, files: &mut Pack) -> Result<()> {
    let mut path = pack_path(r);
    while let Some(p) = path {
        let Some(data) = get(source, &p) else { break };
        put(files, &p, data.clone());
        if !p.ends_with(".bgyml") { return Ok(()); }
        let parent = byml::load(data)?.root;
        path = parent.get("$parent").and_then(|v| v.as_str()).and_then(pack_path);
    }
    Ok(())
}

/// Python `uuid.uuid5(namespace, name)`.
pub fn uuid5(namespace: &uuid::Uuid, name: &str) -> String {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(namespace.as_bytes());
    h.update(name.as_bytes());
    let d = h.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&d[..16]);
    b[6] = (b[6] & 0x0f) | 0x50;
    b[8] = (b[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(b).to_string()
}

pub fn stable_guid(text: &str) -> String { uuid5(&uuid::Uuid::NAMESPACE_URL, &format!("oot-randomizer/{text}")) }

pub fn ainb_default(name: &str, value: Value) -> Value {
    json!({"Name": name, "Default Value": value, "Node Index": -1, "Output Index": 0, "Flags": ["Uses Default"]})
}

fn flag_setter(index: usize, flag: &str, guid: &str) -> Value {
    json!({"Node Type": "UserDefined", "Node Index": index, "Name": "OneShotSetNonStructGameDataBool", "GUID": guid,
        "Flags": [], "Queries": [], "Attachments": [],
        "Properties": {"Bool": [{"Name": "ExecuteEveryFrame", "Default Value": false, "Flags": []}]},
        "Parameters": {"Inputs": {"Int": [ainb_default("GameDataIndex", json!(-1))], "Bool": [ainb_default("Value", json!(true))],
            "String": [ainb_default("GameDataFullName", json!(flag))]}, "Outputs": {}},
        "XLink Actions": [], "Plugs": {}})
}

fn node_index(n: &Value) -> i64 { n["Node Index"].as_i64().unwrap_or(-1) }
fn obj_update(target: &mut Value, items: Value) { if let (Some(t), Value::Object(m)) = (target.as_object_mut(), items) { for (k, v) in m { t.insert(k, v); } } }

/// Clone an event AI and sequence a GameData write after the native pouch push.
pub fn instrument_pickup_event(raw: &[u8], flag: &str, filename: &str, canonical: Option<&str>, also_set: &[String], skip_if_collected: bool) -> Result<Vec<u8>> {
    let original = crate::ainb::load_dict(raw)?;
    let mut document = original.clone();
    if document["Version"].as_i64() != Some(0x408) { bail!("Unexpected AINB version for first collection."); }
    let nodes = document["Nodes"].as_array().ok_or_else(|| anyhow!("Nodes"))?.clone();
    let pushes: Vec<&Value> = nodes.iter().filter(|n| n["Name"] == "OneShotPouchContentPushToPouchOwnInEvent").collect();
    if pushes.len() != 1 { bail!("Native pickup action ambiguous or missing."); }
    let push = node_index(pushes[0]);
    let mut parents: Vec<(usize, usize)> = vec![];
    for (ni, n) in nodes.iter().enumerate() {
        if let Some(children) = n["Plugs"]["Child"].as_array() {
            for (pi, plug) in children.iter().enumerate() { if node_index(plug) == push { parents.push((ni, pi)); } }
        }
    }
    if parents.is_empty() { bail!("Pickup action without an executable parent."); }
    let mut sequential = nodes.iter().find(|n| n["Node Type"] == "Element_Sequential").cloned().ok_or_else(|| anyhow!("Sequential template missing from the get graph."))?;
    let count = nodes.len();
    let (sequence_index, setter_index, query_index, selector_index) = (count, count + 1, count + 2, count + 3);
    let mut nodes = nodes;
    for (ni, pi) in &parents { nodes[*ni]["Plugs"]["Child"][*pi]["Node Index"] = json!(if canonical.is_some() { selector_index } else { sequence_index }); }
    obj_update(&mut sequential, json!({"Node Index": sequence_index, "GUID": stable_guid(&format!("{flag}/sequence")),
        "Queries": [], "Attachments": [], "Flags": [], "Parameters": {"Inputs": {}, "Outputs": {}}, "XLink Actions": [],
        "Plugs": {"Child": [{"Node Index": push, "Name": ""}, {"Node Index": setter_index, "Name": ""}]}}));
    if let Some(props) = sequential["Properties"]["Bool"].as_array_mut() {
        for p in props { if p["Name"] == "IsLoop" { p["Default Value"] = json!(false); } }
    }
    let setter = flag_setter(setter_index, flag, &stable_guid(&format!("{flag}/setter")));
    document["Filename"] = json!(filename);
    nodes.push(sequential);
    nodes.push(setter.clone());
    let base: Vec<Value> = nodes[..sequence_index].to_vec();
    let noop = || base.iter().find(|n| n["Name"] == "OneshotDoNothing").map(node_index).ok_or_else(|| anyhow!("no noop"));
    if let Some(canonical) = canonical {
        let mut query = base.iter().find(|n| n["Name"] == "QueryPouchMgrIsEnablePushToPouch").cloned().ok_or_else(|| anyhow!("no pouch query"))?;
        obj_update(&mut query, json!({"Node Index": query_index, "GUID": stable_guid(&format!("{flag}/can-add")), "Queries": [], "Plugs": {}}));
        query["Parameters"]["Inputs"] = json!({"String": [ainb_default("ActorName", json!(canonical))]});
        let mut selector = base.iter().find(|n| n["Node Type"] == "Element_BoolSelector").cloned().ok_or_else(|| anyhow!("no selector"))?;
        obj_update(&mut selector, json!({"Node Index": selector_index, "GUID": stable_guid(&format!("{flag}/guard")), "Queries": [query_index],
            "Attachments": [], "Flags": [], "XLink Actions": []}));
        selector["Parameters"] = json!({"Inputs": {"Bool": [{"Name": "Input", "Default Value": false, "Node Index": query_index, "Output Index": 0, "Flags": []}]}, "Outputs": {}});
        selector["Plugs"] = json!({"Generic": [{"Node Index": query_index, "Name": "Input", "Unknown 1": 0, "Unknown 2": 0}],
            "Child": [{"Node Index": sequence_index, "Name": "True"}, {"Node Index": noop()?, "Name": "False"}]});
        nodes.push(query);
        nodes.push(selector);
    }
    if skip_if_collected {
        let (fq, fs) = (nodes.len(), nodes.len() + 1);
        let mut flag_query = base.iter().find(|n| n["Name"] == "QueryGetNonStructGameDataBool").cloned().ok_or_else(|| anyhow!("no flag query"))?;
        obj_update(&mut flag_query, json!({"Node Index": fq, "GUID": stable_guid(&format!("{flag}/already-collected")), "Queries": [], "Plugs": {}}));
        flag_query["Parameters"]["Inputs"]["String"] = json!([ainb_default("GameDataFullName", json!(flag))]);
        let mut flag_selector = base.iter().find(|n| n["Node Type"] == "Element_BoolSelector").cloned().unwrap();
        let eligible = if canonical.is_some() { selector_index } else { sequence_index };
        obj_update(&mut flag_selector, json!({"Node Index": fs, "GUID": stable_guid(&format!("{flag}/first-only")), "Queries": [fq],
            "Attachments": [], "Flags": [], "XLink Actions": []}));
        flag_selector["Parameters"] = json!({"Inputs": {"Bool": [{"Name": "Input", "Default Value": false, "Node Index": fq, "Output Index": 0, "Flags": []}]}, "Outputs": {}});
        flag_selector["Plugs"] = json!({"Generic": [{"Node Index": fq, "Name": "Input", "Unknown 1": 0, "Unknown 2": 0}],
            "Child": [{"Node Index": noop()?, "Name": "True"}, {"Node Index": eligible, "Name": "False"}]});
        for (ni, pi) in &parents { nodes[*ni]["Plugs"]["Child"][*pi]["Node Index"] = json!(fs); }
        nodes.push(flag_query);
        nodes.push(flag_selector);
    }
    for extra in also_set {
        let mut extra_setter = setter.clone();
        let at = nodes.len();
        obj_update(&mut extra_setter, json!({"Node Index": at, "GUID": stable_guid(&format!("{flag}/also/{extra}"))}));
        extra_setter["Parameters"]["Inputs"]["String"] = json!([ainb_default("GameDataFullName", json!(extra))]);
        nodes[sequence_index]["Plugs"]["Child"].as_array_mut().unwrap().push(json!({"Node Index": at, "Name": ""}));
        nodes.push(extra_setter);
    }
    document["Nodes"] = Value::Array(nodes);
    let result = crate::ainb::Ainb::from_dict(&document)?.to_binary()?;
    let checked = crate::ainb::load_dict(&result)?;
    if checked["Commands"] != original["Commands"] { bail!("Get commands changed unexpectedly."); }
    Ok(result)
}

pub type Texts = Box<dyn Fn(&str) -> Vec<(&'static str, String)> + Send + Sync>;

/// `texts`: new actor → its four get-item texts for a language.
pub fn patch_item_messages(raw_archive: &[u8], language: &str, texts: &[(String, &Texts)]) -> Result<Vec<u8>> {
    let mut files = byml::sarc(raw_archive)?;
    let Some(raw) = get(&files, MESSAGE_FILE) else { bail!("Item messages missing from the archive {language}") };
    let mut message = msbt::load(raw)?;
    if message.get(&format!("{TEMPLATE}_GetMessage")).is_none() { bail!("Soul template message missing: {language}"); }
    let mut sorted: Vec<&(String, &Texts)> = texts.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    for (actor, f) in sorted {
        for (suffix, text) in f(language) { message.add(&format!("{actor}_{suffix}"), &text)?; }
    }
    put(&mut files, MESSAGE_FILE, msbt::dump(&message));
    Ok(byml::build_sarc(&files, 8))
}

pub struct ItemSpec {
    pub actor: String,
    pub model: String,
    pub event_name: String,
    pub event_member: String,
    pub event_ain: String,
    pub texts: Texts,
    pub model_info: Vec<(String, Node)>,
    pub files: Pack,
    pub components: Vec<(String, Node)>,
    pub actor_info: Vec<(String, Node)>,
}

pub fn language_of(path: &str) -> String { path.rsplit('/').next().unwrap().split('.').next().unwrap().to_string() }

fn map_update(target: &mut Node, items: &[(String, Node)]) { for (k, v) in items { target.set(k, v.clone()); } }

fn sort_rows(rows: &mut [Node]) {
    rows.sort_by(|a, b| a.get("__RowId").and_then(|v| v.as_str()).unwrap_or("").cmp(b.get("__RowId").and_then(|v| v.as_str()).unwrap_or("")));
}

/// New key-item pouch actors from the Forest Medallion template. Returns (modified, new).
pub fn build_item_files(read_raw: ReadRaw, specs: Vec<ItemSpec>, message_archives: &[String]) -> Result<(Files, NewFiles)> {
    let mut modified = Files::new();
    let mut new = NewFiles::new();
    if specs.is_empty() { return Ok((modified, new)); }
    let mut specs = specs;
    specs.sort_by(|a, b| a.actor.cmp(&b.actor));
    let too_long: Vec<&str> = specs.iter().filter(|s| s.actor.len() > MAX_ACTOR_NAME).map(|s| s.actor.as_str()).collect();
    if !too_long.is_empty() { bail!("Generated actor names too long for the game: {}", too_long.join(", ")); }
    let actors: Vec<String> = specs.iter().map(|s| s.actor.clone()).collect();
    let event_pack = byml::sarc(&read_raw(EVENT_PACK)?)?;
    let get_event = get(&event_pack, EVENT_MEMBER).ok_or_else(|| anyhow!("PouchContent event missing"))?.clone();
    let template = byml::sarc(&read_raw(&format!("Pack/Actor/{TEMPLATE}.pack.zs"))?)?;
    let mut models: BTreeMap<String, Document> = BTreeMap::new();
    for spec in &specs {
        if !models.contains_key(&spec.model) {
            let pack = byml::sarc(&read_raw(&format!("Pack/Actor/{}.pack.zs", spec.model))?)?;
            let info = get(&pack, &format!("Component/ModelInfo/{}.engine__component__ModelInfo.bgyml", spec.model)).ok_or_else(|| anyhow!("ModelInfo of {}", spec.model))?;
            models.insert(spec.model.clone(), byml::load(info)?);
        }
    }
    let actor_param = format!("Actor/{TEMPLATE}.engine__actor__ActorParam.bgyml");
    let model_info = format!("Component/ModelInfo/{TEMPLATE}.engine__component__ModelInfo.bgyml");
    if get(&template, &actor_param).is_none() || get(&template, &model_info).is_none() { bail!("Unexpected key item template for souls."); }
    let build = |spec: &ItemSpec| -> Result<(String, (Vec<u8>, String))> {
        let actor = &spec.actor;
        let mut files: Pack = template.iter().filter(|(k, _)| *k != actor_param && *k != model_info).cloned().collect();
        let mut param = byml::load(get(&template, &actor_param).unwrap())?;
        {
            let components = param.root.get_mut("Components").ok_or_else(|| anyhow!("Components"))?;
            components.set("ModelInfoRef", Node::Str(format!("?Component/ModelInfo/{actor}.engine__component__ModelInfo.bgyml")));
            if !components.contains("ActorNameRef") { bail!("Soul template actor name not found."); }
            components.set("ActorNameRef", Node::Str(format!("?ActorSystem/ActorName/{actor}.engine__actor__ActorName.bgyml")));
        }
        let flag = format!("{FLAG_PREFIX}{actor}");
        put(&mut files, &spec.event_member, instrument_pickup_event(&get_event, &flag, &spec.event_name, None, &[], true)?);
        let event_param = format!("Component/EventPerformerParam/{actor}.engine__component__EventPerformerParam.bgyml");
        put(&mut files, &event_param, byml::dump(&Document { big_endian: false, version: 7, root: Node::Map(vec![
            ("EventUniqueAin".into(), Node::Str(spec.event_ain.clone())), ("UseEventUniqueAin".into(), Node::Bool(true))]) }));
        {
            let components = param.root.get_mut("Components").unwrap();
            components.set("EventPerformerRef", Node::Str(format!("?{event_param}")));
        }
        for (p, d) in &spec.files { put(&mut files, p, d.clone()); }
        map_update(param.root.get_mut("Components").unwrap(), &spec.components);
        put(&mut files, &format!("Actor/{actor}.engine__actor__ActorParam.bgyml"), byml::dump(&param));
        let mut model = models[&spec.model].clone();
        map_update(&mut model.root, &spec.model_info);
        put(&mut files, &format!("Component/ModelInfo/{actor}.engine__component__ModelInfo.bgyml"), byml::dump(&model));
        Ok((format!("Pack/Actor/{actor}.pack.zs"), (byml::build_sarc(&files, 8), format!("Pack/Actor/{TEMPLATE}.pack.zs"))))
    };
    new.extend(crate::parallel::map(&specs, build, |_| {})?);
    for (table, path) in RSDB_FILES {
        let mut doc = byml::load(&read_raw(path)?)?;
        let rows = doc.root.as_arr_mut().ok_or_else(|| anyhow!("{table} rows"))?;
        let by_id = |rows: &Vec<Node>, id: &str| rows.iter().rev().find(|r| r.get("__RowId").and_then(|v| v.as_str()) == Some(id)).cloned();
        if by_id(rows, TEMPLATE).is_none() || actors.iter().any(|a| by_id(rows, a).is_some()) { bail!("Unexpected {table} table for souls."); }
        let template_row = by_id(rows, TEMPLATE).unwrap();
        let mut added = vec![];
        for spec in &specs {
            let mut row = template_row.clone();
            row.set("__RowId", Node::Str(spec.actor.clone()));
            if *table == "ActorInfo" {
                let model_row = by_id(rows, &spec.model).ok_or_else(|| anyhow!("ActorInfo row {}", spec.model))?;
                row.set("ActorName", Node::Str(spec.actor.clone()));
                for key in ["FmdbName", "ModelProjectName", "ModelAabbMax", "ModelAabbMin", "ModelVariationFmabName", "AnimationResources", "ASInfoAutoPlayMaterials"] {
                    if let Some(v) = model_row.get(key) { row.set(key, v.clone()); }
                }
                map_update(&mut row, &spec.model_info);
                map_update(&mut row, &spec.actor_info);
                let a = row.get("InstanceHeapSize").and_then(|v| v.as_i64()).unwrap_or(0);
                let b = model_row.get("InstanceHeapSize").and_then(|v| v.as_i64()).unwrap_or(0);
                if b > a { let v = model_row.get("InstanceHeapSize").unwrap().clone(); row.set("InstanceHeapSize", v); }
            }
            added.push(row);
        }
        rows.extend(added);
        sort_rows(rows);
        modified.insert(path.to_string(), byml::dump(&doc));
    }
    let mut doc = byml::load(&read_raw(GAMEDATA)?)?;
    let (index, grown) = {
        let data = doc.root.get_mut("Data").unwrap();
        let mut known = std::collections::HashSet::new();
        for (_, entries) in data.as_map().unwrap() { for e in entries.as_arr().map(|a| a.as_slice()).unwrap_or(&[]) { if let Some(h) = hash_of(e) { known.insert(h); } } }
        let sample = data.get("Bool").unwrap().as_arr().unwrap().iter().find(|e| hash_of(e) == Some(murmur3(&format!("{FLAG_PREFIX}{TEMPLATE}")) as u64)).cloned().ok_or_else(|| anyhow!("template flag"))?;
        let bools = data.get_mut("Bool").unwrap().as_arr_mut().unwrap();
        for actor in &actors {
            let value = murmur3(&format!("{FLAG_PREFIX}{actor}"));
            if known.contains(&(value as u64)) { bail!("Flag collision for {actor}"); }
            let mut entry = sample.clone();
            entry.set("Hash", Node::U32(value));
            entry.set("DefaultValue", Node::Bool(false));
            bools.push(entry);
        }
        let struct_hash = murmur3(FLAG_PREFIX.trim_end_matches('.')) as u64;
        let structs = data.get_mut("Struct").unwrap().as_arr_mut().unwrap();
        let members = structs.iter_mut().find(|e| hash_of(e) == Some(struct_hash)).and_then(|e| e.get_mut("DefaultValue")).and_then(|v| v.as_arr_mut()).ok_or_else(|| anyhow!("IsGet struct"))?;
        let template_member = members.iter().find(|m| hash_of(m) == Some(murmur3(TEMPLATE) as u64)).ok_or_else(|| anyhow!("IsGet template"))?;
        if template_member.get("Value").and_then(|v| v.as_u64()) != Some(murmur3(&format!("{FLAG_PREFIX}{TEMPLATE}")) as u64) { bail!("Unexpected IsGet structure for souls."); }
        for actor in &actors {
            if members.iter().any(|m| hash_of(m) == Some(murmur3(actor) as u64)) { bail!("IsGet member already present for {actor}"); }
            members.push(Node::Map(vec![("Hash".into(), Node::U32(murmur3(actor))), ("Value".into(), Node::U32(murmur3(&format!("{FLAG_PREFIX}{actor}"))))]));
        }
        (sample.get("SaveFileIndex").and_then(|v| v.as_i64()).unwrap_or(0) as usize, 8 * actors.len() as i64)
    };
    {
        let meta = doc.root.get_mut("MetaData").unwrap();
        bump(meta, "SaveDataSize", Some(index), grown)?;
        bump(meta, "SaveDataOffsetPos", Some(index), grown)?;
        bump(meta, "AllDataSaveSize", None, grown)?;
        bump(meta, "AllDataSaveOffset", None, grown)?;
    }
    modified.insert(GAMEDATA.to_string(), byml::dump(&doc));
    let texts: Vec<(String, &Texts)> = specs.iter().map(|s| (s.actor.clone(), &s.texts)).collect();
    modified.extend(crate::parallel::map(message_archives, |path| Ok::<_, anyhow::Error>((path.clone(), patch_item_messages(&read_raw(path)?, &language_of(path), &texts)?)), |_| {})?);
    Ok((modified, new))
}
