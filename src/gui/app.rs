//! The window: « Forêt vivante » frame (top pill navigation, fireflies), pages, background jobs,
//! notices, dialogs and toasts. Texts: see `i18n`.
use crate::i18n;
use super::style::{self as st, Btn};
use crate::parties::{Party, PartyLibrary};
use crate::pyjson;
use egui::{Align2, RichText, Vec2};
use serde_json::{Map, Value};
use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page { Home, Saves, Tracker, NewSeed, Archipelago, Mods, Setup, Help }

impl Page {
    pub fn key(self) -> &'static str {
        match self { Page::Home => "home", Page::Saves => "parties", Page::Tracker => "tracker", Page::NewSeed => "newseed",
            Page::Archipelago => "multiworld", Page::Mods => "mods", Page::Setup => "setup", Page::Help => "help" }
    }
    pub fn nav(self) -> &'static str {
        match self { Page::Home => tr!("Accueil", "Home"), Page::Saves => tr!("Parties", "Playthroughs"), Page::Tracker => "Tracker", Page::NewSeed => tr!("Nouvelle seed", "New seed"),
            Page::Archipelago => "Archipelago", Page::Mods => "Mods", Page::Setup => tr!("Configuration", "Setup"), Page::Help => tr!("Aide", "Help") }
    }
    pub const ALL: [Page; 8] = [Page::Home, Page::Setup, Page::Saves, Page::Mods, Page::Tracker, Page::NewSeed, Page::Archipelago, Page::Help];
}

#[derive(Clone, Copy, PartialEq)]
pub enum NoticeKind { Error, Warn, Info }

pub type Action = Box<dyn FnOnce(&mut App)>;

pub struct Notice { pub kind: NoticeKind, pub title: String, pub text: String, pub actions: Vec<(String, Option<Action>)> }

pub enum Dialog {
    Prompt { title: String, text: String, value: String, on_ok: Option<Box<dyn FnOnce(&mut App, String)>> },
    Confirm { title: String, text: String, ok: String, on_ok: Option<Action> },
    Info { title: String, body: String, warn: bool },
    ChooseChannel { channels: Vec<crate::pc_port::Channel>, selected: usize, on_ok: Option<Box<dyn FnOnce(&mut App, PathBuf)>> },
}

/// Progress reporter handed to background jobs.
#[derive(Clone)]
pub struct Progress(mpsc::Sender<String>, egui::Context);
impl Progress {
    pub fn report(&self, text: &str) { let _ = self.0.send(text.to_string()); self.1.request_repaint(); }
}

type JobResult = anyhow::Result<Box<dyn Any + Send>>;
pub struct Job {
    pub progress: mpsc::Receiver<String>,
    pub result: mpsc::Receiver<JobResult>,
    pub done: Option<Box<dyn FnOnce(&mut App, Box<dyn Any + Send>)>>,
}

pub struct App {
    pub ctx: egui::Context,
    pub state: Map<String, Value>,
    pub page: Page,
    pub nup: String,
    pub mods: String,
    pub save_path: String,
    pub auto_save: bool,
    pub extra_emulators: String,
    pub parties_enabled: bool,
    pub library: Option<Arc<PartyLibrary>>,
    pub library_error: String,
    pub party_context: Option<Party>,
    pub party_search: String,
    pub party_name: String,
    pub notices: Vec<Notice>,
    pub toast: Option<(String, Instant, Option<(String, Page)>)>,
    pub dialog: Option<Dialog>,
    pub job: Option<Job>,
    pub status: String,
    pub qol_options: [(&'static str, bool); 3],
    pub ext: super::ext::Ext,
    pub longshot: Option<crate::longshot4::Install>,
    pub tracker: Option<super::tracker::Service>,
    pub tracker_page: super::tracker::PageState,
    pub show_trash: bool,
    pub faq_open: Option<usize>,
    pub page_opened_at: f64,
    /// Last size of the window when it is neither full screen nor minimized.
    window_size: Option<Vec2>,
    /// The last choice could not be saved, and the player was told.
    state_unsaved: bool,
    started: bool,
}

pub fn read_app_state() -> Map<String, Value> {
    match pyjson::read(&crate::paths::state_dir().join("gui_state.json")) { Ok(Value::Object(m)) => m, _ => Map::new() }
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> App {
        let state = read_app_state();
        i18n::choose(state.get("language").and_then(|v| v.as_str()));
        st::install_fonts(&cc.egui_ctx);
        st::apply(&cc.egui_ctx);
        let mut longshot = crate::longshot4::discover(&crate::paths::app_dir());
        let mut saved_mods = state.get("mods_dir").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !saved_mods.is_empty() && !(Path::new(&saved_mods).is_dir() && crate::paths::in_trial(Path::new(&saved_mods)).is_ok()) { saved_mods.clear(); }
        let mut nup = state.get("game_file").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !nup.is_empty() && !Path::new(&nup).is_file() { nup.clear(); }
        if let Some(ls) = &longshot {
            // Longshot 4: the profile's mods folder and the game file the launcher uses.
            if saved_mods.is_empty() { saved_mods = ls.mods_dir().to_string_lossy().to_string(); }
            if nup.is_empty() { if let Some(n) = &ls.nup { nup = n.to_string_lossy().to_string(); } }
        }
        let (beside_nup, beside_mods) = if nup.is_empty() || saved_mods.is_empty() { crate::pc_port::beside_paths(&crate::paths::app_dir()) } else { (None, None) };
        if nup.is_empty() { nup = beside_nup.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(); }
        let mods = if !saved_mods.is_empty() { saved_mods } else { beside_mods.map(|p| p.to_string_lossy().to_string()).unwrap_or_default() };
        if let Some(ls) = &mut longshot { if ls.nup.is_none() && !nup.is_empty() { ls.nup = Some(PathBuf::from(&nup)); } }
        let auto_save = state.get("auto_save").and_then(|v| v.as_bool()).unwrap_or(true);
        let save_path = if !auto_save { state.get("save_path").and_then(|v| v.as_str()).unwrap_or("").to_string() } else { String::new() };
        let extra = state.get("extra_emulators").and_then(|v| v.as_str()).unwrap_or("").to_string();
        crate::system::set_extra_emulators(&extra);
        let mut app = App {
            ctx: cc.egui_ctx.clone(), page: Page::Home,
            nup, mods, save_path, auto_save, extra_emulators: extra,
            parties_enabled: state.get("parties_enabled").and_then(|v| v.as_bool()) != Some(false),
            library: None, library_error: String::new(), party_context: None, party_search: String::new(), party_name: String::new(),
            notices: vec![], toast: None, dialog: None, job: None, status: String::new(),
            qol_options: [("intro_skip", true), ("fast_chests", true), ("tracking_markers", true)],
            ext: Default::default(), longshot, tracker: None, tracker_page: Default::default(), show_trash: false, faq_open: Some(0),
            page_opened_at: 0.0, window_size: None, state, state_unsaved: false, started: false,
        };
        super::tracker::ensure_catalogue();
        app.write_state("game_file", Value::from(app.nup.clone()));
        app.write_state("mods_dir", Value::from(app.mods.clone()));
        app.follow_profile();
        if app.parties_enabled { app.open_library(); }
        // Developer aid: open on a page (OOT_TOOLBOX_PAGE=tracker…) for screenshots.
        if let Ok(k) = std::env::var("OOT_TOOLBOX_PAGE") { if let Some(p) = Page::ALL.iter().find(|p| p.key() == k) { app.page = *p; } }
        if let Ok(z) = std::env::var("OOT_TOOLBOX_ZONE") { app.tracker_page.zone_pick = Some(z); }
        if let Ok(i) = std::env::var("OOT_TOOLBOX_PRESET") { app.ext.seed_preset = i.parse().unwrap_or(0).min(5); }
        // The name of the next seed: the settings code and this name give the same seed again (trials).
        if let Ok(s) = std::env::var("OOT_TOOLBOX_SEEDNAME") { app.ext.seed_text = s; }
        if let Ok(i) = std::env::var("OOT_TOOLBOX_SEEDMODE") { app.ext.seed_mode = i.parse().unwrap_or(0).min(1); }
        if let Ok(i) = std::env::var("OOT_TOOLBOX_SEEDCAT") { app.ext.seed_cat = i.parse().unwrap_or(0).min(8); }
        if let Some(s) = std::env::var("OOT_TOOLBOX_FORGE").ok().and_then(|s| s.parse().ok()) { super::forge::rehearse(&mut app, s); }
        if let Ok(s) = std::env::var("OOT_TOOLBOX_SMITH") { super::smith::rehearse(&mut app, &s); }
        if let Ok(d) = std::env::var("OOT_TOOLBOX_SEED") {
            let dir = std::path::PathBuf::from(d);
            app.ext.artifact_manifest = Some(crate::randomizer::artifact::manifest_of(&dir));
            app.ext.seed_name = "test".into();
            app.ext.artifact = Some(dir);
        }
        app
    }

    pub fn pref(&self, key: &str, default: bool) -> bool { self.state.get(key).and_then(|v| v.as_bool()).unwrap_or(default) }

    /// Keeps a choice, and says so on screen when it cannot be saved. False: it was not.
    pub fn write_state(&mut self, key: &str, value: Value) -> bool {
        self.state.insert(key.to_string(), value);
        let dir = crate::paths::state_dir();
        let _ = std::fs::create_dir_all(&dir);
        let saved = crate::paths::write_ours(&dir.join("gui_state.json"), &pyjson::pretty(&Value::Object(self.state.clone())));
        // Once for a run of failures: some of these are written without the player asking.
        let first = saved.is_err() && !std::mem::replace(&mut self.state_unsaved, saved.is_err());
        if let (true, Err(e)) = (first, &saved) { self.error(trf!("Tes réglages n'ont pas pu être enregistrés dans {} : {e}", "Your settings could not be saved in {}: {e}", dir.join("gui_state.json").display())); }
        if saved.is_ok() { self.state_unsaved = false; }
        saved.is_ok()
    }

    /// The language chosen in Configuration, at once: what keeps texts of its own is made again.
    pub fn set_language(&mut self, english: bool) {
        if english == i18n::en() { return; }
        self.write_state("language", Value::from(if english { "en" } else { "fr" }));
        i18n::set_english(english);
        self.notices.clear();
        self.status.clear();
        self.toast = None;
        super::mods::refresh(self);
    }

    pub fn open_library(&mut self) {
        self.library = None;
        self.library_error.clear();
        let opened = PartyLibrary::open(None).and_then(|l| {
            // A portable folder copied as a whole: its games follow its own Longshot, not the one they were copied from.
            if let Some(home) = crate::longshot4::portable_home(&crate::paths::app_dir()) { l.follow_copy(&home)?; }
            Ok(l)
        });
        match opened { Ok(l) => self.library = Some(Arc::new(l)), Err(e) => self.library_error = e.to_string() }
    }

    pub fn active_library(&self) -> Option<Arc<PartyLibrary>> { if self.parties_enabled { self.library.clone() } else { None } }

    // ------------------------------------------------------------ feedback
    pub fn notify(&mut self, text: impl Into<String>) { self.toast = Some((text.into(), Instant::now(), None)); }
    pub fn notify_action(&mut self, text: impl Into<String>, label: &str, page: Page) { self.toast = Some((text.into(), Instant::now(), Some((label.into(), page)))); }
    pub fn show_notice(&mut self, kind: NoticeKind, title: impl Into<String>, text: impl Into<String>, actions: Vec<(String, Option<Action>)>) {
        self.notices = vec![Notice { kind, title: title.into(), text: text.into(), actions }];
    }
    pub fn clear_notices(&mut self) { self.notices.clear(); }
    pub fn error(&mut self, e: impl std::fmt::Display) {
        let text = e.to_string();
        self.show_notice(NoticeKind::Error, tr!("Quelque chose n'a pas marché", "Something went wrong"), text, vec![]);
    }

    pub fn busy(&self) -> bool { self.job.is_some() }

    /// Run `work` on a background thread; `done` gets its result on the interface thread.
    pub fn run_job<T: Send + 'static>(&mut self, work: impl FnOnce(&Progress) -> anyhow::Result<T> + Send + 'static,
                                      done: impl FnOnce(&mut App, T) + 'static) {
        if self.job.is_some() { self.notify(tr!("Une opération est déjà en cours.", "Something is already running.")); return; }
        let (ptx, prx) = mpsc::channel();
        let (rtx, rrx) = mpsc::channel();
        let progress = Progress(ptx, self.ctx.clone());
        let ctx = self.ctx.clone();
        // Big stack: seed generation walks deep structures (the solver, event flows).
        let _ = std::thread::Builder::new().stack_size(256 << 20).spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&progress)));
            let r: JobResult = match r {
                Ok(Ok(v)) => Ok(Box::new(v) as Box<dyn Any + Send>),
                Ok(Err(e)) => Err(e),
                Err(p) => Err(anyhow::anyhow!(trf!("Erreur interne : {}", "Internal error: {}", p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()))),
            };
            let _ = rtx.send(r);
            ctx.request_repaint();
        });
        self.job = Some(Job { progress: prx, result: rrx, done: Some(Box::new(move |app, any| {
            match any.downcast::<T>() { Ok(v) => done(app, *v), Err(_) => app.error(tr!("Erreur interne : résultat inattendu", "Internal error: unexpected result")) }
        })) });
        self.status = tr!("Un instant…", "One moment…").into();
    }

    fn poll_job(&mut self) {
        let Some(job) = &mut self.job else { return };
        while let Ok(p) = job.progress.try_recv() { if let Some(f) = &mut self.ext.forge { f.step(&p); } if let Some(f) = &mut self.ext.smith { f.step(&p); } self.status = p; }
        match job.result.try_recv() {
            Ok(r) => {
                let done = self.job.take().unwrap().done;
                self.status.clear();
                match r {
                    Ok(v) => if let Some(d) = done { d(self, v) },
                    Err(e) => { if let Some(f) = &mut self.ext.forge { f.failed(); } if let Some(f) = &mut self.ext.smith { f.failed(); } crate::paths::write_error_log(&format!("{e:?}")); self.ext.party_job_paused = false; self.error(e) }
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(_) => { if let Some(f) = &mut self.ext.forge { f.failed(); } if let Some(f) = &mut self.ext.smith { f.failed(); } self.job = None; }
        }
    }

    // ------------------------------------------------------------ paths
    pub fn hookshot_root(&self) -> Option<PathBuf> {
        let m = Path::new(&self.mods);
        if !self.mods.is_empty() && crate::fsutil::name_of(m).to_lowercase() == "mods" { m.parent().map(PathBuf::from) } else { None }
    }

    pub fn set_mods(&mut self, value: String) {
        if value != self.mods {
            self.mods = value.clone();
            self.write_state("mods_dir", Value::from(value));
        }
        self.follow_profile();
    }

    /// Longshot's profile is the one of the open game's mods folder, not the last one played in the launcher.
    fn follow_profile(&mut self) {
        let Some(now) = self.longshot.as_ref().map(|l| l.profile_dir.clone()) else { return };
        let Some(mut ls) = crate::longshot4::install_for_mods(Path::new(&self.mods)) else { return };
        if crate::paths::same_path(&now, &ls.profile_dir) || crate::paths::in_trial(&ls.profile_dir).is_err() { return; }
        if ls.nup.is_none() && !self.nup.is_empty() { ls.nup = Some(PathBuf::from(&self.nup)); }
        self.longshot = Some(ls);
    }
    pub fn set_nup(&mut self, value: String) {
        if value != self.nup { self.nup = value.clone(); self.write_state("game_file", Value::from(value)); }
    }

    /// Portable folder being set up: Longshot appears after the launcher's first start, the game file
    /// once the player has put it in GAME. Looked for again until both are there.
    pub fn look_again(&mut self) {
        let base = crate::paths::app_dir();
        if self.longshot.is_none() {
            if let Some(ls) = crate::longshot4::discover(&base) {
                self.set_mods(ls.mods_dir().to_string_lossy().to_string());
                self.notify(trf!("{} trouvé.", "{} found.", ls.label()));
                self.longshot = Some(ls);
                if self.parties_enabled && self.library.is_none() { self.open_library(); }
            }
        } else if self.longshot.as_ref().map(|l| l.version.is_empty()).unwrap_or(false) {
            if let Some(ls) = crate::longshot4::discover(&base) { if !ls.version.is_empty() { self.longshot = Some(ls); self.follow_profile(); } }
        }
        if self.nup.is_empty() {
            let found = self.longshot.as_ref().and_then(|l| l.nup.clone()).or_else(|| crate::pc_port::beside_paths(&base).0);
            if let Some(n) = found { self.set_nup(n.to_string_lossy().to_string()); }
        }
        if !self.nup.is_empty() { if let Some(ls) = &mut self.longshot { if ls.nup.is_none() { ls.nup = Some(PathBuf::from(&self.nup)); } } }
    }

    pub fn open_first_launcher(&mut self, exe: &Path) {
        match crate::longshot4::start_launcher(exe) { Ok(()) => self.notify(tr!("Longshot s'ouvre…", "Longshot is opening…")), Err(e) => self.error(e) }
    }

    pub fn show_page(&mut self, page: Page) {
        if page != self.page {
            self.page = page;
            self.clear_notices();
            self.page_opened_at = self.ctx.input(|i| i.time);
            super::ext::page_opened(self, page);
        }
    }

    pub fn open_path(&mut self, path: &Path) { crate::winapi::open_path(path); }

    /// Start the game directly with Longshot's builder (no launcher window): it brings the profile's
    /// game folder up to date with the mods, then runs the game.
    pub fn launch_game(&mut self) {
        self.clear_notices();
        self.follow_profile();
        let profile = self.longshot.as_ref().map(|l| l.profile_dir.clone()).unwrap_or_default();
        for p in [PathBuf::from(&self.mods), profile] { if !p.as_os_str().is_empty() { if let Err(e) = crate::paths::in_trial(&p) { return self.error(e); } } }
        super::prefs::before_launch(self);
        // A seed made before 1.3.1 with the common pictures inside, before 1.3.0 with the Master Sword shuffled, or few Big Poes to bring back, is put right before the game starts.
        if self.ext.launching.is_none() && !self.ext.game_running && !self.mods.is_empty() && !self.nup.is_empty() {
            if let Err(e) = crate::randomizer::repair::repair_installed(Path::new(&self.mods), Path::new(&self.nup)) {
                self.error(e);
            }
            // The badge under the main menu's logo. Only a picture: without it, the game starts all the same.
            for seed in std::fs::read_dir(&self.mods).into_iter().flatten().flatten() {
                if let Err(e) = crate::patching::title_badge::menu_logo(&seed.path()) { crate::paths::write_error_log(&format!("Logo du menu : {e:#}")); }
            }
        }
        if self.ext.launching.is_none() && !self.ext.game_running {
            // Items lost by a seed made before 1.3.0 (a broken pot whose item was never received): their sources come back.
            if let Some(party) = self.active_library().and_then(|l| l.get_active()).filter(|p| !p.is_standard()) {
                let saves = PathBuf::from(party.saves());
                let accounts: Vec<PathBuf> = std::iter::once(saves.clone()).chain(crate::parties::work_twin(&saves)).collect();
                let seed = Path::new(&party.mods()).join(party.mod_name());
                if let Err(e) = crate::randomizer::lost_items::recover(&seed, &accounts, &crate::paths::state_dir().join("saves-before-repair")) {
                    crate::paths::write_error_log(&format!("Objets perdus : {e:#}"));
                }
                if let Err(e) = crate::randomizer::lost_items::recover_adult_maps(&seed, &accounts, &crate::paths::state_dir().join("saves-before-repair")) {
                    crate::paths::write_error_log(&format!("Cartes du départ adulte : {e:#}"));
                }
            }
        }
        match &self.longshot {
            Some(ls) => {
                if !self.mods.is_empty() && !self.ext.game_running {
                    if let Err(e) = crate::comfort_mod::apply(Path::new(&self.mods), super::mods::comfort_options(self)) { crate::paths::write_error_log(&format!("Confort de jeu : {e}")); }
                }
                if !self.mods.is_empty() { let _ = crate::longshot4::sync_profile(Path::new(&self.mods), ls.nup.as_deref()); }
                if self.ext.launching.is_some() || self.ext.game_running { return self.notify(tr!("Le jeu est déjà en route.", "The game is already on its way.")); }
                let events = self.ext.play_events.clone();
                let ctx = self.ctx.clone();
                match crate::longshot4::play(ls, move |e| { events.lock().push(e); ctx.request_repaint(); }) {
                    Ok(()) => { self.ext.launching = Some(std::time::Instant::now()); self.notify(tr!("Lancement du jeu…", "Starting the game…")); }
                    Err(e) => self.error(e),
                }
            }
            None => self.error(tr!("Longshot 4 introuvable. Place la Toolbox à côté du dossier Longshot (page Configuration).", "Longshot 4 not found. Put the Toolbox next to the Longshot folder (Setup page).")),
        }
    }

    // ------------------------------------------------------------ frame
    fn header(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let p = ui.painter();
        let logo = egui::pos2(rect.left() + 50.0, rect.top() + 48.0);
        let t = ui.input(|i| i.time) as f32;
        st::triforce(p, logo, 24.9, st::GOLD, None);
        st::triforce_shine(p, logo, 24.9, egui::Stroke::new(1.6, st::GOLD_LIGHT), t);
        p.text(egui::pos2(logo.x + 24.0, logo.y), Align2::LEFT_CENTER, "Toolbox", st::title(18.0), st::TEXT);

        let item_w = ((rect.width() - 380.0) / Page::ALL.len() as f32).clamp(92.0, 112.0);
        let nav_w = item_w * Page::ALL.len() as f32 + 10.0;
        let nav = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 48.0), Vec2::new(nav_w, 54.0));
        p.rect(nav, 26.0, st::alpha(st::SURFACE, 0.9), egui::Stroke::new(1.0, st::LINE), egui::StrokeKind::Inside);
        let idx = Page::ALL.iter().position(|x| *x == self.page).unwrap_or(0) as f32;
        let x = ui.ctx().animate_value_with_time(egui::Id::new("nav-indicator"), idx, 0.4);
        let ind = egui::Rect::from_min_size(egui::pos2(nav.left() + 5.0 + x * item_w, nav.top() + 5.0), Vec2::new(item_w, 44.0));
        p.rect_filled(ind, 22.0, st::GOLD);
        let mut go = None;
        for (i, pg) in Page::ALL.iter().enumerate() {
            let r = egui::Rect::from_min_size(egui::pos2(nav.left() + 5.0 + i as f32 * item_w, nav.top() + 5.0), Vec2::new(item_w, 44.0));
            let resp = ui.interact(r, egui::Id::new(("nav", i)), egui::Sense::click());
            let on = *pg == self.page;
            let near = (x - i as f32).abs() < 0.5;
            let color = if near { st::GOLD_INK } else if resp.hovered() { st::TEXT } else { st::MUTED };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, pg.nav(), if on { st::extra(13.0) } else { st::semi(13.0) }, color);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { go = Some(*pg); }
        }
        if let Some(pg) = go { self.show_page(pg); }

        let running = self.ext.game_running;
        let (txt, c) = if self.busy() { (i18n::progress(&self.status), st::GOLD) } else if running { (tr!("Jeu lancé", "Game running").to_string(), st::GREEN) }
            else if self.longshot.is_some() { (tr!("Jeu prêt", "Game ready").to_string(), st::GREEN) } else if self.ext.first_launcher.is_some() { (tr!("À préparer", "To set up").to_string(), st::AMBER) } else { (tr!("Longshot introuvable", "Longshot not found").to_string(), st::AMBER) };
        let right = egui::pos2(rect.right() - 36.0, rect.top() + 48.0);
        // Long job messages stop before the page bar.
        let room = right.x - nav.right() - 34.0;
        let mut short: String = txt.clone();
        while short.chars().count() > 3 && ui.painter().layout_no_wrap(short.clone(), st::semi(13.0), c).size().x > room {
            short = short.trim_end_matches('…').chars().take(short.trim_end_matches('…').chars().count() - 1).collect::<String>() + "…";
        }
        let g = ui.painter().layout_no_wrap(short, st::semi(13.0), c);
        let w = g.size().x;
        ui.painter().galley(egui::pos2(right.x - w, right.y - g.size().y / 2.0), g, c);
        st::glow_dot(ui.painter(), egui::pos2(right.x - w - 12.0, right.y), 4.0, c);
        if self.page == Page::Home {
            ui.painter().text(egui::pos2(right.x, right.y + 19.0), Align2::RIGHT_CENTER, format!("Toolbox {}", crate::paths::VERSION), st::text(12.0), st::MUTED);
        }
    }

    fn notices_ui(&mut self, ui: &mut egui::Ui) {
        if self.notices.is_empty() { return; }
        let mut close = false;
        let mut run: Option<Action> = None;
        let notice = &mut self.notices[0];
        let line = match notice.kind { NoticeKind::Error => st::RED, NoticeKind::Warn => st::AMBER, NoticeKind::Info => st::GREEN };
        egui::Frame::new().fill(st::SURFACE).stroke(egui::Stroke::new(1.0, st::alpha(line, 0.7))).corner_radius(18).inner_margin(egui::Margin::symmetric(18, 12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(&notice.title).font(st::extra(15.0)).color(line));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if st::pill(ui, Btn::Quiet, "✕", true).clicked() { close = true; } });
            });
            if !notice.text.is_empty() { st::body(ui, &notice.text); }
            if !notice.actions.is_empty() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    for (i, (label, action)) in notice.actions.iter_mut().enumerate() {
                        if st::pill(ui, if i == 0 { Btn::Gold } else { Btn::Ghost }, label, true).clicked() { run = action.take(); close = true; }
                    }
                });
            }
        });
        ui.add_space(16.0);
        if close { self.notices.clear(); }
        if let Some(a) = run { a(self); }
    }

    fn dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else { return };
        let mut keep = true;
        let mut after: Option<Action> = None;
        egui::Modal::new(egui::Id::new("dialog")).frame(st::panel()).backdrop_color(st::alpha(st::BG, 0.75)).show(ctx, |ui| {
            ui.set_width(480.0);
            match &mut dialog {
                Dialog::Prompt { title, text, value, on_ok } => {
                    st::h2(ui, title);
                    st::muted(ui, text);
                    ui.add_space(8.0);
                    let r = st::field(ui, value, "", ui.available_width());
                    r.request_focus();
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if st::pill(ui, Btn::Gold, tr!("Valider", "Confirm"), true).clicked() || enter {
                            let v = value.trim().to_string();
                            if !v.is_empty() { if let Some(f) = on_ok.take() { after = Some(Box::new(move |app: &mut App| f(app, v))); } }
                            keep = false;
                        }
                        if st::pill(ui, Btn::Ghost, tr!("Annuler", "Cancel"), true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) { keep = false; }
                    });
                }
                Dialog::Confirm { title, text, ok, on_ok } => {
                    st::h2(ui, title);
                    st::muted(ui, text);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if st::pill(ui, Btn::Gold, ok, true).clicked() { after = on_ok.take(); keep = false; }
                        if st::pill(ui, Btn::Ghost, tr!("Annuler", "Cancel"), true).clicked() { keep = false; }
                    });
                }
                Dialog::Info { title, body, warn } => {
                    ui.label(RichText::new(title.as_str()).font(st::title(20.0)).color(if *warn { st::AMBER } else { st::TEXT }));
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| st::body(ui, body));
                    ui.add_space(10.0);
                    if st::pill(ui, Btn::Gold, "OK", true).clicked() { keep = false; }
                }
                Dialog::ChooseChannel { channels, selected, on_ok } => {
                    st::h2(ui, tr!("Ton dossier Longshot a changé", "Your Longshot folder has changed"));
                    st::muted(ui, tr!("Le dossier des mods enregistré n'existe plus et plusieurs versions de Longshot sont installées. Choisis celle à utiliser :", "The saved mods folder no longer exists and several versions of Longshot are installed. Choose the one to use:"));
                    ui.add_space(8.0);
                    for (i, c) in channels.iter().enumerate() {
                        ui.radio_value(selected, i, format!("{}  ·  {}", c.label, c.version_name));
                        st::small(ui, &format!("    {}", c.mods_dir.display()));
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if st::pill(ui, Btn::Gold, tr!("Utiliser celle-ci", "Use this one"), true).clicked() {
                            let dir = channels[*selected].mods_dir.clone();
                            if let Some(f) = on_ok.take() { after = Some(Box::new(move |app: &mut App| f(app, dir))); }
                            keep = false;
                        }
                        if st::pill(ui, Btn::Ghost, tr!("Annuler", "Cancel"), true).clicked() { keep = false; }
                    });
                }
            }
        });
        if keep { self.dialog = Some(dialog); }
        if let Some(a) = after { self.clear_notices(); a(self); }
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        let Some((text, at, action)) = self.toast.clone() else { return };
        let age = at.elapsed().as_secs_f32();
        if age > 6.0 { self.toast = None; return; }
        ctx.request_repaint_after(Duration::from_millis(30));
        let a = (age / 0.35).min(1.0).min((6.0 - age) / 0.5);
        let mut go = None;
        // Under the menu: every page keeps its main button at the bottom. Only a message with a button takes clicks.
        egui::Area::new(egui::Id::new("toast")).anchor(Align2::CENTER_TOP, egui::vec2(0.0, 84.0 - 16.0 * (1.0 - a))).interactable(action.is_some()).show(ctx, |ui| {
            ui.set_opacity(a.clamp(0.0, 1.0));
            egui::Frame::new().fill(st::SURFACE).stroke(egui::Stroke::new(1.0, st::alpha(st::GOLD, 0.5))).corner_radius(18)
                .inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_max_width(330.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(38.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 12.0, st::alpha(st::GOLD, 0.15));
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, "+", st::extra(16.0), st::GOLD);
                    ui.vertical(|ui| {
                        ui.add(egui::Label::new(RichText::new(&text).font(st::semi(14.0)).color(st::TEXT)).wrap());
                        if let Some((label, page)) = &action { if st::pill(ui, Btn::Quiet, label, true).clicked() { go = Some(*page); } }
                    });
                });
            });
        });
        if let Some(pg) = go { self.toast = None; self.show_page(pg); }
    }
}

/// The pages are drawn for at least this size; a smaller window shows them smaller, never cut.
const PAGE_SIZE: Vec2 = Vec2::new(1060.0, 660.0);
/// Smallest and first window sizes.
pub const MIN_WINDOW: [f32; 2] = [720.0, 450.0];
pub const FIRST_WINDOW: [f32; 2] = [1080.0, 680.0];

fn zoom_for(window: Vec2) -> f32 { (window.x / PAGE_SIZE.x).min(window.y / PAGE_SIZE.y).clamp(0.5, 1.0) }

fn fit_window(ctx: &egui::Context) {
    let size = ctx.content_rect().size() * ctx.zoom_factor();
    if size.x < 1.0 || size.y < 1.0 { return; }
    let zoom = zoom_for(size);
    if (zoom - ctx.zoom_factor()).abs() > 0.002 { ctx.set_zoom_factor(zoom); }
}

/// The window size of the last time, when it makes sense.
pub fn first_window() -> [f32; 2] {
    let state = read_app_state();
    let side = |i: usize| state.get("window_size").and_then(|v| v.get(i)).and_then(|v| v.as_f64()).map(|v| v as f32).filter(|v| (300.0..8000.0).contains(v));
    match (side(0), side(1)) { (Some(w), Some(h)) => [w.max(MIN_WINDOW[0]), h.max(MIN_WINDOW[1])], _ => FIRST_WINDOW }
}

impl App {
    fn remember_size(&mut self, ctx: &egui::Context) {
        let v = ctx.input(|i| i.viewport().clone());
        if v.maximized == Some(true) || v.fullscreen == Some(true) || v.minimized == Some(true) { return; }
        let size = ctx.content_rect().size() * ctx.zoom_factor();
        if size.x >= 300.0 && size.y >= 300.0 { self.window_size = Some(size); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_windows_show_whole_pages() {
        assert_eq!(zoom_for(Vec2::new(1920.0, 1040.0)), 1.0);
        for w in [MIN_WINDOW, FIRST_WINDOW, [900.0, 1000.0], [1600.0, 500.0]] {
            let z = zoom_for(Vec2::from(w));
            assert!(w[0] / z >= PAGE_SIZE.x - 0.01 && w[1] / z >= PAGE_SIZE.y - 0.01, "{w:?}");
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.started { self.started = true; ctx.options_mut(|o| o.zoom_with_keyboard = false); super::ext::started(self); }
        fit_window(ctx);
        self.remember_size(ctx);
        self.poll_job();
        super::ext::tick(self);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(st::BG)).show(ctx, |ui| {
            let full = ui.max_rect();
            // Soft vignette, then fireflies drifting over the night forest.
            ui.painter().rect_filled(full, 0.0, st::BG);
            // A scene over the whole window: what is under it is not drawn.
            if self.ext.forge.as_ref().is_some_and(|f| f.covers()) || self.ext.smith.as_ref().is_some_and(|f| f.covers()) { return; }
            super::map::background(self, ui, full);
            // Not over the tracker: they would pass for checks on its map.
            if self.page != Page::Tracker { st::fireflies(ui, full); }
            self.header(ui, full);
            let content = egui::Rect::from_min_max(egui::pos2(full.left() + 64.0, full.top() + 100.0), egui::pos2(full.right() - 48.0, full.bottom() - 24.0));
            let t = ((ui.input(|i| i.time) - self.page_opened_at) as f32 / 0.45).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            if t < 1.0 { ctx.request_repaint(); }
            let rise = 18.0 * (1.0 - ease);
            let page = self.page;
            if super::ext::page_scrolls(page) {
                // The list takes the whole width under the menu, so shadows are never cut.
                let area = egui::Rect::from_min_max(egui::pos2(full.left(), full.top() + 80.0), full.max);
                let mut page_ui = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::top_down(egui::Align::Min)));
                page_ui.set_opacity(ease);
                page_ui.set_clip_rect(area);
                egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(page.key()).show(&mut page_ui, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin { left: 72, right: 72, top: 24 + rise as i8, bottom: (32.0 - rise) as i8 }).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.notices_ui(ui);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.spacing_mut().interact_size.y = 0.0;
                        super::ext::page_ui(self, ui, page);
                    });
                });
            } else {
                let mut page_ui = ui.new_child(egui::UiBuilder::new().max_rect(content.translate(Vec2::new(0.0, rise))).layout(egui::Layout::top_down(egui::Align::Min)));
                page_ui.set_opacity(ease);
                page_ui.set_clip_rect(full);
                self.notices_ui(&mut page_ui);
                super::ext::page_ui(self, &mut page_ui, page);
            }
        });
        super::map::detached(self, ctx);
        self.dialog_ui(ctx);
        self.toast_ui(ctx);
        super::forge::ui(self, ctx);
        super::smith::ui(self, ctx);
        super::clicks::follow(ctx, self.page.key());
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(s) = self.window_size { self.write_state("window_size", serde_json::json!([s.x.round(), s.y.round()])); }
        self.tracker = None;
        super::ext::closing(self);
    }
}
