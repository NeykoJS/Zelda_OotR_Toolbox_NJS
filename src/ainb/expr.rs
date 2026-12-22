//! EXB expression module (port of `ainb.expression`, 0.2.17). The dict form of an
//! expression is its disassembly text, parsed back exactly as the library does.

use super::io::{py_float_repr, py_slice, Reader, Writer};
use super::pyval::{as_str, get, list, obj, parse_py_float, py_int};
use anyhow::{anyhow, bail, Result};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::Value;

/// Python value of an operand (int / bool / float / str / tuple / None).
#[derive(Clone, Debug)]
pub enum V { None, Int(i64), Bool(bool), Float(f64), Str(String), Vec3([f64; 3]) }

impl V {
    fn key_eq(&self, o: &V) -> bool {
        match (self, o) {
            (V::Int(a), V::Int(b)) => a == b,
            (V::Float(a), V::Float(b)) => a == b,
            (V::Str(a), V::Str(b)) => a == b,
            (V::Vec3(a), V::Vec3(b)) => a[0] == b[0] && a[1] == b[1] && a[2] == b[2],
            (V::Bool(a), V::Bool(b)) => a == b,
            _ => false,
        }
    }
    fn int(&self) -> Result<i64> {
        match self { V::Int(i) => Ok(*i), V::Bool(b) => Ok(*b as i64), _ => bail!("operand value is not an int: {self:?}") }
    }
}

pub const INST_NAMES: [(&str, u8); 29] = [
    ("END", 1), ("STR", 2), ("NEG", 3), ("NOT", 4), ("ADD", 5), ("SUB", 6), ("MUL", 7), ("DIV", 8), ("MOD", 9),
    ("INC", 0xa), ("DEC", 0xb), ("VMS", 0xc), ("VDS", 0xd), ("LSH", 0xe), ("RSH", 0xf), ("LST", 0x10), ("LTE", 0x11),
    ("GRT", 0x12), ("GTE", 0x13), ("EQL", 0x14), ("NEQ", 0x15), ("AND", 0x16), ("XOR", 0x17), ("ORR", 0x18),
    ("LAN", 0x19), ("LOR", 0x1a), ("CFN", 0x1b), ("JZE", 0x1c), ("JMP", 0x1d),
];
fn inst_name(v: u8) -> &'static str { INST_NAMES.iter().find(|(_, x)| *x == v).map(|(n, _)| *n).unwrap_or("?") }

pub const DT_NAMES: [&str; 8] = ["NONE", "IMM", "BOOL", "INT", "UINT", "FLOAT", "STRING", "VECTOR3F"];
const DT_PREFIX: [&str; 8] = ["", "", "bool ", "int ", "uint ", "float ", "str ", "vec3f "];
fn dt_size(dt: u8) -> Result<i64> {
    Ok(match dt { 2 | 3 | 4 | 5 => 4, 6 => 8, 7 => 0xc, _ => bail!("KeyError: datatype {}", DT_NAMES[dt as usize]) })
}
fn dt_by_name(n: &str) -> Result<u8> { DT_NAMES.iter().position(|x| *x == n).map(|p| p as u8).ok_or_else(|| anyhow!("KeyError: InstDataType {n}")) }

// InstOpType
const IMMEDIATE: i8 = 0;
const IMM_STR: i8 = 1;
const GMEM: i8 = 2;
const PTABLE: i8 = 3;
const PTABLE_STR: i8 = 4;
const EOUT: i8 = 5;
const EIN: i8 = 6;
const LMEM32: i8 = 7;
const LMEM64: i8 = 8;
const UOUT: i8 = 9;
const UIN: i8 = 10;
fn is_imm(t: i8) -> bool { matches!(t, IMMEDIATE | IMM_STR | PTABLE | PTABLE_STR) }
fn op_prefix(t: i8) -> Result<&'static str> {
    Ok(match t { GMEM => "GMem", EIN => "In", EOUT => "Out", LMEM32 => "LMem32", LMEM64 => "LMem64", UOUT => "UserOut", UIN => "UserIn", _ => bail!("KeyError: op type {t}") })
}
fn op_by_prefix(s: &str) -> Result<i8> {
    Ok(match s { "GMem" => GMEM, "In" => EIN, "Out" => EOUT, "LMem32" => LMEM32, "LMem64" => LMEM64, "UserOut" => UOUT, "UserIn" => UIN, _ => bail!("KeyError: '{s}'") })
}

#[derive(Clone, Debug)]
pub struct Operand { pub ty: i8, pub dt: u8, pub value: V, pub vec_offset: Option<i64> }
impl Default for Operand { fn default() -> Self { Operand { ty: -1, dt: 0, value: V::None, vec_offset: None } } }

#[derive(Clone, Debug)]
pub enum Inst {
    End,
    Single { op: u8, o: Operand },
    Dual { op: u8, a: Operand, b: Operand },
    Cfn { dt: u8, args: i64, sig: String },
    Jze { cond: Operand, addr: i64 },
    Jmp { addr: i64 },
}

#[derive(Clone, Debug)]
pub struct Expression { pub setup: Vec<Inst>, pub main: Vec<Inst>, pub input: u8, pub output: u8 }

#[derive(Clone, Debug)]
pub struct ExpressionModule { pub version: u32, pub exprs: Vec<Expression> }

// ---------------------------------------------------------------- reading

struct ExprReader<'a> { r: Reader<'a>, version: u32, ptable: usize, sigs: Vec<String> }

impl<'a> ExprReader<'a> {
    fn dt(&mut self) -> Result<u8> {
        let v = self.r.u8()?;
        let d = if v < 4 || self.version >= 3 { v } else { v + 1 };
        if d > 7 { bail!("{d} is not a valid InstDataType"); }
        Ok(d)
    }
    fn optype(&mut self) -> Result<i8> {
        let v = self.r.u8()?;
        if v > 10 { bail!("{v} is not a valid InstOpType"); }
        Ok(v as i8)
    }
    fn at<T>(&mut self, off: u16, f: impl FnOnce(&mut Reader<'a>) -> Result<T>) -> Result<T> {
        let save = self.r.tell();
        self.r.seek(self.ptable + off as usize);
        let v = f(&mut self.r);
        self.r.seek(save);
        v
    }
    fn value(&mut self, o: &mut Operand) -> Result<()> {
        let raw = self.r.u16()?;
        if o.dt == 0 { o.value = V::Int(raw as i64); return Ok(()); }
        o.value = match o.ty {
            IMMEDIATE => match o.dt {
                2 => V::Bool(raw != 0),
                3 | 4 => V::Int(raw as i64),
                5 => V::Float(raw as f64),
                _ => bail!("Invalid operand datatype for immediate value: {}", DT_NAMES[o.dt as usize]),
            },
            IMM_STR => V::Str(self.r.string(raw as u32)?),
            PTABLE => match o.dt {
                2 => V::Bool(self.at(raw, |r| r.u32())? != 0),
                3 => V::Int(self.at(raw, |r| r.s32())? as i64),
                4 => V::Int(self.at(raw, |r| r.u32())? as i64),
                5 => V::Float(self.at(raw, |r| r.f32())? as f64),
                7 => V::Vec3(self.at(raw, |r| r.vec3())?),
                _ => bail!("Invalid operand datatype for parameter table: {}", DT_NAMES[o.dt as usize]),
            },
            PTABLE_STR => V::Str(self.at(raw, |r| r.str_off())?),
            GMEM | EOUT | EIN | LMEM32 | LMEM64 => V::Int(raw as i64),
            UIN | UOUT => {
                if o.dt == 5 && (raw >> 15) & 1 != 0 {
                    o.vec_offset = Some(((raw & 0x7f00) >> 8) as i64);
                    V::Int((raw & 0xff) as i64)
                } else { V::Int(raw as i64) }
            }
            _ => bail!("Invalid operand type"),
        };
        Ok(())
    }
    fn ops(&mut self, single: bool) -> Result<(Operand, Operand)> {
        let dt = self.dt()?;
        let mut a = Operand { ty: self.optype()?, dt, ..Default::default() };
        let mut b = Operand { ty: self.optype()?, dt, ..Default::default() };
        self.value(&mut a)?;
        if !single { self.value(&mut b)?; } else { self.r.bytes(2)?; }
        Ok((a, b))
    }
    fn inst(&mut self) -> Result<Inst> {
        let t = self.r.u8()?;
        Ok(match t {
            1 => { self.r.bytes(7)?; Inst::End }
            3 | 4 | 0xa | 0xb => {
                let (o, _) = self.ops(true)?;
                Inst::Single { op: if t == 0xb { 0xa } else { t }, o }
            }
            0xc | 0xd => {
                let dt = self.dt()?;
                let mut a = Operand { dt, ..Default::default() };
                let mut b = Operand { dt: 5, ..Default::default() };
                a.ty = self.optype()?; b.ty = self.optype()?;
                self.value(&mut a)?; self.value(&mut b)?;
                Inst::Dual { op: t, a, b }
            }
            2 | 5..=9 | 0xe..=0x1a => { let (a, b) = self.ops(false)?; Inst::Dual { op: t, a, b } }
            0x1b => {
                let dt = self.dt()?;
                let args = self.r.u16()? as i64;
                let i = self.r.u32()? as usize;
                let sig = self.sigs.get(i).cloned().ok_or_else(|| anyhow!("signature index out of range"))?;
                Inst::Cfn { dt, args, sig }
            }
            0x1c => {
                let mut c = Operand { dt: self.dt()?, ..Default::default() };
                c.ty = self.optype()?;
                self.r.u8()?;
                self.value(&mut c)?;
                let addr = self.r.u16()? as i64 * 8;
                Inst::Jze { cond: c, addr }
            }
            0x1d => { self.r.bytes(5)?; Inst::Jmp { addr: self.r.u16()? as i64 * 8 } }
            _ => bail!("{t} is not a valid InstType"),
        })
    }
}

impl ExpressionModule {
    pub fn from_binary(data: &[u8]) -> Result<Self> {
        let mut er = ExprReader { r: Reader::new(data), version: 0, ptable: 0, sigs: vec![] };
        if er.r.bytes(4)? != b"EXB " { bail!("Invalid EXB section magic"); }
        let version = er.r.u32()?;
        if !(1..=3).contains(&version) { bail!("Unsupported EXB version: {version:#x}"); }
        er.version = version;
        let mut h = [0u32; 9];
        for x in h.iter_mut() { *x = er.r.u32()?; }
        let (expr_off, inst_off, sig_off, ptable_off, pool_off) = (h[4], h[5], h[6], h[7], h[8]);
        er.r.init_pool(pool_off as usize)?;
        er.ptable = ptable_off as usize;
        er.r.seek(sig_off as usize);
        let n = er.r.u32()?;
        let mut sigs = Vec::new();
        for _ in 0..n { sigs.push(er.r.str_off()?); }
        er.sigs = sigs;
        er.r.seek(inst_off as usize);
        let n = er.r.u32()?;
        let mut insts = Vec::with_capacity(n as usize);
        for _ in 0..n { insts.push(er.inst()?); }
        er.r.seek(expr_off as usize);
        let n = er.r.u32()?;
        let mut exprs = Vec::new();
        for _ in 0..n {
            let mut e = Expression { setup: vec![], main: vec![], input: 0, output: 0 };
            let sbase = er.r.s32()? as i64;
            if version > 1 {
                let cnt = er.r.u32()? as i64;
                if sbase != -1 { e.setup = py_slice(&insts, sbase, sbase + cnt); }
            } else if sbase != -1 {
                for i in sbase.max(0) as usize..insts.len() {
                    e.setup.push(insts[i].clone());
                    if matches!(insts[i], Inst::End) { break; }
                }
            }
            let mbase = er.r.s32()? as i64;
            if version > 1 {
                let cnt = er.r.u32()? as i64;
                e.main = py_slice(&insts, mbase, mbase + cnt);
            } else {
                let start = if mbase < 0 { (insts.len() as i64 + mbase).max(0) } else { mbase } as usize;
                for i in start..insts.len() {
                    e.main.push(insts[i].clone());
                    if matches!(insts[i], Inst::End) { break; }
                }
            }
            er.r.u32()?; er.r.u16()?; er.r.u16()?;
            let mut dt16 = |er: &mut ExprReader| -> Result<u8> {
                let v = er.r.u16()?;
                let d = if v < 4 || er.version >= 3 { v } else { v + 1 };
                if d > 7 { bail!("{d} is not a valid InstDataType"); }
                Ok(d as u8)
            };
            e.output = dt16(&mut er)?;
            e.input = dt16(&mut er)?;
            exprs.push(e);
        }
        Ok(ExpressionModule { version, exprs })
    }

    // ------------------------------------------------------------ dict form

    pub fn as_dict(&self) -> Result<Value> {
        let mut list = Vec::new();
        for (i, e) in self.exprs.iter().enumerate() {
            let fmt = |v: &Vec<Inst>| -> Result<Value> {
                let mut out = Vec::new();
                for (j, inst) in v.iter().enumerate() { out.push(Value::String(format!("{:#06x}    {}", j * 8, format_inst(inst)?))); }
                Ok(Value::Array(out))
            };
            let mut items = vec![
                ("Expression Index", Value::from(i as i64)),
                ("Input Type", Value::String(DT_NAMES[e.input as usize].into())),
                ("Output Type", Value::String(DT_NAMES[e.output as usize].into())),
            ];
            if !e.setup.is_empty() { items.push(("Setup", fmt(&e.setup)?)); }
            items.push(("Main", fmt(&e.main)?));
            list.push(obj(items));
        }
        Ok(obj(vec![("Version", Value::from(self.version as i64)), ("Expressions", Value::Array(list))]))
    }

    pub fn from_dict(d: &Value) -> Result<Self> {
        let version = py_int(get(d, "Version")?)? as u32;
        let mut exprs = Vec::new();
        for e in list(d, "Expressions")? {
            let input = dt_by_name(&as_str(get(e, "Input Type")?, "Input Type")?)?;
            let output = dt_by_name(&as_str(get(e, "Output Type")?, "Output Type")?)?;
            let mut setup = Vec::new();
            if let Some(s) = e.get("Setup") {
                for t in s.as_array().ok_or_else(|| anyhow!("Setup must be a list"))? { setup.push(parse_inst(&as_str(t, "instruction")?)?); }
            }
            let mut main = Vec::new();
            for t in list(e, "Main")? { main.push(parse_inst(&as_str(t, "instruction")?)?); }
            exprs.push(Expression { setup, main, input, output });
        }
        Ok(ExpressionModule { version, exprs })
    }

    // ------------------------------------------------------------ writing

    /// `Expression._preprocess` for every expression, in order (done while the
    /// AINB context is built, before node instance counting).
    pub fn preprocess(&mut self) -> Result<ExprCtx> {
        let mut ctx = ExprCtx { version: self.version, ..Default::default() };
        for e in self.exprs.iter_mut() {
            let m = process(&mut ctx, &mut e.main, false)?;
            let s = process(&mut ctx, &mut e.setup, true)?;
            ctx.global.push(m.g.max(s.g));
            ctx.l32.push(m.l32.max(s.l32));
            ctx.l64.push(m.l64.max(s.l64));
            ctx.io.push(m.io.max(s.io));
            if ctx.version < 2 {
                if let Some(last) = e.setup.last() { if !matches!(last, Inst::End) { bail!("The last instruction in a setup expression must be END"); } }
                if !matches!(e.main.last(), Some(Inst::End)) { bail!("The last instruction in a main expression must be END"); }
            }
        }
        Ok(ctx)
    }

    pub fn to_binary(&self, ctx: &mut ExprCtx) -> Result<Vec<u8>> {
        let mut w = std::mem::take(&mut ctx.w);
        w.raw(b"EXB ");
        w.u32(self.version as i64)?;
        w.u32(*ctx.global.iter().max().ok_or_else(|| anyhow!("max() arg is an empty sequence"))?)?;
        w.u32(ctx.instance_count)?;
        w.u32(ctx.l32.iter().sum())?;
        w.u32(ctx.l64.iter().sum())?;
        let mut off: i64 = 0x2c;
        w.u32(off)?;
        off += 4 + if self.version > 1 { 0x1c } else { 0x14 } * self.exprs.len() as i64;
        w.u32(off)?;
        off += 4 + 8 * ctx.inst_count;
        w.u32(off)?;
        off += 4 + 4 * ctx.sig_table.len() as i64;
        w.u32(off)?;
        off += ctx.ptable_size;
        w.u32(off)?;
        w.u32(self.exprs.len() as i64)?;
        for (i, e) in self.exprs.iter().enumerate() {
            w.s32(ctx.base_setup[i])?;
            if ctx.version > 1 { w.u32(e.setup.len() as i64)?; }
            w.s32(ctx.base[i])?;
            if ctx.version > 1 { w.u32(e.main.len() as i64)?; }
            w.u32(ctx.global[i])?;
            w.u16(ctx.l32[i])?;
            w.u16(ctx.l64[i])?;
            w.u16(conv_dt(ctx.version, e.output)? as i64)?;
            w.u16(conv_dt(ctx.version, e.input)? as i64)?;
        }
        w.u32(ctx.inst_count)?;
        for e in &self.exprs {
            for inst in e.setup.iter().chain(e.main.iter()) { write_inst(&mut w, ctx, inst)?; }
        }
        w.u32(ctx.sig_table.len() as i64)?;
        for o in &ctx.sig_table { w.u32(*o as i64)?; }
        for (v, _) in ctx.ptable.clone() {
            match v {
                V::Int(i) => w.s32(i)?,
                V::Bool(b) => w.u32(b as i64)?,
                V::Float(f) => w.f32(f)?,
                V::Str(s) => w.str_off(&s)?,
                V::Vec3(t) => w.vec3(&t)?,
                V::None => {}
            }
        }
        w.write_pool();
        Ok(w.buf)
    }
}

#[derive(Default)]
pub struct ExprCtx {
    pub version: u32,
    pub global: Vec<i64>,
    pub l32: Vec<i64>,
    pub l64: Vec<i64>,
    pub io: Vec<i64>,
    pub base_setup: Vec<i64>,
    pub base: Vec<i64>,
    pub instance_count: i64,
    pub inst_count: i64,
    pub ptable_size: i64,
    pub ptable: Vec<(V, i64)>,
    pub sig_table: Vec<u32>,
    pub sig_list: Vec<String>,
    pub w: Writer,
}

impl ExprCtx {
    fn ptable_get(&self, v: &V) -> Option<i64> { self.ptable.iter().find(|(k, _)| k.key_eq(v)).map(|(_, o)| *o) }
}

#[derive(Default)]
struct Sizes { g: i64, l32: i64, l64: i64, io: i64 }

fn process(ctx: &mut ExprCtx, cmds: &mut [Inst], setup: bool) -> Result<Sizes> {
    if setup { ctx.base_setup.push(if cmds.is_empty() { -1 } else { ctx.inst_count }); } else { ctx.base.push(ctx.inst_count); }
    let mut s = Sizes::default();
    for inst in cmds.iter_mut() {
        ctx.inst_count += 1;
        match inst {
            Inst::End | Inst::Jmp { .. } => {}
            Inst::Single { o, .. } => {
                match o.ty {
                    EOUT => s.io = s.io.max(o.value.int()? + dt_size(o.dt)?),
                    GMEM => s.g = s.g.max(o.value.int()? + dt_size(o.dt)?),
                    LMEM32 => s.l32 = s.l32.max(o.value.int()? + dt_size(o.dt)?),
                    LMEM64 => s.l64 = s.l64.max(o.value.int()? + dt_size(o.dt)?),
                    _ => {}
                }
                fixup(ctx, o)?;
            }
            Inst::Dual { op, a, b } => {
                let vec = *op == 0xc || *op == 0xd;
                let size_a = |a: &Operand| -> Result<i64> { Ok(a.value.int()? + if vec { 4 } else { dt_size(a.dt)? }) };
                match a.ty {
                    EOUT => s.io = s.io.max(size_a(a)?),
                    GMEM => s.g = s.g.max(size_a(a)?),
                    LMEM32 => s.l32 = s.l32.max(size_a(a)?),
                    LMEM64 => s.l64 = s.l64.max(size_a(a)?),
                    _ => {}
                }
                match b.ty {
                    EIN => s.io = s.io.max(b.value.int()? + dt_size(b.dt)?),
                    GMEM => s.g = s.g.max(b.value.int()? + dt_size(b.dt)?),
                    LMEM32 => s.l32 = s.l32.max(b.value.int()? + dt_size(b.dt)?),
                    LMEM64 => s.l64 = s.l64.max(b.value.int()? + dt_size(b.dt)?),
                    _ => {}
                }
                fixup(ctx, a)?;
                fixup(ctx, b)?;
            }
            Inst::Cfn { sig, .. } => {
                if !ctx.sig_list.contains(sig) {
                    let o = ctx.w.add_string(sig);
                    ctx.sig_table.push(o);
                    ctx.sig_list.push(sig.clone());
                }
            }
            Inst::Jze { cond, .. } => {
                match cond.ty {
                    EIN => s.io = s.io.max(cond.value.int()? + 1),
                    GMEM => s.g = s.g.max(cond.value.int()? + 1),
                    LMEM32 => s.l32 = s.l32.max(cond.value.int()? + 1),
                    LMEM64 => s.l64 = s.l64.max(cond.value.int()? + 1),
                    _ => {}
                }
                fixup(ctx, cond)?;
            }
        }
    }
    Ok(s)
}

fn fixup(ctx: &mut ExprCtx, o: &mut Operand) -> Result<()> {
    if !is_imm(o.ty) { return Ok(()); }
    let add = |ctx: &mut ExprCtx, v: V, size: i64| {
        if ctx.ptable_get(&v).is_none() {
            ctx.ptable.push((v, ctx.ptable_size));
            ctx.ptable_size += size;
        }
    };
    match &o.value {
        V::Int(i) => { if *i > 0xffff { add(ctx, o.value.clone(), 4); o.ty = PTABLE; } else { o.ty = IMMEDIATE; } }
        V::Bool(_) => o.ty = IMMEDIATE,
        V::Float(f) => {
            if *f > 65535.0 || *f < 0.0 || f.fract() != 0.0 || !f.is_finite() || ctx.version < 2 { add(ctx, o.value.clone(), 4); o.ty = PTABLE; }
            else { o.ty = IMMEDIATE; }
        }
        V::Str(s) => {
            let off = ctx.w.add_string(s);
            if off > 0xffff { add(ctx, o.value.clone(), 4); o.ty = PTABLE_STR; } else { o.ty = IMM_STR; }
        }
        V::Vec3(_) => { add(ctx, o.value.clone(), 0xc); o.ty = PTABLE; }
        V::None => {}
    }
    Ok(())
}

fn conv_dt(version: u32, dt: u8) -> Result<u8> {
    if dt < 4 || version >= 3 { Ok(dt) }
    else if dt == 4 { bail!("UInt datatype is not supported on version {version}") }
    else { Ok(dt - 1) }
}

fn write_value(w: &mut Writer, ctx: &ExprCtx, o: &Operand) -> Result<()> {
    if !is_imm(o.ty) {
        let v = o.value.int()?;
        if (o.ty == UIN || o.ty == UOUT) && o.vec_offset.is_some() { w.u16(v | 0x8000 | (o.vec_offset.unwrap() << 8)) }
        else { w.u16(v) }
    } else {
        match o.ty {
            IMMEDIATE => match &o.value {
                V::Int(i) => w.u16(*i),
                V::Bool(b) => w.u16(*b as i64),
                V::Float(f) => { if !f.is_finite() { bail!("cannot convert float to integer"); } w.u16(f.trunc() as i64) }
                _ => Ok(()),
            },
            IMM_STR => match &o.value { V::Str(s) => { let off = w.string_offset(s)?; w.u16(off as i64) } _ => bail!("string operand without a string") },
            PTABLE => w.u16(ctx.ptable_get(&o.value).ok_or_else(|| anyhow!("KeyError: param table entry"))?),
            _ => w.u16(ctx.ptable_get(&o.value).ok_or_else(|| anyhow!("KeyError: param table entry"))?),
        }
    }
}

fn write_inst(w: &mut Writer, ctx: &ExprCtx, inst: &Inst) -> Result<()> {
    match inst {
        Inst::End => { w.u8(1)?; w.zeros(7); }
        Inst::Single { op, o } => {
            w.u8(*op as i64)?; w.u8(conv_dt(ctx.version, o.dt)? as i64)?; w.u8(o.ty as i64)?; w.u8(0)?;
            write_value(w, ctx, o)?; w.u16(0)?;
        }
        Inst::Dual { op, a, b } => {
            w.u8(*op as i64)?; w.u8(conv_dt(ctx.version, a.dt)? as i64)?; w.u8(a.ty as i64)?; w.u8(b.ty as i64)?;
            write_value(w, ctx, a)?; write_value(w, ctx, b)?;
        }
        Inst::Cfn { dt, args, sig } => {
            w.u8(0x1b)?; w.u8(conv_dt(ctx.version, *dt)? as i64)?; w.u16(*args)?;
            let i = ctx.sig_list.iter().position(|s| s == sig).ok_or_else(|| anyhow!("signature not in list"))?;
            w.u32(i as i64)?;
        }
        Inst::Jze { cond, addr } => {
            w.u8(0x1c)?; w.u8(conv_dt(ctx.version, cond.dt)? as i64)?; w.u8(cond.ty as i64)?; w.u8(0)?;
            write_value(w, ctx, cond)?; w.u16(addr / 8)?;
        }
        Inst::Jmp { addr } => { w.u8(0x1d)?; w.u8(0)?; w.u8(0)?; w.u8(0)?; w.u16(0)?; w.u16(addr / 8)?; }
    }
    Ok(())
}

// ---------------------------------------------------------------- text form

fn format_value(v: &V) -> Result<String> {
    Ok(match v {
        V::None => bail!("Value cannot be None"),
        V::Vec3(t) => format!("({}, {}, {})", py_float_repr(t[0]), py_float_repr(t[1]), py_float_repr(t[2])),
        V::Str(s) => format!("\"{s}\""),
        V::Int(i) => i.to_string(),
        V::Bool(b) => if *b { "True".into() } else { "False".into() },
        V::Float(f) => py_float_repr(*f),
    })
}

fn format_op(o: &Operand) -> Result<String> {
    let p = DT_PREFIX[o.dt as usize];
    if is_imm(o.ty) { return Ok(format!("{p}{}", format_value(&o.value)?)); }
    let v = o.value.int()?;
    let base = format!("{p}{}[{:#x}]", op_prefix(o.ty)?, v);
    Ok(match o.vec_offset {
        None => base,
        Some(0) => format!("{base}.x"),
        Some(4) => format!("{base}.y"),
        Some(8) => format!("{base}.z"),
        Some(x) => bail!("Invalid vector offset: {x}"),
    })
}

pub fn format_inst(inst: &Inst) -> Result<String> {
    Ok(match inst {
        Inst::End => "END".into(),
        Inst::Single { op, o } => format!("{} {}", inst_name(*op), format_op(o)?),
        Inst::Dual { op, a, b } => format!("{} {}, {}", inst_name(*op), format_op(a)?, format_op(b)?),
        Inst::Cfn { sig, args, .. } => format!("CFN {sig}, GMem[{args:#x}]"),
        Inst::Jze { cond, addr } => format!("JZE {}, {addr:#x}", format_op(cond)?),
        Inst::Jmp { addr } => format!("JMP {addr:#x}"),
    })
}

static INSTRUCTION: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?P<opcode>[a-zA-Z]{3})(\s+(?P<arguments>(?P<op1>.+?)(\s*,\s*(?P<op2>.+))?)?)?\s*$").unwrap());
static OPERAND: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(?P<datatype>\w+?)\s+?(?P<argument>.+?)(,|$)").unwrap());
static MEMORY_OFFSET: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(?P<source>\w+)\[(?P<offset>(0x)?[0-9a-fA-F]+)\](\.(?P<component>[xyzXYZ]))?$").unwrap());
static STRING_LITERAL: Lazy<Regex> = Lazy::new(|| Regex::new(r#"^"(?P<value>.*?)"$"#).unwrap());
static VECTOR_LITERAL: Lazy<Regex> = Lazy::new(|| Regex::new(r"\((\s*(?P<x>([-\+])?(\d|\.)+)\s*,\s*(?P<y>([-\+])?(\d|\.)+)\s*,\s*(?P<z>([-\+])?(\d|\.)+)\s*)\)").unwrap());
static CALL_ARGS: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(?P<signature>(((\(\s*(?P<arg1>[^\s]+?)\s*\))|(\w+))\.)?(?P<name>\w+)\(\s*(?P<return>[^\s]+?)\s*(,\s*(?P<args>.+?))?\s*\)),\s*GMem\[(?P<offset>(0x)?[0-9a-fA-F]+?)\]$").unwrap());

fn py_int_lit(s: &str, radix_prefix_ok: bool) -> Result<i64> {
    let parse = |t: &str| -> Result<i64> {
        if radix_prefix_ok {
            if let Some(h) = t.strip_prefix("0x") { return i64::from_str_radix(&h.replace('_', ""), 16).map_err(|_| anyhow!("invalid literal for int() with base 16: '{t}'")); }
        }
        let c = t.trim().replace('_', "");
        c.parse::<i64>().map_err(|_| anyhow!("invalid literal for int() with base 10: '{t}'"))
    };
    parse(s)
}

fn parse_operand(text: &str) -> Result<Operand> {
    let mut op = Operand::default();
    let t = text.trim();
    let argument: String;
    match OPERAND.captures(t) {
        None => { op.dt = 0; argument = t.to_string(); }
        Some(c) => {
            let dt = c.name("datatype").unwrap().as_str().to_lowercase();
            argument = c.name("argument").unwrap().as_str().to_string();
            op.dt = match dt.as_str() { "bool" => 2, "int" => 3, "uint" => 4, "float" => 5, "str" => 6, "vec3f" => 7, _ => bail!("KeyError: '{dt}'") };
        }
    }
    if let Some(c) = MEMORY_OFFSET.captures(&argument) {
        op.ty = op_by_prefix(c.name("source").unwrap().as_str())?;
        let off = c.name("offset").unwrap().as_str();
        op.value = V::Int(if let Some(h) = off.strip_prefix("0x") { i64::from_str_radix(h, 16)? } else { py_int_lit(off, false)? });
        if op.ty == UIN || op.ty == UOUT {
            if let Some(comp) = c.name("component") {
                op.vec_offset = Some(match comp.as_str().to_lowercase().as_str() { "x" => 0, "y" => 4, _ => 8 });
            }
        }
        return Ok(op);
    }
    op.ty = IMMEDIATE;
    op.value = match op.dt {
        2 => V::Bool(argument.to_lowercase() == "true"),
        3 => {
            let (neg, a) = match argument.strip_prefix('-') { Some(r) => (true, r.to_string()), None => (false, argument.clone()) };
            let v = if let Some(h) = a.strip_prefix("0x") { i64::from_str_radix(h, 16)? }
                else if let Some(b) = a.strip_prefix("0b") { i64::from_str_radix(b, 2)? }
                else { py_int_lit(&a, false)? };
            V::Int(if neg { -v } else { v })
        }
        4 => V::Int(if let Some(h) = argument.strip_prefix("0x") { i64::from_str_radix(h, 16)? }
            else if let Some(b) = argument.strip_prefix("0b") { i64::from_str_radix(b, 2)? }
            else { py_int_lit(&argument, false)? }),
        5 => V::Float(parse_py_float(&argument)?),
        6 => match STRING_LITERAL.captures(&argument) {
            Some(c) => V::Str(c.name("value").unwrap().as_str().to_string()),
            None => bail!("Could not decode string literal: {argument}"),
        },
        7 => match VECTOR_LITERAL.captures(text) {
            Some(c) => V::Vec3([
                parse_py_float(c.name("x").unwrap().as_str())?,
                parse_py_float(c.name("y").unwrap().as_str())?,
                parse_py_float(c.name("z").unwrap().as_str())?,
            ]),
            None => bail!("Could not decode vector literal: {text}"),
        },
        _ => bail!("Invalid operand datatype: {}", DT_NAMES[op.dt as usize]),
    };
    Ok(op)
}

fn parse_addr(s: &str) -> Result<i64> {
    if let Some(h) = s.strip_prefix("0x") { Ok(i64::from_str_radix(h, 16)?) } else { py_int_lit(s, false) }
}

pub fn parse_inst<'a>(text: &'a str) -> Result<Inst> {
    let c = INSTRUCTION.captures(text).ok_or_else(|| anyhow!("Failed to parse the following line: \"{text}\""))?;
    let opcode = c.name("opcode").unwrap().as_str();
    let t = INST_NAMES.iter().find(|(n, _)| *n == opcode).map(|(_, v)| *v).ok_or_else(|| anyhow!("KeyError: '{opcode}'"))?;
    let op1 = c.name("op1").map(|m| m.as_str());
    let op2 = c.name("op2").map(|m| m.as_str());
    fn need<'s>(o: Option<&'s str>, text: &str) -> Result<&'s str> { o.ok_or_else(|| anyhow!("missing operand in \"{text}\"")) }
    let need = |o: Option<&'a str>| need(o, text);
    Ok(match t {
        1 => Inst::End,
        3 | 4 | 0xa | 0xb => Inst::Single { op: if t == 0xb { 0xa } else { t }, o: parse_operand(need(op1)?)? },
        0x1b => {
            let args = c.name("arguments").map(|m| m.as_str()).unwrap_or("");
            let a = CALL_ARGS.captures(args).ok_or_else(|| anyhow!("Failed to decode {args}"))?;
            let ret = a.name("return").unwrap().as_str().to_uppercase();
            let off = a.name("offset").unwrap().as_str();
            Inst::Cfn { dt: dt_by_name(&ret)?, sig: a.name("signature").unwrap().as_str().to_string(), args: parse_addr(off)? }
        }
        0x1c => Inst::Jze { cond: parse_operand(need(op1)?)?, addr: parse_addr(need(op2)?)? },
        0x1d => Inst::Jmp { addr: parse_addr(need(op1)?)? },
        _ => Inst::Dual { op: t, a: parse_operand(need(op1)?)?, b: parse_operand(need(op2)?)? },
    })
}
