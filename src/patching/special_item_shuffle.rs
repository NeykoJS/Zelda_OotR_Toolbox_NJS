//! Master Sword / Kokiri Sword shuffle: ownership apart from the time travel scenes (patching/special_item_shuffle.py).
use super::chart::{params_eq, Chart};
use super::flowedit::{container, i, s, b};
use crate::evfl::{CValue, EventData};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

pub const SWORD: &str = "Weapon_Sword_Master";
pub const KOKIRI_SWORD: &str = "Weapon_Sword_Kokiri";
const STEMS: [&str; 7] = ["DoorOfTime", "Dm_TimeTemple_0030", "ReplaceEquipmentForEraChange", "AllSage", "Dm_SY_BancChangeArrive", "Defeat_Ganon", "Dm_TimeTemple_0085"];
fn flow(i: usize) -> String { format!("Event/EventFlow/{}.bfevfl.zs", STEMS[i]) }

/// Required flows with their update variants; none when both options are off.
pub fn flow_paths(options: &Value, has: &dyn Fn(&str) -> bool) -> Result<Vec<String>> {
    let on = |k: &str| options.get(k).map(crate::pyv::truthy).unwrap_or(false);
    let required: Vec<String> = if on("shuffle_master_sword") { (0..7).map(flow).collect() } else if on("shuffle_kokiri_sword") { vec![flow(2)] } else { return Ok(vec![]) };
    let mut paths = vec![];
    for path in required {
        if !has(&path) { bail!("Master Sword shuffle missing flow: {path}"); }
        let update = format!("{}.110.bfevfl.zs", &path[..path.len() - ".bfevfl.zs".len()]);
        paths.push(path);
        if has(&update) { paths.push(update); }
    }
    Ok(paths)
}

fn check_action(c: &Chart, name: &str, action: &str, parameters: &[(&str, CValue)], following: Option<&str>) -> Result<usize> {
    let e = c.ev(name, "action")?;
    if c.action_name(e).as_deref() != Some(action) { bail!("Unexpected Master Sword action: {name}"); }
    let params = c.params(e);
    if parameters.iter().any(|(k, v)| params.get(k) != Some(v)) { bail!("Unexpected Master Sword parameters: {name}"); }
    if let Some(f) = following {
        if c.nxt(e).map(|n| c.name(n).to_string()).as_deref() != Some(f) { bail!("Unexpected Master Sword continuation: {name}"); }
    }
    Ok(e)
}

fn owned(sword: &str) -> crate::evfl::Container { container(&[("Actor", s(sword)), ("Num", i(1))]) }

fn guard(c: &mut Chart, target: usize, false_: Option<usize>, label: &str, sword: &str) -> Result<String> {
    let links = c.links_to(target);
    if links.is_empty() { bail!("Master Sword action is unreachable: {}", c.name(target)); }
    let name = format!("RandoMasterSwordOwned_{label}");
    let g = c.switch_on(&name, "PouchSystemActor", "EventQueryIsExistInPouch", owned(sword), Some(target), false_)?;
    c.redirect(&links, g)?;
    Ok(name)
}

fn era(value: &str) -> Vec<(&'static str, CValue)> { vec![("GameDataName", s("PlayerStatus.AnotherEraEquipWeapon")), ("Value", s(value))] }
fn static_equip() -> Vec<(&'static str, CValue)> { vec![("EquipmentActorName", s(SWORD)), ("DynamicEquipmentState", i(2)), ("IsActive", b(true))] }

pub fn patch_flow(path: &str, raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    let normalized = path.replace(".110.bfevfl.zs", ".bfevfl.zs");
    let which = (0..7).find(|i| flow(*i) == normalized).ok_or_else(|| anyhow!("Unknown Master Sword shuffle flow: {path}"))?;
    let mut c = Chart::new(raw)?;
    if c.fc().events.iter().any(|e| e.name.starts_with("RandoMasterSword")) { bail!("Master Sword shuffle already applied."); }
    let mut guards: Vec<String> = vec![];
    let mut bypassed: Vec<String> = vec![];
    let mut direct_equip = None;
    match which {
        0 => {
            let gift = check_action(&c, "Event115", "EventTriggerAddOrRemovePouchContent", &[("Num", i(1)), ("IsEquipDIrect", b(true)), ("IsGetEvent", b(false))], None)?;
            if !matches!(c.params(gift).get("Actor"), Some(CValue::Str(_))) { bail!("Missing pedestal reward actor."); }
            c.set_param(gift, "IsEquipDIrect", b(false))?;
            direct_equip = Some(false);
        }
        1 => {
            let display = c.ev("Event117", "subflow")?;
            let ok = c.subflow_of(display) == Some(("GetPouchContent".into(), "DisplayGetByActorName".into())) && params_eq(&c.params(display), &[("ActorName", s(SWORD))]);
            if !ok { bail!("Unexpected pedestal sword display."); }
            let links = c.links_to(display);
            if links.len() != 1 || c.name(links[0].0) != "Event136" || links[0].1 != "nxt" { bail!("Unexpected pedestal display links."); }
            match c.nxt(display) {
                Some(nxt) => c.redirect(&links, nxt)?,
                None => for (owner, _, _) in &links { c.set_nxt(*owner, None)?; },
            }
            bypassed.push("Event117".into());
        }
        2 => {
            let e13 = c.find("Event13").ok_or_else(|| anyhow!("Event13"))?;
            let fallback = check_action(&c, "Event5", "EventTriggerSetGameDataString64", &era(SWORD), Some("Event13"))?;
            guards.push(guard(&mut c, fallback, Some(e13), "EraFallback", SWORD)?);
            let child = check_action(&c, "Event11", "EventTriggerSetGameDataString64", &era(KOKIRI_SWORD), Some("Event13"))?;
            guards.push(guard(&mut c, child, Some(e13), "KokiriEraFallback", KOKIRI_SWORD)?);
            let start = c.ev("Event4", "switch")?;
            if !params_eq(&c.params(start), &[("GameDataName", s("PlayerStatus.AnotherEraEquipWeapon")), ("Index", i(-1))]) { bail!("Unexpected era weapon check."); }
            let links = c.links_to(start);
            if links.iter().map(|l| l.1).collect::<Vec<_>>() != ["entry"] { bail!("Unexpected era weapon entry."); }
            let clear = c.action("RandoMasterSwordClear_EraStored", "GameDataActor", "EventTriggerSetGameDataString64",
                container(&[("GameDataName", s("PlayerStatus.AnotherEraEquipWeapon")), ("Value", s("")), ("Index", i(-1))]), Some(start))?;
            let own = c.switch_on("RandoMasterSwordOwned_EraStored", "PouchSystemActor", "EventQueryIsExistInPouch", owned(SWORD), Some(start), Some(clear))?;
            let stored = c.switch_on("RandoMasterSwordStored_EraStored", "GameDataActor", "EventQueryIsGameDataString64",
                container(&[("GameDataName", s("PlayerStatus.AnotherEraEquipWeapon")), ("Value", s(SWORD)), ("Index", i(-1))]), Some(own), Some(start))?;
            c.redirect(&links, stored)?;
            guards.push("RandoMasterSwordOwned_EraStored".into());
            let child_own = c.switch_on("RandoMasterSwordOwned_KokiriEraStored", "PouchSystemActor", "EventQueryIsExistInPouch", owned(KOKIRI_SWORD), Some(stored), Some(clear))?;
            let child_stored = c.switch_on("RandoMasterSwordStored_KokiriEraStored", "GameDataActor", "EventQueryIsGameDataString64",
                container(&[("GameDataName", s("PlayerStatus.AnotherEraEquipWeapon")), ("Value", s(KOKIRI_SWORD)), ("Index", i(-1))]), Some(child_own), Some(stored))?;
            c.redirect(&links, child_stored)?;
            guards.push("RandoMasterSwordOwned_KokiriEraStored".into());
        }
        3 => {
            check_action(&c, "Event175", "EventTriggerEquipmentUserRequestCreateStaticEquipment", &static_equip(), Some("Event12"))?;
            let unequip = check_action(&c, "Event165", "EventPlayerUnequip", &[], Some("Event175"))?;
            let e12 = c.find("Event12").ok_or_else(|| anyhow!("Event12"))?;
            guards.push(guard(&mut c, unequip, Some(e12), "AllSage", SWORD)?);
        }
        4 => {
            let equip = check_action(&c, "Event37", "EventTriggerEquipmentUserRequestCreateStaticEquipment", &static_equip(), Some("Event484"))?;
            let e = c.find("Event484").ok_or_else(|| anyhow!("Event484"))?;
            guards.push(guard(&mut c, equip, Some(e), "Arrival", SWORD)?);
        }
        6 => {
            let create = check_action(&c, "Event9", "EventTriggerPlayerRequestCreateDynamicEquipmentNoRelationPouch",
                &[("EquipmentActorName", s(SWORD)), ("DynamicEquipmentState", i(1))], Some("Event14"))?;
            guards.push(guard(&mut c, create, None, "LaterArrival", SWORD)?);
        }
        _ => {
            for (name, resume, label, following) in [("Event33", "Event159", "GanonIntro", "Event66"), ("Event217", "Event30", "GanonExit", "Event30")] {
                let equip = check_action(&c, name, "EventTriggerEquipmentUserRequestCreateStaticEquipment", &static_equip(), Some(following))?;
                let r = c.find(resume).ok_or_else(|| anyhow!("{resume}"))?;
                guards.push(guard(&mut c, equip, Some(r), label, SWORD)?);
            }
        }
    }
    let result = c.write()?;
    let checked = Chart::new(&result)?;
    for g in &guards {
        let e = checked.find(g).ok_or_else(|| anyhow!("Master Sword ownership guard failed serialization."))?;
        let ok = checked.query_name(e).as_deref() == Some("EventQueryIsExistInPouch")
            && matches!(&checked.fc().events[e].data, EventData::Switch { cases, .. } if cases.iter().any(|c| c.0 == 0) && cases.iter().all(|c| c.0 <= 1));
        if !ok { bail!("Master Sword ownership guard failed serialization."); }
    }
    let mut report = json!({"flow": path, "guards": guards, "bypassed": bypassed});
    if let Some(d) = direct_equip { report["direct_equip"] = json!(d); }
    Ok((result, report))
}
