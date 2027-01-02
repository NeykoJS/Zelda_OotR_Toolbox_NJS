//! Longshot 4.x / Launcher 2.x: install discovery, profiles, mod registration (port of OotrR longshot_v4.py).
//!
//! Layout (portable launcher, checked on Launcher 2.2.1 + Longshot 4.2.0):
//! `<folder>/LongshotLauncher-*.exe`, `<folder>/Longshot/data/` with `launcher-settings.json`,
//! `library.json`, `profiles/<id>/{profile.json,mods/,saves/save/<account>/slot_NN,saves/save-work/…}`
//! and `versions/<id>/{version.json,Longshot.exe,builds/default/longshot-game.exe}`.
use anyhow::{bail, Context, Result};
use regex::Regex;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub const MOD_SCHEMA_URL: &str = "https://longshot.magicbean.dev/schemas/mod.schema.json";
pub const EDIT_LOCK: &str = ".longshot-edit.lock";
/// Longshot versions this Toolbox was checked against.
pub const TESTED_VERSIONS: &[&str] = &["4.2.0"];

#[derive(Debug, Clone, Default)]
pub struct Install {
    /// `Longshot/data` (the launcher's home).
    pub home: PathBuf,
    pub launcher_exe: Option<PathBuf>,
    pub profile_dir: PathBuf,
    pub profile_name: String,
    /// "4.2.0" (without the v), "" when unknown.
    pub version: String,
    pub nup: Option<PathBuf>,
    /// Version folder id (Longshot/data/versions/<id>).
    pub version_id: String,
}

impl Install {
    pub fn mods_dir(&self) -> PathBuf { self.profile_dir.join("mods") }
    pub fn saves_root(&self) -> PathBuf { self.profile_dir.join("saves").join("save") }
    pub fn tested(&self) -> bool { TESTED_VERSIONS.contains(&self.version.as_str()) }
    pub fn label(&self) -> String { if self.version.is_empty() { "Longshot 4".into() } else { format!("Longshot {}", self.version) } }
}

fn read_json(p: &Path) -> Option<Value> {
    let raw = std::fs::read(p).ok()?;
    serde_json::from_slice(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw)).ok()
}

fn strip_verbatim(s: &str) -> PathBuf { crate::paths::strip_unc(Path::new(s)) }

fn launcher_in(dir: &Path) -> Option<PathBuf> {
    let mut exes: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path())
        .filter(|p| p.is_file() && { let n = crate::fsutil::name_of(p).to_lowercase(); n.starts_with("longshotlauncher") && n.ends_with(".exe") }).collect();
    exes.sort();
    exes.pop()
}

/// Longshot's launcher shipped with the Toolbox: beside it, or in a `Longshot…` folder beside it.
pub fn launcher_beside(base: &Path) -> Option<PathBuf> {
    launcher_in(base).or_else(|| {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(base).ok()?.flatten().map(|e| e.path())
            .filter(|p| p.is_dir() && crate::fsutil::name_of(p).to_lowercase().starts_with("longshot")).collect();
        dirs.sort();
        dirs.iter().find_map(|d| launcher_in(d))
    })
}

/// The data folder of the portable Longshot beside the Toolbox (`.portable` is the launcher's own marker);
/// it exists only once the launcher has been opened.
pub fn portable_home(base: &Path) -> Option<PathBuf> {
    let folder = launcher_beside(base)?.parent()?.join("Longshot");
    folder.join(".portable").is_file().then(|| folder.join("data"))
}

/// The launcher homes (`.../Longshot/data` holding `profiles/`) near `base` or in the user's folders.
pub fn find_homes(base: &Path) -> Vec<PathBuf> {
    // A portable folder only uses its own Longshot, even when another one is installed on the PC.
    if let Some(home) = portable_home(base) { return if home.join("profiles").is_dir() { vec![home] } else { vec![] }; }
    let mut cands: Vec<PathBuf> = vec![];
    let mut push = |p: PathBuf| { if p.join("profiles").is_dir() && crate::paths::in_trial(&p).is_ok() && !cands.iter().any(|c| crate::paths::same_path(c, &p)) { cands.push(p); } };
    for anc in base.ancestors().take(4) {
        push(anc.join("Longshot").join("data"));
        push(anc.join("data"));
        if crate::fsutil::name_of(anc).eq_ignore_ascii_case("data") { push(anc.to_path_buf()); }
        if let Ok(rd) = std::fs::read_dir(anc) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() && crate::fsutil::name_of(&p).to_lowercase().starts_with("longshot") { push(p.join("data")); push(p.join("Longshot").join("data")); }
            }
        }
    }
    for var in ["APPDATA", "LOCALAPPDATA"] {
        if let Some(a) = std::env::var_os(var) {
            let a = PathBuf::from(a);
            if let Ok(rd) = std::fs::read_dir(&a) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() && crate::fsutil::name_of(&p).to_lowercase().starts_with("longshot") { push(p.join("data")); push(p.clone()); }
                }
            }
        }
    }
    cands
}

/// The launcher next to a home: `<home>/../../LongshotLauncher*.exe` (portable) or in the home's parents.
pub fn launcher_of(home: &Path) -> Option<PathBuf> {
    home.ancestors().skip(1).take(3).find_map(launcher_in)
}

fn version_of(home: &Path, id: &str) -> String {
    if id.is_empty() { return String::new(); }
    let dir = home.join("versions").join(id);
    let v = read_json(&dir.join("version.json")).and_then(|v| v.get("version").and_then(|x| x.as_str()).map(String::from))
        .or_else(|| read_json(&dir.join("longshot_release.json")).and_then(|v| v.get("version").and_then(|x| x.as_str()).map(String::from)))
        .unwrap_or_default();
    v.trim_start_matches(['v', 'V']).to_string()
}

/// The install the player uses: the most recently played profile of the first home found.
pub fn discover(base: &Path) -> Option<Install> {
    for home in find_homes(base) {
        let mut profiles: Vec<(String, PathBuf, Value)> = vec![];
        if let Ok(rd) = std::fs::read_dir(home.join("profiles")) {
            for e in rd.flatten() {
                let p = e.path();
                if let Some(doc) = read_json(&p.join("profile.json")) { profiles.push((doc.get("last_played").and_then(|v| v.as_str()).unwrap_or("").to_string(), p, doc)); }
            }
        }
        profiles.sort_by(|a, b| a.0.cmp(&b.0));
        let Some((_, dir, doc)) = profiles.pop() else { continue };
        return Some(install_of(home, dir, &doc));
    }
    None
}

/// What one profile of a home plays: its Longshot version and its game file.
fn install_of(home: PathBuf, profile_dir: PathBuf, doc: &Value) -> Install {
    let library = read_json(&home.join("library.json"));
    let vid = doc.get("version").and_then(|v| v.as_str()).map(String::from)
        .or_else(|| library.as_ref().and_then(|l| l.get("default")).and_then(|v| v.as_str()).map(String::from)).unwrap_or_default();
    let settings = read_json(&home.join("launcher-settings.json"));
    let nup = doc.get("game").and_then(|v| v.as_str()).map(strip_verbatim)
        .or_else(|| settings.as_ref().and_then(|s| s.get("nup")).and_then(|v| v.as_str()).map(strip_verbatim))
        .filter(|p| p.is_file());
    Install {
        launcher_exe: launcher_of(&home), version: version_of(&home, &vid),
        profile_name: doc.get("name").and_then(|v| v.as_str()).unwrap_or("Default").to_string(),
        profile_dir, nup, version_id: vid, home,
    }
}

/// The install whose profile holds `mods`. With several profiles, the last one played in the launcher
/// is not always the one of the open game: started there, the game would run without its seed nor mods.
pub fn install_for_mods(mods: &Path) -> Option<Install> {
    let profile = profile_dir_for_mods(mods)?;
    let profiles = profile.parent().filter(|p| crate::fsutil::name_of(p).eq_ignore_ascii_case("profiles"))?;
    let home = profiles.parent()?.to_path_buf();
    let doc = read_json(&profile.join("profile.json"))?;
    Some(install_of(home, profile, &doc))
}

/// The profile a mods folder belongs to (`<profile>/mods`), when it is a Longshot 4 profile.
pub fn profile_dir_for_mods(mods: &Path) -> Option<PathBuf> {
    let profile = if crate::fsutil::name_of(mods).eq_ignore_ascii_case("mods") { mods.parent()? } else { mods };
    if profile.join("settings").join("settings.toml").is_file() { return Some(profile.to_path_buf()); }
    let parent_is_profiles = profile.parent().map(|p| crate::fsutil::name_of(p).eq_ignore_ascii_case("profiles")).unwrap_or(false);
    if parent_is_profiles && profile.join("profile.json").is_file() { return Some(profile.to_path_buf()); }
    None
}

pub fn is_v4_mods_dir(mods: &Path) -> bool { profile_dir_for_mods(mods).is_some() }

// ------------------------------------------------------------------ mod ids and mod.toml
pub fn sanitize_segment(raw: &str, default: &str) -> String {
    let mut s = raw.trim().to_lowercase();
    if let Some(r) = s.strip_prefix("local~") { s = r.to_string(); }
    let clean = Regex::new(r"[^a-z0-9._-]+").unwrap();
    let runs = Regex::new(r"[._-]{2,}").unwrap();
    s = clean.replace_all(&s, "_").to_string();
    s = runs.replace_all(&s, "_").to_string();
    s = s.trim_matches(['.', '_', '-']).to_string();
    if s.is_empty() { s = default.into(); }
    if s.chars().count() > 64 {
        let digest = crate::randomizer::randomizer_core::sha256_hex(s.as_bytes());
        let head: String = s.chars().take(55).collect::<String>().trim_end_matches(['.', '_', '-']).to_string();
        s = format!("{}_{}", if head.is_empty() { default.to_string() } else { head }, &digest[..8]);
    }
    let s = runs.replace_all(&s, "_").trim_matches(['.', '_', '-']).to_string();
    if s.is_empty() { default.into() } else { s }
}

pub fn make_mod_id(name: &str) -> String { format!("local/{}", sanitize_segment(name, "mod")) }

fn toml_quote(v: &str) -> String {
    let cleaned: String = v.chars().filter(|c| (*c as u32) >= 32 && *c as u32 != 127).collect();
    serde_json::to_string(&cleaned).unwrap_or_else(|_| "\"\"".into())
}

pub fn mod_toml(mod_id: &str, name: &str) -> String {
    format!("#:schema {MOD_SCHEMA_URL}\nid = {}\nname = {}\nversion = \"1.0.0\"\norder = \"last\"\n", toml_quote(mod_id), toml_quote(name))
}

fn display_name(folder: &str) -> &'static str { if folder == "OoT_QoL" { "OoT Quality of Life" } else { "OoT Randomizer" } }

fn manifest_id(folder: &Path) -> Option<String> {
    let text = std::fs::read_to_string(folder.join("mod.toml")).ok()?;
    let re = Regex::new(r#"(?m)^\s*id\s*=\s*"([^"]+)""#).unwrap();
    re.captures(&text).map(|c| c[1].to_string())
}

// ------------------------------------------------------------------ profile.json edits
struct EditLock(std::fs::File);
impl Drop for EditLock {
    fn drop(&mut self) {
        use std::io::{Seek, SeekFrom};
        let _ = self.0.set_len(0);
        let _ = self.0.seek(SeekFrom::Start(0));
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

fn edit_lock(profile: &Path) -> Result<EditLock> {
    use std::io::Write;
    let path = profile.join(EDIT_LOCK);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let mut f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path)?;
        if fs2::FileExt::try_lock_exclusive(&f).is_ok() {
            let _ = f.set_len(0);
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = write!(f, "{} {}", std::process::id(), now);
            return Ok(EditLock(f));
        }
        if std::time::Instant::now() >= deadline { bail!(trf!("Le lanceur Longshot modifie ce profil en ce moment : ferme-le puis réessaie.", "The Longshot launcher is changing this profile right now: close it and try again.")); }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

pub fn read_profile(profile: &Path) -> Result<Map<String, Value>> {
    let file = profile.join("profile.json");
    if !file.exists() { let mut m = Map::new(); m.insert("v".into(), Value::from(1)); return Ok(m); }
    let raw = std::fs::read(&file)?;
    if raw.len() > 1 << 20 { bail!(trf!("profile.json de Longshot trop gros.", "Longshot's profile.json is too big.")); }
    match serde_json::from_slice(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw)).context(tr!("profile.json de Longshot illisible", "Longshot's profile.json cannot be read"))? {
        Value::Object(m) if m.get("v").and_then(|v| v.as_i64()).unwrap_or(1) == 1 => Ok(m),
        _ => bail!(trf!("Version de profile.json de Longshot non prise en charge.", "This version of Longshot's profile.json is not supported.")),
    }
}

pub fn update_profile(profile: &Path, change: impl FnOnce(&mut Map<String, Value>) -> Result<()>) -> Result<()> {
    crate::paths::in_trial(profile)?;
    let _lock = edit_lock(profile)?;
    let mut doc = read_profile(profile)?;
    doc.entry("v").or_insert(Value::from(1));
    change(&mut doc)?;
    let payload = serde_json::to_string_pretty(&Value::Object(doc))? + "\n";
    let tmp = profile.join(format!(".profile-{}.json", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp, payload)?;
    std::fs::rename(&tmp, profile.join("profile.json")).inspect_err(|_| { let _ = std::fs::remove_file(&tmp); })?;
    Ok(())
}

fn is_seed_row(row: &Map<String, Value>, path: &str) -> bool {
    path.starts_with("mods/OoT_Randomizer_") || row.get("id").and_then(|v| v.as_str()).map(|s| s.starts_with("local/oot_randomizer_")).unwrap_or(false)
}

/// Register (or forget) one Toolbox mod folder in its Longshot 4 profile; other mods are left alone.
/// Returns false when the folder is not in a Longshot 4 profile's mods folder.
pub fn register_install(folder: &Path, nup: Option<&Path>, remove: bool) -> Result<bool> {
    let Some(mods) = folder.parent() else { return Ok(false) };
    if !crate::fsutil::name_of(mods).eq_ignore_ascii_case("mods") { return Ok(false); }
    let Some(profile) = profile_dir_for_mods(mods) else { return Ok(false) };
    let name = crate::fsutil::name_of(folder);
    let mut mod_id = make_mod_id(&name);
    if !remove {
        if !folder.join("mod.toml").is_file() { std::fs::write(folder.join("mod.toml"), mod_toml(&mod_id, display_name(&name)))?; }
        mod_id = manifest_id(folder).unwrap_or(mod_id);
    }
    let rel = format!("mods/{name}");
    let is_seed = mod_id.starts_with("local/oot_randomizer_");
    let nup = nup.filter(|p| p.is_file()).map(crate::paths::resolve);
    update_profile(&profile, |doc| {
        let rows: Vec<Value> = match doc.get("mods") { None => vec![], Some(Value::Array(a)) => a.clone(), _ => bail!(trf!("Liste des mods du profil Longshot invalide.", "The mod list of the Longshot profile is invalid.")) };
        let mut previous: Option<Map<String, Value>> = None;
        let mut kept: Vec<Map<String, Value>> = vec![];
        for row in rows {
            let Value::Object(mut row) = row else { bail!(trf!("Liste des mods du profil Longshot invalide.", "The mod list of the Longshot profile is invalid.")) };
            let path = row.get("path").and_then(|v| v.as_str()).unwrap_or("").replace('\\', "/");
            if path == rel { previous = Some(row); continue; }
            if row.get("id").and_then(|v| v.as_str()) == Some(mod_id.as_str()) { bail!(trf!("Un autre mod Longshot utilise déjà l'identifiant {mod_id}", "Another Longshot mod already uses the id {mod_id}")); }
            if !remove && path.starts_with("mods/") && is_seed && (is_seed_row(&row, &path) || path == "mods/OoT_QoL") { row.insert("on".into(), Value::Bool(false)); }
            kept.push(row);
        }
        if !remove {
            if let Some(n) = &nup { if doc.get("game").map(|g| g.is_null() || g.as_str() == Some("")).unwrap_or(true) { doc.insert("game".into(), Value::from(n.to_string_lossy().to_string())); } }
            let active_seed = kept.iter().any(|r| {
                let p = r.get("path").and_then(|v| v.as_str()).unwrap_or("").replace('\\', "/");
                is_seed_row(r, &p) && r.get("on").and_then(|v| v.as_bool()).unwrap_or(true)
            });
            let mut value = previous.unwrap_or_default();
            value.insert("id".into(), Value::from(mod_id.clone()));
            value.insert("path".into(), Value::from(rel.clone()));
            value.insert("on".into(), Value::Bool(is_seed || !active_seed));
            value.remove("copied");
            kept.push(value);
        }
        doc.insert("mods".into(), Value::Array(kept.into_iter().map(Value::Object).collect()));
        Ok(())
    })?;
    Ok(true)
}

/// After the Toolbox swapped a game into `mods`: register what is there, forget Toolbox rows whose folder left.
pub fn sync_profile(mods: &Path, nup: Option<&Path>) -> Result<bool> {
    let Some(profile) = profile_dir_for_mods(mods) else { return Ok(false) };
    let present: Vec<PathBuf> = crate::fsutil::children(mods).into_iter().filter(|p| p.is_dir()).collect();
    // forget rows of Toolbox folders that are gone (seeds and QoL only)
    update_profile(&profile, |doc| {
        // The whole folder was moved: the game file the profile names is gone, the one found now replaces it.
        // Or it names none yet (a profile just made): Longshot refuses to start without it.
        let gone = doc.get("game").and_then(|g| g.as_str()).map(|g| g.is_empty() || !strip_verbatim(g).is_file()).unwrap_or(true);
        if let Some(n) = nup.filter(|n| gone && n.is_file()) { doc.insert("game".into(), Value::from(crate::paths::resolve(n).to_string_lossy().to_string())); }
        if let Some(Value::Array(rows)) = doc.get_mut("mods") {
            rows.retain(|r| {
                let path = r.get("path").and_then(|v| v.as_str()).unwrap_or("").replace('\\', "/");
                let ours = path.starts_with("mods/OoT_Randomizer_") || path == "mods/OoT_QoL";
                !ours || mods.join(path.trim_start_matches("mods/")).is_dir()
            });
        }
        Ok(())
    })?;
    // QoL first, the seed last (a seed switches QoL off)
    let mut ours: Vec<PathBuf> = present.into_iter().filter(|p| { let n = crate::fsutil::name_of(p); n == "OoT_QoL" || n.starts_with("OoT_Randomizer_") }).collect();
    ours.sort_by_key(|p| crate::fsutil::name_of(p) != "OoT_QoL");
    for f in ours { register_install(&f, nup, false)?; }
    Ok(true)
}

/// Mods as the launcher lists them: (folder name, on).
pub fn profile_mods(profile: &Path) -> Vec<(String, bool)> {
    let Ok(doc) = read_profile(profile) else { return vec![] };
    doc.get("mods").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|r| {
        let path = r.get("path")?.as_str()?.replace('\\', "/");
        Some((path.trim_start_matches("mods/").to_string(), r.get("on").and_then(|v| v.as_bool()).unwrap_or(true)))
    }).collect()).unwrap_or_default()
}

/// The builder that plays a profile: `Longshot/data/versions/<id>/Longshot.exe`.
pub fn builder_exe(install: &Install) -> Option<PathBuf> {
    let p = install.home.join("versions").join(&install.version_id).join("Longshot.exe");
    if !install.version_id.is_empty() && p.is_file() { return Some(p); }
    // Any installed version, newest first.
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(install.home.join("versions")).ok()?.flatten()
        .map(|e| e.path().join("Longshot.exe")).filter(|p| p.is_file())
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p)).collect();
    found.sort();
    found.pop().map(|x| x.1)
}

/// What the builder tells while it starts the game.
#[derive(Debug, Clone)]
pub enum PlayEvent { Status(String), Started, Ready, Failed(String), /** Its exit code, and what it said last when it did not start the game. */ Ended(Option<i32>, String) }

/// Longshot runs from its own folder: a path written from ours would be looked for there, and the profile taken
/// for one that is not set up (exit code 120).
fn play_command(exe: &Path, profile: &Path) -> std::process::Command {
    let exe = crate::paths::absolute(exe);
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("play").arg("--profile").arg(crate::paths::absolute(profile)).arg("--output").arg("json").current_dir(exe.parent().unwrap_or(Path::new(".")));
    cmd
}

/// Start the game directly, as the launcher's Play button does: the builder brings the profile's
/// game folder up to date when it must, then starts it. Its JSON events go to `on_event`.
pub fn play(install: &Install, on_event: impl Fn(PlayEvent) + Send + 'static) -> Result<()> {
    use std::io::BufRead;
    let exe = builder_exe(install).context(tr!("Longshot 4 n'est pas installé dans ce dossier (aucune version trouvée) : ouvre une fois le lanceur Longshot pour l'installer.", "Longshot 4 is not installed in this folder (no version found): open the Longshot launcher once to install it."))?;
    let mut cmd = play_command(&exe, &install.profile_dir);
    cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); }
    let mut child = cmd.spawn().context(tr!("Impossible de démarrer Longshot", "Could not start Longshot"))?;
    let out = child.stdout.take();
    std::thread::spawn(move || {
        let mut notice = String::new();
        if let Some(out) = out {
            for line in std::io::BufReader::new(out).lines().map_while(|l| l.ok()) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                let text = v.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string();
                match v.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                    "game_starting" => on_event(PlayEvent::Status(tr!("Démarrage du jeu…", "Starting the game…").into())),
                    "game_started" => on_event(PlayEvent::Started),
                    "game_ready" => on_event(PlayEvent::Ready),
                    "warning" if v.get("code").and_then(|c| c.as_str()) == Some("play_notice") => notice = text,
                    "error" | "failed" | "build_failed" => on_event(PlayEvent::Failed(if text.is_empty() { line.clone() } else { text })),
                    "progress" | "build_progress" | "step" => if !text.is_empty() { on_event(PlayEvent::Status(trf!("Préparation du jeu : {text}", "Preparing the game: {text}"))) },
                    "play_plan" => if v.get("rebuild").map(|r| !r.is_null()).unwrap_or(false) { on_event(PlayEvent::Status(tr!("Préparation du jeu avec tes mods…", "Preparing the game with your mods…").into())) },
                    _ => {}
                }
            }
        }
        on_event(PlayEvent::Ended(child.wait().ok().and_then(|s| s.code()), notice));
    });
    Ok(())
}

/// Opens the official launcher (the player presses Play there).
pub fn open_launcher(install: &Install) -> Result<()> {
    start_launcher(install.launcher_exe.as_ref().context(tr!("Lanceur Longshot introuvable : vérifie la Configuration.", "Longshot launcher not found: check the Setup page."))?)
}

pub fn start_launcher(exe: &Path) -> Result<()> {
    std::process::Command::new(exe).current_dir(exe.parent().unwrap_or(Path::new("."))).spawn().context(tr!("Impossible d'ouvrir le lanceur Longshot", "Could not open the Longshot launcher"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids() {
        assert_eq!(make_mod_id("OoT_Randomizer_ABCDEF"), "local/oot_randomizer_abcdef");
        assert_eq!(sanitize_segment("--a..b--", "mod"), "a_b");
        assert!(mod_toml("local/x", "Y").contains("order = \"last\""));
    }
    #[test]
    fn portable_folder() {
        let t = tempdir::TempDir::new("ls4p").unwrap();
        let (base, ls) = (t.path(), t.path().join("Longshot"));
        std::fs::create_dir_all(ls.join("Longshot")).unwrap();
        std::fs::create_dir_all(base.join("GAME")).unwrap();
        std::fs::write(ls.join("LongshotLauncher-v2.2.1-windows-x64.exe"), "").unwrap();
        std::fs::write(ls.join("Longshot").join(".portable"), "").unwrap();
        let game = base.join("GAME").join("jeu.nup");
        std::fs::write(&game, "x").unwrap();
        // Before the launcher's first start: the launcher and the game file are found, no install yet.
        assert!(launcher_beside(base).is_some());
        assert!(discover(base).is_none());
        assert_eq!(crate::pc_port::beside_paths(base).0, Some(game.clone()));
        // After it: the profile is found; its game file, moved with the folder, is replaced.
        let profile = ls.join("Longshot").join("data").join("profiles").join("default");
        std::fs::create_dir_all(profile.join("mods")).unwrap();
        std::fs::write(profile.join("profile.json"), r#"{"v":1,"name":"Default","game":"/ancien/jeu.nup"}"#).unwrap();
        let found = discover(base).unwrap();
        assert!(found.launcher_exe.is_some() && found.nup.is_none());
        sync_profile(&found.mods_dir(), Some(&game)).unwrap();
        assert_eq!(discover(base).unwrap().nup, Some(crate::paths::resolve(&game)));
    }
    #[test]
    fn the_profile_of_the_open_game_is_started() {
        let t = tempdir::TempDir::new("ls4s").unwrap();
        let home = t.path().join("Longshot").join("data");
        let profile = |n: &str, doc: &str| { let p = home.join("profiles").join(n); std::fs::create_dir_all(p.join("mods")).unwrap(); std::fs::write(p.join("profile.json"), doc).unwrap(); p };
        let mine = profile("default", r#"{"v":1,"name":"Default","version":"aa","last_played":"2026-12-22T01:46:41Z"}"#);
        let other = profile("zz", r#"{"v":1,"name":"Autre","version":"bb","last_played":"2026-12-22T01:46:41Z"}"#);
        assert_eq!(discover(t.path()).unwrap().profile_dir, other);
        let found = install_for_mods(&mine.join("mods")).unwrap();
        assert_eq!((found.profile_dir, found.version_id.as_str(), found.home), (mine.clone(), "aa", home));
        assert!(install_for_mods(&t.path().join("mods")).is_none());
        // A profile that names no game file gets the one the Toolbox knows, even without any mod.
        let game = t.path().join("jeu.nup");
        std::fs::write(&game, "x").unwrap();
        sync_profile(&mine.join("mods"), Some(&game)).unwrap();
        assert_eq!(install_for_mods(&mine.join("mods")).unwrap().nup, Some(crate::paths::resolve(&game)));
    }
    #[test]
    fn longshot_gets_whole_paths() {
        let cmd = play_command(Path::new("Longshot/data/versions/x/Longshot.exe"), Path::new("Longshot/data/profiles/default"));
        assert!(Path::new(cmd.get_program()).is_absolute() && cmd.get_current_dir().unwrap().is_absolute());
        assert!(Path::new(cmd.get_args().nth(2).unwrap()).is_absolute());
    }
    #[test]
    fn register_in_profile() {
        let t = tempdir::TempDir::new("ls4").unwrap();
        let profile = t.path().join("profiles").join("default");
        std::fs::create_dir_all(profile.join("mods").join("OoT_QoL")).unwrap();
        std::fs::create_dir_all(profile.join("mods").join("OoT_Randomizer_abc")).unwrap();
        std::fs::write(profile.join("profile.json"), r#"{"v":1,"name":"Default","mods":[{"id":"x/y","path":"mods/Other","on":true}]}"#).unwrap();
        assert!(sync_profile(&profile.join("mods"), None).unwrap());
        let m = profile_mods(&profile);
        assert_eq!(m, vec![("Other".into(), true), ("OoT_QoL".into(), false), ("OoT_Randomizer_abc".into(), true)]);
        std::fs::remove_dir_all(profile.join("mods").join("OoT_Randomizer_abc")).unwrap();
        sync_profile(&profile.join("mods"), None).unwrap();
        assert_eq!(profile_mods(&profile), vec![("Other".into(), true), ("OoT_QoL".into(), true)]);
    }
}
