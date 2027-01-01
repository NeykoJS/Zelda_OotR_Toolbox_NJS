//! File helpers shared by every layer.
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn write_sync(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::File::create(path)?;
    f.write_all(data)?;
    f.flush()?;
    f.sync_all()
}

/// `path.with_suffix('.tmp')`
pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    path.with_file_name(format!("{stem}{suffix}"))
}

/// Atomic JSON write like the Python `_write` (indent 2, UTF-8, fsync, replace).
pub fn write_json(path: &Path, value: &serde_json::Value) -> std::io::Result<()> {
    if let Some(p) = path.parent() { std::fs::create_dir_all(p)?; }
    let tmp = with_suffix(path, ".tmp");
    write_sync(&tmp, crate::pyjson::pretty(value).as_bytes())?;
    std::fs::rename(&tmp, path)?;
    #[cfg(unix)]
    if let Some(p) = path.parent() { if let Ok(d) = std::fs::File::open(p) { let _ = d.sync_all(); } }
    Ok(())
}

pub fn read_json(path: &Path) -> anyhow::Result<serde_json::Value> { crate::pyjson::read(path) }

/// Copy a file and keep its modification time (like Python's shutil.copy2).
/// Past Windows' 260 characters too: the copy goes through the long form of both paths.
pub fn copy_file(src: &Path, dst: &Path) -> std::io::Result<u64> {
    let (src, dst) = (long(src), long(dst));
    let n = std::fs::copy(&src, &dst)?;
    if let Ok(m) = std::fs::metadata(&src).and_then(|m| m.modified()) {
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&dst) { let _ = f.set_modified(m); }
    }
    Ok(n)
}

/// The path to hand to the file system: its long form when it passes Windows' classic limit.
fn long(p: &Path) -> PathBuf { crate::path_safety::fs_path(p) }

pub fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(long(dst))?;
    for e in std::fs::read_dir(long(src))? {
        let e = e?;
        let t = e.file_type()?;
        let (from, to) = (src.join(e.file_name()), dst.join(e.file_name()));
        if t.is_dir() { copy_tree(&from, &to)?; } else { copy_file(&from, &to)?; }
    }
    Ok(())
}

/// Every file under `root`, named from `root` as given (never in the long form), deep ones included.
pub fn walk_files(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(long(&d)) {
            for e in rd.flatten() {
                let p = d.join(e.file_name());
                match e.file_type() { Ok(t) if t.is_dir() => stack.push(p), Ok(t) if t.is_file() => out.push(p), _ => {} }
            }
        }
    }
    out.sort();
    out
}

pub fn walk_all(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(long(&d)) {
            for e in rd.flatten() {
                let p = d.join(e.file_name());
                if e.file_type().map(|t| t.is_dir() && !t.is_symlink()).unwrap_or(false) { stack.push(p.clone()); }
                out.push(p);
            }
        }
    }
    out
}

/// `shutil.move`: rename, else copy + delete.
pub fn move_path(src: &Path, dst: &Path) -> std::io::Result<()> {
    if std::fs::rename(long(src), long(dst)).is_ok() { return Ok(()); }
    if long(src).is_dir() { copy_tree(src, dst)?; std::fs::remove_dir_all(long(src)) } else { copy_file(src, dst)?; std::fs::remove_file(long(src)) }
}

pub fn dir_nonempty(p: &Path) -> bool { std::fs::read_dir(p).map(|mut r| r.next().is_some()).unwrap_or(false) }

pub fn children(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(p).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.sort();
    v
}

pub fn name_of(p: &Path) -> String { p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() }


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_folders_copy_walk_and_move() {
        let t = tempdir::TempDir::new("deep").unwrap();
        // Well past Windows' classic 260 characters, as when the Toolbox sits deep in a user's folders.
        let mut src = t.path().join("src");
        for i in 0..8 { src = src.join(format!("un-dossier-vraiment-assez-long-numero-{i}")); }
        assert!(src.to_string_lossy().chars().count() > 280);
        std::fs::create_dir_all(long(&src)).unwrap();
        std::fs::write(long(&src.join("Dm_StaffCredit_0005.engine__event__EventSettingComponentList.bgyml")), b"abc").unwrap();
        let root = t.path().join("src");
        let files = walk_files(&root);
        assert_eq!(files.len(), 1);
        assert!(files[0].starts_with(&root));
        assert_eq!(walk_all(&root).len(), 9);
        copy_tree(&root, &t.path().join("copy")).unwrap();
        assert_eq!(walk_files(&t.path().join("copy")).len(), 1);
        move_path(&t.path().join("copy"), &t.path().join("moved")).unwrap();
        let moved = walk_files(&t.path().join("moved"));
        assert_eq!(std::fs::read(long(&moved[0])).unwrap(), b"abc");
    }
}