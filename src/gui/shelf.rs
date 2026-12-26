//! The kept games as the pages show them, read on a thread. The pages are drawn many times per
//! second: they only look at the last reading and never touch the disk.
use super::app::App;
use super::saves::{describe, Game};
use crate::parties::{DeletedGame, Party, PartyLibrary};
use crate::tracker::save_locations::{longshot_account, save_accounts, save_slots};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The game writes its saves by itself: how long a reading is good for.
const FRESH: Duration = Duration::from_secs(3);

/// What Longshot holds now, kept or not.
#[derive(Default)]
pub struct Installed { pub seeds: Vec<PathBuf>, pub slots: usize, pub accounts: Vec<PathBuf> }

#[derive(Default)]
pub struct Shelf {
    /// The active game first, then by name.
    pub games: Vec<Game>,
    pub active: Option<String>,
    /// Archipelago games waiting for their patch.
    pub pending: Vec<Map<String, Value>>,
    pub unreadable: Vec<(String, String)>,
    pub trash: Vec<DeletedGame>,
    /// Trash folders whose size is still being worked out.
    pub trash_reading: usize,
    pub installed: Installed,
}

struct Reading { shelf: Arc<Shelf>, at: Option<Instant>, change: u64, mods: String, root: PathBuf }
#[derive(Default)]
struct State { last: Option<Reading>, busy: bool }
#[derive(Default, Clone)]
pub struct ShelfReader(Arc<parking_lot::Mutex<State>>);

fn games(ctx: &egui::Context, lib: &PartyLibrary, whole: bool) -> (Vec<Game>, Option<String>) {
    let active = lib.active_id().ok().flatten();
    let parties: Vec<Party> = lib.list().unwrap_or_default();
    (parties.into_iter().map(|p| if whole { describe(ctx, lib, p, &active) } else { Game::unread(p, &active) }).collect(), active)
}

fn read(ctx: &egui::Context, lib: &Arc<PartyLibrary>, mods: &str) -> Shelf {
    let (games, active) = games(ctx, lib, true);
    let mods = Some(Path::new(mods)).filter(|m| !m.as_os_str().is_empty());
    let installed = Installed {
        seeds: mods.filter(|m| m.is_dir()).map(|m| crate::fsutil::children(m).into_iter().filter(|p| crate::randomizer::artifact::is_randomizer_seed(p)).collect()).unwrap_or_default(),
        slots: save_slots(longshot_account(mods).as_deref()).len(),
        // Only offered while no game is kept.
        accounts: if active.is_none() { save_accounts(mods).into_iter().filter(|a| !save_slots(Some(a)).is_empty()).collect() } else { vec![] },
    };
    let wake = { let (ctx, lib) = (ctx.clone(), Arc::downgrade(lib)); move || { if let Some(l) = lib.upgrade() { l.changed(); } ctx.request_repaint(); } };
    let (trash, trash_reading) = lib.deleted_cached(wake);
    let unreadable = lib.unreadable.lock().clone();
    Shelf { games, active, pending: lib.pending_archipelago(), unreadable, trash, trash_reading, installed }
}

/// The last reading; a new one starts by itself after a change made here or after `FRESH`.
pub fn shelf(app: &App, lib: &Arc<PartyLibrary>) -> Arc<Shelf> {
    let state = app.ext.shelf.0.clone();
    let mut s = state.lock();
    let (change, mods) = (lib.changes(), app.mods.clone());
    if s.last.as_ref().map_or(true, |l| l.root != lib.root) {
        // Nothing read yet: names now, the saves in a moment.
        let (games, active) = games(&app.ctx, lib, false);
        s.last = Some(Reading { shelf: Arc::new(Shelf { games, active, ..Default::default() }), at: None, change, mods: mods.clone(), root: lib.root.clone() });
    }
    let last = s.last.as_ref().unwrap();
    let old = last.at.map_or(true, |t| t.elapsed() >= FRESH) || last.change != change || last.mods != mods;
    let shelf = last.shelf.clone();
    if old && !s.busy {
        s.busy = true;
        let (state, lib, ctx) = (state.clone(), lib.clone(), app.ctx.clone());
        std::thread::spawn(move || {
            // Even if a reading fails badly, the next one must be able to start.
            let new = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read(&ctx, &lib, &mods)));
            let mut s = state.lock();
            s.busy = false;
            match (new, &mut s.last) {
                (Ok(shelf), last) => *last = Some(Reading { shelf: Arc::new(shelf), at: Some(Instant::now()), change, mods, root: lib.root.clone() }),
                (Err(_), Some(last)) => { last.at = Some(Instant::now()); last.change = change; last.mods = mods; }
                _ => {}
            }
            drop(s);
            ctx.request_repaint();
        });
    }
    app.ctx.request_repaint_after(FRESH);
    shelf
}
