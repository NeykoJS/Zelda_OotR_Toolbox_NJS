//! What the Configuration preferences do: close at launch, sound on unlock, F9,
//! save backups before launch, and what the in-game notifications say (drawn by `ingame`, shown by `ingame_window`).
use super::app::App;
use super::ingame::{Kind, Msg, Notice};
use super::item_names::{self, Icon};
use super::style as st;
use crate::archipelago::client::{ItemEvent, Way};
use crate::archipelago::deathlink::News;
use std::time::Duration;

#[derive(Default)]
pub struct Prefs {
    was_running: bool,
    minimized: bool,
    unlocked_seen: Option<(usize, String)>,
    f9_down: bool,
    /// Tracker followed and its completed checks, as last told over the game.
    done_seen: Option<(String, std::collections::HashSet<String>)>,
    /// Item that has just opened checks, and how many.
    opened: Option<(String, usize)>,
    contents: Option<(Option<std::path::PathBuf>, std::collections::HashMap<String, String>)>,
    pub overlay: super::ingame_window::Overlay,
    pub minimap: super::minimap::Minimap,
}

/// More checks than this in one turn come from a save being loaded.
const LOADED: usize = 8;

/// The Toolbox's own sound when checks open, computed by us (nothing from the game).
#[cfg(any(windows, test))]
static UNLOCK_SOUND: &[u8] = include_bytes!("../../assets/unlock.wav");

fn unlock_sound() {
    // SND_SYSTEM: same slider of the Windows mixer as the system sounds it replaces.
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_SYSTEM};
        PlaySoundW(UNLOCK_SOUND.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM);
    }
}

fn f9_pressed() -> bool {
    #[cfg(windows)]
    unsafe { return (windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x78) as u16 & 0x8000) != 0; }
    #[allow(unreachable_code)]
    false
}

pub fn tick(app: &mut App) {
    play_events(app);
    let running = app.ext.game_running;
    // Game just started / stopped.
    if running != app.ext.prefs.was_running {
        app.ext.prefs.was_running = running;
        if running {
            // The game runs: what went wrong with an earlier start no longer matters.
            app.notices.retain(|n| n.kind != super::app::NoticeKind::Error);
            if app.pref("pref_close_on_launch", false) { app.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)); app.ext.prefs.minimized = true; }
        } else {
            app.ext.prefs.overlay.send(super::ingame::Msg::Clear);
        }
        if !running && app.ext.prefs.minimized {
            app.ext.prefs.minimized = false;
            app.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            app.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }
    let view = app.tracker.as_ref().map(|t| t.snapshot());
    // A new item opened checks: sound and notification.
    if let Some(v) = view.as_ref().filter(|v| v.ready) {
        let key = v.unlocked.last().map(|u| (v.unlocked.len(), u.item.clone()));
        if key.is_some() && key != app.ext.prefs.unlocked_seen {
            let first = app.ext.prefs.unlocked_seen.is_none() && v.unlocked.len() > 1;
            app.ext.prefs.unlocked_seen = key;
            if !first {
                let u = v.unlocked.last().unwrap();
                if app.ext.sound.unwrap_or_else(|| app.pref("pref_sound", true)) { unlock_sound(); }
                app.ext.prefs.opened = Some((u.item.clone(), u.zones.len()));
            }
        }
    }
    notify_game(app, view.as_deref());
    // F9 shows / hides the checks on the game's minimap.
    let down = running && f9_pressed();
    if down && !app.ext.prefs.f9_down { let on = !app.pref("pref_minimap", true); app.write_state("pref_minimap", serde_json::Value::Bool(on)); }
    app.ext.prefs.f9_down = down;
    super::minimap::tick(app, view.as_deref());
    if running { app.ctx.request_repaint_after(Duration::from_millis(120)); }
}

/// What the seed put in each check, read once per seed. Only asked for checks already done.
fn found_item(app: &mut App, gid: &str) -> Option<String> {
    let p = &mut app.ext.prefs;
    if p.contents.as_ref().map(|c| &c.0) != Some(&app.ext.artifact) {
        let map = match &app.ext.artifact {
            Some(dir) => crate::pyjson::read(&dir.join("spoiler.json")).ok().and_then(|s| s["placements"].as_array().map(|a| a.iter()
                .filter_map(|p| Some((p["id"].as_str()?.to_string(), p["item"].as_str()?.to_string()))).collect())),
            None => serde_json::from_str::<serde_json::Value>(super::tracker::BUNDLED_CATALOGUE).ok().and_then(|c| c["tracking"]["checks"].as_object().map(|m| m.iter()
                .filter_map(|(g, r)| Some((g.clone(), r["item"].as_str().filter(|i| !i.is_empty())?.to_string()))).collect())),
        };
        p.contents = Some((app.ext.artifact.clone(), map.unwrap_or_default()));
    }
    p.contents.as_ref()?.1.get(gid).cloned()
}

/// The card of a check done in this world. `item`: what it held, in English, when it is known.
fn check_notice(r: &super::tracker::CheckRow, item: Option<&str>, count: &str) -> Notice {
    Notice { kind: Kind::Found, item: item.map(item_names::name).unwrap_or_default(), icon: item.map(item_names::icon).unwrap_or(Icon::Drawn(item_names::Shape::Chest, st::GOLD)),
        player: String::new(), place: item_names::joined(&r.zone_fr, &item_names::place_name(&r.en)), count: count.into(), opened: 0 }
}

/// The card of an item that went through Archipelago.
fn item_notice(e: ItemEvent, rows: &[super::tracker::CheckRow], count: &str) -> Notice {
    let row = e.gid.as_ref().and_then(|g| rows.iter().find(|r| r.id == *g));
    let kind = match e.way { Way::Sent => Kind::Sent, Way::Received => Kind::Received, Way::Own => Kind::Found };
    let place = match row {
        Some(r) => item_names::joined(&r.zone_fr, &item_names::place_name(&r.en)),
        None if e.location_ours => item_names::place(&e.location),
        None => e.location,
    };
    Notice { kind, icon: if e.ours { item_names::icon(&e.item) } else { Icon::Archipelago }, item: if e.ours { item_names::name(&e.item) } else { e.item }, player: e.player, place,
        count: if kind == Kind::Received { String::new() } else { count.into() }, opened: 0 }
}

/// The card of a death shared by the DeathLink. None: nothing happened to Link.
pub(super) fn death_notice(n: News) -> Option<Notice> {
    let (d, here) = match n {
        News::Died => (None, tr!("Les autres joueurs meurent aussi", "The other players die too")),
        News::Followed(d) => (Some(d), tr!("Link meurt aussi", "Link dies too")),
        News::Down(d) => (Some(d), tr!("Link était déjà à terre", "Link was already down")),
        News::Dropped(_) => return None,
    };
    let item = match &d {
        None => tr!("Link est mort", "Link died").to_string(),
        Some(d) if d.source.is_empty() => tr!("Un joueur est mort", "A player died").into(),
        Some(d) => trf!("{} est mort", "{} died", d.source),
    };
    // What another game tells of it (« fell into a pit ») says more than our own words.
    let place = d.map(|d| d.told().to_string()).filter(|c| !c.is_empty()).unwrap_or_else(|| here.to_string());
    Some(Notice { kind: Kind::Fallen, item, icon: Icon::Drawn(item_names::Shape::Heart, st::hex(0xF0565E)), player: String::new(), place, count: String::new(), opened: 0 })
}

/// Send the news of this turn over the game: checks done, items sent and received.
fn notify_game(app: &mut App, view: Option<&super::tracker::View>) {
    let on = app.ext.game_running && app.pref("pref_notifications", true);
    let view = view.filter(|v| v.ready);
    let count = view.map(|v| format!("{} / {}", v.done(), v.rows.len())).unwrap_or_default();
    let mut news: Vec<Msg> = vec![];
    if let Some(v) = view {
        let key = app.tracker.as_ref().map(|t| t.key.as_str()).unwrap_or_default();
        let seen = app.ext.prefs.done_seen.as_ref().filter(|(k, _)| k == key).map(|(_, done)| done);
        if seen.is_none_or(|done| done.len() != v.completed.len()) {
            let fresh: Vec<String> = seen.map(|done| v.completed.difference(done).cloned().collect()).unwrap_or_default();
            let key = key.to_string();
            // Many at once: a save was just loaded, nothing was found.
            if on && fresh.len() <= LOADED {
                for r in v.rows.iter().filter(|r| !r.manual && fresh.contains(&r.id)) {
                    // Connected to Archipelago, the server's own message says what it was and for whom.
                    if app.ext.ap_client.as_ref().is_some_and(|c| c.tells(&r.id)) { continue; }
                    let item = found_item(app, &r.id);
                    news.push(Msg::Show(check_notice(r, item.as_deref(), &count)));
                }
            }
            app.ext.prefs.done_seen = Some((key, v.completed.clone()));
        }
    }
    if let Some(c) = &app.ext.ap_client {
        news.extend(c.take_events().into_iter().map(|e| Msg::Show(item_notice(e, view.map(|v| v.rows.as_slice()).unwrap_or(&[]), &count))));
        news.extend(c.take_deaths().into_iter().filter_map(death_notice).map(Msg::Show));
    }
    if let Some((item, checks)) = app.ext.prefs.opened.take() { news.push(Msg::Unlocked { icon: item_names::icon_of_name(&item), item, checks }); }
    if on { for m in news { app.ext.prefs.overlay.send(m); } }
}

/// Before « Lancer le jeu »: a copy of the saves, the 5 latest kept.
pub fn before_launch(app: &mut App) {
    if !app.pref("pref_backup", true) { return; }
    let Some(lib) = app.library.clone() else { return };
    let account = match lib.get_active() {
        Some(p) => Some(std::path::PathBuf::from(p.saves())),
        None => crate::tracker::save_locations::longshot_account(if app.mods.is_empty() { None } else { Some(std::path::Path::new(&app.mods)) }),
    };
    let Some(account) = account.filter(|a| a.is_dir()) else { return };
    if crate::tracker::save_locations::save_slots(Some(&account)).is_empty() { return; }
    if crate::randomizer::save_patch::running_game().is_some() { return; }
    match crate::tracker::save_locations::backup_saves(&[account], &lib.root) {
        Ok(_) => {
            // Keep the 5 latest copies made this way (folders holding FROM.txt).
            let root = lib.root.join("Backups");
            let mut made: Vec<std::path::PathBuf> = crate::fsutil::children(&root).into_iter().filter(|p| p.join("FROM.txt").is_file()).collect();
            made.sort();
            while made.len() > 5 { let old = made.remove(0); let _ = std::fs::remove_dir_all(old); }
        }
        Err(e) => crate::paths::write_error_log(&format!("Copie de sécurité avant lancement : {e}")),
    }
}

/// Events of a game started by « Lancer le jeu ».
fn play_events(app: &mut App) {
    use crate::longshot4::PlayEvent;
    let events: Vec<PlayEvent> = std::mem::take(&mut *app.ext.play_events.lock());
    for e in events {
        match e {
            PlayEvent::Status(s) => app.status = s,
            PlayEvent::Started => { app.status = tr!("Le jeu démarre…", "The game is starting…").into(); app.ext.game_checked = None; }
            PlayEvent::Ready => { app.status.clear(); app.ext.launching = None; app.ext.game_checked = None; app.notify(tr!("Le jeu est lancé. Bonne partie !", "The game is running. Have fun!")); }
            PlayEvent::Failed(m) => { app.ext.launching = None; app.status.clear(); app.error(trf!("Longshot n'a pas pu lancer le jeu : {m}", "Longshot could not start the game: {m}")); }
            PlayEvent::Ended(code) => {
                let was = app.ext.launching.take();
                app.status.clear();
                app.ext.game_checked = None;
                if was.is_some() && code.unwrap_or(0) != 0 { app.error(trf!("Longshot s'est arrêté avant le démarrage du jeu (code {}). Ouvre le lanceur Longshot une fois pour voir le détail.", "Longshot stopped before the game started (code {}). Open the Longshot launcher once to see the details.", code.unwrap_or(-1))); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> super::super::tracker::CheckRow {
        super::super::tracker::CheckRow { id: "K#1".into(), name: String::new(), en: "KF Mido House Chest 4".into(), zone: "KokiriForest".into(), zone_fr: "Forêt Kokiri".into(), age: None,
            state: "done", manual: false, night: false, minigame: false, mixed: true, need: None }
    }
    fn event(way: Way, item: &str, ours: bool, gid: Option<&str>) -> ItemEvent {
        ItemEvent { way, item: item.into(), ours, player: "Link".into(), location: "LLR Tower Chest".into(), location_ours: true, gid: gid.map(String::from) }
    }

    #[test]
    fn the_unlock_sound_is_a_whole_short_wav() {
        let u32_at = |i: usize| u32::from_le_bytes(UNLOCK_SOUND[i..i + 4].try_into().unwrap()) as usize;
        assert_eq!((&UNLOCK_SOUND[..4], &UNLOCK_SOUND[8..12], u32_at(4) + 8), (&b"RIFF"[..], &b"WAVE"[..], UNLOCK_SOUND.len()));
        // u32_at(28): bytes per second.
        assert!(UNLOCK_SOUND.len() < u32_at(28) * 3);
    }

    #[test]
    fn cards_say_what_happened() {
        let n = check_notice(&row(), Some("Rupees (5)"), "4 / 379");
        assert_eq!((n.item.as_str(), n.place.as_str(), n.count.as_str()), ("5 rubis", "Forêt Kokiri · Maison de Mido : coffre 4", "4 / 379"));
        let n = item_notice(event(Way::Sent, "Gold Skulltula Token", true, Some("K#1")), &[row()], "5 / 379");
        assert_eq!((n.kind, n.item.as_str(), n.player.as_str(), n.place.as_str()), (Kind::Sent, "Skulltula d'or", "Link", "Forêt Kokiri · Maison de Mido : coffre 4"));
        let n = item_notice(event(Way::Received, "Boomerang", true, None), &[row()], "5 / 379");
        assert_eq!((n.kind, n.icon.clone(), n.place.as_str(), n.count.as_str()), (Kind::Received, Icon::Game("Item_Boomerang"), "Ranch Lon Lon · Coffre de la tour du ranch", ""));
        let n = item_notice(event(Way::Sent, "Progressive Sword", false, Some("K#1")), &[], "");
        assert_eq!((n.item.as_str(), n.icon), ("Progressive Sword", Icon::Archipelago));
    }
}
