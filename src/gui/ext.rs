//! Page dispatch and the state shared by the pages (seed, tracker, game process...).
use crate::i18n;
use super::app::{App, Page};
use serde_json::Value;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Ext {
    pub party_job_paused: bool,
    pub artifact: Option<PathBuf>,
    pub artifact_manifest: Option<Value>,
    pub seed_name: String,
    pub ap_address: String,
    pub shelf: super::shelf::ShelfReader,
    pub mods_rows: Vec<crate::mods_overview::ModRow>,
    pub mods_active_text: String,
    pub qol_where: &'static str,
    pub qol_allowed: (bool, String),
    pub home_save: Option<(Option<std::path::PathBuf>, Option<String>, std::time::Instant)>,
    pub game_running: bool,
    pub game_checked: Option<Instant>,
    pub seed_preset: usize,
    pub seed_text: String,
    pub ap_server: String,
    pub ap_slot: String,
    /// The name of the last files was put in the empty name field once.
    pub ap_named: bool,
    pub ap_password: String,
    pub ap_player: String,
    pub ap_chat: String,
    pub ap_hint: super::hint_box::HintBox,
    pub ap_client: Option<crate::archipelago::client::ArchipelagoClient>,
    pub ap_error: i18n::Words,
    pub away: super::away::Away,
    /// seed_id of the seed the client was started for.
    pub ap_seed: String,
    /// « Détacher la carte »: the map in its own window.
    pub map_window: bool,
    /// Home: the card that comes back.
    pub home_card: super::style::LoopCard,
    /// Tracker: play a sound when checks open.
    pub sound: Option<bool>,
    /// Map pictures loaded as textures.
    pub map_textures: std::collections::HashMap<PathBuf, egui::TextureHandle>,
    /// The part of each map picture that is drawn, as fractions: [left, top, right, bottom].
    pub map_drawn: std::collections::HashMap<std::path::PathBuf, [f64; 4]>,
    /// The same pictures, smaller, for the map of all Hyrule.
    pub map_thumbs: super::atlas::Thumbs,
    /// Game session under way: (start, checks done at the start).
    pub session: Option<(Instant, usize)>,
    pub progress_seen: Option<(String, usize, usize)>,
    /// Nouvelle seed: option values being edited, solo (0) or Archipelago (1), category shown.
    pub seed_values: Option<serde_json::Map<String, Value>>,
    pub seed_mode: usize,
    /// Longshot's launcher beside the Toolbox while it has never been opened.
    pub first_launcher: Option<std::path::PathBuf>,
    /// Last answer of the thread that looks for the game among the processes.
    game_seen: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub play_events: std::sync::Arc<parking_lot::Mutex<Vec<crate::longshot4::PlayEvent>>>,
    pub launching: Option<Instant>,
    pub ap_tab: usize,
    pub prefs: super::prefs::Prefs,
    pub ap_balance: i64,
    pub ap_balance_set: bool,
    /// DeathLink of the next Archipelago game, as written in its YAML.
    pub ap_death_link: bool,
    /// Archipelago lists of the Nouvelle seed page (YAML key -> one entry per line).
    pub seed_ap_lists: std::collections::BTreeMap<String, String>,
    pub seed_cat: usize,
    pub seed_extras: Option<crate::randomizer::new_seed::Extras>,
    /// The sword scene over the window while a seed is made.
    pub forge: Option<super::forge::Forge>,
    /// The mountain smith: another game chosen, or the Archipelago files made.
    pub smith: Option<super::smith::Smith>,
    pub updates: crate::updates::Checker,
}

/// Progress of the active party, kept in the state for the cards and the last session.
fn follow_progress(app: &mut App) {
    let Some(v) = app.tracker.as_ref().map(|t| t.snapshot()).filter(|v| v.ready) else { return };
    let id = app.party_context.as_ref().map(|p| p.id()).unwrap_or_else(|| "standard".into());
    let (done, total) = (v.done(), v.rows.len());
    if app.ext.progress_seen.as_ref() != Some(&(id.clone(), done, total)) {
        app.ext.progress_seen = Some((id.clone(), done, total));
        app.write_state(&format!("progress_{id}"), serde_json::json!([done, total]));
    }
    match (app.ext.game_running, app.ext.session) {
        (true, None) => app.ext.session = Some((Instant::now(), done)),
        (false, Some((start, at))) => {
            app.ext.session = None;
            let secs = start.elapsed().as_secs();
            if secs > 60 { app.write_state("last_session", serde_json::json!({"party": id, "checks": done.saturating_sub(at), "secs": secs})); }
        }
        _ => {}
    }
}

/// (done, total) last seen for a party.
pub fn party_progress(app: &App, id: &str) -> Option<(usize, usize)> {
    let v = app.state.get(&format!("progress_{id}"))?.as_array()?;
    Some((v.first()?.as_u64()? as usize, v.get(1)?.as_u64()? as usize))
}

/// « Dernière session : 12 checks en 1 h 20 », or the session under way.
pub fn session_text(app: &App) -> Option<String> {
    let dur = |s: u64| if s >= 3600 { format!("{} h {:02}", s / 3600, (s % 3600) / 60) } else { format!("{} min", (s / 60).max(1)) };
    let checks = |n: u64| format!("{n} check{}", i18n::s(n as usize));
    if let (Some((start, at)), Some(v)) = (app.ext.session, app.tracker.as_ref().map(|t| t.snapshot())) {
        return Some(trf!("Session en cours : {} en {}", "Current session: {} in {}", checks(v.done().saturating_sub(at) as u64), dur(start.elapsed().as_secs())));
    }
    let l = app.state.get("last_session")?;
    let id = app.party_context.as_ref().map(|p| p.id()).unwrap_or_else(|| "standard".into());
    if l["party"].as_str() != Some(id.as_str()) { return None; }
    Some(trf!("Dernière session : {} en {}", "Last session: {} in {}", checks(l["checks"].as_u64()?), dur(l["secs"].as_u64()?)))
}

pub fn has_seed(app: &App) -> bool { app.ext.artifact.is_some() }

pub fn page_scrolls(page: Page) -> bool { !matches!(page, Page::Tracker | Page::Home) }

pub fn page_ui(app: &mut App, ui: &mut egui::Ui, page: Page) {
    match page {
        Page::Home => super::home::ui(app, ui),
        Page::Saves => super::saves::ui(app, ui),
        Page::Tracker => super::tracker::ui(app, ui),
        Page::NewSeed => super::newseed::ui(app, ui),
        Page::Archipelago => super::archipelago::ui(app, ui),
        Page::Mods => super::mods::ui(app, ui),
        Page::Setup => super::setup::ui(app, ui),
        Page::Help => super::help::ui(app, ui),
    }
}

pub fn page_opened(app: &mut App, page: Page) {
    if page == Page::Mods { super::mods::refresh(app); }
}

pub fn started(app: &mut App) {
    super::ext_updates::started(app);
    let notice = super::saves::reconcile_longshot_installation(app);
    if super::saves::restore_party(app) {
        if !notice.is_empty() { app.status = notice; }
        return;
    }
    if !notice.is_empty() { app.notify(notice); }
}

pub fn tick(app: &mut App) {
    use std::sync::atomic::Ordering::Relaxed;
    let first = app.ext.game_checked.is_none();
    if app.ext.game_checked.map(|t| t.elapsed() > Duration::from_secs(3)).unwrap_or(true) {
        app.ext.game_checked = Some(Instant::now());
        // Listing the processes takes a while: only the first time is waited for.
        let look = || crate::randomizer::save_patch::running_game().is_some();
        if first { app.ext.game_seen.store(look(), Relaxed); } else {
            let (seen, ctx) = (app.ext.game_seen.clone(), app.ctx.clone());
            std::thread::spawn(move || { let now = look(); if seen.swap(now, Relaxed) != now { ctx.request_repaint(); } });
        }
        app.ext.first_launcher = if app.longshot.is_none() { crate::longshot4::launcher_beside(&crate::paths::app_dir()) } else { None };
        if app.longshot.as_ref().map(|l| l.version.is_empty()).unwrap_or(true) || app.nup.is_empty() { app.look_again(); }
        app.ctx.request_repaint_after(Duration::from_secs(3));
    }
    app.ext.game_running = app.ext.game_seen.load(Relaxed);
    super::tracker::ensure_service(app);
    super::tracker::drain_events(app);
    follow_progress(app);
    super::prefs::tick(app);
    super::archipelago::tick(app);
}

pub fn closing(_app: &mut App) {}

/// (kind, name) of the current adventure.
pub fn adventure(app: &App) -> (String, String) {
    if let Some(p) = &app.party_context {
        let kind = super::saves::game_type(Some(p), app.ext.artifact_manifest.as_ref());
        return (super::saves::kind_fr(kind).into(), p.name());
    }
    if app.ext.artifact.is_some() { return ("Randomizer".into(), app.ext.seed_name.clone()); }
    (tr!("Partie standard", "Standard playthrough").into(), tr!("Hyrule t'attend", "Hyrule awaits").into())
}
