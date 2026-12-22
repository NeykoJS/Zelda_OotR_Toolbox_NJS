//! Real-time GameData from the running game (Longshot 4.x / Hookshot), Windows only.
//!
//! Layout checked on Longshot 4.2.0 (21/12/2026), same as Hookshot 2.x:
//! - guest memory is one window at host address HOST_BASE (host = base + guest);
//! - the guest pointer at GAMEDATA_SLOT points to a holder whose first word is the GameDataMgr;
//! - GameDataMgr+32: (hash u32, index u32) open-addressing table, its size u32 at +44;
//! - GameDataMgr+24: Bool entries, 24 bytes each, value byte at +22; their count u32 at +16;
//! - GameDataMgr+0xC58: Bool64bitKey count u32, records pointer at +0xC60 (16-byte records:
//!   u64 key, u32 reset type, u8 value at +12).
//! Reads only, except `set_bool` (one value byte, used by the Archipelago mailbox).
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
            if let Some(t) = self.next_scan { if Instant::now() < t { return un("jeu non lancé"); } }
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
            un("jeu non lancé")
        }

        pub fn read(&self, guest: u64, n: usize) -> Result<Vec<u8>, LiveUnavailable> {
            if self.handle.is_null() { return un("jeu non lancé"); }
            Self::raw_read(self.handle, HOST_BASE + guest, n).ok_or_else(|| LiveUnavailable(format!("lecture impossible en {guest:#x}")))
        }

        pub fn write(&self, guest: u64, data: &[u8]) -> Result<(), LiveUnavailable> {
            let h = unsafe { OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_WRITE | PROCESS_VM_READ, 0, self.pid) };
            if h.is_null() { return un("impossible d'ouvrir le jeu en écriture"); }
            let mut done = 0usize;
            let ok = unsafe { WriteProcessMemory(h, (HOST_BASE + guest) as *const c_void, data.as_ptr() as *const c_void, data.len(), &mut done) };
            unsafe { CloseHandle(h); }
            if ok != 0 && done == data.len() { Ok(()) } else { un(format!("écriture impossible en {guest:#x}")) }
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
        pub fn attach(&mut self) -> Result<(), LiveUnavailable> { un("lecture du jeu : Windows seulement") }
        pub fn read(&self, _: u64, _: usize) -> Result<Vec<u8>, LiveUnavailable> { un("lecture du jeu : Windows seulement") }
        pub fn write(&self, _: u64, _: &[u8]) -> Result<(), LiveUnavailable> { un("lecture du jeu : Windows seulement") }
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
}

impl LiveGameData {
    pub fn new() -> Self { Self::default() }
    fn u64(&self, g: u64) -> Result<u64, LiveUnavailable> { Ok(u64::from_le_bytes(self.memory.read(g, 8)?.try_into().unwrap())) }
    fn u32(&self, g: u64) -> Result<u32, LiveUnavailable> { Ok(u32::from_le_bytes(self.memory.read(g, 4)?.try_into().unwrap())) }

    fn manager(&mut self) -> Result<u64, LiveUnavailable> {
        self.memory.attach()?;
        let holder = self.u64(GAMEDATA_SLOT)?;
        let manager = if holder != 0 { self.u64(holder)? } else { 0 };
        if manager == 0 { return un("données de la partie pas encore chargées"); }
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
            return un("structure GameData inattendue (version du jeu ?)");
        }
        let raw_table = self.memory.read(table, size as usize * 8)?;
        let raw_entries = self.memory.read(entries, count as usize * 24)?;
        self.layout = Some((table, size, entries, count));
        let bools = parse_bools(&raw_table, &raw_entries, count);
        if !bools.contains_key(&SEQUENCE_IS_CHILDHOOD) { return un("table GameData non reconnue"); }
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
        un("drapeaux Bool64bitKey introuvables (version du jeu ?)")
    }

    /// Writes Bool `key`; false when the game does not know it.
    pub fn set_bool(&mut self, key: u32, value: bool) -> Result<bool, LiveUnavailable> {
        self.read_snapshot()?;
        let (table, size, entries, count) = self.layout.ok_or_else(|| LiveUnavailable("structure inconnue".into()))?;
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
        if holder == 0 || manager == 0 { return un("gestionnaire d'événements pas encore chargé"); }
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
        let pos = match self.field_object(manager, 0x3C8, 0x40, PLAYER_POS)? {
            Some(obj) => {
                let raw = self.memory.read(obj + 0x24, 12)?;
                let v = [0, 4, 8].map(|i| f32::from_le_bytes(raw[i..i + 4].try_into().unwrap()));
                if v.iter().all(|x| x.is_finite() && x.abs() < 100000.0) { Some(v) } else { None }
            }
            None => None,
        };
        Ok((banc.filter(|b| !b.is_empty()), pos))
    }
}

/// murmur3('Sequence_CurrentBanc'), murmur3('Player_Pos_For_Map').
pub const CURRENT_BANC: u32 = 0x1D61_89DA;
pub const PLAYER_POS: u32 = 0x960A_D56A;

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
    fn hashes_and_bancs() {
        use crate::catalog::hashing::murmur3;
        assert_eq!(murmur3("Sequence_CurrentBanc"), CURRENT_BANC);
        assert_eq!(murmur3("Player_Pos_For_Map"), PLAYER_POS);
        assert_eq!(murmur3("Sequence_IsChildhood"), SEQUENCE_IS_CHILDHOOD);
        assert_eq!(split_banc("KakarikoVillage_Adult_Alternative"), ("KakarikoVillage".into(), Some("adult")));
        assert_eq!(split_banc("ForestTemple"), ("ForestTemple".into(), None));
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
