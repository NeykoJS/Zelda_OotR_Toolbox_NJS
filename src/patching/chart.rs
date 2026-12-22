//! Event flow editing as the story patches do it (story_fixes._Chart, progressive.FlowEditor),
//! quest guards (quest_guard.py), GameData edits (game_defaults.py) and AINB node edits.
use crate::catalog::hashing::murmur3;
use crate::evfl::{CValue, Container, EventData, EventFlow, Flowchart};
use crate::formats::byml::{self, Node};
use crate::patching::flowedit::{container, ensure_actor, gamedata_actor_params, i, s};
use anyhow::{anyhow, bail, Result};
use indexmap::IndexMap;
use serde_json::Value;

pub struct Chart { pub flow: EventFlow }

impl Chart {
    pub fn new(raw: &[u8]) -> Result<Chart> { Ok(Chart { flow: EventFlow::read(raw)? }) }
    pub fn fc(&self) -> &Flowchart { self.flow.chart() }
    pub fn fc_mut(&mut self) -> &mut Flowchart { self.flow.chart_mut() }
    pub fn find(&self, name: &str) -> Option<usize> { crate::patching::flowedit::event(self.fc(), name) }
    pub fn name(&self, e: usize) -> &str { &self.fc().events[e].name }

    /// `_Chart.event(name, kind)`: kind is "action", "switch", "subflow", "join", "fork".
    pub fn ev(&self, name: &str, kind: &str) -> Result<usize> {
        let e = self.find(name).ok_or_else(|| anyhow!("Unexpected event flow: no {name}"))?;
        if self.fc().events[e].kind() != kind { bail!("Unexpected event flow: {name} is not a {kind}"); }
        Ok(e)
    }
    pub fn fresh(&self, name: &str) -> Result<()> {
        if self.find(name).is_some() { bail!("Story fix already applied: {name}"); }
        Ok(())
    }
    pub fn actor(&mut self, name: &str) -> usize { ensure_actor(self.fc_mut(), name, gamedata_actor_params()) }
    pub fn entry(&self, name: &str) -> Option<usize> { crate::patching::flowedit::entry(self.fc(), name) }
    pub fn main(&self, entry: usize) -> Option<usize> { self.fc().entry_points[entry].main_event }
    pub fn set_main(&mut self, entry: usize, target: Option<usize>) { self.fc_mut().entry_points[entry].main_event = target; }

    fn push(&mut self, name: &str, data: EventData) -> usize { self.fc_mut().push_event(name, data) }

    /// `_Chart.switch`: a bool switch (case 0 = true); a None branch is left out.
    pub fn switch_on(&mut self, name: &str, actor: &str, query: &str, params: Container, t: Option<usize>, f: Option<usize>) -> Result<usize> {
        self.fresh(name)?;
        self.switch_raw(name, actor, query, Some(params), t, f)
    }
    pub fn switch(&mut self, name: &str, query: &str, params: Container, t: Option<usize>, f: Option<usize>) -> Result<usize> {
        self.switch_on(name, "GameDataActor", query, params, t, f)
    }
    /// FlowEditor.switch (no fresh check).
    pub fn switch_raw(&mut self, name: &str, actor: &str, query: &str, params: Option<Container>, t: Option<usize>, f: Option<usize>) -> Result<usize> {
        let a = self.actor(actor);
        let q = self.fc_mut().ensure_query(a, query);
        let cases: Vec<(u32, usize)> = [(0u32, t), (1u32, f)].into_iter().filter_map(|(k, v)| v.map(|v| (k, v))).collect();
        Ok(self.push(name, EventData::Switch { actor: a, query: q, params, cases }))
    }
    pub fn action(&mut self, name: &str, actor: &str, act: &str, params: Container, following: Option<usize>) -> Result<usize> {
        self.fresh(name)?;
        self.action_raw(name, actor, act, Some(params), following)
    }
    pub fn action_raw(&mut self, name: &str, actor: &str, act: &str, params: Option<Container>, following: Option<usize>) -> Result<usize> {
        let a = self.actor(actor);
        let x = self.fc_mut().ensure_action(a, act);
        Ok(self.push(name, EventData::Action { nxt: following, actor: a, action: x, params }))
    }
    pub fn set_bool(&mut self, name: &str, flag: &str, value: bool, following: Option<usize>) -> Result<usize> {
        self.action(name, "GameDataActor", "EventTriggerSetGameDataBool",
            container(&[("GameDataName", s(flag)), ("Value", CValue::Bool(value)), ("Index", i(-1))]), following)
    }
    /// FlowEditor.subflow (params None: no parameters).
    pub fn subflow(&mut self, name: &str, flowchart: &str, entry: &str, params: Option<Container>, nxt: Option<usize>) -> usize {
        self.push(name, EventData::SubFlow { nxt, params, res_flowchart_name: flowchart.to_string(), entry_point_name: entry.to_string() })
    }
    pub fn nxt(&self, e: usize) -> Option<usize> { self.fc().events[e].nxt() }
    pub fn set_nxt(&mut self, e: usize, target: Option<usize>) -> Result<()> {
        if !self.fc_mut().events[e].set_nxt(target) { bail!("Event without next: {}", self.name(e)); }
        Ok(())
    }
    pub fn case(&self, e: usize, key: u32) -> Option<usize> { self.fc().events[e].case(key) }
    /// Python `cases[key] = target`: replaced in place, else appended.
    pub fn set_case(&mut self, e: usize, key: u32, target: usize) -> Result<()> {
        let cases = self.fc_mut().events[e].cases_mut().ok_or_else(|| anyhow!("Event without cases"))?;
        if let Some(c) = cases.iter_mut().find(|(k, _)| *k == key) { c.1 = target; } else { cases.push((key, target)); }
        Ok(())
    }
    pub fn del_case(&mut self, e: usize, key: u32) -> Result<()> {
        let cases = self.fc_mut().events[e].cases_mut().ok_or_else(|| anyhow!("Event without cases"))?;
        cases.retain(|(k, _)| *k != key);
        Ok(())
    }
    pub fn params(&self, e: usize) -> Container { self.fc().events[e].params().cloned().unwrap_or_default() }
    pub fn param_str(&self, e: usize, key: &str) -> Option<String> {
        match self.fc().events[e].params().and_then(|p| p.get(key)) { Some(CValue::Str(v)) | Some(CValue::Argument(v)) => Some(v.clone()), _ => None }
    }
    pub fn set_params(&mut self, e: usize, params: Container) -> Result<()> {
        match self.fc_mut().events[e].params_mut() { Some(p) => { *p = Some(params); Ok(()) } None => bail!("Event without parameters") }
    }
    pub fn set_param(&mut self, e: usize, key: &str, v: CValue) -> Result<()> { crate::patching::flowedit::set_param(self.fc_mut(), e, key, v) }
    pub fn action_name(&self, e: usize) -> Option<String> { self.fc().action_name(e).map(|(_, _, a)| a.to_string()) }
    pub fn actor_name(&self, e: usize) -> Option<String> {
        match &self.fc().events[e].data { EventData::Action { actor, .. } | EventData::Switch { actor, .. } => Some(self.fc().actors[*actor].name.clone()), _ => None }
    }
    pub fn query_name(&self, e: usize) -> Option<String> { self.fc().query_name(e).map(|(_, _, q)| q.to_string()) }
    /// Point a switch at another query of its actor (holder appended when absent).
    pub fn set_query(&mut self, e: usize, query: &str) -> Result<()> {
        let actor = match &self.fc().events[e].data { EventData::Switch { actor, .. } => *actor, _ => bail!("not a switch") };
        let q = self.fc_mut().ensure_query(actor, query);
        if let EventData::Switch { query, .. } = &mut self.fc_mut().events[e].data { *query = q; }
        Ok(())
    }
    pub fn subflow_of(&self, e: usize) -> Option<(String, String)> {
        crate::patching::flowedit::subflow_of(self.fc(), e).map(|(a, b)| (a.to_string(), b.to_string()))
    }
    pub fn links_to(&self, target: usize) -> Vec<(usize, &'static str, i64)> { self.fc().links_to(target) }
    /// Redirect each link (from `links_to`) to `to`.
    pub fn redirect(&mut self, links: &[(usize, &'static str, i64)], to: usize) -> Result<()> {
        for (owner, kind, key) in links {
            match *kind {
                "nxt" => self.set_nxt(*owner, Some(to))?,
                "case" => self.set_case(*owner, *key as u32, to)?,
                "entry" => self.set_main(*owner, Some(to)),
                "fork" => if let EventData::Fork { forks, .. } = &mut self.fc_mut().events[*owner].data { forks[*key as usize] = to; },
                _ => bail!("link kind"),
            }
        }
        Ok(())
    }
    /// quest_guard._relink: every link to `target` (but from `replacement`) now goes to `replacement`.
    pub fn relink(&mut self, target: usize, replacement: usize) -> usize {
        let mut count = 0;
        let fc = self.fc_mut();
        for (idx, e) in fc.events.iter_mut().enumerate() {
            if idx == replacement { continue; }
            match &mut e.data {
                EventData::Action { nxt, .. } | EventData::Join { nxt } | EventData::SubFlow { nxt, .. } => {
                    if *nxt == Some(target) { *nxt = Some(replacement); count += 1; }
                }
                _ => {}
            }
            if let Some(cases) = e.cases_mut() { for c in cases.iter_mut() { if c.1 == target { c.1 = replacement; count += 1; } } }
            if let EventData::Fork { forks, .. } = &mut e.data { for f in forks.iter_mut() { if *f == target { *f = replacement; count += 1; } } }
        }
        for ep in fc.entry_points.iter_mut() { if ep.main_event == Some(target) { ep.main_event = Some(replacement); count += 1; } }
        count
    }
    pub fn write(&self) -> Result<Vec<u8>> { self.flow.write() }
}

/// Python dict equality of an event's parameters with `want`.
pub fn params_eq(p: &Container, want: &[(&str, CValue)]) -> bool {
    p.data.len() == want.len() && want.iter().all(|(k, v)| p.get(k) == Some(v))
}

// ---------------------------------------------------------------- quest_guard.py
pub const CHALLENGES: &str = "RSDB/Challenge.Product.111.rstbl.byml.zs";
pub const STEP_ACTION: &str = "EventExecuteProgressChallengeStep";
pub const PROGRESS_UI: &str = "EventTriggerShowChallengeProgressUI";
pub const QUEST_PREFIX: &str = "RandoQuestFloor_";
pub type Steps = IndexMap<String, Vec<String>>;

pub fn challenge_steps(rsdb_raw: &[u8]) -> Result<Steps> {
    let root = byml::load(rsdb_raw)?.root;
    let mut out = Steps::new();
    for row in root.as_arr().ok_or_else(|| anyhow!("Challenge table"))? {
        let id = row.get("__RowId").and_then(|v| v.as_str()).unwrap_or("");
        let name = id.rsplit('/').next().unwrap_or("").split('.').next().unwrap_or("").to_string();
        let steps = row.get("Steps").and_then(|v| v.as_arr()).map(|a| a.iter().map(|s| s.get("Name").and_then(|n| n.as_str()).unwrap_or("").to_string()).collect()).unwrap_or_default();
        out.insert(name, steps);
    }
    Ok(out)
}
pub fn after_expression(challenge: &str, step: &str) -> String { format!("{challenge}_IsAfter_{step}_Exp") }
pub fn floor_expression(steps: &Steps, challenge: &str, floor: &str) -> Result<String> {
    let order = steps.get(challenge).ok_or_else(|| anyhow!("Unknown challenge: {challenge}"))?;
    let index = order.iter().position(|x| x == floor).ok_or_else(|| anyhow!("{challenge} has no step {floor}"))?;
    if index == 0 { bail!("{floor} is the first step of {challenge}: nothing to guard"); }
    Ok(after_expression(challenge, &order[index - 1]))
}

fn requests(c: &Chart, challenge: &str) -> Vec<usize> {
    (0..c.fc().events.len()).filter(|&e| c.action_name(e).as_deref() == Some(STEP_ACTION)
        && c.param_str(e, "ChallengeName").as_deref() == Some(challenge)).collect()
}
/// [(event name, step name)] of the step requests of `challenge`.
pub fn step_requests(raw: &[u8], challenge: &str) -> Result<Vec<(String, String)>> {
    let c = Chart::new(raw)?;
    Ok(requests(&c, challenge).into_iter().map(|e| (c.name(e).to_string(), c.param_str(e, "StepName").unwrap_or_default())).collect())
}

pub type Guarded = Vec<(String, String, Option<String>)>;

pub fn guard_requests(raw: &[u8], challenge: &str, steps: &Steps, wanted: &[&str], expression: &str, skip_when: bool, prefix: &str) -> Result<(Vec<u8>, Guarded)> {
    let order = steps.get(challenge).filter(|o| !o.is_empty()).ok_or_else(|| anyhow!("Unknown challenge: {challenge}"))?;
    for w in wanted { if *w != "Complete" && !order.iter().any(|x| x == w) { bail!("{challenge} has no step {w}"); } }
    let mut c = Chart::new(raw)?;
    if c.fc().events.iter().any(|e| e.name.starts_with(prefix)) { bail!("Quest guard already applied: {prefix}"); }
    let targets: Vec<usize> = requests(&c, challenge).into_iter()
        .filter(|&e| c.param_str(e, "StepName").map(|s| wanted.contains(&s.as_str())).unwrap_or(false)).collect();
    if targets.is_empty() { return Ok((raw.to_vec(), vec![])); }
    let mut planned = Vec::new();
    for &step in &targets {
        let mut resume = c.nxt(step);
        if let Some(r) = resume { if c.action_name(r).as_deref() == Some(PROGRESS_UI) { resume = c.nxt(r); } }
        planned.push((step, resume));
    }
    let mut guarded = Vec::new();
    for (index, (step, resume)) in planned.iter().enumerate() {
        let (t, f) = if skip_when { (*resume, Some(*step)) } else { (Some(*step), *resume) };
        let guard = c.switch(&format!("{prefix}{index}"), "EventQueryIsGameDataBoolExp", container(&[("GameDataName", s(expression))]), t, f)?;
        if c.relink(*step, guard) == 0 {
            c.fc_mut().events.pop();
        } else {
            guarded.push((c.name(*step).to_string(), c.param_str(*step, "StepName").unwrap_or_default(), resume.map(|r| c.name(r).to_string())));
        }
    }
    Ok((c.write()?, guarded))
}

pub fn guard_regressions(raw: &[u8], challenge: &str, steps: &Steps, floor: &str, prefix: &str) -> Result<(Vec<u8>, Guarded)> {
    let expression = floor_expression(steps, challenge, floor)?;
    let order = &steps[challenge];
    let idx = order.iter().position(|x| x == floor).unwrap();
    let wanted: Vec<&str> = order[..idx].iter().map(|s| s.as_str()).collect();
    guard_requests(raw, challenge, steps, &wanted, &expression, true, prefix)
}

// ---------------------------------------------------------------- GameData
pub fn node_u64(n: &Node) -> Option<u64> { n.as_u64() }
fn data_mut(doc: &mut byml::Document) -> Result<&mut Node> { doc.root.get_mut("Data").ok_or_else(|| anyhow!("GameData without Data")) }
pub fn hashes(doc: &byml::Document, kind: &str) -> std::collections::HashSet<u64> {
    doc.root.get("Data").and_then(|d| d.get(kind)).and_then(|a| a.as_arr())
        .map(|a| a.iter().filter_map(|e| e.get("Hash").and_then(node_u64)).collect()).unwrap_or_default()
}
pub fn all_hashes(doc: &byml::Document) -> std::collections::HashSet<u64> {
    let mut out = std::collections::HashSet::new();
    if let Some(m) = doc.root.get("Data").and_then(|d| d.as_map()) {
        for (_, a) in m { for e in a.as_arr().map(|a| a.as_slice()).unwrap_or(&[]) { if let Some(h) = e.get("Hash").and_then(node_u64) { out.insert(h); } } }
    }
    out
}
pub fn program_node(program: &[Vec<u64>]) -> Node {
    Node::Arr(program.iter().map(|step| Node::Arr(step.iter().map(|v| Node::U64(*v)).collect())).collect())
}
pub fn program_of(entry: &Node) -> Vec<Vec<u64>> {
    entry.get("Values").and_then(|v| v.as_arr()).map(|a| a.iter().map(|s| s.as_arr().map(|x| x.iter().filter_map(node_u64).collect()).unwrap_or_default()).collect()).unwrap_or_default()
}
/// Append a new BoolExp entry.
pub fn add_bool_exp(doc: &mut byml::Document, name: &str, program: &[Vec<u64>]) -> Result<()> {
    let entry = Node::Map(vec![("Hash".into(), Node::U32(murmur3(name))), ("ResetTypeValue".into(), Node::Int(0)),
        ("SaveFileIndex".into(), Node::Int(-1)), ("Values".into(), program_node(program))]);
    data_mut(doc)?.get_mut("BoolExp").and_then(|a| a.as_arr_mut()).ok_or_else(|| anyhow!("BoolExp"))?.push(entry);
    Ok(())
}
/// The BoolExp entry `name` (exactly one), mutable.
pub fn bool_exp_mut<'a>(doc: &'a mut byml::Document, name: &str) -> Result<&'a mut Node> {
    let h = murmur3(name) as u64;
    data_mut(doc)?.get_mut("BoolExp").and_then(|a| a.as_arr_mut()).ok_or_else(|| anyhow!("BoolExp"))?
        .iter_mut().find(|e| e.get("Hash").and_then(node_u64) == Some(h)).ok_or_else(|| anyhow!("No BoolExp {name}"))
}
pub fn set_program(doc: &mut byml::Document, name: &str, vanilla: Option<&[Vec<u64>]>, program: &[Vec<u64>]) -> Result<()> {
    let e = bool_exp_mut(doc, name)?;
    if let Some(v) = vanilla { if program_of(e) != v { bail!("Unexpected GameData expression (already patched?): {name}"); } }
    e.set("Values", program_node(program));
    Ok(())
}
pub fn m(name: &str) -> u64 { murmur3(name) as u64 }

/// A new-game default (game_defaults.py): Bool, Int or Enum value name.
#[derive(Clone, Debug, PartialEq)]
pub enum Default { Bool(bool), Int(i64), Enum(String) }

/// game_defaults.set_new_game_defaults (values written in name order).
pub fn set_new_game_defaults(raw: &[u8], values: &[(String, Default)]) -> Result<Vec<u8>> {
    if values.is_empty() { return Ok(raw.to_vec()); }
    let mut doc = byml::load(raw)?;
    let mut sorted: Vec<&(String, Default)> = values.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, value) in sorted {
        let kind = match value { Default::Bool(_) => "Bool", Default::Int(_) => "Int", Default::Enum(_) => "Enum" };
        let h = m(name);
        let entry = data_mut(&mut doc)?.get_mut(kind).and_then(|a| a.as_arr_mut()).ok_or_else(|| anyhow!("GameData {kind}"))?
            .iter_mut().find(|e| e.get("Hash").and_then(node_u64) == Some(h)).ok_or_else(|| anyhow!("No {kind} GameData entry named {name}"))?;
        if entry.get("SaveFileIndex").and_then(|v| v.as_i64()) != Some(0) { bail!("{name} is not saved"); }
        if entry.get("ResetTypeValue").and_then(|v| v.as_i64()) != Some(8) { bail!("{name} is reset by the game"); }
        let node = match value {
            Default::Bool(b) => Node::Bool(*b),
            Default::Int(v) => Node::Int(i32::try_from(*v).map_err(|_| anyhow!("{name}: {v} does not fit"))?),
            Default::Enum(v) => {
                let ok = entry.get("RawValues").and_then(|r| r.as_arr()).map(|r| r.iter().any(|x| x.as_str() == Some(v))).unwrap_or(false);
                if !ok { bail!("{name} has no value {v}"); }
                Node::U32(murmur3(v))
            }
        };
        entry.set("DefaultValue", node);
    }
    Ok(byml::dump(&doc))
}

// ---------------------------------------------------------------- AINB
/// story_fixes.edit_ainb_module without its re-read check: `edit(nodes)` on the dict form.
pub fn edit_ainb(raw: &[u8], edit: impl FnOnce(&mut Vec<Value>) -> Result<()>) -> Result<Vec<u8>> {
    let mut doc = crate::ainb::load_dict(raw)?;
    edit(doc.get_mut("Nodes").and_then(|n| n.as_array_mut()).ok_or_else(|| anyhow!("AINB without nodes"))?)?;
    crate::ainb::dict_to_binary(&doc)
}
/// The whole document form, for edits that also touch modules.
pub fn edit_ainb_doc(raw: &[u8], edit: impl FnOnce(&mut Value) -> Result<()>) -> Result<Vec<u8>> {
    let mut doc = crate::ainb::load_dict(raw)?;
    edit(&mut doc)?;
    crate::ainb::dict_to_binary(&doc)
}
/// The single Bool input `name` of a node.
pub fn bool_input<'a>(node: &'a mut Value, name: &str) -> Result<&'a mut Value> {
    node["Parameters"]["Inputs"]["Bool"].as_array_mut().and_then(|a| a.iter_mut().find(|p| p["Name"] == name))
        .ok_or_else(|| anyhow!("no input {name}"))
}
/// [(node, input name, output index)] of every input reading node `index` (story_fixes._links_to).
pub fn ainb_links_to(nodes: &[Value], index: i64) -> Vec<(i64, String, i64)> {
    let mut found = Vec::new();
    for node in nodes {
        if let Some(inputs) = node.get("Parameters").and_then(|p| p.get("Inputs")).and_then(|i| i.as_object()) {
            for (_, entries) in inputs {
                for entry in entries.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                    let sources: Vec<&Value> = match entry.get("Sources").and_then(|s| s.as_array()) { Some(a) if !a.is_empty() => a.iter().collect(), _ => vec![entry] };
                    for src in sources {
                        if src.get("Node Index").and_then(|v| v.as_i64()) == Some(index) {
                            found.push((node["Node Index"].as_i64().unwrap_or(-1), entry["Name"].as_str().unwrap_or("").to_string(), src.get("Output Index").and_then(|v| v.as_i64()).unwrap_or(-1)));
                        }
                    }
                }
            }
        }
    }
    found
}

/// quest_guard.check_expressions: every BoolExp name exists in the GameData list.
pub fn check_expressions(gamedata_raw: &[u8], names: &[&str]) -> Result<()> {
    let known = hashes(&byml::load(gamedata_raw)?, "BoolExp");
    let mut missing: Vec<&str> = names.iter().copied().filter(|n| !known.contains(&m(n))).collect();
    missing.sort();
    if !missing.is_empty() { bail!("Unknown GameData expressions: {}", missing.join(", ")); }
    Ok(())
}
