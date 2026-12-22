//! Read-only NUP container reader (formats/inspect_nup.py); never modifies the game file.
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Debug)]
pub struct Entry { pub size: u64, pub offset: u64, pub extent: u64, pub digest: [u8; 32], pub codec: u8 }

pub struct Nup {
    pub path: PathBuf,
    stream: Mutex<File>,
    /// (title id, root dir, ...) of each package.
    pub packages: Vec<(u64, u32, u32, u32, u32)>,
    pub entries: HashMap<String, Entry>,
    /// Paths in TOC walk order (Python dict insertion order).
    pub order: Vec<String>,
}

fn u32le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
fn u64le(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }

impl Nup {
    pub fn open(path: &Path) -> Result<Nup> {
        let mut f = File::open(path).with_context(|| format!("NUP {}", path.display()))?;
        let mut head = [0u8; 128];
        f.read_exact(&mut head)?;
        if &head[..4] != b"NUP\x01" { bail!("Not a NUP container"); }
        let (offset, size) = (u64le(&head, 8), u64le(&head, 16));
        f.seek(SeekFrom::Start(offset))?;
        let mut toc = vec![0u8; size as usize];
        f.read_exact(&mut toc)?;
        if Sha256::digest(&toc).as_slice() != &head[24..56] { bail!("Invalid TOC hash"); }
        let magic = u32le(&toc, 0);
        let (pc, dc, fc, pool) = (u32le(&toc, 4) as usize, u64le(&toc, 8) as usize, u64le(&toc, 16) as usize, u64le(&toc, 24) as usize);
        if magic != 0x01434f54 { bail!("Invalid TOC"); }
        let packages: Vec<(u64, u32, u32, u32, u32)> = (0..pc).map(|i| {
            let o = 48 + i * 64;
            (u64le(&toc, o), u32le(&toc, o + 8), u32le(&toc, o + 12), u32le(&toc, o + 16), u32le(&toc, o + 20))
        }).collect();
        let mut pos = 48 + pc * 64;
        let dirs: Vec<(u32, u32, u32, u32)> = (0..dc).map(|i| { let o = pos + i * 24; (u32le(&toc, o), u32le(&toc, o + 4), u32le(&toc, o + 8), u32le(&toc, o + 12)) }).collect();
        pos += dc * 24;
        struct F { o: u32, n: u32, e: Entry }
        let files: Vec<F> = (0..fc).map(|i| {
            let o = pos + i * 80;
            let mut digest = [0u8; 32];
            digest.copy_from_slice(&toc[o + 32..o + 64]);
            F { o: u32le(&toc, o), n: u32le(&toc, o + 4), e: Entry { size: u64le(&toc, o + 8), offset: u64le(&toc, o + 16), extent: u64le(&toc, o + 24), digest, codec: toc[o + 64] } }
        }).collect();
        pos += fc * 80;
        let children: Vec<u32> = (0..(pool - pos) / 4).map(|i| u32le(&toc, pos + i * 4)).collect();
        let name = |o: u32, n: u32| String::from_utf8_lossy(&toc[pool + o as usize..pool + (o + n) as usize]).into_owned();
        let mut entries = HashMap::new();
        let mut order = Vec::new();
        fn walk(idx: usize, prefix: &str, dirs: &[(u32, u32, u32, u32)], files: &[F], children: &[u32], dc: usize,
                name: &dyn Fn(u32, u32) -> String, entries: &mut HashMap<String, Entry>, order: &mut Vec<String>) {
            let (_, _, first, count) = dirs[idx];
            for &child in &children[first as usize..(first + count) as usize] {
                let child = child as usize;
                if child < dc {
                    let d = dirs[child];
                    walk(child, &format!("{prefix}{}/", name(d.0, d.1)), dirs, files, children, dc, name, entries, order);
                } else {
                    let f = &files[child - dc];
                    let p = format!("{prefix}{}", name(f.o, f.n));
                    if entries.insert(p.clone(), f.e.clone()).is_none() { order.push(p); }
                }
            }
        }
        let mut sorted = packages.clone();
        sorted.sort_by_key(|p| p.0);
        for (i, p) in sorted.iter().enumerate() {
            walk(p.1 as usize, &format!("{i}/"), &dirs, &files, &children, dc, &name, &mut entries, &mut order);
        }
        Ok(Nup { path: path.to_path_buf(), stream: Mutex::new(f), packages, entries, order })
    }

    /// Member of `path` as the game runs it: the update's copy when there is one, else the base's.
    pub fn latest(&self, path: &str) -> Result<String> {
        for prefix in ["1/", "0/"] {
            let p = format!("{prefix}{path}");
            if self.entries.contains_key(&p) { return Ok(p); }
        }
        bail!("NUP member not found: {path}")
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        let e = self.entries.get(path).with_context(|| format!("NUP member not found: {path}"))?.clone();
        let mut data = vec![0u8; e.extent as usize];
        {
            let mut f = self.stream.lock().unwrap();
            f.seek(SeekFrom::Start(e.offset))?;
            f.read_exact(&mut data)?;
        }
        let data = match e.codec {
            0 => data,
            1 => zstd::bulk::decompress(&data, e.size as usize)?,
            _ => bail!("Unknown NUP codec"),
        };
        if data.len() as u64 != e.size || Sha256::digest(&data).as_slice() != e.digest { bail!("Invalid member hash: {path}"); }
        Ok(data)
    }

    pub fn read_latest(&self, path: &str) -> Result<Vec<u8>> { self.read(&self.latest(path)?) }
}
