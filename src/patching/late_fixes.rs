//! Last resource fixes of a seed: bomb_refills, elemental_arrows, magic_capacity (patching/*.py).
use crate::formats::byml::{self, build_sarc, sarc, Node};
use crate::patching::item_build::NewFiles;
use anyhow::{anyhow, bail, Result};
use std::collections::{BTreeMap, BTreeSet};

pub type Files = BTreeMap<String, Vec<u8>>;
pub const POUCH_TABLE: &str = "RSDB/PouchActorInfo.Product.111.rstbl.byml.zs";

fn set_file(files: &mut Vec<(String, Vec<u8>)>, path: &str, data: Vec<u8>) {
    if let Some(slot) = files.iter_mut().find(|(p, _)| p == path) { slot.1 = data; } else { files.push((path.to_string(), data)); }
}
fn get_file<'a>(files: &'a [(String, Vec<u8>)], path: &str) -> Option<&'a Vec<u8>> { files.iter().find(|(p, _)| p == path).map(|(_, d)| d) }

/// Apply `patch` to the native packs and every changed / generated actor pack.
fn apply_packs(existing: &mut Files, generated: &mut NewFiles, read: &dyn Fn(&str) -> Result<Vec<u8>>, natives: &[String],
               patch: &dyn Fn(&[u8]) -> Result<(Vec<u8>, Vec<String>)>) -> Result<()> {
    let mut paths: BTreeSet<String> = natives.iter().cloned().collect();
    paths.extend(existing.keys().filter(|p| p.starts_with("Pack/Actor/")).cloned());
    for path in paths {
        let raw = match existing.get(&path) { Some(b) => b.clone(), None => read(&path)? };
        let (patched, changed) = patch(&raw)?;
        if !changed.is_empty() { existing.insert(path, patched); }
    }
    let keys: Vec<String> = generated.keys().filter(|p| p.starts_with("Pack/Actor/")).cloned().collect();
    for path in keys {
        let (raw, template) = generated[&path].clone();
        let (patched, changed) = patch(&raw)?;
        if !changed.is_empty() { generated.insert(path, (patched, template)); }
    }
    Ok(())
}

// ---------------------------------------------------------------- bomb refills
const BAG_ACTOR: &str = "Work/Actor/Item_BombBag_Small.engine__actor__ActorParam.gyml";
fn bomb_natives() -> Vec<String> {
    let mut v: Vec<String> = ["Item_Bomb", "Item_Bombchu", "Npc_Hylia_ImperialSoldier_Bomb", "Obj_Bomb", "Obj_Bombchu", "Pouch_Bomb", "Pouch_Bombchu"]
        .iter().map(|a| format!("Pack/Actor/{a}.pack.zs")).collect();
    for i in 1..=8 { v.push(format!("Pack/Actor/Shop_BombchuBundle_{i:02}.pack.zs")); }
    v
}
fn bomb_patch_pack(raw: &[u8]) -> Result<(Vec<u8>, Vec<String>)> {
    let mut files = sarc(raw)?;
    let mut changed = vec![];
    for actor in ["Item_Bomb", "Item_Bombchu"] {
        let path = format!("Component/PouchContentParam/{actor}.game__component__PouchContentParam.bgyml");
        let Some(data) = get_file(&files, &path) else { continue };
        let mut doc = byml::load(data)?;
        let value = doc.root.get("SmallBagActor").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if value.is_empty() { continue; }
        if value != BAG_ACTOR { bail!("Unexpected bomb refill bag actor: {path}"); }
        doc.root.set("SmallBagActor", Node::str(""));
        set_file(&mut files, &path, byml::dump(&doc));
        changed.push(path);
    }
    Ok((if changed.is_empty() { raw.to_vec() } else { build_sarc(&files, 8) }, changed))
}
pub fn bomb_refills(existing: &mut Files, generated: &mut NewFiles, read: &dyn Fn(&str) -> Result<Vec<u8>>) -> Result<()> {
    apply_packs(existing, generated, read, &bomb_natives(), &bomb_patch_pack)
}

// ---------------------------------------------------------------- elemental arrows
const BOW_PACK: &str = "Pack/Actor/Pouch_Range_BowAndArrow_Normal.pack.zs";
const POUCH_UI: &str = "UI/Pouch/PouchTable/PouchTable.game__ui__PouchTable.bgyml";
const BOW_ACTOR: &str = "Pouch_Range_BowAndArrow_Normal";
const BOW_PARAM: &str = "GameParameter/AssginableItemParam/Weapon_Range_Bow.game__actor__AssginableItemParam.bgyml";
const OLD_PARAM: &str = "GameParameter/AssginableItemParam/Rando_NormalBow.game__actor__AssginableItemParam.bgyml";
const SOURCE_PARAM: &str = "GameParameter/AssginableItemParam/Item_Arrow_Ice.game__actor__AssginableItemParam.bgyml";
const GAME_TABLE: &str = "GameParameter/GameParameterTable/Pouch_Range_Bow.engine__actor__GameParameterTable.bgyml";

fn bow_patch_pack(raw: &[u8]) -> Result<Vec<u8>> {
    let mut files = sarc(raw)?;
    let mut doc = byml::load(get_file(&files, GAME_TABLE).ok_or_else(|| anyhow!("bow game table"))?)?;
    doc.root.get_mut("Components").ok_or_else(|| anyhow!("Components"))?.set("AssignableItemParam", Node::str(&format!("?{BOW_PARAM}")));
    set_file(&mut files, GAME_TABLE, byml::dump(&doc));
    files.retain(|(p, _)| p != OLD_PARAM);
    let mut param = byml::load(get_file(&files, SOURCE_PARAM).ok_or_else(|| anyhow!("ice param"))?)?;
    param.root.set("AssignableItem", Node::U32(crate::catalog::hashing::murmur3("Bow")));
    set_file(&mut files, BOW_PARAM, byml::dump(&param));
    Ok(build_sarc(&files, 8))
}
fn bow_patch_table(raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    let rows = doc.root.as_arr_mut().ok_or_else(|| anyhow!("rows"))?;
    let row = rows.iter_mut().find(|r| r.get("__RowId").and_then(|v| v.as_str()) == Some(BOW_ACTOR)).ok_or_else(|| anyhow!("bow row"))?;
    let cur = row.get("AssignableItem").and_then(|v| v.as_str()).unwrap_or("");
    if cur != "IceArrow" && cur != "Bow" { bail!("Unexpected normal bow assignable item."); }
    row.set("AssignableItem", Node::str("Bow"));
    Ok(byml::dump(&doc))
}
fn bow_patch_ui(raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    let mut found = BTreeSet::new();
    for slot in doc.root.get_mut("ItemArray").and_then(|a| a.as_arr_mut()).ok_or_else(|| anyhow!("ItemArray"))? {
        for row in slot.get_mut("Actor").and_then(|a| a.as_arr_mut()).ok_or_else(|| anyhow!("Actor"))? {
            for element in ["Fire", "Ice", "Light"] {
                if row.get("ActorShort").and_then(|v| v.as_str()) == Some(&format!("Item_Arrow_{element}")) {
                    row.set("IsUsableAdult", Node::Bool(true));
                    found.insert(element);
                }
            }
        }
    }
    if found.len() != 3 { bail!("Missing standalone elemental arrow menu entry."); }
    Ok(byml::dump(&doc))
}
/// trade_slots.patch_ui: the child trade items get their own slot, the egg and the chicken first.
/// In one slot, Zelda's Letter found early hid the egg and the chicken: Talon could not be woken.
pub fn trade_slots(raw: &[u8]) -> Result<Vec<u8>> {
    const CHILD: [&str; 3] = ["Item_AlarmCucco", "Item_WeirdEgg", "Item_ZeldaLetter"];
    const ADULT: [&str; 11] = ["Item_ClaimCheck", "Item_EyeDrop", "Item_EyeballFrog", "Item_Prescription", "Item_BrokenSword", "Item_PoacherSaw",
        "Item_OddPowder", "Item_OddMushroom", "Item_CojiroCucco", "Item_PocketCucco", "Item_PocketEgg"];
    fn short(row: &Node) -> &str { row.get("ActorShort").and_then(|v| v.as_str()).unwrap_or("") }
    let mut doc = byml::load(raw)?;
    let slots = doc.root.get_mut("ItemArray").and_then(|a| a.as_arr_mut()).ok_or_else(|| anyhow!("ItemArray"))?;
    let find = |slots: &[Node], name: &str| slots.iter().position(|x| x.get("BtnName").and_then(|v| v.as_str()) == Some(name)).ok_or_else(|| anyhow!("Missing item slot {name}"));
    let rows = |slots: &[Node], n: usize| -> Result<Vec<Node>> { Ok(slots[n].get("Actor").and_then(|a| a.as_arr()).ok_or_else(|| anyhow!("Actor"))?.to_vec()) };
    let (adult, child) = (find(slots, "Pa_ItemIcon_23")?, find(slots, "Pa_ItemIcon_24")?);
    let (moved, kept): (Vec<Node>, Vec<Node>) = rows(slots, adult)?.into_iter().partition(|r| CHILD.contains(&short(r)));
    let (own, tail): (Vec<Node>, Vec<Node>) = rows(slots, child)?.into_iter().partition(|r| CHILD.contains(&short(r)));
    if let Some(a) = ADULT.iter().find(|a| !kept.iter().any(|r| short(r) == **a)) { bail!("Missing adult trade entry: {a}"); }
    let mut front = vec![];
    for name in CHILD { front.push(moved.iter().chain(&own).find(|r| short(r) == name).cloned().ok_or_else(|| anyhow!("Missing child trade entry: {name}"))?); }
    front.extend(tail);
    slots[adult].set("Actor", Node::Arr(kept));
    slots[child].set("Actor", Node::Arr(front));
    Ok(byml::dump(&doc))
}
/// elemental_arrows.resource_fixes: (path, fix); `.zs` paths go to the extra files, others stay plain.
pub fn elemental_arrow_fixes() -> Vec<(&'static str, fn(&[u8]) -> Result<Vec<u8>>)> {
    vec![(BOW_PACK, bow_patch_pack), (POUCH_TABLE, bow_patch_table), (POUCH_UI, bow_patch_ui), (POUCH_UI, trade_slots)]
}

// ---------------------------------------------------------------- magic capacity
const MAGIC_REF: &str = "?GameParameter/ExpansionAbilityActor/Item_FairyBless_MP.game__actor__ExpansionAbilityActor.bgyml";
const MAGIC_ITEMS: [&str; 7] = ["Item_Arrow_Fire", "Item_Arrow_Ice", "Item_Arrow_Light", "Item_DinFire", "Item_FaroreWind", "Item_NayruLove", "Item_GlassTruth"];
fn magic_natives() -> Vec<String> {
    let mut v: Vec<String> = MAGIC_ITEMS.iter().map(|s| s.to_string()).collect();
    v.extend(["Armor_Adult_GlassTruth", "Armor_Child_GlassTruth", "Armor_GlassTruth", "Obj_Arrow_Fire", "Pouch_Arrow_Fire", "Pouch_Arrow_Ice",
        "Pouch_Arrow_Light", "Pouch_DinFire", "Pouch_FaroreWind", "Pouch_NayruLove", "Pouch_Range_BowAndArrow_Fire", "Pouch_Range_BowAndArrow_Ice",
        "Pouch_Range_BowAndArrow_Light", "Pouch_Range_BowAndArrow_Normal"].iter().map(|s| s.to_string()));
    v.into_iter().map(|a| format!("Pack/Actor/{a}.pack.zs")).collect()
}
fn magic_patch_pack(raw: &[u8]) -> Result<(Vec<u8>, Vec<String>)> {
    let mut files = sarc(raw)?;
    let mut changed = vec![];
    for item in MAGIC_ITEMS {
        let path = format!("GameParameter/GameParameterTable/{item}.engine__actor__GameParameterTable.bgyml");
        let Some(data) = get_file(&files, &path) else { continue };
        let mut doc = byml::load(data)?;
        let Some(components) = doc.root.get_mut("Components") else { continue };
        let r = components.get("ExpansionAbilityActor").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if r.is_empty() { continue; }
        if r != MAGIC_REF { bail!("Unexpected magic capacity parameter: {path}"); }
        components.remove("ExpansionAbilityActor");
        set_file(&mut files, &path, byml::dump(&doc));
        changed.push(path);
    }
    Ok((if changed.is_empty() { raw.to_vec() } else { build_sarc(&files, 8) }, changed))
}
fn magic_patch_table(raw: &[u8]) -> Result<Vec<u8>> {
    let mut doc = byml::load(raw)?;
    for row in doc.root.as_arr_mut().ok_or_else(|| anyhow!("rows"))? {
        let deal = row.get("PouchSpecialDeal").and_then(|v| v.as_str()).unwrap_or("");
        if row.get("ExpansionAvility").and_then(|v| v.as_str()) == Some("MPMaxUP") && deal != "FairyBlessMP" && deal != "FairyBlessMPDouble" {
            row.set("ExpansionAvility", Node::str("None"));
            row.remove("MPMax");
        }
    }
    Ok(byml::dump(&doc))
}
pub fn magic_capacity(existing: &mut Files, generated: &mut NewFiles, read: &dyn Fn(&str) -> Result<Vec<u8>>) -> Result<()> {
    apply_packs(existing, generated, read, &magic_natives(), &magic_patch_pack)?;
    let raw = match existing.get(POUCH_TABLE) { Some(b) => b.clone(), None => read(POUCH_TABLE)? };
    existing.insert(POUCH_TABLE.into(), magic_patch_table(&raw)?);
    Ok(())
}
