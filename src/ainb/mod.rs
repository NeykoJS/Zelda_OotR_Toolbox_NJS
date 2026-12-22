//! AINB (AI node graph) files: a port of the `ainb` 0.2.17 Python library as the
//! randomizer uses it (`AINB.from_binary(raw).as_dict()`, edits on the dict,
//! `AINB.from_dict(doc)` then the writer of `ap_mailbox.ainb_to_binary`).
//! Only versions 0x407 and 0x408 (the game's) are handled.

pub mod expr;
pub mod io;
pub mod pyval;

use crate::catalog::hashing::murmur3;
use anyhow::{anyhow, bail, Result};
use expr::{ExprCtx, ExpressionModule};
use io::{py_slice, Reader, Writer};
use pyval::*;
use serde_json::Value;
use std::collections::HashMap;

pub use pyval::{dumps, obj};

const PARAM_TYPES: [&str; 6] = ["Int", "Bool", "Float", "String", "Vector3F", "Pointer"];
const PTR: usize = 5;
const VEC: usize = 4;
const BB_TYPES: [&str; 7] = ["String", "S32", "U32", "F32", "Bool", "Vec3f", "VoidPtr"];
const PLUG_TYPES: [&str; 10] = ["Generic", "_01", "Child", "Transition", "String", "Int", "_06", "_07", "_08", "_09"];
const INHERIT: [&str; 3] = ["InheritFromRoot", "InheritFromParent", "DontInherit"];
const CATEGORIES: [&str; 5] = ["AI", "Logic", "Sequence", "UniqueSequence", "UniqueSequenceSPL"];
const REPLACEMENT: [&str; 3] = ["RemoveChild", "ReplaceChild", "RemoveAttachment"];
const NODE_TYPES: [(&str, u16); 27] = [
    ("UserDefined", 0), ("Element_S32Selector", 1), ("Element_Sequential", 2), ("Element_Simultaneous", 3),
    ("Element_F32Selector", 4), ("Element_StringSelector", 5), ("Element_RandomSelector", 6), ("Element_BoolSelector", 7),
    ("Element_Fork", 8), ("Element_Join", 9), ("Element_Alert", 10), ("Element_Expression", 20),
    ("Element_ModuleIF_Input_S32", 100), ("Element_ModuleIF_Input_F32", 101), ("Element_ModuleIF_Input_Vec3f", 102),
    ("Element_ModuleIF_Input_String", 103), ("Element_ModuleIF_Input_Bool", 104), ("Element_ModuleIF_Input_Ptr", 105),
    ("Element_ModuleIF_Output_S32", 200), ("Element_ModuleIF_Output_F32", 201), ("Element_ModuleIF_Output_Vec3f", 202),
    ("Element_ModuleIF_Output_String", 203), ("Element_ModuleIF_Output_Bool", 204), ("Element_ModuleIF_Output_Ptr", 205),
    ("Element_ModuleIF_Child", 300), ("Element_StateEnd", 400), ("Element_SplitTiming", 500),
];
const T_S32SEL: u16 = 1;
const T_F32SEL: u16 = 4;
const T_STRSEL: u16 = 5;
const T_RANDSEL: u16 = 6;
const T_BOOLSEL: u16 = 7;
const T_EXPR: u16 = 20;

fn node_type_name(v: u16) -> &'static str { NODE_TYPES.iter().find(|(_, x)| *x == v).map(|(n, _)| *n).unwrap_or("?") }
fn node_type_value(n: &str) -> Result<u16> { NODE_TYPES.iter().find(|(x, _)| *x == n).map(|(_, v)| *v).ok_or_else(|| anyhow!("KeyError: NodeType '{n}'")) }
fn index_of(names: &[&str], n: &str, what: &str) -> Result<usize> { names.iter().position(|x| *x == n).ok_or_else(|| anyhow!("KeyError: {what} '{n}'")) }

/// Value of a parameter, property or blackboard entry (Python int/bool/float/str/tuple/None).
#[derive(Clone, Debug, PartialEq)]
pub enum PV { None, Int(i64), Bool(bool), Float(f64), Str(String), Vec3(Vec<Value>) }

impl PV {
    fn to_value(&self) -> Result<Value> {
        Ok(match self {
            PV::None => Value::Null,
            PV::Int(i) => Value::from(*i),
            PV::Bool(b) => Value::Bool(*b),
            PV::Float(f) => fnum(*f)?,
            PV::Str(s) => Value::String(s.clone()),
            PV::Vec3(v) => Value::Array(v.clone()),
        })
    }
    fn vec3(v: [f64; 3]) -> Result<PV> { Ok(PV::Vec3(vec![fnum(v[0])?, fnum(v[1])?, fnum(v[2])?])) }
    fn vec_floats(&self) -> Result<[f64; 3]> {
        match self {
            PV::Vec3(v) if v.len() >= 3 => Ok([py_float(&v[0])?, py_float(&v[1])?, py_float(&v[2])?]),
            _ => bail!("vector value expected"),
        }
    }
}

fn pv_from_dict(v: &Value, ty: usize, what: &str) -> Result<PV> {
    Ok(match ty {
        0 => PV::Int(py_int(v)?),
        1 => PV::Bool(py_bool(v)),
        2 => PV::Float(py_float(v)?),
        3 => PV::Str(py_str(v)?),
        4 => PV::Vec3(v.as_array().cloned().ok_or_else(|| anyhow!("vector default must be a list"))?),
        _ => { if !v.is_null() { bail!("{what} must have a default value of null"); } PV::None }
    })
}

// ---------------------------------------------------------------- flags

fn flag_dict(f: u32, out: &mut Vec<(&'static str, Value)>) {
    let mut flags = Vec::new();
    if f & 0x800000 != 0 { flags.push(Value::String("Uses Default".into())); }
    if f & 0x1000000 != 0 { flags.push(Value::String("Is Output".into())); }
    out.push(("Flags", Value::Array(flags)));
    let m = f & 0xc2000000;
    if m == 0xc2000000 {
        out.push(("Expression Index", Value::from((f & 0xffff) as i64)));
    } else if m != 0 {
        out.push(("Blackboard Index", Value::from((f & 0xffff) as i64)));
        let comp = (f >> 0x1a) & 3;
        if comp != 0 { out.push(("Vector Component", Value::String(["NONE", "X", "Y", "Z"][comp as usize].into()))); }
    }
}

fn flag_from_dict(d: &Value) -> Result<u32> {
    let mut f: i64 = 0;
    let fl = get(d, "Flags")?;
    if list_contains(fl, "Uses Default") { f = f & 0xff7fffff | 1 << 0x17; }
    if list_contains(fl, "Is Output") { f = f & 0xfeffffff | 1 << 0x18; }
    if has(d, "Expression Index") {
        f = f & 0x3dffffff | 0xc2000000;
        f = f & 0xffff0000 | py_int(get(d, "Expression Index")?)?;
    } else if has(d, "Blackboard Index") {
        f = f & 0x3dffffff | 0x80000000;
        f = f & 0xffff0000 | py_int(get(d, "Blackboard Index")?)?;
        if let Some(c) = d.get("Vector Component") {
            let c = index_of(&["NONE", "X", "Y", "Z"], &as_str(c, "Vector Component")?, "VectorComponent")? as i64;
            f = f & 0xf3ffffff | c << 0x1a;
        }
    }
    if !(0..=0xffff_ffff).contains(&f) { bail!("flag out of range"); }
    Ok(f as u32)
}

fn is_expression(f: u32) -> bool { f & 0xc2000000 == 0xc2000000 }

// ---------------------------------------------------------------- params

#[derive(Clone, Debug, PartialEq)]
pub struct Source { pub node: i64, pub output: i64, pub flags: u32 }

impl Source {
    fn read(r: &mut Reader) -> Result<Source> { Ok(Source { node: r.s16()? as i64, output: r.s16()? as i64, flags: r.u32()? }) }
    fn dict_items(&self, out: &mut Vec<(&'static str, Value)>) {
        out.push(("Node Index", Value::from(self.node)));
        out.push(("Output Index", Value::from(self.output)));
        flag_dict(self.flags, out);
    }
    fn from_dict(d: &Value) -> Result<Source> {
        Ok(Source { node: py_int(get(d, "Node Index")?)?, output: py_int(get(d, "Output Index")?)?, flags: flag_from_dict(d)? })
    }
    fn write(&self, w: &mut Writer, bb: bool) -> Result<()> {
        w.s16(self.node)?;
        if bb { w.u16(self.output | 1 << 0xf)?; } else { w.s16(self.output)?; }
        w.u32(self.flags as i64)
    }
}

#[derive(Clone, Debug)]
pub enum Src { One(Source), Multi(Vec<Source>) }

#[derive(Clone, Debug)]
pub struct Input { pub name: String, pub classname: String, pub default: PV, pub source: Src, pub bb_input: bool }

#[derive(Clone, Debug)]
pub struct Output { pub name: String, pub classname: String, pub is_output: bool }

#[derive(Clone, Debug, Default)]
pub struct ParamSet { pub inputs: [Vec<Input>; 6], pub outputs: [Vec<Output>; 6] }

const INPUT_SIZE: [usize; 6] = [0x10, 0x10, 0x10, 0x10, 0x18, 0x14];
const PROP_SIZE: [usize; 6] = [0xc, 0xc, 0xc, 0xc, 0x14, 0xc];

fn read_value(r: &mut Reader, ty: usize, pointer_must_be_zero: bool) -> Result<PV> {
    Ok(match ty {
        0 => PV::Int(r.s32()? as i64),
        1 => PV::Bool(r.u32()? != 0),
        2 => PV::Float(r.f32()? as f64),
        3 => PV::Str(r.str_off()?),
        4 => PV::vec3(r.vec3()?)?,
        _ => {
            if pointer_must_be_zero {
                let v = r.u32()?;
                if v != 0 { bail!("Non-zero default value for a pointer input parameter: {v}"); }
            }
            PV::None
        }
    })
}

fn write_value(w: &mut Writer, ty: usize, v: &PV, input: bool) -> Result<()> {
    match ty {
        0 => match v { PV::Int(i) => w.s32(*i), PV::Bool(b) => w.s32(*b as i64), _ => bail!("int value expected") },
        1 => {
            // inputs write 1/0; properties write the value itself (bool or int)
            let n = match v { PV::Bool(b) => *b as i64, PV::Int(i) => *i, _ => bail!("bool value expected") };
            if input { w.u32((n != 0) as i64) } else { w.u32(n) }
        }
        2 => match v { PV::Float(f) => w.f32(*f), PV::Int(i) => w.f32(*i as f64), _ => bail!("float value expected") },
        3 => match v { PV::Str(s) => w.str_off(s), _ => bail!("string value expected") },
        4 => w.vec3(&v.vec_floats()?),
        _ => {
            if input {
                if *v != PV::None { bail!("Non-zero default value for a pointer input parameter"); }
                w.u32(0)
            } else { Ok(()) }
        }
    }
}

impl Input {
    fn read(r: &mut Reader, ty: usize, multi: &[Source]) -> Result<Input> {
        let name = r.str_off()?;
        let classname = if ty == PTR { r.str_off()? } else { String::new() };
        let mut src = Source::read(r)?;
        let default = read_value(r, ty, true)?;
        let mut bb_input = false;
        let source = if src.node <= -100 {
            let i = -100 - src.node;
            Src::Multi(py_slice(multi, i, i + src.output))
        } else {
            if src.output < 0 { src.output &= 0x7fff; bb_input = true; }
            Src::One(src)
        };
        Ok(Input { name, classname, default, source, bb_input })
    }
    fn as_dict(&self, ty: usize) -> Result<Value> {
        let mut items: Vec<(&str, Value)> = vec![("Name", Value::String(self.name.clone()))];
        if ty == PTR { items.push(("Classname", Value::String(self.classname.clone()))); }
        items.push(("Default Value", self.default.to_value()?));
        match &self.source {
            Src::One(s) => s.dict_items(&mut items),
            Src::Multi(v) => {
                let mut l = Vec::new();
                for s in v { let mut it = Vec::new(); s.dict_items(&mut it); l.push(obj(it)); }
                items.push(("Sources", Value::Array(l)));
            }
        }
        if self.bb_input { items.push(("Is Set Blackboard", Value::Bool(true))); }
        Ok(obj(items))
    }
    fn from_dict(d: &Value, ty: usize) -> Result<Input> {
        let name = as_str(get(d, "Name")?, "Name")?;
        let classname = if ty == PTR { as_str(get(d, "Classname")?, "Classname")? } else { String::new() };
        let default = pv_from_dict(get(d, "Default Value")?, ty, "Pointer inputs")?;
        let source = if let Some(s) = d.get("Sources") {
            let mut v = Vec::new();
            for x in s.as_array().ok_or_else(|| anyhow!("Sources must be a list"))? { v.push(Source::from_dict(x)?); }
            Src::Multi(v)
        } else { Src::One(Source::from_dict(d)?) };
        let bb_input = d.get("Is Set Blackboard").map(py_bool).unwrap_or(false);
        Ok(Input { name, classname, default, source, bb_input })
    }
    fn write(&self, w: &mut Writer, ty: usize, multi: &[Source]) -> Result<()> {
        w.str_off(&self.name)?;
        if ty == PTR { w.str_off(&self.classname)?; }
        match &self.source {
            Src::Multi(v) => {
                let n = v.len();
                let mut node = -1i64;
                if multi.len() + 1 >= n {
                    for i in 0..(multi.len() + 1 - n) {
                        if multi[i..i + n] == v[..] { node = -100 - i as i64; break; }
                    }
                }
                if node == -1 { bail!("Could not find matching multi-param window for input {}", self.name); }
                Source { node, output: n as i64, flags: 0 }.write(w, false)?;
            }
            Src::One(s) => s.write(w, self.bb_input)?,
        }
        write_value(w, ty, &self.default, true)
    }
}

impl Output {
    fn read(r: &mut Reader, ty: usize) -> Result<Output> {
        let flags = r.u32()?;
        let name = r.string(flags & 0x3fffffff)?;
        let classname = if ty == PTR { r.str_off()? } else { String::new() };
        Ok(Output { name, classname, is_output: (flags >> 0x1f) & 1 != 0 })
    }
    fn as_dict(&self, ty: usize) -> Value {
        let mut items = vec![("Name", Value::String(self.name.clone()))];
        if ty == PTR { items.push(("Classname", Value::String(self.classname.clone()))); }
        items.push(("Is Output", Value::Bool(self.is_output)));
        obj(items)
    }
    fn from_dict(d: &Value, ty: usize) -> Result<Output> {
        Ok(Output {
            name: as_str(get(d, "Name")?, "Name")?,
            classname: if ty == PTR { as_str(get(d, "Classname")?, "Classname")? } else { String::new() },
            is_output: py_bool(get(d, "Is Output")?),
        })
    }
    fn write(&self, w: &mut Writer, ty: usize) -> Result<()> {
        let o = w.add_string(&self.name) as i64;
        w.u32(if self.is_output { o | 0x80000000 } else { o })?;
        if ty == PTR { w.str_off(&self.classname)?; }
        Ok(())
    }
}

impl ParamSet {
    fn read(r: &mut Reader, end: usize, multi: &[Source]) -> Result<ParamSet> {
        let mut offs = Vec::new();
        for _ in 0..6 { offs.push((r.u32()? as i64, r.u32()? as i64)); }
        let mut p = ParamSet::default();
        for t in 0..6 {
            let out_end = if t < 5 { offs[t + 1].0 } else { end as i64 };
            let save = r.tell();
            r.seek(offs[t].0 as usize);
            let n = (offs[t].1 - offs[t].0) / INPUT_SIZE[t] as i64;
            for _ in 0..n.max(0) { p.inputs[t].push(Input::read(r, t, multi)?); }
            r.seek(offs[t].1 as usize);
            let n = (out_end - offs[t].1) / if t == PTR { 8 } else { 4 };
            for _ in 0..n.max(0) { p.outputs[t].push(Output::read(r, t)?); }
            r.seek(save);
        }
        Ok(p)
    }
    fn as_dict(&self) -> Result<Value> {
        let mut ins = Vec::new();
        let mut outs = Vec::new();
        for t in 0..6 {
            if !self.inputs[t].is_empty() {
                let mut l = Vec::new();
                for i in &self.inputs[t] { l.push(i.as_dict(t)?); }
                ins.push((PARAM_TYPES[t], Value::Array(l)));
            }
        }
        for t in 0..6 {
            if !self.outputs[t].is_empty() {
                outs.push((PARAM_TYPES[t], Value::Array(self.outputs[t].iter().map(|o| o.as_dict(t)).collect())));
            }
        }
        Ok(obj(vec![("Inputs", obj(ins)), ("Outputs", obj(outs))]))
    }
    fn from_dict(d: &Value) -> Result<ParamSet> {
        let mut p = ParamSet::default();
        let ins = get(d, "Inputs")?;
        let outs = get(d, "Outputs")?;
        for t in 0..6 {
            if let Some(l) = ins.get(PARAM_TYPES[t]) {
                for x in l.as_array().ok_or_else(|| anyhow!("inputs must be a list"))? { p.inputs[t].push(Input::from_dict(x, t)?); }
            }
            if let Some(l) = outs.get(PARAM_TYPES[t]) {
                for x in l.as_array().ok_or_else(|| anyhow!("outputs must be a list"))? { p.outputs[t].push(Output::from_dict(x, t)?); }
            }
        }
        Ok(p)
    }
    fn write(&self, w: &mut Writer, multi: &[Source]) -> Result<()> {
        let mut off = w.tell() + 0x30;
        for t in 0..6 {
            w.u32(off as i64)?;
            off += self.inputs[t].len() * INPUT_SIZE[t];
            w.u32(off as i64)?;
            off += self.outputs[t].len() * if t == PTR { 8 } else { 4 };
        }
        for t in 0..6 {
            for i in &self.inputs[t] { i.write(w, t, multi)?; }
            for o in &self.outputs[t] { o.write(w, t)?; }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- properties

#[derive(Clone, Debug)]
pub struct Property { pub name: String, pub classname: String, pub flags: u32, pub default: PV }

#[derive(Clone, Debug, Default)]
pub struct PropertySet(pub [Vec<Property>; 6]);

impl Property {
    fn read(r: &mut Reader, ty: usize) -> Result<Property> {
        let name = r.str_off()?;
        let classname = if ty == PTR { r.str_off()? } else { String::new() };
        let flags = r.u32()?;
        let default = read_value(r, ty, false)?;
        Ok(Property { name, classname, flags, default })
    }
    fn as_dict(&self, ty: usize) -> Result<Value> {
        let mut items = vec![("Name", Value::String(self.name.clone()))];
        if ty == PTR { items.push(("Classname", Value::String(self.classname.clone()))); }
        items.push(("Default Value", self.default.to_value()?));
        flag_dict(self.flags, &mut items);
        Ok(obj(items))
    }
    fn from_dict(d: &Value, ty: usize) -> Result<Property> {
        Ok(Property {
            name: as_str(get(d, "Name")?, "Name")?,
            classname: if ty == PTR { as_str(get(d, "Classname")?, "Classname")? } else { String::new() },
            default: pv_from_dict(get(d, "Default Value")?, ty, "Pointer properties")?,
            flags: flag_from_dict(d)?,
        })
    }
    fn write(&self, w: &mut Writer, ty: usize) -> Result<()> {
        w.str_off(&self.name)?;
        if ty == PTR { w.str_off(&self.classname)?; }
        w.u32(self.flags as i64)?;
        write_value(w, ty, &self.default, false)
    }
}

impl PropertySet {
    fn read(r: &mut Reader, end: usize) -> Result<PropertySet> {
        let mut offs = Vec::new();
        for _ in 0..6 { offs.push(r.u32()? as i64); }
        let mut p = PropertySet::default();
        for t in 0..6 {
            let e = if t < 5 { offs[t + 1] } else { end as i64 };
            let save = r.tell();
            r.seek(offs[t] as usize);
            for _ in 0..((e - offs[t]) / PROP_SIZE[t] as i64).max(0) { p.0[t].push(Property::read(r, t)?); }
            r.seek(save);
        }
        Ok(p)
    }
    fn as_dict(&self) -> Result<Value> {
        let mut items = Vec::new();
        for t in 0..6 {
            if !self.0[t].is_empty() {
                let mut l = Vec::new();
                for p in &self.0[t] { l.push(p.as_dict(t)?); }
                items.push((PARAM_TYPES[t], Value::Array(l)));
            }
        }
        Ok(obj(items))
    }
    fn from_dict(d: &Value) -> Result<PropertySet> {
        let mut p = PropertySet::default();
        for t in 0..6 {
            if let Some(l) = d.get(PARAM_TYPES[t]) {
                for x in l.as_array().ok_or_else(|| anyhow!("properties must be a list"))? { p.0[t].push(Property::from_dict(x, t)?); }
            }
        }
        Ok(p)
    }
    fn slice(&self, t: usize, base: u32, count: u32) -> Vec<Property> { py_slice(&self.0[t], base as i64, base as i64 + count as i64) }
}

// ---------------------------------------------------------------- blackboard

#[derive(Clone, Debug)]
pub struct BBParam { pub name: String, pub notes: String, pub file_ref: String, pub inherit: usize, pub default: PV }

#[derive(Clone, Debug, Default)]
pub struct Blackboard(pub [Vec<BBParam>; 7]);

fn bb_supported(t: usize, version: u32) -> bool { !(version < 0x408 && t == 2) }

fn splitext(p: &str) -> (&str, &str) {
    let base_start = p.rfind(['/', '\\']).map(|i| i + 1).unwrap_or(0);
    let base = &p[base_start..];
    match base.rfind('.') {
        Some(i) if base[..i].chars().any(|c| c != '.') => (&p[..base_start + i], &p[base_start + i..]),
        _ => (p, ""),
    }
}

impl Blackboard {
    fn read(r: &mut Reader, version: u32) -> Result<Blackboard> {
        let mut hdr = [(0u16, 0u16, 0u16); 7];
        for t in 0..7 {
            if bb_supported(t, version) {
                hdr[t] = (r.u16()?, r.u16()?, r.u16()?);
                r.u16()?;
            }
        }
        let mut info = Vec::new();
        for t in 0..7 {
            let mut l = Vec::new();
            for _ in 0..hdr[t].0 {
                let flags = r.u32()?;
                let name = r.string(flags & 0x3fffff)?;
                let notes = r.str_off()?;
                let inherit = ((flags >> 0x16) & 3) as usize;
                if inherit > 2 { bail!("3 is not a valid InheritMode"); }
                let fref: i64 = if flags >> 0x1f != 0 { ((flags >> 0x18) & 0x7f) as i64 } else { -1 };
                l.push((fref, name, notes, inherit));
            }
            info.push(l);
        }
        let base = r.tell();
        let fref_off = base + hdr[5].2 as usize + hdr[5].0 as usize * 0xc;
        let mut bb = Blackboard::default();
        for t in 0..7 {
            let save = r.tell();
            r.seek(base + hdr[t].2 as usize);
            for (fref, name, notes, inherit) in &info[t] {
                let default = match t {
                    0 => PV::Str(r.str_off()?),
                    1 => PV::Int(r.s32()? as i64),
                    2 => PV::Int(r.u32()? as i64),
                    3 => PV::Float(r.f32()? as f64),
                    4 => PV::Bool(r.u32()? != 0),
                    5 => PV::vec3(r.vec3()?)?,
                    _ => PV::None,
                };
                let mut file_ref = String::new();
                if *fref != -1 {
                    let s2 = r.tell();
                    r.seek(fref_off + 0x10 * *fref as usize);
                    file_ref = r.str_off()?;
                    r.seek(s2);
                }
                bb.0[t].push(BBParam { name: name.clone(), notes: notes.clone(), file_ref, inherit: *inherit, default });
            }
            r.seek(save);
        }
        Ok(bb)
    }
    fn as_dict(&self) -> Result<Value> {
        let mut items = Vec::new();
        for t in 0..7 {
            if self.0[t].is_empty() { continue; }
            let mut l = Vec::new();
            for (i, p) in self.0[t].iter().enumerate() {
                let mut it = vec![
                    ("Blackboard Index", Value::from(i as i64)),
                    ("Name", Value::String(p.name.clone())),
                    ("Notes", Value::String(p.notes.clone())),
                ];
                if !p.file_ref.is_empty() { it.push(("Source File", Value::String(p.file_ref.clone()))); }
                it.push(("Inherit Mode", Value::String(INHERIT[p.inherit].into())));
                it.push(("Default Value", p.default.to_value()?));
                l.push(obj(it));
            }
            items.push((BB_TYPES[t], Value::Array(l)));
        }
        Ok(obj(items))
    }
    fn from_dict(d: &Value) -> Result<Blackboard> {
        let mut bb = Blackboard::default();
        for t in 0..7 {
            let Some(l) = d.get(BB_TYPES[t]) else { continue };
            for x in l.as_array().ok_or_else(|| anyhow!("blackboard entries must be a list"))? {
                let dv = get(x, "Default Value")?;
                let default = match t {
                    0 => PV::Str(py_str(dv)?),
                    1 | 2 => PV::Int(py_int(dv)?),
                    3 => PV::Float(py_float(dv)?),
                    4 => PV::Bool(py_bool(dv)),
                    5 => PV::Vec3(dv.as_array().cloned().ok_or_else(|| anyhow!("vector default must be a list"))?),
                    _ => { if !dv.is_null() { bail!("Pointer params must have a default value of null"); } PV::None }
                };
                bb.0[t].push(BBParam {
                    name: as_str(get(x, "Name")?, "Name")?,
                    notes: as_str(get(x, "Notes")?, "Notes")?,
                    file_ref: match x.get("Source File") { Some(s) => as_str(s, "Source File")?, None => String::new() },
                    inherit: index_of(&INHERIT, &as_str(get(x, "Inherit Mode")?, "Inherit Mode")?, "InheritMode")?,
                    default,
                });
            }
        }
        Ok(bb)
    }
    fn calc_size(&self, version: u32) -> usize {
        let mut refs: Vec<&str> = Vec::new();
        let mut total = 0;
        for t in 0..7 {
            if !bb_supported(t, version) { continue; }
            for p in &self.0[t] {
                let extra = if t == 5 { 0xc } else if t == 6 { 0 } else { 4 };
                if !p.file_ref.is_empty() && !refs.contains(&p.file_ref.as_str()) {
                    refs.push(&p.file_ref);
                    total += 0x18 + extra;
                } else { total += 8 + extra; }
            }
        }
        total
    }
    fn write(&self, w: &mut Writer, version: u32) -> Result<()> {
        let (mut index, mut pos) = (0i64, 0i64);
        for t in 0..7 {
            if !bb_supported(t, version) { continue; }
            let n = self.0[t].len() as i64;
            w.u16(n)?; w.u16(index)?; index += n; w.u16(pos)?;
            if t == 5 { pos += 0xc * n; } else if t != 6 { pos += 4 * n; }
            w.u16(0)?;
        }
        let mut refs: Vec<String> = Vec::new();
        for t in 0..7 {
            if !bb_supported(t, version) { continue; }
            for p in &self.0[t] {
                let mut o = w.add_string(&p.name) as i64;
                if !p.file_ref.is_empty() {
                    if !refs.contains(&p.file_ref) { refs.push(p.file_ref.clone()); }
                    let i = refs.iter().position(|x| *x == p.file_ref).unwrap() as i64;
                    o |= (1 << 0x1f) | (i << 0x18) | ((p.inherit as i64) << 0x16);
                } else { o |= (p.inherit as i64) << 0x16; }
                w.u32(o)?;
                w.str_off(&p.notes)?;
            }
        }
        for t in 0..7 {
            if !bb_supported(t, version) { continue; }
            for p in &self.0[t] {
                match t {
                    0 => match &p.default { PV::Str(s) => w.str_off(s)?, _ => bail!("string default expected") },
                    1 => match &p.default { PV::Int(i) => w.s32(*i)?, _ => bail!("int default expected") },
                    2 => match &p.default { PV::Int(i) => w.u32(*i)?, _ => bail!("int default expected") },
                    3 => match &p.default { PV::Float(f) => w.f32(*f)?, _ => bail!("float default expected") },
                    4 => match &p.default { PV::Bool(b) => w.u32(*b as i64)?, _ => bail!("bool default expected") },
                    5 => w.vec3(&p.default.vec_floats()?)?,
                    _ => {}
                }
            }
        }
        for f in &refs {
            w.str_off(f)?;
            w.u32(murmur3(f) as i64)?;
            let base = &f[f.rfind(['/', '\\']).map(|i| i + 1).unwrap_or(0)..];
            w.u32(murmur3(splitext(base).0) as i64)?;
            w.u32(murmur3(&splitext(f).1.replace('.', "")) as i64)?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- nodes

#[derive(Clone, Debug, PartialEq)]
pub struct Transition { pub ty: i64, pub post_calc: bool, pub name: String }

#[derive(Clone, Debug)]
pub enum Plug {
    Generic { node: i64, name: String },
    BoolSelIn { node: i64, name: String, unk0: i64, unk1: i64 },
    F32SelIn { node: i64, name: String, unk0: i64, unk1: f64 },
    Child { node: i64, name: String },
    S32Sel { node: i64, name: String, condition: i64, is_default: bool, bb: i64 },
    F32Sel { node: i64, name: String, cmin: f64, bbmin: i64, cmax: f64, bbmax: i64, is_default: bool },
    StrSel { node: i64, name: String, condition: String, is_default: bool, bb: i64 },
    RandSel { node: i64, name: String, bb: i64, weight: f64 },
    Bsa { node: i64, name: String, bb: i64, value: i64 },
    Trans { node: i64, t: Transition },
    StrIn { node: i64, name: String, unknown: i64, default: String, extra: bool },
    S32In { node: i64, name: String, unknown: i64, default: i64, extra: bool },
}

const OTHER: &str = "その他";

impl Plug {
    fn size(&self) -> usize {
        match self {
            Plug::Generic { .. } | Plug::Child { .. } | Plug::Trans { .. } => 8,
            Plug::F32Sel { .. } => 0x28,
            Plug::StrIn { extra, .. } | Plug::S32In { extra, .. } => if *extra { 0x10 } else { 8 },
            _ => 0x10,
        }
    }
    fn as_dict(&self) -> Result<Value> {
        let n = |x: &i64| Value::from(*x);
        let s = |x: &String| Value::String(x.clone());
        Ok(match self {
            Plug::Generic { node, name } | Plug::Child { node, name } => obj(vec![("Node Index", n(node)), ("Name", s(name))]),
            Plug::BoolSelIn { node, name, unk0, unk1 } => obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Unknown 1", n(unk0)), ("Unknown 2", n(unk1))]),
            Plug::F32SelIn { node, name, unk0, unk1 } => obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Unknown 1", n(unk0)), ("Unknown 2", fnum(*unk1)?)]),
            Plug::S32Sel { node, name, condition, is_default, bb } => {
                if *is_default { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Is Default", Value::Bool(true))]) }
                else if *bb == -1 { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Condition", n(condition))]) }
                else { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Blackboard Index", n(bb)), ("Default Condition", n(condition))]) }
            }
            Plug::F32Sel { node, name, cmin, bbmin, cmax, bbmax, is_default } => {
                if *is_default { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Is Default", Value::Bool(true))]) }
                else {
                    let mut it = vec![("Node Index", n(node)), ("Name", s(name))];
                    if *bbmin == -1 { it.push(("Condition Min", fnum(*cmin)?)); } else { it.push(("Condition Min Blackboard Index", n(bbmin))); }
                    if *bbmax == -1 { it.push(("Condition Max", fnum(*cmax)?)); } else { it.push(("Condition Max Blackboard Index", n(bbmax))); }
                    obj(it)
                }
            }
            Plug::StrSel { node, name, condition, is_default, bb } => {
                if *is_default { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Is Default", Value::Bool(true))]) }
                else if *bb == -1 { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Condition", s(condition))]) }
                else { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Blackboard Index", n(bb)), ("Default Condition", s(condition))]) }
            }
            Plug::RandSel { node, name, bb, weight } => {
                if *bb == -1 { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Weight", fnum(*weight)?)]) }
                else { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Blackboard Index", n(bb)), ("Default Weight", fnum(*weight)?)]) }
            }
            Plug::Bsa { node, name, bb, value } => {
                if *bb < 0 { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Child Enum Value", n(value))]) }
                else { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Child Enum BB Index", n(bb))]) }
            }
            Plug::Trans { node, t } => {
                let mut it = vec![("Node Index", n(node)), ("Transition Type", n(&t.ty)), ("Update Post Calc", Value::Bool(t.post_calc))];
                if t.ty == 0 { it.push(("Transition Name", s(&t.name))); }
                obj(it)
            }
            Plug::StrIn { node, name, unknown, default, extra } => {
                if *extra { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Unknown", n(unknown)), ("Default Value", s(default))]) }
                else { obj(vec![("Node Index", n(node)), ("Name", s(name))]) }
            }
            Plug::S32In { node, name, unknown, default, extra } => {
                if *extra { obj(vec![("Node Index", n(node)), ("Name", s(name)), ("Unknown", n(unknown)), ("Default Value", n(default))]) }
                else { obj(vec![("Node Index", n(node)), ("Name", s(name))]) }
            }
        })
    }
    fn write(&self, w: &mut Writer, transitions: &[Transition]) -> Result<()> {
        let head = |w: &mut Writer, node: &i64, name: &str| -> Result<()> { w.s32(*node)?; w.str_off(name) };
        match self {
            Plug::Generic { node, name } | Plug::Child { node, name } => head(w, node, name)?,
            Plug::BoolSelIn { node, name, unk0, unk1 } => { head(w, node, name)?; w.u32(*unk0)?; w.u32(*unk1)?; }
            Plug::F32SelIn { node, name, unk0, unk1 } => { head(w, node, name)?; w.u32(*unk0)?; w.f32(*unk1)?; }
            Plug::S32Sel { node, name, condition, is_default, bb } => {
                head(w, node, name)?;
                if *bb != -1 { w.s16(*bb)?; w.u16(0x8000)?; } else { w.u32(0)?; }
                if *is_default { w.u32(0)?; } else { w.s32(*condition)?; }
            }
            Plug::F32Sel { node, name, cmin, bbmin, cmax, bbmax, is_default } => {
                head(w, node, name)?;
                if *is_default { w.zeros(0x20); }
                else {
                    if *bbmin != -1 { w.s16(*bbmin)?; w.u16(0x8000)?; w.u32(0)?; } else { w.u32(0)?; w.f32(*cmin)?; }
                    if *bbmax != -1 { w.s16(*bbmax)?; w.u16(0x8000)?; w.u32(0)?; } else { w.u32(0)?; w.f32(*cmax)?; }
                    w.zeros(0x10);
                }
            }
            Plug::StrSel { node, name, condition, is_default, bb } => {
                head(w, node, name)?;
                if *bb != -1 { w.s16(*bb)?; w.u16(0x8000)?; } else { w.u32(0)?; }
                if *is_default { w.str_off(OTHER)?; } else { w.str_off(condition)?; }
            }
            Plug::RandSel { node, name, bb, weight } => {
                head(w, node, name)?;
                if *bb != -1 { w.s16(*bb)?; w.u16(0x8000)?; } else { w.u32(0)?; }
                w.f32(*weight)?;
            }
            Plug::Bsa { node, name, bb, value } => {
                head(w, node, name)?;
                if *bb < 0 { w.u32(0)?; w.u32(*value)?; } else { w.u32(*bb | 0x8000000)?; w.u32(0)?; }
            }
            Plug::Trans { node, t } => {
                w.s32(*node)?;
                let i = transitions.iter().position(|x| x == t).ok_or_else(|| anyhow!("transition not in list"))?;
                w.u32(i as i64)?;
            }
            Plug::StrIn { node, name, unknown, default, extra } => { head(w, node, name)?; if *extra { w.u32(*unknown)?; w.str_off(default)?; } }
            Plug::S32In { node, name, unknown, default, extra } => { head(w, node, name)?; if *extra { w.u32(*unknown)?; w.s32(*default)?; } }
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Attachment { pub name: String, pub debug: i64, pub props: PropertySet }

impl Attachment {
    fn as_dict(&self) -> Result<Value> {
        Ok(obj(vec![("Name", Value::String(self.name.clone())), ("Debug", Value::from(self.debug)), ("Properties", self.props.as_dict()?)]))
    }
    fn from_dict(d: &Value) -> Result<Attachment> {
        Ok(Attachment { name: as_str(get(d, "Name")?, "Name")?, debug: py_int(get(d, "Debug")?)?, props: PropertySet::from_dict(get(d, "Properties")?)? })
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub ty: u16,
    pub index: i64,
    pub name: String,
    pub guid: String,
    pub flags: u8,
    pub queries: Vec<i64>,
    pub attachments: Vec<Attachment>,
    pub props: PropertySet,
    pub params: ParamSet,
    pub actions: Vec<(String, String)>,
    pub plugs: [Vec<Plug>; 10],
}

impl Node {
    fn read_plug(&self, r: &mut Reader, version: u32, pt: usize, is_last: bool, transitions: &[Transition]) -> Result<Plug> {
        let node = r.s32()? as i64;
        Ok(match pt {
            0 => {
                let name = r.str_off()?;
                match self.ty {
                    T_BOOLSEL => Plug::BoolSelIn { node, name, unk0: r.u32()? as i64, unk1: r.u32()? as i64 },
                    T_F32SEL => Plug::F32SelIn { node, name, unk0: r.u32()? as i64, unk1: r.f32()? as f64 },
                    T_EXPR => s32_in(r, version, node, name)?,
                    _ => Plug::Generic { node, name },
                }
            }
            2 => {
                let name = r.str_off()?;
                match self.ty {
                    T_S32SEL => {
                        let idx = r.s16()? as i64; let flag = r.u16()?;
                        let bb = if flag >> 0xf != 0 { idx } else { -1 };
                        if is_last {
                            let v = r.s32()?;
                            if v != 0 { bail!("S32SelectorPlug expected empty padding for default case, got {v}"); }
                            Plug::S32Sel { node, name, condition: 0, is_default: true, bb }
                        } else { Plug::S32Sel { node, name, condition: r.s32()? as i64, is_default: false, bb } }
                    }
                    T_F32SEL => {
                        if is_last { Plug::F32Sel { node, name, cmin: 0.0, bbmin: -1, cmax: 0.0, bbmax: -1, is_default: true } }
                        else {
                            let mut one = |r: &mut Reader| -> Result<(f64, i64)> {
                                let idx = r.s16()? as i64; let flag = r.u16()?;
                                if flag >> 0xf != 0 { r.f32()?; Ok((0.0, idx)) } else { Ok((r.f32()? as f64, -1)) }
                            };
                            let (cmin, bbmin) = one(r)?;
                            let (cmax, bbmax) = one(r)?;
                            Plug::F32Sel { node, name, cmin, bbmin, cmax, bbmax, is_default: false }
                        }
                    }
                    T_STRSEL => {
                        let idx = r.s16()? as i64; let flag = r.u16()?;
                        let bb = if flag >> 0xf != 0 { idx } else { -1 };
                        if is_last {
                            let s = r.str_off()?;
                            if s != OTHER { bail!("StringSelectorPlug expected \"その他\" as default case string, got \"{s}\""); }
                            Plug::StrSel { node, name, condition: String::new(), is_default: true, bb }
                        } else { Plug::StrSel { node, name, condition: r.str_off()?, is_default: false, bb } }
                    }
                    T_RANDSEL => {
                        let idx = r.s16()? as i64; let flag = r.u16()?;
                        Plug::RandSel { node, name, bb: if flag >> 0xf != 0 { idx } else { -1 }, weight: r.f32()? as f64 }
                    }
                    _ if self.name == "SelectorBSABrainVerbUpdater" || self.name == "SelectorBSAFormChangeUpdater" => {
                        let f = r.u32()?;
                        if (f >> 0x1f) & 1 != 0 { r.u32()?; Plug::Bsa { node, name, bb: (f & 0xffff) as i64, value: 0 } }
                        else { Plug::Bsa { node, name, bb: -1, value: r.u32()? as i64 } }
                    }
                    _ => Plug::Child { node, name },
                }
            }
            3 => {
                let i = r.u32()? as usize;
                Plug::Trans { node, t: transitions.get(i).cloned().ok_or_else(|| anyhow!("TransitionPlug has out-of-bounds entry index: {i}"))? }
            }
            4 => {
                let name = r.str_off()?;
                if self.ty == T_STRSEL || self.ty == T_EXPR {
                    if version < 0x407 { Plug::StrIn { node, name, unknown: 0, default: String::new(), extra: false } }
                    else { Plug::StrIn { node, name, unknown: r.u32()? as i64, default: r.str_off()?, extra: true } }
                } else { Plug::Generic { node, name } }
            }
            5 => {
                let name = r.str_off()?;
                if self.ty == T_S32SEL || self.ty == T_EXPR { s32_in(r, version, node, name)? } else { Plug::Generic { node, name } }
            }
            _ => bail!("Unsupported plug type: {}", PLUG_TYPES[pt]),
        })
    }

    fn plug_from_dict(&self, d: &Value, pt: usize) -> Result<Plug> {
        let node = py_int(get(d, "Node Index")?)?;
        let name = || -> Result<String> { as_str(get(d, "Name")?, "Name") };
        let s32_in = || -> Result<Plug> {
            Ok(if has(d, "Unknown") { Plug::S32In { node, name: name()?, unknown: py_int(get(d, "Unknown")?)?, default: py_int(get(d, "Default Value")?)?, extra: true } }
            else { Plug::S32In { node, name: name()?, unknown: 0, default: 0, extra: false } })
        };
        Ok(match pt {
            0 => match self.ty {
                T_BOOLSEL => Plug::BoolSelIn { node, name: name()?, unk0: py_int(get(d, "Unknown 1")?)?, unk1: py_int(get(d, "Unknown 2")?)? },
                T_F32SEL => Plug::F32SelIn { node, name: name()?, unk0: py_int(get(d, "Unknown 1")?)?, unk1: py_float(get(d, "Unknown 2")?)? },
                T_EXPR => s32_in()?,
                _ => Plug::Generic { node, name: name()? },
            },
            2 => match self.ty {
                T_S32SEL | T_STRSEL => {
                    let strsel = self.ty == T_STRSEL;
                    let (mut condition_i, mut condition_s, mut bb, mut is_default) = (0i64, String::new(), -1i64, false);
                    if let Some(c) = d.get("Condition") {
                        if strsel { condition_s = as_str(c, "Condition")?; } else { condition_i = py_int(c)?; }
                    } else if let Some(c) = d.get("Default Condition") {
                        if strsel { condition_s = as_str(c, "Default Condition")?; } else { condition_i = py_int(c)?; }
                        bb = py_int(get(d, "Blackboard Index")?)?;
                    } else { is_default = py_bool(get(d, "Is Default")?); }
                    if strsel { Plug::StrSel { node, name: name()?, condition: condition_s, is_default, bb } }
                    else { Plug::S32Sel { node, name: name()?, condition: condition_i, is_default, bb } }
                }
                T_F32SEL => {
                    let (mut cmin, mut bbmin, mut cmax, mut bbmax, mut is_default) = (0.0, -1, 0.0, -1, false);
                    if let Some(x) = d.get("Is Default") { is_default = py_bool(x); }
                    else {
                        if let Some(x) = d.get("Condition Min") { cmin = py_float(x)?; } else { bbmin = py_int(get(d, "Condition Min Blackboard Index")?)?; }
                        if let Some(x) = d.get("Condition Max") { cmax = py_float(x)?; } else { bbmax = py_int(get(d, "Condition Max Blackboard Index")?)?; }
                    }
                    Plug::F32Sel { node, name: name()?, cmin, bbmin, cmax, bbmax, is_default }
                }
                T_RANDSEL => {
                    if let Some(x) = d.get("Weight") { Plug::RandSel { node, name: name()?, bb: -1, weight: py_float(x)? } }
                    else { Plug::RandSel { node, name: name()?, bb: py_int(get(d, "Blackboard Index")?)?, weight: py_float(get(d, "Default Weight")?)? } }
                }
                _ if self.name == "SelectorBSABrainVerbUpdater" || self.name == "SelectorBSAFormChangeUpdater" => {
                    if let Some(x) = d.get("Child Enum Value") { Plug::Bsa { node, name: name()?, bb: -1, value: py_int(x)? } }
                    else { Plug::Bsa { node, name: name()?, bb: py_int(get(d, "Child Enum BB Index")?)?, value: 0 } }
                }
                _ => Plug::Child { node, name: name()? },
            },
            3 => {
                let ty = py_int(get(d, "Transition Type")?)?;
                let post_calc = py_bool(get(d, "Update Post Calc")?);
                let name = match d.get("Transition Name") { Some(x) => as_str(x, "Transition Name")?, None => String::new() };
                Plug::Trans { node, t: Transition { ty, post_calc, name } }
            }
            4 => {
                if self.ty == T_STRSEL || self.ty == T_EXPR {
                    if has(d, "Unknown") { Plug::StrIn { node, name: name()?, unknown: py_int(get(d, "Unknown")?)?, default: as_str(get(d, "Default Value")?, "Default Value")?, extra: true } }
                    else { Plug::StrIn { node, name: name()?, unknown: 0, default: String::new(), extra: false } }
                } else { Plug::Generic { node, name: name()? } }
            }
            5 => if self.ty == T_S32SEL || self.ty == T_EXPR { s32_in()? } else { Plug::Generic { node, name: name()? } },
            _ => bail!("Unsupported plug type: {}", PLUG_TYPES[pt]),
        })
    }

    fn as_dict(&self) -> Result<Value> {
        let mut atts = Vec::new();
        for a in &self.attachments { atts.push(a.as_dict()?); }
        let mut flags = Vec::new();
        for (bit, n) in [(1u8, "Is Query"), (2, "Is Module"), (4, "Is Root Node"), (8, "Use MultiParam Type 2")] {
            if self.flags & bit != 0 { flags.push(Value::String(n.into())); }
        }
        let mut plugs = Vec::new();
        for pt in 0..10 {
            if self.plugs[pt].is_empty() { continue; }
            let mut l = Vec::new();
            for p in &self.plugs[pt] { l.push(p.as_dict()?); }
            plugs.push((PLUG_TYPES[pt], Value::Array(l)));
        }
        Ok(obj(vec![
            ("Node Type", Value::String(node_type_name(self.ty).into())),
            ("Node Index", Value::from(self.index)),
            ("Name", Value::String(self.name.clone())),
            ("GUID", Value::String(self.guid.clone())),
            ("Flags", Value::Array(flags)),
            ("Queries", Value::Array(self.queries.iter().map(|q| Value::from(*q)).collect())),
            ("Attachments", Value::Array(atts)),
            ("Properties", self.props.as_dict()?),
            ("Parameters", self.params.as_dict()?),
            ("XLink Actions", Value::Array(self.actions.iter().map(|(s, a)| obj(vec![("Action Slot", Value::String(s.clone())), ("Action", Value::String(a.clone()))])).collect())),
            ("Plugs", obj(plugs)),
        ]))
    }

    fn from_dict(d: &Value, index: usize) -> Result<Node> {
        if d.get("State Info").is_some() { bail!("node state info is not supported (format older than 0x407)"); }
        let fl = get(d, "Flags")?;
        let mut flags = 0u8;
        for (bit, n) in [(1u8, "Is Query"), (2, "Is Module"), (4, "Is Root Node"), (8, "Use MultiParam Type 2")] {
            if list_contains(fl, n) { flags |= bit; }
        }
        let mut node = Node {
            ty: node_type_value(&as_str(get(d, "Node Type")?, "Node Type")?)?,
            index: index as i64,
            name: as_str(get(d, "Name")?, "Name")?,
            guid: as_str(get(d, "GUID")?, "GUID")?,
            flags,
            queries: list(d, "Queries")?.iter().map(py_int).collect::<Result<_>>()?,
            attachments: list(d, "Attachments")?.iter().map(Attachment::from_dict).collect::<Result<_>>()?,
            props: PropertySet::from_dict(get(d, "Properties")?)?,
            params: ParamSet::from_dict(get(d, "Parameters")?)?,
            actions: list(d, "XLink Actions")?.iter().map(|a| Ok((as_str(get(a, "Action Slot")?, "Action Slot")?, as_str(get(a, "Action")?, "Action")?))).collect::<Result<_>>()?,
            plugs: Default::default(),
        };
        let plugs = get(d, "Plugs")?;
        for pt in 0..10 {
            let Some(l) = plugs.get(PLUG_TYPES[pt]) else { continue };
            let mut v = Vec::new();
            for p in l.as_array().ok_or_else(|| anyhow!("plugs must be a list"))? { v.push(node.plug_from_dict(p, pt)?); }
            node.plugs[pt] = v;
        }
        Ok(node)
    }
}

fn s32_in(r: &mut Reader, version: u32, node: i64, name: String) -> Result<Plug> {
    if version < 0x407 { return Ok(Plug::S32In { node, name, unknown: 0, default: 0, extra: false }); }
    Ok(Plug::S32In { node, name, unknown: r.u32()? as i64, default: r.s32()? as i64, extra: true })
}

// ---------------------------------------------------------------- file

#[derive(Clone, Debug)]
pub struct Command { pub name: String, pub guid: String, pub root: i64, pub secondary: i64 }

#[derive(Clone, Debug)]
pub struct Module { pub path: String, pub category: String, pub instances: i64 }

#[derive(Clone, Debug)]
pub struct Replacement { pub ty: usize, pub node: i64, pub replace: i64, pub new: i64 }

#[derive(Clone, Debug)]
pub struct Unknown58 { pub description: String, pub unk04: i64, pub unk08: i64, pub unk0c: i64 }

#[derive(Clone, Debug)]
pub struct Ainb {
    pub version: u32,
    pub filename: String,
    pub category: String,
    pub commands: Vec<Command>,
    pub nodes: Vec<Node>,
    pub blackboard: Option<Blackboard>,
    pub expressions: Option<ExpressionModule>,
    pub replacements: Vec<Replacement>,
    pub modules: Vec<Module>,
    pub unk58: Option<Unknown58>,
    pub bb_id: i64,
    pub parent_bb_id: i64,
    pub has_6c: bool,
}

impl Ainb {
    pub fn from_binary(data: &[u8]) -> Result<Ainb> {
        let mut r = Reader::new(data);
        if r.bytes(4)? != b"AIB " { bail!("Invalid AINB file magic"); }
        let version = r.u32()?;
        if version != 0x407 && version != 0x408 { bail!("Unsupported AINB version: {version:#x}"); }
        let mut h = [0u32; 8];
        for x in h.iter_mut() { *x = r.u32()?; }
        let (filename_off, command_count, node_count, _query_count, attachment_count, _output_count, bb_off, pool_off) = (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        r.init_pool(pool_off as usize)?;
        let filename = r.string(filename_off)?;
        let mut o = [0u32; 19];
        for x in o.iter_mut() { *x = r.u32()?; }
        let [enum_off, prop_off, trans_off, io_off, multi_off, att_off, att_idx_off, expr_off, repl_off, query_off, _x50, _x54, x58, module_off, cat_off, _cat, action_off, x6c, bbid_off] = o;
        let category = r.string(cat_off)?;
        let mut commands = Vec::new();
        for _ in 0..command_count {
            let name = r.str_off()?;
            let guid = r.guid()?;
            let root = r.u16()? as i64;
            let secondary = r.u16()? as i64 - 1;
            commands.push(Command { name, guid, root, secondary });
        }
        let node_off = r.tell();
        r.seek(enum_off as usize);
        let n = r.u32()?;
        for _ in 0..n { r.u32()?; r.str_off()?; r.str_off()?; }
        r.seek(bb_off as usize);
        let blackboard = Some(Blackboard::read(&mut r, version)?);
        let expressions = if expr_off != 0 {
            let s = data.get(expr_off as usize..module_off as usize).ok_or_else(|| anyhow!("expression section out of range"))?;
            Some(ExpressionModule::from_binary(s)?)
        } else { None };
        r.seek(prop_off as usize);
        let props = PropertySet::read(&mut r, io_off as usize)?;
        r.seek(att_off as usize);
        let mut attachments = Vec::new();
        for _ in 0..attachment_count {
            let name = r.str_off()?;
            let off = r.u32()?;
            r.u16()?; r.u16()?;
            r.u32()?; // name hash (0x407+)
            let save = r.tell();
            r.seek(off as usize);
            let debug = r.u32()? as i64;
            let mut ps = PropertySet::default();
            for t in 0..6 { let b = r.u32()?; let c = r.u32()?; ps.0[t] = props.slice(t, b, c); }
            r.seek(save);
            attachments.push(Attachment { name, debug, props: ps });
        }
        r.seek(att_idx_off as usize);
        let mut att_idx = Vec::new();
        for _ in 0..((att_off as i64 - att_idx_off as i64) / 4).max(0) { att_idx.push(r.u32()? as usize); }
        r.seek(multi_off as usize);
        let mut multi = Vec::new();
        for _ in 0..((trans_off as i64 - multi_off as i64) / 8).max(0) { multi.push(Source::read(&mut r)?); }
        r.seek(io_off as usize);
        let io = ParamSet::read(&mut r, multi_off as usize, &multi)?;
        let mut transitions = Vec::new();
        if trans_off < query_off {
            r.seek(trans_off as usize);
            let mut offs = vec![r.u32()? as usize];
            while r.tell() < offs[0] { offs.push(r.u32()? as usize); }
            for off in offs {
                r.seek(off);
                let f = r.u32()?;
                let ty = (f & 0xff) as i64;
                let post_calc = (f >> 0x1f) & 1 != 0;
                let name = if ty == 0 { r.str_off()? } else { String::new() };
                transitions.push(Transition { ty, post_calc, name });
            }
        }
        let mut queries = Vec::new();
        let end = if expr_off != 0 { expr_off } else { module_off };
        if query_off < end {
            r.seek(query_off as usize);
            for _ in 0..((end - query_off) / 4) { queries.push(r.u16()? as i64); r.u16()?; }
        }
        let mut actions: HashMap<i64, Vec<(String, String)>> = HashMap::new();
        r.seek(action_off as usize);
        let n = r.u32()?;
        for _ in 0..n {
            let idx = r.s32()? as i64;
            let a = (r.str_off()?, r.str_off()?);
            actions.entry(idx).or_default().push(a);
        }
        r.seek(module_off as usize);
        let n = r.u32()?;
        let mut modules = Vec::new();
        for _ in 0..n { modules.push(Module { path: r.str_off()?, category: r.str_off()?, instances: r.u32()? as i64 }); }
        r.seek(bbid_off as usize);
        let bb_id = r.u32()? as i64;
        let parent_bb_id = r.u32()? as i64;
        r.seek(repl_off as usize);
        r.u8()?; r.u8()?;
        let n = r.u16()?;
        r.s16()?; r.s16()?;
        let mut replacements = Vec::new();
        for _ in 0..n {
            let ty = r.u8()? as usize;
            if ty > 2 { bail!("{ty} is not a valid ReplacementType"); }
            r.u8()?;
            replacements.push(Replacement { ty, node: r.s16()? as i64, replace: r.s16()? as i64, new: r.s16()? as i64 });
        }
        r.seek(node_off);
        let mut nodes = Vec::new();
        for _ in 0..node_count {
            let ty = r.u16()?;
            if !NODE_TYPES.iter().any(|(_, v)| *v == ty) { bail!("{ty} is not a valid NodeType"); }
            let index = r.s16()? as i64;
            let att_count = r.u16()? as i64;
            let flags = r.u8()?;
            r.u8()?;
            let name = r.str_off()?;
            r.u32()?; // name hash
            r.u32()?; // unk1
            let param_off = r.u32()?;
            r.u16()?; r.u16()?; r.u16()?; r.u16()?;
            let base_att = r.u32()? as i64;
            let base_query = r.u16()? as i64;
            let query_count = r.u16()? as i64;
            r.u32()?; // state info offset
            let guid = r.guid()?;
            let mut node = Node {
                ty, index, name, guid, flags,
                queries: py_slice(&queries, base_query, base_query + query_count),
                attachments: Vec::new(),
                props: PropertySet::default(),
                params: ParamSet::default(),
                actions: actions.get(&index).cloned().unwrap_or_default(),
                plugs: Default::default(),
            };
            for i in py_slice(&att_idx, base_att, base_att + att_count) {
                node.attachments.push(attachments.get(i).cloned().ok_or_else(|| anyhow!("attachment index out of range"))?);
            }
            let save = r.tell();
            r.seek(param_off as usize);
            for t in 0..6 { let b = r.u32()?; let c = r.u32()?; node.props.0[t] = props.slice(t, b, c); }
            for t in 0..6 {
                let (bi, ci, bo, co) = (r.u32()? as i64, r.u32()? as i64, r.u32()? as i64, r.u32()? as i64);
                node.params.inputs[t] = py_slice(&io.inputs[t], bi, bi + ci);
                node.params.outputs[t] = py_slice(&io.outputs[t], bo, bo + co);
            }
            let mut info = Vec::new();
            for _ in 0..10 { info.push((r.u8()? as usize, r.u8()? as usize)); }
            let base = r.tell();
            for pt in 0..10 {
                r.seek(base + info[pt].1 * 4);
                let mut offs = Vec::new();
                for _ in 0..info[pt].0 { offs.push(r.u32()? as usize); }
                let n = offs.len();
                let mut v = Vec::new();
                for (i, off) in offs.into_iter().enumerate() {
                    r.seek(off);
                    v.push(node.read_plug(&mut r, version, pt, i == n - 1, &transitions)?);
                }
                node.plugs[pt] = v;
            }
            r.seek(save);
            nodes.push(node);
        }
        let qidx: Vec<i64> = nodes.iter().enumerate().filter(|(_, n)| n.flags & 1 != 0).map(|(i, _)| i as i64).collect();
        for n in nodes.iter_mut() {
            let mut q = Vec::new();
            for i in &n.queries { q.push(*qidx.get(*i as usize).ok_or_else(|| anyhow!("query index out of range"))?); }
            n.queries = q;
        }
        let unk58 = if x58 != 0 {
            r.seek(x58 as usize);
            Some(Unknown58 { description: r.str_off()?, unk04: r.u32()? as i64, unk08: r.u32()? as i64, unk0c: r.u32()? as i64 })
        } else { None };
        if x6c == 0 { bail!("AssertionError: section 0x6c missing"); }
        r.seek(x6c as usize);
        r.u32()?;
        Ok(Ainb { version, filename, category, commands, nodes, blackboard, expressions, replacements, modules, unk58, bb_id, parent_bb_id, has_6c: true })
    }

    pub fn as_dict(&self) -> Result<Value> {
        let mut nodes = Vec::new();
        for n in &self.nodes { nodes.push(n.as_dict()?); }
        let commands: Vec<Value> = self.commands.iter().map(|c| {
            let mut it = vec![("Name", Value::String(c.name.clone())), ("GUID", Value::String(c.guid.clone())), ("Root Node Index", Value::from(c.root))];
            if c.secondary >= 0 { it.push(("Secondary Root Node Index", Value::from(c.secondary))); }
            obj(it)
        }).collect();
        let repl: Vec<Value> = self.replacements.iter().map(|e| {
            let mut it = vec![("Type", Value::String(REPLACEMENT[e.ty].into())), ("Node Index", Value::from(e.node))];
            if e.ty != 2 {
                it.push(("Child Plug Index", Value::from(e.replace)));
                if e.ty == 1 { it.push(("Replacement Node Index", Value::from(e.new))); }
            } else { it.push(("Attachment Index", Value::from(e.replace))); }
            obj(it)
        }).collect();
        Ok(obj(vec![
            ("Version", Value::from(self.version as i64)),
            ("Filename", Value::String(self.filename.clone())),
            ("Category", Value::String(self.category.clone())),
            ("Blackboard ID", Value::from(self.bb_id)),
            ("Parent Blackboard ID", Value::from(self.parent_bb_id)),
            ("Commands", Value::Array(commands)),
            ("Nodes", Value::Array(nodes)),
            ("Blackboard", match &self.blackboard { Some(b) => b.as_dict()?, None => obj(vec![]) }),
            ("Expressions", match &self.expressions { Some(e) => e.as_dict()?, None => obj(vec![]) }),
            ("Replacement Table", Value::Array(repl)),
            ("Modules", Value::Array(self.modules.iter().map(|m| obj(vec![("Path", Value::String(m.path.clone())), ("Category", Value::String(m.category.clone())), ("Instance Count", Value::from(m.instances))])).collect())),
            ("Unknown Section 0x58", match &self.unk58 {
                Some(u) => obj(vec![("Description", Value::String(u.description.clone())), ("Unknown04", Value::from(u.unk04)), ("Unknown08", Value::from(u.unk08)), ("Unknown0C", Value::from(u.unk0c))]),
                None => obj(vec![]),
            }),
            ("Has Section 0x6C", Value::Bool(self.has_6c)),
        ]))
    }

    pub fn from_dict(d: &Value) -> Result<Ainb> {
        let version = py_int(get(d, "Version")?)? as u32;
        if version != 0x407 && version != 0x408 { bail!("Unsupported AINB version: {version}"); }
        let category = as_str(get(d, "Category")?, "Category")?;
        index_of(&CATEGORIES, &category, "file category")?;
        let mut commands = Vec::new();
        for c in list(d, "Commands")? {
            commands.push(Command {
                name: as_str(get(c, "Name")?, "Name")?,
                guid: as_str(get(c, "GUID")?, "GUID")?,
                root: py_int(get(c, "Root Node Index")?)?,
                secondary: match c.get("Secondary Root Node Index") { Some(x) => py_int(x)?, None => -1 },
            });
        }
        let mut nodes = Vec::new();
        for (i, n) in list(d, "Nodes")?.iter().enumerate() { nodes.push(Node::from_dict(n, i)?); }
        let blackboard = match non_empty(d, "Blackboard") { Some(b) => Some(Blackboard::from_dict(b)?), None => None };
        let expressions = match non_empty(d, "Expressions") { Some(e) => Some(ExpressionModule::from_dict(e)?), None => None };
        let mut replacements = Vec::new();
        for e in list(d, "Replacement Table")? {
            let ty = index_of(&REPLACEMENT, &as_str(get(e, "Type")?, "Type")?, "ReplacementType")?;
            let node = py_int(get(e, "Node Index")?)?;
            replacements.push(match ty {
                2 => Replacement { ty, node, replace: py_int(get(e, "Attachment Index")?)?, new: -1 },
                0 => Replacement { ty, node, replace: py_int(get(e, "Child Plug Index")?)?, new: -1 },
                _ => Replacement { ty, node, replace: py_int(get(e, "Child Plug Index")?)?, new: py_int(get(e, "Replacement Node Index")?)? },
            });
        }
        let mut modules = Vec::new();
        for m in list(d, "Modules")? {
            modules.push(Module { path: as_str(get(m, "Path")?, "Path")?, category: as_str(get(m, "Category")?, "Category")?, instances: py_int(get(m, "Instance Count")?)? });
        }
        let unk58 = match non_empty(d, "Unknown Section 0x58") {
            Some(u) => Some(Unknown58 { description: as_str(get(u, "Description")?, "Description")?, unk04: py_int(get(u, "Unknown04")?)?, unk08: py_int(get(u, "Unknown08")?)?, unk0c: py_int(get(u, "Unknown0C")?)? }),
            None => None,
        };
        Ok(Ainb {
            version,
            filename: as_str(get(d, "Filename")?, "Filename")?,
            category,
            commands,
            nodes,
            blackboard,
            expressions,
            replacements,
            modules,
            unk58,
            bb_id: py_int(get(d, "Blackboard ID")?)?,
            parent_bb_id: py_int(get(d, "Parent Blackboard ID")?)?,
            has_6c: d.get("Has Section 0x6C").map(py_bool).unwrap_or(false),
        })
    }

    /// The writer of `ap_mailbox.ainb_to_binary` (library writer with the empty
    /// blackboard widened to 0x38 bytes on format 0x408).
    pub fn to_binary(&self) -> Result<Vec<u8>> {
        let version = self.version;
        // ---- context (AINB._build_context)
        let mut ectx: Option<ExprCtx> = None;
        let mut exprs = self.expressions.clone();
        if let Some(e) = exprs.as_mut() { ectx = Some(e.preprocess()?); }
        let io_size = |ectx: &Option<ExprCtx>, i: u32| -> Result<i64> {
            ectx.as_ref().and_then(|c| c.io.get((i & 0xffff) as usize).copied()).ok_or_else(|| anyhow!("IndexError: expression io size"))
        };
        let mut instance_count = 0i64;
        let node_count = self.nodes.len();
        let output_count = self.nodes.iter().filter(|n| n.ty >= 200 && n.ty < 300).count();
        let query_count = self.nodes.iter().filter(|n| n.flags & 1 != 0).count();
        let bb_off = 0x74 + 0x18 * self.commands.len() + 0x3c * node_count;
        let mut query_map = HashMap::new();
        let mut qi = 0i64;
        for (i, n) in self.nodes.iter().enumerate() { if n.flags & 1 != 0 { query_map.insert(i as i64, qi); qi += 1; } }
        let bb_header = if version >= 0x408 { 0x38 } else { 0x30 };
        let mut cur_param = bb_off + bb_header + self.blackboard.as_ref().map(|b| b.calc_size(version)).unwrap_or(0);
        let mut node_param_offs = Vec::new();
        let mut transitions: Vec<Transition> = Vec::new();
        let mut all_props = PropertySet::default();
        let mut all_params = ParamSet::default();
        let mut multi: Vec<Source> = Vec::new();
        let (mut node_expr_counts, mut node_expr_sizes, mut multi_counts) = (vec![], vec![], vec![]);
        let (mut queries, mut query_bases) = (vec![], vec![]);
        let mut cur_query = 0i64;
        let mut actions: Vec<(i64, String, String)> = Vec::new();
        let mut attachments: Vec<&Attachment> = Vec::new();
        let mut att_indices: Vec<i64> = Vec::new();
        let mut base_att = Vec::new();
        let mut cur_att = 0i64;
        for n in &self.nodes {
            node_param_offs.push(cur_param);
            cur_param += 0xa4 + n.plugs.iter().flatten().map(|p| p.size() + 4).sum::<usize>();
            for p in &n.plugs[3] { if let Plug::Trans { t, .. } = p { transitions.push(t.clone()); } }
            let (mut io, mut ec, mut mc) = (0i64, 0i64, 0i64);
            for t in 0..6 {
                for p in &n.props.0[t] {
                    all_props.0[t].push(p.clone());
                    if is_expression(p.flags) { instance_count += 1; ec += 1; io += io_size(&ectx, p.flags)?; }
                }
                for p in &n.params.inputs[t] {
                    all_params.inputs[t].push(p.clone());
                    match &p.source {
                        Src::Multi(v) => for s in v {
                            if is_expression(s.flags) { instance_count += 1; ec += 1; io += io_size(&ectx, s.flags)?; }
                            multi.push(s.clone());
                            mc += 1;
                        },
                        Src::One(s) => if is_expression(s.flags) { instance_count += 1; ec += 1; io += io_size(&ectx, s.flags)?; },
                    }
                }
                all_params.outputs[t].extend(n.params.outputs[t].iter().cloned());
            }
            node_expr_counts.push(ec); node_expr_sizes.push(io); multi_counts.push(mc);
            if !n.queries.is_empty() {
                query_bases.push(cur_query);
                cur_query += n.queries.len() as i64;
                for q in &n.queries { queries.push(*query_map.get(q).ok_or_else(|| anyhow!("KeyError: query node {q}"))?); }
            } else { query_bases.push(0); }
            for (s, a) in &n.actions { actions.push((n.index, s.clone(), a.clone())); }
            base_att.push(cur_att);
            for a in &n.attachments {
                cur_att += 1;
                att_indices.push(attachments.len() as i64);
                attachments.push(a);
            }
        }
        let (mut att_expr_counts, mut att_expr_sizes) = (vec![], vec![]);
        for a in &attachments {
            let (mut io, mut ec) = (0i64, 0i64);
            for t in 0..6 {
                for p in &a.props.0[t] {
                    all_props.0[t].push(p.clone());
                    if is_expression(p.flags) { instance_count += 1; ec += 1; io += io_size(&ectx, p.flags)?; }
                }
            }
            att_expr_counts.push(ec); att_expr_sizes.push(io);
        }
        let att_idx_off = cur_param;
        let att_off = att_idx_off + 4 * att_indices.len();
        let att_count = attachments.len();
        let att_prop_off = att_off + 0x10 * att_count;
        let prop_off = att_prop_off + 0x64 * att_count;
        let io_off = prop_off + 0x18 + (0..6).map(|t| all_props.0[t].len() * PROP_SIZE[t]).sum::<usize>();
        let multi_off = io_off + 0x30
            + (0..6).map(|t| all_params.inputs[t].len() * INPUT_SIZE[t]).sum::<usize>()
            + (0..6).map(|t| all_params.outputs[t].len() * if t == PTR { 8 } else { 4 }).sum::<usize>();
        let x50 = multi_off + 8 * multi.len();
        let trans_off = x50;
        let query_off = trans_off + transitions.iter().map(|t| 4 + if t.ty == 0 { 8 } else { 4 }).sum::<usize>();
        let mut expr_bin = Vec::new();
        let (expr_off, module_off) = if let (Some(e), Some(c)) = (exprs.as_ref(), ectx.as_mut()) {
            c.instance_count = instance_count;
            expr_bin = e.to_binary(c)?;
            let eo = query_off + 4 * queries.len();
            (eo, eo + expr_bin.len())
        } else { (0, query_off + 4 * queries.len()) };
        let action_off = module_off + 4 + 0xc * self.modules.len();
        let bbid_off = action_off + 4 + 0xc * actions.len();
        let (x58_off, state_off) = if self.unk58.is_some() { (bbid_off + 8, bbid_off + 8 + 0x10) } else { (0, bbid_off + 8) };
        let repl_off = state_off;
        let (x6c_off, enum_off) = if self.has_6c {
            let x = repl_off + 8 + 8 * self.replacements.len();
            (x, x + 4)
        } else { (0, repl_off + 8 + 8 * self.replacements.len()) };
        let pool_off = enum_off + 4;

        // ---- write
        let mut w = Writer::new();
        w.raw(b"AIB ");
        w.u32(version as i64)?;
        w.str_off(&self.filename)?;
        for v in [self.commands.len(), node_count, query_count, att_count, output_count, bb_off, pool_off, enum_off, prop_off, trans_off,
                  io_off, multi_off, att_off, att_idx_off, expr_off, repl_off, query_off, x50, 0, x58_off, module_off] {
            w.u32(v as i64)?;
        }
        w.str_off(&self.category)?;
        w.u32(index_of(&CATEGORIES, &self.category, "file category")? as i64)?;
        w.u32(action_off as i64)?;
        w.u32(x6c_off as i64)?;
        w.u32(bbid_off as i64)?;
        for c in &self.commands { w.str_off(&c.name)?; w.guid(&c.guid)?; w.u16(c.root)?; w.u16(c.secondary + 1)?; }
        for (i, n) in self.nodes.iter().enumerate() {
            w.u16(n.ty as i64)?;
            w.s16(i as i64)?;
            w.u16(n.attachments.len() as i64)?;
            w.u8(n.flags as i64)?;
            w.u8(0)?;
            w.str_off(&n.name)?;
            w.u32(murmur3(&n.name) as i64)?;
            w.u32(0)?;
            w.u32(node_param_offs[i] as i64)?;
            w.u16(node_expr_counts[i])?;
            w.u16(node_expr_sizes[i])?;
            w.u16(multi_counts[i])?;
            w.u16(0)?;
            w.u32(base_att[i])?;
            w.u16(query_bases[i])?;
            w.u16(n.queries.len() as i64)?;
            w.u32(0)?;
            w.guid(&n.guid)?;
        }
        match &self.blackboard {
            Some(b) => b.write(&mut w, version)?,
            None => w.zeros(if version >= 0x408 { 0x38 } else { 0x30 }),
        }
        let (mut prop_idx, mut in_idx, mut out_idx) = ([0i64; 6], [0i64; 6], [0i64; 6]);
        for n in &self.nodes {
            for t in 0..6 {
                let c = n.props.0[t].len() as i64;
                w.u32(prop_idx[t])?; prop_idx[t] += c; w.u32(c)?;
            }
            for t in 0..6 {
                let ci = n.params.inputs[t].len() as i64;
                w.u32(in_idx[t])?; in_idx[t] += ci; w.u32(ci)?;
                w.u32(out_idx[t])?;
                let co = n.params.outputs[t].len() as i64;
                out_idx[t] += co; w.u32(co)?;
            }
            let mut cur = 0i64;
            for pt in 0..10 { let c = n.plugs[pt].len() as i64; w.u8(c)?; w.u8(cur)?; cur += c; }
            let mut off = w.tell() as i64 + cur * 4;
            for p in n.plugs.iter().flatten() { w.u32(off)?; off += p.size() as i64; }
            for p in n.plugs.iter().flatten() { p.write(&mut w, &transitions)?; }
        }
        for i in &att_indices { w.u32(*i)?; }
        let mut poff = w.tell() as i64 + 0x10 * attachments.len() as i64;
        for (i, a) in attachments.iter().enumerate() {
            w.str_off(&a.name)?;
            w.u32(poff)?;
            w.u16(att_expr_counts[i])?;
            w.u16(att_expr_sizes[i])?;
            w.u32(murmur3(&a.name) as i64)?;
            poff += 0x64;
        }
        for a in &attachments {
            w.u32(a.debug)?;
            for t in 0..6 {
                let c = a.props.0[t].len() as i64;
                w.u32(prop_idx[t])?; w.u32(c)?; prop_idx[t] += c;
            }
            let off = w.tell() as i64 + 0x30;
            for _ in 0..6 { w.u32(0)?; w.u32(off)?; }
        }
        // properties
        let mut base = w.tell() + 0x18;
        for t in 0..6 { w.u32(base as i64)?; base += PROP_SIZE[t] * all_props.0[t].len(); }
        for t in 0..6 { for p in &all_props.0[t] { p.write(&mut w, t)?; } }
        all_params.write(&mut w, &multi)?;
        for s in &multi { s.write(&mut w, false)?; }
        let mut toff = w.tell() as i64 + 4 * transitions.len() as i64;
        for t in &transitions { w.u32(toff)?; toff += if t.ty == 0 { 8 } else { 4 }; }
        for t in &transitions {
            w.u32(if t.post_calc { t.ty | 0x80000000 } else { t.ty })?;
            if t.ty == 0 { w.str_off(&t.name)?; }
        }
        for q in &queries { w.u16(*q)?; w.u16(0)?; }
        if exprs.is_some() { w.raw(&expr_bin); }
        w.u32(self.modules.len() as i64)?;
        for m in &self.modules { w.str_off(&m.path)?; w.str_off(&m.category)?; w.u32(m.instances)?; }
        w.u32(actions.len() as i64)?;
        for (i, s, a) in &actions { w.s32(*i)?; w.str_off(s)?; w.str_off(a)?; }
        w.u32(self.bb_id)?;
        w.u32(self.parent_bb_id)?;
        if let Some(u) = &self.unk58 { w.str_off(&u.description)?; w.u32(u.unk04)?; w.u32(u.unk08)?; w.u32(u.unk0c)?; }
        w.u16(0)?;
        w.u16(self.replacements.len() as i64)?;
        let (mut exist_node, mut exist_att) = (false, false);
        let (mut new_att, mut new_node) = (att_count as i64, node_count as i64);
        for e in &self.replacements {
            if e.ty == 2 { exist_att = true; new_att -= 1; } else { exist_node = true; new_node -= if e.ty == 0 { 1 } else { 2 }; }
        }
        w.s16(if exist_node { new_node } else { -1 })?;
        w.s16(if exist_att { new_att } else { -1 })?;
        for e in &self.replacements { w.u8(e.ty as i64)?; w.u8(0)?; w.s16(e.node)?; w.s16(e.replace)?; w.s16(e.new)?; }
        if self.has_6c { w.u32(0)?; }
        w.u32(0)?;
        w.write_pool();
        let _ = VEC;
        Ok(w.buf)
    }
}

/// `AINB.from_binary(raw).as_dict()`
pub fn load_dict(raw: &[u8]) -> Result<Value> { Ainb::from_binary(raw)?.as_dict() }

/// `ap_mailbox.ainb_to_binary(document)` (including its re-parse check).
pub fn dict_to_binary(doc: &Value) -> Result<Vec<u8>> {
    let out = Ainb::from_dict(doc)?.to_binary()?;
    Ainb::from_binary(&out)?;
    Ok(out)
}
