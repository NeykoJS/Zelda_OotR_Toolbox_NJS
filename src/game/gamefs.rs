//! The game's files as the generator reads them: NUP members of the update over the base,
//! zstd dictionaries (world_maps.effective_members, inspect_resources).
use crate::formats::nup::Nup;
use crate::formats::resources::{decompress, dictionaries, Dictionaries};
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

/// Decompressed files read more than once, kept up to this size in all.
const KEPT: usize = 256 << 20;
#[derive(Default)]
struct Kept { files: std::collections::HashMap<String, Option<Vec<u8>>>, size: usize }

pub struct GameFs {
    pub nup: Nup,
    pub dicts: Dictionaries,
    /// romfs path → NUP member ('1/romfs/…' replaces '0/romfs/…').
    pub members: BTreeMap<String, String>,
    /// Paths read through `read` since `start_log` (manifest `source_files`).
    pub log: Mutex<Option<std::collections::BTreeSet<String>>>,
    kept: Mutex<Kept>,
}

impl GameFs {
    pub fn open(path: &Path) -> Result<GameFs> {
        let nup = Nup::open(path)?;
        let dicts = dictionaries(&nup)?;
        let mut names: Vec<&String> = nup.entries.keys().collect();
        names.sort();
        let mut members = BTreeMap::new();
        for package in ["0", "1"] {
            let prefix = format!("{package}/romfs/");
            for member in &names {
                if let Some(rest) = member.strip_prefix(&prefix) { members.insert(rest.to_string(), (*member).clone()); }
            }
        }
        Ok(GameFs { nup, dicts, members, log: Default::default(), kept: Default::default() })
    }

    pub fn has(&self, path: &str) -> bool { self.members.contains_key(path) }
    pub fn start_log(&self) { *self.log.lock().unwrap() = Some(Default::default()); }
    /// Run `f` without logging its reads (Python reads through `nup.read` there). Never beside logged reads.
    pub fn unlogged<T>(&self, f: impl FnOnce() -> T) -> T {
        let saved = self.log.lock().unwrap().take();
        let out = f();
        *self.log.lock().unwrap() = saved;
        out
    }
    pub fn take_log(&self) -> std::collections::BTreeSet<String> { self.log.lock().unwrap().take().unwrap_or_default() }

    /// Raw bytes of a resource (compressed as stored).
    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        let member = self.member(path)?;
        self.nup.read(member)
    }
    /// The member of `path`, written down in the log.
    fn member(&self, path: &str) -> Result<&String> {
        let member = self.members.get(path).with_context(|| format!("KeyError: {path}"))?;
        if let Some(log) = self.log.lock().unwrap().as_mut() { if log.insert(path.to_string()) { if let Ok(w) = std::env::var("OOT_TRACE_READ") { if path.contains(&w) { eprintln!("READ {path}\n{}", std::backtrace::Backtrace::force_capture()); } } } }
        Ok(member)
    }

    /// Decompressed bytes of a `.zs` resource.
    pub fn read_plain(&self, path: &str) -> Result<Vec<u8>> {
        let member = self.member(path)?;
        if let Some(Some(raw)) = self.kept.lock().unwrap().files.get(path) { return Ok(raw.clone()); }
        let raw = self.decompress(&self.nup.read(member)?)?;
        // Most files are read once: only the second reading keeps one.
        let mut kept = self.kept.lock().unwrap();
        match kept.files.get(path) {
            None => { kept.files.insert(path.to_string(), None); }
            Some(None) if kept.size + raw.len() <= KEPT => { kept.size += raw.len(); kept.files.insert(path.to_string(), Some(raw.clone())); }
            Some(_) => {}
        }
        Ok(raw)
    }

    pub fn decompress(&self, data: &[u8]) -> Result<Vec<u8>> { decompress(data, &self.dicts) }
}
