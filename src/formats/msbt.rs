//! Minimal MSBT (LMS message) reader/writer: UTF-8, little-endian, LBL1 + TXT2 only (msbt.py).
use anyhow::{bail, Result};

pub const MAGIC: &[u8] = b"MsgStdBn";
const PAD: u8 = 0xab;

pub fn label_hash(label: &str, buckets: u32) -> u32 {
    let mut v: u32 = 0;
    for &c in label.as_bytes() { v = v.wrapping_mul(0x492).wrapping_add(c as u32); }
    v % buckets
}

#[derive(Clone, Debug)]
pub struct Msbt {
    pub header: Vec<u8>,
    pub sections: Vec<([u8; 4], Vec<u8>)>,
    /// label -> text index, in insertion order.
    pub labels: Vec<(String, u32)>,
    pub texts: Vec<Vec<u8>>,
    pub buckets: u32,
}

fn u32le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }

impl Msbt {
    pub fn index(&self, label: &str) -> Option<u32> { self.labels.iter().find(|(l, _)| l == label).map(|(_, i)| *i) }
    pub fn get(&self, label: &str) -> Option<&Vec<u8>> { self.index(label).map(|i| &self.texts[i as usize]) }
    pub fn add(&mut self, label: &str, text: &str) -> Result<()> {
        if self.index(label).is_some() { bail!("Label already present: {label}"); }
        let raw = text.as_bytes();
        if raw.iter().any(|b| matches!(b, 0 | 0x0e | 0x0f)) { bail!("Invalid message text."); }
        self.labels.push((label.to_string(), self.texts.len() as u32));
        let mut t = raw.to_vec();
        t.push(0);
        self.texts.push(t);
        Ok(())
    }
    pub fn add_copy(&mut self, label: &str, source: &str) -> Result<()> {
        if self.index(label).is_some() { bail!("Label already present: {label}"); }
        let raw = match self.get(source) { Some(r) => r.clone(), None => bail!("Message not found: {source}") };
        self.labels.push((label.to_string(), self.texts.len() as u32));
        self.texts.push(raw);
        Ok(())
    }
    pub fn set_text(&mut self, label: &str, raw: Vec<u8>) -> Result<()> {
        match self.index(label) { Some(i) => { self.texts[i as usize] = raw; Ok(()) } None => bail!("Message not found: {label}") }
    }
}

pub fn load(data: &[u8]) -> Result<Msbt> {
    if data.len() < 0x20 || &data[..8] != MAGIC || data[8..10] != [0xff, 0xfe] || data[0x0c] != 0 {
        bail!("Unsupported MSBT (UTF-8 little-endian expected).");
    }
    let count = u16::from_le_bytes([data[0x0e], data[0x0f]]);
    let mut offset = 0x20usize;
    let mut sections = Vec::new();
    for _ in 0..count {
        let magic: [u8; 4] = data[offset..offset + 4].try_into().unwrap();
        let size = u32le(data, offset + 4) as usize;
        sections.push((magic, data[offset + 0x10..offset + 0x10 + size].to_vec()));
        offset = (offset + 0x10 + size + 15) & !15;
    }
    if offset != data.len() || u32le(data, 0x12) as usize != data.len() { bail!("Unexpected MSBT size."); }
    let find = |m: &[u8; 4]| sections.iter().rev().find(|(x, _)| x == m).map(|(_, b)| b.clone());
    let names: std::collections::BTreeSet<[u8; 4]> = sections.iter().map(|(m, _)| *m).collect();
    if names.len() != 2 || !names.contains(b"LBL1") || !names.contains(b"TXT2") { bail!("Sections MSBT inattendues."); }
    let lbl = find(b"LBL1").unwrap();
    let buckets = u32le(&lbl, 0);
    let mut labels: Vec<(String, u32)> = Vec::new();
    for bucket in 0..buckets as usize {
        let (number, mut position) = (u32le(&lbl, 4 + 8 * bucket), u32le(&lbl, 8 + 8 * bucket) as usize);
        for _ in 0..number {
            let length = lbl[position] as usize;
            let name = String::from_utf8_lossy(&lbl[position + 1..position + 1 + length]).into_owned();
            let v = u32le(&lbl, position + 1 + length);
            if let Some(s) = labels.iter_mut().find(|(l, _)| *l == name) { s.1 = v; } else { labels.push((name, v)); }
            position += 5 + length;
        }
    }
    let txt = find(b"TXT2").unwrap();
    let number = u32le(&txt, 0) as usize;
    let mut offsets: Vec<usize> = (0..number).map(|i| u32le(&txt, 4 + 4 * i) as usize).collect();
    offsets.push(txt.len());
    let texts = (0..number).map(|i| txt[offsets[i]..offsets[i + 1]].to_vec()).collect();
    Ok(Msbt { header: data[..0x20].to_vec(), sections, labels, texts, buckets })
}

fn txt2(texts: &[Vec<u8>]) -> Vec<u8> {
    let mut head = (texts.len() as u32).to_le_bytes().to_vec();
    let mut position = 4 + 4 * texts.len() as u32;
    for t in texts { head.extend_from_slice(&position.to_le_bytes()); position += t.len() as u32; }
    for t in texts { head.extend_from_slice(t); }
    head
}

fn lbl1(raw: &[u8], m: &Msbt) -> Vec<u8> {
    let buckets = m.buckets as usize;
    let mut known: Vec<Vec<String>> = Vec::with_capacity(buckets);
    for bucket in 0..buckets {
        let (number, mut position) = (u32le(raw, 4 + 8 * bucket), u32le(raw, 8 + 8 * bucket) as usize);
        let mut entries = Vec::new();
        for _ in 0..number {
            let length = raw[position] as usize;
            entries.push(String::from_utf8_lossy(&raw[position + 1..position + 1 + length]).into_owned());
            position += 5 + length;
        }
        known.push(entries);
    }
    let seen: std::collections::HashSet<String> = known.iter().flatten().cloned().collect();
    for (name, _) in &m.labels {
        if !seen.contains(name) { known[label_hash(name, m.buckets) as usize].push(name.clone()); }
    }
    let mut head = (m.buckets).to_le_bytes().to_vec();
    let mut body = Vec::new();
    let start = 4 + 8 * buckets;
    for entries in &known {
        head.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        head.extend_from_slice(&((start + body.len()) as u32).to_le_bytes());
        for name in entries {
            let e = name.as_bytes();
            body.push(e.len() as u8);
            body.extend_from_slice(e);
            body.extend_from_slice(&m.index(name).unwrap_or(0).to_le_bytes());
        }
    }
    head.extend_from_slice(&body);
    head
}

pub fn dump(m: &Msbt) -> Vec<u8> {
    let mut out = m.header.clone();
    for (magic, raw) in &m.sections {
        let raw = match magic { b"LBL1" => lbl1(raw, m), b"TXT2" => txt2(&m.texts), _ => raw.clone() };
        out.extend_from_slice(magic);
        out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        out.extend_from_slice(&[0u8; 8]);
        out.extend_from_slice(&raw);
        while out.len() % 16 != 0 { out.push(PAD); }
    }
    let n = out.len() as u32;
    out[0x12..0x16].copy_from_slice(&n.to_le_bytes());
    out
}
