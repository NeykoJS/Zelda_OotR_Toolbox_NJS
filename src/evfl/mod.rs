//! BFEVFL event flows (port of the `evfl` 1.3 Python library, flowcharts only) and the
//! helpers of formats/evfl_tools.py. Events, actors and entry points refer to each other
//! by index; a written file is byte-identical to the Python library's output.
use anyhow::{bail, Result};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

pub const V3: u16 = 0x0300;
pub const V4: u16 = 0x0400;
const NONE: u16 = 0xFFFF;

#[derive(Clone, Debug, PartialEq)]
pub enum CValue {
    Int(i32), Bool(bool), Float(f32), Str(String), Argument(String),
    ActorId(String, String), CustomKey(String, String),
    IntArr(Vec<i32>), BoolArr(Vec<bool>), FloatArr(Vec<f32>), StrArr(Vec<String>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Container { pub data: Vec<(String, CValue)> }

impl Container {
    pub fn get(&self, k: &str) -> Option<&CValue> { self.data.iter().find(|(x, _)| x == k).map(|(_, v)| v) }
    pub fn get_mut(&mut self, k: &str) -> Option<&mut CValue> { self.data.iter_mut().find(|(x, _)| x == k).map(|(_, v)| v) }
    pub fn set(&mut self, k: &str, v: CValue) {
        if let Some(s) = self.data.iter_mut().find(|(x, _)| x == k) { s.1 = v; } else { self.data.push((k.to_string(), v)); }
    }
    pub fn remove(&mut self, k: &str) -> Option<CValue> { self.data.iter().position(|(x, _)| x == k).map(|i| self.data.remove(i).1) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum VarType { Int, Bool, Float, IntArray, FloatArray }
#[derive(Clone, Debug, PartialEq)]
pub enum VarValue { Int(i32), Bool(bool), Float(f32), IntArr(Vec<i32>), FloatArr(Vec<f32>) }

#[derive(Clone, Debug)]
pub struct Actor {
    pub name: String, pub sub_name: String, pub argument_name: String,
    pub argument_entry_point: Option<usize>,
    pub actions: Vec<String>, pub queries: Vec<String>,
    pub params: Option<Container>, pub concurrent_clips: u16,
}

#[derive(Clone, Debug)]
pub enum EventData {
    Action { nxt: Option<usize>, actor: usize, action: usize, params: Option<Container> },
    Switch { actor: usize, query: usize, params: Option<Container>, cases: Vec<(u32, usize)> },
    Fork { join: usize, forks: Vec<usize> },
    Join { nxt: Option<usize> },
    SubFlow { nxt: Option<usize>, params: Option<Container>, res_flowchart_name: String, entry_point_name: String },
    SubFlowSwitch { params: Option<Container>, cases: Vec<(u32, usize)>, res_flowchart_name: String, entry_point_name: String },
    Return { value: u32 },
}

#[derive(Clone, Debug)]
pub struct Event { pub name: String, pub data: EventData }

impl Event {
    pub fn params(&self) -> Option<&Container> {
        match &self.data {
            EventData::Action { params, .. } | EventData::Switch { params, .. } | EventData::SubFlow { params, .. } | EventData::SubFlowSwitch { params, .. } => params.as_ref(),
            _ => None,
        }
    }
    pub fn params_mut(&mut self) -> Option<&mut Option<Container>> {
        match &mut self.data {
            EventData::Action { params, .. } | EventData::Switch { params, .. } | EventData::SubFlow { params, .. } | EventData::SubFlowSwitch { params, .. } => Some(params),
            _ => None,
        }
    }
    pub fn nxt(&self) -> Option<usize> {
        match &self.data { EventData::Action { nxt, .. } | EventData::Join { nxt } | EventData::SubFlow { nxt, .. } => *nxt, _ => None }
    }
    pub fn set_nxt(&mut self, v: Option<usize>) -> bool {
        match &mut self.data { EventData::Action { nxt, .. } | EventData::Join { nxt } | EventData::SubFlow { nxt, .. } => { *nxt = v; true } _ => false }
    }
    pub fn cases(&self) -> Option<&Vec<(u32, usize)>> {
        match &self.data { EventData::Switch { cases, .. } | EventData::SubFlowSwitch { cases, .. } => Some(cases), _ => None }
    }
    pub fn cases_mut(&mut self) -> Option<&mut Vec<(u32, usize)>> {
        match &mut self.data { EventData::Switch { cases, .. } | EventData::SubFlowSwitch { cases, .. } => Some(cases), _ => None }
    }
    pub fn case(&self, key: u32) -> Option<usize> { self.cases().and_then(|c| c.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)) }
    pub fn kind(&self) -> &'static str {
        match self.data { EventData::Action { .. } => "action", EventData::Switch { .. } => "switch", EventData::Fork { .. } => "fork",
            EventData::Join { .. } => "join", EventData::SubFlow { .. } => "subflow", EventData::SubFlowSwitch { .. } => "subflowswitch", EventData::Return { .. } => "return" }
    }
}

#[derive(Clone, Debug)]
pub struct EntryPoint {
    pub name: String,
    pub main_event: Option<usize>,
    pub variable_defs: Vec<(String, VarType, VarValue)>,
    pub sub_flow_event_indices: Vec<u16>,
}

#[derive(Clone, Debug, Default)]
pub struct Flowchart { pub name: String, pub actors: Vec<Actor>, pub events: Vec<Event>, pub entry_points: Vec<EntryPoint> }

#[derive(Clone, Debug)]
pub struct EventFlow { pub name: String, pub version: u16, pub flowchart: Option<Flowchart>, pub has_timeline: bool }

// ------------------------------------------------------------------ reading

struct R<'a> { d: &'a [u8], pos: usize, version: u16 }
impl<'a> R<'a> {
    fn u8(&mut self) -> u8 { let v = self.d[self.pos]; self.pos += 1; v }
    fn u16(&mut self) -> u16 { let v = u16::from_le_bytes([self.d[self.pos], self.d[self.pos + 1]]); self.pos += 2; v }
    fn u32(&mut self) -> u32 { let v = u32::from_le_bytes(self.d[self.pos..self.pos + 4].try_into().unwrap()); self.pos += 4; v }
    fn s32(&mut self) -> i32 { self.u32() as i32 }
    fn f32(&mut self) -> f32 { f32::from_bits(self.u32()) }
    fn u64(&mut self) -> u64 { let v = u64::from_le_bytes(self.d[self.pos..self.pos + 8].try_into().unwrap()); self.pos += 8; v }
    fn skip(&mut self, n: usize) { self.pos += n; }
    fn align(&mut self, a: usize) { self.pos = (self.pos + a - 1) & !(a - 1); }
    fn pascal(&self, off: usize) -> String {
        let n = u16::from_le_bytes([self.d[off], self.d[off + 1]]) as usize;
        String::from_utf8_lossy(&self.d[off + 2..off + 2 + n]).into_owned()
    }
    fn string_ref(&mut self) -> String { let p = self.u64() as usize; if p == 0 { String::new() } else { self.pascal(p) } }
    fn at<T>(&mut self, off: usize, f: impl FnOnce(&mut R<'a>) -> Result<T>) -> Result<T> {
        let saved = self.pos;
        self.pos = off;
        let r = f(self);
        self.pos = saved;
        r
    }
    fn ptr<T>(&mut self, f: impl FnOnce(&mut R<'a>) -> Result<T>) -> Result<Option<T>> {
        let p = self.u64() as usize;
        if p == 0 { return Ok(None); }
        self.at(p, f).map(Some)
    }
}

fn read_dic(r: &mut R) -> Result<Vec<String>> {
    let _magic = r.u32();
    let n = r.u32();
    r.skip(4 + 2 + 2 + 8);
    let mut items = Vec::new();
    for _ in 0..n {
        r.skip(4 + 2 + 2);
        let s = r.string_ref();
        if s.is_empty() { bail!("Invalid entry name"); }
        items.push(s);
    }
    Ok(items)
}

fn read_container(r: &mut R) -> Result<Container> {
    if r.u8() != 1 { bail!("Invalid data type (expected kContainer)"); }
    r.skip(1);
    let _n = r.u16();
    let _x4 = r.u32();
    let dic = match r.ptr(read_dic)? { Some(d) => d, None => bail!("container without DIC") };
    let mut c = Container::default();
    for name in dic {
        let off = r.u64() as usize;
        let v = r.at(off, read_item)?;
        c.set(&name, v);
    }
    Ok(c)
}

fn read_item(r: &mut R) -> Result<CValue> {
    let t = r.u8();
    r.skip(1);
    let n = r.u16() as usize;
    let _x4 = r.u32();
    let _dic = r.u64();
    Ok(match t {
        2 => CValue::Int(r.s32()),
        7 => CValue::IntArr((0..n).map(|_| r.s32()).collect()),
        3 => CValue::Bool(r.s32() != 0),
        8 => CValue::BoolArr((0..n).map(|_| r.s32() != 0).collect()),
        4 => CValue::Float(r.f32()),
        9 => CValue::FloatArr((0..n).map(|_| r.f32()).collect()),
        5 => CValue::Str(r.string_ref()),
        10 => CValue::StrArr((0..n).map(|_| r.string_ref()).collect()),
        0 => CValue::Argument(r.string_ref()),
        12 => { let a = r.string_ref(); let b = r.string_ref(); CValue::ActorId(a, b) }
        13 => { if r.version < V4 { bail!("CustomKey requires version 0x0400"); } let a = r.string_ref(); let b = r.string_ref(); CValue::CustomKey(a, b) }
        1 => bail!("Unexpected container"),
        _ => bail!("Unknown data type: {t}"),
    })
}

fn read_cases(r: &mut R, off: usize, n: usize) -> Result<Vec<(u32, usize)>> {
    r.at(off, |r| {
        let mut cases: Vec<(u32, usize)> = Vec::new();
        for _ in 0..n {
            let v = r.u32();
            let e = r.u16() as usize;
            if let Some(s) = cases.iter_mut().find(|(k, _)| *k == v) { s.1 = e; } else { cases.push((v, e)); }
            r.align(8);
        }
        Ok(cases)
    })
}

fn opt(i: u16) -> Option<usize> { if i == NONE { None } else { Some(i as usize) } }

fn read_event(r: &mut R) -> Result<Event> {
    let start = r.pos;
    let name = r.string_ref();
    let t = r.u8();
    if (t == 5 || t == 6) && r.version < V4 { bail!("event type {t} requires version 0x0400"); }
    r.skip(1);
    let data = match t {
        0 => {
            let nxt = opt(r.u16()); let actor = r.u16() as usize; let action = r.u16() as usize;
            let params = r.ptr(read_container)?; r.u64(); r.u64();
            EventData::Action { nxt, actor, action, params }
        }
        1 => {
            let n = r.u16() as usize; let actor = r.u16() as usize; let query = r.u16() as usize;
            let params = r.ptr(read_container)?;
            let co = r.u64() as usize;
            let cases = read_cases(r, co, n)?;
            r.u64();
            EventData::Switch { actor, query, params, cases }
        }
        2 => {
            let n = r.u16() as usize; let join = r.u16() as usize; let _u = r.u16();
            let fo = r.u64() as usize;
            if n == 0 || fo == 0 { bail!("Fork event should have forks"); }
            let forks = r.at(fo, |r| Ok((0..n).map(|_| r.u16() as usize).collect()))?;
            r.u64(); r.u64();
            EventData::Fork { join, forks }
        }
        3 => { let nxt = opt(r.u16()); r.u16(); r.u16(); r.u64(); r.u64(); r.u64(); EventData::Join { nxt } }
        4 => {
            let nxt = opt(r.u16()); r.u16(); r.u16();
            let params = r.ptr(read_container)?;
            let res = r.string_ref(); let ep = r.string_ref();
            EventData::SubFlow { nxt, params, res_flowchart_name: res, entry_point_name: ep }
        }
        5 => {
            let n = r.u16() as usize; r.u16(); r.u16();
            let params = r.ptr(read_container)?;
            let co = r.u64() as usize;
            let cases = read_cases(r, co, n)?;
            let res = r.string_ref(); let ep = r.string_ref();
            EventData::SubFlowSwitch { params, cases, res_flowchart_name: res, entry_point_name: ep }
        }
        6 => { r.u16(); let value = r.u32(); r.skip(0x18); EventData::Return { value } }
        _ => bail!("Unknown event type: {t}"),
    };
    r.pos = start + if r.version >= V4 { 0x30 } else { 0x28 };
    Ok(Event { name, data })
}

fn read_actor(r: &mut R) -> Result<Actor> {
    let name = r.string_ref();
    let sub_name = r.string_ref();
    let argument_name = r.string_ref();
    let ao = r.u64() as usize;
    let qo = r.u64() as usize;
    let params = r.ptr(read_container)?;
    let na = r.u16() as usize;
    let nq = r.u16() as usize;
    let aep = opt(r.u16());
    let concurrent_clips = r.u16();
    let actions = r.at(ao, |r| Ok((0..na).map(|_| r.string_ref()).collect()))?;
    let queries = r.at(qo, |r| Ok((0..nq).map(|_| r.string_ref()).collect()))?;
    Ok(Actor { name, sub_name, argument_name, argument_entry_point: aep, actions, queries, params, concurrent_clips })
}

fn read_var(r: &mut R) -> Result<(VarType, VarValue)> {
    let value_offset = r.pos;
    r.skip(8);
    let num = r.u16() as usize;
    let t = r.u8();
    r.skip(5);
    let end = r.pos;
    r.pos = value_offset;
    let out = match t {
        4 => (VarType::Float, VarValue::Float(r.f32())),
        3 => (VarType::Bool, VarValue::Bool(r.s32() != 0)),
        2 => (VarType::Int, VarValue::Int(r.s32())),
        7 | 9 => {
            let p = r.u64() as usize;
            r.at(p, |r| Ok(if t == 7 { (VarType::IntArray, VarValue::IntArr((0..num).map(|_| r.s32()).collect())) } else { (VarType::FloatArray, VarValue::FloatArr((0..num).map(|_| r.f32()).collect())) }))?
        }
        _ => bail!("Unsupported variable type: {t}"),
    };
    r.pos = end;
    Ok(out)
}

fn read_entry_point(r: &mut R, name: String) -> Result<EntryPoint> {
    let sfo = r.u64() as usize;
    let names = r.ptr(read_dic)?;
    let vdo = r.u64() as usize;
    let nsf = r.u16() as usize;
    let nvd = r.u16() as usize;
    let main = opt(r.u16());
    let _x1e = r.u16();
    let mut ep = EntryPoint { name, main_event: main, variable_defs: vec![], sub_flow_event_indices: vec![] };
    if nsf > 0 { ep.sub_flow_event_indices = r.at(sfo, |r| Ok((0..nsf).map(|_| r.u16()).collect()))?; }
    if nvd > 0 {
        let names = names.unwrap_or_default();
        ep.variable_defs = r.at(vdo, |r| { let mut v = Vec::new(); for n in names { let (t, x) = read_var(r)?; v.push((n, t, x)); } Ok(v) })?;
    }
    Ok(ep)
}

fn read_flowchart(r: &mut R) -> Result<Flowchart> {
    let _magic = r.u32();
    let _spo = r.u32();
    r.u32(); r.u32();
    let na = r.u16() as usize; let _nac = r.u16(); let _nq = r.u16(); let ne = r.u16() as usize; let nep = r.u16() as usize;
    r.u16(); r.u16(); r.u16();
    let name = r.string_ref();
    let actors = { let p = r.u64() as usize; if p == 0 || na == 0 { vec![] } else { r.at(p, |r| { let mut v = Vec::new(); for _ in 0..na { v.push(read_actor(r)?); } Ok(v) })? } };
    let events = { let p = r.u64() as usize; if p == 0 || ne == 0 { vec![] } else { r.at(p, |r| { let mut v = Vec::new(); for _ in 0..ne { v.push(read_event(r)?); } Ok(v) })? } };
    let dic = match r.ptr(read_dic)? { Some(d) => d, None => bail!("flowchart without entry point DIC") };
    if dic.len() != nep { bail!("entry point count mismatch"); }
    let p = r.u64() as usize;
    let entry_points = r.at(p, |r| { let mut v = Vec::new(); for n in dic { v.push(read_entry_point(r, n)?); } Ok(v) })?;
    Ok(Flowchart { name, actors, events, entry_points })
}

impl EventFlow {
    pub fn read(data: &[u8]) -> Result<EventFlow> {
        if data.len() < 0x48 || &data[..8] != b"BFEVFL\x00\x00" { bail!("Wrong magic (expected BFEVFL)"); }
        let mut r = R { d: data, pos: 8, version: V3 };
        let version = r.u16();
        if version != V3 && version != V4 { bail!("Unsupported version: 0x{version:x}"); }
        r.version = version;
        if r.u8() != 0 { bail!("Wrong xa"); }
        r.u8();
        if r.u16() != 0xfeff { bail!("Wrong byte order mark (expected little endian)"); }
        r.u8(); r.u8();
        let name_off = r.u32() as usize;
        let name = { let end = data[name_off..].iter().position(|b| *b == 0).map(|p| name_off + p).unwrap_or(data.len()); String::from_utf8_lossy(&data[name_off..end]).into_owned() };
        r.u16(); r.u16(); r.u32(); r.u32();
        let nf = r.u16();
        let nt = r.u16();
        r.u32();
        let fpo = r.u64() as usize;
        let _fdo = r.u64();
        let mut flowchart = None;
        if nf == 1 { flowchart = r.at(fpo, |r| r.ptr(read_flowchart))?; }
        Ok(EventFlow { name, version, flowchart, has_timeline: nt == 1 })
    }

    pub fn chart(&self) -> &Flowchart { self.flowchart.as_ref().expect("flowchart") }
    pub fn chart_mut(&mut self) -> &mut Flowchart { self.flowchart.as_mut().expect("flowchart") }

    pub fn write(&self) -> Result<Vec<u8>> {
        if self.has_timeline { bail!("Event flows with a timeline cannot be written."); }
        let mut fc = match &self.flowchart { Some(f) => f.clone(), None => bail!("No flowchart to write.") };
        let mut w = W::new(self.version);
        w.write(b"BFEVFL\x00\x00");
        w.u16(self.version);
        w.u8(0); w.u8(0);
        w.u16(0xfeff);
        w.u8(3); w.u8(0);
        w.string_ref(&self.name, true);
        w.u16(0);
        let first_block = w.placeholder(&0xFFFFu16.to_le_bytes());
        let reloc = w.placeholder(&0xFFFFFFFFu32.to_le_bytes());
        let size = w.placeholder(&0xFFFFFFFFu32.to_le_bytes());
        w.u16(1);
        w.u16(0);
        w.u32(0);
        // root structure metadata
        let fc_array = w.placeholder_ptr();
        let mut fc_dic = Dic::new();
        fc_dic.insert(&fc.name);
        let fc_dic_ref = w.offset_placeholder();
        w.nullptr(true);
        let tl_dic = Dic::new();
        let tl_dic_ref = w.offset_placeholder();
        w.write_current_offset(fc_array);
        let fc_self_ref = w.offset_placeholder();
        let start = w.pos; fc_dic.write(&mut w); w.fix_offsets(&[fc_dic_ref], start);
        let start = w.pos; tl_dic.write(&mut w); w.fix_offsets(&[tl_dic_ref], start);
        let here = w.pos as u16;
        w.patch(first_block, &here.to_le_bytes());
        let start = w.pos;
        write_flowchart(&mut fc, &mut w)?;
        w.fix_offsets(&[fc_self_ref], start);
        w.finalise();
        let end = w.pos as u32;
        w.patch(size, &end.to_le_bytes());
        let rt = w.reloc_offset as u32;
        w.patch(reloc, &rt.to_le_bytes());
        Ok(w.buf)
    }
}

// ------------------------------------------------------------------ writing

struct W { buf: Vec<u8>, pos: usize, version: u16, pointers: HashSet<usize>, strings: Vec<(String, Vec<(usize, bool)>)>, string_index: HashMap<String, usize>, reloc_offset: usize }

impl W {
    fn new(version: u16) -> W {
        let mut w = W { buf: vec![], pos: 0, version, pointers: HashSet::new(), strings: vec![], string_index: HashMap::new(), reloc_offset: 0 };
        w.register_string("");
        w
    }
    fn register_string(&mut self, s: &str) -> usize {
        if let Some(i) = self.string_index.get(s) { return *i; }
        self.strings.push((s.to_string(), vec![]));
        self.string_index.insert(s.to_string(), self.strings.len() - 1);
        self.strings.len() - 1
    }
    fn write(&mut self, data: &[u8]) {
        if self.pos > self.buf.len() { self.buf.resize(self.pos, 0); }
        let end = self.pos + data.len();
        if end > self.buf.len() { self.buf.resize(end, 0); }
        self.buf[self.pos..end].copy_from_slice(data);
        self.pos = end;
    }
    fn u8(&mut self, v: u8) { self.write(&[v]); }
    fn u16(&mut self, v: u16) { self.write(&v.to_le_bytes()); }
    fn u32(&mut self, v: u32) { self.write(&v.to_le_bytes()); }
    fn u64(&mut self, v: u64) { self.write(&v.to_le_bytes()); }
    fn align(&mut self, a: usize) { self.pos = (self.pos + a - 1) & !(a - 1); }
    fn patch(&mut self, at: usize, data: &[u8]) { let saved = self.pos; self.pos = at; self.write(data); self.pos = saved; }
    fn placeholder(&mut self, data: &[u8]) -> usize { let at = self.pos; self.write(data); at }
    fn placeholder_ptr(&mut self) -> usize { self.pointers.insert(self.pos); self.placeholder(&u64::MAX.to_le_bytes()) }
    fn placeholder_ptr_if(&mut self, cond: bool, register: bool) -> Option<usize> {
        if !cond { self.nullptr(register); return None; }
        Some(self.placeholder_ptr())
    }
    fn nullptr(&mut self, register: bool) { if register { self.pointers.insert(self.pos); } self.u64(0); }
    fn write_current_offset(&mut self, at: usize) { let v = self.pos as u64; self.patch(at, &v.to_le_bytes()); }
    /// BinaryObject.write_placeholder_offset: a registered u64 slot later set to the object's offset.
    fn offset_placeholder(&mut self) -> usize { self.placeholder_ptr() }
    fn fix_offsets(&mut self, slots: &[usize], value: usize) { for s in slots { self.patch(*s, &(value as u64).to_le_bytes()); } }
    fn string_ref(&mut self, s: &str, header: bool) {
        let i = self.register_string(s);
        let at = self.pos;
        self.strings[i].1.push((at, header));
        if header { self.u32(0xFFFFFFFF); } else { self.pointers.insert(at); self.u64(u64::MAX); }
    }
    fn pascal(&mut self, s: &str) { self.u16(s.len() as u16); self.write(s.as_bytes()); self.u8(0); }
    fn finalise(&mut self) {
        self.align(8);
        self.write(b"STR ");
        self.u32(0);
        self.u64(0);
        self.u32(self.strings.len() as u32 - 1);
        let mut order: Vec<usize> = (0..self.strings.len()).collect();
        let keys: Vec<Vec<u8>> = self.strings.iter().map(|(s, _)| sort_key(s)).collect();
        order.sort_by(|a, b| keys[*a].cmp(&keys[*b]));
        for i in order {
            let offset = self.pos;
            let refs = self.strings[i].1.clone();
            for (at, header) in refs {
                if header { self.patch(at, &((offset + 2) as u32).to_le_bytes()); } else { self.patch(at, &(offset as u64).to_le_bytes()); }
            }
            let s = self.strings[i].0.clone();
            self.pascal(&s);
            self.align(2);
        }
        let _data_end = self.pos;
        let data_end = self.pos;
        self.align(8);
        self.reloc_offset = self.pos;
        self.write(b"RELT");
        let ro = self.reloc_offset as u32;
        self.u32(ro);
        self.u32(1);
        self.u32(0);
        self.u64(0);
        self.u32(0);
        self.u32(data_end as u32);
        self.u32(0);
        let count_at = self.placeholder(&0xFFFFFFFFu32.to_le_bytes());
        let mut pointers: BTreeSet<usize> = self.pointers.iter().cloned().collect();
        let list: Vec<usize> = pointers.iter().cloned().collect();
        let mut n = 0u32;
        for p in list {
            if !pointers.contains(&p) { continue; }
            let mut flag: u32 = 0;
            for i in 0..0x20 {
                let a = p + 8 * i;
                if pointers.remove(&a) { flag |= 1 << i; }
            }
            self.u32(p as u32);
            self.u32(flag);
            n += 1;
        }
        self.patch(count_at, &n.to_le_bytes());
    }
}

/// evfl's string pool order: the bits of the big-endian integer, least significant first.
fn sort_key(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut bits = Vec::with_capacity(b.len() * 8);
    for byte in b.iter().rev() { for i in 0..8 { bits.push((byte >> i) & 1); } }
    while bits.len() > 1 && *bits.last().unwrap() == 0 { bits.pop(); }
    if bits.is_empty() { bits.push(0); }
    bits
}

// DIC radix tree (evfl/dic.py).
struct DNode { data: Vec<u8>, bit: i64, child: [usize; 2], parent: usize }
struct Dic { nodes: Vec<DNode>, entries: Vec<(Vec<u8>, usize)> }

fn trim(b: &[u8]) -> Vec<u8> { let i = b.iter().position(|x| *x != 0).unwrap_or(b.len()); b[i..].to_vec() }
fn bit_of(d: &[u8], i: i64) -> usize {
    if i < 0 { return 0; }
    let (byte, bit) = ((i / 8) as usize, (i % 8) as u32);
    if byte >= d.len() { return 0; }
    ((d[d.len() - 1 - byte] >> bit) & 1) as usize
}
fn bit_length(d: &[u8]) -> i64 { if d.is_empty() { 0 } else { (d.len() as i64 - 1) * 8 + (8 - d[0].leading_zeros() as i64) } }
fn mismatch(a: &[u8], b: &[u8]) -> i64 {
    for i in 0..bit_length(a).max(bit_length(b)) { if bit_of(a, i) != bit_of(b, i) { return i; } }
    -1
}
fn first_1bit(d: &[u8]) -> i64 { for i in 0..bit_length(d) { if bit_of(d, i) == 1 { return i; } } 0 }

impl Dic {
    fn new() -> Dic {
        let mut d = Dic { nodes: vec![DNode { data: vec![], bit: -1, child: [0, 0], parent: 0 }], entries: vec![] };
        d.entries.push((vec![], 0));
        d
    }
    fn search(&self, data: &[u8], prev: bool) -> usize {
        if self.nodes[0].child[0] == 0 { return 0; }
        let mut node = self.nodes[0].child[0];
        let mut prev_node;
        loop {
            prev_node = node;
            node = self.nodes[node].child[bit_of(data, self.nodes[node].bit)];
            if self.nodes[node].bit <= self.nodes[prev_node].bit { break; }
        }
        if prev { prev_node } else { node }
    }
    fn add(&mut self, data: Vec<u8>, bit: i64, parent: usize) -> usize {
        let i = self.nodes.len();
        self.nodes.push(DNode { data: data.clone(), bit, child: [i, i], parent });
        if let Some(e) = self.entries.iter_mut().find(|(k, _)| *k == data) { e.1 = i; } else { self.entries.push((data, i)); }
        i
    }
    fn insert(&mut self, name: &str) {
        let data = trim(name.as_bytes());
        let mut current = self.search(&data, true);
        let bit = mismatch(&self.nodes[current].data, &data);
        while bit < self.nodes[self.nodes[current].parent].bit { current = self.nodes[current].parent; }
        let cb = self.nodes[current].bit;
        if bit < cb {
            let parent = self.nodes[current].parent;
            let new = self.add(data.clone(), bit, parent);
            self.nodes[new].child[bit_of(&data, bit) ^ 1] = current;
            let pb = self.nodes[parent].bit;
            self.nodes[parent].child[bit_of(&data, pb)] = new;
            self.nodes[current].parent = new;
        } else if bit > cb {
            let new = self.add(data.clone(), bit, current);
            if bit_of(&self.nodes[current].data, bit) == bit_of(&data, bit) ^ 1 {
                self.nodes[new].child[bit_of(&data, bit) ^ 1] = current;
            } else {
                self.nodes[new].child[bit_of(&data, bit) ^ 1] = 0;
            }
            self.nodes[current].child[bit_of(&data, cb)] = new;
        } else {
            let mut nb = first_1bit(&data);
            let c = self.nodes[current].child[bit_of(&data, bit)];
            if c != 0 { nb = mismatch(&self.nodes[c].data, &data); }
            let new = self.add(data.clone(), nb, current);
            self.nodes[new].child[bit_of(&data, nb) ^ 1] = c;
            self.nodes[current].child[bit_of(&data, bit)] = new;
        }
    }
    fn write(&self, w: &mut W) {
        w.write(b"DIC ");
        w.u32(self.entries.len() as u32 - 1);
        let index_of = |data: &Vec<u8>| self.entries.iter().position(|(k, _)| k == data).unwrap_or(0) as u16;
        for (_, node) in &self.entries {
            let n = &self.nodes[*node];
            let compact = if *node == 0 { 0xffffffffu32 } else { n.bit as u32 };
            w.u32(compact);
            w.u16(index_of(&self.nodes[n.child[0]].data));
            w.u16(index_of(&self.nodes[n.child[1]].data));
            let name = String::from_utf8_lossy(&n.data).into_owned();
            w.string_ref(&name, false);
        }
    }
}

fn write_dic_object(w: &mut W, dic: &Dic, slots: &[usize]) { let start = w.pos; dic.write(w); w.fix_offsets(slots, start); }

fn write_container(c: &Container, w: &mut W) -> Result<()> {
    w.u8(1);
    w.u8(0);
    w.u16(c.data.len() as u16);
    w.u32(0);
    let mut dic = Dic::new();
    for (k, _) in &c.data { dic.insert(k); }
    let dic_slot = w.offset_placeholder();
    let ptrs: Vec<usize> = (0..c.data.len()).map(|_| w.placeholder_ptr()).collect();
    write_dic_object(w, &dic, &[dic_slot]);
    for (p, (_, v)) in ptrs.into_iter().zip(&c.data) {
        w.align(8);
        w.write_current_offset(p);
        write_item(v, w)?;
    }
    Ok(())
}

fn item_header(w: &mut W, t: u8, n: usize) { w.u8(t); w.u8(0); w.u16(n as u16); w.u32(0); w.u64(0); }

fn string_pair(w: &mut W, a: &str, b: &str) {
    let p1 = w.placeholder_ptr();
    let p2 = w.placeholder_ptr();
    w.write_current_offset(p1);
    w.pascal(a);
    w.align(2);
    w.write_current_offset(p2);
    w.pascal(b);
}

fn write_item(v: &CValue, w: &mut W) -> Result<()> {
    match v {
        CValue::Bool(b) => { item_header(w, 3, 1); w.u32(if *b { 0x80000001 } else { 0 }); }
        CValue::Int(i) => { item_header(w, 2, 1); w.u32(*i as u32); }
        CValue::Float(f) => { item_header(w, 4, 1); w.u32(f.to_bits()); }
        CValue::Str(s) | CValue::Argument(s) => {
            item_header(w, if matches!(v, CValue::Argument(_)) { 0 } else { 5 }, 1);
            let p = w.placeholder_ptr();
            w.write_current_offset(p);
            w.pascal(s);
        }
        CValue::ActorId(a, b) => { item_header(w, 12, 2); string_pair(w, a, b); }
        CValue::CustomKey(a, b) => { if w.version < V4 { bail!("CustomKey requires version 0x0400"); } item_header(w, 13, 2); string_pair(w, a, b); }
        CValue::IntArr(a) => { if a.is_empty() { bail!("Invalid array data type"); } item_header(w, 7, a.len()); for x in a { w.u32(*x as u32); } }
        // evfl checks isinstance(value[0], int) first: a bool array is written as an int array.
        CValue::BoolArr(a) => { if a.is_empty() { bail!("Invalid array data type"); } item_header(w, 7, a.len()); for x in a { w.u32(*x as u32); } }
        CValue::FloatArr(a) => { if a.is_empty() { bail!("Invalid array data type"); } item_header(w, 9, a.len()); for x in a { w.u32(x.to_bits()); } }
        CValue::StrArr(a) => {
            if a.is_empty() { bail!("Invalid array data type"); }
            item_header(w, 10, a.len());
            let ptrs: Vec<usize> = (0..a.len()).map(|_| w.placeholder_ptr()).collect();
            for (p, s) in ptrs.into_iter().zip(a) { w.align(8); w.write_current_offset(p); w.pascal(s); }
        }
    }
    Ok(())
}

fn should_write_params(p: &Option<Container>) -> bool { p.as_ref().map(|c| !c.data.is_empty()).unwrap_or(false) }

fn idx(v: Option<usize>) -> u16 { v.map(|x| x as u16).unwrap_or(NONE) }

fn write_flowchart(fc: &mut Flowchart, w: &mut W) -> Result<()> {
    // _set_indexes_from_values: action/query indices become the first equal string;
    // sub flow event indices are recollected from the entry points.
    let n_events = fc.events.len();
    for ev in &mut fc.events {
        match &mut ev.data {
            EventData::Action { actor, action, .. } => {
                let a = &fc.actors[*actor];
                let name = a.actions.get(*action).cloned().unwrap_or_default();
                *action = a.actions.iter().position(|x| *x == name).unwrap_or(*action);
            }
            EventData::Switch { actor, query, .. } => {
                let a = &fc.actors[*actor];
                let name = a.queries.get(*query).cloned().unwrap_or_default();
                *query = a.queries.iter().position(|x| *x == name).unwrap_or(*query);
            }
            _ => {}
        }
    }
    let _ = n_events;
    for i in 0..fc.entry_points.len() {
        let mut sub: Vec<usize> = Vec::new();
        let mut visited = HashSet::new();
        traverse(fc, fc.entry_points[i].main_event, &mut sub, &mut visited);
        fc.entry_points[i].sub_flow_event_indices = sub.into_iter().map(|e| e as u16).collect();
    }

    let self_offset = w.pos;
    w.write(b"EVFL");
    let spool = w.placeholder(&0xFFFFFFFFu32.to_le_bytes());
    w.u32(0); w.u32(0);
    w.u16(fc.actors.len() as u16);
    w.u16(fc.actors.iter().map(|a| a.actions.len()).sum::<usize>() as u16);
    w.u16(fc.actors.iter().map(|a| a.queries.len()).sum::<usize>() as u16);
    w.u16(fc.events.len() as u16);
    w.u16(fc.entry_points.len() as u16);
    w.u16(0); w.u16(0); w.u16(0);
    w.string_ref(&fc.name, false);
    let actors_w = w.placeholder_ptr_if(!fc.actors.is_empty(), true);
    let events_w = w.placeholder_ptr_if(!fc.events.is_empty(), true);
    let mut ep_dic = Dic::new();
    let ep_dic_slot = w.offset_placeholder();
    let eps_w = w.placeholder_ptr_if(!fc.entry_points.is_empty(), true);

    struct ActorSlots { actions: Option<usize>, queries: Option<usize>, params: Option<usize> }
    let mut actor_slots = Vec::new();
    if let Some(p) = actors_w {
        w.write_current_offset(p);
        for a in &fc.actors {
            w.string_ref(&a.name, false);
            w.string_ref(&a.sub_name, false);
            w.string_ref(&a.argument_name, false);
            let actions = w.placeholder_ptr_if(!a.actions.is_empty(), true);
            let queries = w.placeholder_ptr_if(!a.queries.is_empty(), true);
            let params = w.placeholder_ptr_if(a.params.is_some(), false);
            w.u16(a.actions.len() as u16);
            w.u16(a.queries.len() as u16);
            w.u16(idx(a.argument_entry_point));
            w.u16(a.concurrent_clips);
            actor_slots.push(ActorSlots { actions, queries, params });
        }
    }
    let size = if w.version >= V4 { 0x30 } else { 0x28 };
    enum ES { None, Params(Option<usize>), Switch(Option<usize>, Option<usize>), Fork(usize) }
    let mut event_slots = Vec::new();
    if let Some(p) = events_w {
        w.write_current_offset(p);
        for e in &fc.events {
            let start = w.pos;
            let t = match e.data { EventData::Action { .. } => 0, EventData::Switch { .. } => 1, EventData::Fork { .. } => 2, EventData::Join { .. } => 3,
                                   EventData::SubFlow { .. } => 4, EventData::SubFlowSwitch { .. } => 5, EventData::Return { .. } => 6 };
            if (t == 5 || t == 6) && w.version < V4 { bail!("event type {t} requires version 0x0400"); }
            w.string_ref(&e.name, false);
            w.u8(t);
            w.u8(0);
            let slot = match &e.data {
                EventData::Action { nxt, actor, action, params } => {
                    w.u16(idx(*nxt)); w.u16(*actor as u16); w.u16(*action as u16);
                    let p = w.placeholder_ptr_if(should_write_params(params), false);
                    w.u64(0); w.u64(0);
                    ES::Params(p)
                }
                EventData::Switch { actor, query, params, cases } => {
                    w.u16(cases.len() as u16); w.u16(*actor as u16); w.u16(*query as u16);
                    let p = w.placeholder_ptr_if(should_write_params(params), false);
                    let c = w.placeholder_ptr_if(!cases.is_empty(), true);
                    w.u64(0);
                    ES::Switch(p, c)
                }
                EventData::Fork { join, forks } => {
                    if forks.is_empty() { bail!("Fork event without forks"); }
                    w.u16(forks.len() as u16); w.u16(*join as u16); w.u16(0);
                    let f = w.placeholder_ptr();
                    w.u64(0); w.u64(0);
                    ES::Fork(f)
                }
                EventData::Join { nxt } => { w.u16(idx(*nxt)); w.u16(0); w.u16(0); w.u64(0); w.u64(0); w.u64(0); ES::None }
                EventData::SubFlow { nxt, params, res_flowchart_name, entry_point_name } => {
                    w.u16(idx(*nxt)); w.u16(0); w.u16(0);
                    let p = w.placeholder_ptr_if(should_write_params(params), false);
                    w.string_ref(res_flowchart_name, false);
                    w.string_ref(entry_point_name, false);
                    ES::Params(p)
                }
                EventData::SubFlowSwitch { params, cases, res_flowchart_name, entry_point_name } => {
                    w.u16(cases.len() as u16); w.u16(0); w.u16(0);
                    let p = w.placeholder_ptr_if(should_write_params(params), false);
                    let c = w.placeholder_ptr_if(!cases.is_empty(), true);
                    w.string_ref(res_flowchart_name, false);
                    w.string_ref(entry_point_name, false);
                    ES::Switch(p, c)
                }
                EventData::Return { value } => { w.u16(0); w.u32(*value); w.write(&[0u8; 0x18]); ES::None }
            };
            let pad = start + size - w.pos;
            w.write(&vec![0u8; pad]);
            event_slots.push(slot);
        }
    }
    for ep in &fc.entry_points { ep_dic.insert(&ep.name); }
    write_dic_object(w, &ep_dic, &[ep_dic_slot]);
    w.align(8);
    struct EpSlots { sub: Option<usize>, vars: Option<(usize, usize)> }
    let mut ep_slots = Vec::new();
    if let Some(p) = eps_w {
        w.write_current_offset(p);
        for ep in &fc.entry_points {
            let sub = w.placeholder_ptr_if(!ep.sub_flow_event_indices.is_empty(), true);
            let vars = if !ep.variable_defs.is_empty() {
                let d = w.offset_placeholder();
                let o = w.placeholder_ptr();
                Some((d, o))
            } else { w.u64(0); w.nullptr(true); None };
            w.u16(ep.sub_flow_event_indices.len() as u16);
            w.u16(ep.variable_defs.len() as u16);
            w.u16(idx(ep.main_event));
            w.u16(0);
            ep_slots.push(EpSlots { sub, vars });
        }
    }
    for (e, slot) in fc.events.iter().zip(&event_slots) {
        w.align(8);
        match (slot, &e.data) {
            (ES::Params(Some(p)), _) => { if let Some(c) = e.params() { w.write_current_offset(*p); write_container(c, w)?; } }
            (ES::Switch(p, c), _) => {
                if let (Some(c), Some(cases)) = (c, e.cases()) {
                    w.align(8);
                    w.write_current_offset(*c);
                    for (v, ev) in cases { w.u32(*v); w.u16(*ev as u16); w.align(8); }
                }
                if let (Some(p), Some(params)) = (p, e.params()) { w.write_current_offset(*p); write_container(params, w)?; }
            }
            (ES::Fork(f), EventData::Fork { forks, .. }) => {
                w.write_current_offset(*f);
                for x in forks { w.u16(*x as u16); }
                w.align(8);
            }
            _ => {}
        }
    }
    for (a, s) in fc.actors.iter().zip(&actor_slots) {
        w.align(8);
        if let Some(params) = &a.params {
            w.align(8);
            if let Some(p) = s.params { w.write_current_offset(p); }
            write_container(params, w)?;
        }
        if !a.actions.is_empty() {
            w.align(8);
            if let Some(p) = s.actions { w.write_current_offset(p); }
            for x in &a.actions { w.string_ref(x, false); }
        }
        if !a.queries.is_empty() {
            w.align(8);
            if let Some(p) = s.queries { w.write_current_offset(p); }
            for x in &a.queries { w.string_ref(x, false); }
        }
    }
    for (ep, s) in fc.entry_points.iter().zip(&ep_slots) {
        w.align(8);
        if let Some(p) = s.sub {
            w.write_current_offset(p);
            for i in &ep.sub_flow_event_indices { w.u16(*i); }
            w.align(8);
        }
        if let Some((dslot, oslot)) = s.vars {
            let mut dic = Dic::new();
            for (n, _, _) in &ep.variable_defs { dic.insert(n); }
            write_dic_object(w, &dic, &[dslot]);
            w.write_current_offset(oslot);
            let mut arrays = Vec::new();
            for (_, t, v) in &ep.variable_defs {
                match v {
                    VarValue::Float(f) => { w.u32(f.to_bits()); w.u32(0); }
                    VarValue::Int(i) => { w.u32(*i as u32); w.u32(0); }
                    VarValue::Bool(b) => { w.u32(*b as u32); w.u32(0); }
                    _ => { let p = w.placeholder_ptr(); arrays.push((p, v.clone())); }
                }
                let num = match v { VarValue::IntArr(a) => a.len(), VarValue::FloatArr(a) => a.len(), _ => 1 };
                w.u16(num as u16);
                w.u8(match t { VarType::Int => 2, VarType::Bool => 3, VarType::Float => 4, VarType::IntArray => 7, VarType::FloatArray => 9 });
                w.write(&[0u8; 5]);
            }
            for (p, v) in arrays {
                w.align(8);
                w.write_current_offset(p);
                match v { VarValue::IntArr(a) => for x in a { w.u32(x as u32); }, VarValue::FloatArr(a) => for x in a { w.u32(x.to_bits()); }, _ => {} }
            }
            w.align(8);
        } else {
            w.pos += 0x18;
        }
    }
    w.align(8);
    let rel = (w.pos - self_offset) as u32;
    w.patch(spool, &rel.to_le_bytes());
    Ok(())
}

fn traverse(fc: &Flowchart, entry: Option<usize>, sub: &mut Vec<usize>, visited: &mut HashSet<usize>) {
    let Some(entry) = entry else { return };
    let mut stack = VecDeque::from([entry]);
    while let Some(e) = stack.pop_front() {
        if !visited.insert(e) { continue; }
        match &fc.events[e].data {
            EventData::Action { nxt, .. } | EventData::Join { nxt } => { if let Some(n) = nxt { stack.push_back(*n); } }
            EventData::Switch { cases, .. } => { for (_, c) in cases { traverse(fc, Some(*c), sub, visited); } }
            EventData::Fork { forks, join } => { for f in forks { traverse(fc, Some(*f), sub, visited); } stack.push_back(*join); }
            EventData::SubFlow { nxt, .. } => { if !sub.contains(&e) { sub.push(e); } if let Some(n) = nxt { stack.push_back(*n); } }
            EventData::SubFlowSwitch { cases, .. } => { if !sub.contains(&e) { sub.push(e); } for (_, c) in cases { traverse(fc, Some(*c), sub, visited); } }
            EventData::Return { .. } => {}
        }
    }
}

// ------------------------------------------------------------------ evfl_tools.py helpers

impl Flowchart {
    pub fn event_index(&self, name: &str) -> Option<usize> { self.events.iter().position(|e| e.name == name) }
    pub fn actor_index(&self, name: &str, sub_name: &str) -> Option<usize> { self.actors.iter().position(|a| a.name == name && a.sub_name == sub_name) }
    pub fn entry_index(&self, name: &str) -> Option<usize> { self.entry_points.iter().position(|e| e.name == name) }

    /// Events reached from `event` (evfl_tools.next_events).
    pub fn next_events(&self, event: usize) -> Vec<usize> {
        match &self.events[event].data {
            EventData::Switch { cases, .. } => cases.iter().map(|(_, c)| *c).collect(),
            EventData::Fork { forks, join } => { let mut v = forks.clone(); v.push(*join); v }
            EventData::Action { nxt, .. } | EventData::Join { nxt } | EventData::SubFlow { nxt, .. } => nxt.iter().cloned().collect(),
            _ => vec![],
        }
    }

    /// (source, kind, key) of every link to `target` (evfl_tools.links_to); entry points as (index, "entry", 0).
    pub fn links_to(&self, target: usize) -> Vec<(usize, &'static str, i64)> {
        let mut links = Vec::new();
        for (i, e) in self.events.iter().enumerate() {
            if let EventData::Action { nxt: Some(n), .. } | EventData::Join { nxt: Some(n) } | EventData::SubFlow { nxt: Some(n), .. } = &e.data {
                if *n == target { links.push((i, "nxt", 0)); }
            }
            if let Some(cases) = e.cases() { for (k, c) in cases { if *c == target { links.push((i, "case", *k as i64)); } } }
            if let EventData::Fork { forks, .. } = &e.data { for (j, f) in forks.iter().enumerate() { if *f == target { links.push((i, "fork", j as i64)); } } }
        }
        for (i, ep) in self.entry_points.iter().enumerate() { if ep.main_event == Some(target) { links.push((i, "entry", 0)); } }
        links
    }

    /// Append an event; returns its index.
    pub fn push_event(&mut self, name: &str, data: EventData) -> usize { self.events.push(Event { name: name.to_string(), data }); self.events.len() - 1 }

    /// Index of `action` in actor `actor`, appending it when absent.
    pub fn ensure_action(&mut self, actor: usize, action: &str) -> usize {
        let a = &mut self.actors[actor];
        if let Some(i) = a.actions.iter().position(|x| x == action) { return i; }
        a.actions.push(action.to_string());
        a.actions.len() - 1
    }
    pub fn ensure_query(&mut self, actor: usize, query: &str) -> usize {
        let a = &mut self.actors[actor];
        if let Some(i) = a.queries.iter().position(|x| x == query) { return i; }
        a.queries.push(query.to_string());
        a.queries.len() - 1
    }
    pub fn action_name(&self, event: usize) -> Option<(&str, &str, &str)> {
        if let EventData::Action { actor, action, .. } = &self.events[event].data {
            let a = &self.actors[*actor];
            return Some((&a.name, &a.sub_name, a.actions.get(*action).map(|s| s.as_str()).unwrap_or("")));
        }
        None
    }
    pub fn query_name(&self, event: usize) -> Option<(&str, &str, &str)> {
        if let EventData::Switch { actor, query, .. } = &self.events[event].data {
            let a = &self.actors[*actor];
            return Some((&a.name, &a.sub_name, a.queries.get(*query).map(|s| s.as_str()).unwrap_or("")));
        }
        None
    }

    /// Remove events (by index), remapping every reference. References to removed events must be gone.
    pub fn remove_events(&mut self, remove: &[usize]) -> Result<()> {
        let gone: HashSet<usize> = remove.iter().cloned().collect();
        let mut map = vec![usize::MAX; self.events.len()];
        let mut n = 0;
        for i in 0..self.events.len() { if !gone.contains(&i) { map[i] = n; n += 1; } }
        let m = |i: usize| -> Result<usize> { if map[i] == usize::MAX { bail!("removed event still referenced") } else { Ok(map[i]) } };
        let mut kept = Vec::new();
        for (i, mut e) in std::mem::take(&mut self.events).into_iter().enumerate() {
            if gone.contains(&i) { continue; }
            match &mut e.data {
                EventData::Action { nxt, .. } | EventData::Join { nxt } | EventData::SubFlow { nxt, .. } => { if let Some(x) = nxt { *x = m(*x)?; } }
                EventData::Switch { cases, .. } | EventData::SubFlowSwitch { cases, .. } => { for c in cases.iter_mut() { c.1 = m(c.1)?; } }
                EventData::Fork { join, forks } => { *join = m(*join)?; for f in forks.iter_mut() { *f = m(*f)?; } }
                EventData::Return { .. } => {}
            }
            kept.push(e);
        }
        self.events = kept;
        for ep in &mut self.entry_points { if let Some(x) = ep.main_event { ep.main_event = Some(m(x)?); } }
        Ok(())
    }
}

/// evfl_tools.params_by_event: event name -> params (None when the event has no params slot or none set).
pub fn params_by_event(flow: &EventFlow) -> Vec<(String, Option<Container>)> {
    let mut out: Vec<(String, Option<Container>)> = Vec::new();
    for e in &flow.chart().events {
        let p = e.params().cloned();
        let has_slot = matches!(e.data, EventData::Action { .. } | EventData::Switch { .. } | EventData::SubFlow { .. } | EventData::SubFlowSwitch { .. });
        let v = if has_slot { p } else { None };
        if let Some(s) = out.iter_mut().find(|(n, _)| *n == e.name) { s.1 = v; } else { out.push((e.name.clone(), v)); }
    }
    out
}

pub fn parse_flow(raw: &[u8]) -> Result<EventFlow> { EventFlow::read(raw) }
