//! The game's files as the generator reads them: NUP members of the update over the base,
//! zstd dictionaries (world_maps.effective_members, inspect_resources).
use crate::formats::nup::Nup;
use crate::formats::resources::{decompress, dictionaries, Dictionaries};
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::Path;

pub struct GameFs {
    pub nup: Nup,
    pub dicts: Dictionaries,
    /// romfs path → NUP member ('1/romfs/…' replaces '0/romfs/…').
    pub members: BTreeMap<String, String>,
    /// Paths read through `read` since `start_log` (manifest `source_files`).
    pub log: std::cell::RefCell<Option<std::collections::BTreeSet<String>>>,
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
        Ok(GameFs { nup, dicts, members, log: Default::default() })
    }

    pub fn has(&self, path: &str) -> bool { self.members.contains_key(path) }
    pub fn start_log(&self) { *self.log.borrow_mut() = Some(Default::default()); }
    /// Run `f` without logging its reads (Python reads through `nup.read` there).
    pub fn unlogged<T>(&self, f: impl FnOnce() -> T) -> T {
        let saved = self.log.borrow_mut().take();
        let out = f();
        *self.log.borrow_mut() = saved;
        out
    }
    pub fn take_log(&self) -> std::collections::BTreeSet<String> { self.log.borrow_mut().take().unwrap_or_default() }

    /// Raw bytes of a resource (compressed as stored).
    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        let member = self.members.get(path).with_context(|| format!("KeyError: {path}"))?;
        if let Some(log) = self.log.borrow_mut().as_mut() { if log.insert(path.to_string()) { if let Ok(w) = std::env::var("OOT_TRACE_READ") { if path.contains(&w) { eprintln!("READ {path}\n{}", std::backtrace::Backtrace::force_capture()); } } } }
        self.nup.read(member)
    }

    /// Decompressed bytes of a `.zs` resource.
    pub fn read_plain(&self, path: &str) -> Result<Vec<u8>> { self.decompress(&self.read(path)?) }

    pub fn decompress(&self, data: &[u8]) -> Result<Vec<u8>> { decompress(data, &self.dicts) }
}
