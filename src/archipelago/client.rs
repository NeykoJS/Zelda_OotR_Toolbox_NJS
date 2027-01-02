//! Archipelago client of an installed OoT Remake seed (archipelago/client.py and receive.py).
//!
//! Sends the checks the tracker observes (save + running game, manual ticks included) as
//! `LocationChecks` and the goal as `StatusUpdate`. Items of this game found in other worlds
//! are handed to the running game one at a time: a Bool written in its memory starts the
//! item get the mod prepared (patching/ap_mailbox). The connection runs in one thread,
//! the hand-over in another; `update` and `say` only queue work for them.
use super::bridge::GAME;
use super::deathlink::{self, Death, DeathLink, LinkLife, News};
use super::deflate::Inflating;
use crate::catalog::hashing::murmur3;
use crate::patching::ap_mailbox::record_key;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 38281;
const MAX_MESSAGE: usize = 128 << 20;
const ITEMS_HANDLING: i64 = 0b111;
const CLIENT_GOAL: i64 = 30;
const RETRY_SECONDS: u64 = 5;
const FATAL_REFUSALS: [&str; 5] = ["InvalidSlot", "InvalidGame", "IncompatibleVersion", "InvalidPassword", "InvalidItemsHandling"];
const LOG_LINES: usize = 300;
/// The one request whose answer counts the checks of every player.
const STATUS_COMMAND: &str = "!status";
/// Everyone sees that request in the chat: never more often, even on a line that keeps dropping.
const STATUS_EVERY: Duration = Duration::from_secs(60);
const SLOT_GROUP: i64 = 2;

/// Configuration that no retry can fix (wrong seed, slot, password...).
#[derive(Debug)]
pub struct ClientError(pub String);
impl std::fmt::Display for ClientError { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(&self.0) } }
impl std::error::Error for ClientError {}

/// (slot name, gid -> location id, seed key) of an installed Archipelago seed.
pub fn archipelago_info(manifest: &Value) -> Result<(String, HashMap<String, i64>, Option<String>), ClientError> {
    let info = manifest.get("archipelago").filter(|v| v.is_object());
    let patch = manifest.get("settings").and_then(|s| s.get("archipelago")).cloned().unwrap_or(Value::Null);
    let ids = info.and_then(|i| i.get("location_ids")).and_then(|v| v.as_object()).filter(|m| !m.is_empty())
        .ok_or_else(|| ClientError(tr!("Cette seed n'a pas été créée depuis un patch Archipelago (.aprmk).", "This seed was not made from an Archipelago patch (.aprmk).").into()))?;
    let slot = info.and_then(|i| i.get("slot_name")).and_then(|v| v.as_str()).filter(|s| !s.is_empty())
        .or_else(|| patch.get("slot_name").and_then(|v| v.as_str())).unwrap_or("").to_string();
    let ids = ids.iter().filter_map(|(g, v)| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).map(|i| (g.clone(), i))).collect();
    Ok((slot, ids, patch.get("seed_key").and_then(|v| v.as_str()).map(String::from)))
}

/// WebSocket URLs to try for an address typed by the player (secure first).
pub fn server_urls(address: &str) -> Result<Vec<String>, ClientError> {
    let mut address = address.trim();
    if address.is_empty() { return Err(ClientError(tr!("Entre l'adresse du serveur (par exemple archipelago.gg:38281).", "Enter the server address (for example archipelago.gg:38281).").into())); }
    if let Some(rest) = address.strip_prefix("/connect ") { address = rest.trim(); }
    if address.contains("://") { return Ok(vec![address.to_string()]); }
    let tail = address.rsplit(']').next().unwrap_or(address);
    let host = if tail.contains(':') { address.to_string() } else { format!("{address}:{DEFAULT_PORT}") };
    Ok(vec![format!("wss://{host}"), format!("ws://{host}")])
}

/// Which observed checks the server still has to learn.
#[derive(Default)]
pub struct LocationReporter { location_ids: HashMap<String, i64>, pub server_checked: HashSet<i64>, sent: HashSet<i64> }

impl LocationReporter {
    pub fn new(location_ids: HashMap<String, i64>) -> Self { LocationReporter { location_ids, ..Default::default() } }
    pub fn reset_connection(&mut self, checked: impl IntoIterator<Item = i64>) { self.server_checked = checked.into_iter().collect(); self.sent.clear(); }
    pub fn pending(&self, completed: &HashSet<String>) -> Vec<i64> {
        let ids: BTreeSet<i64> = completed.iter().filter_map(|g| self.location_ids.get(g).copied()).collect();
        ids.into_iter().filter(|i| !self.server_checked.contains(i) && !self.sent.contains(i)).collect()
    }
    pub fn counts(&self, completed: &HashSet<String>) -> (usize, usize) {
        let mut done: HashSet<i64> = completed.iter().filter_map(|g| self.location_ids.get(g).copied()).collect();
        done.extend(self.server_checked.iter().copied());
        (done.len(), self.location_ids.len())
    }
}

// ------------------------------------------------------------------ hand-over (receive.py)
const DELIVERY_RETRY: f64 = 8.0;
const MAX_SIGNALS: u32 = 5;
const ASIDE_SECONDS: f64 = 60.0;

/// Which item to signal now (pure: no game access).
pub struct Deliverer {
    pub records: HashMap<String, Value>,
    pub recv: HashMap<String, u32>,
    got: HashMap<String, u32>,
    in_flight: Option<String>,
    sent_at: f64,
    signals: HashMap<String, u32>,
    pub aside: Vec<(String, f64)>,
    newly_stuck: Vec<String>,
}

impl Deliverer {
    pub fn new(records: &[Value]) -> Self {
        let records: HashMap<String, Value> = records.iter().map(|r| (r["key"].as_str().unwrap_or("").to_string(), r.clone())).collect();
        let recv = records.iter().map(|(k, r)| (k.clone(), murmur3(r["recv"].as_str().unwrap_or("")))).collect();
        let got = records.iter().map(|(k, r)| (k.clone(), murmur3(r["got"].as_str().unwrap_or("")))).collect();
        Deliverer { records, recv, got, in_flight: None, sent_at: 0.0, signals: HashMap::new(), aside: vec![], newly_stuck: vec![] }
    }
    fn aside_until(&self, key: &str) -> Option<f64> { self.aside.iter().find(|(k, _)| k == key).map(|(_, t)| *t) }
    pub fn pending(&self, keys: &[String], bools: &HashMap<u32, bool>) -> Vec<String> {
        let mut seen = HashSet::new();
        keys.iter().filter(|k| self.records.contains_key(*k) && bools.get(&self.got[*k]) == Some(&false) && seen.insert((*k).clone())).cloned().collect()
    }
    fn set_aside(&mut self, key: &str, now: f64) {
        self.aside.retain(|(k, _)| k != key);
        self.aside.push((key.to_string(), now + ASIDE_SECONDS));
        self.signals.insert(key.to_string(), 0);
        self.newly_stuck.push(key.to_string());
        if self.in_flight.as_deref() == Some(key) { self.in_flight = None; }
    }
    pub fn step(&mut self, keys: &[String], bools: &HashMap<u32, bool>, now: f64) -> Option<String> {
        let pending = self.pending(keys, bools);
        self.aside.retain(|(k, _)| pending.contains(k));
        if self.in_flight.as_ref().map(|k| !pending.contains(k)).unwrap_or(false) { self.in_flight = None; }
        if pending.is_empty() { return None; }
        if self.in_flight.is_some() && now - self.sent_at < DELIVERY_RETRY { return None; }
        if pending.iter().any(|k| bools.get(&self.recv[k]) == Some(&true)) { return None; }
        let mut ready: Vec<String> = pending.iter().filter(|k| self.aside_until(k).is_none()).cloned().collect();
        ready.extend(pending.iter().filter(|k| self.aside_until(k).map(|t| now >= t).unwrap_or(false)).cloned());
        let head = ready.first()?.clone();
        if *self.signals.get(&head).unwrap_or(&0) >= MAX_SIGNALS {
            self.set_aside(&head, now);
            return self.step(keys, bools, now);
        }
        self.aside.retain(|(k, _)| *k != head);
        *self.signals.entry(head.clone()).or_insert(0) += 1;
        self.in_flight = Some(head.clone());
        self.sent_at = now;
        Some(head)
    }
    pub fn take_stuck(&mut self) -> Vec<Value> { std::mem::take(&mut self.newly_stuck).into_iter().filter_map(|k| self.records.get(&k).cloned()).collect() }
}

/// The running game's Bools: its memory, or a simulated game (dev_sim).
pub trait GameMemory: Send {
    fn bools(&mut self) -> Result<HashMap<u32, bool>, String>;
    fn set(&mut self, key: u32, value: bool) -> Result<bool, String>;
}
impl GameMemory for crate::tracker::live_memory::LiveGameData {
    fn bools(&mut self) -> Result<HashMap<u32, bool>, String> { self.read_snapshot().map(|s| s.bools).map_err(|e| e.0) }
    fn set(&mut self, key: u32, value: bool) -> Result<bool, String> { self.set_bool(key, value).map_err(|e| e.0) }
}

/// Deliverer bound to the running game.
pub struct LiveDelivery {
    records: Vec<Value>,
    signal: Option<u32>,
    marker: u32,
    pub deliverer: Deliverer,
    live: Box<dyn GameMemory>,
    start: Instant,
    /// Clock multiplier (1, faster in simulations).
    pub speed: f64,
}

impl LiveDelivery {
    pub fn new(manifest: &Value, live: Box<dyn GameMemory>) -> Self {
        let mailbox = manifest.get("skips").and_then(|s| s.get("ap_mailbox")).cloned().unwrap_or(Value::Null);
        let records: Vec<Value> = mailbox.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let signal = mailbox.get("signal").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(murmur3);
        let marker = murmur3(&crate::randomizer::randomizer_core::save_marker(manifest));
        LiveDelivery { deliverer: Deliverer::new(&records), records, signal, marker, live, start: Instant::now(), speed: 1.0 }
    }

    /// One turn: (status, waiting, record signalled).
    pub fn step(&mut self, keys: &[String]) -> (String, usize, Option<Value>) {
        if self.records.is_empty() { return (tr!("cette seed ne reçoit aucun objet des autres mondes", "this seed receives no items from other worlds").into(), 0, None); }
        let mut bools = match self.live.bools() { Ok(b) => b, Err(e) => return (trf!("jeu pas joignable ({e})", "game out of reach ({e})"), 0, None) };
        if bools.get(&self.marker) != Some(&true) { return (tr!("aucune sauvegarde de cette seed chargée", "no save of this seed loaded").into(), 0, None); }
        let waiting = self.deliverer.pending(keys, &bools).len();
        if let Some(signal) = self.signal {
            if bools.get(&signal) != Some(&false) { return (tr!("en attente de la boîte aux lettres du jeu", "waiting for the game's mailbox").into(), waiting, None); }
            for flag in self.deliverer.recv.values() { bools.insert(*flag, false); }
        }
        let key = self.deliverer.step(keys, &bools, self.start.elapsed().as_secs_f64() * self.speed);
        let mut status = if waiting > 0 { trf!("{waiting} objet(s) à donner", "{waiting} item(s) to give") } else { tr!("tous les objets reçus sont dans le jeu", "all received items are in the game").into() };
        if !self.deliverer.aside.is_empty() { status += &trf!(" ({} mis de côté : pas encore pris, réessayé plus tard)", " ({} set aside: not taken yet, tried again later)", self.deliverer.aside.len()); }
        let Some(key) = key else { return (status, waiting, None) };
        let recv = self.deliverer.recv[&key];
        let written = self.live.set(recv, true).and_then(|_| match self.signal { Some(s) => self.live.set(s, true), None => Ok(true) });
        if let Err(e) = written { return (trf!("impossible de signaler l'objet ({e})", "could not announce the item ({e})"), waiting, None); }
        (status, waiting, self.deliverer.records.get(&key).cloned())
    }
}

// ------------------------------------------------------------------ shared state
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way { Sent, Received, Own }

/// An item that went from one world to another (or was found in ours), for the in-game notifications.
#[derive(Clone, PartialEq, Debug)]
pub struct ItemEvent {
    pub way: Way,
    /// Name in its own game, and whether that game is ours.
    pub item: String,
    pub ours: bool,
    /// Who gets it (Sent) or who found it (Received; empty: the server itself).
    pub player: String,
    pub location: String,
    pub location_ours: bool,
    /// The tracker's check, when it was found in our world.
    pub gid: Option<String>,
}

/// A line of the messages, and where the players' names stand in it.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct LogLine {
    pub text: String,
    /// (bytes of the name, slot of the player), in the order of the text.
    pub names: Vec<(std::ops::Range<usize>, i64)>,
}

impl LogLine {
    fn with(mut self, text: &str) -> Self { self.text += text; self }
    fn player(mut self, name: &str, slot: i64) -> Self {
        let start = self.text.len();
        self.text += name;
        self.names.push((start..self.text.len(), slot));
        self
    }
}
impl std::ops::Deref for LogLine { type Target = str; fn deref(&self) -> &str { &self.text } }
impl std::fmt::Display for LogLine { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(&self.text) } }
impl From<String> for LogLine { fn from(text: String) -> Self { LogLine { text, names: vec![] } } }
impl From<&str> for LogLine { fn from(text: &str) -> Self { text.to_string().into() } }

const EVENTS: usize = 400;
/// The list of everything already received comes right after the connection.
const HISTORY: Duration = Duration::from_secs(3);

#[derive(Default)]
struct State {
    events: VecDeque<ItemEvent>,
    /// Received items already told, over every connection of this client.
    told: usize,
    first_list: Option<Instant>,
    joined: bool,
    status: String,
    connected: bool,
    fatal: bool,
    log: VecDeque<LogLine>,
    log_count: usize,
    received: Vec<Value>,
    slot: Option<i64>,
    team: Option<i64>,
    players: HashMap<i64, String>,
    slot_info: HashMap<i64, Value>,
    names: HashMap<String, (HashMap<i64, String>, HashMap<i64, String>)>,
    reporter: LocationReporter,
    outbox: VecDeque<Value>,
    completed: HashSet<String>,
    goal: bool,
    goal_sent: bool,
    delivery_status: String,
    waiting: usize,
    encrypted: bool,
    /// Checks (done, total) of the players: counted once by the server, then kept up to date with
    /// the items it announces.
    progress: HashMap<i64, (usize, usize)>,
    /// Last known state of the players (0 away, 5 connected, 10 ready, 20 playing, 30 finished).
    presence: HashMap<i64, i64>,
    status_wanted: bool,
    status_sent: Option<Instant>,
    /// Our own request is under way: its answer stays out of the messages.
    status_waited: bool,
    hint_points: i64,
    hint_percent: i64,
    /// DeathLink: what the game was made with, what the server knows, the deaths to pass to the game and to tell.
    death_link: bool,
    death_tag: bool,
    deaths: VecDeque<Death>,
    /// Times of the deaths we sent: the server gives them back to us too.
    deaths_sent: VecDeque<f64>,
    death_news: VecDeque<News>,
}

/// Checks (done, total) on a line of the server's `!status`: « Neyko has 1 connection. (3/439) ».
fn status_counts(line: &str) -> Option<(usize, usize)> {
    let (done, total) = line.trim_end().strip_suffix(')')?.rsplit_once('(')?.1.split_once('/')?;
    Some((done.parse().ok()?, total.parse().ok()?))
}

impl State {
    /// The line of a death, with its player marked when they are one of ours.
    fn death_line(&self, d: &Death, after: &str) -> LogLine {
        let slot = self.slot_named(&d.source);
        let slot = if slot > 0 { slot } else { self.players.iter().find(|(_, n)| **n == d.source).map(|(s, _)| *s).unwrap_or(0) };
        let who = if d.source.is_empty() { tr!("Un joueur", "A player") } else { &d.source };
        LogLine::from("DeathLink : ").player(who, slot).with(tr!(" est mort", " died")).with(after).with(&if d.told().is_empty() { String::new() } else { format!(" ({})", d.told()) })
    }
    /// A death passed on by the server: kept for the game, unless it is our own coming back.
    fn hear_death(&mut self, data: &Value) {
        let time = data["time"].as_f64().unwrap_or(0.0);
        if !self.death_link || self.deaths_sent.iter().any(|t| (t - time).abs() < 0.001) { return; }
        let text = |k: &str| data[k].as_str().unwrap_or("").trim().chars().take(200).collect::<String>();
        let death = Death { source: text("source"), cause: text("cause") };
        self.deaths.push_back(death);
        if self.deaths.len() > 20 { self.deaths.pop_front(); }
    }
    /// Link's story of this turn: to the server, to the messages and to the notifications.
    fn tell_death(&mut self, news: News, slot_name: &str) {
        match &news {
            News::Died => {
                if !(self.connected && self.death_tag) { return; }
                let time = deathlink::clock();
                self.deaths_sent.push_back(time);
                if self.deaths_sent.len() > 20 { self.deaths_sent.pop_front(); }
                self.outbox.push_back(json!({"cmd": "Bounce", "tags": [deathlink::TAG], "data": {"time": time, "source": slot_name, "cause": Death::cause_of(slot_name)}}));
                self.log(tr!("DeathLink : Link est mort, les autres joueurs qui l'ont activé meurent aussi.", "DeathLink: Link died, the other players who turned it on die too."));
            }
            News::Followed(d) => { let line = self.death_line(d, tr!(", Link aussi", ", and so did Link")); self.log(line); }
            News::Down(d) => { let line = self.death_line(d, tr!(", Link était déjà à terre", ", Link was already down")); self.log(line); }
            News::Dropped(d) => { let line = self.death_line(d, tr!(", sans effet sur Link : il n'était pas en jeu, ou le mod « Toolbox : DeathLink » n'est pas autorisé dans Longshot", ", with no effect on Link: he was not in play, or the “Toolbox: DeathLink” mod is not allowed in Longshot")); self.log(line); }
        }
        self.death_news.push_back(news);
        if self.death_news.len() > 20 { self.death_news.pop_front(); }
    }
    fn is_group(&self, slot: i64) -> bool { self.slot_info.get(&slot).and_then(|i| i["type"].as_i64()) == Some(SLOT_GROUP) }
    fn read_status(&mut self, text: &str) {
        for line in text.lines() {
            let Some(counts) = status_counts(line) else { continue };
            // The longest name first: « Link has » must not take the line of « Link has more ».
            let slot = self.players.iter().filter(|(_, name)| line.strip_prefix(name.as_str()).is_some_and(|r| r.starts_with(" has "))).max_by_key(|(_, name)| name.len()).map(|(s, _)| *s);
            if let Some(slot) = slot { self.progress.insert(slot, counts); }
        }
    }
    /// An item announced to everyone is one more check done by its finder.
    fn count_check(&mut self, item: &Value) {
        if let Some((done, total)) = item["player"].as_i64().and_then(|p| self.progress.get_mut(&p)) { *done = (*done + 1).min(*total); }
    }
    fn read_presence(&mut self, key: &str, value: &Value) {
        let Some(slot) = key.strip_prefix("_read_client_status_").and_then(|k| k.rsplit_once('_')).and_then(|(_, s)| s.parse().ok()) else { return };
        self.presence.insert(slot, value.as_i64().unwrap_or(0));
    }
    fn player_list(&self) -> Vec<PlayerState> {
        let mut list: Vec<PlayerState> = self.players.iter().filter(|(slot, _)| !self.is_group(**slot)).map(|(slot, name)| PlayerState {
            slot: *slot, name: name.clone(), game: self.slot_info.get(slot).and_then(|i| i["game"].as_str()).unwrap_or("").to_string(),
            // Our own count includes what the server is about to learn.
            checks: if Some(*slot) == self.slot { Some(self.reporter.counts(&self.completed)) } else { self.progress.get(slot).copied() },
            presence: match self.presence.get(slot) { Some(30) => Presence::Finished, Some(0) => Presence::Away, Some(_) => Presence::Here, None => Presence::Unknown },
        }).collect();
        list.sort_by_key(|p| p.slot);
        list
    }
    fn log(&mut self, text: impl Into<LogLine>) {
        self.log.push_back(text.into());
        if self.log.len() > LOG_LINES { self.log.pop_front(); }
        self.log_count += 1;
    }
    /// The slot of a player known by the name of their slot (the seed's files say no more).
    fn slot_named(&self, name: &str) -> i64 { self.slot_info.iter().find(|(_, i)| i["name"].as_str() == Some(name)).map(|(s, _)| *s).unwrap_or(0) }
    /// The server's message, with its players marked. A chat line only says who speaks beside its text.
    fn message(&self, packet: &Value) -> LogLine {
        let mut line = LogLine::default();
        for part in packet["data"].as_array().into_iter().flatten() {
            let raw = match &part["text"] { Value::String(t) => t.clone(), Value::Null => String::new(), v => v.to_string() };
            let id = raw.parse::<i64>().unwrap_or(0);
            line = match part["type"].as_str().unwrap_or("text") {
                "player_id" => line.player(&self.name("player", id, None), id),
                "item_id" => line.with(&self.name("item", id, part["player"].as_i64())),
                "location_id" => line.with(&self.name("location", id, part["player"].as_i64())),
                _ => line.with(&raw),
            };
        }
        if let (true, Some(slot)) = (line.names.is_empty(), packet["slot"].as_i64()) {
            if let Some(name) = self.players.get(&slot).filter(|n| !n.is_empty() && line.starts_with(n.as_str())) { line.names.push((0..name.len(), slot)); }
        }
        line
    }
    fn name(&self, kind: &str, value: i64, player: Option<i64>) -> String {
        if kind == "player" {
            return self.players.get(&value).cloned().or_else(|| self.slot_info.get(&value).and_then(|i| i["name"].as_str()).map(String::from))
                .unwrap_or_else(|| trf!("Joueur {value}", "Player {value}"));
        }
        let game = player.and_then(|p| self.slot_info.get(&p)).and_then(|i| i["game"].as_str()).unwrap_or(GAME);
        let table = self.names.get(game).map(|(items, locations)| if kind == "item" { items } else { locations });
        table.and_then(|t| t.get(&value)).cloned().unwrap_or_else(|| format!("{kind} {value}"))
    }
    fn game(&self, player: i64) -> &str { self.slot_info.get(&player).and_then(|i| i["game"].as_str()).unwrap_or(GAME) }
    fn event(&mut self, way: Way, item: &Value, receiver: i64) {
        let finder = item["player"].as_i64().unwrap_or(0);
        let location = item["location"].as_i64().unwrap_or(-1);
        let known = finder > 0 && location >= 0;
        let ours = Some(finder) == self.slot;
        self.events.push_back(ItemEvent {
            way, item: self.name("item", item["item"].as_i64().unwrap_or(0), Some(receiver)), ours: self.game(receiver) == GAME,
            player: match way { Way::Sent => self.name("player", receiver, None), Way::Received if known => self.name("player", finder, None), _ => String::new() },
            location: if known { self.name("location", location, Some(finder)) } else { String::new() }, location_ours: self.game(finder) == GAME,
            gid: if ours { self.reporter.location_ids.iter().find(|(_, i)| **i == location).map(|(g, _)| g.clone()) } else { None },
        });
        if self.events.len() > EVENTS { self.events.pop_front(); }
    }
    /// Tell the received items not told yet; those of before this client are history.
    fn tell_received(&mut self) {
        if self.first_list.take().is_some_and(|t| t.elapsed() < HISTORY) { self.told = self.told.max(self.received.len()); return; }
        let Some(slot) = self.slot else { return };
        for item in self.received.get(self.told..).unwrap_or(&[]).to_vec() { if item["player"].as_i64() != Some(slot) { self.event(Way::Received, &item, slot); } }
        self.told = self.told.max(self.received.len());
    }
    fn received_keys(&self) -> Vec<String> {
        self.received.iter().filter_map(|e| {
            let location = e["location"].as_i64().unwrap_or(-1);
            if location < 0 { return None; }
            let finder = e["player"].as_i64().unwrap_or(0);
            let info = self.slot_info.get(&finder);
            let player = info.and_then(|i| i["name"].as_str()).unwrap_or("");
            let game = info.and_then(|i| i["game"].as_str()).unwrap_or("");
            let loc = self.names.get(game).and_then(|(_, l)| l.get(&location)).cloned().unwrap_or_default();
            Some(record_key(player, &loc))
        }).collect()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Presence { Unknown, Away, Here, Finished }

/// A player of the team, as the page shows them.
#[derive(Clone, PartialEq, Debug)]
pub struct PlayerState {
    pub slot: i64,
    pub name: String,
    pub game: String,
    /// Checks (done, total); None until the server has counted them.
    pub checks: Option<(usize, usize)>,
    pub presence: Presence,
}

pub struct Summary {
    pub status: String,
    pub connected: bool,
    pub fatal: bool,
    pub checks: usize,
    pub total: usize,
    pub received: usize,
    pub from_other_worlds: usize,
    pub delivery: String,
    pub goal: bool,
    pub log: Vec<LogLine>,
    pub log_count: usize,
    /// Every player of the team; slot is ours.
    pub players: Vec<PlayerState>,
    pub slot: Option<i64>,
    pub waiting: usize,
    /// (points of a hint, points we have).
    pub hint: (i64, i64),
}

type Notify = Arc<dyn Fn() + Send + Sync>;

/// One connection to one slot.
pub struct ArchipelagoClient {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    pub slot_name: String,
}

impl ArchipelagoClient {
    pub fn start(manifest: &Value, address: &str, password: &str, slot: &str, on_change: Notify) -> Result<Self, ClientError> {
        let (mut slot_name, location_ids, seed_key) = archipelago_info(manifest)?;
        if !slot.trim().is_empty() { slot_name = slot.trim().to_string(); }
        if slot_name.is_empty() { return Err(ClientError(tr!("Nom du joueur inconnu : entre-le.", "Unknown player name: enter it.").into())); }
        let urls = server_urls(address)?;
        let state = Arc::new(Mutex::new(State { status: tr!("Pas connecté", "Not connected").into(), reporter: LocationReporter::new(location_ids), ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let net = Network { state: state.clone(), stop: stop.clone(), on_change: on_change.clone(), urls, password: password.to_string(),
            slot_name: slot_name.clone(), seed_key, uuid: uuid::Uuid::new_v4().simple().to_string() };
        std::thread::Builder::new().name("archipelago".into()).spawn(move || net.run()).map_err(|e| ClientError(e.to_string()))?;
        let notify_deaths = on_change.clone();
        if cfg!(windows) {
            let (st, sp, notify) = (state.clone(), stop.clone(), on_change);
            let mut delivery = LiveDelivery::new(manifest, Box::new(crate::tracker::live_memory::LiveGameData::default()));
            std::thread::Builder::new().name("archipelago-items".into()).spawn(move || {
                while !sp.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_secs(1));
                    let (connected, keys) = { let s = st.lock().unwrap(); (s.connected, s.received_keys()) };
                    if !connected { continue; }
                    let (status, waiting, record) = delivery.step(&keys);
                    let stuck = delivery.deliverer.take_stuck();
                    let mut s = st.lock().unwrap();
                    s.delivery_status = status;
                    s.waiting = waiting;
                    for item in stuck {
                        let from = item["player"].as_str().unwrap_or("");
                        let line = LogLine::from(item["item"].as_str().unwrap_or("")).with(tr!(" (de ", " (from ")).player(from, s.slot_named(from))
                            .with(tr!(") n'a pas été pris par le jeu : mis de côté, les suivants passent ; réessayé dans une minute.", ") was not taken by the game: set aside so the next ones can go through, tried again in a minute."));
                        s.log(line);
                    }
                    if let Some(r) = record {
                        let from = r["player"].as_str().unwrap_or("");
                        let line = LogLine::from(tr!("Remise de ", "Delivering ")).with(r["item"].as_str().unwrap_or("")).with(tr!(" (de ", " (from ")).player(from, s.slot_named(from)).with(tr!(") dans le jeu…", ") to the game…"));
                        s.log(line);
                    }
                    drop(s);
                    notify();
                }
            }).map_err(|e| ClientError(e.to_string()))?;
        }
        let client = ArchipelagoClient { state, stop, slot_name };
        if cfg!(windows) { client.follow_deaths(manifest, Box::new(crate::tracker::live_memory::LiveGameData::default()), notify_deaths)?; }
        Ok(client)
    }

    /// The thread between the game and the DeathLink; it leaves the game alone while that is off.
    pub fn follow_deaths(&self, manifest: &Value, mut game: Box<dyn LinkLife>, on_change: Notify) -> Result<(), ClientError> {
        let marker = murmur3(&crate::randomizer::randomizer_core::save_marker(manifest));
        let (state, stop, slot_name) = (self.state.clone(), self.stop.clone(), self.slot_name.clone());
        std::thread::Builder::new().name("archipelago-deaths".into()).spawn(move || {
            let (mut link, start) = (DeathLink::default(), Instant::now());
            let mut was_on = false;
            loop {
                let over = stop.load(Ordering::Relaxed);
                let (on, heard) = { let mut s = state.lock().unwrap(); (s.death_link && s.connected && !over, std::mem::take(&mut s.deaths)) };
                // Turned off: one last turn without any request, which cleans the counter.
                if !on && was_on { link.forget(); }
                if on || was_on {
                    let now = start.elapsed().as_secs_f64();
                    if on { for d in heard { link.hear(d, now); } }
                    let (ask, news) = link.step(game.look(marker).unwrap_or(None), now);
                    if let Some(value) = ask { let _ = game.ask(value); }
                    if on && !news.is_empty() {
                        let mut s = state.lock().unwrap();
                        for n in news { s.tell_death(n, &slot_name); }
                        drop(s);
                        on_change();
                    }
                }
                was_on = on;
                if over { return; }
                std::thread::sleep(Duration::from_secs_f64(deathlink::LOOK));
            }
        }).map(|_| ()).map_err(|e| ClientError(e.to_string()))
    }

    /// Whether this game was made with the DeathLink; the server learns it at the next network turn.
    pub fn set_death_link(&self, on: bool) { self.state.lock().unwrap().death_link = on; }

    /// Deaths shared since the last call.
    pub fn take_deaths(&self) -> Vec<News> { self.state.lock().unwrap().death_news.drain(..).collect() }

    /// Items sent, received or found since the last call.
    pub fn take_events(&self) -> Vec<ItemEvent> { self.state.lock().unwrap().events.drain(..).collect() }

    /// Whether the server will tell what this check held (connected, and one of the seed's checks).
    pub fn tells(&self, gid: &str) -> bool { let s = self.state.lock().unwrap(); s.connected && s.reporter.location_ids.contains_key(gid) }

    pub fn stop(&self) { self.stop.store(true, Ordering::Relaxed); }

    /// Latest observed checks (tracker gids) and goal flag; sent at the next network turn.
    pub fn update(&self, completed: &HashSet<String>, goal: bool) {
        let mut s = self.state.lock().unwrap();
        if s.completed != *completed { s.completed = completed.clone(); }
        s.goal = s.goal || goal;
    }

    /// Chat message or server command (`!hint`, `!release`...).
    pub fn say(&self, text: &str) {
        if !text.trim().is_empty() { self.state.lock().unwrap().outbox.push_back(json!({"cmd": "Say", "text": text.trim()})); }
    }

    /// How many copies of each of our items the server has given us (ours included).
    pub fn owned_items(&self) -> HashMap<String, usize> {
        let s = self.state.lock().unwrap();
        let mut owned = HashMap::new();
        for i in &s.received { *owned.entry(s.name("item", i["item"].as_i64().unwrap_or(0), s.slot)).or_insert(0) += 1; }
        owned
    }

    /// Reception keys of every item the server has given us so far.
    pub fn received_keys(&self) -> Vec<String> { self.state.lock().unwrap().received_keys() }

    /// Why the connection is over for good, if it is.
    pub fn fatal(&self) -> Option<String> { let s = self.state.lock().unwrap(); s.fatal.then(|| s.status.clone()) }

    pub fn summary(&self) -> Summary {
        let s = self.state.lock().unwrap();
        let (checks, total) = s.reporter.counts(&s.completed);
        let remote = s.received.iter().filter(|i| i["player"].as_i64() != s.slot).count();
        Summary { status: s.status.clone(), connected: s.connected, fatal: s.fatal, checks, total, received: s.received.len(), from_other_worlds: remote,
            delivery: if cfg!(windows) { s.delivery_status.clone() } else { tr!("les objets ne sont pas donnés au jeu sur ce système", "items cannot be given to the game on this system").into() },
            goal: s.goal_sent, log: s.log.iter().cloned().collect(), log_count: s.log_count,
            players: s.player_list(),
            slot: s.slot, waiting: s.waiting,
            hint: (if s.hint_percent > 0 { (s.hint_percent * total as i64 / 100).max(1) } else { 0 }, s.hint_points) }
    }
}

impl Drop for ArchipelagoClient { fn drop(&mut self) { self.stop(); } }

// ------------------------------------------------------------------ network
type Socket = tungstenite::WebSocket<Inflating<Box<dyn Stream>>>;
trait Stream: std::io::Read + std::io::Write {}
impl<T: std::io::Read + std::io::Write> Stream for T {}

fn secure(host: &str, tcp: TcpStream) -> Result<rustls::StreamOwned<rustls::ClientConnection, TcpStream>, String> {
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    #[allow(deprecated)] // The very configuration tungstenite makes for its own TLS connections.
    let config = rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let session = rustls::ClientConnection::new(Arc::new(config), name).map_err(|e| e.to_string())?;
    Ok(rustls::StreamOwned::new(session, tcp))
}

struct Network {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    on_change: Notify,
    urls: Vec<String>,
    password: String,
    slot_name: String,
    seed_key: Option<String>,
    uuid: String,
}

enum Failure { Fatal(String), Retry(String) }

impl Network {
    fn set_status(&self, text: &str, connected: Option<bool>, fatal: Option<bool>) {
        {
            let mut s = self.state.lock().unwrap();
            s.status = text.to_string();
            if let Some(c) = connected { s.connected = c; }
            if let Some(f) = fatal { s.fatal = f; }
            s.log(text);
        }
        (self.on_change)();
    }

    fn run(self) {
        while !self.stop.load(Ordering::Relaxed) {
            match self.session() {
                Ok(()) => {}
                Err(Failure::Fatal(m)) => { self.set_status(&m, Some(false), Some(true)); return; }
                Err(Failure::Retry(m)) => self.set_status(&trf!("Déconnecté ({m}) ; nouvel essai dans {RETRY_SECONDS} s", "Disconnected ({m}); trying again in {RETRY_SECONDS} s"), Some(false), None),
            }
            for _ in 0..RETRY_SECONDS * 10 { if self.stop.load(Ordering::Relaxed) { break; } std::thread::sleep(Duration::from_millis(100)); }
        }
        self.set_status(tr!("Déconnecté", "Disconnected"), Some(false), None);
    }

    fn connect(url: &str) -> Result<(Socket, TcpStream), String> {
        use tungstenite::client::IntoClientRequest;
        let mut request = url.into_client_request().map_err(|e| e.to_string())?;
        request.headers_mut().insert("Sec-WebSocket-Extensions", tungstenite::http::HeaderValue::from_static(super::deflate::OFFER));
        let uri = request.uri().clone();
        let host = uri.host().ok_or(tr!("adresse sans hôte", "address without a host"))?.trim_start_matches('[').trim_end_matches(']').to_string();
        let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("wss") { 443 } else { 80 });
        let addr = (host.as_str(), port).to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or(tr!("adresse introuvable", "address not found"))?;
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| e.to_string())?;
        tcp.set_read_timeout(Some(Duration::from_secs(10))).ok();
        tcp.set_write_timeout(Some(Duration::from_secs(10))).ok();
        let handle = tcp.try_clone().map_err(|e| e.to_string())?;
        let mut config = tungstenite::protocol::WebSocketConfig::default();
        config.max_message_size = Some(MAX_MESSAGE);
        config.max_frame_size = Some(MAX_MESSAGE);
        let stream: Box<dyn Stream> = if uri.scheme_str() == Some("wss") { Box::new(secure(&host, tcp)?) } else { Box::new(tcp) };
        let (socket, _) = tungstenite::client::client_with_config(request, Inflating::new(stream, MAX_MESSAGE), Some(config)).map_err(|e| format!("{e:?}|{e}"))?;
        Ok((socket, handle))
    }

    fn open(&self) -> Result<(Socket, TcpStream), Failure> {
        let secure = self.urls[0].starts_with("wss://");
        self.set_status(&trf!("Connexion à {}…", "Connecting to {}…", self.urls[0]), None, None);
        match Self::connect(&self.urls[0]) {
            Ok(s) => { self.state.lock().unwrap().encrypted = secure; return Ok(s); }
            Err(e) => {
                let shown = e.split_once('|').map(|(_, d)| d.to_string()).unwrap_or(e.clone());
                if e.contains("InvalidCertificate") || e.to_lowercase().contains("certificate") {
                    return Err(Failure::Fatal(trf!("Vérification du certificat TLS échouée pour {} : {shown}. Connexion arrêtée, aucune donnée de connexion envoyée. \
                        Vérifie l'heure de l'ordinateur, mets à jour l'application et les certificats du système, et regarde si un VPN ou un antivirus filtre le HTTPS.", "TLS certificate check failed for {}: {shown}. Connection stopped, no login data was sent. \
                        Check your computer's clock, update the app and the system certificates, and see whether a VPN or antivirus is filtering HTTPS.", self.urls[0])));
                }
                let lower = e.to_lowercase();
                let tls_or_reset = lower.contains("tls") || lower.contains("reset") || lower.contains("eof") || lower.contains("http") || lower.contains("corrupt") || lower.contains("peer");
                if self.urls.len() < 2 || !tls_or_reset { return Err(Failure::Retry(shown)); }
            }
        }
        if !self.password.is_empty() {
            return Err(Failure::Fatal(trf!("Ce serveur ne gère pas le chiffrement : le mot de passe partirait en clair. Tape ws://{} pour te connecter quand même.", "This server does not support encryption: the password would be sent in the clear. Type ws://{} to connect anyway.",
                &self.urls[1]["ws://".len()..])));
        }
        self.set_status(&trf!("Connexion à {} (non chiffrée)…", "Connecting to {} (not encrypted)…", self.urls[1]), None, None);
        let s = Self::connect(&self.urls[1]).map_err(|e| Failure::Retry(e.split_once('|').map(|(_, d)| d.to_string()).unwrap_or(e)))?;
        self.state.lock().unwrap().encrypted = false;
        Ok(s)
    }

    fn session(&self) -> Result<(), Failure> {
        let (mut socket, handle) = self.open()?;
        handle.set_read_timeout(Some(Duration::from_millis(250))).ok();
        { let mut s = self.state.lock().unwrap(); s.reporter.reset_connection([]); s.goal_sent = false; s.first_list = None; s.status_wanted = false; s.status_waited = false; }
        let result = (|| -> Result<(), Failure> {
            while !self.stop.load(Ordering::Relaxed) {
                self.flush(&mut socket)?;
                match socket.read() {
                    Ok(tungstenite::Message::Text(text)) => {
                        let packets: Value = serde_json::from_str(&text).map_err(|e| Failure::Retry(e.to_string()))?;
                        for p in packets.as_array().cloned().unwrap_or_default() { self.handle(&mut socket, &p)?; }
                    }
                    Ok(tungstenite::Message::Close(_)) => return Err(Failure::Retry(tr!("fermé par le serveur", "closed by the server").into())),
                    Ok(_) => {}
                    Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                    Err(e) => return Err(Failure::Retry(e.to_string())),
                }
            }
            Ok(())
        })();
        let _ = socket.close(None);
        self.state.lock().unwrap().connected = false;
        result
    }

    fn send(&self, socket: &mut Socket, packets: Vec<Value>) -> Result<(), Failure> {
        socket.send(tungstenite::Message::Text(Value::Array(packets).to_string().into())).map_err(|e| Failure::Retry(e.to_string()))
    }

    fn flush(&self, socket: &mut Socket) -> Result<(), Failure> {
        let mut packets = vec![];
        {
            let mut s = self.state.lock().unwrap();
            while let Some(p) = s.outbox.pop_front() { packets.push(p); }
            if s.connected {
                if s.death_link != s.death_tag {
                    s.death_tag = s.death_link;
                    packets.insert(0, json!({"cmd": "ConnectUpdate", "tags": if s.death_tag { vec![deathlink::TAG] } else { vec![] }}));
                }
                let pending = s.reporter.pending(&s.completed);
                if !pending.is_empty() {
                    packets.push(json!({"cmd": "LocationChecks", "locations": pending}));
                    s.reporter.sent.extend(pending);
                }
                if s.status_wanted && s.status_sent.map(|t| t.elapsed() >= STATUS_EVERY).unwrap_or(true) {
                    packets.push(json!({"cmd": "Say", "text": STATUS_COMMAND}));
                    s.status_wanted = false;
                    s.status_waited = true;
                    s.status_sent = Some(Instant::now());
                }
                if s.goal && !s.goal_sent {
                    packets.push(json!({"cmd": "StatusUpdate", "status": CLIENT_GOAL}));
                    s.goal_sent = true;
                    s.log(tr!("Objectif atteint : envoyé au serveur.", "Goal reached: sent to the server."));
                }
            }
        }
        if !packets.is_empty() { self.send(socket, packets)?; (self.on_change)(); }
        Ok(())
    }

    fn handle(&self, socket: &mut Socket, packet: &Value) -> Result<(), Failure> {
        match packet["cmd"].as_str().unwrap_or("") {
            "RoomInfo" => {
                self.state.lock().unwrap().hint_percent = packet["hint_cost"].as_i64().unwrap_or(0);
                let mut games: BTreeSet<String> = packet["games"].as_array().map(|a| a.iter().filter_map(|g| g.as_str().map(String::from)).collect()).unwrap_or_default();
                games.insert(GAME.into());
                let password = if self.password.is_empty() { Value::Null } else { json!(self.password) };
                let tags: Vec<&str> = { let mut s = self.state.lock().unwrap(); s.death_tag = s.death_link; if s.death_tag { vec![deathlink::TAG] } else { vec![] } };
                self.send(socket, vec![json!({"cmd": "GetDataPackage", "games": games}),
                    json!({"cmd": "Connect", "password": password, "game": GAME, "name": self.slot_name, "uuid": self.uuid,
                        "version": {"major": 0, "minor": 6, "build": 6, "class": "Version"}, "items_handling": ITEMS_HANDLING, "tags": tags, "slot_data": true})])?;
                self.set_status(&trf!("Salle trouvée, connexion en tant que {}…", "Room found, connecting as {}…", self.slot_name), None, None);
            }
            "ConnectionRefused" => {
                let errors: Vec<String> = packet["errors"].as_array().map(|a| a.iter().filter_map(|e| e.as_str().map(String::from)).collect()).unwrap_or_else(|| vec!["refused".into()]);
                let mut message = trf!("Connexion refusée : {}", "Connection refused: {}", errors.join(", "));
                if errors.iter().any(|e| FATAL_REFUSALS.contains(&e.as_str())) {
                    if errors.iter().any(|e| e == "InvalidSlot") { message += tr!(" (ce nom de joueur n'existe pas dans cette salle)", " (this player name does not exist in this room)"); }
                    else if errors.iter().any(|e| e == "InvalidGame") { message += tr!(" (ce joueur joue à un autre jeu)", " (this player is playing another game)"); }
                    else if errors.iter().any(|e| e == "InvalidPassword") { message += tr!(" (mot de passe faux ou manquant)", " (wrong or missing password)"); }
                    return Err(Failure::Fatal(message));
                }
                return Err(Failure::Retry(message));
            }
            "Connected" => {
                let theirs = packet["slot_data"]["seed_key"].as_str().filter(|s| !s.is_empty());
                if let (Some(mine), Some(theirs)) = (&self.seed_key, theirs) {
                    if mine != theirs { return Err(Failure::Fatal(tr!("Ce joueur appartient à un autre multimonde ou à un autre patch : installe le mod du patch .aprmk de ce joueur.", "This player belongs to another multiworld or another patch: install the mod from this player's .aprmk patch.").into())); }
                }
                let encrypted;
                let keys: Vec<String>;
                {
                    let mut s = self.state.lock().unwrap();
                    s.slot = packet["slot"].as_i64();
                    s.team = packet["team"].as_i64();
                    let team = s.team;
                    s.players = packet["players"].as_array().map(|a| a.iter().filter(|p| p["team"].as_i64() == team)
                        .filter_map(|p| Some((p["slot"].as_i64()?, p["alias"].as_str().filter(|x| !x.is_empty()).or(p["name"].as_str()).unwrap_or("").to_string()))).collect()).unwrap_or_default();
                    s.slot_info = packet["slot_info"].as_object().map(|m| m.iter().filter_map(|(k, v)| Some((k.parse().ok()?, v.clone()))).collect()).unwrap_or_default();
                    let checked: Vec<i64> = packet["checked_locations"].as_array().map(|a| a.iter().filter_map(|v| v.as_i64()).collect()).unwrap_or_default();
                    s.reporter.reset_connection(checked);
                    s.received.clear();
                    // After a cut, what came meanwhile is told: only the first list is history.
                    if !s.joined { s.joined = true; s.first_list = Some(Instant::now()); }
                    s.connected = true;
                    s.hint_points = packet["hint_points"].as_i64().unwrap_or(0);
                    encrypted = s.encrypted;
                    // Alone, our own count is enough.
                    let others: Vec<i64> = s.players.keys().copied().filter(|p| !s.is_group(*p)).collect();
                    s.status_wanted = others.len() > 1;
                    let team = s.team.unwrap_or(0);
                    keys = others.iter().map(|p| format!("_read_client_status_{team}_{p}")).collect();
                }
                self.send(socket, vec![json!({"cmd": "SetNotify", "keys": keys}), json!({"cmd": "Get", "keys": keys})])?;
                self.set_status(&trf!("Connecté en tant que {}{}", "Connected as {}{}", self.slot_name, if encrypted { "" } else { tr!(" (non chiffré)", " (not encrypted)") }), Some(true), None);
            }
            "ReceivedItems" => {
                let index = packet["index"].as_u64().unwrap_or(0) as usize;
                let items: Vec<Value> = packet["items"].as_array().cloned().unwrap_or_default();
                let resync = {
                    let mut s = self.state.lock().unwrap();
                    if index == 0 { s.received.clear(); }
                    if index != s.received.len() { true } else {
                        s.received.extend(items.iter().cloned());
                        for item in &items {
                            if item["player"].as_i64() != s.slot {
                                let from = item["player"].as_i64().unwrap_or(0);
                                let line = LogLine::from(tr!("Reçu ", "Received ")).with(&s.name("item", item["item"].as_i64().unwrap_or(0), s.slot)).with(tr!(" de ", " from ")).player(&s.name("player", from, None), from);
                                s.log(line);
                            }
                        }
                        s.tell_received();
                        false
                    }
                };
                if resync { self.send(socket, vec![json!({"cmd": "Sync"})])?; }
                (self.on_change)();
            }
            "Retrieved" => {
                let mut s = self.state.lock().unwrap();
                for (k, v) in packet["keys"].as_object().into_iter().flatten() { s.read_presence(k, v); }
                drop(s);
                (self.on_change)();
            }
            "SetReply" => {
                self.state.lock().unwrap().read_presence(packet["key"].as_str().unwrap_or(""), &packet["value"]);
                (self.on_change)();
            }
            "Bounced" => {
                if packet["tags"].as_array().is_some_and(|t| t.iter().any(|x| x == deathlink::TAG)) { self.state.lock().unwrap().hear_death(&packet["data"]); }
            }
            "RoomUpdate" => {
                let mut s = self.state.lock().unwrap();
                if let Some(p) = packet["hint_points"].as_i64() { s.hint_points = p; }
                if let Some(a) = packet["checked_locations"].as_array() { for v in a { if let Some(i) = v.as_i64() { s.reporter.server_checked.insert(i); } } }
                let team = s.team;
                if let Some(a) = packet["players"].as_array() {
                    for p in a.iter().filter(|p| p["team"].as_i64() == team) {
                        if let Some(slot) = p["slot"].as_i64() { s.players.insert(slot, p["alias"].as_str().filter(|x| !x.is_empty()).or(p["name"].as_str()).unwrap_or("").to_string()); }
                    }
                }
                drop(s);
                (self.on_change)();
            }
            "DataPackage" => {
                let mut s = self.state.lock().unwrap();
                if let Some(games) = packet["data"]["games"].as_object() {
                    for (game, data) in games {
                        let invert = |k: &str| -> HashMap<i64, String> { data[k].as_object().map(|m| m.iter().filter_map(|(n, i)| Some((i.as_i64()?, n.clone()))).collect()).unwrap_or_default() };
                        s.names.insert(game.clone(), (invert("item_name_to_id"), invert("location_name_to_id")));
                    }
                }
                drop(s);
                (self.on_change)();
            }
            "PrintJSON" => {
                let mut s = self.state.lock().unwrap();
                let text = s.message(packet);
                let kind = packet["type"].as_str();
                if kind == Some("ItemSend") { s.count_check(&packet["item"]); }
                // The counts of the players: read, and shown only when the player asked for them.
                if text.starts_with("Player Status on team") {
                    s.read_status(&text);
                    let ours = std::mem::take(&mut s.status_waited);
                    if ours { drop(s); (self.on_change)(); return Ok(()); }
                }
                if kind == Some("Chat") && packet["message"] == STATUS_COMMAND && (s.status_waited || packet["slot"].as_i64() != s.slot) { return Ok(()); }
                let text = match kind {
                    Some("Hint") if !text.is_empty() => {
                        let mark: &str = tr!("[Indice] ", "[Hint] ");
                        LogLine { names: text.names.into_iter().map(|(r, p)| (r.start + mark.len()..r.end + mark.len(), p)).collect(), text: mark.to_string() + &text.text }
                    }
                    Some("ItemSend") if packet["item"]["player"].as_i64() == s.slot && s.slot.is_some() => {
                        let to = packet["receiving"].as_i64().unwrap_or(0);
                        if Some(to) == s.slot { s.event(Way::Own, &packet["item"], to); text }
                        else {
                            s.event(Way::Sent, &packet["item"], to);
                            let e = s.events.back().unwrap();
                            LogLine::from(tr!("Envoyé : ", "Sent: ")).with(&e.item).with(tr!(" à ", " to ")).player(&e.player, to).with(&format!(" ({})", e.location))
                        }
                    }
                    _ => text,
                };
                if !text.is_empty() { s.log(text); drop(s); (self.on_change)(); }
            }
            "InvalidPacket" => {
                let mut s = self.state.lock().unwrap();
                s.log(trf!("Le serveur a refusé un paquet : {}", "The server refused a packet: {}", packet["text"].as_str().unwrap_or("")));
                drop(s);
                (self.on_change)();
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod event_tests {
    use super::*;

    fn state() -> State {
        let mut s = State { slot: Some(1), reporter: LocationReporter::new([("K#1".to_string(), 10)].into()), ..Default::default() };
        s.players = [(1, "Neyko".to_string()), (2, "Link".to_string()), (3, "Ami".to_string())].into();
        s.slot_info = [(1, json!({"name": "Neyko", "game": GAME})), (2, json!({"name": "Link", "game": GAME})), (3, json!({"name": "Ami", "game": "Autre"}))].into();
        s.names.insert(GAME.into(), ([(5, "Gold Skulltula Token".to_string())].into(), [(10, "KF Kokiri Sword Chest".to_string()), (11, "LLR Tower Chest".to_string())].into()));
        s.names.insert("Autre".into(), ([(7, "Clef".to_string())].into(), [(20, "Coin 1".to_string())].into()));
        s
    }

    #[test]
    fn sent_items() {
        let mut s = state();
        s.event(Way::Sent, &json!({"item": 5, "location": 10, "player": 1}), 2);
        s.event(Way::Sent, &json!({"item": 7, "location": 10, "player": 1}), 3);
        let (a, b) = (s.events[0].clone(), s.events[1].clone());
        assert_eq!((a.item.as_str(), a.player.as_str(), a.ours, a.gid.as_deref(), a.location.as_str()), ("Gold Skulltula Token", "Link", true, Some("K#1"), "KF Kokiri Sword Chest"));
        assert_eq!((b.item.as_str(), b.player.as_str(), b.ours), ("Clef", "Ami", false));
    }

    #[test]
    fn deaths_go_and_come() {
        let mut s = state();
        // Off: nothing is heard.
        s.hear_death(&json!({"time": 1.5, "source": "Ami"}));
        assert!(s.deaths.is_empty());
        (s.death_link, s.death_tag, s.connected) = (true, true, true);
        s.tell_death(News::Died, "Neyko");
        let sent = s.outbox[0].clone();
        assert_eq!((&sent["cmd"], &sent["tags"], &sent["data"]["source"]), (&json!("Bounce"), &json!(["DeathLink"]), &json!("Neyko")));
        // Ours comes back: not a death of another.
        s.hear_death(&sent["data"]);
        assert!(s.deaths.is_empty());
        s.hear_death(&json!({"time": 1767.25, "source": "Ami", "cause": "Ami fell."}));
        s.hear_death(&json!({"time": 1768}));
        assert_eq!(s.deaths, [Death { source: "Ami".into(), cause: "Ami fell.".into() }, Death { source: String::new(), cause: String::new() }]);
        let d = s.deaths[0].clone();
        s.tell_death(News::Followed(d), "Neyko");
        let line = s.log.back().unwrap();
        assert_eq!(line.names.iter().map(|(r, p)| (&line.text[r.clone()], *p)).collect::<Vec<_>>(), [("Ami", 3)]);
        // A cut: the death of that moment is not kept for later.
        s.connected = false;
        s.tell_death(News::Died, "Neyko");
        assert_eq!(s.outbox.len(), 1);
    }

    #[test]
    fn names_are_marked_in_the_messages() {
        let mut s = state();
        s.players.insert(2, "Zoé de l'île".into());
        let marked = |l: &LogLine| l.names.iter().map(|(r, p)| (l.text[r.clone()].to_string(), *p)).collect::<Vec<_>>();
        let hint = s.message(&json!({"type": "Hint", "data": [{"text": "[Hint]: "}, {"type": "player_id", "text": "2"}, {"text": "'s "}, {"type": "item_id", "text": "5", "player": 2},
            {"text": " is at "}, {"type": "location_id", "text": "20", "player": 3}, {"text": " in "}, {"type": "player_id", "text": "3"}, {"text": "'s World."}]}));
        assert_eq!(hint.text, "[Hint]: Zoé de l'île's Gold Skulltula Token is at Coin 1 in Ami's World.");
        assert_eq!(marked(&hint), [("Zoé de l'île".to_string(), 2), ("Ami".to_string(), 3)]);
        let chat = s.message(&json!({"type": "Chat", "slot": 3, "data": [{"text": "Ami: salut Neyko"}]}));
        assert_eq!(marked(&chat), [("Ami".to_string(), 3)]);
        assert!(s.message(&json!({"type": "Tutorial", "data": [{"text": "Ami"}]})).names.is_empty());
    }

    #[test]
    fn progress_of_every_player() {
        let mut s = state();
        s.players.insert(4, "Link has more".into());
        s.read_status("Player Status on team 0:\nNeyko has 1 connection. (3/439)\nLink has 0 connections and has finished. (379/379)\nAmi has 2 connections and is ready. (0/60)\nLink has more has 1 connection. (5/9)\nNobody has 1 connection. (1/1)");
        assert_eq!([1, 2, 3, 4].map(|p| s.progress[&p]), [(3, 439), (379, 379), (0, 60), (5, 9)]);
        // An item of the friend, then one more of a world already finished.
        s.count_check(&json!({"item": 5, "location": 20, "player": 3}));
        s.count_check(&json!({"item": 5, "location": 11, "player": 2}));
        s.read_presence("_read_client_status_0_2", &json!(30));
        s.read_presence("_read_client_status_0_3", &json!(0));
        // An item link is not a player.
        s.players.insert(5, "Groupe".into());
        s.slot_info.insert(5, json!({"name": "Groupe", "game": GAME, "type": 2}));
        let list = s.player_list();
        assert_eq!(list.iter().map(|p| (p.slot, p.checks, p.presence)).collect::<Vec<_>>(), [(1, Some((0, 1)), Presence::Unknown), (2, Some((379, 379)), Presence::Finished),
            (3, Some((1, 60)), Presence::Away), (4, Some((5, 9)), Presence::Unknown)]);
    }

    #[test]
    fn received_items_are_told_once() {
        let mut s = state();
        let item = |location: i64, player: i64| json!({"item": 5, "location": location, "player": player});
        // The first list is history, what follows is news, own items are not « received ».
        s.first_list = Some(Instant::now());
        s.received = vec![item(11, 2)];
        s.tell_received();
        assert!(s.events.is_empty());
        s.received.extend([item(20, 3), item(10, 1), item(-1, 0)]);
        s.tell_received();
        assert_eq!(s.events.iter().map(|e| (e.player.as_str(), e.location.as_str(), e.location_ours)).collect::<Vec<_>>(), [("Ami", "Coin 1", false), ("", "", false)].map(|(p, l, o)| (p, l, o || p.is_empty())));
        // Reconnected: the whole list comes again with one more item.
        s.events.clear();
        s.received = vec![item(11, 2), item(20, 3), item(10, 1), item(-1, 0), item(11, 2)];
        s.tell_received();
        assert_eq!(s.events.len(), 1);
        assert_eq!((s.events[0].player.as_str(), s.events[0].location_ours), ("Link", true));
    }
}
