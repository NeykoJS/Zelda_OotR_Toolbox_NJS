//! Effect/sound link files (XLNK layout 0x24): graft one call tree between users (xlink.py).
use anyhow::{bail, Result};

const USER_COUNT: usize = 0x48;
const CONDITION_POS: usize = 0x50;
const USER_HASHES: usize = 0x60;
const USER_HEADER_SIZE: usize = 0x38; // '<IHH9I4xQ'
const CALL_SIZE: usize = 0x30;        // '<QhHiiIIIQQ'
const CONTAINER_FLAG: i64 = 1;
const NO_CONDITION: i64 = 0xffffffff;
const GRID: u32 = 5;
const GRID_HEAD: usize = 0x28;

fn container_size(kind: u32) -> Option<usize> { match kind { 0 => Some(0x20), 3 | 4 | 6 => Some(0x10), _ => None } }
fn align(v: usize, a: usize) -> usize { v.div_ceil(a) * a }
fn u32le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn i32le(b: &[u8], o: usize) -> i32 { i32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn u64le(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
pub fn crc32(b: &[u8]) -> u32 { crc32fast::hash(b) }

/// USER_HEADER fields: I, H, H, 9×I, Q (header[-1] = trigger table position).
#[derive(Clone, Debug)]
struct Header { a: u32, locals: u16, h2: u16, rest: [u32; 9], tail: u64 }
impl Header {
    fn read(d: &[u8], o: usize) -> Header {
        let mut rest = [0u32; 9];
        for (i, r) in rest.iter_mut().enumerate() { *r = u32le(d, o + 8 + 4 * i); }
        Header { a: u32le(d, o), locals: u16::from_le_bytes([d[o + 4], d[o + 5]]), h2: u16::from_le_bytes([d[o + 6], d[o + 7]]), rest, tail: u64le(d, o + 0x30) }
    }
    fn pack(&self) -> Vec<u8> {
        let mut v = self.a.to_le_bytes().to_vec();
        v.extend_from_slice(&self.locals.to_le_bytes());
        v.extend_from_slice(&self.h2.to_le_bytes());
        for r in &self.rest { v.extend_from_slice(&r.to_le_bytes()); }
        v.extend_from_slice(&[0u8; 4]);
        v.extend_from_slice(&self.tail.to_le_bytes());
        v
    }
    // Python indices: header[1]=locals, header[3]=call count (rest[0]), header[4]=assets (rest[1]).
    fn calls(&self) -> usize { self.rest[0] as usize }
}

/// CALL fields: Q h H i i I I I Q Q -> [name, asset, flags, emit, parent, guid, crc, ?, param, condition].
#[derive(Clone, Debug)]
struct Call([i64; 10]);
impl Call {
    fn read(d: &[u8], o: usize) -> Call {
        Call([u64le(d, o) as i64, i16::from_le_bytes([d[o + 8], d[o + 9]]) as i64, u16::from_le_bytes([d[o + 10], d[o + 11]]) as i64,
              i32le(d, o + 12) as i64, i32le(d, o + 16) as i64, u32le(d, o + 20) as i64, u32le(d, o + 24) as i64, u32le(d, o + 28) as i64,
              u64le(d, o + 32) as i64, u64le(d, o + 40) as i64])
    }
    fn pack(&self) -> Vec<u8> {
        let c = &self.0;
        let mut v = (c[0] as u64).to_le_bytes().to_vec();
        v.extend_from_slice(&(c[1] as i16).to_le_bytes());
        v.extend_from_slice(&(c[2] as u16).to_le_bytes());
        v.extend_from_slice(&(c[3] as i32).to_le_bytes());
        v.extend_from_slice(&(c[4] as i32).to_le_bytes());
        v.extend_from_slice(&(c[5] as u32).to_le_bytes());
        v.extend_from_slice(&(c[6] as u32).to_le_bytes());
        v.extend_from_slice(&(c[7] as u32).to_le_bytes());
        v.extend_from_slice(&(c[8] as u64).to_le_bytes());
        v.extend_from_slice(&(c[9] as u64).to_le_bytes());
        v
    }
}

pub struct Xlink { data: Vec<u8>, hashes: Vec<u32>, offset_table: usize, offsets: Vec<u64>, condition_pos: u64, name_pos: u64, user_params: usize, ends: Vec<(u64, u64)> }

impl Xlink {
    pub fn new(data: &[u8]) -> Result<Xlink> {
        if data.len() < 0x60 || &data[..4] != b"XLNK" || u32le(data, 8) != 0x24 { bail!("XLNK version 0x24 expected."); }
        let count = u32le(data, USER_COUNT) as usize;
        let hashes: Vec<u32> = (0..count).map(|i| u32le(data, USER_HASHES + 4 * i)).collect();
        let offset_table = align(USER_HASHES + 4 * count, 8);
        let offsets: Vec<u64> = (0..count).map(|i| u64le(data, offset_table + 8 * i)).collect();
        let (condition_pos, name_pos) = (u64le(data, CONDITION_POS), u64le(data, CONDITION_POS + 8));
        let user_params = u32le(data, offset_table + 8 * count + 4) as usize;
        let mut ends: Vec<u64> = offsets.clone();
        ends.sort();
        ends.push(condition_pos);
        let ends = (0..ends.len() - 1).map(|i| (ends[i], ends[i + 1])).collect();
        Ok(Xlink { data: data.to_vec(), hashes, offset_table, offsets, condition_pos, name_pos, user_params, ends })
    }
    fn name(&self, offset: i64) -> Vec<u8> {
        let start = (self.name_pos as i64 + offset) as usize;
        let end = self.data[start..].iter().position(|b| *b == 0).map(|p| start + p).unwrap_or(self.data.len());
        self.data[start..end].to_vec()
    }
    fn user(&self, name: &str) -> Result<User> {
        let key = crc32(name.as_bytes());
        let i = match self.hashes.iter().position(|h| *h == key) { Some(i) => i, None => bail!("XLNK user {name} not found.") };
        let start = self.offsets[i];
        let end = self.ends.iter().find(|(s, _)| *s == start).map(|(_, e)| *e).unwrap();
        User::new(self, start as usize, end as usize)
    }
}

struct User { start: usize, end: usize, header: Header, prefix: Vec<u8>, sorted: Vec<u16>, calls: Vec<Call>, containers: Vec<u8>, triggers: Vec<u8>, names: Vec<Vec<u8>> }

impl User {
    fn new(x: &Xlink, start: usize, end: usize) -> Result<User> {
        let d = &x.data;
        let header = Header::read(d, start);
        let (locals, calls) = (header.locals as usize, header.calls());
        let params = start + USER_HEADER_SIZE + 8 * locals;
        let sorted_pos = params + 4 * x.user_params;
        let prefix = d[start + USER_HEADER_SIZE..sorted_pos].to_vec();
        let sorted = (0..calls).map(|i| u16::from_le_bytes([d[sorted_pos + 2 * i], d[sorted_pos + 2 * i + 1]])).collect();
        let call_pos = start + align(sorted_pos + 2 * calls - start, 4);
        let calls_v: Vec<Call> = (0..calls).map(|i| Call::read(d, call_pos + i * CALL_SIZE)).collect();
        let container_pos = call_pos + CALL_SIZE * calls;
        let trigger_pos = start + header.tail as usize;
        let containers = d[container_pos..trigger_pos].to_vec();
        let triggers = d[trigger_pos..end].to_vec();
        let mut names = Vec::new();
        for (i, c) in calls_v.iter().enumerate() {
            let n = x.name(c.0[0]);
            if c.0[6] as u32 != crc32(&n) { bail!("XLNK call {i} of user at {start:#x}: key hash mismatch."); }
            names.push(n);
        }
        Ok(User { start, end, header, prefix, sorted, calls: calls_v, containers, triggers, names })
    }
    fn key(&self, x: &Xlink, index: usize) -> Vec<u8> { if index < self.names.len() { self.names[index].clone() } else { x.name(self.calls[index].0[0]) } }
    fn top_call(&self, x: &Xlink, key: &str) -> Result<usize> {
        let found: Vec<usize> = (0..self.calls.len()).filter(|&i| self.calls[i].0[4] == -1 && self.key(x, i) == key.as_bytes()).collect();
        if found.len() != 1 { bail!("Expected one top-level XLNK call {key}, found {}.", found.len()); }
        Ok(found[0])
    }
    fn container(&self, index: usize) -> Result<(u32, i32, i32, Vec<u8>)> {
        let offset = self.calls[index].0[8] as usize;
        let c = &self.containers;
        let (kind, first, last) = (u32le(c, offset), i32le(c, offset + 4), i32le(c, offset + 8));
        let size = if kind == GRID {
            let (rows, columns) = (c[offset + 0x26] as usize, c[offset + 0x27] as usize);
            GRID_HEAD + 4 * (rows + columns + rows * columns)
        } else if let Some(s) = container_size(kind) { s } else { bail!("Unsupported XLNK container type {kind}.") };
        Ok((kind, first, last, c[offset..offset + size].to_vec()))
    }
    fn children(&self, index: usize) -> Result<Vec<usize>> {
        if self.calls[index].0[2] & CONTAINER_FLAG == 0 { return Ok(vec![]); }
        let (_, first, last, _) = self.container(index)?;
        for child in first..=last {
            if self.calls[child as usize].0[4] != index as i64 { bail!("XLNK call {child} is not a child of {index}."); }
        }
        Ok((first as usize..=last as usize).collect())
    }
    fn find(&self, x: &Xlink, path: &[&str]) -> Result<usize> {
        let mut index = self.top_call(x, path[0])?;
        for key in &path[1..] {
            let found: Vec<usize> = self.children(index)?.into_iter().filter(|&c| self.key(x, c) == key.as_bytes()).collect();
            if found.len() != 1 { bail!("Expected one XLNK call {key} under {}, found {}.", path[0], found.len()); }
            index = found[0];
        }
        Ok(index)
    }
    fn tree(&self, index: usize) -> Result<Vec<usize>> {
        let mut order = vec![index];
        let mut i = 0;
        while i < order.len() { let c = self.children(order[i])?; order.extend(c); i += 1; }
        Ok(order)
    }
    fn build(&self) -> Vec<u8> {
        let mut out = self.header.pack();
        out.extend_from_slice(&self.prefix);
        for s in &self.sorted { out.extend_from_slice(&s.to_le_bytes()); }
        let pad = align(out.len(), 4) - out.len();
        out.extend(std::iter::repeat(0).take(pad));
        for c in &self.calls { out.extend(c.pack()); }
        out.extend_from_slice(&self.containers);
        out.extend_from_slice(&self.triggers);
        out
    }
}

/// `data` where `target`'s top-level call `key` plays a tree of `source` (xlink.graft_call).
pub fn graft_call(data: &[u8], source: &str, target: &str, key: &str, source_path: Option<&[&str]>) -> Result<Vec<u8>> {
    let x = Xlink::new(data)?;
    let src = x.user(source)?;
    let mut dst = x.user(target)?;
    let default_path = [key];
    let root = src.find(&x, source_path.unwrap_or(&default_path))?;
    let slot = dst.top_call(&x, key)?;
    let order = src.tree(root)?;
    let mut new_index: Vec<(usize, usize)> = vec![(root, slot)];
    for call in &order[1..] { let n = dst.calls.len() + new_index.len() - 1; new_index.push((*call, n)); }
    let ni = |c: i64| -> i64 { new_index.iter().find(|(a, _)| *a as i64 == c).map(|(_, b)| *b as i64).unwrap_or(-1) };
    let guids: std::collections::HashSet<i64> = dst.calls.iter().map(|c| c.0[5]).collect();
    let mut free_assets: Vec<i64> = if dst.calls[slot].0[1] >= 0 { vec![dst.calls[slot].0[1]] } else { vec![] };
    let mut assets = dst.header.rest[1] as i64;
    let mut containers = dst.containers.clone();
    let mut added = Vec::new();
    let mut added_names = Vec::new();
    for &call in &order {
        let mut record = src.calls[call].clone();
        if call == root {
            record.0[0] = dst.calls[slot].0[0];
            record.0[5] = dst.calls[slot].0[5];
            record.0[6] = dst.calls[slot].0[6];
            record.0[9] = NO_CONDITION;
        } else if guids.contains(&record.0[5]) {
            bail!("XLNK GUID {:#x} already used by {target}.", record.0[5]);
        }
        record.0[4] = if call != root { ni(record.0[4]) } else { -1 };
        if record.0[2] & CONTAINER_FLAG != 0 {
            let (kind, first, last, mut raw) = src.container(call)?;
            raw[4..8].copy_from_slice(&(ni(first as i64) as i32).to_le_bytes());
            raw[8..12].copy_from_slice(&(ni(last as i64) as i32).to_le_bytes());
            if kind == GRID {
                let (rows, columns) = (raw[0x26] as usize, raw[0x27] as usize);
                let cells = GRID_HEAD + 4 * (rows + columns);
                for cell in 0..rows * columns {
                    let v = i32le(&raw, cells + 4 * cell);
                    if v >= 0 { raw[cells + 4 * cell..cells + 4 * cell + 4].copy_from_slice(&(ni(v as i64) as i32).to_le_bytes()); }
                }
            }
            let pad = align(containers.len(), 4) - containers.len();
            containers.extend(std::iter::repeat(0).take(pad));
            record.0[8] = containers.len() as i64;
            containers.extend_from_slice(&raw);
        } else if let Some(a) = free_assets.pop() {
            record.0[1] = a;
        } else {
            record.0[1] = assets;
            assets += 1;
        }
        if call == root { dst.calls[slot] = record; } else { added.push(record); added_names.push(src.names[call].clone()); }
    }
    let n_added = added.len();
    dst.calls.extend(added);
    dst.names.extend(added_names);
    dst.header.rest[0] = dst.calls.len() as u32;
    dst.header.rest[1] = assets as u32;
    let old_size = dst.end - dst.start;
    let mut order_by_key: Vec<u16> = dst.sorted.clone();
    order_by_key.extend((dst.calls.len() - n_added..dst.calls.len()).map(|i| i as u16));
    let names = dst.names.clone();
    order_by_key.sort_by(|a, b| names[*a as usize].cmp(&names[*b as usize]));
    dst.sorted = order_by_key;
    let head = dst.build().len() - dst.containers.len() - dst.triggers.len();
    let trigger_pos = head + containers.len();
    let pad = ((dst.header.tail as i64 - trigger_pos as i64).rem_euclid(8)) as usize;
    containers.extend(std::iter::repeat(0).take(pad));
    dst.containers = containers;
    dst.header.tail = (head + dst.containers.len()) as u64;
    let user = dst.build();
    let delta = user.len() as i64 - old_size as i64;
    if delta % 8 != 0 { bail!("XLNK user grew by an unaligned size."); }
    let mut out = data[..dst.start].to_vec();
    out.extend_from_slice(&user);
    out.extend_from_slice(&data[dst.end..]);
    let size = (u32le(&out, 4) as i64 + delta) as u32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    out[CONDITION_POS..CONDITION_POS + 8].copy_from_slice(&((x.condition_pos as i64 + delta) as u64).to_le_bytes());
    out[CONDITION_POS + 8..CONDITION_POS + 16].copy_from_slice(&((x.name_pos as i64 + delta) as u64).to_le_bytes());
    for (i, o) in x.offsets.iter().enumerate() {
        let v = if *o as usize > dst.start { (*o as i64 + delta) as u64 } else { *o };
        out[x.offset_table + 8 * i..x.offset_table + 8 * i + 8].copy_from_slice(&v.to_le_bytes());
    }
    Ok(out)
}
