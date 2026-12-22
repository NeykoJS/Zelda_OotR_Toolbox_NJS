//! Native PC ports of the game (Hookshot, Longshot, forks): detection of game, mods and builds.
use crate::paths::{absolute, normalize};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const KNOWN_EXES: &[&str] = &["hookshot.exe", "longshot.exe", "longshot-game.exe", "impshot.exe"];
pub const KNOWN_NAMES: &[&str] = &["hookshot", "longshot", "impshot"];
pub const DEFAULT_OPTIONS: &str = "hookshot_options.ini";
pub const EXE_FOLDERS: &[&str] = &[".", "bin"];
pub const LONGSHOT_CHANNELS: &[&str] = &["stable", "release candidate", "nightly", "pull request"];

pub fn is_port_folder(folder: &Path) -> bool {
    if folder.as_os_str().is_empty() { return false; }
    (folder.join("image.bin").is_file() && folder.join("romfs").is_dir())
        || (!crate::fsutil::name_of(folder).eq_ignore_ascii_case("mods") && crate::longshot4::profile_dir_for_mods(folder).is_some())
}

fn lname(p: &Path) -> String { p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default() }

fn sorted_dirs(folder: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(folder).map(|r| r.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    v.sort_by_key(|p| lname(p));
    v
}

pub fn port_exe(folder: &Path) -> Option<PathBuf> {
    let places: Vec<PathBuf> = EXE_FOLDERS.iter().map(|s| if *s == "." { folder.to_path_buf() } else { folder.join(s) }).collect();
    for place in &places {
        for name in KNOWN_EXES.iter().chain(KNOWN_NAMES) {
            if place.join(name).is_file() { return Some(place.join(name)); }
        }
    }
    for place in &places {
        let mut exes: Vec<PathBuf> = std::fs::read_dir(place).map(|r| r.flatten().map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().map(|e| e == "exe").unwrap_or(false)).collect()).unwrap_or_default();
        exes.sort();
        if let Some(e) = exes.into_iter().next() { return Some(e); }
    }
    None
}

pub fn game_folder(image_path: &str) -> Option<PathBuf> {
    if image_path.is_empty() { return None; }
    let parent = Path::new(image_path).parent()?.to_path_buf();
    let mut cands = vec![parent.clone()];
    if lname(&parent) == "bin" { if let Some(pp) = parent.parent() { cands.push(pp.to_path_buf()); } }
    cands.into_iter().find(|f| !f.as_os_str().is_empty() && f != Path::new(".") && is_port_folder(f))
}

pub fn is_port_process(image_path: &str) -> bool {
    if image_path.is_empty() { return false; }
    let name = crate::system::file_name_win(image_path).to_lowercase();
    let ext_ok = name.ends_with(".exe") || !name.contains('.');
    if !ext_ok { return false; }
    if KNOWN_EXES.contains(&name.as_str()) || KNOWN_NAMES.contains(&name.as_str()) { return true; }
    let has_parent = image_path.contains('\\') || image_path.contains('/');
    has_parent && game_folder(image_path).is_some()
}

pub fn options_ini(folder: &Path) -> PathBuf {
    let exe = if folder.is_dir() { port_exe(folder) } else { None };
    let own = match &exe {
        Some(e) => folder.join(format!("{}_options.ini", e.file_stem().unwrap().to_string_lossy().to_lowercase())),
        None => folder.join(DEFAULT_OPTIONS),
    };
    if own.exists() { return own; }
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder).map(|r| r.flatten().map(|e| e.path())
        .filter(|p| p.file_name().map(|n| n.to_string_lossy().ends_with("_options.ini")).unwrap_or(false)).collect()).unwrap_or_default();
    found.sort();
    found.into_iter().next().unwrap_or(own)
}

pub fn canonical_channel_name(dirname: &str) -> Option<&'static str> {
    let ws = Regex::new(r"\s+").unwrap();
    let key = ws.replace_all(dirname.trim(), " ").to_lowercase();
    Some(match key.as_str() {
        "stable" => "stable",
        "nightly" => "nightly",
        "release candidate" | "release-candidate" | "release_candidate" | "releasecandidate" | "rc" => "release candidate",
        "pull request" | "pull requests" | "pull-request" | "pull-requests" | "pull_request" | "pull_requests"
        | "pullrequest" | "pullrequests" | "pr" | "prs" => "pull request",
        _ => return None,
    })
}

pub fn channel_display_name(key: &str) -> String {
    match key.to_lowercase().as_str() {
        "stable" => "Stable".into(), "release candidate" => "Release Candidate".into(),
        "nightly" => "Nightly".into(), "pull request" => "Pull Request".into(), _ => key.to_string(),
    }
}

pub fn is_port_mods_dir(path: &Path) -> bool {
    lname(path) == "mods" && path.parent().map(is_port_folder).unwrap_or(false)
}

fn mtime(p: &Path) -> Option<f64> {
    std::fs::metadata(p).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs_f64())
}

fn port_mtime(folder: &Path) -> f64 {
    let mut c = vec![];
    if let Some(e) = port_exe(folder) { c.push(e); }
    c.extend([folder.join("image.bin"), folder.join("romfs"), folder.to_path_buf()]);
    c.iter().find_map(|p| mtime(p)).unwrap_or(0.0)
}

#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub struct VersionSortKey(u8, Vec<i64>, i64, i64, i64, f64, String);

pub fn version_sort_key(folder: &Path) -> VersionSortKey {
    let name = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mt = port_mtime(folder);
    let semver = Regex::new(r"(?i)^[vV]?(\d+(?:\.\d+)+)(?:[-_.]?(rc|beta|alpha|pre|dev)[-_.]?(\d*))?").unwrap();
    if let Some(c) = semver.captures(&name) {
        let numbers = c[1].split('.').map(|p| p.parse().unwrap_or(0)).collect();
        let tag = c.get(2).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
        let pre_number = c.get(3).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        let is_release = if tag.is_empty() { 1 } else { 0 };
        let rank = if tag.is_empty() { 99 } else { match tag.as_str() { "rc" => 4, "beta" => 3, "alpha" => 2, "pre" => 1, _ => 0 } };
        return VersionSortKey(3, numbers, is_release, rank, pre_number, mt, name.to_lowercase());
    }
    let date = Regex::new(r"(\d{4})[-_]?(\d{2})[-_]?(\d{2})(?:[-_T]?(\d{2})(\d{2})?)?").unwrap();
    if let Some(c) = date.captures(&name) {
        let stamp = (1..=5).map(|i| c.get(i).map(|m| m.as_str().parse().unwrap_or(0)).unwrap_or(0)).collect();
        return VersionSortKey(2, stamp, 0, 0, 0, mt, name.to_lowercase());
    }
    let pr = Regex::new(r"(?i)(?:^|[^a-z0-9])(?:pr|pull[-_\s]?request)[-_#\s]?(\d+)").unwrap();
    if let Some(c) = pr.captures(&name) {
        return VersionSortKey(1, vec![c[1].parse().unwrap_or(0)], 0, 0, 0, mt, name.to_lowercase());
    }
    VersionSortKey(0, vec![], 0, 0, 0, mt, name.to_lowercase())
}

fn expand_user(s: &str) -> PathBuf {
    if let Some(rest) = s.strip_prefix('~') {
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            return PathBuf::from(home).join(rest.trim_start_matches(['/', '\\']));
        }
    }
    PathBuf::from(s)
}

/// `(root, channel, version_dir)` of a path inside a Longshot launcher tree.
pub fn longshot_layout_root(path: &str) -> Option<(PathBuf, Option<&'static str>, Option<PathBuf>)> {
    if path.trim().is_empty() { return None; }
    let path = absolute(&expand_user(path.trim()));
    let chain: Vec<PathBuf> = path.ancestors().map(|p| p.to_path_buf()).collect();
    for (index, cand) in chain.iter().take(5).enumerate() {
        let name = cand.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if let Some(channel) = canonical_channel_name(&name) {
            if let Some(root) = cand.parent() {
                if root != cand && root.is_dir() {
                    return Some((root.to_path_buf(), Some(channel), if index > 0 { Some(chain[index - 1].clone()) } else { None }));
                }
            }
        }
    }
    if path.is_dir() {
        if sorted_dirs(&path).iter().any(|e| canonical_channel_name(&e.file_name().unwrap().to_string_lossy()).is_some()) {
            return Some((path, None, None));
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct Channel {
    pub channel: &'static str,
    pub label: String,
    pub channel_dir: PathBuf,
    pub version_name: String,
    pub port_dir: PathBuf,
    pub mods_dir: PathBuf,
    pub all_versions: Vec<PathBuf>,
}

pub fn discover_longshot_channels(root: &Path, require_image_bin: bool) -> Vec<Channel> {
    let is_build = |f: &Path| is_port_folder(f) || (!require_image_bin && f.join("romfs").is_dir());
    let mut by: Vec<Channel> = vec![];
    for entry in sorted_dirs(root) {
        let Some(channel) = canonical_channel_name(&entry.file_name().unwrap().to_string_lossy()) else { continue };
        let mut builds = if is_build(&entry) { vec![entry.clone()] } else { vec![] };
        match std::fs::read_dir(&entry) {
            Ok(r) => builds.extend(r.flatten().map(|e| e.path()).filter(|p| p.is_dir() && is_build(p))),
            Err(_) => continue,
        }
        if builds.is_empty() { continue; }
        let mut keyed: Vec<(VersionSortKey, PathBuf)> = builds.into_iter().map(|b| (version_sort_key(&b), b)).collect();
        keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let builds: Vec<PathBuf> = keyed.iter().map(|k| k.1.clone()).collect();
        let newest = builds.last().unwrap().clone();
        let replace = match by.iter().position(|c| c.channel == channel) {
            None => true,
            Some(i) => version_sort_key(&newest) > version_sort_key(&by[i].port_dir),
        };
        if replace {
            by.retain(|c| c.channel != channel);
            by.push(Channel { channel, label: channel_display_name(channel), channel_dir: entry.clone(),
                version_name: newest.file_name().unwrap().to_string_lossy().to_string(),
                mods_dir: newest.join("mods"), port_dir: newest, all_versions: builds });
        }
    }
    LONGSHOT_CHANNELS.iter().filter_map(|ch| by.iter().find(|c| c.channel == *ch).cloned()).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum UpdateStatus { NotLongshot, Unchanged, Upgraded, ChooseChannel }

pub struct LongshotUpdate {
    pub status: UpdateStatus,
    pub root: Option<PathBuf>,
    pub current_channel: Option<&'static str>,
    pub channels: Vec<Channel>,
    pub recommended: Option<Channel>,
}

pub fn resolve_longshot_update(current_path: &str) -> LongshotUpdate {
    let mut r = LongshotUpdate { status: UpdateStatus::NotLongshot, root: None, current_channel: None, channels: vec![], recommended: None };
    let Some((root, channel, _)) = longshot_layout_root(current_path) else { return r };
    let channels = discover_longshot_channels(&root, true);
    if channels.is_empty() { return r; }
    let current = absolute(&expand_user(current_path.trim()));
    r.root = Some(root);
    r.current_channel = channel;
    if is_port_mods_dir(&current) {
        r.status = UpdateStatus::Unchanged;
    } else if channels.len() >= 2 {
        r.status = UpdateStatus::ChooseChannel;
        r.recommended = Some(channels.iter().find(|c| Some(c.channel) == channel).unwrap_or(&channels[0]).clone());
    } else {
        r.status = UpdateStatus::Upgraded;
        r.recommended = Some(channels[0].clone());
    }
    r.channels = channels;
    r
}

pub fn normalize_port_mods_dir(path: &str) -> String {
    let raw = path.trim();
    if raw.is_empty() { return String::new(); }
    let folder = normalize(&expand_user(raw));
    if is_port_folder(&folder) { folder.join("mods").to_string_lossy().into() } else { folder.to_string_lossy().into() }
}

fn port_of(mods: &Path) -> PathBuf {
    if lname(mods) == "mods" { mods.parent().unwrap_or(mods).to_path_buf() } else { mods.to_path_buf() }
}

pub fn resolve_stale_port_subpath(stale: &str, old_mods: &str, new_mods: &str) -> Option<PathBuf> {
    let raw = stale.trim();
    if raw.is_empty() || new_mods.is_empty() { return None; }
    let p = PathBuf::from(raw);
    if p.exists() { return Some(p); }
    let new_port = port_of(Path::new(new_mods));
    if !old_mods.is_empty() {
        let old_port = port_of(Path::new(old_mods));
        if let Ok(rel) = p.strip_prefix(&old_port) {
            let cand = new_port.join(rel);
            if cand.exists() { return Some(cand); }
        }
    }
    for anc in Path::new(new_mods).ancestors() {
        if lname(anc) == "load" {
            if let Some(emu_user) = anc.parent() {
                if emu_user.join("nand").is_dir() {
                    let parts: Vec<String> = p.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
                    let low: Vec<String> = parts.iter().map(|x| x.to_lowercase()).collect();
                    for marker in ["load", "nand"] {
                        if let Some(idx) = low.iter().position(|x| x == marker) {
                            let cand = emu_user.join(parts[idx..].iter().collect::<PathBuf>());
                            if cand.exists() { return Some(cand); }
                        }
                    }
                }
            }
        }
    }
    None
}

pub fn resolve_stale_nup_path(nup: &str, new_mods: &str, longshot_root: Option<&Path>) -> Option<PathBuf> {
    let raw = nup.trim();
    if raw.is_empty() { return None; }
    let p = PathBuf::from(raw);
    if p.is_file() { return Some(p); }
    let mut dirs = vec![];
    if !new_mods.is_empty() {
        let port = port_of(Path::new(new_mods));
        dirs.push(port.clone());
        if let Some(pp) = port.parent() { dirs.push(pp.to_path_buf()); }
    }
    if let Some(r) = longshot_root { dirs.push(r.to_path_buf()); }
    let target = crate::paths::casefold(&p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    let mut seen = std::collections::HashSet::new();
    let mut fallback = vec![];
    for d in dirs {
        if !d.is_dir() { continue; }
        if !seen.insert(crate::paths::resolve(&d)) { continue; }
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let path = e.path();
                if path.is_file() && path.extension().map(|x| x.to_string_lossy().to_lowercase() == "nup").unwrap_or(false) {
                    if crate::paths::casefold(&e.file_name().to_string_lossy()) == target { return Some(path); }
                    fallback.push(path);
                }
            }
        }
    }
    if fallback.len() == 1 { fallback.pop() } else { None }
}

fn glob_nups(base: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let is_nup = |p: &Path| p.is_file() && p.extension().map(|x| x.to_string_lossy().to_lowercase() == "nup").unwrap_or(false);
    if let Ok(rd) = std::fs::read_dir(base) {
        for e in rd.flatten() {
            let p = e.path();
            if is_nup(&p) { out.push(p.clone()); }
            if p.is_dir() {
                if let Ok(sub) = std::fs::read_dir(&p) { out.extend(sub.flatten().map(|e| e.path()).filter(|q| is_nup(q))); }
            }
        }
    }
    out
}

/// `(game file, mods folder)` next to the application.
pub fn beside_paths(base: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    let nups = glob_nups(base);
    let nup = nups.into_iter().max_by(|a, b| mtime(a).unwrap_or(0.0).partial_cmp(&mtime(b).unwrap_or(0.0)).unwrap());
    (nup, find_mods_dir(base, 5, &[]))
}

const SKIP_FOLDERS: &[&str] = &["romfs", "exefs", "mods", "parties", "archipelago games", "data", "save", "save-work",
    "shader", "shaders", "cache", ".git", "node_modules", "__pycache__", "windows", "program files",
    "program files (x86)", "$recycle.bin", "appdata"];

pub fn find_mods_dir(base: &Path, depth: usize, extra_roots: &[PathBuf]) -> Option<PathBuf> {
    let mut roots = vec![base.to_path_buf()];
    if let Some(parent) = base.parent() { if parent != base && !parent.as_os_str().is_empty() { roots.push(parent.to_path_buf()); } }
    for var in ["LOCALAPPDATA", "APPDATA"] {
        if let Some(folder) = std::env::var_os(var) {
            let mut found: Vec<PathBuf> = std::fs::read_dir(&folder).map(|r| r.flatten().map(|e| e.path())
                .filter(|p| p.is_dir() && p.file_name().map(|n| n.to_string_lossy().starts_with("Longshot")).unwrap_or(false)).collect()).unwrap_or_default();
            found.sort();
            roots.extend(found);
        }
    }
    roots.extend(extra_roots.iter().cloned());
    let mut ports = vec![];
    let mut seen = std::collections::HashSet::new();
    for root in &roots {
        let d = if root == base { depth } else if Some(root.as_path()) == base.parent() { 2 } else { depth };
        for strict in [true, false] {
            let mut scratch = std::collections::HashSet::new();
            let s = if strict { &mut seen } else { &mut scratch };
            if let Some(found) = search_builds(root, d, strict, &mut ports, s) { return Some(found); }
        }
    }
    ports.into_iter().min_by_key(|p: &PathBuf| p.components().count()).map(|p| p.join("mods"))
}

fn search_builds(root: &Path, depth: usize, strict: bool, ports: &mut Vec<PathBuf>, seen: &mut std::collections::HashSet<PathBuf>) -> Option<PathBuf> {
    let mut level = vec![root.to_path_buf()];
    for _ in 0..=depth {
        let mut following = vec![];
        for folder in &level {
            let Ok(key) = std::fs::canonicalize(folder) else { continue };
            if !seen.insert(key) { continue; }
            if lname(folder) == "builds" {
                let found = discover_longshot_channels(folder, strict);
                if let Some(c) = found.first() { return Some(c.mods_dir.clone()); }
            }
            if strict && is_port_folder(folder) { ports.push(folder.clone()); }
            let Ok(rd) = std::fs::read_dir(folder) else { continue };
            let mut children: Vec<PathBuf> = rd.flatten().filter(|e| e.file_type().map(|t| t.is_dir() && !t.is_symlink()).unwrap_or(false))
                .map(|e| e.path()).filter(|c| !SKIP_FOLDERS.contains(&lname(c).as_str())).collect();
            children.sort_by_key(|c| lname(c));
            following.extend(children);
        }
        level = following;
        if level.is_empty() { break; }
    }
    None
}
