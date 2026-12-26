//! BYML v2-v7: typed load/dump (byml_codec.py), raw reader (inspect_resources.Byml),
//! append-only edits (byml_writer.py) and SARC (inspect_resources.sarc, byml_codec.build_sarc).
use anyhow::{bail, Result};
use std::collections::HashMap;

/// A BYML value with its native scalar type (Python: int=I32, float=F32, U32, I64, U64, F64).
#[derive(Clone, Debug)]
pub enum Node {
    Null,
    Bool(bool),
    Int(i32),
    Float(f32),
    U32(u32),
    I64(i64),
    U64(u64),
    F64(f64),
    Str(String),
    Arr(Vec<Node>),
    Map(Vec<(String, Node)>),
}

impl Node {
    pub fn type_code(&self) -> u8 {
        match self {
            Node::Bool(_) => 0xd0, Node::Map(_) => 0xc1, Node::Arr(_) => 0xc0, Node::Str(_) => 0xa0,
            Node::I64(_) => 0xd4, Node::U64(_) => 0xd5, Node::U32(_) => 0xd3, Node::Int(_) => 0xd1,
            Node::F64(_) => 0xd6, Node::Float(_) => 0xd2, Node::Null => 0xff,
        }
    }
    /// Python numeric view (bool counts as int), for `==` across scalar types.
    fn num(&self) -> Option<f64> {
        match self {
            Node::Bool(b) => Some(*b as i32 as f64), Node::Int(v) => Some(*v as f64), Node::Float(v) => Some(*v as f64),
            Node::U32(v) => Some(*v as f64), Node::I64(v) => Some(*v as f64), Node::U64(v) => Some(*v as f64),
            Node::F64(v) => Some(*v), _ => None,
        }
    }
    fn int(&self) -> Option<i128> {
        match self {
            Node::Bool(b) => Some(*b as i128), Node::Int(v) => Some(*v as i128), Node::U32(v) => Some(*v as i128),
            Node::I64(v) => Some(*v as i128), Node::U64(v) => Some(*v as i128), _ => None,
        }
    }
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self { Node::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v), _ => None }
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Node> {
        match self { Node::Map(m) => m.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v), _ => None }
    }
    pub fn idx(&self, i: usize) -> Option<&Node> { match self { Node::Arr(a) => a.get(i), _ => None } }
    pub fn idx_mut(&mut self, i: usize) -> Option<&mut Node> { match self { Node::Arr(a) => a.get_mut(i), _ => None } }
    pub fn as_str(&self) -> Option<&str> { match self { Node::Str(s) => Some(s), _ => None } }
    pub fn as_arr(&self) -> Option<&Vec<Node>> { match self { Node::Arr(a) => Some(a), _ => None } }
    pub fn as_arr_mut(&mut self) -> Option<&mut Vec<Node>> { match self { Node::Arr(a) => Some(a), _ => None } }
    pub fn as_map(&self) -> Option<&Vec<(String, Node)>> { match self { Node::Map(m) => Some(m), _ => None } }
    pub fn as_map_mut(&mut self) -> Option<&mut Vec<(String, Node)>> { match self { Node::Map(m) => Some(m), _ => None } }
    pub fn as_bool(&self) -> Option<bool> { match self { Node::Bool(b) => Some(*b), _ => None } }
    pub fn as_i64(&self) -> Option<i64> { self.int().map(|v| v as i64) }
    pub fn as_u64(&self) -> Option<u64> { self.int().map(|v| v as u64) }
    pub fn as_f64(&self) -> Option<f64> { self.num() }
    pub fn is_map(&self) -> bool { matches!(self, Node::Map(_)) }
    pub fn is_arr(&self) -> bool { matches!(self, Node::Arr(_)) }
    /// `dict[key] = value`: replaces in place, else appends.
    pub fn set(&mut self, key: &str, value: Node) {
        if let Node::Map(m) = self {
            if let Some(slot) = m.iter_mut().find(|(k, _)| k == key) { slot.1 = value; } else { m.push((key.to_string(), value)); }
        }
    }
    pub fn remove(&mut self, key: &str) -> Option<Node> {
        if let Node::Map(m) = self { if let Some(i) = m.iter().position(|(k, _)| k == key) { return Some(m.remove(i).1); } }
        None
    }
    pub fn contains(&self, key: &str) -> bool { self.get(key).is_some() }
    pub fn str(s: &str) -> Node { Node::Str(s.to_string()) }
}

/// Python `==` between loaded BYML values: dicts unordered, numbers compared by value.
impl PartialEq for Node {
    fn eq(&self, other: &Node) -> bool {
        match (self, other) {
            (Node::Null, Node::Null) => true,
            (Node::Str(a), Node::Str(b)) => a == b,
            (Node::Arr(a), Node::Arr(b)) => a == b,
            (Node::Map(a), Node::Map(b)) => a.len() == b.len() && a.iter().all(|(k, v)| b.iter().any(|(k2, v2)| k == k2 && v == v2)),
            (a, b) => match (a.int(), b.int()) {
                (Some(x), Some(y)) => x == y,
                _ => match (a.num(), b.num()) { (Some(x), Some(y)) => x == y, _ => false },
            },
        }
    }
}

pub fn c_string(data: &[u8], start: usize) -> String {
    let end = data[start..].iter().position(|&b| b == 0).map(|p| start + p).unwrap_or(data.len());
    String::from_utf8_lossy(&data[start..end]).into_owned()
}

#[derive(Clone, Debug)]
pub struct Document { pub big_endian: bool, pub version: u16, pub root: Node }

/// Raw reader: string tables and node offsets (inspect_resources.Byml).
pub struct Byml<'a> {
    pub data: &'a [u8],
    pub big: bool,
    pub keys: Vec<String>,
    pub strings: Vec<String>,
}

impl<'a> Byml<'a> {
    pub fn new(data: &'a [u8]) -> Result<Byml<'a>> {
        if data.len() < 16 || !(data[..2] == *b"YB" || data[..2] == *b"BY") { bail!("Expected BYML"); }
        let mut b = Byml { data, big: data[..2] == *b"BY", keys: vec![], strings: vec![] };
        b.keys = b.string_table(b.u32(4) as usize);
        b.strings = b.string_table(b.u32(8) as usize);
        Ok(b)
    }
    pub fn u32(&self, o: usize) -> u32 {
        let b: [u8; 4] = self.data[o..o + 4].try_into().unwrap();
        if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) }
    }
    pub fn u24(&self, o: usize) -> u32 {
        let d = &self.data[o..o + 3];
        if self.big { (d[0] as u32) << 16 | (d[1] as u32) << 8 | d[2] as u32 } else { d[0] as u32 | (d[1] as u32) << 8 | (d[2] as u32) << 16 }
    }
    fn u64(&self, o: usize) -> u64 {
        let b: [u8; 8] = self.data[o..o + 8].try_into().unwrap();
        if self.big { u64::from_be_bytes(b) } else { u64::from_le_bytes(b) }
    }
    fn string_table(&self, off: usize) -> Vec<String> {
        if off == 0 { return vec![]; }
        (0..self.u24(off + 1) as usize).map(|i| c_string(self.data, off + self.u32(off + 4 + i * 4) as usize)).collect()
    }
    pub fn value(&self, typ: u8, off: usize) -> Result<Node> {
        let v = self.u32(off);
        Ok(match typ {
            0xc0 | 0xc1 => self.node(v as usize)?,
            0xa0 => Node::Str(self.strings.get(v as usize).cloned().unwrap_or_default()),
            0xd0 => Node::Bool(v != 0),
            0xd1 => Node::Int(v as i32),
            0xd2 => Node::Float(f32::from_bits(v)),
            0xd3 => Node::U32(v),
            0xd4 => Node::I64(self.u64(v as usize) as i64),
            0xd5 => Node::U64(self.u64(v as usize)),
            0xd6 => Node::F64(f64::from_bits(self.u64(v as usize))),
            0xff => Node::Null,
            _ => bail!("Unsupported BYML type {typ:#x} at {off:#x}"),
        })
    }
    pub fn node(&self, off: usize) -> Result<Node> {
        let (typ, count) = (self.data[off], self.u24(off + 1) as usize);
        match typ {
            0xc1 => {
                let mut m = Vec::with_capacity(count);
                let mut last: Option<u32> = None;
                for i in 0..count {
                    let id = self.u24(off + 4 + i * 8);
                    let k = self.keys[id as usize].clone();
                    let v = self.value(self.data[off + 7 + i * 8], off + 8 + i * 8)?;
                    // Keys are written in order: one that is not may be there already.
                    let in_order = last.map_or(true, |l| l < id);
                    last = Some(last.map_or(id, |l: u32| l.max(id)));
                    if in_order { m.push((k, v)); } else if let Some(slot) = m.iter_mut().find(|(x, _): &&mut (String, Node)| *x == k) { slot.1 = v; } else { m.push((k, v)); }
                }
                Ok(Node::Map(m))
            }
            0xc0 => {
                let values = (off + 4 + count + 3) & !3;
                let mut a = Vec::with_capacity(count);
                for i in 0..count { a.push(self.value(self.data[off + 4 + i], values + i * 4)?); }
                Ok(Node::Arr(a))
            }
            _ => bail!("Unsupported node {typ:#x}"),
        }
    }
    pub fn root(&self) -> Result<Node> { self.node(self.u32(12) as usize) }
    pub fn version(&self) -> u16 {
        let b = [self.data[2], self.data[3]];
        if self.big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) }
    }
}

pub fn load(data: &[u8]) -> Result<Document> {
    let b = Byml::new(data).map_err(|_| anyhow::anyhow!("BYML attendu."))?;
    Ok(Document { big_endian: b.big, version: b.version(), root: b.root()? })
}

pub fn root_of(data: &[u8]) -> Result<Node> { Byml::new(data)?.root() }

struct Out { buf: Vec<u8>, big: bool }
impl Out {
    fn align(&mut self, n: usize) { let pad = (n - self.buf.len() % n) % n; self.buf.extend(std::iter::repeat(0).take(pad)); }
    fn u32b(&self, v: u32) -> [u8; 4] { if self.big { v.to_be_bytes() } else { v.to_le_bytes() } }
    fn u24b(&self, v: u32) -> [u8; 3] { let b = if self.big { v.to_be_bytes() } else { v.to_le_bytes() }; if self.big { [b[1], b[2], b[3]] } else { [b[0], b[1], b[2]] } }
    fn put_u32(&mut self, at: usize, v: u32) { let b = self.u32b(v); self.buf[at..at + 4].copy_from_slice(&b); }
    fn table<S: AsRef<str>>(&mut self, values: &[S]) -> u32 {
        if values.is_empty() { return 0; }
        self.align(4);
        let start = self.buf.len();
        let n = self.u24b(values.len() as u32);
        self.buf.push(0xc2);
        self.buf.extend_from_slice(&n);
        let mut offset = 4 + 4 * (values.len() as u32 + 1);
        for v in values { let b = self.u32b(offset); self.buf.extend_from_slice(&b); offset += v.as_ref().len() as u32 + 1; }
        let b = self.u32b(offset);
        self.buf.extend_from_slice(&b);
        for v in values { self.buf.extend_from_slice(v.as_ref().as_bytes()); self.buf.push(0); }
        start as u32
    }
}

/// Quick hash for the tables below: they hold the game's own names, nothing hostile.
#[derive(Default, Clone, Copy)]
struct Quick(u64);
impl std::hash::Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        let mut parts = bytes.chunks_exact(8);
        for c in &mut parts { self.write_u64(u64::from_le_bytes(c.try_into().unwrap())); }
        let mut last = [0u8; 8];
        let rest = parts.remainder();
        last[..rest.len()].copy_from_slice(rest);
        self.write_u64(u64::from_le_bytes(last) ^ (bytes.len() as u64) << 56);
    }
    fn write_u64(&mut self, v: u64) { self.0 = (self.0.rotate_left(26) ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15); }
    fn write_usize(&mut self, v: usize) { self.write_u64(v as u64); }
    fn write_u8(&mut self, v: u8) { self.write_u64(v as u64); }
    fn finish(&self) -> u64 { self.0 ^ self.0 >> 32 }
}
type QuickMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<Quick>>;

/// A container with what `dump` needs to know of it: equal containers share a class and are written once.
struct Seen<'a> { node: &'a Node, class: u32, inner: Vec<Option<Seen<'a>>> }
#[derive(Default)]
struct Classes<'a> { keys: QuickMap<&'a str, u32>, strings: QuickMap<&'a str, u32>, shapes: QuickMap<Box<[u64]>, u32> }
impl<'a> Classes<'a> {
    fn collect(&mut self, v: &'a Node) {
        match v {
            Node::Map(m) => for (k, x) in m { self.keys.insert(k, 0); self.collect(x); },
            Node::Arr(a) => for x in a { self.collect(x); },
            Node::Str(s) => { self.strings.insert(s, 0); }
            _ => {}
        }
    }
    /// The sorted names of a table; its map now gives their rank.
    fn sorted(names: &mut QuickMap<&'a str, u32>) -> Vec<&'a str> {
        let mut v: Vec<&str> = names.keys().copied().collect();
        v.sort_unstable();
        for (i, name) in v.iter().enumerate() { names.insert(name, i as u32); }
        v
    }
    fn see(&mut self, v: &'a Node) -> Option<Seen<'a>> {
        let (shape, inner): (Vec<u64>, Vec<Option<Seen>>) = match v {
            Node::Map(m) => {
                let inner: Vec<_> = m.iter().map(|(_, x)| self.see(x)).collect();
                let mut shape = Vec::with_capacity(1 + 2 * m.len());
                shape.push(0xc1);
                for ((k, x), s) in m.iter().zip(&inner) { shape.push((self.keys[k.as_str()] as u64) << 8 | x.type_code() as u64); shape.push(self.bits(x, s)); }
                (shape, inner)
            }
            Node::Arr(a) => {
                let inner: Vec<_> = a.iter().map(|x| self.see(x)).collect();
                let mut shape = Vec::with_capacity(1 + 2 * a.len());
                shape.push(0xc0);
                for (x, s) in a.iter().zip(&inner) { shape.push(x.type_code() as u64); shape.push(self.bits(x, s)); }
                (shape, inner)
            }
            _ => return None,
        };
        let next = self.shapes.len() as u32;
        let class = match self.shapes.get(shape.as_slice()) { Some(c) => *c, None => { self.shapes.insert(shape.into(), next); next } };
        Some(Seen { node: v, class, inner })
    }
    fn bits(&self, v: &Node, seen: &Option<Seen>) -> u64 {
        match v {
            Node::Map(_) | Node::Arr(_) => seen.as_ref().map(|s| s.class as u64).unwrap_or(0),
            Node::Str(s) => self.strings[s.as_str()] as u64,
            Node::Float(f) => if *f == 0.0 { 0 } else { (*f as f64).to_bits() },
            Node::F64(f) => if *f == 0.0 { 0 } else { f.to_bits() },
            Node::Bool(b) => *b as u64,
            Node::Int(i) => *i as i64 as u64,
            Node::U32(i) => *i as u64,
            Node::I64(i) => *i as u64,
            Node::U64(i) => *i,
            Node::Null => 0,
        }
    }
}

pub fn dump(doc: &Document) -> Vec<u8> {
    let big = doc.big_endian;
    let mut names = Classes::default();
    names.collect(&doc.root);
    let keys = Classes::sorted(&mut names.keys);
    let strings = Classes::sorted(&mut names.strings);
    let mut out = Out { buf: vec![0u8; 16], big };
    out.buf[..2].copy_from_slice(if big { b"BY" } else { b"YB" });
    let v = if big { doc.version.to_be_bytes() } else { doc.version.to_le_bytes() };
    out.buf[2..4].copy_from_slice(&v);
    let t = out.table(&keys);
    out.put_u32(4, t);
    let t = out.table(&strings);
    out.put_u32(8, t);

    fn payload(v: &Node, seen: &Option<Seen>, names: &Classes, memo: &mut [u32], out: &mut Out) -> [u8; 4] {
        match v {
            Node::Map(_) | Node::Arr(_) => { let o = write_node(seen.as_ref().expect("container"), names, memo, out); out.u32b(o) }
            Node::Str(s) => out.u32b(names.strings[s.as_str()]),
            Node::Bool(b) => out.u32b(*b as u32),
            Node::Int(i) => out.u32b(*i as u32),
            Node::Float(f) => out.u32b(f.to_bits()),
            Node::U32(u) => out.u32b(*u),
            Node::Null => [0; 4],
            Node::I64(_) | Node::U64(_) | Node::F64(_) => {
                out.align(8);
                let position = out.buf.len() as u32;
                let raw = match v { Node::I64(x) => *x as u64, Node::U64(x) => *x, Node::F64(x) => x.to_bits(), _ => 0 };
                let b = if out.big { raw.to_be_bytes() } else { raw.to_le_bytes() };
                out.buf.extend_from_slice(&b);
                out.u32b(position)
            }
        }
    }
    /// `memo`: where each class was written; 0 = not yet (the header is there).
    fn write_node(seen: &Seen, names: &Classes, memo: &mut [u32], out: &mut Out) -> u32 {
        if memo[seen.class as usize] != 0 { return memo[seen.class as usize]; }
        let start;
        match seen.node {
            Node::Map(m) => {
                let mut items: Vec<(u32, &Node, &Option<Seen>)> = m.iter().zip(&seen.inner).map(|((k, x), s)| (names.keys[k.as_str()], x, s)).collect();
                items.sort_by_key(|(k, ..)| *k);
                let mut entries = Vec::with_capacity(items.len());
                for (k, x, s) in items { let p = payload(x, s, names, memo, out); entries.push((k, x.type_code(), p)); }
                out.align(4);
                start = out.buf.len() as u32;
                out.buf.push(0xc1);
                let n = out.u24b(entries.len() as u32);
                out.buf.extend_from_slice(&n);
                for (k, t, p) in entries { let kb = out.u24b(k); out.buf.extend_from_slice(&kb); out.buf.push(t); out.buf.extend_from_slice(&p); }
            }
            Node::Arr(a) => {
                let mut entries = Vec::with_capacity(a.len());
                for (x, s) in a.iter().zip(&seen.inner) { let p = payload(x, s, names, memo, out); entries.push((x.type_code(), p)); }
                out.align(4);
                start = out.buf.len() as u32;
                out.buf.push(0xc0);
                let n = out.u24b(entries.len() as u32);
                out.buf.extend_from_slice(&n);
                for (t, _) in &entries { out.buf.push(*t); }
                out.align(4);
                for (_, p) in entries { out.buf.extend_from_slice(&p); }
            }
            _ => unreachable!(),
        }
        memo[seen.class as usize] = start;
        start
    }
    let seen = names.see(&doc.root).expect("a BYML root is a container");
    let mut memo = vec![0u32; names.shapes.len()];
    let root = write_node(&seen, &names, &mut memo, &mut out);
    out.put_u32(12, root);
    out.buf
}

// ---------------------------------------------------------------- SARC

pub fn sarc(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    if data.len() < 0x14 || &data[..4] != b"SARC" { bail!("Expected SARC"); }
    let u16le = |o: usize| u16::from_le_bytes([data[o], data[o + 1]]) as usize;
    let u32le = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap()) as usize;
    let header = u16le(4);
    let count = u16le(header + 6);
    let names = header + 12 + count * 16 + 8;
    let base = u32le(12);
    let mut result: Vec<(String, Vec<u8>)> = Vec::with_capacity(count);
    for i in 0..count {
        let o = header + 12 + i * 16;
        let (attr, start, end) = (u32le(o + 4), u32le(o + 8), u32le(o + 12));
        let off = names + (attr & 0xffffff) * 4;
        let name = c_string(data, off);
        let content = data[base + start..base + end].to_vec();
        if let Some(slot) = result.iter_mut().find(|(n, _)| *n == name) { slot.1 = content; } else { result.push((name, content)); }
    }
    Ok(result)
}

pub fn sarc_hash(name: &str, key: u32) -> u32 {
    let mut h: u32 = 0;
    for &b in name.as_bytes() {
        let c = if b < 128 { b as i64 } else { b as i64 - 256 };
        h = ((h as i64).wrapping_mul(key as i64).wrapping_add(c) & 0xffffffff) as u32;
    }
    h
}

/// Little-endian SARC with sorted name hashes (as produced by the game tools).
pub fn build_sarc(files: &[(String, Vec<u8>)], alignment: usize) -> Vec<u8> {
    let mut entries: Vec<&(String, Vec<u8>)> = files.iter().collect();
    entries.sort_by_key(|(n, _)| sarc_hash(n, 0x65));
    let mut names = Vec::new();
    let mut offsets = Vec::new();
    for (name, _) in &entries {
        offsets.push(names.len() / 4);
        names.extend_from_slice(name.as_bytes());
        names.push(0);
        while names.len() % 4 != 0 { names.push(0); }
    }
    let mut data = Vec::new();
    let mut ranges = Vec::new();
    for (_, content) in &entries {
        while data.len() % alignment != 0 { data.push(0); }
        ranges.push((data.len(), data.len() + content.len()));
        data.extend_from_slice(content);
    }
    let header_size = 0x14 + 0x0c + 16 * entries.len() + 8 + names.len();
    let data_offset = (header_size + alignment - 1) & !(alignment - 1);
    let mut out = Vec::new();
    out.extend_from_slice(b"SARC");
    out.extend_from_slice(&0x14u16.to_le_bytes());
    out.extend_from_slice(&0xFEFFu16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(data_offset as u32).to_le_bytes());
    out.extend_from_slice(&0x100u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(b"SFAT");
    out.extend_from_slice(&0x0cu16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&0x65u32.to_le_bytes());
    for (((name, _), off), (s, e)) in entries.iter().zip(&offsets).zip(&ranges) {
        out.extend_from_slice(&sarc_hash(name, 0x65).to_le_bytes());
        out.extend_from_slice(&(0x01000000u32 | *off as u32).to_le_bytes());
        out.extend_from_slice(&(*s as u32).to_le_bytes());
        out.extend_from_slice(&(*e as u32).to_le_bytes());
    }
    out.extend_from_slice(b"SFNT");
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&names);
    out.resize(data_offset, 0);
    out.extend_from_slice(&data);
    let n = out.len() as u32;
    out[8..12].copy_from_slice(&n.to_le_bytes());
    out
}

// ---------------------------------------------------------------- append-only edits (byml_writer.py)

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PathKey { Key(String), Index(usize) }
impl From<&str> for PathKey { fn from(s: &str) -> Self { PathKey::Key(s.to_string()) } }
impl From<String> for PathKey { fn from(s: String) -> Self { PathKey::Key(s) } }
impl From<usize> for PathKey { fn from(i: usize) -> Self { PathKey::Index(i) } }

#[derive(Clone, Debug, PartialEq)]
pub enum After { Str(String), Bool(bool), Floats(Vec<f32>) }

#[derive(Clone, Debug, PartialEq)]
pub enum Before { Absent, Str(String), Bool(bool) }

#[derive(Clone, Debug)]
pub struct Change { pub path: Vec<PathKey>, pub before: Before, pub after: After }

impl Change {
    pub fn string(path: Vec<PathKey>, before: Option<&str>, after: &str) -> Change {
        Change { path, before: before.map(|b| Before::Str(b.to_string())).unwrap_or(Before::Absent), after: After::Str(after.to_string()) }
    }
}

fn f32_round(v: f64) -> f32 { v as f32 }

fn dict_entry(b: &Byml, offset: usize, key: &str) -> Result<Option<(u8, usize)>> {
    if b.data[offset] != 0xc1 { bail!("Expected a BYML dictionary."); }
    for index in 0..b.u24(offset + 1) as usize {
        let entry = offset + 4 + index * 8;
        if b.keys[b.u24(entry) as usize] == key { return Ok(Some((b.data[entry + 3], entry + 4))); }
    }
    Ok(None)
}

fn array_slots(b: &Byml, offset: usize) -> Result<Vec<(u8, usize)>> {
    if b.data[offset] != 0xc0 { bail!("Expected a BYML array."); }
    let count = b.u24(offset + 1) as usize;
    let values = (offset + 4 + count + 3) & !3;
    Ok((0..count).map(|i| (b.data[offset + 4 + i], values + i * 4)).collect())
}

/// Raise `Actors[i].Translate` (Y) by `heights[i]` (byml_writer.lift_actors).
pub fn lift_actors(raw: &[u8], heights: &[(usize, f64)]) -> Result<Vec<u8>> {
    let mut hs: Vec<(usize, f64)> = heights.iter().filter(|(_, h)| *h != 0.0).cloned().collect();
    if hs.is_empty() { return Ok(raw.to_vec()); }
    hs.sort_by_key(|(i, _)| *i);
    let b = Byml::new(raw)?;
    let actors = match dict_entry(&b, b.u32(12) as usize, "Actors")? { Some(a) if a.0 == 0xc0 => a, _ => bail!("Map without an Actors array.") };
    let slots = array_slots(&b, b.u32(actors.1) as usize)?;
    let dicts: Vec<Option<usize>> = slots.iter().map(|(t, s)| if *t == 0xc1 { Some(b.u32(*s) as usize) } else { None }).collect();
    let mut expected = b.root()?;
    let mut data = raw.to_vec();
    for (index, height) in hs {
        let actor = match dicts.get(index).cloned().flatten() { Some(a) if dicts.iter().filter(|d| **d == Some(a)).count() == 1 => a, _ => bail!("Actor {index} is not a dictionary of its own.") };
        let found = match dict_entry(&b, actor, "Translate")? { Some(f) if f.0 == 0xc0 => f, _ => bail!("Actor {index} has no Translate array.") };
        let array = b.u32(found.1) as usize;
        let coords = array_slots(&b, array)?;
        if coords.len() != 3 || coords.iter().any(|(t, _)| *t != 0xd2) { bail!("Unexpected Translate of actor {index}."); }
        while data.len() % 4 != 0 { data.push(0); }
        let copy_at = data.len();
        data.extend_from_slice(&raw[array..coords[2].1 + 4]);
        let y_at = copy_at + coords[1].1 - array;
        let rd = |d: &[u8]| { let a: [u8; 4] = d[y_at..y_at + 4].try_into().unwrap(); if b.big { f32::from_be_bytes(a) } else { f32::from_le_bytes(a) } };
        let y = rd(&data) as f64;
        let ny = f32_round(y + height);
        let nb = if b.big { ny.to_be_bytes() } else { ny.to_le_bytes() };
        data[y_at..y_at + 4].copy_from_slice(&nb);
        let cb = if b.big { (copy_at as u32).to_be_bytes() } else { (copy_at as u32).to_le_bytes() };
        data[found.1..found.1 + 4].copy_from_slice(&cb);
        if let Some(t) = expected.get_mut("Actors").and_then(|a| a.idx_mut(index)).and_then(|a| a.get_mut("Translate")).and_then(|t| t.idx_mut(1)) { *t = Node::Float(ny); }
    }
    if root_of(&data)? != expected { bail!("BYML lift changed unexpected semantic content."); }
    Ok(data)
}

#[derive(Default, Debug)]
struct Trie { leaf: Option<After>, children: Vec<(PathKey, Trie)> }
impl Trie {
    fn child(&self, k: &PathKey) -> Option<&Trie> { self.children.iter().find(|(x, _)| x == k).map(|(_, t)| t) }
    fn child_mut(&mut self, k: &PathKey) -> &mut Trie {
        if let Some(i) = self.children.iter().position(|(x, _)| x == k) { return &mut self.children[i].1; }
        self.children.push((k.clone(), Trie::default()));
        &mut self.children.last_mut().unwrap().1
    }
    fn is_empty(&self) -> bool { self.leaf.is_none() && self.children.is_empty() }
}

/// Apply path/before/after string edits, original bytes kept as a prefix (byml_writer.patch_strings).
pub fn patch_strings(raw: &[u8], changes: &[Change]) -> Result<Vec<u8>> {
    let b = Byml::new(raw)?;
    let big = b.big;
    let mut records: Vec<(Vec<PathKey>, After)> = Vec::new();
    let mut paths: Vec<Vec<PathKey>> = Vec::new();
    let mut new_keys = std::collections::BTreeSet::new();
    let mut new_strings = std::collections::BTreeSet::new();
    let mut expected = b.root()?;
    let known_keys: std::collections::HashSet<&str> = b.keys.iter().map(|s| s.as_str()).collect();
    for change in changes {
        let path = change.path.clone();
        let mut after = change.after.clone();
        if let After::Floats(v) = &after {
            if change.before != Before::Absent || v.is_empty() { bail!("Invalid float array edit."); }
            after = After::Floats(v.clone());
        }
        let bad = path.is_empty() || matches!(&after, After::Str(s) if s.contains('\0'))
            || (matches!(after, After::Bool(_)) && !matches!(change.before, Before::Absent | Before::Bool(_)))
            || (matches!(change.before, Before::Bool(_)) && !matches!(after, After::Bool(_)));
        if bad { bail!("Invalid string edit."); }
        if paths.iter().any(|o| { let n = o.len().min(path.len()); o[..n] == path[..n] }) { bail!("Duplicate or overlapping string edits."); }
        paths.push(path.clone());
        let mut cursor = &mut expected;
        for (depth, key) in path.iter().enumerate() {
            let last = depth == path.len() - 1;
            match (cursor.is_map(), key) {
                (true, PathKey::Key(k)) => {
                    if !known_keys.contains(k.as_str()) { new_keys.insert(k.clone()); }
                    if last {
                        let cur = cursor.get(k);
                        let ok = match (&change.before, cur) {
                            (Before::Absent, None) => true,
                            (Before::Absent, Some(_)) => false,
                            (Before::Str(s), Some(Node::Str(c))) => s == c,
                            (Before::Bool(x), Some(Node::Bool(c))) => x == c,
                            (Before::Str(_), Some(_)) | (Before::Bool(_), Some(_)) => bail!("Existing value is not of the expected type."),
                            (_, None) => false,
                        };
                        if !ok { bail!("String edit precondition failed."); }
                        let v = match &after { After::Str(s) => Node::Str(s.clone()), After::Bool(x) => Node::Bool(*x), After::Floats(f) => Node::Arr(f.iter().map(|x| Node::Float(*x)).collect()) };
                        cursor.set(k, v);
                    } else {
                        if cursor.get(k).is_none() {
                            if change.before != Before::Absent { bail!("Missing string edit ancestor."); }
                            cursor.set(k, Node::Map(vec![]));
                        }
                        cursor = cursor.get_mut(k).unwrap();
                    }
                }
                (false, PathKey::Index(i)) if cursor.is_arr() && *i < cursor.as_arr().unwrap().len() => {
                    if last {
                        let ok = matches!((&change.before, cursor.idx(*i)), (Before::Str(s), Some(Node::Str(c))) if s == c);
                        if !ok { bail!("String edit precondition failed."); }
                        let v = match &after { After::Str(s) => Node::Str(s.clone()), After::Bool(x) => Node::Bool(*x), After::Floats(f) => Node::Arr(f.iter().map(|x| Node::Float(*x)).collect()) };
                        *cursor.idx_mut(*i).unwrap() = v;
                    } else {
                        cursor = cursor.idx_mut(*i).unwrap();
                    }
                }
                _ => bail!("Invalid string edit path."),
            }
        }
        if let After::Str(s) = &after { new_strings.insert(s.clone()); }
        records.push((path, after));
    }
    if records.is_empty() { return Ok(raw.to_vec()); }
    let keys: Vec<String> = if !new_keys.is_empty() {
        let mut all: std::collections::BTreeSet<String> = b.keys.iter().cloned().collect();
        all.extend(new_keys.iter().cloned());
        all.into_iter().collect()
    } else { b.keys.clone() };
    let old_strings: std::collections::HashSet<&String> = b.strings.iter().collect();
    let mut strings = b.strings.clone();
    strings.extend(new_strings.iter().filter(|s| !old_strings.contains(s)).cloned());
    let key_ids: HashMap<String, u32> = keys.iter().enumerate().map(|(i, k)| (k.clone(), i as u32)).collect();
    let string_ids: HashMap<String, u32> = { let mut m = HashMap::new(); for (i, s) in strings.iter().enumerate() { m.insert(s.clone(), i as u32); } m };
    let mut out = Out { buf: raw.to_vec(), big };
    if !new_keys.is_empty() { let t = out.table(&keys); out.put_u32(4, t); }
    if strings.len() != b.strings.len() { let t = out.table(&strings); out.put_u32(8, t); }
    let mut trie = Trie::default();
    for (path, after) in &records {
        let mut c = &mut trie;
        for k in path { c = c.child_mut(k); }
        c.leaf = Some(after.clone());
    }
    let has_new_keys = !new_keys.is_empty();
    let mut memo: HashMap<usize, u32> = HashMap::new();
    let empty = Trie::default();

    struct Ctx<'a, 'b> { b: &'a Byml<'b>, raw: &'a [u8], key_ids: &'a HashMap<String, u32>, string_ids: &'a HashMap<String, u32>, new_keys: bool, empty: &'a Trie }

    fn value(cx: &Ctx, out: &mut Out, memo: &mut HashMap<usize, u32>, typ: u8, offset: Option<usize>, edits: &Trie) -> Result<(u8, [u8; 4])> {
        if let Some(leaf) = &edits.leaf {
            return Ok(match leaf {
                After::Bool(v) => (0xd0, out.u32b(*v as u32)),
                After::Floats(f) => {
                    out.align(4);
                    let start = out.buf.len() as u32;
                    out.buf.push(0xc0);
                    let n = out.u24b(f.len() as u32);
                    out.buf.extend_from_slice(&n);
                    out.buf.extend(std::iter::repeat(0xd2).take(f.len()));
                    out.align(4);
                    for x in f { let b = out.u32b(x.to_bits()); out.buf.extend_from_slice(&b); }
                    (0xc0, out.u32b(start))
                }
                After::Str(s) => (0xa0, out.u32b(cx.string_ids[s])),
            });
        }
        if typ == 0xc0 || typ == 0xc1 {
            if edits.is_empty() && !cx.new_keys { let o = offset.unwrap(); return Ok((typ, cx.raw[o..o + 4].try_into().unwrap())); }
            let start = offset.map(|o| cx.b.u32(o) as usize);
            let n = node(cx, out, memo, start, typ, edits)?;
            return Ok((typ, out.u32b(n)));
        }
        if !edits.is_empty() { bail!("Cannot traverse a scalar."); }
        let o = offset.unwrap();
        Ok((typ, cx.raw[o..o + 4].try_into().unwrap()))
    }
    fn node(cx: &Ctx, out: &mut Out, memo: &mut HashMap<usize, u32>, start: Option<usize>, typ: u8, edits: &Trie) -> Result<u32> {
        if edits.is_empty() { if let Some(s) = start { if let Some(m) = memo.get(&s) { return Ok(*m); } } }
        let mut entries: Vec<(u32, u8, [u8; 4])> = Vec::new();
        let count = start.map(|s| cx.b.u24(s + 1) as usize).unwrap_or(0);
        if typ == 0xc1 {
            let mut originals: Vec<(String, (u8, usize))> = Vec::new();
            if let Some(s) = start {
                for index in 0..count {
                    let off = s + 4 + index * 8;
                    let k = cx.b.keys[cx.b.u24(off) as usize].clone();
                    if let Some(slot) = originals.iter_mut().find(|(x, _)| *x == k) { slot.1 = (cx.raw[off + 3], off + 4); } else { originals.push((k, (cx.raw[off + 3], off + 4))); }
                }
            }
            let mut all: Vec<String> = originals.iter().map(|(k, _)| k.clone()).collect();
            for (k, _) in &edits.children { if let PathKey::Key(k) = k { if !all.contains(k) { all.push(k.clone()); } } }
            all.sort_by_key(|k| cx.key_ids[k]);
            for key in all {
                let sub = edits.child(&PathKey::Key(key.clone())).unwrap_or(cx.empty);
                let (ct, co) = match originals.iter().find(|(k, _)| *k == key) {
                    Some((_, (t, o))) => (*t, Some(*o)),
                    None => (if sub.leaf.is_some() { 0xa0 } else { 0xc1 }, None),
                };
                let (ct, p) = value(cx, out, memo, ct, co, sub)?;
                entries.push((cx.key_ids[&key], ct, p));
            }
        } else if typ == 0xc0 {
            let s = start.unwrap();
            let values = (s + 4 + count + 3) & !3;
            for index in 0..count {
                let sub = edits.child(&PathKey::Index(index)).unwrap_or(cx.empty);
                let (ct, p) = value(cx, out, memo, cx.raw[s + 4 + index], Some(values + index * 4), sub)?;
                entries.push((index as u32, ct, p));
            }
        } else { bail!("Unsupported container."); }
        out.align(4);
        let target = out.buf.len() as u32;
        out.buf.push(typ);
        let n = out.u24b(entries.len() as u32);
        out.buf.extend_from_slice(&n);
        if typ == 0xc1 {
            for (k, t, p) in &entries { let kb = out.u24b(*k); out.buf.extend_from_slice(&kb); out.buf.push(*t); out.buf.extend_from_slice(p); }
        } else {
            for (_, t, _) in &entries { out.buf.push(*t); }
            out.align(4);
            for (_, _, p) in &entries { out.buf.extend_from_slice(p); }
        }
        if edits.is_empty() { if let Some(s) = start { memo.insert(s, target); } }
        Ok(target)
    }
    let cx = Ctx { b: &b, raw, key_ids: &key_ids, string_ids: &string_ids, new_keys: has_new_keys, empty: &empty };
    let root = b.u32(12) as usize;
    let new_root = node(&cx, &mut out, &mut memo, Some(root), raw[root], &trie)?;
    out.put_u32(12, new_root);
    if root_of(&out.buf)? != expected { bail!("BYML edit changed unexpected semantic content."); }
    Ok(out.buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A made-up document with repeated containers, equal numbers of different types and unsorted keys.
    fn made_up(seed: &mut u64, depth: usize) -> Node {
        let mut next = |n: u64| { *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (*seed >> 33) % n };
        let kind = if depth == 0 { 8 + next(2) } else { next(10) };
        match kind {
            0 => Node::Null, 1 => Node::Bool(next(2) == 0), 2 => Node::Int(next(5) as i32 - 2), 3 => Node::U32(next(4) as u32),
            4 => Node::Float([0.0, -0.0, 1.0, 1.5][next(4) as usize]), 5 => [Node::I64(-3), Node::U64(3), Node::F64(-0.0), Node::F64(2.5)][next(4) as usize].clone(),
            6 | 7 => Node::Str(["", "a", "é", "Actor", "Actors"][next(5) as usize].to_string()),
            _ if depth > 5 => Node::Arr(vec![]),
            8 => { let n = next(if depth < 2 { 40 } else { 4 }); Node::Arr((0..n).map(|_| made_up(seed, depth + 1)).collect()) }
            _ => {
                let n = if depth < 2 { 30 } else { next(5) };
                let mut m = Node::Map(vec![]);
                for _ in 0..n { let k = ["Hash", "a", "Z", "Gyaml", "é", "Dynamic", "b"][{ *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (*seed >> 33) as usize % 7 }]; let v = made_up(seed, depth + 1); m.set(k, v); }
                m
            }
        }
    }
    /// The game compares nothing but bytes: `dump` must never write a document another way.
    #[test]
    fn dump_keeps_its_bytes() {
        use sha2::Digest;
        let (mut seed, mut all, mut size) = (7u64, sha2::Sha256::new(), 0);
        for i in 0..400 {
            let doc = Document { big_endian: i % 5 == 0, version: 7, root: made_up(&mut seed, 0) };
            let raw = dump(&doc);
            assert_eq!(load(&raw).unwrap().root, doc.root);
            all.update(&raw);
            size += raw.len();
        }
        assert_eq!((size, hex::encode(all.finalize())), (267064, "45b9c9beaafe85b98af5ae76b4598156d7187d6b697c989ded7afba4aa0f11f4".to_string()));
    }
    #[test]
    fn roundtrip_small() {
        let doc = Document { big_endian: false, version: 7, root: Node::Map(vec![
            ("b".into(), Node::Arr(vec![Node::Int(1), Node::Float(2.5), Node::I64(-3), Node::Str("x".into())])),
            ("a".into(), Node::Map(vec![("k".into(), Node::Bool(true))])),
            ("c".into(), Node::Arr(vec![Node::Int(1), Node::Float(2.5), Node::I64(-3), Node::Str("x".into())])),
        ]) };
        let raw = dump(&doc);
        let back = load(&raw).unwrap();
        assert_eq!(back.root, doc.root);
        let patched = patch_strings(&raw, &[Change::string(vec!["a".into(), "n".into()], None, "y")]).unwrap();
        assert_eq!(root_of(&patched).unwrap().get("a").unwrap().get("n").unwrap().as_str(), Some("y"));
    }
}

/// Offset of the value slot at `path` (randomize_kokiri.slot); its type must be `expected`.
pub fn slot(b: &Byml, path: &[PathKey], expected: u8) -> Result<usize> {
    let mut off = b.u32(12) as usize;
    for (depth, key) in path.iter().enumerate() {
        let typ = b.data[off];
        let count = b.u24(off + 1) as usize;
        let (value_off, value_type) = match (typ, key) {
            (0xc1, PathKey::Key(k)) => {
                let found: Vec<usize> = (0..count).map(|i| off + 8 + i * 8).filter(|o| b.keys[b.u24(o - 4) as usize] == *k).collect();
                if found.len() != 1 { bail!("Ambiguous field"); }
                (found[0], b.data[found[0] - 1])
            }
            (0xc0, PathKey::Index(i)) if *i < count => (((off + 4 + count + 3) & !3) + i * 4, b.data[off + 4 + i]),
            _ => bail!("Invalid path"),
        };
        if depth == path.len() - 1 {
            if value_type != expected { bail!("Unexpected field type"); }
            return Ok(value_off);
        }
        if value_type != 0xc0 && value_type != 0xc1 { bail!("Invalid intermediate node"); }
        off = b.u32(value_off) as usize;
    }
    bail!("Empty path")
}

pub fn k(s: &str) -> PathKey { PathKey::Key(s.to_string()) }
pub fn ix(i: usize) -> PathKey { PathKey::Index(i) }