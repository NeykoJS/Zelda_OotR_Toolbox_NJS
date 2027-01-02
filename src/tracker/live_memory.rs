//! Real-time GameData from the running game (Longshot 4.x / Hookshot), Windows only.
//!
//! Layout checked on Longshot 4.2.0 (21/12/2026), same as Hookshot 2.x:
//! - guest memory is one window at host address HOST_BASE (host = base + guest);
//! - the guest pointer at GAMEDATA_SLOT points to a holder whose first word is the GameDataMgr;
//! - GameDataMgr+32: (hash u32, index u32) open-addressing table, its size u32 at +44;
//! - GameDataMgr+24: Bool entries, 24 bytes each, value byte at +22; their count u32 at +16;
//! - GameDataMgr+0xC58: Bool64bitKey count u32, records pointer at +0xC60 (16-byte records:
//!   u64 key, u32 reset type, u8 value at +12).
//! Reads only, except `set_bool` (one value byte, used by the Archipelago mailbox) and the request of the DeathLink (one counter).
use crate::archipelago::deathlink::{LinkLife, Look, REQUEST_FLAG};
use crate::tracker::auto_tracker::{LiveSnapshot, LiveSource};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

pub const HOST_BASE: u64 = 0x1000_0000_0000;
pub const GAMEDATA_SLOT: u64 = 0x84C9_E180;
pub const EVENTMGR_SLOT: u64 = 0x84C9_E090;
pub const EVENT_PLAYING_OFFSET: u64 = 104;
pub const SEQUENCE_IS_CHILDHOOD: u32 = 0xCEA2_20D3;
const MAX_TABLE: u32 = 1 << 20;
const MAX_BOOLS: u32 = 1 << 20;
const BOOL64_TYPE: u64 = 0xC58;
const BOOL64_RECORD: usize = 16;
pub const BOOL64_PROBE: u64 = 0xECDC_46B4_09ED_7D38;

#[derive(Debug, Clone)]
pub struct LiveUnavailable(pub String);
impl std::fmt::Display for LiveUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
}
fn un<T>(s: impl Into<String>) -> Result<T, LiveUnavailable> { Err(LiveUnavailable(s.into())) }

/// {hash: bool} from the raw hash table and Bool entries (pure).
pub fn parse_bools(table: &[u8], entries: &[u8], count: u32) -> HashMap<u32, bool> {
    let mut out = HashMap::new();
    for slot in 0..table.len() / 8 {
        let key = u32::from_le_bytes(table[slot * 8..slot * 8 + 4].try_into().unwrap());
        let index = u32::from_le_bytes(table[slot * 8 + 4..slot * 8 + 8].try_into().unwrap());
        if key != 0 && index < count && entries.len() >= (index as usize + 1) * 24 {
            out.insert(key, entries[index as usize * 24 + 22] & 1 == 1);
        }
    }
    out
}

/// Set Bool64bitKey flags, or None when `records` is not the table knowing BOOL64_PROBE (pure).
pub fn parse_bool64(records: &[u8], count: u32) -> Option<HashSet<u64>> {
    let mut keys: Vec<u64> = Vec::with_capacity(count as usize);
    let mut flags = HashSet::new();
    let mut sorted_end: Option<usize> = None;
    for i in 0..count as usize {
        if records.len() < (i + 1) * BOOL64_RECORD { break; }
        let key = u64::from_le_bytes(records[i * 16..i * 16 + 8].try_into().unwrap());
        let value = records[i * 16 + 12];
        if sorted_end.is_none() && !keys.is_empty() && key <= *keys.last().unwrap() { sorted_end = Some(i); }
        keys.push(key);
        if value == 1 { flags.insert(key); }
    }
    let head = &keys[..sorted_end.unwrap_or(keys.len())];
    if head.binary_search(&BOOL64_PROBE).is_ok() { Some(flags) } else { None }
}

/// Index of Bool `key` in the raw (hash, index) table (pure).
pub fn bool_slot(table: &[u8], size: u32, key: u32) -> Option<u32> {
    for probe in 0..size {
        let slot = ((key as u64 + probe as u64) % size as u64) as usize;
        if table.len() < slot * 8 + 8 { return None; }
        let found = u32::from_le_bytes(table[slot * 8..slot * 8 + 4].try_into().unwrap());
        let index = u32::from_le_bytes(table[slot * 8 + 4..slot * 8 + 8].try_into().unwrap());
        if found == 0 { return None; }
        if found == key { return Some(index); }
    }
    None
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, STILL_ACTIVE};
    use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE};

    pub struct ProcessMemory { handle: HANDLE, pub pid: u32, next_scan: Option<Instant> }
    unsafe impl Send for ProcessMemory {}

    impl Default for ProcessMemory { fn default() -> Self { ProcessMemory { handle: std::ptr::null_mut(), pid: 0, next_scan: None } } }

    fn processes() -> Vec<(u32, String)> {
        let mut out = vec![];
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap as isize == -1 { return out; }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut e) != 0 {
                loop {
                    let n = String::from_utf16_lossy(&e.szExeFile[..e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0)]);
                    out.push((e.th32ProcessID, n.to_lowercase()));
                    if Process32NextW(snap, &mut e) == 0 { break; }
                }
            }
            CloseHandle(snap);
        }
        out
    }

    impl ProcessMemory {
        fn raw_read(handle: HANDLE, host: u64, n: usize) -> Option<Vec<u8>> {
            let mut buf = vec![0u8; n];
            let mut done = 0usize;
            let ok = unsafe { ReadProcessMemory(handle, host as *const c_void, buf.as_mut_ptr() as *mut c_void, n, &mut done) };
            if ok != 0 && done == n { Some(buf) } else { None }
        }

        pub fn attached(&self) -> bool { !self.handle.is_null() }

        pub fn attach(&mut self) -> Result<(), LiveUnavailable> {
            if !self.handle.is_null() {
                let mut code = 0u32;
                if unsafe { GetExitCodeProcess(self.handle, &mut code) } != 0 && code == STILL_ACTIVE as u32 { return Ok(()); }
                self.close();
            }
            if let Some(t) = self.next_scan { if Instant::now() < t { return un(tr!("jeu non lancé", "game not running")); } }
            self.next_scan = Some(Instant::now() + Duration::from_secs(3));
            // The game process: longshot-game.exe (Longshot 4), else any process whose guest window holds the slot.
            let mut candidates = processes();
            candidates.sort_by_key(|(_, n)| if n == "longshot-game.exe" { 0 } else if n.contains("longshot") || n.contains("hookshot") { 1 } else { 2 });
            for (pid, name) in candidates {
                if !(name.contains("longshot") || name.contains("hookshot") || name.contains("oot")) { continue; }
                let h = unsafe { OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, 0, pid) };
                if h.is_null() { continue; }
                if Self::raw_read(h, HOST_BASE + GAMEDATA_SLOT, 8).is_some() {
                    self.handle = h; self.pid = pid; return Ok(());
                }
                unsafe { CloseHandle(h); }
            }
            un(tr!("jeu non lancé", "game not running"))
        }

        pub fn read(&self, guest: u64, n: usize) -> Result<Vec<u8>, LiveUnavailable> {
            if self.handle.is_null() { return un(tr!("jeu non lancé", "game not running")); }
            Self::raw_read(self.handle, HOST_BASE + guest, n).ok_or_else(|| LiveUnavailable(trf!("lecture impossible en {guest:#x}", "cannot read at {guest:#x}")))
        }

        pub fn write(&self, guest: u64, data: &[u8]) -> Result<(), LiveUnavailable> {
            let h = unsafe { OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_WRITE | PROCESS_VM_READ, 0, self.pid) };
            if h.is_null() { return un(tr!("impossible d'ouvrir le jeu en écriture", "could not open the game for writing")); }
            let mut done = 0usize;
            let ok = unsafe { WriteProcessMemory(h, (HOST_BASE + guest) as *const c_void, data.as_ptr() as *const c_void, data.len(), &mut done) };
            unsafe { CloseHandle(h); }
            if ok != 0 && done == data.len() { Ok(()) } else { un(trf!("écriture impossible en {guest:#x}", "cannot write at {guest:#x}")) }
        }

        pub fn close(&mut self) {
            if !self.handle.is_null() { unsafe { CloseHandle(self.handle); } }
            self.handle = std::ptr::null_mut();
            self.pid = 0;
        }
    }
    impl Drop for ProcessMemory { fn drop(&mut self) { self.close(); } }
}

#[cfg(not(windows))]
mod win {
    use super::*;
    #[derive(Default)]
    pub struct ProcessMemory { pub pid: u32 }
    impl ProcessMemory {
        pub fn attached(&self) -> bool { false }
        pub fn attach(&mut self) -> Result<(), LiveUnavailable> { un(tr!("lecture du jeu : Windows seulement", "reading the game: Windows only")) }
        pub fn read(&self, _: u64, _: usize) -> Result<Vec<u8>, LiveUnavailable> { un(tr!("lecture du jeu : Windows seulement", "reading the game: Windows only")) }
        pub fn write(&self, _: u64, _: &[u8]) -> Result<(), LiveUnavailable> { un(tr!("lecture du jeu : Windows seulement", "reading the game: Windows only")) }
        pub fn close(&mut self) {}
    }
}
pub use win::ProcessMemory;

/// Reads the running game's GameData.
#[derive(Default)]
pub struct LiveGameData {
    pub memory: ProcessMemory,
    layout: Option<(u64, u32, u64, u32)>,
    bool64_offset: Option<u64>,
    whereabouts: Whereabouts,
}

impl LiveGameData {
    pub fn new() -> Self { Self::default() }
    fn u64(&self, g: u64) -> Result<u64, LiveUnavailable> { Ok(u64::from_le_bytes(self.memory.read(g, 8)?.try_into().unwrap())) }
    fn u32(&self, g: u64) -> Result<u32, LiveUnavailable> { Ok(u32::from_le_bytes(self.memory.read(g, 4)?.try_into().unwrap())) }

    fn manager(&mut self) -> Result<u64, LiveUnavailable> {
        self.memory.attach()?;
        let holder = self.u64(GAMEDATA_SLOT)?;
        let manager = if holder != 0 { self.u64(holder)? } else { 0 };
        if manager == 0 { return un(tr!("données de la partie pas encore chargées", "game data not loaded yet")); }
        Ok(manager)
    }

    pub fn read_snapshot(&mut self) -> Result<LiveSnapshot, LiveUnavailable> {
        let r = self.read_inner();
        if r.is_err() { self.memory.close(); }
        r
    }

    fn read_inner(&mut self) -> Result<LiveSnapshot, LiveUnavailable> {
        let manager = self.manager()?;
        let (table, size) = (self.u64(manager + 32)?, self.u32(manager + 44)?);
        let (entries, count) = (self.u64(manager + 24)?, self.u32(manager + 16)?);
        if !(table != 0 && entries != 0 && size > 0 && size <= MAX_TABLE && count > 0 && count <= MAX_BOOLS) {
            return un(tr!("structure GameData inattendue (version du jeu ?)", "unexpected GameData structure (game version?)"));
        }
        let raw_table = self.memory.read(table, size as usize * 8)?;
        let raw_entries = self.memory.read(entries, count as usize * 24)?;
        self.layout = Some((table, size, entries, count));
        let bools = parse_bools(&raw_table, &raw_entries, count);
        if !bools.contains_key(&SEQUENCE_IS_CHILDHOOD) { return un(tr!("table GameData non reconnue", "GameData table not recognised")); }
        let mut digest = Sha256::new();
        digest.update(&raw_entries);
        let mut snap = LiveSnapshot { bools, ..Default::default() };
        match self.bool64(manager) {
            Ok((flags, raw)) => { snap.bool64 = flags; snap.bool64_complete = true; digest.update(&raw); }
            Err(e) => snap.bool64_status = e.0,
        }
        snap.sha256 = hex::encode(digest.finalize());
        Ok(snap)
    }

    fn bool64(&mut self, manager: u64) -> Result<(HashSet<u64>, Vec<u8>), LiveUnavailable> {
        let mut offsets: Vec<u64> = self.bool64_offset.into_iter().collect();
        offsets.push(BOOL64_TYPE);
        offsets.extend((0xC08..0xD08).step_by(8).filter(|o| *o != BOOL64_TYPE));
        for off in offsets {
            let (Ok(count), Ok(records)) = (self.u32(manager + off), self.u64(manager + off + 8)) else { continue };
            if !(count > 0 && count <= MAX_BOOLS && records != 0 && records & 7 == 0) { continue; }
            let Ok(raw) = self.memory.read(records, count as usize * BOOL64_RECORD) else { continue };
            if let Some(flags) = parse_bool64(&raw, count) { self.bool64_offset = Some(off); return Ok((flags, raw)); }
        }
        self.bool64_offset = None;
        un(tr!("drapeaux Bool64bitKey introuvables (version du jeu ?)", "Bool64bitKey flags not found (game version?)"))
    }

    /// Writes Bool `key`; false when the game does not know it.
    pub fn set_bool(&mut self, key: u32, value: bool) -> Result<bool, LiveUnavailable> {
        self.read_snapshot()?;
        let (table, size, entries, count) = self.layout.ok_or_else(|| LiveUnavailable(tr!("structure inconnue", "unknown structure").into()))?;
        let raw = self.memory.read(table, size as usize * 8)?;
        let Some(index) = bool_slot(&raw, size, key).filter(|i| *i < count) else { return Ok(false) };
        let pos = entries + index as u64 * 24 + 22;
        let cur = self.memory.read(pos, 1)?[0];
        self.memory.write(pos, &[(cur & !1) | value as u8])?;
        Ok(true)
    }

    /// True while an event (dialogue, cutscene, chest) plays.
    pub fn event_playing(&mut self) -> Result<bool, LiveUnavailable> {
        self.memory.attach()?;
        let holder = self.u64(EVENTMGR_SLOT)?;
        let manager = if holder != 0 { self.u64(holder)? } else { 0 };
        if holder == 0 || manager == 0 { return un(tr!("gestionnaire d'événements pas encore chargé", "event manager not loaded yet")); }
        Ok(self.u64(manager + EVENT_PLAYING_OFFSET)? != 0)
    }

    pub fn game_running(&mut self) -> bool { self.memory.attach().is_ok() }

    /// One field of a GameData type entry (manager + `entry`): host-guest address of its object.
    fn field_object(&self, manager: u64, entry: u64, stride: u64, hash: u32) -> Result<Option<u64>, LiveUnavailable> {
        let raw = self.memory.read(manager + entry, 0x28)?;
        let count = u32::from_le_bytes(raw[0x08..0x0C].try_into().unwrap());
        let objects = u64::from_le_bytes(raw[0x10..0x18].try_into().unwrap());
        let table = u64::from_le_bytes(raw[0x18..0x20].try_into().unwrap());
        let size = u32::from_le_bytes(raw[0x24..0x28].try_into().unwrap());
        if !(count > 0 && count < 0x10000 && size > 0 && size <= MAX_TABLE && objects != 0 && table != 0) { return Ok(None); }
        let t = self.memory.read(table, size as usize * 8)?;
        Ok(bool_slot(&t, size, hash).filter(|i| *i < count).map(|i| objects + i as u64 * stride))
    }

    /// The Vector3 values of the GameData named by `hashes`, None for one it does not know.
    fn vectors(&self, manager: u64, hashes: &[u32]) -> Result<Vec<Option<[f32; 3]>>, LiveUnavailable> {
        let Some((objects, count, table, size)) = self.vector_type(manager)? else { return Ok(vec![None; hashes.len()]) };
        let t = self.memory.read(table, size as usize * 8)?;
        hashes.iter().map(|h| match bool_slot(&t, size, *h).filter(|i| *i < count) {
            Some(i) => self.vector_at(objects, i).map(Some),
            None => Ok(None),
        }).collect()
    }

    fn vector_type(&self, manager: u64) -> Result<Option<(u64, u32, u64, u32)>, LiveUnavailable> {
        let raw = self.memory.read(manager + VECTOR3_TYPE, 0x28)?;
        let word = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
        let long = |i: usize| u64::from_le_bytes(raw[i..i + 8].try_into().unwrap());
        let (count, objects, table, size) = (word(0x08), long(0x10), long(0x18), word(0x24));
        Ok((count > 0 && count < 0x10000 && size > 0 && size <= MAX_TABLE && objects != 0 && table != 0).then_some((objects, count, table, size)))
    }

    fn vector_at(&self, objects: u64, index: u32) -> Result<[f32; 3], LiveUnavailable> {
        let raw = self.memory.read(objects + index as u64 * VECTOR3_STRIDE + 0x24, 12)?;
        Ok([0, 4, 8].map(|i| f32::from_le_bytes(raw[i..i + 4].try_into().unwrap())))
    }

    /// Developer aid: every Vector3 of the GameData, by hash.
    pub fn all_vectors(&mut self) -> Result<HashMap<u32, [f32; 3]>, LiveUnavailable> {
        let manager = self.manager()?;
        let Some((objects, count, table, size)) = self.vector_type(manager)? else { return un(tr!("table Vector3 introuvable", "Vector3 table not found")) };
        let t = self.memory.read(table, size as usize * 8)?;
        t.chunks_exact(8).map(|s| (u32::from_le_bytes(s[..4].try_into().unwrap()), u32::from_le_bytes(s[4..].try_into().unwrap())))
            .filter(|(h, i)| *h != 0 && *i < count).map(|(h, i)| Ok((h, self.vector_at(objects, i)?))).collect()
    }

    /// (loaded map name such as `KokiriForest_Child`, Link's map position) of the running game.
    pub fn location(&mut self) -> Result<(Option<String>, Option<[f32; 3]>), LiveUnavailable> {
        let manager = self.manager()?;
        let banc = match self.field_object(manager, 0x608, 0x108, CURRENT_BANC)? {
            Some(obj) => {
                let ptr = self.u64(obj + 0x68)?;
                if ptr == 0 { None } else {
                    let raw = self.memory.read(ptr, 64)?;
                    let text: Vec<u8> = raw.into_iter().take_while(|b| *b != 0).collect();
                    if text.iter().all(|b| (0x20..0x7F).contains(b)) { Some(String::from_utf8_lossy(&text).to_string()) } else { None }
                }
            }
            None => None,
        };
        let found = self.vectors(manager, &POSITIONS)?;
        let pos = self.whereabouts.update(Instant::now(), [found[0], found[1], found[2]]);
        Ok((banc.filter(|b| !b.is_empty()), pos))
    }
}

/// The Bool and Int types in the manager: where their header is, the size of one entry, the value in it
/// (Longshot's own layout, game/crates/game-core/src/layout/flags.rs, the same in 4.2 and 4.3).
const BOOL_TYPE: (u64, u64, u64) = (0x008, 0x18, 0x16);
const INT_TYPE: (u64, u64, u64) = (0x0C8, 0x28, 0x1C);
/// Its Enum type: the value is the murmur3 of its name.
const ENUM_TYPE: (u64, u64, u64) = (0x248, 0x38, 0x1C);
/// The five bottles of the pouch, and everything the game can put in one.
const BOTTLES: [char; 5] = ['A', 'B', 'C', 'D', 'E'];
const CONTENTS: [&str; 13] = ["Empty", "RedPotion", "GreenPotion", "BluePotion", "BlueFire", "Fish", "Letter", "BigPoe", "Poe", "Bug", "Fairy", "MaxMilk", "HalfMilk"];
/// The game's pause manager: entry count u32 at +0, entries pointer at +8 (32 bytes each: type hash u32 at +8,
/// number of requests at +0x1C, low 31 bits).
const PAUSEMGR_SLOT: u64 = 0x84EB_7E38;
/// Its types that take Link from the player: scenes and dialogues, menus, loads, the game over screen.
const PAUSES: [&str; 20] = ["ClickPause", "DebugPause", "EventBancChangePause", "EventDisableController", "EventDisableController_Camera", "EventPlayMovie", "EventSetupOrRestore",
    "GameOverPause", "GamePause", "LoadingPause", "PostGamePause", "PreGamePause", "ResetGimmick", "ResetGimmickFromScript", "SceneBeginning", "SceneTransition",
    "SystemPauseWhileLoading", "UpdateBancResource", "UpdateResourcePause", "WarpPause"];
/// murmur3('PlayerStatus.Life').
const LIFE: u32 = 0x31AB_5580;

impl LiveGameData {
    fn value_at(&self, manager: u64, (entry, stride, value): (u64, u64, u64), hash: u32) -> Result<Option<u64>, LiveUnavailable> {
        Ok(self.field_object(manager, entry, stride, hash)?.map(|o| o + value))
    }
    fn int(&self, manager: u64, hash: u32) -> Result<Option<i32>, LiveUnavailable> {
        match self.value_at(manager, INT_TYPE, hash)? { Some(at) => Ok(Some(self.u32(at)? as i32)), None => Ok(None) }
    }
    /// What each bottle holds; None for a bottle that does not read as one of the contents above.
    fn bottles(&self, manager: u64) -> [Option<&'static str>; 5] {
        BOTTLES.map(|b| {
            let at = self.value_at(manager, ENUM_TYPE, crate::catalog::hashing::murmur3(&format!("PlayerStatus.AssignableItem.BottleInfo.Bottle{b}.BottleItem"))).ok()??;
            content(self.u32(at).ok()?)
        })
    }
    /// The names of PAUSES that are requested now (none while Link is the player's to move); None when the pause manager
    /// does not read as one.
    fn pauses(&self) -> Option<Vec<&'static str>> {
        let manager = self.u64(PAUSEMGR_SLOT).ok().filter(|m| *m != 0)?;
        let count = self.u32(manager).ok().filter(|n| (1..=4096).contains(n))?;
        let raw = self.memory.read(self.u64(manager + 8).ok()?, count as usize * 32).ok()?;
        let on = PAUSES.map(|p| (p, paused_by(&raw, crate::catalog::hashing::murmur3(p))));
        on.iter().any(|(_, r)| r.is_some()).then(|| on.iter().filter(|(_, r)| *r == Some(true)).map(|(p, _)| *p).collect())
    }
    /// Developer aid: everything that could tell a death, in one line.
    pub fn death_state(&mut self, marker: u32) -> Result<String, LiveUnavailable> {
        use crate::catalog::hashing::murmur3;
        let r = (|| {
            let manager = self.manager()?;
            let flag = |h: u32| -> Result<String, LiveUnavailable> { Ok(match self.value_at(manager, BOOL_TYPE, h)? { Some(at) => (self.memory.read(at, 1)?[0] & 1).to_string(), None => "-".into() }) };
            let (life, asked) = (self.int(manager, LIFE)?, self.int(manager, murmur3(REQUEST_FLAG))?);
            let (seed, over, title) = (flag(marker)?, flag(murmur3("IsGameOverTrig"))?, flag(murmur3("Sequence_ToTitleFromGameOver"))?);
            let pauses = self.pauses().map(|p| p.join("+"));
            Ok(format!("seed {seed} | vie {life:?} | demande {asked:?} | IsGameOverTrig {over} | ToTitle {title} | bouteilles {} | pauses {pauses:?}",
                self.bottles(manager).map(|b| b.unwrap_or("?")).join(" ")))
        })();
        if r.is_err() { self.memory.close(); }
        r
    }
    fn death_look(&mut self, marker: u32) -> Result<Option<Look>, LiveUnavailable> {
        let manager = self.manager()?;
        let loaded = match self.value_at(manager, BOOL_TYPE, marker)? { Some(at) => self.memory.read(at, 1)?[0] & 1 == 1, None => false };
        if !loaded { return Ok(None); }
        let (Some(life), Some(request)) = (self.int(manager, LIFE)?, self.int(manager, crate::catalog::hashing::murmur3(REQUEST_FLAG))?) else { return Ok(None) };
        let pauses = self.pauses();
        let (game_over, busy) = (pauses.as_ref().map(|p| p.contains(&"GameOverPause")), pauses.as_ref().map(|p| !p.is_empty()));
        Ok(Some(Look { life, game_over, busy, request, fairy: fairy_in(&self.bottles(manager)) }))
    }
}

fn content(hash: u32) -> Option<&'static str> { CONTENTS.into_iter().find(|c| crate::catalog::hashing::murmur3(c) == hash) }
/// Whether one of the bottles holds a fairy; None when a bottle is not known and none of the others has one (pure).
fn fairy_in(bottles: &[Option<&str>]) -> Option<bool> {
    if bottles.contains(&Some("Fairy")) { return Some(true); }
    bottles.iter().all(|b| b.is_some()).then_some(false)
}

/// Whether pause type `hash` is requested, from the raw entries (pure).
fn paused_by(entries: &[u8], hash: u32) -> Option<bool> {
    let word = |e: &[u8], at: usize| u32::from_le_bytes(e[at..at + 4].try_into().unwrap());
    entries.chunks_exact(32).find(|e| word(e, 8) == hash).map(|e| word(e, 0x1C) & 0x7FFF_FFFF != 0)
}

impl LinkLife for LiveGameData {
    fn look(&mut self, seed_marker: u32) -> Result<Option<Look>, String> {
        let r = self.death_look(seed_marker);
        if r.is_err() { self.memory.close(); }
        r.map_err(|e| e.0)
    }
    fn ask(&mut self, value: i32) -> Result<(), String> {
        let manager = self.manager().map_err(|e| e.0)?;
        match self.value_at(manager, INT_TYPE, crate::catalog::hashing::murmur3(REQUEST_FLAG)).map_err(|e| e.0)? {
            Some(at) => self.memory.write(at, &value.to_le_bytes()).map_err(|e| e.0),
            None => Err(tr!("structure inconnue", "unknown structure").into()),
        }
    }
}

/// murmur3('Sequence_CurrentBanc').
pub const CURRENT_BANC: u32 = 0x1D61_89DA;
/// The GameData's Vector3 type in the manager, and the size of one entry.
const VECTOR3_TYPE: u64 = 0x3C8;
const VECTOR3_STRIDE: u64 = 0x40;
/// murmur3 of 'Player_Pos_For_Map', 'PlayerStatus.CurrentPos' and 'World_PlayerPos'. The first one is
/// what the game's own map draws, and it stands still wherever that map is not available: grottos,
/// Ganon's Castle, the Gerudo Training Ground, any dungeon while the game keeps its map shut. The
/// second one follows Link everywhere; the third one only changes when a place is loaded.
pub const POSITIONS: [u32; 3] = [0x960A_D56A, 0x307D_7D97, 0x8773_F02D];

/// Link's position, out of the ones the game keeps: the one that moves with him.
#[derive(Default)]
struct Whereabouts { last: [Option<[f32; 3]>; 3], moved: [Option<Instant>; 3] }

impl Whereabouts {
    fn update(&mut self, now: Instant, read: [Option<[f32; 3]>; 3]) -> Option<[f32; 3]> {
        for i in 0..3 {
            // Never set: the game starts them all at the origin, far below any of its maps.
            let v = read[i].filter(|v| v.iter().all(|x| x.is_finite() && x.abs() < 100000.0) && v.iter().any(|x| *x != 0.0));
            if let (Some(a), Some(b)) = (self.last[i], v) {
                if (0..3).any(|k| (a[k] - b[k]).abs() > 0.01) { self.moved[i] = Some(now); }
            }
            if v.is_none() { self.moved[i] = None; }
            self.last[i] = v;
        }
        // Several move together outdoors: then the map's own is kept, as before.
        let newest = self.moved.iter().flatten().max().copied();
        let picked = newest.and_then(|n| (0..3).find(|i| self.moved[*i].is_some_and(|m| n - m < Duration::from_millis(300))));
        // Nothing has moved yet: where the game has him now, else where the save was loaded.
        picked.or_else(|| [1, 2, 0].into_iter().find(|i| self.last[*i].is_some())).and_then(|i| self.last[i])
    }
}

/// (base map, age) of a map name: `KakarikoVillage_Adult_Alternative` -> (`KakarikoVillage`, Some("adult")).
pub fn split_banc(name: &str) -> (String, Option<&'static str>) {
    let mut n = name.rsplit('/').next().unwrap_or("").split('.').next().unwrap_or("").to_string();
    for s in ["_Dynamic", "_Static"] { if let Some(x) = n.strip_suffix(s) { n = x.to_string(); } }
    for (marker, age) in [("_Child", "child"), ("_Adult", "adult")] {
        if let Some(i) = n.find(marker) {
            let tail = &n[i + marker.len()..];
            if i > 0 && (tail.is_empty() || tail.starts_with('_')) { return (n[..i].to_string(), Some(age)); }
        }
    }
    (n, None)
}

impl LiveSource for LiveGameData {
    fn snapshot(&mut self) -> Result<LiveSnapshot, String> { self.read_snapshot().map_err(|e| e.0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_bottle_that_does_not_read_hides_no_fairy() {
        assert_eq!([0xBB1E_0DC8u32, 0].map(content), [None, None]);
        let read = CONTENTS.map(|c| content(crate::catalog::hashing::murmur3(c)));
        assert_eq!(read, CONTENTS.map(Some));
        let (e, f) = (Some("Empty"), Some("Fairy"));
        assert_eq!(fairy_in(&[e, e, Some("BigPoe"), e, e]), Some(false));
        assert_eq!(fairy_in(&[e, e, e, e, f]), Some(true));
        assert_eq!(fairy_in(&[None, f, e, e, e]), Some(true));
        assert_eq!(fairy_in(&[e, e, None, e, e]), None);
        assert_eq!(fairy_in(&[None; 5]), None);
    }
    #[test]
    fn hashes_and_bancs() {
        use crate::catalog::hashing::murmur3;
        assert_eq!(murmur3("Sequence_CurrentBanc"), CURRENT_BANC);
        assert_eq!(["Player_Pos_For_Map", "PlayerStatus.CurrentPos", "World_PlayerPos"].map(murmur3), POSITIONS);
        assert_eq!(murmur3("Sequence_IsChildhood"), SEQUENCE_IS_CHILDHOOD);
        assert_eq!(murmur3("PlayerStatus.Life"), LIFE);
        assert_eq!(split_banc("KakarikoVillage_Adult_Alternative"), ("KakarikoVillage".into(), Some("adult")));
        assert_eq!(split_banc("ForestTemple"), ("ForestTemple".into(), None));
    }
    #[test]
    fn the_position_that_moves_is_link_s() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let p = |x: f32| Some([x, 110.0, 5.0]);
        let mut w = Whereabouts::default();
        // The Deku Tree of an adult start: the map's position was never set.
        let zero = Some([0.0; 3]);
        assert_eq!(w.update(at(0), [zero, p(-20.0), zero]), p(-20.0));
        assert_eq!(w.update(at(8), [zero, p(-20.5), zero]), p(-20.5));
        // Outdoors they move together: the map's own.
        let mut w = Whereabouts::default();
        w.update(at(0), [p(1.0), p(1.1), zero]);
        assert_eq!(w.update(at(8), [p(2.0), p(2.1), zero]), p(2.0));
        assert_eq!(w.update(at(5000), [p(2.0), p(2.1), zero]), p(2.0));
        // Then a grotto: it stays behind, the other one goes on.
        assert_eq!(w.update(at(6000), [p(2.0), p(3.0), zero]), p(3.0));
        assert_eq!(w.update(at(9000), [p(2.0), p(3.0), zero]), p(3.0));
        // And out again.
        assert_eq!(w.update(at(9500), [p(3.5), p(3.5), zero]), p(3.5));
        assert_eq!(Whereabouts::default().update(at(0), [None, zero, zero]), None);
    }
    #[test]
    fn pause_types() {
        let mut raw = vec![0u8; 64];
        raw[8..12].copy_from_slice(&5u32.to_le_bytes());
        raw[28..32].copy_from_slice(&0x8000_0000u32.to_le_bytes());
        raw[40..44].copy_from_slice(&9u32.to_le_bytes());
        raw[60..64].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!([5, 9, 7].map(|h| paused_by(&raw, h)), [Some(false), Some(true), None]);
    }
    #[test]
    fn bools_and_slots() {
        let mut table = vec![0u8; 4 * 8];
        let key = SEQUENCE_IS_CHILDHOOD;
        let slot = (key as u64 % 4) as usize;
        table[slot * 8..slot * 8 + 4].copy_from_slice(&key.to_le_bytes());
        table[slot * 8 + 4..slot * 8 + 8].copy_from_slice(&1u32.to_le_bytes());
        let mut entries = vec![0u8; 48];
        entries[24 + 22] = 1;
        assert_eq!(parse_bools(&table, &entries, 2).get(&key), Some(&true));
        assert_eq!(bool_slot(&table, 4, key), Some(1));
        let mut rec = vec![0u8; 32];
        rec[0..8].copy_from_slice(&1u64.to_le_bytes());
        rec[16..24].copy_from_slice(&BOOL64_PROBE.to_le_bytes());
        rec[28] = 1;
        assert_eq!(parse_bool64(&rec, 2).unwrap().len(), 1);
    }
}
