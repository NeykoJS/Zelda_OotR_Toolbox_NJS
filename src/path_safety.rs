//! Path length / name limits for files created under user-chosen game folders.
use anyhow::{bail, Result};
use regex::Regex;
use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};

pub const MAX_COMPONENT_BYTES: usize = 255;
pub const MAX_MOD_FOLDER_LEN: usize = 64;
pub const WIN_MAX_PATH: usize = 259;
pub const POSIX_MAX_PATH_BYTES: usize = 4096;
pub const SEED_ROMFS_HEADROOM: usize = 98;
pub const SAVE_ACCOUNT_HEADROOM: usize = 48;
pub const ARCHIVE_HEADROOM: usize = 104;
pub const MOD_ROMFS_HEADROOM: usize = 98;

const RESERVED: &[&str] = &["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
    "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];

pub fn windows_long_paths_enabled() -> bool {
    #[cfg(windows)]
    {
        use std::sync::OnceLock;
        static CACHE: OnceLock<bool> = OnceLock::new();
        *CACHE.get_or_init(|| crate::winapi::reg_dword_hklm(r"SYSTEM\CurrentControlSet\Control\FileSystem", "LongPathsEnabled") == Some(1))
    }
    #[cfg(not(windows))]
    { true }
}

/// Extended-length prefix for deep paths on Windows.
pub fn fs_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let raw = path.to_string_lossy();
        if raw.starts_with(r"\\?\") { return path.to_path_buf(); }
        let abs = crate::paths::absolute(path);
        let s = abs.to_string_lossy().to_string();
        if s.chars().count() < 240 { return path.to_path_buf(); }
        if let Some(rest) = s.strip_prefix(r"\\") { return PathBuf::from(format!(r"\\?\UNC\{rest}")); }
        return PathBuf::from(format!(r"\\?\{s}"));
    }
    #[cfg(not(windows))]
    { path.to_path_buf() }
}

pub fn validate_component_name(name: &str, label: &str, portable: bool) -> Result<()> {
    if name.is_empty() || name == "." || name == ".." { bail!("{label} cannot be empty."); }
    if name.contains('/') || name.contains('\\') || name.chars().any(|c| (c as u32) < 32) {
        bail!("{label} contains invalid path or control characters: {name:?}");
    }
    let n = name.chars().count();
    let b = name.len();
    if n > 255 || b > MAX_COMPONENT_BYTES {
        let preview: String = if n > 40 { name.chars().take(40).collect::<String>() + "…" } else { name.into() };
        bail!("{label} is too long ({b} UTF-8 bytes / {n} characters; maximum is {MAX_COMPONENT_BYTES} bytes and 255 characters): {preview}");
    }
    if portable || cfg!(windows) {
        if name.chars().any(|c| "<>:|?*\"\0".contains(c)) {
            bail!("{label} contains characters not allowed on Windows (<>:|?* or quotes): {name:?}");
        }
        if name.ends_with(' ') || name.ends_with('.') { bail!("{label} cannot end with a space or period: {name:?}"); }
        let stem = name.split('.').next().unwrap_or("").to_uppercase();
        if RESERVED.contains(&stem.as_str()) { bail!("{label} uses a reserved Windows device name ({stem}). Choose a different name."); }
    }
    Ok(())
}

pub fn sanitize_portable_name(raw: &str, default: &str, max_len: usize) -> String {
    let s = Regex::new(r"[ \t\n\r]+[-–—][ \t\n\r]+").unwrap().replace_all(raw.trim(), "_").to_string();
    let s = Regex::new(r"[^A-Za-z0-9._-]+").unwrap().replace_all(&s, "_").to_string();
    let s = Regex::new(r"_+").unwrap().replace_all(&s, "_").to_string();
    let mut s = s.trim_matches(|c| "_.- ".contains(c)).to_string();
    if s.is_empty() { s = default.into(); }
    let stem = s.split('.').next().unwrap_or("").to_uppercase();
    if RESERVED.contains(&stem.as_str()) { s = format!("Mod_{s}"); }
    if s.len() > max_len {
        let digest = hex::encode(&Sha1::digest(s.as_bytes())[..4]);
        let keep = std::cmp::max(4, max_len.saturating_sub(9));
        let prefix: String = s.chars().take(keep).collect::<String>().trim_end_matches(|c| "_.- ".contains(c)).to_string();
        let prefix = if prefix.is_empty() { "Mod".to_string() } else { prefix };
        s = format!("{prefix}_{digest}");
    }
    s
}

fn non_anchor_parts(p: &Path) -> Vec<String> {
    use std::path::Component;
    p.components().filter_map(|c| match c { Component::Normal(n) => Some(n.to_string_lossy().to_string()), _ => None }).collect()
}

pub fn validate_path_headroom(base: &Path, max_relative_len: usize, label: &str, enforce_win_classic: bool) -> Result<PathBuf> {
    let abs = crate::paths::absolute(base);
    let is_win = cfg!(windows);
    for part in non_anchor_parts(&abs) { validate_component_name(&part, &format!("{label} path segment"), is_win)?; }
    let abs_str = abs.to_string_lossy().to_string();
    let enc = abs_str.len();
    if enc + 1 + max_relative_len > POSIX_MAX_PATH_BYTES {
        bail!("{label} path is too deep ({enc} bytes). Move the folder closer to the drive root.");
    }
    if is_win && enforce_win_classic && !windows_long_paths_enabled() {
        let chars = abs_str.chars().count();
        if chars + 1 + max_relative_len > WIN_MAX_PATH {
            let max_base = std::cmp::max(1, WIN_MAX_PATH as i64 - 1 - max_relative_len as i64);
            bail!("{label} path is too long ({chars} characters; maximum safe folder length is {max_base} characters so game files inside it stay under the 260-character Windows limit): {abs_str}. Move it to a shorter path (such as C:\\Games\\Longshot) or enable Windows Long Paths.");
        }
    }
    Ok(abs)
}

pub fn validate_file_path(file: &Path, label: &str) -> Result<PathBuf> {
    let abs = crate::paths::absolute(file);
    for part in non_anchor_parts(&abs) { validate_component_name(&part, label, cfg!(windows))?; }
    let s = abs.to_string_lossy().to_string();
    if s.len() > POSIX_MAX_PATH_BYTES { bail!("{label} exceeds the maximum operating system path length: {}…", &s.chars().take(80).collect::<String>()); }
    Ok(abs)
}

pub fn safe_archive_target(dir: &Path, base_name: &str, suffix: &str) -> PathBuf {
    let fit = |stem: &str, tail: &str| -> String {
        let cand = format!("{stem}{tail}");
        if cand.len() <= MAX_COMPONENT_BYTES && cand.chars().count() <= 120 { return cand; }
        let digest = hex::encode(&Sha1::digest(stem.as_bytes())[..4]);
        let budget = std::cmp::max(8, 120i64 - tail.chars().count() as i64 - 9) as usize;
        let t: String = stem.chars().take(budget).collect::<String>().trim_end_matches(|c| "_.- ".contains(c)).to_string();
        let t = if t.is_empty() { "Seed".to_string() } else { t };
        format!("{t}_{digest}{tail}")
    };
    let mut target = dir.join(fit(base_name, suffix));
    let mut index = 1;
    while target.exists() {
        index += 1;
        target = dir.join(fit(base_name, &format!("{suffix}-{index}")));
    }
    target
}
