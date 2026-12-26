//! Experimental Master Sword get actor (patching/master_sword_item.py).
use crate::formats::byml::{self, Node};
use crate::game::item_forms::{pack_path, resolve_components, Pack};
use crate::game::item_packs::{dump_root, map};
use crate::patching::item_build::{copy_ref, get, put, Files, NewFiles, ReadRaw};
use anyhow::{anyhow, bail, Result};

pub const MASTER_SWORD_ACTOR: &str = "Item_Rando_MasterSword";
const WEAPON: &str = "Weapon_Sword_Master";
const TEMPLATE: &str = "Item_Sword_Kokiri";
pub const PEDESTAL_PACK: &str = "Pack/Actor/Obj_TimeTemple_MasterSword_A_01.pack.zs";
const PUT_IN_CLIENT: &str = "Attention/ClientParam/TimeTemple_MasterSwordAttention_PutIn.game__attention__ClientParam.bgyml";
const PUT_IN: u64 = 2411603822;
const PULL_OUT: u64 = 1302650721;
// The game refuses « PutIn » to a Link who has no Master Sword. The pedestal gets murmur3("Check"), the plain « look at »
// verb of 73 other prompts, which any Link can use. As in the original game, the prompt only shows in front of the
// pedestal, on the side of the entrance, about 1.5 m away: nothing on the other sides (seen in the game, 23 Dec 2026).
const CHECK: u32 = 3988115166;
// The pedestal only answers the verbs listed here (PullOut, PutIn, PullOut_First). With the verb of the prompt alone
// changed, « Check » showed on the pedestal and nothing happened (seen in the game, 23 Dec 2026).
const ANSWERS: &str = "GameParameter/AttentionActor/Obj_TimeTemple_MasterSwordAttention_A_01.game__attention__AttentionActor.bgyml";
const PUT_IN_ANSWER: &str = "DoActionType2";
/// Name of the pedestal's action in the manifest of a seed (randomizer/repair.rs).
pub const PEDESTAL_ACTION: &str = "Check answered";

fn resource(kind: &str, suffix: &str) -> String { format!("{kind}/{MASTER_SWORD_ACTOR}.{suffix}.bgyml") }
fn animations() -> Node { Node::Arr(vec![map(vec![("ModelProjectName", Node::str("Item_Common_Animation"))])]) }
fn comp<'a>(c: &'a [(String, Node)], k: &str) -> Option<&'a Node> { c.iter().find(|(x, _)| x == k).map(|(_, v)| v) }

fn build_pack(template: &Pack, source: &Pack) -> Result<Vec<u8>> {
    let components = resolve_components(template, TEMPLATE)?;
    let native = resolve_components(source, WEAPON)?;
    let old_actor = format!("Actor/{TEMPLATE}.engine__actor__ActorParam.bgyml");
    let mut document = byml::load(get(template, &old_actor).ok_or_else(|| anyhow!("template"))?)?;
    let cs = |k: &str| comp(&components, k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    if document.root.get("$parent").and_then(|v| v.as_str()) != Some("Work/Actor/Item_EventObject_Base.engine__actor__ActorParam.gyml")
        || !cs("ASInfoRef").contains("Item_GetDemo") || cs("ASRef") != "?AS/Item_Common.root.asb" {
        bail!("Unexpected native sword get template.");
    }
    let mut files: Pack = template.iter().filter(|(p, _)| *p != old_actor).cloned().collect();
    let mut edited = document.root.get("Components").cloned().unwrap_or(Node::Map(vec![]));
    for key in ["ModelInfoRef", "ActorNameRef"] {
        let v = comp(&native, key).cloned().ok_or_else(|| anyhow!("{key}"))?;
        edited.set(key, v.clone());
        if let Some(r) = v.as_str() { copy_ref(source, r, &mut files)?; }
    }
    let animation = resource("Component/AnimationParam", "engine__component__AnimationParam");
    put(&mut files, &animation, dump_root(map(vec![("AnimationResources", animations())])));
    edited.set("AnimationRef", Node::str(&format!("?{animation}")));
    let pouch = resource("Component/PouchContentParam", "game__component__PouchContentParam");
    let pref = cs("PouchContentRef");
    let parent = pack_path(&pref).ok_or_else(|| anyhow!("pouch ref"))?;
    copy_ref(template, &pref, &mut files)?;
    put(&mut files, &pouch, dump_root(map(vec![("$parent", Node::str(&format!("Work/{}.gyml", &parent[..parent.len() - 6]))),
        ("PouchActor", Node::str(&format!("Work/Actor/{WEAPON}.engine__actor__ActorParam.gyml"))),
        ("GetDemoOffsetPos", map(vec![("X", Node::Float(0.0)), ("Y", Node::Float(0.4)), ("Z", Node::Float(0.0))]))])));
    edited.set("PouchContentRef", Node::str(&format!("?{pouch}")));
    let equipment = resource("GameParameter/PlayerEquipmentActor", "game__actor__PlayerEquipmentActor");
    put(&mut files, &equipment, dump_root(map(vec![("Adult", Node::str(&format!("Work/Actor/{WEAPON}.engine__actor__ActorParam.gyml")))])));
    let table = resource("GameParameter/GameParameterTable", "engine__actor__GameParameterTable");
    put(&mut files, &table, dump_root(map(vec![("Components", map(vec![("PlayerEquipmentActor", Node::str(&format!("?{equipment}")))]))])));
    edited.set("GameParameterTableRef", Node::str(&format!("?{table}")));
    document.root.set("Components", edited);
    put(&mut files, &format!("Actor/{MASTER_SWORD_ACTOR}.engine__actor__ActorParam.bgyml"), byml::dump(&document));
    Ok(byml::build_sarc(&files, 8))
}

fn row_id(r: &Node) -> &str { r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("") }
fn pymax(a: &Node, b: &Node) -> Node { if a.as_f64().unwrap_or(0.0) >= b.as_f64().unwrap_or(0.0) { a.clone() } else { b.clone() } }

fn add_rows(table: &str, rows: &mut Vec<Node>) -> Result<()> {
    let find = |id: &str| rows.iter().rposition(|r| row_id(r) == id);
    if find(MASTER_SWORD_ACTOR).is_some() { bail!("Master Sword get actor already present: {table}"); }
    let mut row = rows[find(TEMPLATE).ok_or_else(|| anyhow!("template row"))?].clone();
    row.set("__RowId", Node::str(MASTER_SWORD_ACTOR));
    match table {
        "ActorInfo" => {
            let source = rows[find(WEAPON).ok_or_else(|| anyhow!("weapon row"))?].clone();
            row.set("ActorName", Node::str(WEAPON));
            for key in ["FmdbName", "ModelProjectName", "ModelAabbMax", "ModelAabbMin"] { row.set(key, source.get(key).cloned().ok_or_else(|| anyhow!("{key}"))?); }
            row.set("AnimationResources", animations());
            for key in ["InstanceHeapSize", "PreActorRenderInfoHeapSize"] {
                let v = pymax(row.get(key).ok_or_else(|| anyhow!("{key}"))?, source.get(key).ok_or_else(|| anyhow!("{key}"))?);
                row.set(key, v);
            }
        }
        "PouchActorInfo" => {
            row.remove("ChildEquipment");
            row.set("AdultEquipment", Node::str(&format!("Work/Actor/{WEAPON}.engine__actor__ActorParam.gyml")));
        }
        "GameActorInfo" => {}
        _ => bail!("Unknown Master Sword get table: {table}"),
    }
    rows.push(row);
    rows.sort_by(|a, b| row_id(a).cmp(row_id(b)));
    Ok(())
}

/// The pedestal pack of the game, or of an older seed, with a prompt that an adult Link without his sword can use.
pub fn pedestal_action(raw: &[u8]) -> Result<Vec<u8>> {
    let mut files = byml::sarc(raw)?;
    let mut prompt = byml::load(get(&files, PUT_IN_CLIENT).ok_or_else(|| anyhow!("put-in client"))?)?;
    let mut answers = byml::load(get(&files, ANSWERS).ok_or_else(|| anyhow!("pedestal answers"))?)?;
    let adult = prompt.root.get("CheckList").and_then(|c| c.idx(0)).and_then(|c| c.get("CheckGameData")).cloned().unwrap_or(Node::Map(vec![]));
    let verb = prompt.root.get("ActionType").and_then(|v| v.as_u64()).unwrap_or(0);
    let answer = answers.root.get(PUT_IN_ANSWER).and_then(|v| v.as_u64()).unwrap_or(0);
    if ![PUT_IN, PULL_OUT, CHECK as u64].contains(&verb) || ![PUT_IN, CHECK as u64].contains(&answer)
        || adult.get("GameDataPath").and_then(|v| v.as_str()) != Some("Sequence_IsChildhood")
        || adult.get("IsReverseCondition").and_then(|v| v.as_bool()) != Some(true) {
        bail!("Unexpected Master Sword put-in prompt (already patched?).");
    }
    if verb == CHECK as u64 && answer == CHECK as u64 { return Ok(raw.to_vec()); }
    prompt.root.set("ActionType", Node::U32(CHECK));
    answers.root.set(PUT_IN_ANSWER, Node::U32(CHECK));
    put(&mut files, PUT_IN_CLIENT, byml::dump(&prompt));
    put(&mut files, ANSWERS, byml::dump(&answers));
    Ok(byml::build_sarc(&files, 8))
}

pub fn build_files(read_raw: ReadRaw) -> Result<(Files, NewFiles)> {
    let pack = |a: &str| -> Result<Pack> { byml::sarc(&read_raw(&format!("Pack/Actor/{a}.pack.zs"))?) };
    let mut new = NewFiles::new();
    new.insert(format!("Pack/Actor/{MASTER_SWORD_ACTOR}.pack.zs"), (build_pack(&pack(TEMPLATE)?, &pack(WEAPON)?)?, format!("Pack/Actor/{TEMPLATE}.pack.zs")));
    let mut modified = Files::new();
    modified.insert(PEDESTAL_PACK.into(), pedestal_action(&read_raw(PEDESTAL_PACK)?)?);
    for name in ["ActorInfo", "GameActorInfo", "PouchActorInfo"] {
        let path = format!("RSDB/{name}.Product.111.rstbl.byml.zs");
        let mut document = byml::load(&read_raw(&path)?)?;
        add_rows(name, document.root.as_arr_mut().ok_or_else(|| anyhow!("rows"))?)?;
        modified.insert(path, byml::dump(&document));
    }
    Ok((modified, new))
}

/// A pedestal pack: the verb of its prompt, and the one the pedestal answers.
#[cfg(test)]
pub fn test_pack(verb: u32, answer: u32) -> Vec<u8> {
    let adult = map(vec![("CheckGameData", map(vec![("GameDataPath", Node::str("Sequence_IsChildhood")), ("IsReverseCondition", Node::Bool(true))]))]);
    let root = map(vec![("ActionType", Node::U32(verb)), ("CheckList", Node::Arr(vec![adult]))]);
    let answers = map(vec![("DoActionType1", Node::U32(PULL_OUT as u32)), (PUT_IN_ANSWER, Node::U32(answer)), ("DoActionType3", Node::U32(2742718728))]);
    byml::build_sarc(&[(PUT_IN_CLIENT.to_string(), dump_root(root)), (ANSWERS.to_string(), dump_root(answers))], 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pedestal_answers_its_prompt() {
        // The game itself, a 1.2.0 seed, the two tries of 1.3.0.
        let (put, pull) = (PUT_IN as u32, PULL_OUT as u32);
        for (verb, answer) in [(put, put), (pull, put), (CHECK, put), (CHECK, CHECK)] {
            let fixed = pedestal_action(&test_pack(verb, answer)).unwrap();
            assert_eq!(fixed, test_pack(CHECK, CHECK));
            assert_eq!(pedestal_action(&fixed).unwrap(), fixed);
        }
        // 1.2.0 wrote its « PullOut » as a signed number.
        let mut files = byml::sarc(&test_pack(pull, put)).unwrap();
        let mut prompt = byml::load(get(&files, PUT_IN_CLIENT).unwrap()).unwrap();
        prompt.root.set("ActionType", Node::Int(pull as i32));
        super::put(&mut files, PUT_IN_CLIENT, byml::dump(&prompt));
        assert_eq!(pedestal_action(&byml::build_sarc(&files, 8)).unwrap(), test_pack(CHECK, CHECK));
    }
}
