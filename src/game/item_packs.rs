//! Derived actors (freestanding, under water, dropped, shop forms of an item): their packs and RSDB rows
//! (game/item_forms.build_pack, add_rsdb_rows).
use crate::formats::byml::{self, Document, Node};
use crate::game::item_forms::*;
use crate::patching::item_build::{copy_ref, get, put};
use anyhow::{anyhow, bail, Result};

pub type ReadPack<'a> = &'a (dyn Fn(&str) -> Result<Option<Pack>> + Sync);

pub fn doc(root: Node) -> Document { Document { big_endian: false, version: 7, root } }
pub fn dump_root(root: Node) -> Vec<u8> { byml::dump(&doc(root)) }
pub fn map(items: Vec<(&str, Node)>) -> Node { Node::Map(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect()) }
pub fn comp<'a>(components: &'a [(String, Node)], key: &str) -> Option<&'a Node> { components.iter().find(|(k, _)| k == key).map(|(_, v)| v) }
fn comp_str<'a>(components: &'a [(String, Node)], key: &str) -> Option<&'a str> { comp(components, key).and_then(|v| v.as_str()) }

/// World pickups play their get event every time (WORLD_POUCH_FLAGS).
pub const WORLD_POUCH_FLAGS: [(&str, bool); 2] = [("PlayGetEventManyTimes", true), ("IsPlayGetEventPouchMax", true)];

fn components_mut(document: &mut Document) -> &mut Node {
    if document.root.get("Components").is_none() { document.root.set("Components", Node::Map(vec![])); }
    document.root.get_mut("Components").unwrap()
}

/// Components of a GameParameterTable, `$parent` chain merged (child wins).
fn table_components(pack: &Pack, r: Option<&str>) -> Result<Vec<(String, Node)>> {
    let mut chain = vec![];
    let mut path = r.and_then(pack_path);
    while let Some(p) = path {
        let Some(raw) = get(pack, &p) else { break };
        let document = byml::load(raw)?.root;
        path = document.get("$parent").and_then(|v| v.as_str()).and_then(pack_path);
        chain.push(document);
    }
    let mut merged: Vec<(String, Node)> = vec![];
    for document in chain.iter().rev() {
        if let Some(Node::Map(m)) = document.get("Components") {
            for (k, v) in m { match merged.iter_mut().find(|(x, _)| x == k) { Some(s) => s.1 = v.clone(), None => merged.push((k.clone(), v.clone())) } }
        }
    }
    Ok(merged)
}

fn merge_game_parameters(derived: &str, source: &Pack, source_components: &[(String, Node)], files: &mut Pack, components: &mut Node, inherited: &[(String, Node)]) -> Result<()> {
    let source_table = table_components(source, comp_str(source_components, "GameParameterTableRef"))?;
    let template_ref = components.get("GameParameterTableRef").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from)
        .or_else(|| comp_str(inherited, "GameParameterTableRef").map(String::from));
    let template_path = template_ref.as_deref().and_then(pack_path);
    let Some(template_path) = template_path.filter(|p| get(files, p).is_some()) else { bail!("Model parameter table not found for {derived}") };
    let template_table = table_components(files, template_ref.as_deref())?;
    let added: Vec<(String, Node)> = source_table.into_iter().filter(|(k, _)| !template_table.iter().any(|(t, _)| t == k)).collect();
    if added.is_empty() { return Ok(()); }
    let mut table = byml::load(get(files, &template_path).unwrap())?;
    let c = components_mut(&mut table);
    for (k, v) in &added { c.set(k, v.clone()); }
    for (_, r) in &added { if let Some(r) = r.as_str() { copy_ref(source, r, files)?; } }
    let new_table = format!("GameParameter/GameParameterTable/{derived}.engine__actor__GameParameterTable.bgyml");
    put(files, &new_table, byml::dump(&table));
    components.set("GameParameterTableRef", Node::str(&format!("?{new_table}")));
    Ok(())
}

/// SARC bytes of a derived actor and its template pack path.
pub fn build_pack(derived: &str, read_pack: ReadPack) -> Result<(Vec<u8>, String)> {
    let canonical = canonical_of(derived)?;
    let world = is_world_derived(derived);
    let template_name = if world { world_template(derived) } else { SHOP_TEMPLATE };
    let template = read_pack(template_name)?;
    let source = read_pack(&canonical)?;
    let (Some(template), Some(source)) = (template, source) else { bail!("Model or object missing for {derived}") };
    let source_components = resolve_components(&source, &canonical)?;
    let template_param = format!("Actor/{template_name}.engine__actor__ActorParam.bgyml");
    let mut files: Pack = template.iter().filter(|(k, _)| *k != template_param).cloned().collect();
    let mut document = byml::load(get(&template, &template_param).ok_or_else(|| anyhow!("template param"))?)?;
    let mut components = components_mut(&mut document).clone();
    if template_name == DROP_TEMPLATE { for key in DROP_TEMPLATE_DROPPED { components.remove(key); } }
    for key in ["ModelInfoRef", "AnimationRef", "ActorNameRef", "ASRef"] {
        if let Some(v) = comp(&source_components, key) {
            components.set(key, v.clone());
            if let Some(r) = v.as_str() { copy_ref(&source, r, &mut files)?; }
        }
    }
    if world {
        let effect = comp_str(&source_components, "ELinkRef");
        let effect_path = effect.and_then(pack_path);
        let user: Option<String> = match effect_path.as_ref().and_then(|p| get(&source, p)) {
            Some(raw) => byml::load(raw)?.root.get("UserName").and_then(|v| v.as_str()).map(String::from),
            None => if effect.map(|e| !e.is_empty()).unwrap_or(false) { Some(canonical.clone()) } else { None },
        };
        if keeps_own_effect(derived, &canonical, user.as_deref()) {
            components.set("ELinkRef", comp(&source_components, "ELinkRef").cloned().unwrap_or(Node::Null));
            if let Some(e) = effect { copy_ref(&source, e, &mut files)?; }
        } else if is_underwater(derived) {
            let glow = read_pack(GLOW_PACK)?;
            let elink = glow_elink();
            let data = glow.as_ref().and_then(|g| get(g, &elink)).ok_or_else(|| anyhow!("Pickup glow not found: {GLOW_ACTOR}"))?;
            put(&mut files, &elink, data.clone());
            components.set("ELinkRef", Node::str(&format!("?{elink}")));
        } else {
            components.set("ELinkRef", Node::str(""));
        }
        let has_sound = comp(&source_components, "SLinkRef").is_some();
        if !keeps_token_links(template_name, has_sound) {
            if let Some(v) = comp(&source_components, "SLinkRef") {
                components.set("SLinkRef", v.clone());
                if let Some(r) = v.as_str() { copy_ref(&source, r, &mut files)?; }
            } else { components.remove("SLinkRef"); }
        }
    }
    let pouch_ref = comp_str(&source_components, "PouchContentRef").map(String::from);
    let Some(pouch_ref) = pouch_ref.filter(|r| pack_path(r).map(|p| get(&source, &p).is_some()).unwrap_or(false)) else { bail!("Pouch content not found for {canonical}") };
    copy_ref(&source, &pouch_ref, &mut files)?;
    let pouch_path = format!("Component/PouchContentParam/{derived}.game__component__PouchContentParam.bgyml");
    let pp = pack_path(&pouch_ref).unwrap();
    let mut pouch = vec![("$parent", Node::str(&format!("Work/{}.gyml", &pp[..pp.len() - ".bgyml".len()]))),
        ("PouchActor", Node::str(&format!("Work/Actor/{canonical}.engine__actor__ActorParam.gyml"))), ("DefaultAutoGet", Node::Bool(true))];
    if world { for (k, v) in WORLD_POUCH_FLAGS { pouch.push((k, Node::Bool(v))); } }
    put(&mut files, &pouch_path, dump_root(map(pouch)));
    components.set("PouchContentRef", Node::str(&format!("?{pouch_path}")));
    let inherited = resolve_components(&template, template_name)?;
    merge_game_parameters(derived, &source, &source_components, &mut files, &mut components, &inherited)?;
    if canonical.starts_with("Item_Soul_") {
        if !world { bail!("Soul in a shop not supported: {derived}"); }
        let member = crate::catalog::souls::soul_event_member(&canonical);
        let data = get(&source, &member).ok_or_else(|| anyhow!("Soul get event missing: {canonical}"))?.clone();
        put(&mut files, &member, data);
        let event_param = format!("Component/EventPerformerParam/{derived}.engine__component__EventPerformerParam.bgyml");
        put(&mut files, &event_param, dump_root(map(vec![
            ("$parent", Node::str("Work/Component/EventPerformerParam/PouchContent_PickUpItem.engine__component__EventPerformerParam.gyml")),
            ("AlwaysEventMember", Node::Bool(true)), ("UseEventUniqueAin", Node::Bool(true)),
            ("EventUniqueAin", Node::str(&crate::catalog::souls::soul_event_ain(&canonical)))])));
        components.set("EventPerformerRef", Node::str(&format!("?{event_param}")));
    }
    if !world {
        let token = read_pack(WORLD_TEMPLATE)?.ok_or_else(|| anyhow!("NoRespawn setting not found."))?;
        let setting = resolve_components(&token, WORLD_TEMPLATE)?;
        let Some(setting) = comp_str(&setting, "ActorGameDataSetting").filter(|s| s.contains("NoRespawn")).map(String::from) else { bail!("NoRespawn setting not found.") };
        components.set("ActorGameDataSetting", Node::str(&setting));
        let price_path = format!("GameParameter/PriceParam/{derived}.game__pouchcontent__PriceParam.bgyml");
        put(&mut files, &price_path, dump_root(map(vec![("BuyingPrice", Node::Int(SHOP_PRICE as i32)), ("SellingPrice", Node::Int(1))])));
        let table_path = components.get("GameParameterTableRef").and_then(|v| v.as_str()).and_then(pack_path);
        let Some(table_path) = table_path.filter(|p| get(&files, p).is_some()) else { bail!("Shop parameter table not found.") };
        let mut table = byml::load(get(&files, &table_path).unwrap())?;
        components_mut(&mut table).set("PriceParam", Node::str(&format!("?{price_path}")));
        let new_table = format!("GameParameter/GameParameterTable/{derived}.engine__actor__GameParameterTable.bgyml");
        put(&mut files, &new_table, byml::dump(&table));
        components.set("GameParameterTableRef", Node::str(&format!("?{new_table}")));
    }
    *components_mut(&mut document) = components;
    put(&mut files, &format!("Actor/{derived}.engine__actor__ActorParam.bgyml"), byml::dump(&document));
    Ok((byml::build_sarc(&files, 8), format!("Pack/Actor/{template_name}.pack.zs")))
}

fn row_id(r: &Node) -> &str { r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("") }

/// RSDB tables in RSDB_TABLES order: (name, rows).
pub type Tables = Vec<(String, Vec<Node>)>;

/// Tables being completed: the place of every row (the last one of a name), new rows at the end.
pub struct Rows<'t> { tables: &'t mut Tables, places: Vec<std::collections::HashMap<String, usize>> }
impl<'t> Rows<'t> {
    pub fn new(tables: &'t mut Tables) -> Rows<'t> {
        let places = tables.iter().map(|(_, rows)| rows.iter().enumerate().map(|(i, r)| (row_id(r).to_string(), i)).collect()).collect();
        Rows { tables, places }
    }
    fn has(&self, table: usize, id: &str) -> bool { self.places[table].contains_key(id) }
    fn push(&mut self, table: usize, row: Node) {
        let rows = &mut self.tables[table].1;
        self.places[table].insert(row_id(&row).to_string(), rows.len());
        rows.push(row);
    }
    /// The rows of the derived actor `standard`, under the name `actor`.
    pub fn alias(&mut self, standard: &str, actor: &str) -> Result<()> {
        for (table, mut row) in self.derived(standard)? {
            row.set("__RowId", Node::str(actor));
            self.push(table, row);
        }
        Ok(())
    }
    /// Sort every table by `__RowId`.
    pub fn sort(self) { for (_, rows) in self.tables.iter_mut() { rows.sort_by(|a, b| row_id(a).cmp(row_id(b))); } }

    /// The rows of the derived actor, one for each table.
    fn derived(&self, derived: &str) -> Result<Vec<(usize, Node)>> {
        let canonical = canonical_of(derived)?;
        let world = is_world_derived(derived);
        let template = if world { world_template(derived) } else { SHOP_TEMPLATE };
        let mut made = vec![];
        for name in RSDB_TABLES {
            let table = self.tables.iter().position(|(n, _)| n == name).ok_or_else(|| anyhow!("table {name}"))?;
            let (rows, places) = (&self.tables[table].1, &self.places[table]);
            let find = |id: &str| places.get(id).copied();
            let base = if *name == "PouchActorInfo" {
                find(&canonical).or_else(|| find(if world { WORLD_TEMPLATE } else { SHOP_TEMPLATE }))
            } else { find(template) };
            let Some(base) = base else { bail!("Template row {name} missing for {derived}") };
            let mut row = rows[base].clone();
            row.set("__RowId", Node::str(derived));
            let source = find(&canonical).map(|i| rows[i].clone());
            if *name == "ActorInfo" {
                let Some(source) = source else { bail!("Ligne ActorInfo absente : {canonical}") };
                row.set("ActorName", source.get("ActorName").cloned().unwrap_or(Node::str(&canonical)));
                for key in MODEL_KEYS {
                    match source.get(key) { Some(v) => row.set(key, v.clone()), None => { row.remove(key); } }
                }
                let user = source.get("ELinkUserName").and_then(|v| v.as_str());
                if world && !keeps_own_effect(derived, &canonical, user) {
                    if is_underwater(derived) { row.set("ELinkUserName", Node::str(GLOW_ACTOR)); } else { row.remove("ELinkUserName"); }
                }
                if let Some(heap) = source.get("InstanceHeapSize") {
                    let current = row.get("InstanceHeapSize").cloned();
                    let keep_current = current.as_ref().map(|c| c.as_f64().unwrap_or(0.0) >= heap.as_f64().unwrap_or(0.0)).unwrap_or(false);
                    row.set("InstanceHeapSize", if keep_current { current.unwrap() } else if current.is_none() && heap.as_f64().unwrap_or(0.0) <= 0.0 { Node::Int(0) } else { heap.clone() });
                }
            } else if *name == "GameActorInfo" {
                if let Some(v) = source.as_ref().and_then(|s| s.get("ModelVariationAnims")) { row.set("ModelVariationAnims", v.clone()); }
            } else if *name == "PouchActorInfo" && derived.starts_with(SHOP_PREFIX) {
                row.set("BuyingPrice", Node::Int(SHOP_PRICE as i32));
                row.set("SellingPrice", Node::Int(1));
            }
            made.push((table, row));
        }
        Ok(made)
    }
}

/// Append RSDB rows of derived actors, then sort every table by `__RowId`.
pub fn add_rsdb_rows(tables: &mut Tables, derived_list: &[String]) -> Result<()> {
    let mut rows = Rows::new(tables);
    for derived in derived_list {
        for (table, row) in rows.derived(derived)? {
            if rows.has(table, derived) { bail!("Row {} already present: {derived}", RSDB_TABLES[table]); }
            rows.push(table, row);
        }
    }
    rows.sort();
    Ok(())
}
