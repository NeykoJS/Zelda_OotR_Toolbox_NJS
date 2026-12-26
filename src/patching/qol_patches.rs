//! Quality-of-life patches validated in game, plus their generalisation (patching/qol_patches.py).
use super::flowedit::*;
use crate::evfl::{parse_flow, CValue, EventData};
use crate::formats::byml::{self, build_sarc, k, ix, sarc, slot, Byml, Change, Node, PathKey};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const INTRO: &str = "Event/EventSetting/EventSettingComponentList/Dm_Kokiri_0000.engine__event__EventSettingComponentList.bgyml";
pub const INTRO_PARENT: &str = "Event/EventSetting/EventSettingComponentList/RecordMovieTimelineEvent.engine__event__EventSettingComponentList.bgyml";
pub const INTRO_SOURCE_SHA256: &str = "258d6aae2c51c533978cf8f4e0805096e808eb5346ce8d109ab15c97a2ba8c39";
pub const STATIC: &str = "Banc/KokiriForest/KokiriForest_Child_Static.bcett.byml.zs";
pub const STATIC_SOURCE_SHA256: &str = "008869c0349bce0ac82378391e8bd79b5e9862c481bf4fe2816d9212ff9d291b";
pub const DYNAMIC_SOURCE_SHA256: &str = "d5e4c39658ae2a6fdc722ea0531d52e5022bf7505a22dfcef351293d8443662a";
const GUARD: u64 = 6882168009719929077;
const WALL: u64 = 3896376838177072891;
const REACTION: u64 = 13203537043835508815;
const AREAS: [u64; 2] = [16871625560285997972, 17791632522232516211];
const LOGIC_GROUP: u64 = 1787311525728660119;
const EXIT: u64 = 6926381327103603486;
pub const PHYSICS: &str = "Phive/StaticCompoundBody/KokiriForest/KokiriForest_Child_X1_Z1.Nin_Ounce_NVN2.bphsc.zs";
const PHYSICS_SOURCE_SHA: &str = "971718f09b592c6ce37809d94bdc3fba807f3d1c6b864687f62bcdd3cfb8ba41";
const INSTANCE_OFFSET: usize = 0x2e200;
const INSTANCE_SOURCE: &str = "00000000f55008be00000000b7b87d3f6ef3a3c24528e642d2f017c26e7301000000003f6666e63f3333b33f2d00ffffc0300200000000000000000000000000";
pub const EVENT_SETTINGS: &str = "RSDB/EventSetting.Product.111.rstbl.byml.zs";
const EVENT_SETTINGS_SOURCE_SHA: &str = "278a5a533991884058b102334f351184c92f523dbd4b8e5dcf29c2e008c16f73";

pub fn sha256(data: &[u8]) -> String { hex::encode(Sha256::digest(data)) }
fn u32le(d: &[u8], o: usize) -> u32 { u32::from_le_bytes(d[o..o + 4].try_into().unwrap()) }
fn u16le(d: &[u8], o: usize) -> u16 { u16::from_le_bytes([d[o], d[o + 1]]) }
fn i16le(d: &[u8], o: usize) -> i16 { i16::from_le_bytes([d[o], d[o + 1]]) }
fn put_u32(d: &mut [u8], o: usize, v: u32) { d[o..o + 4].copy_from_slice(&v.to_le_bytes()); }
fn put_i16(d: &mut [u8], o: usize, v: i16) { d[o..o + 2].copy_from_slice(&v.to_le_bytes()); }

pub fn patch_intro(raw: &[u8], _parent: &[u8]) -> Result<Vec<u8>> {
    if sha256(raw) != INTRO_SOURCE_SHA256 { bail!("Unexpected introduction settings resource"); }
    if raw.len() != 512 || raw[0x1ec..0x1f0] != [0xc1, 2, 0, 0] { bail!("Unexpected component dictionary"); }
    let mut result = raw.to_vec();
    result[0x1ed] = 1;
    Ok(result)
}

/// Compact a little-endian BYML array without growing or relocating it.
pub fn remove_array_elements(raw: &[u8], path: &[PathKey], indices: &BTreeSet<usize>) -> Result<Vec<u8>> {
    let b = Byml::new(raw)?;
    if b.big { bail!("Array patch supports little endian map resources only"); }
    let off = b.u32(slot(&b, path, 0xc0)?) as usize;
    let count = b.u24(off + 1) as usize;
    if indices.is_empty() || indices.iter().any(|i| *i >= count) { bail!("Invalid array removal indices"); }
    let values = (off + 4 + count + 3) & !3;
    let keep: Vec<usize> = (0..count).filter(|i| !indices.contains(i)).collect();
    let mut node = vec![0xc0];
    node.extend_from_slice(&(keep.len() as u32).to_le_bytes()[..3]);
    for i in &keep { node.push(b.data[off + 4 + i]); }
    while node.len() % 4 != 0 { node.push(0); }
    for i in &keep { node.extend_from_slice(&raw[values + i * 4..values + i * 4 + 4]); }
    if node.len() > values + count * 4 - off { bail!("Array patch would grow resource"); }
    let mut result = raw.to_vec();
    result[off..off + node.len()].copy_from_slice(&node);
    Ok(result)
}

fn hash_of(n: &Node) -> Option<u64> { n.get("Hash").and_then(|h| h.as_u64()) }
fn arr<'a>(n: &'a Node, key: &str) -> &'a [Node] { n.get(key).and_then(|a| a.as_arr()).map(|v| v.as_slice()).unwrap_or(&[]) }

pub fn patch_forest(static_raw: &[u8], dynamic_raw: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let st = byml::root_of(static_raw)?;
    let dy = byml::root_of(dynamic_raw)?;
    let targets: HashSet<u64> = [GUARD, REACTION, AREAS[0], AREAS[1]].into_iter().collect();
    let related: BTreeSet<u64> = [REACTION, AREAS[0], AREAS[1]].into_iter().collect();
    let walls: Vec<&Node> = arr(&dy, "Actors").iter().filter(|a| hash_of(a) == Some(WALL)).collect();
    if walls.len() != 1 { bail!("Unexpected exit wall"); }
    let mut static_raw = remove_array_elements(static_raw, &[k("Actors")],
        &arr(&st, "Actors").iter().enumerate().filter(|(_, a)| hash_of(a).map(|h| targets.contains(&h)).unwrap_or(false)).map(|(i, _)| i).collect())?;
    static_raw = remove_array_elements(&static_raw, &[k("AiGroups")],
        &arr(&st, "AiGroups").iter().enumerate().filter(|(_, a)| hash_of(a) == Some(LOGIC_GROUP)).map(|(i, _)| i).collect())?;
    let group_set = |g: &Node| -> BTreeSet<u64> { g.as_arr().map(|a| a.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_default() };
    for group in ["FarDeleteGroups", "SimultaneousGroups"] {
        let expected: Vec<Node> = arr(&st, group).iter().filter(|g| group_set(g) != related).cloned().collect();
        let current = byml::root_of(&static_raw)?;
        if arr(&current, group) == expected.as_slice() { continue; }
        let remove: BTreeSet<usize> = arr(&current, group).iter().enumerate().filter(|(_, g)| group_set(g) == related).map(|(i, _)| i).collect();
        if remove.len() != 1 { bail!("Unexpected {group} dependencies"); }
        static_raw = remove_array_elements(&static_raw, &[k(group)], &remove)?;
    }
    let dynamic_raw = remove_array_elements(dynamic_raw, &[k("Actors")],
        &arr(&dy, "Actors").iter().enumerate().filter(|(_, a)| hash_of(a) == Some(WALL)).map(|(i, _)| i).collect())?;
    let actual = byml::root_of(&static_raw)?;
    let entrance = arr(&actual, "Actors").iter().find(|a| hash_of(a) == Some(EXIT)).ok_or_else(|| anyhow!("Exit missing"))?;
    if entrance.get("Dynamic").and_then(|d| d.get("NextBancParamNameChild")).and_then(|v| v.as_str()) != Some("HyruleField_Child") {
        bail!("Exit destination changed");
    }
    Ok((static_raw, dynamic_raw))
}

pub fn patch_baked_wall(raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    if sha256(raw) != PHYSICS_SOURCE_SHA || &raw[..8] != b"Phive\0\x02\x02" { bail!("Unsupported static compound resource"); }
    let links = u32le(raw, 0x10) as usize;
    let hashes = u32le(raw, 0x14) as usize;
    let fixed = u32le(raw, 0x1c) as usize;
    let linked: Vec<usize> = (links..hashes).step_by(32).filter(|o| u64::from_le_bytes(raw[o + 8..o + 16].try_into().unwrap()) == WALL).collect();
    if linked.len() != 1 { bail!("Missing or ambiguous baked wall identity"); }
    let base = u32le(raw, linked[0]) as usize;
    let instance_index = u16le(raw, fixed + base * 20 + 10);
    if instance_index != 31 || hex::encode(&raw[INSTANCE_OFFSET..INSTANCE_OFFSET + 64]) != INSTANCE_SOURCE { bail!("Unexpected baked wall transform"); }
    let mut patched = raw.to_vec();
    for b in &mut patched[INSTANCE_OFFSET + 16..INSTANCE_OFFSET + 28] { *b = 0; }
    patched[INSTANCE_OFFSET + 28] = 8;
    for b in &mut patched[INSTANCE_OFFSET + 32..INSTANCE_OFFSET + 44] { *b = 0; }
    let changed: Vec<String> = (0..raw.len()).filter(|i| raw[*i] != patched[*i]).map(|i| format!("{i:#x}")).collect();
    let report = json!({"operation": "Neutralize only the baked wall instance: zero scale/translation and HAS_SCALE flag",
        "actor_hash": WALL.to_string(), "srt_hash": "2766964426", "actor_link_offset": format!("{:#x}", linked[0]),
        "fixed_index": base, "instance_index": instance_index, "instance_offset": format!("{INSTANCE_OFFSET:#x}"),
        "changed_byte_offsets": changed, "source_sha256": sha256(raw), "decompressed_size_changed": false});
    Ok((patched, report))
}

// ---------------------------------------------------------------- skips
pub const LISTS: &str = "Event/EventSetting/EventSettingComponentList/";
pub const SUFFIX: &str = ".engine__event__EventSettingComponentList";
pub const DISABLE_SKIP: &str = "?Event/EventSetting/EventSettingComponent/SkipSetting/DisableSkip.engine__event__SkipSetting.bgyml";
pub const LOCKED_CUTSCENES: &[&str] = &["Dm_StaffCredit_0005", "Dm_Title_0005"];
pub fn list_path(name: &str) -> String { format!("{LISTS}{name}{SUFFIX}.bgyml") }
fn work(name: &str) -> String { format!("Work/{LISTS}{name}{SUFFIX}.gyml") }
const NPC_STEP_START: &[(&str, &str)] = &[("NPCStepStart", "FlowchartEvent"), ("NPCStepStartNoPause", "FlowchartEvent")];
pub const AREA_PRESENTATIONS: &[&str] = &[
    "Dm_DeathMtCrater_0000", "Dm_DeathMtTrail_0000", "Dm_Deku_0000", "Dm_DesertColossus_0000",
    "Dm_DodongoCave_0000", "Dm_ForestTemple_0000", "Dm_GanonCastle_0000", "Dm_GerudoValley_0000",
    "Dm_Gerudo_0000", "Dm_Goron_0000", "Dm_Graveyard_0000", "Dm_HrlCastle_0005",
    "Dm_HrlField_0000", "Dm_InsideGanonCastle_0003", "Dm_InsideJabu_Jabu_0000", "Dm_Kakariko_0000",
    "Dm_LakeHrl_0000", "Dm_TimeTemple_0000", "Dm_TimeTemple_0065", "Dm_ZoraFountain_0000", "Dm_Zora_0000",
    "Goto_FireTemple", "Goto_GerudoTrainingGround", "Goto_IceCave", "Goto_KakarikoWells",
    "Goto_SacredForest", "Goto_ShadowTemple", "Goto_SpiritTemple", "Goto_WaterTemple", "Goto_ZoraRiver"];
const AREA_PRESENTATION_LISTS: &[(&str, &str)] = &[("NoPauseEvent", "FlowchartEvent")];
pub const FLOWS: &str = "Event/EventFlow/";
const SKIP_UNSAFE_ACTIONS: &[&str] = &["EventTriggerSetGameData", "EventTransition", "AddOrRemovePouchContent", "EventTriggerSkip", "EventRequestQuit"];
pub const DIALOGUE_ACTIONS: &[&str] = &["EventTalk", "EventTalkWithInstanceNameLabel", "EventPoeSpiritTalk", "EventPlayerTalk",
    "EventPlayerConversate", "EventCloseMessageDialog", "EventTriggerBecomeSpeaker"];
const LOCATION_UI_ACTION: &str = "EventTriggerOpenLocationUI";
const LOCATION_PREFIX: &str = "Work/Location/";
const LOCATION_SUFFIX: &str = ".game__location__Location.gyml";

pub fn location_visit_flag(name: &str) -> Result<String> {
    if !(name.starts_with(LOCATION_PREFIX) && name.ends_with(LOCATION_SUFFIX)) { bail!("Unexpected area name: {name:?}"); }
    Ok(format!("IsVisitLocation.{}", &name[LOCATION_PREFIX.len()..name.len() - LOCATION_SUFFIX.len()]))
}

pub fn flow_path(name: &str) -> String { format!("{FLOWS}{name}.bfevfl.zs") }

pub fn unlock_cutscene(raw: &[u8]) -> Result<Vec<u8>> {
    let b = Byml::new(raw)?;
    let root = b.root()?;
    if b.big || root.get("Components").and_then(|c| c.get("SkipSetting")).and_then(|v| v.as_str()) != Some(DISABLE_SKIP) {
        bail!("Cutscene without a recognised skip ban.");
    }
    let off = b.u32(slot(&b, &[k("Components")], 0xc1)?) as usize;
    let count = b.u24(off + 1) as usize;
    if b.keys[b.u24(off + 4 + (count - 1) * 8) as usize] != "SkipSetting" { bail!("SkipSetting is not the last dictionary entry."); }
    let mut patched = raw.to_vec();
    patched[off + 1..off + 4].copy_from_slice(&((count - 1) as u32).to_le_bytes()[..3]);
    Ok(patched)
}

/// ({path: bytes}, report): intro pilot and the other locked cutscenes (raw loose files).
pub fn cutscene_files(read: &dyn Fn(&str) -> Result<Vec<u8>>) -> Result<(Vec<(String, Vec<u8>)>, Value)> {
    let mut files = vec![(INTRO.to_string(), patch_intro(&read(INTRO)?, &read(INTRO_PARENT)?)?)];
    let mut report = vec!["Dm_Kokiri_0000".to_string()];
    let mut names: Vec<&str> = LOCKED_CUTSCENES.to_vec();
    names.sort();
    for name in names {
        files.push((list_path(name), unlock_cutscene(&read(&list_path(name))?)?));
        report.push(name.to_string());
    }
    Ok((files, json!(report)))
}

/// (patched RSDB EventSetting table, summary).
pub fn patch_dialogues(raw: &[u8], step_start: bool, areas: bool) -> Result<(Vec<u8>, Value)> {
    if sha256(raw) != EVENT_SETTINGS_SOURCE_SHA { bail!("Unsupported EventSetting table."); }
    let b = Byml::new(raw)?;
    let index: HashMap<&str, usize> = b.strings.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
    let mut targets: HashMap<String, (&str, usize)> = HashMap::new();
    if step_start {
        for (source, target) in NPC_STEP_START {
            let t = *index.get(work(target).as_str()).ok_or_else(|| anyhow!("Target component list missing: {target}"))?;
            targets.insert(work(source), (source, t));
        }
    }
    let presentations: HashSet<String> = AREA_PRESENTATIONS.iter().map(|n| format!("Work/{FLOWS}{n}.evfc")).collect();
    let mut areas_to: HashMap<String, (&str, usize)> = HashMap::new();
    if areas {
        for (source, target) in AREA_PRESENTATION_LISTS {
            let t = *index.get(work(target).as_str()).ok_or_else(|| anyhow!("Target component list missing: {target}"))?;
            areas_to.insert(work(source), (source, t));
        }
    }
    let root = b.root()?;
    let mut patched = raw.to_vec();
    let (mut rows, mut area_rows) = (0, 0);
    let mut by_list: Map<String, Value> = Map::new();
    for (i, row) in root.as_arr().unwrap().iter().enumerate() {
        let current = row.get("EventSettingComponentList").and_then(|v| v.as_str()).unwrap_or("");
        let flow = row.get("FlowchartFileName").and_then(|v| v.as_str()).unwrap_or("");
        if let Some((_, string)) = areas_to.get(current) {
            if presentations.contains(flow) {
                let at = slot(&b, &[ix(i), k("EventSettingComponentList")], 0xa0)?;
                put_u32(&mut patched, at, *string as u32);
                area_rows += 1;
                continue;
            }
        }
        let Some((source, string)) = targets.get(current) else { continue };
        let at = slot(&b, &[ix(i), k("EventSettingComponentList")], 0xa0)?;
        put_u32(&mut patched, at, *string as u32);
        rows += 1;
        let n = by_list.get(*source).and_then(|v| v.as_i64()).unwrap_or(0);
        by_list.insert(source.to_string(), json!(n + 1));
    }
    Ok((patched, json!({"rows": rows, "by_list": by_list, "area_rows": area_rows})))
}

// ---------------------------------------------------------------- Kokiri shop, Mido, bombs
pub const KOKIRI_SHOP_MAPS: &[&str] = &["Banc/KokiriForest/KokiriForest_Child_Static.bcett.byml.zs",
    "Banc/KokiriForest/KokiriForest_Child_Dynamic.bcett.byml.zs", "Banc/KokiriForest/KokiriForest_Adult_Dynamic.bcett.byml.zs"];
const KOKIRI_SHOP_FLAG: &str = "Meet_DekuTree_IsAfter_Step02_Exp";
fn shop_actor(name: &str) -> bool { name.starts_with("Shop_") || name.starts_with("Npc_Kokiri_001_Shop") }

pub fn open_kokiri_shop(raw: &[u8], hidden_flag: &str) -> Result<(Vec<u8>, usize)> {
    let mut doc = byml::load(raw)?;
    let mut changed = 0;
    if let Some(actors) = doc.root.get_mut("Actors").and_then(|a| a.as_arr_mut()) {
        for actor in actors.iter_mut() {
            let Some(presence) = actor.get("Presence").filter(|p| p.is_map()) else { continue };
            if presence.get("FlagName").and_then(|v| v.as_str()) != Some(KOKIRI_SHOP_FLAG) { continue; }
            if !shop_actor(actor.get("Gyaml").and_then(|v| v.as_str()).unwrap_or("")) { continue; }
            let negation = presence.get("IsNegation").map(py_truthy).unwrap_or(false);
            if negation { actor.get_mut("Presence").unwrap().set("FlagName", Node::str(hidden_flag)); } else { actor.remove("Presence"); }
            changed += 1;
        }
    }
    if changed == 0 { return Ok((raw.to_vec(), 0)); }
    Ok((byml::dump(&doc), changed))
}

pub fn py_truthy(n: &Node) -> bool {
    match n {
        Node::Null => false, Node::Bool(b) => *b, Node::Str(s) => !s.is_empty(), Node::Arr(a) => !a.is_empty(), Node::Map(m) => !m.is_empty(),
        other => other.as_f64().map(|v| v != 0.0).unwrap_or(true),
    }
}

pub const KOKIRI_SHOP_PACKS: &[&str] = &["Pack/Actor/Npc_Kokiri_001_Shop_Child.pack.zs", "Pack/Actor/Npc_Kokiri_001_Shop_Adult.pack.zs",
    "Pack/Actor/Npc_Kokiri_001_Shop_Child_ShortStock.pack.zs"];
pub const MIDO_SCHEDULE: &str = "Component/AIScheduleParam/Npc_Kokiri_Mido_Child.game__component__AIScheduleParam.bgyml";
const MIDO_WALL_FLAG: &str = "KokiriForest_Npc_Kokiri_Mido_Child_Blocker";
const MIDO_GUARD_FLAG: &str = "KokiriForest_Npc_Kokiri_Blocker";
const MIDO_PASS_TALK: &str = "Work/Event/EventSetting/Npc_Kokiri_Mido_Child_DC0_TT.engine__event__EventSettingParam.gyml";

pub fn keep_mido_at_post(raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    let mut doc = byml::load(raw)?;
    let root = &mut doc.root;
    let states = root.get("ConditionalSchedule").and_then(|v| v.as_arr()).cloned().unwrap_or_default();
    let flags: Vec<String> = states.iter().map(|s| s.get("ConditionFlag").and_then(|v| v.as_str()).unwrap_or("").to_string()).collect();
    if flags.iter().any(|f| f == MIDO_WALL_FLAG) { bail!("Mido's schedule is already patched."); }
    if flags.iter().filter(|f| *f == MIDO_GUARD_FLAG).count() != 1 || flags[0] != MIDO_GUARD_FLAG { bail!("Unexpected Mido schedule: guard state not first."); }
    let default = root.get("DefaultSchedule").cloned().ok_or_else(|| anyhow!("Mido default schedule missing"))?;
    let talks: Vec<&str> = default.get("EventEntry").and_then(|v| v.as_arr()).map(|a| a.iter().map(|e| e.get("EventName").and_then(|v| v.as_str()).unwrap_or("")).collect()).unwrap_or_default();
    if talks != [MIDO_PASS_TALK] { bail!("Unexpected Mido default schedule: pass talk missing."); }
    let mut post = default.clone();
    post.set("ConditionFlag", Node::str(MIDO_WALL_FLAG));
    let mut new_states: Vec<Node> = states[1..].to_vec();
    new_states.push(post);
    new_states.push(states[0].clone());
    root.set("ConditionalSchedule", Node::Arr(new_states));
    let result = byml::dump(&doc);
    let mut order: Vec<String> = flags[1..].to_vec();
    order.push(MIDO_WALL_FLAG.into());
    order.push(MIDO_GUARD_FLAG.into());
    Ok((result, json!({"file": MIDO_SCHEDULE, "order": order})))
}

pub fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool { hay.windows(needle.len()).any(|w| w == needle) }

pub fn release_kokiri_shop_goods(pack_raw: &[u8]) -> Result<(Vec<u8>, usize)> {
    let mut files = sarc(pack_raw)?;
    let mut changed = 0;
    let mut names: Vec<String> = files.iter().map(|(n, _)| n.clone()).collect();
    names.sort();
    for name in names {
        if !(name.starts_with("Component/ShopParam/") && name.ends_with(".bgyml")) { continue; }
        let pos = files.iter().position(|(n, _)| *n == name).unwrap();
        if !contains_bytes(&files[pos].1, KOKIRI_SHOP_FLAG.as_bytes()) { continue; }
        let mut doc = byml::load(&files[pos].1)?;
        let mut count = 0;
        if let Some(goods) = doc.root.get_mut("GoodsList").and_then(|g| g.as_arr_mut()) {
            for good in goods.iter_mut() {
                if let Some(release) = good.get_mut("Release").filter(|r| r.is_map()) {
                    if release.get("ReleaseGameData").and_then(|v| v.as_str()) == Some(KOKIRI_SHOP_FLAG) {
                        release.set("IsCheckReleaseGameData", Node::Bool(false));
                        release.set("ReleaseGameData", Node::str(""));
                        count += 1;
                    }
                }
            }
        }
        if count > 0 { files[pos].1 = byml::dump(&doc); changed += count; }
    }
    if changed == 0 { return Ok((pack_raw.to_vec(), 0)); }
    Ok((build_sarc(&files, 8), changed))
}

const BOMB_LIFTABLE: &str = "Component/LiftableParam/Item_Bomb.game__component__LiftableParam.bgyml";
const BRACELET_LIFT_GRADE: u32 = 3655598229;
const FREE_LIFT_GRADE: u32 = 3069107721;
pub const BOMB_LIFT_PACKS: &[&str] = &["Pack/Actor/Item_Bomb.pack.zs", "Pack/Actor/Npc_Hylia_ImperialSoldier_Bomb.pack.zs",
    "Pack/Actor/Obj_BombFlower_A_01.pack.zs", "Pack/Actor/Obj_BombFlower_A_04.pack.zs",
    "Pack/Actor/Obj_BombFlower_Fruit_For_Break_Obj_DeathMtTrail_BrokenRock_A_01.pack.zs"];

pub fn free_bomb_lift(pack_raw: &[u8]) -> Result<(Vec<u8>, usize)> {
    let mut files = sarc(pack_raw)?;
    let Some(pos) = files.iter().position(|(n, _)| n == BOMB_LIFTABLE) else { return Ok((pack_raw.to_vec(), 0)) };
    let mut doc = byml::load(&files[pos].1)?;
    if doc.root.get("LiftGrade").and_then(|v| v.as_u64()) != Some(BRACELET_LIFT_GRADE as u64) { return Ok((pack_raw.to_vec(), 0)); }
    doc.root.set("LiftGrade", Node::U32(FREE_LIFT_GRADE));
    files[pos].1 = byml::dump(&doc);
    Ok((build_sarc(&files, 8), 1))
}

// ---------------------------------------------------------------- AINB in place
pub const DC_BOULDER_MODULE: &str = "Logic/DeathMountainTrail_Child_Prefab_ffa7.logic.module.ainb";
const AINB_NODE_TABLE: usize = 0x74;
const AINB_NODE_SIZE: usize = 0x3c;

pub fn let_bombs_break_dc_boulder(raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    let h = |i: usize| u32le(raw, i * 4) as usize;
    let (io_offset, multi_offset, query_offset) = (h(13), h(14), h(19));
    let node_at = |index: usize, offset: usize| AINB_NODE_TABLE + index * AINB_NODE_SIZE + offset;
    let bool_io = |index: usize| -> (usize, usize) {
        let block = u32le(raw, node_at(index, 0x14)) as usize + 0x30 + 16;
        (u32le(raw, block) as usize, u32le(raw, block + 8) as usize)
    };
    let query_slot = |index: usize, position: usize| query_offset + (u16le(raw, node_at(index, 0x24)) as usize + position) * 4;
    let bool_inputs = u32le(raw, io_offset + 8) as usize;
    let bool_outputs = u32le(raw, io_offset + 12) as usize;
    for index in [2usize, 5, 20] {
        if i16le(raw, node_at(index, 2)) != index as i16 { bail!("Dodongo boulder node table misread."); }
    }
    let mut result = raw.to_vec();
    let trigger_at = bool_inputs + bool_io(2).0 * 0x10;
    if (i16le(raw, trigger_at + 4), i16le(raw, trigger_at + 6)) != (14, 1) { bail!("Dodongo boulder trigger misread."); }
    put_i16(&mut result, trigger_at + 4, 5);
    put_i16(&mut result, trigger_at + 6, 1);
    let s = query_slot(2, 0);
    if u16le(raw, s) != 14 { bail!("Dodongo boulder query misread."); }
    result[s..s + 2].copy_from_slice(&5u16.to_le_bytes());
    let params = u32le(raw, node_at(2, 0x14)) as usize;
    let (generic_count, generic_base) = (raw[params + 0x90], raw[params + 0x91] as usize);
    let plug_at = u32le(raw, params + 0xa4 + generic_base * 4) as usize;
    if generic_count != 1 || u32le(raw, plug_at) as i32 != 14 { bail!("Dodongo boulder plug misread."); }
    put_u32(&mut result, plug_at, 5);
    let window = -100 - i16le(raw, bool_inputs + bool_io(5).0 * 0x10 + 4) as i64;
    let entry = multi_offset + ((window + 2) * 8) as usize;
    if (i16le(raw, entry), i16le(raw, entry + 2)) != (18, 0) { bail!("Dodongo boulder observer misread."); }
    put_i16(&mut result, entry, 20);
    put_i16(&mut result, entry + 2, 0);
    let s = query_slot(5, 2);
    if u16le(raw, s) != 18 { bail!("Dodongo boulder observer query misread."); }
    result[s..s + 2].copy_from_slice(&20u16.to_le_bytes());
    for (index, used) in [(20usize, true), (18, false)] {
        let at = bool_outputs + bool_io(index).1 * 4;
        let flags = u32le(raw, at);
        put_u32(&mut result, at, if used { flags | 1 << 31 } else { flags & !(1 << 31) });
    }
    Ok((result, json!({"module": DC_BOULDER_MODULE, "cutscene_trigger": "OR of observers (node 5)",
        "bomb_observer": 20, "replaced_fruit_observer": 18})))
}

pub const NOCTURNAL_FIELD: &str = "Enemy_Skulltula_Gold_Nocturnal";
pub fn nocturnal_skulltula_maps() -> Vec<String> {
    [("DesertColossus", "Adult"), ("DesertColossus", "Child"), ("GerudoFortress", "Adult"),
     ("GerudoValley", "Adult"), ("GerudoValley", "Child"), ("Graveyard", "Adult"), ("Graveyard", "Child"),
     ("HyruleField", "Adult"), ("HyruleField", "Child"), ("KakarikoVillage", "Adult_Alternative"),
     ("KakarikoVillage", "Adult"), ("KakarikoVillage", "Child"), ("KokiriForest", "Adult"),
     ("KokiriForest", "Child"), ("ZoraFountain", "Adult"), ("ZoraFountain", "Child"),
     ("ZoraRiver", "Adult"), ("ZoraRiver", "Child")].iter().map(|(f, v)| format!("Banc/{f}/{f}_{v}_Static.bcett.byml.zs")).collect()
}
pub const NIGHT_SKULLTULA_MODULE: &str = "Logic/Gimmick_Nighttime_Skulltula_Gold_Appear_05a9.logic.module.ainb";
const USES_DEFAULT: u32 = 1 << 23;

pub fn keep_night_skulltulas_by_day(raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    let io_offset = u32le(raw, 13 * 4) as usize;
    let bool_inputs = u32le(raw, io_offset + 8) as usize;
    if i16le(raw, AINB_NODE_TABLE + 2) != 0 { bail!("Night skulltula node table misread."); }
    let params = u32le(raw, AINB_NODE_TABLE + 0x14) as usize;
    let first = u32le(raw, params + 0x30 + 16) as usize;
    let entry = bool_inputs + (first + 2) * 0x10;
    if (i16le(raw, entry + 4), i16le(raw, entry + 6), u32le(raw, entry + 8), u32le(raw, entry + 12)) != (2, 1, 0, 0) {
        bail!("Night skulltula delete input misread.");
    }
    let mut result = raw.to_vec();
    put_i16(&mut result, entry + 4, -1);
    put_i16(&mut result, entry + 6, 0);
    put_u32(&mut result, entry + 8, USES_DEFAULT);
    put_u32(&mut result, entry + 12, 0);
    Ok((result, json!({"module": NIGHT_SKULLTULA_MODULE, "node": 0, "input": "Logic_Delete"})))
}

pub fn nocturnal_skulltula_edits(root: &Node) -> Vec<Change> {
    arr(root, "Actors").iter().enumerate().filter(|(_, a)| {
        a.get("Gyaml").and_then(|v| v.as_str()) == Some("Enemy_Skulltula_Gold")
            && a.get("Dynamic").and_then(|d| d.get(NOCTURNAL_FIELD)).and_then(|v| v.as_bool()) == Some(true)
    }).map(|(i, _)| Change { path: vec![k("Actors"), ix(i), k("Dynamic"), k(NOCTURNAL_FIELD)],
        before: byml::Before::Bool(true), after: byml::After::Bool(false) }).collect()
}

/// What a module's input follows instead of a flag.
#[derive(Clone, Copy)]
pub enum Follows { Node(i16), Never, Always }

/// The game's modules that make a check vanish for good once a flag is set: adult Link's four rocks
/// of Mido's circle when the Forest Temple is done (eight others take their place), the tree by the
/// ruins near the market when it was shaken once, its item taken or not, and two rocks on child
/// Link's path to the crater once Goron's Ruby is won (two others take their place). They keep what
/// the game does before the flag. (module, node, its Bool input, the flag's node, instead.)
pub const FLAG_MODULES: [(&str, &[(usize, usize, i16, Follows)]); 3] = [
    ("Logic/KokiriForest_Common_Level_All_01_6aaf.logic.module.ainb", &[(32, 0, 33, Follows::Node(31))]),
    ("Logic/HyruleField_Child_Prefab_f06d.logic.module.ainb", &[(4, 0, 3, Follows::Never)]),
    // 0 = Logic_Create of the rocks that come after, 1 = Logic_Delete of the checks.
    ("Logic/DeathMountainTrail_Child_Prefab_0821.logic.module.ainb",
        &[(0, 0, 4, Follows::Never), (1, 1, 4, Follows::Never), (2, 0, 4, Follows::Never), (3, 1, 4, Follows::Never)]),
];

/// Fire Arrows received anywhere end the side quest of the sun in Lake Hylia, and the game then
/// refuses the shot and removes the item it gives. Shuffled, that item keeps its own saved check:
/// receiving Fire Arrows no longer touches the quest, only the shot moves it.
pub const SUN_CHECK: &str = "HyruleField#firearrow#4598657944866228526";
pub const GET_FLOWS: [&str; 2] = ["Event/EventFlow/Dm_SY_Get.bfevfl.zs", "Event/EventFlow/Dm_SY_Get_WithoutPlayer.bfevfl.zs"];

pub fn keep_sun_quest(raw: &[u8]) -> Result<Vec<u8>> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let quests: Vec<usize> = (0..fc.events.len()).filter(|&e| subflow_of(fc, e).is_some_and(|(f, p)| (f, p) == ("SubEvent_GetFireArrow", "GetFireArrow"))).collect();
    let [quest] = quests[..] else { bail!("Unexpected item flow: Fire Arrow quest not found.") };
    let after = fc.events[quest].nxt().ok_or_else(|| anyhow!("Unexpected item flow: nothing after the Fire Arrow quest."))?;
    let mut moved = 0;
    for event in fc.events.iter_mut() {
        if event.nxt() == Some(quest) { bail!("Unexpected link to the Fire Arrow quest."); }
        if let EventData::Switch { cases, .. } = &mut event.data {
            for case in cases.iter_mut().filter(|c| c.1 == quest) { case.1 = after; moved += 1; }
        }
    }
    if moved != 1 { bail!("Unexpected links to the Fire Arrow quest."); }
    write(&flow)
}

/// Ruto's bottle in Lake Hylia leaves for good once its quest flag is set, which any
/// Ruto's Letter received does. Shuffled, the bottle has
/// its own saved check and takes itself away: it no longer looks at the quest.
pub const LETTER_CHECK: &str = "HyruleField#letter#474136620438465634";
pub const LETTER_MODULE: (&str, &[(usize, usize, i16, Follows)]) =
    ("Logic/HyruleField_LakeHylia_Child_Prefab_9e98.logic.module.ainb", &[(9, 1, 8, Follows::Never)]);

/// Southeast pond grotto, adult: once child Link has killed the skulltula on the wall, the game takes
/// the golden crate away for good and puts an ordinary one there, the gold skulltula inside. Both checks
/// must stay open to all: the golden crate stays, the other never comes, the gold skulltula is always there.
/// (0 = the skulltula, Logic_Create; 1 = the ordinary crate, Logic_Create; 7 = the golden crate, Logic_Delete.)
pub const POND_MODULE: (&str, &[(usize, usize, i16, Follows)]) =
    ("Logic/HyruleField_Adult_Level_Prefab_c022.logic.module.ainb", &[(0, 1, 1, Follows::Always), (1, 0, 6, Follows::Never), (7, 1, 6, Follows::Never)]);

pub fn keep_flagged_checks(raw: &[u8], edits: &[(usize, usize, i16, Follows)]) -> Result<Vec<u8>> {
    let h = |i: usize| u32le(raw, i * 4) as usize;
    let (io_offset, multi_offset) = (h(13), h(14));
    let mut result = raw.to_vec();
    for &(index, input, flag, follows) in edits {
        let node = AINB_NODE_TABLE + index * AINB_NODE_SIZE;
        if i16le(raw, node + 2) as usize != index { bail!("Flag module: node table misread."); }
        let params = u32le(raw, node + 0x14) as usize;
        let (first, count) = (u32le(raw, params + 0x30 + 16) as usize, u32le(raw, params + 0x30 + 20) as usize);
        if input >= count { bail!("Flag module: unexpected node."); }
        let entry = u32le(raw, io_offset + 8) as usize + (first + input) * 0x10;
        let (source, output) = (i16le(raw, entry + 4), i16le(raw, entry + 6));
        match follows {
            // Two sources: the flag's is replaced by the node the other one already reads.
            Follows::Node(other) => {
                if source > -100 || output != 2 { bail!("Flag module: sources misread."); }
                let at = |i: usize| multi_offset + ((-100 - source) as usize + i) * 8;
                if (i16le(raw, at(0)), i16le(raw, at(1))) != (other, flag) { bail!("Flag module: sources misread."); }
                let copy = raw[at(0)..at(0) + 8].to_vec();
                result[at(1)..at(1) + 8].copy_from_slice(&copy);
            }
            Follows::Never | Follows::Always => {
                if (source, output, u32le(raw, entry + 8)) != (flag, 0, 0) { bail!("Flag module: source misread."); }
                put_i16(&mut result, entry + 4, -1);
                put_u32(&mut result, entry + 8, USES_DEFAULT);
                put_u32(&mut result, entry + 12, matches!(follows, Follows::Always) as u32);
            }
        }
    }
    Ok(result)
}

// ---------------------------------------------------------------- flow helpers
pub fn dialogue_actions(fc: &crate::evfl::Flowchart) -> Vec<String> {
    let mut found = BTreeSet::new();
    for e in 0..fc.events.len() {
        if let Some(a) = action_of(fc, e) { if DIALOGUE_ACTIONS.contains(&a) { found.insert(a.to_string()); } }
    }
    found.into_iter().collect()
}

fn system_actor(fc: &mut crate::evfl::Flowchart) -> usize { ensure_actor(fc, "EventSystemActor", gamedata_actor_params()) }
fn local_called(fc: &crate::evfl::Flowchart) -> HashSet<String> {
    fc.events.iter().filter_map(|e| match &e.data { EventData::SubFlow { res_flowchart_name, entry_point_name, .. } if res_flowchart_name.is_empty() => Some(entry_point_name.clone()), _ => None }).collect()
}
fn entries_by_name(fc: &crate::evfl::Flowchart) -> HashMap<String, usize> {
    fc.entry_points.iter().enumerate().map(|(i, e)| (e.name.clone(), i)).collect()
}
fn has_nxt(fc: &crate::evfl::Flowchart, e: usize) -> bool { matches!(fc.events[e].data, EventData::Action { .. } | EventData::Join { .. } | EventData::SubFlow { .. }) }

const SKIP_END_FADE_IN_TYPE: i32 = 2;

/// Wrap every root entry of a cutscene flow in a native skip window. Returns (bytes, report).
pub fn add_skip_window(raw: &[u8], fade_in: bool) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    for e in 0..fc.events.len() {
        let action = action_of(fc, e).unwrap_or("");
        if SKIP_UNSAFE_ACTIONS.iter().any(|w| action.contains(w)) { bail!("Cutscene with an unskippable action: {action}"); }
    }
    if !dialogue_actions(fc).is_empty() { bail!("Cutscene with dialogue: not skippable."); }
    let actor = system_actor(fc);
    for a in ["EventTriggerSkipAcceptStart", "EventTriggerSkipEnd", "EventWait"] { fc.ensure_action(actor, a); }
    let location_uis: Vec<usize> = (0..fc.events.len()).filter(|e| action_of(fc, *e) == Some(LOCATION_UI_ACTION)).collect();
    let skipped_query = if !location_uis.is_empty() || fade_in { Some(fc.ensure_query(actor, "EventQueryIsEventSkipedMostRecent")) } else { None };
    let ui_owner = if fade_in {
        let ui = ensure_actor(fc, "UISystemActor", gamedata_actor_params());
        let a = fc.ensure_action(ui, "EventEventFadeIn");
        Some((ui, a))
    } else { None };
    let called = local_called(fc);
    let entries = entries_by_name(fc);
    let mut location_names: HashMap<usize, (String, (usize, usize))> = HashMap::new();
    let mut report: Vec<Value> = vec![];
    let entry_count = fc.entry_points.len();
    for ei in 0..entry_count {
        let entry_name = fc.entry_points[ei].name.clone();
        let Some(first) = fc.entry_points[ei].main_event else { continue };
        if called.contains(&entry_name) { continue; }
        let mut seen = HashSet::new();
        let ends = anchors(fc, first, &mut seen);
        if ends.is_empty() || ends.iter().any(|a| !has_nxt(fc, *a)) { bail!("Ambiguous cutscene end: {entry_name}"); }
        let start = push_action(fc, &format!("RandoSkipStart_{entry_name}"), actor, "EventTriggerSkipAcceptStart",
            Some(container(&[("SpecialEventActionType", i(3))])), Some(first));
        fc.entry_points[ei].main_event = Some(start);
        let mut entry_ends = vec![];
        let mut records = vec![];
        for (index, anchor) in ends.iter().enumerate() {
            let nxt = fc.events[*anchor].nxt();
            let end = push_action(fc, &format!("RandoSkipEnd_{entry_name}_{index}"), actor, "EventTriggerSkipEnd",
                Some(container(&[("SpecialEventActionType", i(4)), ("FadeInType", i(if fade_in { SKIP_END_FADE_IN_TYPE } else { 0 }))])), nxt);
            fc.events[*anchor].set_nxt(Some(end));
            entry_ends.push(end);
            let mut r = Map::new();
            r.insert("entry".into(), json!(entry_name));
            r.insert("after".into(), json!(fc.events[*anchor].name));
            r.insert("end".into(), json!(fc.events[end].name));
            records.push(r);
        }
        // deferred area name frame
        let stops: HashSet<String> = entry_ends.iter().map(|e| fc.events[*e].name.clone()).collect();
        let region = window_region(fc, &entries, first, &stops);
        let uis: Vec<usize> = region.into_iter().filter(|e| location_uis.contains(e)).collect();
        if !uis.is_empty() {
            for ui in &uis {
                if !location_names.contains_key(ui) {
                    let name = param_str(fc, *ui, "LocationName").unwrap_or("").to_string();
                    let (a, ac) = match fc.events[*ui].data { EventData::Action { actor, action, .. } => (actor, action), _ => unreachable!() };
                    location_names.insert(*ui, (name, (a, ac)));
                }
            }
            let names: BTreeSet<&String> = uis.iter().map(|u| &location_names[u].0).collect();
            if names.len() != 1 || names.iter().any(|n| n.is_empty()) { bail!("Ambiguous area name in the presentation: {entry_name}"); }
            let name = names.into_iter().next().unwrap().clone();
            let owner = location_names[&uis[0]].1;
            let wait = fc.ensure_action(actor, "EventWait");
            for ui in &uis {
                if let EventData::Action { actor: a, action, params, .. } = &mut fc.events[*ui].data {
                    *a = actor; *action = wait;
                    *params = Some(container(&[("IsWaitEnd", b(true)), ("Frames", i(1))]));
                }
            }
            let visit = location_visit_flag(&name)?;
            for (index, end) in entry_ends.iter().enumerate() {
                let after = fc.events[*end].nxt();
                let gd = ensure_actor(fc, "GameDataActor", gamedata_actor_params());
                let visited = push_action(fc, &format!("RandoLocationVisit_{entry_name}_{index}"), gd, "EventTriggerSetGameDataBool",
                    Some(container(&[("GameDataName", s(&visit)), ("Value", b(true)), ("Index", i(-1))])), after);
                let shown = fc.push_event(&format!("RandoLocationUI_{entry_name}_{index}"), EventData::Action { nxt: Some(visited), actor: owner.0, action: owner.1,
                    params: Some(container(&[("LocationName", s(&name))])) });
                let mut cases = vec![(1u32, shown)];
                cases.push((0, visited));
                let check = fc.push_event(&format!("RandoLocationCheck_{entry_name}_{index}"), EventData::Switch { actor, query: skipped_query.unwrap(), params: None, cases });
                fc.events[*end].set_nxt(Some(check));
            }
            let mut deferred: Vec<String> = uis.iter().map(|u| fc.events[*u].name.clone()).collect();
            deferred.sort();
            let d = json!({"location": name, "deferred": deferred, "visit": visit});
            for r in records.iter_mut() { r.insert("location_ui".into(), d.clone()); }
        }
        if fade_in {
            let (ui, fade_action) = ui_owner.unwrap();
            for (index, end) in entry_ends.iter().enumerate() {
                let after = fc.events[*end].nxt();
                let fade = fc.push_event(&format!("RandoSkipFadeIn_{entry_name}_{index}"), EventData::Action { nxt: after, actor: ui, action: fade_action,
                    params: Some(container(&[("IsNoPlayAnime", b(false)), ("Color", i(0)), ("Length", i(1)), ("IsWaitEnd", b(false))])) });
                let mut cases = vec![(0u32, fade)];
                if let Some(a) = after { cases.push((1, a)); }
                let check = fc.push_event(&format!("RandoSkipFadeCheck_{entry_name}_{index}"), EventData::Switch { actor, query: skipped_query.unwrap(), params: None, cases });
                fc.events[*end].set_nxt(Some(check));
                records[index].insert("fade_in".into(), json!(fc.events[fade].name));
            }
        }
        report.extend(records.into_iter().map(Value::Object));
    }
    if report.is_empty() { bail!("No cutscene entry to make skippable."); }
    Ok((write(&flow)?, Value::Array(report)))
}

fn window_region(fc: &crate::evfl::Flowchart, entries: &HashMap<String, usize>, start: usize, stops: &HashSet<String>) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut stack = vec![Some(start)];
    let mut found = vec![];
    while let Some(item) = stack.pop() {
        let Some(e) = item else { continue };
        let name = &fc.events[e].name;
        if seen.contains(name) || stops.contains(name) { continue; }
        seen.insert(name.clone());
        found.push(e);
        if let EventData::SubFlow { res_flowchart_name, entry_point_name, .. } = &fc.events[e].data {
            if res_flowchart_name.is_empty() {
                stack.push(entries.get(entry_point_name).and_then(|i| fc.entry_points[*i].main_event));
            }
        }
        stack.extend(fc.next_events(e).into_iter().map(Some));
    }
    found
}

fn anchors(fc: &crate::evfl::Flowchart, first: usize, seen: &mut HashSet<String>) -> Vec<usize> {
    let (mut last, mut current, mut tail) = (None, Some(first), first);
    while let Some(c) = current {
        if seen.contains(&fc.events[c].name) { break; }
        seen.insert(fc.events[c].name.clone());
        tail = c;
        match &fc.events[c].data {
            EventData::Fork { join, .. } => { current = Some(*join); continue; }
            EventData::Join { .. } => { last = Some(c); }
            EventData::Switch { cases, .. } => {
                let mut found: Vec<usize> = vec![];
                for (_, case) in cases.clone() {
                    if seen.contains(&fc.events[case].name) { continue; }
                    for a in anchors(fc, case, seen) { if !found.contains(&a) { found.push(a); } }
                }
                if found.is_empty() { return vec![last.unwrap_or(c)]; }
                return found;
            }
            _ => {}
        }
        if !has_nxt(fc, c) { break; }
        current = fc.events[c].nxt();
    }
    vec![last.unwrap_or(tail)]
}
// ---------------------------------------------------------------- skip windows with replay
const SKIP_REPLAY_ACTIONS: &[&str] = &["EventTriggerSetGameDataBool", "EventTriggerSetGameDataInt", "EventTriggerSetHaveTalked",
    "EventTriggerSoundEnableSpMode", "EventTriggerSoundDisableSpMode"];
const SKIP_WORLD_CHANGE_ACTORS: &[&str] = &["EventRequestActor"];
const SKIP_WORLD_CHANGE_ACTIONS: &[&str] = &["EventTriggerSetEventBool"];
const SKIP_FADE_OUT_ACTIONS: &[&str] = &["EventEventFadeOut"];
const SKIP_BARRIER_ACTIONS: &[&str] = &["EventTransition", "EventTriggerRequestAutoSave"];
const SKIP_REPLAY_PLAYER_WARPS: &[&str] = &["EventPlayerWarpToTargetPosAndRot", "EventPlayerWarpToStarterLinkAnchor"];
const SKIP_BARRIER_WORDS: &[&str] = &["Pouch", "Challenge", "AddOrSub", "Death", "Equip", "Create",
    "DoCommand", "KeyInput", "Ocarina", "Instrument", "Pause", "Boots", "ForbidScreenDucking",
    "Skip", "Quit", "Banc", "SaveData", "ShowItem", "RupeeDisplay", "Error", "Dungeon",
    "Replace", "Thunder", "MotionType", "Schedule", "Enemy", "GameData", "Choice", "Input",
    "Appear", "Damage", "Kill", "Delete", "Spawn", "Get", "Melody", "Learn", "Ride", "Horse"];
const SKIP_COSMETIC_WORDS: &[&str] = &["PlayAS", "EventWait", "XLink", "Comment", "Camera", "Offstage", "Participate", "DoF",
    "CutChange", "Norify", "Navi", "Fade", "Palette", "Sound", "Bgm", "BGM", "Ducking", "Look",
    "ModelBind", "ModelUnbind", "Emotion", "Rumble", "Voice", "Lod", "Effect", "Light", "Wind",
    "Shading", "Terrain", "Culling", "Turn", "Move", "EventTalk", "MessageDialog", "DoNothing",
    "ScreenShot", "Warp", "Unequip", "PutAway", "Drawn", "EventStartWith", "CloseDemoScreen",
    "DynamicResolution", "Listener", "RoomSend", "ReadRiddle", "Shake", "Cloth", "EnvPalette",
    "AmbientSound", "LocationUI", "Color", "Walk", "Speaker", "Conversate", "Wait"];
const SKIP_INPUT_QUERIES: &[&str] = &["TalkChoice", "Input", "Skiped", "Ocarina", "Melody"];

fn is_world_change(actor: &str, action: &str) -> bool { SKIP_WORLD_CHANGE_ACTORS.contains(&actor) || SKIP_WORLD_CHANGE_ACTIONS.contains(&action) }

fn cvalue_truthy(v: &CValue) -> bool {
    match v {
        CValue::Int(x) => *x != 0, CValue::Bool(x) => *x, CValue::Float(x) => *x != 0.0,
        CValue::Str(x) | CValue::Argument(x) => !x.is_empty(),
        CValue::IntArr(x) => !x.is_empty(), CValue::BoolArr(x) => !x.is_empty(), CValue::FloatArr(x) => !x.is_empty(), CValue::StrArr(x) => !x.is_empty(),
        _ => true,
    }
}

pub fn skip_action_class(actor: &str, action: &str, params: Option<&crate::evfl::Container>) -> &'static str {
    if is_world_change(actor, action) || SKIP_FADE_OUT_ACTIONS.contains(&action) { return "barrier"; }
    if actor == "Player_Event" && SKIP_REPLAY_PLAYER_WARPS.contains(&action) { return "replay"; }
    if SKIP_REPLAY_ACTIONS.contains(&action) {
        let ok = params.map(|p| p.data.iter().all(|(_, v)| matches!(v, CValue::Int(_) | CValue::Bool(_) | CValue::Float(_) | CValue::Str(_) | CValue::Argument(_)))).unwrap_or(true);
        return if ok { "replay" } else { "barrier" };
    }
    if SKIP_BARRIER_ACTIONS.contains(&action) { return "barrier"; }
    if action == "EventTalk" && params.and_then(|p| p.get("ChoiceNumber")).map(cvalue_truthy).unwrap_or(false) { return "barrier"; }
    if SKIP_BARRIER_WORDS.iter().any(|w| action.contains(w)) && action != "EventWaitForActorPresence" { return "barrier"; }
    if SKIP_COSMETIC_WORDS.iter().any(|w| action.contains(w)) { return "cosmetic"; }
    "barrier"
}

type Chart = std::rc::Rc<crate::evfl::Flowchart>;
type LoadFlow<'a> = &'a dyn Fn(&str) -> Option<Chart>;

#[derive(Default)]
struct RegionInfo { barrier: bool, writes: Vec<usize>, content: bool, world: bool }

struct SkipAnalysis<'a> {
    fc: &'a crate::evfl::Flowchart,
    entries: HashMap<String, usize>,
    load: LoadFlow<'a>,
    memo: HashMap<(Option<String>, Option<String>), BTreeSet<String>>,
    foreign: std::rc::Rc<std::cell::RefCell<HashMap<(String, String), bool>>>,
    foreign_world: std::rc::Rc<std::cell::RefCell<HashMap<(String, String), bool>>>,
}

impl<'a> SkipAnalysis<'a> {
    fn new(fc: &'a crate::evfl::Flowchart, load: LoadFlow<'a>) -> Self {
        SkipAnalysis { fc, entries: entries_by_name(fc), load, memo: HashMap::new(), foreign: Default::default(), foreign_world: Default::default() }
    }

    fn foreign_ok(&self, flow: &str, entry: &str, depth: usize) -> bool {
        let key = (flow.to_string(), entry.to_string());
        if let Some(v) = self.foreign.borrow().get(&key) { return *v; }
        self.foreign.borrow_mut().insert(key.clone(), false);
        let chart = (self.load)(flow);
        let mut ok = false;
        if let Some(chart) = chart {
            let found = chart.entry_points.iter().find(|e| e.name == entry).map(|e| e.main_event);
            if let Some(main) = found {
                if depth < 4 && dialogue_actions(&chart).is_empty() {
                    let mut sub = SkipAnalysis::new(&chart, self.load);
                    sub.foreign = self.foreign.clone();
                    sub.foreign_world = self.foreign_world.clone();
                    let info = sub.region(main, None, depth + 1, &BTreeSet::new());
                    ok = !info.barrier && info.writes.is_empty();
                    self.foreign_world.borrow_mut().insert(key.clone(), info.world);
                }
            }
        }
        self.foreign.borrow_mut().insert(key, ok);
        ok
    }

    fn region(&self, start: Option<usize>, stop: Option<usize>, depth: usize, active: &BTreeSet<String>) -> RegionInfo {
        let fc = self.fc;
        let mut info = RegionInfo::default();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut stack = vec![start];
        while let Some(item) = stack.pop() {
            let Some(e) = item else { continue };
            if Some(e) == stop || seen.contains(fc.events[e].name.as_str()) { continue; }
            seen.insert(&fc.events[e].name);
            match &fc.events[e].data {
                EventData::Action { params, .. } => {
                    let (actor, _, action) = fc.action_name(e).unwrap();
                    let kind = skip_action_class(actor, action, params.as_ref());
                    if is_world_change(actor, action) { info.world = true; }
                    if kind == "barrier" { info.barrier = true; }
                    else if kind == "replay" { info.writes.push(e); }
                    else if params.as_ref().and_then(|p| p.get("IsWaitEnd")).map(cvalue_truthy).unwrap_or(false) || action == "EventTalk" { info.content = true; }
                }
                EventData::Switch { .. } => {
                    let q = query_of(fc, e).unwrap_or("");
                    if SKIP_INPUT_QUERIES.iter().any(|w| q.contains(w)) { info.barrier = true; }
                }
                EventData::SubFlow { res_flowchart_name, entry_point_name, params, .. } => {
                    if !res_flowchart_name.is_empty() {
                        if !self.foreign_ok(res_flowchart_name, entry_point_name, depth) {
                            info.barrier = true;
                            let key = (res_flowchart_name.clone(), entry_point_name.clone());
                            if self.foreign_world.borrow().get(&key).copied().unwrap_or(true) { info.world = true; }
                        }
                    } else {
                        match self.entries.get(entry_point_name).map(|i| (&fc.entry_points[*i].name, fc.entry_points[*i].main_event)) {
                            None | Some((_, None)) => info.barrier = true,
                            Some((name, Some(main))) => {
                                if active.contains(name) || depth > 12 { info.barrier = true; }
                                else {
                                    let mut act = active.clone();
                                    act.insert(name.clone());
                                    let sub = self.region(Some(main), None, depth + 1, &act);
                                    let mut sub_barrier = sub.barrier;
                                    if !sub.writes.is_empty() && params.as_ref().map(|p| !p.data.is_empty()).unwrap_or(false) { sub_barrier = true; }
                                    info.barrier |= sub_barrier;
                                    info.writes.extend(sub.writes);
                                    info.content |= sub.content;
                                    info.world |= sub.world;
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            let mut next = fc.next_events(e);
            next.reverse();
            stack.extend(next.into_iter().map(Some));
        }
        info
    }

    fn certain(&mut self, event: Option<usize>, stop: Option<usize>, path: &HashSet<String>) -> BTreeSet<String> {
        let key = (event.map(|e| self.fc.events[e].name.clone()), stop.map(|e| self.fc.events[e].name.clone()));
        if let Some(v) = self.memo.get(&key) { return v.clone(); }
        if path.len() > 400 { return BTreeSet::new(); }
        let result = self.certain_inner(event, stop, path.clone());
        self.memo.insert(key, result.clone());
        result
    }

    fn certain_inner(&mut self, mut event: Option<usize>, stop: Option<usize>, mut path: HashSet<String>) -> BTreeSet<String> {
        let fc = self.fc;
        let mut result = BTreeSet::new();
        while let Some(e) = event {
            if Some(e) == stop || path.contains(&fc.events[e].name) { break; }
            path.insert(fc.events[e].name.clone());
            match &fc.events[e].data {
                EventData::Action { params, .. } => {
                    let (actor, _, action) = fc.action_name(e).unwrap();
                    if skip_action_class(actor, action, params.as_ref()) == "replay" { result.insert(fc.events[e].name.clone()); }
                }
                EventData::SubFlow { res_flowchart_name, entry_point_name, .. } if res_flowchart_name.is_empty() => {
                    if let Some(i) = self.entries.get(entry_point_name).copied() {
                        let main = fc.entry_points[i].main_event;
                        result.extend(self.certain(main, None, &path));
                    }
                }
                EventData::Fork { join, forks } => {
                    let (join, forks) = (*join, forks.clone());
                    for branch in forks { result.extend(self.certain(Some(branch), Some(join), &path)); }
                    event = fc.events[join].nxt();
                    continue;
                }
                EventData::Join { .. } => return result,
                EventData::Switch { cases, .. } => {
                    let cases: Vec<usize> = cases.iter().map(|(_, c)| *c).collect();
                    if cases.len() < 2 { return result; }
                    let mut common: Option<BTreeSet<String>> = None;
                    for case in cases {
                        let found = self.certain(Some(case), stop, &path);
                        common = Some(match common { None => found, Some(c) => c.intersection(&found).cloned().collect() });
                    }
                    result.extend(common.unwrap());
                    return result;
                }
                _ => {}
            }
            event = fc.events[e].nxt();
        }
        result
    }

    fn merge(&self, switch: usize) -> Option<usize> {
        let fc = self.fc;
        let cases: Vec<usize> = fc.events[switch].cases().map(|c| c.iter().map(|(_, x)| *x).collect()).unwrap_or_default();
        let mut orders: Vec<Vec<usize>> = vec![];
        for case in cases {
            let mut order = vec![];
            let mut seen = HashSet::new();
            let mut queue = std::collections::VecDeque::from([case]);
            while let Some(e) = queue.pop_front() {
                if !seen.insert(fc.events[e].name.clone()) { continue; }
                order.push(e);
                queue.extend(fc.next_events(e));
            }
            orders.push(order);
        }
        if orders.len() < 2 { return None; }
        let names: Vec<HashSet<&str>> = orders.iter().map(|o| o.iter().map(|e| fc.events[*e].name.as_str()).collect()).collect();
        orders[0].iter().copied().find(|e| names[1..].iter().all(|n| n.contains(fc.events[*e].name.as_str())))
    }

    /// Top-level units: (start event, exit event or None, kind).
    fn units(&self, first: usize) -> Vec<(usize, Option<usize>, &'static str)> {
        let fc = self.fc;
        let mut units = vec![];
        let mut event = Some(first);
        let mut seen = HashSet::new();
        while let Some(e) = event {
            if !seen.insert(fc.events[e].name.clone()) { break; }
            let exit = match &fc.events[e].data {
                EventData::Fork { join, .. } => { let x = fc.events[*join].nxt(); units.push((e, x, "fork")); x }
                EventData::Switch { .. } => {
                    let x = self.merge(e);
                    units.push((e, x, "switch"));
                    if x.is_none() { break; }
                    x
                }
                EventData::Join { .. } => break,
                EventData::Action { nxt, .. } | EventData::SubFlow { nxt, .. } => { units.push((e, *nxt, "single")); *nxt }
                _ => break,
            };
            event = exit;
        }
        units
    }
}

fn redirect(fc: &mut crate::evfl::Flowchart, unit: (usize, Option<usize>, &str), target: Option<usize>) {
    let (start, exit, kind) = unit;
    if kind == "single" { fc.events[start].set_nxt(target); return; }
    if kind == "fork" {
        if let EventData::Fork { join, .. } = fc.events[start].data { fc.events[join].set_nxt(target); }
        return;
    }
    let mut seen = HashSet::new();
    let mut stack = vec![start];
    while let Some(e) = stack.pop() {
        if Some(e) == exit || !seen.insert(fc.events[e].name.clone()) { continue; }
        let is_fork = matches!(fc.events[e].data, EventData::Fork { .. });
        if let Some(cases) = fc.events[e].cases_mut() {
            for c in cases.iter_mut() { if Some(c.1) == exit { if let Some(t) = target { c.1 = t; } } }
        } else if !is_fork && has_nxt(fc, e) && fc.events[e].nxt() == exit {
            fc.events[e].set_nxt(target);
        }
        stack.extend(fc.next_events(e));
    }
}

/// Returns (bytes, report). `external`: entries other flows call as sub-flows.
pub fn add_skip_windows_with_replay(raw: &[u8], load: LoadFlow, external: &HashSet<String>) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let plans: Vec<(usize, Option<(usize, Option<usize>, &'static str)>, Vec<(usize, Option<usize>, &'static str)>, Vec<usize>)>;
    {
        let fc = flow.chart();
        for e in 0..fc.events.len() {
            let name = action_of(fc, e).or_else(|| query_of(fc, e)).unwrap_or("");
            if name.contains("Skip") { bail!("Flow already handles skipping."); }
        }
        if !dialogue_actions(fc).is_empty() { bail!("Flow with dialogue: no skip window."); }
        let called = local_called(fc);
        let mut analysis = SkipAnalysis::new(fc, load);
        let mut found = vec![];
        for (ei, entry) in fc.entry_points.iter().enumerate() {
            let Some(main) = entry.main_event else { continue };
            if called.contains(&entry.name) || external.contains(&entry.name) { continue; }
            let units = analysis.units(main);
            let infos: Vec<RegionInfo> = units.iter().map(|u| analysis.region(Some(u.0), u.1, 0, &BTreeSet::new())).collect();
            if infos.iter().any(|i| i.world) { continue; }
            let mut run: Vec<((usize, Option<usize>, &'static str), bool, Vec<usize>)> = vec![];
            let mut run_prev = None;
            let mut prev = None;
            let mut close = |run: &Vec<((usize, Option<usize>, &'static str), bool, Vec<usize>)>, run_prev: Option<(usize, Option<usize>, &'static str)>, found: &mut Vec<_>| {
                if run.is_empty() { return; }
                if run.iter().any(|(_, content, _)| *content) {
                    found.push((ei, run_prev, run.iter().map(|(u, _, _)| *u).collect::<Vec<_>>(), run.iter().flat_map(|(_, _, w)| w.clone()).collect::<Vec<usize>>()));
                }
            };
            for (unit, info) in units.iter().zip(infos.iter()) {
                let mut ok = None;
                if !info.barrier {
                    let certain = analysis.certain(Some(unit.0), unit.1, &HashSet::new());
                    if info.writes.iter().all(|w| certain.contains(&fc.events[*w].name)) {
                        let mut ordered = vec![];
                        let mut seen = HashSet::new();
                        for w in &info.writes { if seen.insert(fc.events[*w].name.clone()) { ordered.push(*w); } }
                        ok = Some(ordered);
                    }
                }
                if let Some(ordered) = ok {
                    if run.is_empty() { run_prev = prev; }
                    run.push((*unit, info.content, ordered));
                } else {
                    close(&run, run_prev, &mut found);
                    run.clear();
                }
                prev = Some(*unit);
            }
            close(&run, run_prev, &mut found);
        }
        plans = found;
    }
    if plans.is_empty() { bail!("No sequence safely skippable."); }
    let fc = flow.chart_mut();
    let system = system_actor(fc);
    let start_action = fc.ensure_action(system, "EventTriggerSkipAcceptStart");
    let end_action = fc.ensure_action(system, "EventTriggerSkipEnd");
    let skipped_query = fc.ensure_query(system, "EventQueryIsEventSkipedMostRecent");
    let mut counter = 0;
    let mut report = vec![];
    for (ei, previous, run, writes) in plans {
        let first = run[0];
        let last = *run.last().unwrap();
        let exit = last.1;
        counter += 1;
        let start = fc.push_event(&format!("RandoSkipStart_{counter}"), EventData::Action { nxt: None, actor: system, action: start_action,
            params: Some(container(&[("SpecialEventActionType", i(3))])) });
        counter += 1;
        let end = fc.push_event(&format!("RandoSkipEnd_{counter}"), EventData::Action { nxt: None, actor: system, action: end_action,
            params: Some(container(&[("SpecialEventActionType", i(4)), ("FadeInType", i(0))])) });
        match previous { None => fc.entry_points[ei].main_event = Some(start), Some(p) => redirect(fc, p, Some(start)) }
        fc.events[start].set_nxt(Some(first.0));
        redirect(fc, last, Some(end));
        let mut after = exit;
        if !writes.is_empty() {
            let mut clones = vec![];
            for w in &writes {
                let (actor, action, params) = match &fc.events[*w].data { EventData::Action { actor, action, params, .. } => (*actor, *action, params.clone().unwrap_or_default()), _ => unreachable!() };
                counter += 1;
                clones.push(fc.push_event(&format!("RandoSkipReplay_{counter}"), EventData::Action { nxt: None, actor, action, params: Some(params) }));
            }
            for pair in clones.windows(2) { fc.events[pair[0]].set_nxt(Some(pair[1])); }
            fc.events[*clones.last().unwrap()].set_nxt(exit);
            counter += 1;
            let mut cases = vec![(0u32, clones[0])];
            if let Some(x) = exit { cases.push((1, x)); }
            let check = fc.push_event(&format!("RandoSkipCheck_{counter}"), EventData::Switch { actor: system, query: skipped_query, params: None, cases });
            after = Some(check);
        }
        fc.events[end].set_nxt(after);
        report.push(json!({"entry": fc.entry_points[ei].name, "from": fc.events[first.0].name, "to": fc.events[last.0].name,
            "replayed": writes.iter().map(|w| fc.events[*w].name.clone()).collect::<Vec<_>>()}));
    }
    Ok((write(&flow)?, Value::Array(report)))
}

const SKIP_WINDOW_EXCLUDED_PREFIXES: &[&str] = &["Dm_SY_", "DmF_", "ActionGuide", "GetPouchContent", "Default", "OpeningEvent",
    "TitleEvent", "ShieldHylianNaviHintBootEvent", "MiniGame", "Minigame"];

pub fn skip_window_candidates(event_settings_raw: &[u8]) -> Result<Vec<String>> {
    let root = byml::root_of(event_settings_raw)?;
    let mut names = BTreeSet::new();
    let prefix = format!("Work/{FLOWS}");
    for row in root.as_arr().map(|a| a.as_slice()).unwrap_or(&[]) {
        let flow = row.get("FlowchartFileName").and_then(|v| v.as_str()).unwrap_or("");
        if !flow.starts_with(&prefix) || !flow.ends_with(".evfc") { continue; }
        let name = &flow[prefix.len()..flow.len() - 5];
        if AREA_PRESENTATIONS.contains(&name) || SKIP_WINDOW_EXCLUDED_PREFIXES.iter().any(|p| name.starts_with(p)) { continue; }
        if !name.starts_with("Npc_") { names.insert(name.to_string()); }
    }
    Ok(names.into_iter().collect())
}

/// `read_flow(path)` gives original decompressed flows. Returns ({path: bytes}, report).
pub fn cutscene_window_files(read_flow: &dyn Fn(&str) -> Result<Vec<u8>>, flow_names: &BTreeSet<String>, candidates: &[String])
    -> Result<(Vec<(String, Vec<u8>)>, Value)> {
    let charts: std::cell::RefCell<HashMap<String, Option<Chart>>> = Default::default();
    let load = |name: &str| -> Option<Chart> {
        if let Some(c) = charts.borrow().get(name) { return c.clone(); }
        let mut c = None;
        if flow_names.contains(name) {
            if let Ok(raw) = read_flow(&flow_path(name)) {
                if let Ok(f) = parse_flow(&raw) { c = f.flowchart.map(std::rc::Rc::new); }
            }
        }
        charts.borrow_mut().insert(name.to_string(), c.clone());
        c
    };
    let mut external: HashMap<String, HashSet<String>> = HashMap::new();
    for name in flow_names {
        if let Some(chart) = load(name) {
            for e in &chart.events {
                if let EventData::SubFlow { res_flowchart_name, entry_point_name, .. } = &e.data {
                    if !res_flowchart_name.is_empty() { external.entry(res_flowchart_name.clone()).or_default().insert(entry_point_name.clone()); }
                }
            }
        }
    }
    let empty = HashSet::new();
    let mut files = vec![];
    let mut report = Map::new();
    for name in candidates {
        if load(name).is_none() { continue; }
        let raw = read_flow(&flow_path(name))?;
        match add_skip_windows_with_replay(&raw, &load, external.get(name).unwrap_or(&empty)) {
            Ok((data, windows)) => { files.push((flow_path(name), data)); report.insert(name.clone(), windows); }
            Err(_) => continue,
        }
    }
    Ok((files, Value::Object(report)))
}
// ---------------------------------------------------------------- chests, guides, gifts
pub const CHEST_FLOW: &str = "Event/EventFlow/Dm_SY_Treasurebox.bfevfl.zs";
const CHEST_LID_ANIMATIONS: &[&str] = &["FrontOpen", "FrontOpen_Adult"];

fn arg(v: &str) -> CValue { CValue::Argument(v.to_string()) }

pub fn quick_chest(raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let entry = fc.entry_points.iter().position(|e| e.name == "Success_").ok_or_else(|| anyhow!("Success_ missing"))?;
    let switch = fc.entry_points[entry].main_event.ok_or_else(|| anyhow!("Unexpected big chest flow."))?;
    let fanfare = fc.events[switch].case(0).ok_or_else(|| anyhow!("Unexpected big chest flow."))?;
    let perform = fc.events[fanfare].nxt().ok_or_else(|| anyhow!("Unexpected big chest flow."))?;
    let wait = fc.events[perform].nxt().ok_or_else(|| anyhow!("Unexpected big chest flow."))?;
    let add = fc.events[wait].nxt().ok_or_else(|| anyhow!("Unexpected big chest flow."))?;
    if subflow_of(fc, perform) != Some(("", "Success_PlayerPerform")) || action_of(fc, wait) != Some("EventWait")
        || subflow_of(fc, add) != Some(("", "Success_AddContent")) { bail!("Unexpected big chest flow."); }
    if !matches!(param(fc, perform, "ContentName"), Some(CValue::Argument(a)) if a == "ContentName") { bail!("Big chest content not passed as expected."); }
    let leave = fc.events[add].nxt().ok_or_else(|| anyhow!("Unexpected big chest end."))?;
    if subflow_of(fc, leave).map(|(_, e)| e) != Some("Success_Leave") { bail!("Unexpected big chest end."); }
    if action_of(fc, fanfare) != Some("EventTriggerSoundStartFanfare") || param(fc, fanfare, "IsEnableIntro") != Some(&CValue::Bool(true)) {
        bail!("Unexpected big chest fanfare.");
    }
    set_param(fc, fanfare, "IsEnableIntro", b(false))?;
    let actor_named = |fc: &crate::evfl::Flowchart, name: &str| fc.actors.iter().rposition(|a| a.name == name && a.sub_name.is_empty()).unwrap();
    let show: Vec<(&str, &str, crate::evfl::Container)> = vec![
        ("Player_Event", "EventCreateShowItemFromActorFileName", container(&[("IsWaitEnd", b(true)), ("Actor", arg("ContentName"))])),
        ("Player_Event", "EventPlayerPlayASForFlowchart", container(&[("UseAnmDriven", b(false)), ("KeepOneTimeAnm", b(false)), ("IsWaitEnd", b(false)),
            ("ASCommand", s("DemoGet")), ("IsAllSlot", b(true)), ("ForceFadeFrame", f(0.0)), ("ClothWarpMode", i(-1))])),
        ("Player_Event", "EventIgnitionShowItem", container(&[("IsWaitEnd", b(true)), ("ItemPos", CValue::FloatArr(vec![0.0, 0.0, 0.0])),
            ("IsScale", b(false)), ("CreateTime", f(0.0)), ("IsInvalidateShadow", b(true)), ("IsAsPlay", b(true)), ("ASCommand", s("Rotate_GetDemo"))])),
        ("EventSystemActor", "EventWait", container(&[("IsWaitEnd", b(true)), ("Frames", i(40))])),
    ];
    let mut pose = vec![];
    for (n, (actor, action, params)) in show.into_iter().enumerate() {
        let a = actor_named(fc, actor);
        pose.push(push_action(fc, &format!("RandoQuickChestShow_{n}"), a, action, Some(params), None));
    }
    let a = actor_named(fc, "Player_Event");
    let hide = push_action(fc, "RandoQuickChestHide", a, "EventDeleteShowItem", Some(container(&[("IsWaitEnd", b(true)), ("IsFadeOut", b(false)),
        ("IsScaleOut", b(false)), ("ChangeVisibleOffWithRequestDelete", b(false))])), None);
    for pair in pose.windows(2) { fc.events[pair[0]].set_nxt(Some(pair[1])); }
    fc.events[*pose.last().unwrap()].set_nxt(Some(add));
    fc.events[add].set_nxt(Some(hide));
    fc.events[hide].set_nxt(Some(leave));
    if let EventData::SubFlow { entry_point_name, params, nxt, .. } = &mut fc.events[perform].data {
        *entry_point_name = "Open".into(); *params = None; *nxt = Some(pose[0]);
    }
    let lids: Vec<usize> = (0..fc.events.len()).filter(|e| action_of(fc, *e) == Some("EventPlayAS")
        && param_str(fc, *e, "ASName").map(|n| CHEST_LID_ANIMATIONS.contains(&n)).unwrap_or(false)).collect();
    for lid in &lids {
        if param(fc, *lid, "IsWaitEnd") != Some(&CValue::Bool(true)) { bail!("Unexpected chest lid animation."); }
        set_param(fc, *lid, "IsWaitEnd", b(false))?;
    }
    let mut lid_names: Vec<String> = lids.iter().map(|e| fc.events[*e].name.clone()).collect();
    lid_names.sort();
    let report = json!({"entry": "Success_", "replaced": "Success_PlayerPerform", "skipped_wait": fc.events[wait].name,
        "fanfare_without_intro": fc.events[fanfare].name, "lid_not_awaited": lid_names,
        "show_item": pose.iter().map(|e| fc.events[*e].name.clone()).collect::<Vec<_>>(), "hide_item": fc.events[hide].name});
    Ok((write(&flow)?, report))
}

pub const SMALL_CHEST_FLOW: &str = "Event/EventFlow/Dm_SY_TreasureboxSmall.bfevfl.zs";
const SMALL_CHEST_LID: &str = "FrontOpenSmall";

pub fn quick_small_chest(raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    if fc.events.iter().any(|e| e.name.starts_with("RandoQuickChest")) { bail!("Small chest flow already modified."); }
    let entry = fc.entry_points.iter().position(|e| e.name == "Success_").ok_or_else(|| anyhow!("Success_ missing"))?;
    let opened = fc.entry_points[entry].main_event.ok_or_else(|| anyhow!("Unexpected small chest flow."))?;
    if subflow_of(fc, opened) != Some(("", "Open")) || param_str(fc, opened, "ContentName") != Some("ContentName") || param(fc, opened, "IsMiniGame").is_none() {
        bail!("Unexpected small chest flow.");
    }
    let actions = |fc: &crate::evfl::Flowchart, a: &str| -> Vec<usize> { (0..fc.events.len()).filter(|e| action_of(fc, *e) == Some(a)).collect() };
    let push = actions(fc, "EventTriggerTBoxPushPoseMask");
    let lids: Vec<usize> = actions(fc, "EventPlayAS").into_iter().filter(|e| param_str(fc, *e, "ASName") == Some(SMALL_CHEST_LID)).collect();
    let lights = actions(fc, "EventTreasureBoxSetRigLightIntensityScale");
    let poses: Vec<usize> = (0..fc.events.len()).filter(|e| subflow_of(fc, *e) == Some(("", "GetAnimationAction"))).collect();
    if push.len() != 1 || lids.len() != 1 || lights.len() != 1 || poses.is_empty() { bail!("Unexpected small chest lid."); }
    let clone = |fc: &mut crate::evfl::Flowchart, name: &str, source: usize, wait_end: Option<bool>| -> usize {
        let mut data = fc.events[source].data.clone();
        match &mut data {
            EventData::Action { nxt, params, .. } | EventData::SubFlow { nxt, params, .. } => {
                *nxt = None;
                if let (Some(p), Some(w)) = (params.as_mut(), wait_end) { p.set("IsWaitEnd", b(w)); }
            }
            _ => {}
        }
        fc.push_event(name, data)
    };
    let steps = vec![clone(fc, "RandoQuickChestPose", push[0], None), clone(fc, "RandoQuickChestLid", lids[0], Some(false)),
        clone(fc, "RandoQuickChestLight", lights[0], Some(false)), clone(fc, "RandoQuickChestGetPose", poses[0], None)];
    for pair in steps.windows(2) { fc.events[pair[0]].set_nxt(Some(pair[1])); }
    if let EventData::SubFlow { entry_point_name, .. } = &mut fc.events[opened].data { *entry_point_name = "Pack_ItemDisplay".into(); }
    fc.events[steps[3]].set_nxt(Some(opened));
    fc.entry_points[entry].main_event = Some(steps[0]);
    let report = json!({"entry": "Success_", "replaced": "Open", "by": "Pack_ItemDisplay",
        "added": steps.iter().map(|e| fc.events[*e].name.clone()).collect::<Vec<_>>()});
    Ok((write(&flow)?, report))
}

pub const ACTION_GUIDE_FLOW: &str = "Event/EventFlow/ActionGuide.bfevfl.zs";
const OCARINA_GUIDE_ENTRY: &str = "OpenActionGuideSceenForOcarina";
const OCARINA_ACTOR: &str = "Item_Ocarina_Fairy";
const OCARINA_OF_TIME_ACTOR: &str = "Item_Ocarina_Time";

pub fn ocarina_guide_on_get(raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let (Some(entry), Some(_)) = (entry(fc, "ActionGuide"), entry(fc, OCARINA_GUIDE_ENTRY)) else { bail!("Unexpected ActionGuide flow.") };
    let first = fc.entry_points[entry].main_event.ok_or_else(|| anyhow!("Unexpected ActionGuide entry."))?;
    if query_of(fc, first) != Some("EventQueryCheckPouchContentCategory") { bail!("Unexpected ActionGuide entry."); }
    let actor = ensure_actor(fc, "PouchSystemActor", crate::evfl::Container::default());
    if fc.events.iter().any(|e| ["RandoOcarinaHeld", "RandoOcarinaTimeHeld", "RandoOcarinaGuide"].contains(&e.name.as_str())) { bail!("ActionGuide flow already modified."); }
    let query = fc.ensure_query(actor, "EventQueryIsExistInPouch");
    let n = fc.events.len();
    let (held, time_held, guide) = (n, n + 1, n + 2);
    fc.push_event("RandoOcarinaHeld", EventData::Switch { actor, query, params: Some(container(&[("Actor", s(OCARINA_ACTOR)), ("Num", i(1))])),
        cases: vec![(0, guide), (1, time_held)] });
    fc.push_event("RandoOcarinaTimeHeld", EventData::Switch { actor, query, params: Some(container(&[("Actor", s(OCARINA_OF_TIME_ACTOR)), ("Num", i(1))])),
        cases: vec![(0, guide), (1, first)] });
    push_subflow(fc, "RandoOcarinaGuide", "", OCARINA_GUIDE_ENTRY, None, Some(first));
    fc.entry_points[entry].main_event = Some(held);
    Ok((write(&flow)?, json!({"entry": "ActionGuide", "guide": OCARINA_GUIDE_ENTRY, "actor": OCARINA_ACTOR,
        "actors": [OCARINA_ACTOR, OCARINA_OF_TIME_ACTOR]})))
}

pub const SARIA_GIFT_FLOW: &str = "Event/EventFlow/Dm_Kokiri_0155.bfevfl.zs";

pub fn saria_add_before_display(raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let (Some(add), Some(display), Some(before), Some(fork)) = (event(fc, "Event68"), event(fc, "Event77"), event(fc, "Event58"), event(fc, "Event26"))
        else { bail!("Unexpected Saria gift flow (already patched?).") };
    let in_fork = matches!(&fc.events[fork].data, EventData::Fork { forks, .. } if forks.contains(&add));
    if action_of(fc, add) != Some("EventTriggerAddOrRemovePouchContent") || subflow_of(fc, display).map(|(_, e)| e) != Some("DisplayGetByActorName")
        || fc.events[before].nxt() != Some(display) || fc.events[add].nxt().is_some() || !in_fork {
        bail!("Unexpected Saria gift flow (already patched?).");
    }
    if let EventData::Fork { forks, .. } = &mut fc.events[fork].data { forks.retain(|f| *f != add); }
    fc.events[add].set_nxt(Some(display));
    fc.events[before].set_nxt(Some(add));
    Ok((write(&flow)?, json!({"add": "Event68", "display": "Event77"})))
}

/// Cutscene gifts given back in game after the cutscene: (cutscene flow, event, target flow, after).
pub const GIFT_AFTER_CUTSCENE: &[(&str, &str, &str, &str)] = &[
    ("Event/EventFlow/Dm_Kokiri_0130.bfevfl.zs", "Event22", "Event/EventFlow/Dm_SY_BancChange_EscapeDungeon.bfevfl.zs", "Event138")];
const GIFT_GET_EVENT: &str = "RandoGiftGet";

/// (bytes, {actor, flag, resume}): the cutscene goes on without adding its item.
pub fn bypass_cutscene_gift(raw: &[u8], name: &str) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let e = event(fc, name).ok_or_else(|| anyhow!("Unexpected cutscene item hand-over: {name}"))?;
    let actor_name = match &fc.events[e].data {
        EventData::SubFlow { res_flowchart_name, entry_point_name, params: Some(p), nxt: Some(_) }
            if res_flowchart_name == "GetPouchContent" && entry_point_name == "GetPouchContentByActorName" => match p.get("ActorName") {
                Some(CValue::Str(a)) | Some(CValue::Argument(a)) => a.clone(), _ => bail!("Unexpected cutscene item hand-over: {name}") },
        _ => bail!("Unexpected cutscene item hand-over: {name}"),
    };
    let mut resume = fc.events[e].nxt();
    let mut flag = Value::Null;
    if let Some(marker) = event(fc, &format!("RandoCollected_{name}")) {
        if resume == Some(marker) {
            if action_of(fc, marker) != Some("EventTriggerSetGameDataBool") || fc.links_to(marker).len() != 1 { bail!("Unexpected collection marker"); }
            flag = json!(param_str(fc, marker, "GameDataName").unwrap_or(""));
            resume = fc.events[marker].nxt();
        }
    }
    let Some(resume) = resume else { bail!("Cutscene item hand-over without continuation: {name}") };
    let links = fc.links_to(e);
    if links.is_empty() { bail!("Cutscene item hand-over never reached: {name}"); }
    for (owner, kind, key) in links {
        match kind {
            "nxt" => { fc.events[owner].set_nxt(Some(resume)); }
            "case" => { if let Some(c) = fc.events[owner].cases_mut() { for x in c.iter_mut() { if x.0 as i64 == key { x.1 = resume; } } } }
            "fork" => { if let EventData::Fork { forks, .. } = &mut fc.events[owner].data { forks[key as usize] = resume; } }
            _ => { fc.entry_points[owner].main_event = Some(resume); }
        }
    }
    let report = json!({"actor": actor_name, "flag": flag, "resume": fc.events[resume].name});
    Ok((write(&flow)?, report))
}

/// (bytes, report): the shown item get of `actor` right after `after`; `flag` set once it returns.
pub fn give_gift_after(raw: &[u8], after: &str, actor: &str, flag: Option<&str>) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    let anchor = event(fc, after).filter(|a| has_nxt(fc, *a) && fc.events[*a].nxt().is_some()).ok_or_else(|| anyhow!("No continuation after {after}"))?;
    if has_event(fc, GIFT_GET_EVENT) { bail!("Gift already given in this flow."); }
    let nxt = fc.events[anchor].nxt();
    let gift = push_subflow(fc, GIFT_GET_EVENT, "Dm_SY_GetInEvent", "GetInEvent_NotTurn_NotNpc",
        Some(container(&[("ActorName", s(actor)), ("IsNpcEventStarter", b(false))])), nxt);
    fc.events[anchor].set_nxt(Some(gift));
    let mut result = write(&flow)?;
    let mut report = json!({"after": after, "actor": actor, "call": "Dm_SY_GetInEvent/GetInEvent_NotTurn_NotNpc", "flag": flag});
    if let Some(flag) = flag.filter(|f| !f.is_empty()) {
        let (r, records) = super::event_patch::add_collection_markers(&result, &[(GIFT_GET_EVENT.to_string(), flag.to_string())].into_iter().collect())?;
        result = r;
        report["marker"] = records[0]["marker"].clone();
    }
    Ok((result, report))
}

pub const SWORD_CHEST_FLOW: &str = "Event/EventFlow/Get_StoneOfForest.bfevfl.zs";

pub fn skip_kokiri_sword_cutscene(raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    if !fc.entry_points.iter().any(|e| e.name == "GetSword") { bail!("GetSword entry missing from Get_StoneOfForest."); }
    let transitions: Vec<usize> = (0..fc.events.len()).filter(|e| action_of(fc, *e) == Some("EventTransition")
        && param_str(fc, *e, "EventName") == Some("Dm_Kokiri_0063")).collect();
    if transitions.len() != 1 || fc.events[transitions[0]].nxt().is_none() { bail!("Unexpected transition to the Kokiri Sword cutscene."); }
    let transition = transitions[0];
    let after = fc.events[transition].nxt().unwrap();
    let callers: Vec<usize> = (0..fc.events.len()).filter(|e| has_nxt(fc, *e) && fc.events[*e].nxt() == Some(transition)).collect();
    if callers.len() != 1 { bail!("Kokiri Sword cutscene called elsewhere."); }
    fc.events[callers[0]].set_nxt(Some(after));
    let report = json!({"entry": "GetSword", "bypassed": fc.events[transition].name, "cutscene": "Dm_Kokiri_0063",
        "from": fc.events[callers[0]].name, "to": fc.events[after].name});
    Ok((write(&flow)?, report))
}

pub const SCRUB_FLOW: &str = "Event/EventFlow/Enemy_Scrub_Business_Common.bfevfl.zs";
const SCRUB_HIDDEN: [&str; 3] = ["Enemy_Scrub_Business_Unopened01", "Enemy_Scrub_Business_Unopened02", "Enemy_Scrub_Business_Unopened03"];

pub fn keep_one_scrub_good(raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    if fc.events.iter().any(|e| e.name.starts_with("RandoScrubGood")) { bail!("Scrub flow already modified."); }
    let lasts: Vec<usize> = (0..fc.events.len()).filter(|e| subflow_of(fc, *e) == Some(("", "Unopened_Check"))
        && param_str(fc, *e, "GameDate_Unopend") == Some(SCRUB_HIDDEN[2])).collect();
    let targets: BTreeSet<String> = lasts.iter().filter_map(|e| fc.events[*e].nxt()).map(|n| fc.events[n].name.clone()).collect();
    if lasts.len() != 2 || targets.len() != 1 { bail!("Unexpected refill scrub checks."); }
    let choice = event(fc, targets.iter().next().unwrap()).unwrap();
    let query = (0..fc.events.len()).find(|e| matches!(fc.events[*e].data, EventData::Switch { .. })
        && fc.query_name(*e).map(|(a, s, q)| a == "GameDataActor" && s.is_empty() && q == "EventQueryIsGameDataBool").unwrap_or(false)).ok_or_else(|| anyhow!("no query"))?;
    let write_e = (0..fc.events.len()).find(|e| fc.action_name(*e).map(|(a, s, q)| a == "GameDataActor" && s.is_empty() && q == "EventTriggerSetGameDataBool").unwrap_or(false)).ok_or_else(|| anyhow!("no write"))?;
    let (qa, qq) = match fc.events[query].data { EventData::Switch { actor, query, .. } => (actor, query), _ => unreachable!() };
    let (wa, wq) = match fc.events[write_e].data { EventData::Action { actor, action, .. } => (actor, action), _ => unreachable!() };
    let show = fc.push_event("RandoScrubGoodShowFirst", EventData::Action { nxt: Some(choice), actor: wa, action: wq,
        params: Some(container(&[("Index", i(-1)), ("GameDataName", s(SCRUB_HIDDEN[0])), ("Value", b(false))])) });
    let mut following = show;
    for position in [2usize, 1, 0] {
        following = fc.push_event(&format!("RandoScrubGoodHidden{}", position + 1), EventData::Switch { actor: qa, query: qq,
            params: Some(container(&[("Index", i(-1)), ("GameDataName", s(SCRUB_HIDDEN[position]))])), cases: vec![(0, following), (1, choice)] });
    }
    for e in &lasts { fc.events[*e].set_nxt(Some(following)); }
    let mut checks: Vec<String> = lasts.iter().map(|e| fc.events[*e].name.clone()).collect();
    checks.sort();
    let report = json!({"choice": fc.events[choice].name, "checks": checks});
    Ok((write(&flow)?, report))
}
