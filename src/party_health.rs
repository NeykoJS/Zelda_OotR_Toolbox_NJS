//! Seed/party health diagnostics and non-destructive preflight checks for mods/ operations.
use crate::parties::PartyLibrary;
use crate::randomizer::artifact::read_artifact;
use std::path::Path;

pub struct Preflight { pub ok: bool, pub errors: Vec<String>, pub warnings: Vec<String>, pub free_bytes: Option<u64>, pub summary: String }

pub fn free_space(dir: &Path) -> std::io::Result<u64> { fs2::available_space(dir) }

pub fn preflight_mods_operation(target: &Path, source_paths: &[&Path], allow_missing_parents: bool) -> Preflight {
    let (required, min_err) = (256u64 << 20, 32u64 << 20);
    let (mut warnings, mut errors) = (vec![], vec![]);
    let mut free = None;
    let mut check = if target.exists() { target.to_path_buf() } else { target.parent().unwrap_or(target).to_path_buf() };
    if allow_missing_parents && !check.exists() {
        let mut p = check.clone();
        while p.parent().is_some() && !p.exists() { p = p.parent().unwrap().to_path_buf(); }
        if p.exists() { check = p; }
    }
    if !check.exists() {
        errors.push(format!("Target directory does not exist: {}", target.display()));
    } else {
        match free_space(&check) {
            Ok(f) => {
                free = Some(f);
                if f < min_err { errors.push(format!("Critically low disk space ({} MB free) at {}", f >> 20, check.display())); }
                else if f < required { warnings.push(format!("Low disk space ({} MB free; recommended {} MB)", f >> 20, required >> 20)); }
            }
            Err(e) => warnings.push(format!("Unable to check disk space: {e}")),
        }
        if target.is_dir() {
            let probe = target.join(format!(".oot-preflight-{}.tmp", uuid::Uuid::new_v4().simple()));
            match std::fs::write(&probe, b"ok") {
                Ok(_) => { let _ = std::fs::remove_file(&probe); }
                Err(e) => errors.push(format!("Mods directory is not writable: {e}")),
            }
        }
    }
    for src in source_paths {
        if !src.exists() { errors.push(format!("Missing source archive or folder: {}", src.display())); }
        else if std::fs::metadata(src).is_err() { errors.push(format!("Unreadable source archive or folder: {}", src.display())); }
    }
    let ok = errors.is_empty();
    let summary = format!("Preflight {} for {} (errors={}, warnings={}{})", if ok { "OK" } else { "FAILED" }, target.display(), errors.len(), warnings.len(),
        free.map(|f| format!(", free_mb={}", f >> 20)).unwrap_or_default());
    Preflight { ok, errors, warnings, free_bytes: free, summary }
}

pub struct HealthCheck { pub level: &'static str, pub code: &'static str, pub message: String }
pub struct Health { pub ok: bool, pub name: String, pub active: bool, pub checks: Vec<HealthCheck> }

fn count_sav(dir: &Path) -> usize { crate::fsutil::walk_files(dir).iter().filter(|p| p.extension().map(|e| e == "sav").unwrap_or(false)).count() }

pub fn check_party_health(library: &PartyLibrary, ident: &str) -> Health {
    let mut checks = vec![];
    let mut add = |level, code, message: String| checks.push(HealthCheck { level, code, message });
    let party = match library.get(ident) {
        Ok(p) => p,
        Err(e) => { add("error", "party_meta", format!("Cannot load party metadata: {e}")); return Health { ok: false, name: String::new(), active: false, checks }; }
    };
    let active = library.active_id().ok().flatten().as_deref() == Some(ident);
    let standard = party.is_standard();
    let bundle = library.bundle(&party).ok();
    let seed_dir = bundle.as_ref().map(|b| b.join("seed"));
    if standard { add("ok", "standard", "Standard game: no randomizer seed, only its saves are kept.".into()); }
    else if !seed_dir.as_ref().map(|s| s.is_dir()).unwrap_or(false) { add("error", "seed_missing", "Party seed snapshot folder is missing.".into()); }
    else {
        let sd = seed_dir.clone().unwrap();
        match read_artifact(&sd) {
            Ok(a) => {
                if a.manifest.get("seed_id").and_then(|v| v.as_str()) != Some(party.seed_id().as_str()) { add("error", "seed_mismatch", "Snapshot manifest seed_id does not match party.json.".into()); }
                else { add("ok", "manifest", format!("Manifest verified ({}).", party.seed_id().chars().take(12).collect::<String>())); }
            }
            Err(e) => add("error", "manifest_invalid", format!("Invalid seed manifest: {e}")),
        }
        if sd.join("tracking.json").is_file() { add("ok", "tracking_file", "tracking.json present.".into()); }
        else if sd.join("checks.json").is_file() { add("ok", "checks_file", "checks.json present.".into()); }
        else { add("warn", "checks_missing", "tracking.json / checks.json missing from seed snapshot.".into()); }
    }
    let mods_s = party.mods(); let mods = Path::new(&mods_s);
    if !mods.is_dir() { add("warn", "mods_missing", format!("Target mods folder not found: {}", mods.display())); }
    else {
        add("ok", "mods_dir", "Target mods folder available.".into());
        if active && standard {
            if crate::fsutil::children(mods).iter().any(|p| crate::fsutil::name_of(p).starts_with("OoT_Randomizer_")) {
                add("warn", "standard_modded", "A randomizer seed is in mods/ while the standard game is active.".into());
            }
        } else if active {
            if mods.join("Merged_Zelda_Rando").is_dir() { add("ok", "live_merged", "Merged_Zelda_Rando is active in mods/.".into()); }
            else if mods.join(&party.mod_name()).is_dir() { add("ok", "live_seed", "Raw seed folder is active in mods/.".into()); }
            else { add("warn", "live_missing", "Neither Merged_Zelda_Rando nor raw seed folder is in mods/.".into()); }
        }
    }
    let saves_s = party.saves();
    use crate::path_safety::*;
    for (p, l, h) in [(mods, "Mods folder", SEED_ROMFS_HEADROOM), (Path::new(&saves_s), "Save folder", SAVE_ACCOUNT_HEADROOM)] {
        if let Err(e) = validate_path_headroom(p, h, l, true) { add("warn", "path_length", e.to_string()); }
    }
    let live = Path::new(&saves_s);
    let snap = bundle.map(|b| b.join("save"));
    if active {
        if !live.is_dir() { add("warn", "saves_missing", format!("Active save folder not found: {}", live.display())); }
        else {
            let n = count_sav(live);
            if n > 0 { add("ok", "saves_present", format!("Found {n} live save file(s).")); }
            else if snap.as_ref().map(|s| s.is_dir() && count_sav(s) > 0).unwrap_or(false) { add("warn", "saves_snapshot_only", "Live save folder is empty (snapshot backup still has saves).".into()); }
            else { add("ok", "saves_empty", "Live save folder exists (no .sav written yet).".into()); }
        }
    } else {
        match snap.filter(|s| s.is_dir()) {
            None => add("warn", "saves_missing", "Party snapshot save folder missing.".into()),
            Some(s) => { let n = count_sav(&s); if n > 0 { add("ok", "saves_present", format!("Found {n} archived save file(s).")); } else { add("ok", "saves_empty", "Archived save folder exists (not started yet).".into()); } }
        }
    }
    let ok = !checks.iter().any(|c| c.level == "error");
    Health { ok, name: party.name(), active, checks }
}
