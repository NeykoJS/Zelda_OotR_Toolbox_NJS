//! Read-only decoder for the remake's progress.sav.
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub const MAGIC: u32 = 0x01020304;
pub const FORMAT_VERSION: u32 = 0x002D80EB;
pub const PROGRESS_TYPE_HASH: u32 = 0xA3DB7114;
pub const MAX_SAVE_SIZE: usize = 16 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("{0}")]
    Format(String),
    #[error("Save being written; read it again.")]
    Changed,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

fn fmt<T>(m: &str) -> Result<T, SaveError> { Err(SaveError::Format(m.into())) }

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub bools: HashMap<u32, bool>,
    pub bool64: std::collections::HashSet<u64>,
    pub ints: HashMap<u32, i64>,
    pub uints: HashMap<u32, u32>,
    pub int64: HashMap<u32, i64>,
    pub uint64: HashMap<u32, u64>,
    pub enums: HashMap<u32, u32>,
    pub strings: HashMap<u32, String>,
    pub format_version: u32,
    pub sha256: String,
    pub path: Option<PathBuf>,
    pub mtime_ns: u128,
    pub size: u64,
    /// Every Bool64bitKey flag is known (a save file; the running game when its table was read).
    pub bool64_complete: bool,
    /// The counters (Int table) are unknown: a snapshot of the running game alone.
    pub ints_unknown: bool,
    /// "save" or "memory".
    pub source: &'static str,
}

fn u32at(d: &[u8], o: usize) -> u32 { u32::from_le_bytes(d[o..o + 4].try_into().unwrap()) }
fn u64at(d: &[u8], o: usize) -> u64 { u64::from_le_bytes(d[o..o + 8].try_into().unwrap()) }

pub fn decode_progress(data: &[u8]) -> Result<Snapshot, SaveError> {
    if !(32 + 33 * 8 + 16 <= data.len() && data.len() <= MAX_SAVE_SIZE) { return fmt("Truncated save or unsupported size."); }
    let (magic, version, table_end) = (u32at(data, 0), u32at(data, 4), u32at(data, 8) as usize);
    if magic != MAGIC || version != FORMAT_VERSION { return fmt("Unsupported save format."); }
    if data[12..32].iter().any(|b| *b != 0) { return fmt("Unsupported save header."); }
    if table_end % 8 != 0 || !(32 + 33 * 8 <= table_end && table_end <= data.len() - 8) { return fmt("Invalid save table bound."); }
    let mut sections: Vec<BTreeMap<u32, u32>> = vec![BTreeMap::new(); 33];
    let mut section: i64 = -1;
    let mut off = 32;
    while off < table_end {
        let (key, value) = (u32at(data, off), u32at(data, off + 4));
        if key == 0 {
            if value as i64 != section + 1 || value as usize >= sections.len() { return fmt("Invalid save type sequence."); }
            section = value as i64;
        } else {
            if section < 0 || sections[section as usize].contains_key(&key) { return fmt("Duplicate save key or missing table."); }
            sections[section as usize].insert(key, value);
        }
        off += 8;
    }
    if section != 32 { return fmt("Incomplete save tables."); }
    if sections[32].len() != 1 || !sections[32].contains_key(&PROGRESS_TYPE_HASH) { return fmt("This file is not a progress save."); }
    let span = |pointer: usize, size: usize| -> Result<&[u8], SaveError> {
        if pointer < table_end || pointer + size > data.len() { return fmt("Save data out of bounds."); }
        Ok(&data[pointer..pointer + size])
    };
    let mut snap = Snapshot { format_version: version, bool64_complete: true, source: "save", ..Default::default() };
    for (k, v) in &sections[0] {
        if *v > 1 { return fmt("Invalid save boolean value."); }
        snap.bools.insert(*k, *v == 1);
    }
    for (k, v) in &sections[2] { snap.ints.insert(*k, *v as i32 as i64); }
    if sections[20].keys().any(|k| snap.ints.contains_key(k)) { return fmt("Ambiguous integer key in the save."); }
    for (k, v) in &sections[20] { snap.ints.insert(*k, *v as i64); snap.uints.insert(*k, *v); }
    for (type_id, size) in [(12usize, 16usize), (14, 32), (16, 64)] {
        for (k, p) in &sections[type_id] {
            let raw = span(*p as usize, size)?;
            let Some(end) = raw.iter().position(|b| *b == 0) else { return fmt("Unterminated save string.") };
            let Ok(s) = std::str::from_utf8(&raw[..end]) else { return fmt("Invalid UTF-8 save string.") };
            if snap.strings.contains_key(k) { return fmt("Ambiguous string key in the save."); }
            snap.strings.insert(*k, s.to_string());
        }
    }
    for (k, p) in &sections[22] { snap.int64.insert(*k, u64at(span(*p as usize, 8)?, 0) as i64); }
    for (k, p) in &sections[24] { snap.uint64.insert(*k, u64at(span(*p as usize, 8)?, 0)); }
    let sparse = sections[32][&PROGRESS_TYPE_HASH] as usize;
    span(sparse, 8)?;
    if sparse % 4 != 0 { return fmt("Invalid collection table alignment."); }
    let (mut prev, mut cursor, mut terminated) = (0u64, sparse, false);
    while cursor + 8 <= data.len() {
        let v = u64at(data, cursor);
        cursor += 8;
        if v == 0 { terminated = true; break; }
        if v <= prev { return fmt("Unsorted or duplicate collection keys."); }
        snap.bool64.insert(v);
        prev = v;
    }
    if !terminated { return fmt("Truncated or unterminated collection table."); }
    if data[cursor..].iter().any(|b| *b != 0) { return fmt("Inconsistent end of save."); }
    for (type_id, values) in sections.iter().enumerate() {
        if [0, 2, 4, 6, 20].contains(&type_id) { continue; }
        for p in values.values() { span(*p as usize, 1)?; }
    }
    snap.enums = sections[6].iter().map(|(k, v)| (*k, *v)).collect();
    snap.sha256 = hex::encode(Sha256::digest(data));
    Ok(snap)
}

fn stamp(m: &std::fs::Metadata) -> (u64, u128) {
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
    (m.len(), t)
}

fn read_once(path: &Path) -> Result<(Vec<u8>, std::fs::Metadata), SaveError> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let before = f.metadata()?;
    if before.len() as usize > MAX_SAVE_SIZE { return fmt("Save too large."); }
    let mut data = vec![];
    f.by_ref().take(MAX_SAVE_SIZE as u64 + 1).read_to_end(&mut data)?;
    let after = f.metadata()?;
    if stamp(&before) != stamp(&after) || data.len() as u64 != after.len() { return Err(SaveError::Changed); }
    Ok((data, after))
}

pub fn load_snapshot(path: &Path) -> Result<Snapshot, SaveError> {
    let path = crate::paths::resolve(path);
    for attempt in 0..3 {
        let r = (|| {
            let (first, fs) = read_once(&path)?;
            let (second, ss) = read_once(&path)?;
            if first != second || stamp(&fs) != stamp(&ss) { return Err(SaveError::Changed); }
            let mut snap = decode_progress(&second)?;
            snap.path = Some(path.clone());
            snap.mtime_ns = stamp(&ss).1;
            snap.size = ss.len();
            Ok(snap)
        })();
        match r {
            Err(SaveError::Changed) if attempt < 2 => std::thread::sleep(std::time::Duration::from_millis(20)),
            other => return other,
        }
    }
    unreachable!()
}
