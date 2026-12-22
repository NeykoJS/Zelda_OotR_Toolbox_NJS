//! Where the game's saves live (PC ports, Longshot launcher, portable emulators).
use crate::fsutil::{children, name_of};
use crate::pc_port::{port_exe, KNOWN_EXES};
use std::path::{Path, PathBuf};

pub fn emulator_save_root(path: &Path) -> Option<PathBuf> {
    for f in path.ancestors() {
        if name_of(f).to_lowercase() == "load" {
            if let Some(p) = f.parent() { if p.join("nand").is_dir() { return Some(p.join("nand").join("user").join("save")); } }
        }
    }
    None
}

pub fn port_appdata_names(root: &Path) -> Vec<String> {
    let mut names = vec![];
    if root.is_dir() { if let Some(e) = port_exe(root) { names.push(e.file_stem().unwrap().to_string_lossy().to_string()); } }
    for k in KNOWN_EXES {
        let stem = k.trim_end_matches(".exe");
        let cap = stem[..1].to_uppercase() + &stem[1..];
        if !names.contains(&cap) { names.push(cap); }
    }
    names
}

pub fn linux_data_home() -> Option<PathBuf> {
    if cfg!(windows) { return None; }
    Some(std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")))
}

fn dedup_lower(names: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for n in names { let l = n.to_lowercase(); if !out.contains(&l) { out.push(l); } }
    out
}

pub fn save_roots(hookshot_root: Option<&Path>, mods: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = vec![];
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    if let Some(r) = hookshot_root {
        let root = if name_of(r).to_lowercase() == "mods" { r.parent().unwrap_or(r).to_path_buf() } else { r.to_path_buf() };
        // Longshot 4: <profile>/saves/save/<account>
        if crate::longshot4::profile_dir_for_mods(&root.join("mods")).is_some() { roots.push(root.join("saves").join("save")); }
        roots.push(root.join("user").join("save"));
        if let Some(pp) = root.parent().and_then(|p| p.parent()) {
            if name_of(pp).to_lowercase() == "builds" { if let Some(data) = pp.parent() { roots.push(data.join("user").join("save")); } }
        }
        if let Some(a) = &appdata { for n in port_appdata_names(&root) { roots.push(a.join(n).join("save")); } }
        if let Some(d) = linux_data_home() { for n in dedup_lower(port_appdata_names(&root)) { roots.push(d.join(n).join("save")); } }
    }
    let mut sq: Vec<PathBuf> = children(&crate::paths::app_dir()).into_iter()
        .filter(|p| name_of(p).starts_with("Squadala")).map(|p| p.join("hookshot/game/user/save")).filter(|p| p.exists()).collect();
    sq.sort();
    roots.extend(sq);
    if let Some(m) = mods { if let Some(p) = emulator_save_root(m) { roots.push(p); } }
    if let Some(a) = &appdata { roots.push(a.join("eden").join("nand").join("user").join("save")); }
    let mut unique: Vec<PathBuf> = vec![];
    for r in roots { if !unique.contains(&r) { unique.push(r); } }
    unique
}

fn rglob_progress(root: &Path) -> Vec<PathBuf> {
    crate::fsutil::walk_files(root).into_iter().filter(|p| name_of(p) == "progress.sav").collect()
}

pub fn find_save_slots(hookshot_root: Option<&Path>, title: Option<&str>, mods: Option<&Path>) -> Vec<PathBuf> {
    let mut found: Vec<(PathBuf, PathBuf)> = vec![];
    for save in save_roots(hookshot_root, mods) {
        if !save.is_dir() { continue; }
        let parts: Vec<String> = save.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
        let emulator = parts.len() >= 3 && parts[parts.len() - 3..] == ["nand", "user", "save"];
        for path in rglob_progress(&save) {
            if !path.parent().map(|p| name_of(p).starts_with("slot_")).unwrap_or(false) { continue; }
            if emulator {
                if let Some(t) = title { if !path.components().any(|c| c.as_os_str().to_string_lossy().to_uppercase() == t.to_uppercase()) { continue; } }
            }
            let key = crate::paths::resolve(&path);
            if !found.iter().any(|f| f.0 == key) { found.push((key, path)); }
        }
    }
    let mut v: Vec<PathBuf> = found.into_iter().map(|f| f.1).collect();
    v.sort();
    v
}

fn mtime(p: &Path) -> Option<std::time::SystemTime> { std::fs::metadata(p).ok()?.modified().ok() }

pub fn newest_save(hookshot_root: Option<&Path>, title: Option<&str>, mods: Option<&Path>) -> Option<PathBuf> {
    let mut best: Option<(PathBuf, std::time::SystemTime)> = None;
    for p in find_save_slots(hookshot_root, title, mods) {
        if let Some(t) = mtime(&p) { if best.as_ref().map(|b| t > b.1).unwrap_or(true) { best = Some((p, t)); } }
    }
    best.map(|b| b.0)
}

pub fn default_port_save_roots() -> Vec<PathBuf> {
    let mut roots = vec![];
    let names = port_appdata_names(Path::new("."));
    if let Some(a) = std::env::var_os("APPDATA").map(PathBuf::from) { for n in &names { roots.push(a.join(n).join("save")); } }
    if let Some(d) = linux_data_home() { for n in dedup_lower(names) { roots.push(d.join(n).join("save")); } }
    roots
}

fn has_slot_progress(dir: &Path) -> bool { children(dir).iter().any(|s| name_of(s).starts_with("slot_") && s.join("progress.sav").exists()) }

pub fn resolve_party_save_root(recorded: &str, mods: Option<&Path>, fallback: Option<&Path>) -> PathBuf {
    let mut cands: Vec<PathBuf> = vec![];
    if !recorded.is_empty() {
        let rec = PathBuf::from(recorded);
        cands.push(rec.clone());
        let n = name_of(&rec);
        if !n.is_empty() && !n.starts_with("slot_") {
            for root in save_roots(mods, mods) {
                let a = root.join(&n);
                if root.is_dir() && a.is_dir() && has_slot_progress(&a) { cands.push(a); }
            }
        }
    }
    let mut search = save_roots(mods, mods);
    for r in default_port_save_roots() { if !search.contains(&r) { search.push(r); } }
    for root in search {
        if !root.is_dir() { continue; }
        if has_slot_progress(&root) { cands.push(root.clone()); }
        for c in children(&root) { if c.is_dir() && has_slot_progress(&c) { cands.push(c); } }
    }
    if let Some(f) = fallback { cands.push(f.to_path_buf()); }
    for c in &cands { if c.is_dir() && !rglob_progress(c).is_empty() { return c.clone(); } }
    for c in &cands { if c.is_dir() { return c.clone(); } }
    if !recorded.is_empty() { PathBuf::from(recorded) } else { fallback.map(PathBuf::from).unwrap_or_else(|| PathBuf::from(".")) }
}

/// [(slot number from 1, last save time)] of the slots of a save account that hold a game.
pub fn save_slots(saves: Option<&Path>) -> Vec<(u32, chrono::DateTime<chrono::Local>)> {
    let Some(saves) = saves else { return vec![] };
    let mut out = vec![];
    let mut paths: Vec<PathBuf> = children(saves).into_iter().filter(|s| name_of(s).starts_with("slot_")).map(|s| s.join("progress.sav")).filter(|p| p.is_file()).collect();
    paths.sort();
    for p in paths {
        let n = name_of(p.parent().unwrap());
        let Some(num) = n.split_once('_').and_then(|x| x.1.parse::<u32>().ok()) else { continue };
        if let Some(t) = mtime(&p) { out.push((num + 1, chrono::DateTime::<chrono::Local>::from(t))); }
    }
    out
}

fn is_account(d: &Path) -> bool { d.is_dir() && { let n = name_of(d); n.len() == 32 && n.chars().all(|c| c.is_ascii_hexdigit()) } }

fn port_of_mods(mods: &Path) -> Option<&Path> { if name_of(mods).to_lowercase() == "mods" { mods.parent() } else { None } }

pub fn save_accounts(mods: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = vec![];
    if let Some(m) = mods { roots.extend(save_roots(port_of_mods(m), Some(m))); }
    roots.extend(default_port_save_roots());
    let mut found: Vec<PathBuf> = vec![];
    for r in roots { if r.is_dir() { for d in children(&r) { if is_account(&d) { let d = crate::paths::resolve(&d); if !found.contains(&d) { found.push(d); } } } } }
    found
}

pub fn longshot_account(mods: Option<&Path>) -> Option<PathBuf> {
    let m = mods?;
    let mut unique: Vec<PathBuf> = vec![];
    for r in save_roots(port_of_mods(m), Some(m)) {
        if r.is_dir() { for d in children(&r) { if is_account(&d) { let d = crate::paths::resolve(&d); if !unique.contains(&d) { unique.push(d); } } } }
    }
    if unique.len() == 1 { return unique.pop(); }
    let used: Vec<PathBuf> = unique.into_iter().filter(|d| !save_slots(Some(d)).is_empty()).collect();
    if used.len() == 1 { used.into_iter().next() } else { None }
}

/// Copy each save account (and Longshot's twin) into `Parties/Backups/<date>/`.
pub fn backup_saves(accounts: &[PathBuf], library_root: &Path) -> anyhow::Result<PathBuf> {
    let target = library_root.join("Backups").join(chrono::Local::now().format("%Y-%m-%d %H.%M.%S").to_string());
    for (i, a) in accounts.iter().enumerate() {
        let name = if accounts.len() == 1 { name_of(a) } else { format!("{} {}", i + 1, name_of(a)) };
        crate::parties::copy_verified(a, &target.join("save").join(&name))?;
        if let Some(t) = crate::parties::work_twin(a) { if t.is_dir() { crate::parties::copy_verified(&t, &target.join("save-work").join(&name))?; } }
    }
    std::fs::create_dir_all(&target)?;
    std::fs::write(target.join("FROM.txt"), accounts.iter().map(|a| a.to_string_lossy().to_string()).collect::<Vec<_>>().join("\n") + "\n")?;
    Ok(target)
}
