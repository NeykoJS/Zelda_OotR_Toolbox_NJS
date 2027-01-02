//! What the Configuration preferences do: close at launch, sound on unlock, F9,
//! save backups before launch, and what the in-game notifications say (drawn by `ingame`, shown by `ingame_window`).
use super::app::App;
use super::ingame::{Kind, Line, Msg, Notice};
use super::item_names::{self, Icon};
use super::style as st;
use crate::archipelago::client::{Absence, ItemEvent, Way};
use crate::archipelago::deathlink::News;
use std::time::{Duration, Instant};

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
    stuck: StuckWatch,
    owned_read: Option<Instant>,
    contents: Option<(Option<std::path::PathBuf>, std::collections::HashMap<String, String>)>,
    away: Option<Return>,
    pub overlay: super::ingame_window::Overlay,
    pub minimap: super::minimap::Minimap,
}

/// Says « Tu es bloqué » once each time it happens.
#[derive(Default)]
struct StuckWatch { since: Option<Instant>, told: bool }

/// An item just found or received takes a moment to reach the game, then the tracker.
const STUCK_FOR: Duration = Duration::from_secs(10);

impl StuckWatch {
    /// True the one time it is to be told.
    fn due(&mut self, stuck: bool, now: Instant) -> bool {
        if !stuck { *self = Self::default(); return false; }
        let since = *self.since.get_or_insert(now);
        !self.told && now.duration_since(since) >= STUCK_FOR && { self.told = true; true }
    }
}

/// « Tu es bloqué », when it has just become true. Told again only once other checks were done:
/// the last time is kept with the Toolbox's choices, so that a restart does not repeat it.
fn stuck_notice(app: &mut App, v: &super::tracker::View) -> Option<Notice> {
    // Without the running game, something may be missing from the picture: no opinion.
    if !v.live { return None; }
    let stuck = v.stuck.clone();
    if !app.ext.prefs.stuck.due(stuck.is_some(), Instant::now()) { return None; }
    let mark = format!("{}|{}", app.ext.artifact.as_ref().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), v.rows.iter().chain(&v.hidden).filter(|r| r.mixed && r.state == "done").count());
    if app.state.get("stuck_told").and_then(|m| m.as_str()) == Some(mark.as_str()) { return None; }
    app.write_state("stuck_told", mark.into());
    let s = stuck?;
    Some(Notice::stuck(s.item, s.unsure))
}


/// The player is back: the card to show, once the tracker has said how many checks the items open.
struct Return { card: Option<Notice>, absence: Absence, /** Seed and player. */ key: String, opens: Option<std::sync::mpsc::Receiver<usize>>, since: Instant }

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
    if let Some(t) = app.tracker.as_ref().filter(|_| running && app.ext.prefs.owned_read.is_none_or(|t| t.elapsed() >= Duration::from_secs(1))) {
        t.set_owned(app.ext.ap_client.as_ref().filter(|c| c.settled()).map(|c| c.owned_items()));
        app.ext.prefs.owned_read = Some(Instant::now());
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
        player: String::new(), place: item_names::joined(&r.zone_fr, &item_names::place_name(&r.en)), count: count.into(), opened: 0, important: false, lines: vec![] }
}

/// « 12 min », « 3 h 20 », « 2 j 4 h »; nothing under a minute.
pub fn duration(seconds: u64) -> String {
    let (m, h, d) = (seconds / 60, seconds / 3600, seconds / 86400);
    if d > 0 { let h = h % 24; if h > 0 { trf!("{d} j {h} h", "{d} d {h} h") } else { trf!("{d} j", "{d} d") } }
    else if h > 0 { let m = m % 60; if m > 0 { trf!("{h} h {m:02}", "{h} h {m:02} min") } else { format!("{h} h") } }
    else if m > 0 { format!("{m} min") } else { String::new() }
}

/// Items with a line of their own on the card of the return, and kinds named in its last line.
const AWAY_LINES: usize = 6;
const AWAY_NAMES: usize = 5;

/// « rubis » for « 20 rubis »: in a list, the kind is enough.
fn plain_kind(name: &str) -> String {
    let rest = name.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start();
    if crate::i18n::en() { return rest.to_string(); }
    let mut c = rest.chars();
    c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// One card for everything the others found while the player was away.
fn away_notice(a: &Absence) -> Notice {
    let mut lines: Vec<(Line, usize)> = vec![];
    let mut others: Vec<&ItemEvent> = vec![];
    // The tokens come last: there can be many, and each one matters less.
    let token = |e: &ItemEvent| e.item == "Gold Skulltula Token";
    let mut needed: Vec<&ItemEvent> = a.items.iter().filter(|(_, n)| *n).map(|(e, _)| e).collect();
    needed.sort_by_key(|e| token(e));
    for e in needed {
        let item = item_names::name(&e.item);
        if let Some((_, n)) = lines.iter_mut().find(|(l, _)| l.item == item && l.player == e.player) { *n += 1; }
        else if lines.len() < AWAY_LINES { lines.push((Line { item, player: e.player.clone() }, 1)); }
        else { others.push(e); }
    }
    others.extend(a.items.iter().filter(|(_, n)| !*n).map(|(e, _)| e));
    let mut kinds: Vec<String> = vec![];
    for e in &others { let k = plain_kind(&item_names::name(&e.item)); if !kinds.contains(&k) { kinds.push(k); } }
    let more = kinds.len() > AWAY_NAMES;
    kinds.truncate(AWAY_NAMES);
    let list = kinds.join(", ") + if more { "…" } else { "" };
    let n = others.len();
    let place = if n == 0 { String::new() } else if lines.is_empty() { list } else { trf!(("et {n} autre{} : {list}", crate::i18n::s(n)), ("and {n} more: {list}")) };
    Notice { kind: Kind::Away, item: crate::i18n::plural(a.items.len(), tr!("objet reçu", "item received"), tr!("objets reçus", "items received")), icon: Icon::Archipelago, player: String::new(), place,
        count: a.seconds.map(duration).unwrap_or_default(), opened: 0, important: false, lines: lines.into_iter().map(|(l, n)| if n > 1 { Line { item: format!("{} ×{n}", l.item), ..l } } else { l }).collect() }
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
        count: if kind == Kind::Received { String::new() } else { count.into() }, opened: 0, important: e.important, lines: vec![] }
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
    Some(Notice { kind: Kind::Fallen, item, icon: Icon::Drawn(item_names::Shape::Heart, st::hex(0xF0565E)), player: String::new(), place, count: String::new(), opened: 0, important: false, lines: vec![] })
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
    if let Some((a, key)) = app.ext.ap_client.as_ref().and_then(|c| Some((c.take_absence()?, super::archipelago::seen_key(&app.ext.ap_seed, &c.slot_name)))) {
        // Asked at once: the game has not been given the items yet.
        let opens = view.and(app.tracker.as_ref()).map(|t| t.opens(a.items.iter().map(|(e, _)| e.item.clone()).collect()));
        app.ext.prefs.away = Some(Return { card: None, absence: a, key, opens, since: Instant::now() });
    }
    if let Some(mut r) = app.ext.prefs.away.take() {
        let answer = r.opens.as_ref().and_then(|o| o.try_recv().ok());
        // Without an answer, the card comes without that line.
        if r.card.is_none() && (answer.is_some() || r.opens.is_none() || r.since.elapsed() > Duration::from_secs(3)) {
            let opened = answer.unwrap_or(0);
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            super::away::keep(app, &r.key, &super::away::Past { at, opened, absence: r.absence.clone() });
            // A single item has its usual card, with its place.
            r.card = Some(match &r.absence.items[..] { [(one, _)] => item_notice(one.clone(), &[], ""), _ => Notice { opened, ..away_notice(&r.absence) } });
        }
        match r.card.take() {
            // The game can take a moment to be seen as running.
            Some(card) if app.ext.game_running => news.push(Msg::Show(card)),
            card => if r.since.elapsed() < Duration::from_secs(30) { app.ext.prefs.away = Some(Return { card, ..r }); }
        }
    }
    if let Some(c) = &app.ext.ap_client {
        news.extend(c.take_events().into_iter().map(|e| Msg::Show(item_notice(e, view.map(|v| v.rows.as_slice()).unwrap_or(&[]), &count))));
        news.extend(c.take_deaths().into_iter().filter_map(death_notice).map(Msg::Show));
    }
    if let Some((item, checks)) = app.ext.prefs.opened.take() { news.push(Msg::Unlocked { icon: item_names::icon_of_name(&item), item, checks }); }
    if let Some(n) = view.filter(|_| on).and_then(|v| stuck_notice(app, v)) { news.push(Msg::Show(n)); }
    if on { for m in news { app.ext.prefs.overlay.send(m); } }
}

/// The Longshot account folder the open game saves in.
pub fn saves_account(app: &App) -> Option<std::path::PathBuf> {
    match app.library.as_ref().and_then(|l| l.get_active()) {
        Some(p) => Some(std::path::PathBuf::from(p.saves())),
        None => crate::tracker::save_locations::longshot_account(if app.mods.is_empty() { None } else { Some(std::path::Path::new(&app.mods)) }),
    }
}

/// Before « Lancer le jeu »: a copy of the saves, the 5 latest kept.
pub fn before_launch(app: &mut App) {
    if !app.pref("pref_backup", true) { return; }
    let Some(lib) = app.library.clone() else { return };
    let Some(account) = saves_account(app).filter(|a| a.is_dir()) else { return };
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
            PlayEvent::Ended(code, notice) => {
                let was = app.ext.launching.take();
                app.status.clear();
                app.ext.game_checked = None;
                // Longshot 4.2's own exit codes; for the others, its own words.
                if was.is_some() { match code.unwrap_or(0) {
                    0 => {}
                    120 => app.error(tr!("Longshot ne trouve pas de fichier de jeu dans son profil. Vérifie le fichier du jeu (.nup) dans la page Configuration, puis relance.", "Longshot finds no game file in its profile. Check the game file (.nup) in the Setup page, then launch again.")),
                    123 => app.error(tr!("Longshot est déjà ouvert sur ce profil. Ferme le jeu, ou attends la fin de sa préparation, puis relance.", "Longshot is already running on this profile. Close the game, or wait until it is prepared, then launch again.")),
                    c if !notice.is_empty() => app.error(trf!("Longshot n'a pas démarré le jeu (code {c}). Son message : {notice}", "Longshot did not start the game (code {c}). Its message: {notice}")),
                    _ => app.error(trf!("Longshot s'est arrêté avant le démarrage du jeu (code {}). Ouvre le lanceur Longshot une fois pour voir le détail.", "Longshot stopped before the game started (code {}). Open the Longshot launcher once to see the details.", code.unwrap_or(-1))),
                } }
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
        ItemEvent { way, item: item.into(), ours, player: "Link".into(), location: "LLR Tower Chest".into(), location_ours: true, gid: gid.map(String::from), important: false }
    }

    #[test]
    fn the_unlock_sound_is_a_whole_short_wav() {
        let u32_at = |i: usize| u32::from_le_bytes(UNLOCK_SOUND[i..i + 4].try_into().unwrap()) as usize;
        assert_eq!((&UNLOCK_SOUND[..4], &UNLOCK_SOUND[8..12], u32_at(4) + 8), (&b"RIFF"[..], &b"WAVE"[..], UNLOCK_SOUND.len()));
        // u32_at(28): bytes per second.
        assert!(UNLOCK_SOUND.len() < u32_at(28) * 3);
    }

    #[test]
    fn stuck_is_told_once_each_time() {
        let (mut w, start) = (StuckWatch::default(), Instant::now());
        let mut at = |s: u64, stuck: bool| w.due(stuck, start + Duration::from_secs(s));
        // An item on its way opens something within a few seconds: nothing was said.
        assert!(!at(0, true) && !at(6, true) && !at(7, false) && !at(8, true) && !at(17, true));
        assert!(at(18, true));
        assert!(!at(19, true) && !at(4000, true));
        assert!(!at(4001, false) && !at(4002, true) && at(4012, true) && !at(4013, true));
    }

    #[test]
    fn the_card_of_the_return_sums_up() {
        let item = |name: &str, player: &str, needed| (ItemEvent { player: player.into(), ..event(Way::Received, name, true, None) }, needed);
        let a = Absence { seconds: Some(12_000), items: vec![item("Gold Skulltula Token", "Saria", true), item("Progressive Hookshot", "Saria", true), item("Rupees (20)", "Link", false), item("Zeldas Lullaby", "Link", true),
            item("Rupees (5)", "Link", false), item("Arrows (10)", "Link", false), item("Gold Skulltula Token", "Saria", true), item("Recovery Heart", "Saria", false)] };
        let n = away_notice(&a);
        assert_eq!((n.item.as_str(), n.count.as_str(), n.place.as_str()), ("8 objets reçus", "3 h 20", "et 4 autres : rubis, flèches, cœur"));
        assert_eq!(n.lines.iter().map(|l| (l.item.as_str(), l.player.as_str())).collect::<Vec<_>>(), [("Grappin", "Saria"), ("Berceuse de Zelda", "Link"), ("Skulltula d'or ×2", "Saria")]);
        assert_eq!([30, 60, 3600, 90_000, 172_800].map(duration), ["", "1 min", "1 h", "1 j 1 h", "2 j"]);
        // Nothing needed: the kinds alone. Too many needed: the last ones join the others.
        assert_eq!(away_notice(&Absence { items: a.items.iter().filter(|i| !i.1).cloned().collect(), seconds: None }).place, "rubis, flèches, cœur");
        let many = ["Boomerang", "Megaton Hammer", "Bow", "Slingshot", "Dins Fire", "Mirror Shield", "Iron Boots", "Hover Boots"].map(|i| item(i, "Link", true)).to_vec();
        let n = away_notice(&Absence { items: many, seconds: None });
        assert!(n.lines.len() == AWAY_LINES && n.place.starts_with("et 2 autres : "), "{}", n.place);
        crate::i18n::set_english(true);
        let n = away_notice(&a);
        assert_eq!((n.item.as_str(), n.count.as_str(), n.place.as_str()), ("8 items received", "3 h 20 min", "and 4 more: rupees, arrows, Recovery Heart"));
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
