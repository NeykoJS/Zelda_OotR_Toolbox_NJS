//! Where the application keeps its files: next to the executable (portable).
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

static APP_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Folder of the executable (or `OOT_TOOLBOX_DIR` for tests).
pub fn app_dir() -> PathBuf {
    APP_DIR.get_or_init(|| {
        if let Ok(dir) = std::env::var("OOT_TOOLBOX_DIR") { return absolute(Path::new(&dir)); }
        std::env::current_exe().ok().and_then(|p| std::fs::canonicalize(p).ok())
            .and_then(|p| p.parent().map(strip_unc)).unwrap_or_else(|| PathBuf::from("."))
    }).clone()
}

/// A trial copy (`OOT_TOOLBOX_DIR`) may only write in the folder that holds it: its games can still name the
/// folders of the Toolbox they were copied from. Links are followed first. Err: that path is outside.
pub fn in_trial(path: &Path) -> anyhow::Result<()> {
    if std::env::var_os("OOT_TOOLBOX_DIR").is_none() { return Ok(()); }
    let dir = resolve(&app_dir());
    within(path, dir.parent().unwrap_or(&dir))
}
fn within(path: &Path, root: &Path) -> anyhow::Result<()> {
    let (path, root) = (resolve(path), resolve(root));
    let low = |p: &Path| PathBuf::from(if cfg!(windows) { casefold(&p.to_string_lossy()) } else { p.to_string_lossy().to_string() });
    if low(&path).starts_with(low(&root)) { return Ok(()); }
    anyhow::bail!(trf!("Copie d'essai : rien n'est écrit en dehors de {}. Ce dossier en sort : {}", "Trial copy: nothing is written outside {}. This folder is outside: {}", root.display(), path.display()))
}

/// `\\?\C:\x` -> `C:\x` (canonicalize on Windows returns verbatim paths).
pub fn strip_unc(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") { return PathBuf::from(format!(r"\\{rest}")); }
    if let Some(rest) = s.strip_prefix(r"\\?\") { return PathBuf::from(rest); }
    p.to_path_buf()
}

/// Like Python's `Path.resolve()`: absolute, symlinks resolved when the path exists.
pub fn resolve(p: &Path) -> PathBuf {
    match std::fs::canonicalize(p) {
        Ok(c) => strip_unc(&c),
        Err(_) => {
            // resolve the longest existing prefix
            let abs = absolute(p);
            let mut existing = abs.clone();
            let mut tail = Vec::new();
            while !existing.exists() {
                match (existing.file_name(), existing.parent()) {
                    (Some(n), Some(parent)) => { tail.push(n.to_os_string()); existing = parent.to_path_buf(); }
                    _ => return abs,
                }
            }
            let mut base = std::fs::canonicalize(&existing).map(|c| strip_unc(&c)).unwrap_or(existing);
            for n in tail.iter().rev() { base.push(n); }
            base
        }
    }
}

/// `os.path.abspath`: absolute and normalized, without touching the disk.
pub fn absolute(p: &Path) -> PathBuf {
    let joined = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(p) };
    normalize(&joined)
}

pub fn normalize(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => { out.pop(); }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn data_dir() -> PathBuf { app_dir().join("data") }
pub fn state_dir() -> PathBuf { data_dir().join("app") }
pub fn seeds_dir() -> PathBuf { data_dir().join("seeds") }
pub fn error_log() -> PathBuf { data_dir().join("last-error.log") }

/// Writes a file of the Toolbox's own. A folder copied from a read-only place keeps that mark on Windows, and every save
/// is then refused: the mark is taken off, and the file written again.
pub fn write_ours(path: &Path, text: &str) -> std::io::Result<()> {
    let first = std::fs::write(path, text);
    let Some(mut rights) = first.as_ref().err().and_then(|_| std::fs::metadata(path).ok()).map(|m| m.permissions()).filter(|r| r.readonly()) else { return first };
    #[allow(clippy::permissions_set_readonly_false)]
    rights.set_readonly(false);
    if std::fs::set_permissions(path, rights).is_err() { return first; }
    std::fs::write(path, text)
}

pub fn write_error_log(trace: &str) {
    let path = error_log();
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let stamp = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
    let _ = std::fs::write(path, format!("{stamp} - version {VERSION}\n\n{trace}"));
}

/// Case-insensitive path equality like `os.path.normcase(abspath(a)) == ...` on Windows.
pub fn same_path(a: &Path, b: &Path) -> bool {
    let (a, b) = (absolute(a), absolute(b));
    if cfg!(windows) { a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() } else { a == b }
}

pub fn now_iso_utc() -> String {
    // Python: datetime.now(timezone.utc).isoformat() -> 2026-12-16T20:44:08.123456+00:00
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.6f+00:00").to_string()
}

pub fn casefold(s: &str) -> String { s.to_lowercase().replace('ß', "ss") }

#[cfg(test)]
mod tests {
    #[test]
    fn a_trial_copy_stays_in_its_folder() {
        use super::within;
        let t = tempdir::TempDir::new("trial").unwrap();
        let (trial, real) = (t.path().join("essai"), t.path().join("vrai"));
        std::fs::create_dir_all(trial.join("Longshot")).unwrap();
        std::fs::create_dir_all(real.join("mods")).unwrap();
        assert!(within(&trial.join("Longshot/new"), &trial).is_ok());
        assert!(within(&real.join("mods"), &trial).is_err());
        assert!(within(&trial.join("../vrai/mods"), &trial).is_err());
        assert!(within(&t.path().join("essai-2"), &trial).is_err());
        #[cfg(unix)]
        { std::os::unix::fs::symlink(&real, trial.join("lien")).unwrap(); assert!(within(&trial.join("lien/mods"), &trial).is_err()); }
    }
    #[test]
    fn a_read_only_file_of_ours_is_written_all_the_same() {
        let t = tempdir::TempDir::new("ours").unwrap();
        let f = t.path().join("gui_state.json");
        std::fs::write(&f, "before").unwrap();
        let mut rights = std::fs::metadata(&f).unwrap().permissions();
        rights.set_readonly(true);
        std::fs::set_permissions(&f, rights).unwrap();
        super::write_ours(&f, "after").unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "after");
    }
}
