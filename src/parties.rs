//! Portable named games ("Saves") and recoverable seed/save installation transactions.
//! Same on-disk layout as the Python Toolbox: Parties/library.json, <id>/party.json, snapshots/<rev>.
use crate::fsutil::{children, dir_nonempty, name_of, write_json};
use crate::pc_port::longshot_layout_root;
use crate::paths::{absolute, now_iso_utc, resolve, same_path};
use crate::pyjson;
use crate::randomizer::artifact::{is_qol_install, is_randomizer_seed, read_artifact, QOL_FOLDER};
use crate::randomizer::mods_folder::{conflicting_mods, validate_mod_directory};
use crate::randomizer::save_patch::ensure_closed;
use anyhow::{anyhow, bail, Context, Result};
use parking_lot::ReentrantMutex;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const STANDARD: &str = "standard";

fn new_id() -> String { uuid::Uuid::new_v4().simple().to_string() }
fn is_hex32(s: &str) -> bool { s.len() == 32 && s.chars().all(|c| "0123456789abcdef".contains(c)) }

/// A party (a game in Saves): its party.json, key order kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Party(pub Map<String, Value>);

impl Party {
    fn s(&self, k: &str) -> String { self.0.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string() }
    pub fn id(&self) -> String { self.s("id") }
    pub fn name(&self) -> String { self.s("name") }
    pub fn mods(&self) -> String { self.s("mods") }
    pub fn saves(&self) -> String { self.s("saves") }
    pub fn mod_name(&self) -> String { self.s("mod_name") }
    pub fn seed_id(&self) -> String { self.s("seed_id") }
    pub fn revision(&self) -> String { self.s("revision") }
    pub fn ap_address(&self) -> String { self.s("ap_address") }
    pub fn updated(&self) -> String { self.s("updated") }
    pub fn kind(&self) -> String { self.s("kind") }
    pub fn is_standard(&self) -> bool { self.kind() == STANDARD }
    pub fn with(&self, k: &str, v: impl Into<Value>) -> Party { let mut m = self.0.clone(); m.insert(k.into(), v.into()); Party(m) }
}

// Compatibility accessors used by other modules
impl Party { pub fn get_str(&self, k: &str) -> String { self.s(k) } }

pub fn is_standard(p: Option<&Party>) -> bool { p.map(|p| p.is_standard()).unwrap_or(false) }

fn linked(p: &Path) -> bool {
    match std::fs::symlink_metadata(crate::path_safety::fs_path(p)) {
        Ok(m) => {
            if m.file_type().is_symlink() { return true; }
            #[cfg(windows)]
            { use std::os::windows::fs::MetadataExt; return m.file_attributes() & 0x400 != 0; }
            #[cfg(not(windows))]
            { false }
        }
        Err(_) => false,
    }
}

/// Refuse symlinks / junctions anywhere on the path or inside it.
pub fn plain_tree(path: &Path) -> Result<()> {
    let path = absolute(path);
    for e in path.ancestors() {
        if e.as_os_str().is_empty() { continue; }
        if linked(e) { bail!(trf!("Un dossier lié (raccourci système) ne peut pas servir aux parties : {}", "A linked folder (system shortcut) cannot be used for playthroughs: {}", e.display())); }
    }
    if path.exists() {
        for e in crate::fsutil::walk_all(&path) {
            if linked(&e) { bail!(trf!("Un fichier lié (raccourci système) ne peut pas servir aux parties : {}", "A linked file (system shortcut) cannot be used for playthroughs: {}", e.display())); }
        }
    }
    Ok(())
}

fn sha_file(p: &Path) -> Result<String> { Ok(hex::encode(Sha256::digest(std::fs::read(crate::path_safety::fs_path(p))?))) }

pub fn copy_verified(source: &Path, destination: &Path) -> Result<()> {
    use crate::path_safety::{fs_path, validate_file_path};
    plain_tree(source)?;
    if fs_path(destination).exists() { bail!(trf!("La destination existe déjà : {}", "The destination already exists: {}", destination.display())); }
    std::fs::create_dir_all(fs_path(destination))?;
    let mut files = vec![];
    // A folder always comes before what it holds.
    for original in crate::fsutil::walk_all(source) {
        let copied = destination.join(original.strip_prefix(source).unwrap());
        if fs_path(&original).is_dir() { std::fs::create_dir_all(fs_path(&copied))?; } else { files.push((original, copied)); }
    }
    crate::parallel::each(&files, |(original, copied)| {
        validate_file_path(copied, "Party file")?;
        let (from, to) = (fs_path(original), fs_path(copied));
        crate::fsutil::copy_file(&from, &to)?;
        if std::fs::read(&from)? != std::fs::read(&to)? { bail!(trf!("La copie ne correspond pas à l'original : {}", "The copy does not match the original: {}", original.display())); }
        Ok(())
    })
}

fn hashes(dir: &Path) -> Result<BTreeMap<String, String>> {
    let files = crate::fsutil::walk_files(dir);
    let sums = crate::parallel::map(&files, |p| sha_file(p), |_| {})?;
    let name = |p: &PathBuf| p.strip_prefix(dir).unwrap().components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect::<Vec<_>>().join("/");
    Ok(files.iter().map(name).zip(sums).collect())
}

fn hashes_value(dir: &Path) -> Result<Value> { Ok(Value::Object(hashes(dir)?.into_iter().map(|(k, v)| (k, Value::from(v))).collect())) }

/// Longshot's working copy of a save account (`user/save-work/<account>`), or None.
pub fn work_twin(saves: &Path) -> Option<PathBuf> {
    let parent = saves.parent()?;
    if name_of(parent).to_lowercase() != "save" { return None; }
    let work = parent.parent()?.join("save-work");
    if work.is_dir() { Some(work.join(saves.file_name()?)) } else { None }
}

pub fn validate_save_root(path: &Path) -> Result<PathBuf> {
    let path = absolute(path);
    plain_tree(&path)?;
    let path = resolve(&path);
    crate::paths::in_trial(&path)?;
    if path.exists() {
        if !path.is_dir() { bail!(trf!("Choisis le dossier du compte de sauvegarde, pas un fichier.", "Choose the save account folder, not a file.")); }
        if children(&path).iter().any(|p| p.is_dir() && !name_of(p).starts_with("slot_")) {
            bail!(trf!("Choisis le dossier du compte qui contient directement slot_00, slot_01… et non le dossier général des sauvegardes.", "Choose the account folder that directly holds slot_00, slot_01… and not the general saves folder."));
        }
    }
    if path.parent().is_none() || ["save", "saves", "nand", "mods", "load", "user"].contains(&name_of(&path).to_lowercase().as_str()) {
        bail!(trf!("Choisis un dossier de compte de sauvegarde qui contient les dossiers slot_*.", "Choose a save account folder that holds the slot_* folders."));
    }
    Ok(path)
}

fn is_under(a: &Path, b: &Path) -> bool { a != b && a.starts_with(b) }
fn overlap(paths: &[PathBuf]) -> bool {
    for (i, a) in paths.iter().enumerate() { for b in &paths[i + 1..] { if is_under(a, b) || is_under(b, a) { return true; } } }
    false
}

#[derive(Clone)]
pub struct DeletedGame { pub key: String, pub party: Option<Party>, pub kind: &'static str, pub deleted: Option<chrono::DateTime<chrono::FixedOffset>>, pub size: u64 }

/// The trash as last read. A folder name there is never used twice and its content never changes,
/// so each folder is read once. None = refused (linked files, unknown name).
#[derive(Default)]
struct Trash { known: HashMap<String, Option<DeletedGame>>, reading: bool }

pub struct PartyLibrary {
    pub root: PathBuf,
    pub index_path: PathBuf,
    pub journal: PathBuf,
    depth: ReentrantMutex<Cell<u32>>,
    pub unreadable: parking_lot::Mutex<Vec<(String, String)>>,
    trash: parking_lot::Mutex<Trash>,
    changes: std::sync::atomic::AtomicU64,
}

impl PartyLibrary {
    pub fn open(root: Option<&Path>) -> Result<PartyLibrary> {
        let root = root.map(PathBuf::from).unwrap_or_else(|| crate::paths::app_dir().join("Parties"));
        std::fs::create_dir_all(&root)?;
        let root = resolve(&root);
        let lib = PartyLibrary { index_path: root.join("library.json"), journal: root.join("transaction.json"), root,
            depth: ReentrantMutex::new(Cell::new(0)), unreadable: parking_lot::Mutex::new(vec![]), trash: Default::default(), changes: Default::default() };
        lib.recover()?;
        Ok(lib)
    }

    /// Serialize writers (also across application instances), recovering a pending journal first.
    fn op<T>(&self, recovering: bool, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let guard = self.depth.lock();
        if guard.get() > 0 { return f(); }
        use fs2::FileExt;
        use std::io::{Seek, Write};
        let mut handle = std::fs::OpenOptions::new().create(true).append(true).read(true).open(self.root.join(".lock"))?;
        if handle.metadata()?.len() == 0 { handle.write_all(b"0")?; handle.flush()?; }
        handle.seek(std::io::SeekFrom::Start(0))?;
        if handle.try_lock_exclusive().is_err() { bail!(trf!("Une autre Toolbox modifie déjà les parties. Attends qu'elle ait fini.", "Another Toolbox is already changing the playthroughs. Wait until it is done.")); }
        guard.set(1);
        let r = (|| {
            for p in self.list()? { for dir in [p.mods(), p.saves()] { crate::paths::in_trial(Path::new(&dir)).with_context(|| p.name())?; } }
            if !recovering && self.journal.exists() { self.recover()?; }
            f()
        })();
        guard.set(0);
        let _ = FileExt::unlock(&handle);
        self.changed();
        r
    }

    /// Counts what this library was asked to change: another number = read the folder again.
    pub fn changes(&self) -> u64 { self.changes.load(std::sync::atomic::Ordering::Acquire) }
    pub fn changed(&self) { self.changes.fetch_add(1, std::sync::atomic::Ordering::Release); }

    pub fn index(&self) -> Result<Map<String, Value>> {
        if !self.index_path.exists() {
            let mut m = Map::new(); m.insert("version".into(), Value::from(1)); m.insert("active".into(), Value::Null); return Ok(m);
        }
        let v = pyjson::read(&self.index_path)?;
        match v { Value::Object(m) if m.get("version").and_then(|x| x.as_i64()) == Some(1) => Ok(m), _ => bail!(trf!("Ces parties viennent d'une version de la Toolbox qui n'est pas prise en charge.", "These playthroughs come from a version of the Toolbox that is not supported.")) }
    }

    pub fn active_id(&self) -> Result<Option<String>> { Ok(self.index()?.get("active").and_then(|v| v.as_str()).map(String::from)) }

    pub fn folder(&self, ident: &str) -> Result<PathBuf> {
        if !is_hex32(ident) { bail!(trf!("L'identifiant de la partie n'est pas valide.", "The playthrough's id is not valid.")); }
        Ok(self.root.join(ident))
    }

    pub fn get(&self, ident: &str) -> Result<Party> {
        let v = pyjson::read(&self.folder(ident)?.join("party.json"))?;
        let Value::Object(m) = v else { bail!(trf!("Les informations de la partie sont incohérentes.", "The playthrough's information is inconsistent.")) };
        let p = Party(m);
        if p.id() != ident { bail!(trf!("Les informations de la partie sont incohérentes.", "The playthrough's information is inconsistent.")); }
        if p.is_standard() {
            if p.0.get("mod_name").and_then(|v| v.as_str()) != Some("") || p.0.get("seed_id").and_then(|v| v.as_str()) != Some("") { bail!(trf!("La partie standard n'est pas valide.", "The standard playthrough is not valid.")); }
        } else if p.mod_name() != format!("OoT_Randomizer_{}", p.seed_id().chars().take(16).collect::<String>()) {
            bail!(trf!("Le dossier du mod de la partie n'est pas valide.", "The playthrough's mod folder is not valid."));
        }
        Ok(p)
    }

    pub fn get_active(&self) -> Option<Party> { self.active_id().ok().flatten().and_then(|i| self.get(&i).ok()) }

    pub fn list(&self) -> Result<Vec<Party>> {
        let mut parties = vec![];
        let mut unreadable = vec![];
        for path in children(&self.root) {
            if path.is_dir() && path.join("party.json").is_file() {
                match self.get(&name_of(&path)) { Ok(p) => parties.push(p), Err(e) => unreadable.push((name_of(&path), e.to_string())) }
            }
        }
        *self.unreadable.lock() = unreadable;
        let active = self.active_id()?;
        parties.sort_by_key(|p| (Some(p.id()) != active, crate::paths::casefold(&p.name())));
        Ok(parties)
    }

    pub fn bundle(&self, party: &Party) -> Result<PathBuf> {
        let rev = party.revision();
        if !is_hex32(&rev) { bail!(trf!("La version de la partie n'est pas valide.", "The playthrough's version is not valid.")); }
        Ok(self.folder(&party.id())?.join("snapshots").join(rev))
    }

    pub fn pending_archipelago(&self) -> Vec<Map<String, Value>> {
        match pyjson::read(&self.root.join("archipelago-pending.json")) {
            Ok(Value::Array(a)) => a.into_iter().filter_map(|e| match e { Value::Object(m) if m.get("id").map(crate::randomizer::save_patch::truthy).unwrap_or(false) => Some(m), _ => None }).collect(),
            _ => vec![],
        }
    }

    pub fn add_pending_archipelago(&self, name: &str, player: &str, folder: &Path) -> Result<Map<String, Value>> {
        let mut entries = self.pending_archipelago();
        let mut e = Map::new();
        e.insert("id".into(), Value::from(new_id()));
        e.insert("name".into(), Value::from(name));
        e.insert("player".into(), Value::from(player));
        e.insert("folder".into(), Value::from(folder.to_string_lossy().to_string()));
        e.insert("created".into(), Value::from(now_iso_utc()));
        entries.push(e.clone());
        write_json(&self.root.join("archipelago-pending.json"), &Value::Array(entries.into_iter().map(Value::Object).collect()))?;
        self.changed();
        Ok(e)
    }

    pub fn remove_pending_archipelago(&self, ident: &str) -> Result<()> {
        let entries: Vec<Value> = self.pending_archipelago().into_iter().filter(|e| e.get("id").and_then(|v| v.as_str()) != Some(ident)).map(Value::Object).collect();
        write_json(&self.root.join("archipelago-pending.json"), &Value::Array(entries))?;
        self.changed();
        Ok(())
    }

    pub fn tracker_dir(&self, ident: &str) -> Result<PathBuf> { Ok(self.folder(ident)?.join("tracker")) }

    fn targets(&self, mods: &Path, saves: &Path) -> Result<(PathBuf, PathBuf)> {
        use crate::path_safety::*;
        plain_tree(mods)?;
        let mods = validate_mod_directory(mods)?;
        let saves = validate_save_root(saves)?;
        validate_path_headroom(&mods, SEED_ROMFS_HEADROOM, "Mods folder", true)?;
        validate_path_headroom(&saves, SAVE_ACCOUNT_HEADROOM, "Save account folder", true)?;
        validate_path_headroom(&self.root, 195, "Parties library folder", false)?;
        for (a, b) in [(&mods, &saves), (&mods, &self.root), (&saves, &self.root)] {
            if a == b || a.starts_with(b) || b.starts_with(a) { bail!(trf!("Les dossiers des parties, des mods et des sauvegardes doivent être séparés.", "The playthrough, mod and save folders must be separate.")); }
        }
        Ok((mods, saves))
    }

    fn check_name(&self, name: &str, ident: Option<&str>) -> Result<String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 100 || name.chars().any(|c| (c as u32) < 32) { bail!(trf!("Donne un nom à la partie (de 1 à 100 caractères).", "Give the playthrough a name (1 to 100 characters).")); }
        let cf = crate::paths::casefold(name);
        if self.list()?.iter().any(|p| Some(p.id().as_str()) != ident && crate::paths::casefold(&p.name()) == cf) { bail!(trf!("Une partie porte déjà ce nom.", "A playthrough already has this name.")); }
        Ok(name.to_string())
    }

    fn snapshot(&self, party: &Party, seed: Option<&Path>, saves: Option<&Path>) -> Result<Party> {
        let revision = new_id();
        let destination = self.folder(&party.id())?.join("snapshots").join(&revision);
        std::fs::create_dir_all(&destination)?;
        let r = (|| -> Result<Party> {
            let seed_id = match seed {
                Some(seed) => { copy_verified(seed, &destination.join("seed"))?; read_artifact(&destination.join("seed"))?.manifest["seed_id"].as_str().unwrap_or("").to_string() }
                None => String::new(),
            };
            match saves { Some(s) if s.exists() => copy_verified(s, &destination.join("save"))?, _ => std::fs::create_dir(destination.join("save"))? }
            let mut integrity = Map::new();
            integrity.insert("version".into(), Value::from(1));
            integrity.insert("saves".into(), hashes_value(&destination.join("save"))?);
            let twin = match saves { Some(s) if Path::new(&party.saves()) == s => work_twin(Path::new(&party.saves())), _ => None };
            if let Some(twin) = twin {
                if twin.is_dir() && hashes_value(&twin)? != integrity["saves"] {
                    copy_verified(&twin, &destination.join("save-work"))?;
                    integrity.insert("work".into(), hashes_value(&destination.join("save-work"))?);
                }
            }
            write_json(&destination.join("snapshot.json"), &Value::Object(integrity))?;
            let updated = party.with("revision", revision.clone()).with("seed_id", seed_id).with("updated", now_iso_utc());
            write_json(&self.folder(&party.id())?.join("party.json"), &Value::Object(updated.0.clone()))?;
            Ok(updated)
        })();
        let updated = match r { Ok(u) => u, Err(e) => { let _ = std::fs::remove_dir_all(crate::path_safety::fs_path(&destination)); return Err(e); } };
        let previous = party.revision();
        for old in children(destination.parent().unwrap()) {
            let n = name_of(&old);
            if n != revision && n != previous && old.is_dir() { let _ = std::fs::remove_dir_all(&old); }
        }
        Ok(updated)
    }

    fn installed_seeds(mods: &Path) -> Vec<PathBuf> { children(mods).into_iter().filter(|p| is_randomizer_seed(p)).collect() }

    /// Checks before a seed is generated for a new party (Python `preflight_generation`).
    pub fn preflight_generation(&self, name: &str, mods: &Path, saves: &Path, settings: &crate::randomizer::randomizer_core::Settings, continuing: bool) -> Result<(PathBuf, PathBuf)> {
        use crate::randomizer::randomizer_core::{settings_identity, Settings};
        self.op(false, || {
            ensure_closed()?;
            self.check_name(name, None)?;
            let (mods, saves) = self.targets(mods, saves)?;
            let outgoing = match self.active_id()? { Some(i) => Some(self.get(&i)?), None => None };
            if continuing {
                let Some(out) = outgoing.as_ref().filter(|o| !o.is_standard()) else { bail!(trf!("Aucune partie active à continuer.", "No active playthrough to continue.")) };
                let old = read_artifact(&self.bundle(out)?.join("seed"))?.manifest;
                let same = Settings::from_dict(&old["settings"])?.to_dict()? == Settings::from_dict(&Value::Object(settings.to_dict()?))?.to_dict()?;
                if PathBuf::from(out.mods()) != mods || PathBuf::from(out.saves()) != saves || !same {
                    bail!(trf!("Seule une seed refaite avec les mêmes réglages peut continuer la sauvegarde active.", "Only a seed made again with the same settings can continue the active save."));
                }
            }
            if let Some(out) = outgoing.as_ref().filter(|o| Path::new(&o.mods()).exists() && !o.is_standard()) {
                let out_seed = Path::new(&out.mods()).join(out.mod_name());
                if out_seed.exists() {
                    if read_artifact(&out_seed)?.manifest["seed_id"].as_str() != Some(&out.seed_id()) { bail!(trf!("La seed installée a été modifiée hors de la Toolbox. Rétablis-la avant de changer de partie.", "The installed seed was changed outside the Toolbox. Restore it before switching playthroughs.")); }
                } else if read_artifact(&self.bundle(out)?.join("seed"))?.manifest["seed_id"].as_str() != Some(&out.seed_id()) {
                    bail!(trf!("La seed rangée appartient à une autre partie.", "The stored seed belongs to another playthrough."));
                }
            }
            let owned = outgoing.as_ref().filter(|o| !o.is_standard()).map(|o| Path::new(&o.mods()).join(o.mod_name()));
            if mods.exists() && Self::installed_seeds(&mods).iter().any(|p| Some(p) != owned.as_ref()) {
                bail!(trf!("Une seed que la Toolbox ne gère pas est installée ici. Garde-la d'abord comme partie.", "A seed the Toolbox does not manage is installed here. Keep it as a playthrough first."));
            }
            let owns_save = outgoing.as_ref().map(|o| PathBuf::from(o.saves()) == saves).unwrap_or(false);
            if let Some(twin) = work_twin(&saves) {
                if !owns_save && twin.exists() && dir_nonempty(&twin) {
                    bail!(trf!("La copie de travail de Longshot pour ce compte (save-work) contient des sauvegardes. Garde d'abord la partie installée, ou choisis un dossier de compte vide.", "Longshot's working copy for this account (save-work) holds saves. Keep the installed game first, or choose an empty account folder."));
                }
            }
            if saves.exists() && dir_nonempty(&saves) && !owns_save {
                bail!(trf!("Ce dossier contient déjà des sauvegardes. Garde d'abord la partie installée, ou choisis un dossier de compte vide.", "This folder already holds saves. Keep the installed game first, or choose an empty account folder."));
            }
            let target_mod = mods.join(format!("OoT_Randomizer_{}", &settings_identity(settings)?[..16]));
            if target_mod.exists() && Some(&target_mod) != owned.as_ref() { bail!(trf!("Le dossier du mod existe déjà et n'appartient pas à cette partie.", "The mod folder already exists and does not belong to this playthrough.")); }
            let mut repl: Vec<PathBuf> = vec![];
            if let Some(out) = &outgoing {
                if Path::new(&out.mods()).exists() { if let Some(o) = &owned { repl.push(o.clone()); } }
                if Path::new(&out.saves()).exists() { repl.push(PathBuf::from(out.saves())); }
            }
            for p in [target_mod, saves.clone()] { if !repl.contains(&p) { repl.push(p); } }
            if overlap(&repl) { bail!(trf!("Les dossiers des parties se chevauchent. Choisis des dossiers de sauvegarde et de mods séparés.", "The playthrough folders overlap. Choose separate save and mod folders.")); }
            Ok((mods, saves))
        })
    }

    /// Import a seed as a new party; `capture` adopts the installed seed/save pair.
    pub fn create(&self, name: &str, seed: &Path, mods: &Path, saves: &Path, capture: bool, tracker: Option<&Path>, ap_address: &str, continue_active: bool) -> Result<Party> {
        use crate::randomizer::randomizer_core::Settings;
        self.op(false, || {
            ensure_closed()?;
            let name = self.check_name(name, None)?;
            let (mods, saves) = self.targets(mods, saves)?;
            let seed = resolve(seed);
            let manifest = read_artifact(&seed)?.manifest;
            let mut continued: Option<PathBuf> = None;
            if continue_active {
                if self.active_id()?.is_none() { bail!(trf!("Aucune partie active à continuer.", "No active playthrough to continue.")); }
                let active = self.refresh(None)?.ok_or_else(|| anyhow!(trf!("Aucune partie active à continuer.", "No active playthrough to continue.")))?;
                if active.is_standard() { bail!(trf!("La partie standard n'a pas de seed à continuer.", "The standard playthrough has no seed to continue.")); }
                let old = read_artifact(&self.bundle(&active)?.join("seed"))?.manifest;
                let same = Settings::from_dict(&old["settings"])?.to_dict()? == Settings::from_dict(&manifest["settings"])?.to_dict()?;
                if PathBuf::from(active.mods()) != mods || PathBuf::from(active.saves()) != saves || !same {
                    bail!(trf!("Seule une seed refaite avec les mêmes réglages peut continuer la sauvegarde active.", "Only a seed made again with the same settings can continue the active save."));
                }
                continued = Some(self.bundle(&active)?.join("save"));
            }
            if capture {
                if self.active_id()?.is_some() || seed.parent() != Some(mods.as_path()) { bail!(trf!("Seule une seed installée que la Toolbox ne gère pas encore peut être reprise.", "Only an installed seed the Toolbox does not manage yet can be adopted.")); }
                if Self::installed_seeds(&mods) != vec![seed.clone()] { bail!(trf!("Garde une seule seed dans le dossier des mods avant de la reprendre.", "Keep a single seed in the mods folder before adopting it.")); }
                if manifest.get("tracking").map(crate::randomizer::save_patch::truthy).unwrap_or(false) {
                    let tracking = pyjson::read(&seed.join("tracking.json"))?;
                    let marker = tracking["seed_marker"].as_i64().or_else(|| tracking["seed_marker"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0) as u32;
                    for slot in children(&saves) {
                        let p = slot.join("progress.sav");
                        if name_of(&slot).starts_with("slot_") && p.is_file() {
                            if crate::formats::save_file::load_snapshot(&p)?.bools.get(&marker) != Some(&true) {
                                bail!(trf!("Ce compte contient une sauvegarde d'une autre seed : {}. Choisis le compte de la seed installée.", "This account holds a save of another seed: {}. Choose the account of the installed seed.", p.display()));
                            }
                        }
                    }
                }
            }
            let seed_id = manifest["seed_id"].as_str().unwrap_or("").to_string();
            let mut m = Map::new();
            m.insert("id".into(), Value::from(new_id()));
            m.insert("name".into(), Value::from(name));
            m.insert("mods".into(), Value::from(mods.to_string_lossy().to_string()));
            m.insert("saves".into(), Value::from(saves.to_string_lossy().to_string()));
            m.insert("mod_name".into(), Value::from(if capture { name_of(&seed) } else { format!("OoT_Randomizer_{}", seed_id.chars().take(16).collect::<String>()) }));
            m.insert("ap_address".into(), Value::from(ap_address));
            let party = Party(m);
            let folder = self.folder(&party.id())?;
            std::fs::create_dir(&folder)?;
            let r = (|| -> Result<Party> {
                if let Some(t) = tracker.filter(|t| t.is_file()) {
                    crate::fsutil::copy_file(t, &folder.join("imported-tracker.json"))?;
                    if continue_active {
                        let mut imported = pyjson::read(&folder.join("imported-tracker.json"))?;
                        imported["seed_id"] = Value::from(seed_id.clone());
                        write_json(&folder.join("imported-tracker.json"), &imported)?;
                    }
                }
                let saves_src = if capture { Some(saves.clone()) } else { continued.clone() };
                let party = self.snapshot(&party, Some(&seed), saves_src.as_deref())?;
                if capture { self.write_index(Some(&party.id()), None)?; }
                Ok(party)
            })();
            if r.is_err() { let _ = std::fs::remove_dir_all(&folder); }
            r
        })
    }

    fn write_index(&self, active: Option<&str>, transaction: Option<&str>) -> Result<()> {
        let mut m = Map::new();
        m.insert("version".into(), Value::from(1));
        m.insert("active".into(), active.map(Value::from).unwrap_or(Value::Null));
        if let Some(t) = transaction { m.insert("transaction".into(), Value::from(t)); }
        write_json(&self.index_path, &Value::Object(m))?;
        Ok(())
    }

    pub fn create_standard(&self, name: &str, mods: &Path, saves: &Path, capture: bool) -> Result<Party> {
        self.op(false, || {
            ensure_closed()?;
            let name = self.check_name(name, None)?;
            let (mods, saves) = self.targets(mods, saves)?;
            if capture {
                if self.active_id()?.is_some() { bail!(trf!("Une partie est déjà active : ses sauvegardes seront gardées au prochain changement.", "A playthrough is already active: its saves will be kept at the next switch.")); }
                if mods.exists() && !Self::installed_seeds(&mods).is_empty() { bail!(trf!("Une seed est installée : garde-la plutôt comme partie randomizer.", "A seed is installed: keep it as a randomizer playthrough instead.")); }
            }
            let mut m = Map::new();
            m.insert("id".into(), Value::from(new_id()));
            m.insert("name".into(), Value::from(name));
            m.insert("mods".into(), Value::from(mods.to_string_lossy().to_string()));
            m.insert("saves".into(), Value::from(saves.to_string_lossy().to_string()));
            m.insert("mod_name".into(), Value::from(""));
            m.insert("kind".into(), Value::from(STANDARD));
            m.insert("ap_address".into(), Value::from(""));
            let party = Party(m);
            let folder = self.folder(&party.id())?;
            std::fs::create_dir(&folder)?;
            let r = (|| -> Result<Party> {
                let party = self.snapshot(&party, None, if capture { Some(saves.as_path()) } else { None })?;
                if capture { self.write_index(Some(&party.id()), None)?; }
                Ok(party)
            })();
            if r.is_err() { let _ = std::fs::remove_dir_all(&folder); }
            r
        })
    }

    /// Store the active installation before switching.
    pub fn refresh(&self, ap_address: Option<&str>) -> Result<Option<Party>> {
        self.op(false, || {
            ensure_closed()?;
            let Some(id) = self.active_id()? else { return Ok(None) };
            let mut party = self.get(&id)?;
            let (mods, saves) = self.targets(Path::new(&party.mods()), Path::new(&party.saves()))?;
            if party.is_standard() { return Ok(Some(self.snapshot(&party, None, Some(&saves))?)); }
            let seed = mods.join(party.mod_name());
            if read_artifact(&seed)?.manifest["seed_id"].as_str() != Some(&party.seed_id()) {
                bail!(trf!("La seed installée a été modifiée hors de la Toolbox. Rétablis-la avant de changer de partie.", "The installed seed was changed outside the Toolbox. Restore it before switching playthroughs."));
            }
            if let Some(a) = ap_address { party = party.with("ap_address", a); }
            Ok(Some(self.snapshot(&party, Some(&seed), Some(&saves))?))
        })
    }

    pub fn rename(&self, ident: &str, name: &str) -> Result<()> {
        self.op(false, || {
            let party = self.get(ident)?;
            let p = party.with("name", self.check_name(name, Some(ident))?);
            write_json(&self.folder(ident)?.join("party.json"), &Value::Object(p.0))?;
            Ok(())
        })
    }

    pub fn set_address(&self, ident: &str, address: &str) -> Result<()> {
        self.op(false, || {
            let p = self.get(ident)?.with("ap_address", address.trim());
            write_json(&self.folder(ident)?.join("party.json"), &Value::Object(p.0))?;
            Ok(())
        })
    }

    pub fn migrate_mods_directory(&self, new_mods: &Path, old_mods: Option<&Path>, root: Option<&Path>) -> Result<Vec<String>> {
        self.op(false, || {
            let target = validate_mod_directory(new_mods)?;
            let old = old_mods.map(absolute);
            let root = match root { Some(r) => Some(resolve(r)), None => longshot_layout_root(&target.to_string_lossy()).map(|l| resolve(&l.0)) };
            let mut moved = vec![];
            let active = self.active_id()?;
            for party in self.list()? {
                let mods = absolute(Path::new(&party.mods()));
                if mods.exists() || same_path(&mods, &target) { continue; }
                let same_root = root.as_ref().and_then(|r| longshot_layout_root(&mods.to_string_lossy()).map(|l| resolve(&l.0) == *r)).unwrap_or(false);
                if !same_root && !old.as_ref().map(|o| same_path(&mods, o)).unwrap_or(false) { continue; }
                let record = self.folder(&party.id())?.join("party.json");
                write_json(&record, &Value::Object(party.with("mods", target.to_string_lossy().to_string()).0))?;
                if Some(party.id()) == active && !party.is_standard() {
                    let seed = target.join(party.mod_name());
                    let installed = target.is_dir() && !Self::installed_seeds(&target).is_empty();
                    if !seed.exists() && !installed {
                        if let Err(e) = self.install(vec![(seed, Some(self.bundle(&party)?.join("seed")))], &party.id()) {
                            write_json(&record, &Value::Object(party.0.clone()))?;
                            return Err(e);
                        }
                    }
                }
                moved.push(party.name());
            }
            Ok(moved)
        })
    }

    /// A whole portable folder was copied, and both copies exist: the games of the copy still name the Longshot of the
    /// first one, and switching games here would empty it. They now name `home`, the Longshot beside this Toolbox.
    /// Left alone when the game being played is not in `home`: it is really played in the other Longshot.
    /// Returns how many games changed.
    pub fn follow_copy(&self, home: &Path) -> Result<usize> {
        let profiles = home.join("profiles");
        // « …/profiles/<id>/<rest> » of another Longshot -> the same place here, when that profile is here too.
        let here = |path: &str| -> Option<PathBuf> {
            let path = Path::new(path);
            let old = path.ancestors().find(|a| name_of(a).eq_ignore_ascii_case("profiles"))?;
            if same_path(old, &profiles) || resolve(old) == resolve(&profiles) { return None; }
            let rest = path.strip_prefix(old).ok()?;
            let profile = profiles.join(rest.components().next()?);
            profile.join("profile.json").is_file().then(|| profiles.join(rest))
        };
        let parties = self.list()?;
        if !parties.iter().any(|p| here(&p.mods()).is_some()) { return Ok(0); }
        if let Some(active) = self.get_active() {
            if let (Some(mods), Some(saves)) = (here(&active.mods()), here(&active.saves())) {
                if !(if active.is_standard() { dir_nonempty(&saves) } else { mods.join(active.mod_name()).is_dir() }) { return Ok(0); }
            }
        }
        self.op(false, || {
            let mut n = 0;
            for p in self.list()? {
                let (Some(mods), Some(saves)) = (here(&p.mods()), here(&p.saves())) else { continue };
                let moved = p.with("mods", mods.to_string_lossy().to_string()).with("saves", saves.to_string_lossy().to_string());
                write_json(&self.folder(&p.id())?.join("party.json"), &Value::Object(moved.0))?;
                n += 1;
            }
            Ok(n)
        })
    }

    pub fn delete(&self, ident: &str) -> Result<()> {
        self.op(false, || {
            if self.active_id()?.as_deref() == Some(ident) { bail!(trf!("Active une autre partie avant de supprimer celle-ci.", "Activate another playthrough before deleting this one.")); }
            self.get(ident)?;
            let trash = self.root.join(".deleted");
            std::fs::create_dir_all(&trash)?;
            let mut m = Map::new(); m.insert("deleted".into(), Value::from(now_iso_utc()));
            write_json(&self.folder(ident)?.join("deleted.json"), &Value::Object(m))?;
            std::fs::rename(self.folder(ident)?, trash.join(format!("{ident}-{}", &new_id()[..8])))?;
            Ok(())
        })
    }

    fn deleted_folder(&self, key: &str) -> Result<PathBuf> {
        let (ident, suffix) = key.split_once('-').unwrap_or((key, ""));
        self.folder(ident)?;
        if suffix.len() != 8 || !suffix.chars().all(|c| "0123456789abcdef".contains(c)) { bail!(trf!("La partie supprimée n'est pas valide.", "The deleted playthrough is not valid.")); }
        let path = self.root.join(".deleted").join(key);
        if !path.is_dir() { bail!(trf!("Cette partie supprimée n'est plus là.", "This deleted playthrough is no longer there.")); }
        plain_tree(&path)?;
        Ok(path)
    }

    fn deleted_keys(&self) -> Vec<String> {
        std::fs::read_dir(self.root.join(".deleted")).map(|r| r.flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default()
    }

    /// The trash for a page drawn many times per second: the games read so far (latest first) and how
    /// many are still being read. New folders are read on a thread, which calls `wake` after each one.
    pub fn deleted_cached(self: &Arc<Self>, wake: impl Fn() + Send + 'static) -> (Vec<DeletedGame>, usize) {
        let keys = self.deleted_keys();
        let mut trash = self.trash.lock();
        trash.known.retain(|k, _| keys.contains(k));
        let new: Vec<String> = keys.into_iter().filter(|k| !trash.known.contains_key(k)).collect();
        let waiting = new.len();
        if waiting > 0 && !trash.reading {
            trash.reading = true;
            let lib = self.clone();
            std::thread::spawn(move || {
                for key in new {
                    let entry = lib.read_deleted(&key);
                    lib.trash.lock().known.insert(key, entry);
                    wake();
                }
                lib.trash.lock().reading = false;
                wake();
            });
        }
        let mut found: Vec<DeletedGame> = trash.known.values().flatten().cloned().collect();
        found.sort_by(|a, b| b.deleted.cmp(&a.deleted).then_with(|| a.key.cmp(&b.key)));
        (found, waiting)
    }

    /// Read one trash folder: its game, type, date and size on disk (walks every file: slow).
    fn read_deleted(&self, key: &str) -> Option<DeletedGame> {
        let path = self.deleted_folder(key).ok()?;
        let key = key.to_string();
        let mut entry = DeletedGame { key: key.clone(), party: None, kind: "Unknown", deleted: None, size: 0 };
        if let Ok(Value::Object(p)) = pyjson::read(&path.join("party.json")) {
            if p.get("id").and_then(|v| v.as_str()) == Some(key.split('-').next().unwrap()) {
                let party = Party(p);
                if party.is_standard() { entry.kind = "Standard"; } else {
                    entry.kind = "Randomizer";
                    let manifest = path.join("snapshots").join(party.revision()).join("seed").join("manifest.json");
                    if let Ok(m) = pyjson::read(&manifest) {
                        if m.get("settings").and_then(|s| s.get("archipelago")).map(crate::randomizer::save_patch::truthy).unwrap_or(false) { entry.kind = "Archipelago"; }
                    }
                }
                entry.party = Some(party);
            }
        }
        entry.deleted = pyjson::read(&path.join("deleted.json")).ok().and_then(|v| v.get("deleted").and_then(|d| d.as_str()).map(String::from))
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(&s).ok())
            .or_else(|| std::fs::metadata(&path).ok().and_then(|m| m.modified().ok()).map(|t| chrono::DateTime::<chrono::Utc>::from(t).fixed_offset()));
        for f in crate::fsutil::walk_files(&path) { entry.size += std::fs::metadata(crate::path_safety::fs_path(&f)).map(|m| m.len()).unwrap_or(0); }
        Some(entry)
    }

    pub fn restore_deleted(&self, key: &str) -> Result<Party> {
        self.op(false, || {
            let path = self.deleted_folder(key)?;
            let ident = key.split('-').next().unwrap().to_string();
            let party = pyjson::read(&path.join("party.json"))?;
            if self.folder(&ident)?.exists() { bail!(trf!("Cette partie est déjà dans tes parties.", "This playthrough is already in your playthroughs.")); }
            let name = party.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("Restored game").to_string();
            let taken: Vec<String> = self.list()?.iter().map(|p| crate::paths::casefold(&p.name())).collect();
            let mut number = 1;
            let label = |n: i32| if n == 1 { name.clone() } else { format!("{name} ({n})") };
            while taken.contains(&crate::paths::casefold(&label(number))) { number += 1; }
            std::fs::rename(&path, self.folder(&ident)?)?;
            let r = (|| -> Result<Party> {
                let _ = std::fs::remove_file(self.folder(&ident)?.join("deleted.json"));
                if number > 1 {
                    let mut p = party.as_object().cloned().unwrap_or_default();
                    p.insert("name".into(), Value::from(label(number)));
                    write_json(&self.folder(&ident)?.join("party.json"), &Value::Object(p))?;
                }
                self.get(&ident)
            })();
            if r.is_err() { let _ = std::fs::rename(self.folder(&ident)?, &path); }
            r
        })
    }

    pub fn purge_deleted(&self, key: &str) -> Result<()> {
        let r = self.op(false, || { let p = self.deleted_folder(key)?; std::fs::remove_dir_all(crate::path_safety::fs_path(&p))?; Ok(()) });
        // Stopped halfway: what is left must be read again.
        if r.is_err() { self.trash.lock().known.remove(key); }
        r
    }

    pub fn activate(&self, ident: &str, ap_address: Option<&str>) -> Result<Party> {
        self.op(false, || {
            ensure_closed()?;
            let active = self.active_id()?;
            if active.as_deref() == Some(ident) { return self.get(ident); }
            let target = self.get(ident)?;
            let (mods, saves) = self.targets(Path::new(&target.mods()), Path::new(&target.saves()))?;
            let incoming = self.bundle(&target)?;
            let standard = target.is_standard();
            let mut manifest = None;
            if !standard {
                let m = read_artifact(&incoming.join("seed"))?.manifest;
                if m["seed_id"].as_str() != Some(&target.seed_id()) { bail!(trf!("La seed rangée appartient à une autre partie.", "The stored seed belongs to another playthrough.")); }
                manifest = Some(m);
            }
            plain_tree(&incoming)?;
            let integrity = pyjson::read(&incoming.join("snapshot.json"))?;
            let bad = integrity.get("version").and_then(|v| v.as_i64()) != Some(1) || !incoming.join("save").is_dir()
                || Some(&hashes_value(&incoming.join("save"))?) != integrity.get("saves")
                || (integrity.get("work").is_some() && Some(&hashes_value(&incoming.join("save-work"))?) != integrity.get("work"));
            if bad { bail!(trf!("Les sauvegardes rangées sont incomplètes ou modifiées. Rétablis la copie précédente avant de changer de partie.", "The stored saves are incomplete or changed. Restore the previous copy before switching playthroughs.")); }
            let mut outgoing = match &active { Some(i) => Some(self.get(i)?), None => None };
            let owned = outgoing.as_ref().filter(|o| !o.is_standard()).map(|o| Path::new(&o.mods()).join(o.mod_name()));
            if mods.exists() && Self::installed_seeds(&mods).iter().any(|p| Some(p) != owned.as_ref()) {
                bail!(trf!("Une seed que la Toolbox ne gère pas est installée ici. Garde-la d'abord comme partie.", "A seed the Toolbox does not manage is installed here. Keep it as a playthrough first."));
            }
            let owns_save = outgoing.as_ref().map(|o| PathBuf::from(o.saves()) == saves).unwrap_or(false);
            let twin = work_twin(&saves);
            if let Some(t) = &twin {
                if !owns_save && t.exists() && dir_nonempty(t) {
                    bail!(trf!("La copie de travail de Longshot pour ce compte (save-work) contient des sauvegardes. Garde d'abord la partie installée, ou choisis un dossier de compte vide.", "Longshot's working copy for this account (save-work) holds saves. Keep the installed game first, or choose an empty account folder."));
                }
            }
            if saves.exists() && dir_nonempty(&saves) && !owns_save {
                bail!(trf!("Ce dossier contient déjà des sauvegardes. Garde d'abord la partie installée, ou choisis un dossier de compte vide.", "This folder already holds saves. Keep the installed game first, or choose an empty account folder."));
            }
            if mods.exists() && !standard {
                let skip = outgoing.as_ref().filter(|o| PathBuf::from(o.mods()) == mods).map(|o| o.mod_name()).unwrap_or_default();
                let conflicts = conflicting_mods(&mods, manifest.as_ref().unwrap(), &skip);
                if !conflicts.is_empty() { bail!(trf!("Mods en conflit : {}", "Conflicting mods: {}", conflicts.join(", "))); }
            }
            let outgoing_missing = outgoing.as_ref().map(|o| !Path::new(&o.mods()).exists()).unwrap_or(false);
            if let Some(out) = outgoing.clone() {
                if outgoing_missing {
                    let mut out = out;
                    if let Some(a) = ap_address { out = out.with("ap_address", a); }
                    let out_saves = PathBuf::from(out.saves());
                    let out_seed = if out.is_standard() { None } else { Some(self.bundle(&out)?.join("seed")) };
                    outgoing = Some(self.snapshot(&out, out_seed.as_deref(), if out_saves.is_dir() { Some(&out_saves) } else { None })?);
                } else {
                    outgoing = self.refresh(ap_address)?;
                }
            }
            let mut repl: Vec<(PathBuf, Option<PathBuf>)> = vec![];
            let mut put = |k: PathBuf, v: Option<PathBuf>, repl: &mut Vec<(PathBuf, Option<PathBuf>)>| {
                if let Some(e) = repl.iter_mut().find(|e| e.0 == k) { e.1 = v; } else { repl.push((k, v)); }
            };
            if let Some(out) = &outgoing {
                if !outgoing_missing && !out.is_standard() { put(Path::new(&out.mods()).join(out.mod_name()), None, &mut repl); }
                if Path::new(&out.saves()).exists() { put(PathBuf::from(out.saves()), None, &mut repl); }
                if let Some(ot) = work_twin(Path::new(&out.saves())) { if ot.exists() { put(ot, None, &mut repl); } }
            }
            if !standard { put(mods.join(target.mod_name()), Some(incoming.join("seed")), &mut repl); }
            put(saves.clone(), Some(incoming.join("save")), &mut repl);
            if let Some(t) = &twin { put(t.clone(), Some(incoming.join(if integrity.get("work").is_some() { "save-work" } else { "save" })), &mut repl); }
            let paths: Vec<PathBuf> = repl.iter().map(|r| r.0.clone()).collect();
            if overlap(&paths) { bail!(trf!("Les dossiers des parties se chevauchent. Choisis des dossiers de sauvegarde et de mods séparés.", "The playthrough folders overlap. Choose separate save and mod folders.")); }
            if !standard && mods.join(target.mod_name()).exists() && Some(mods.join(target.mod_name())) != owned {
                bail!(trf!("Le dossier du mod existe déjà et n'appartient pas à cette partie.", "The mod folder already exists and does not belong to this playthrough."));
            }
            let parked = if !standard { self.park_qol(&mods)? } else { None };
            if let Err(e) = self.install(repl, ident) {
                if parked.is_some() { let _ = self.restore_qol(&mods); }
                return Err(e);
            }
            if standard { self.restore_qol(&mods)?; }
            Ok(target)
        })
    }

    pub fn parked_qol(&self, mods: &Path) -> PathBuf {
        let key = hex::encode(Sha256::digest(crate::paths::casefold(&resolve(mods).to_string_lossy()).as_bytes()));
        self.root.join("parked-mods").join(&key[..12]).join(QOL_FOLDER)
    }

    pub fn park_qol(&self, mods: &Path) -> Result<Option<PathBuf>> {
        let source = mods.join(QOL_FOLDER);
        if !is_qol_install(&source) { return Ok(None); }
        let target = self.parked_qol(mods);
        if target.exists() {
            if !is_qol_install(&target) { bail!(trf!("Dossier inattendu à la place réservée à {QOL_FOLDER} : {}", "Unexpected folder in the place reserved for {QOL_FOLDER}: {}", target.display())); }
            std::fs::remove_dir_all(&target)?;
        }
        std::fs::create_dir_all(target.parent().unwrap())?;
        crate::fsutil::move_path(&source, &target)?;
        Ok(Some(target))
    }

    pub fn restore_qol(&self, mods: &Path) -> Result<Option<PathBuf>> {
        let (source, target) = (self.parked_qol(mods), mods.join(QOL_FOLDER));
        if !is_qol_install(&source) || target.exists() || !mods.is_dir() { return Ok(None); }
        crate::fsutil::move_path(&source, &target)?;
        Ok(Some(target))
    }

    fn install(&self, replacements: Vec<(PathBuf, Option<PathBuf>)>, ident: &str) -> Result<()> {
        let transaction = new_id();
        let mut ops: Vec<Map<String, Value>> = vec![];
        let r = (|| -> Result<()> {
            for (dest, _) in &replacements {
                plain_tree(dest)?;
                std::fs::create_dir_all(dest.parent().unwrap())?;
                let stage = dest.with_file_name(format!(".party-stage-{}", new_id()));
                let backup = dest.with_file_name(format!(".party-backup-{}", new_id()));
                let mut op = Map::new();
                op.insert("destination".into(), Value::from(dest.to_string_lossy().to_string()));
                op.insert("stage".into(), Value::from(stage.to_string_lossy().to_string()));
                op.insert("backup".into(), Value::from(backup.to_string_lossy().to_string()));
                op.insert("had_original".into(), Value::Bool(dest.exists()));
                op.insert("prepared".into(), Value::Bool(false));
                ops.push(op);
            }
            let journal = |ops: &Vec<Map<String, Value>>| -> Result<()> {
                let mut j = Map::new();
                j.insert("id".into(), Value::from(transaction.clone()));
                j.insert("operations".into(), Value::Array(ops.iter().cloned().map(Value::Object).collect()));
                write_json(&self.journal, &Value::Object(j))?;
                Ok(())
            };
            journal(&ops)?;
            for i in 0..ops.len() {
                if let Some(src) = &replacements[i].1 {
                    copy_verified(src, Path::new(ops[i]["stage"].as_str().unwrap()))?;
                    ops[i].insert("prepared".into(), Value::Bool(true));
                    journal(&ops)?;
                }
            }
            ensure_closed()?;
            for op in &ops {
                let (d, s, b) = (PathBuf::from(op["destination"].as_str().unwrap()), PathBuf::from(op["stage"].as_str().unwrap()), PathBuf::from(op["backup"].as_str().unwrap()));
                if op["had_original"].as_bool() == Some(true) { std::fs::rename(&d, &b)?; }
                if s.exists() { std::fs::rename(&s, &d)?; }
            }
            self.write_index(Some(ident), Some(&transaction))?;
            Ok(())
        })();
        if let Err(e) = r {
            if self.journal.exists() { let _ = self.recover(); } else {
                for op in &ops { let s = PathBuf::from(op["stage"].as_str().unwrap()); if s.exists() { let _ = std::fs::remove_dir_all(&s); } }
            }
            return Err(e);
        }
        self.recover()
    }

    pub fn recover(&self) -> Result<()> {
        self.op(true, || {
            if !self.journal.exists() { return Ok(()); }
            ensure_closed()?;
            let journal = pyjson::read(&self.journal)?;
            let committed = self.index()?.get("transaction") == journal.get("id");
            let mut allowed: Vec<PathBuf> = vec![];
            for p in self.list()? {
                allowed.push(PathBuf::from(p.saves()));
                if !p.is_standard() { allowed.push(Path::new(&p.mods()).join(p.mod_name())); }
                if let Some(t) = work_twin(Path::new(&p.saves())) { allowed.push(t); }
            }
            let ops = journal["operations"].as_array().cloned().unwrap_or_default();
            for op in &ops {
                let d = PathBuf::from(op["destination"].as_str().unwrap_or(""));
                if !allowed.contains(&d) { bail!(trf!("La destination de la récupération n'appartient à aucune partie : {}", "The recovery destination belongs to no playthrough: {}", d.display())); }
                for (k, prefix) in [("stage", ".party-stage-"), ("backup", ".party-backup-")] {
                    let p = PathBuf::from(op[k].as_str().unwrap_or(""));
                    let n = name_of(&p);
                    let ok = p.parent() == d.parent() && n.starts_with(prefix) && is_hex32(&n[prefix.len()..]);
                    if !ok { bail!(trf!("Le chemin de récupération n'est pas valide : {}", "The recovery path is not valid: {}", p.display())); }
                    plain_tree(&p)?;
                }
                plain_tree(&d)?;
            }
            for op in ops.iter().rev() {
                let (d, s, b) = (PathBuf::from(op["destination"].as_str().unwrap()), PathBuf::from(op["stage"].as_str().unwrap()), PathBuf::from(op["backup"].as_str().unwrap()));
                if !committed {
                    if b.exists() {
                        if d.exists() { std::fs::remove_dir_all(&d)?; }
                        std::fs::rename(&b, &d)?;
                    } else if op["had_original"].as_bool() == Some(false) && op.get("prepared").and_then(|v| v.as_bool()).unwrap_or(true) && !s.exists() && d.exists() {
                        std::fs::remove_dir_all(&d)?;
                    }
                }
                for t in [&s, &b] { if t.exists() { std::fs::remove_dir_all(t)?; } }
            }
            std::fs::remove_file(&self.journal)?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (tempdir::TempDir, PathBuf, PathBuf, PathBuf) {
        let t = tempdir::TempDir::new("parties").unwrap();
        let port = t.path().join("Longshot/builds/stable/v3.2.0");
        std::fs::create_dir_all(port.join("romfs")).unwrap();
        std::fs::write(port.join("image.bin"), b"x").unwrap();
        let mods = port.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        let user = t.path().join("Longshot/data/user");
        let saves = user.join("save/0123456789abcdef0123456789abcdef");
        std::fs::create_dir_all(saves.join("slot_00")).unwrap();
        std::fs::write(saves.join("slot_00/progress.sav"), b"game A").unwrap();
        std::fs::create_dir_all(user.join("save-work/0123456789abcdef0123456789abcdef/slot_00")).unwrap();
        std::fs::write(user.join("save-work/0123456789abcdef0123456789abcdef/slot_00/progress.sav"), b"game A").unwrap();
        let lib = t.path().join("Parties");
        (t, mods, saves, lib)
    }
    #[test]
    fn a_copied_folder_leaves_the_first_one_alone() {
        let t = tempdir::TempDir::new("copied").unwrap();
        let account = "profiles/default/saves/save/0123456789abcdef0123456789abcdef";
        let make = |root: &Path, text: &[u8]| {
            let home = root.join("Longshot/Longshot/data");
            std::fs::create_dir_all(home.join("profiles/default/mods")).unwrap();
            std::fs::create_dir_all(home.join("profiles/default/settings")).unwrap();
            std::fs::write(home.join("profiles/default/settings/settings.toml"), "").unwrap();
            std::fs::write(home.join("profiles/default/profile.json"), r#"{"v":1}"#).unwrap();
            std::fs::create_dir_all(home.join(account).join("slot_00")).unwrap();
            std::fs::write(home.join(account).join("slot_00/progress.sav"), text).unwrap();
            home
        };
        let (a, b) = (t.path().join("a"), t.path().join("b"));
        let first = make(&a, b"real");
        let lib = PartyLibrary::open(Some(&a.join("Parties"))).unwrap();
        lib.create_standard("Solo", &first.join("profiles/default/mods"), &first.join(account), true).unwrap();
        let other = lib.create_standard("Autre", &first.join("profiles/default/mods"), &first.join(account), false).unwrap();
        // The folder it was made for: nothing to follow.
        assert_eq!(lib.follow_copy(&first).unwrap(), 0);
        copy_verified(&a, &b).unwrap();
        let second = b.join("Longshot/Longshot/data");
        let copy = PartyLibrary::open(Some(&b.join("Parties"))).unwrap();
        assert_eq!(copy.follow_copy(&second).unwrap(), 2);
        assert_eq!(copy.follow_copy(&second).unwrap(), 0);
        copy.activate(&other.id(), None).unwrap();
        assert_eq!(std::fs::read(first.join(account).join("slot_00/progress.sav")).unwrap(), b"real");
        assert!(!second.join(account).join("slot_00").exists());
        // A game really played in another Longshot, with an empty one beside the Toolbox: nothing changes.
        let third = make(&t.path().join("c"), b"");
        std::fs::remove_dir_all(third.join(account).join("slot_00")).unwrap();
        assert_eq!(lib.follow_copy(&third).unwrap(), 0);
    }
    #[test]
    fn standard_switch() {
        let (_t, mods, saves, root) = setup();
        let qol = mods.join("OoT_QoL");
        std::fs::create_dir_all(&qol).unwrap();
        std::fs::write(qol.join("manifest.json"), r#"{"kind":"qol","title_id":"0400486024DEC000"}"#).unwrap();
        let lib = PartyLibrary::open(Some(&root)).unwrap();
        let a = lib.create_standard("Game A", &mods, &saves, true).unwrap();
        assert_eq!(lib.active_id().unwrap(), Some(a.id()));
        let b = lib.create_standard("Game B", &mods, &saves, false).unwrap();
        assert!(lib.create_standard("game b", &mods, &saves, false).is_err());
        lib.activate(&b.id(), None).unwrap();
        assert!(!saves.join("slot_00/progress.sav").exists());
        std::fs::create_dir_all(saves.join("slot_01")).unwrap();
        std::fs::write(saves.join("slot_01/progress.sav"), b"game B").unwrap();
        lib.activate(&a.id(), None).unwrap();
        assert_eq!(std::fs::read(saves.join("slot_00/progress.sav")).unwrap(), b"game A");
        assert!(!saves.join("slot_01").exists());
        lib.activate(&b.id(), None).unwrap();
        assert_eq!(std::fs::read(saves.join("slot_01/progress.sav")).unwrap(), b"game B");
        assert!(qol.exists());
        // The pages read the library again only when it says it changed.
        let before = lib.changes();
        lib.list().unwrap();
        assert_eq!(lib.changes(), before);
        lib.delete(&a.id()).unwrap();
        assert!(lib.changes() > before);
        let d = settled(&Arc::new(lib));
        assert_eq!(d.1.len(), 1);
        d.0.restore_deleted(&d.1[0].key).unwrap();
        assert_eq!(d.0.list().unwrap().len(), 2);
    }
    /// The trash once its reading thread is done.
    fn settled(lib: &Arc<PartyLibrary>) -> (Arc<PartyLibrary>, Vec<DeletedGame>) {
        for _ in 0..500 {
            let (found, waiting) = lib.deleted_cached(|| {});
            if waiting == 0 { return (lib.clone(), found); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the trash is never read to the end");
    }
    #[test]
    fn trash_is_read_once_and_follows_the_disk() {
        let (_t, mods, saves, root) = setup();
        let lib = Arc::new(PartyLibrary::open(Some(&root)).unwrap());
        lib.create_standard("Kept", &mods, &saves, true).unwrap();
        let ids: Vec<String> = ["One", "Two"].iter().map(|n| lib.create_standard(n, &mods, &saves, false).unwrap().id()).collect();
        assert!(settled(&lib).1.is_empty());
        std::fs::write(root.join(&ids[0]).join("big"), vec![0u8; 5000]).unwrap();
        for id in &ids { lib.delete(id).unwrap(); }
        let d = settled(&lib).1;
        assert_eq!(d.len(), 2);
        let one = d.iter().find(|e| e.party.as_ref().unwrap().name() == "One").unwrap();
        let on_disk: u64 = crate::fsutil::walk_files(&root.join(".deleted").join(&one.key)).iter().map(|f| std::fs::metadata(f).unwrap().len()).sum();
        assert!(one.size == on_disk && on_disk > 5000 && one.deleted.is_some());
        // Read once: a later call answers from memory.
        std::fs::write(root.join(".deleted").join(&one.key).join("late"), vec![0u8; 9000]).unwrap();
        assert_eq!(settled(&lib).1.iter().find(|e| e.key == one.key).unwrap().size, on_disk);
        // Restored, deleted again, erased: the list follows at once.
        lib.restore_deleted(&one.key).unwrap();
        assert_eq!(lib.deleted_cached(|| {}).0.len(), 1);
        lib.delete(&ids[0]).unwrap();
        let again = settled(&lib).1;
        assert_eq!(again.len(), 2);
        assert!(again.iter().any(|e| e.key.starts_with(&ids[0]) && e.size > on_disk));
        for e in &again { lib.purge_deleted(&e.key).unwrap(); }
        assert!(settled(&lib).1.is_empty());
    }
}
