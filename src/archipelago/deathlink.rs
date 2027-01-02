//! DeathLink: when a player who turned it on dies, the others who turned it on die too.
//!
//! Link's death is read in the running game (his life, and the game over screen). Another player's
//! death is asked of our small Longshot mod (assets/deathlink_mod), which makes Link fall through
//! the game's own damage: a counter of the game's memory carries the request. Written in place,
//! that counter never goes into a save. No seed and no apworld takes part in it.
use std::time::{SystemTime, UNIX_EPOCH};

pub const TAG: &str = "DeathLink";
/// Same names in assets/deathlink_mod/src: a leftover time of the boss rush, and the mark of a request.
pub const REQUEST_FLAG: &str = "DreamWorld_BossrushResultMilliSecond_02";
pub const REQUEST: i32 = 0x4000_0000;
/// Seconds between two looks at the game: shorter than a fairy's rescue.
pub const LOOK: f64 = 0.25;
/// A death that Link could not follow (long scene, menu, mod not allowed) is dropped after this.
const PATIENCE: f64 = 90.0;
/// Without the game over screen to read, a life at 0 this long is a death: no fairy came.
const NO_FAIRY: f64 = 10.0;

/// A player's death, as the server passes it on.
#[derive(Clone, PartialEq, Debug)]
pub struct Death { pub source: String, pub cause: String }

/// The cause every Toolbox sends, for the players of other games: between Toolboxes it says nothing more.
const OUR_CAUSE: &str = "ran out of hearts.";
impl Death {
    pub fn cause_of(name: &str) -> String { format!("{name} {OUR_CAUSE}") }
    /// The cause worth showing.
    pub fn told(&self) -> &str { if self.cause.ends_with(OUR_CAUSE) { "" } else { &self.cause } }
}

/// What one look at the game shows. None for the whole: no save of this seed is loaded.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    /// Quarter hearts.
    pub life: i32,
    /// The game over screen; None when this game does not let it be read.
    pub game_over: Option<bool>,
    /// The counter of the requests.
    pub request: i32,
}

#[derive(Clone, PartialEq, Debug)]
pub enum News {
    /// Link died on his own: the others must know.
    Died,
    /// Link fell for this death.
    Followed(Death),
    /// Link was already down when it came: one fall for both.
    Down(Death),
    /// Nothing happened in the game for this death.
    Dropped(Death),
}

/// Deaths heard while Link still stands make one fall.
struct Asked { deaths: Vec<Death>, since: f64, id: i32, beat: i32 }

/// Decides, look after look, whom to tell and what to ask (pure: no game, no network).
#[derive(Default)]
pub struct DeathLink {
    /// Seen alive since his last death: what reads 0 in a load or on the title screen is no death.
    alive: bool,
    /// This fall goes with another player's death: it is not sent back. Forgotten once Link stands again.
    asked_fall: bool,
    down_since: Option<f64>,
    asked: Option<Asked>,
    last_id: i32,
    own_value: i32,
}

impl DeathLink {
    /// Turned off: nothing is asked any more, the counter's own value is still known.
    pub fn forget(&mut self) { *self = DeathLink { own_value: self.own_value, last_id: self.last_id, ..Default::default() }; }

    /// Another player died. Several at once make Link fall once.
    pub fn hear(&mut self, death: Death, now: f64) {
        if let Some(a) = &mut self.asked { a.deaths.push(death); return; }
        self.last_id = self.last_id % 0x3FFF + 1;
        self.asked = Some(Asked { deaths: vec![death], since: now, id: self.last_id, beat: 0 });
    }

    /// One look: what to write in the counter, and the news.
    pub fn step(&mut self, look: Option<Look>, now: f64) -> (Option<i32>, Vec<News>) {
        let told = |a: Option<Asked>, how: fn(Death) -> News| a.map(|a| a.deaths.into_iter().map(how).collect()).unwrap_or_default();
        let Some(look) = look else {
            self.alive = false;
            self.down_since = None;
            self.asked_fall = false;
            return (None, told(self.asked.take(), News::Dropped));
        };
        if look.request < REQUEST { self.own_value = look.request; }
        // A request of an earlier Toolbox, or ours that is over.
        let quiet = (look.request >= REQUEST).then_some(self.own_value);
        if look.life > 0 {
            self.alive = true;
            self.asked_fall = false;
            self.down_since = None;
            let Some(a) = &mut self.asked else { return (quiet, vec![]) };
            if now - a.since > PATIENCE { return (quiet, told(self.asked.take(), News::Dropped)); }
            a.beat = (a.beat + 1) & 0xFF;
            return (Some(REQUEST | a.id << 8 | a.beat), vec![]);
        }
        // Already down when it came, or down because of it: one death for both, and theirs went out first.
        if self.asked.is_some() {
            let ours = self.alive && self.down_since.is_none();
            self.asked_fall |= self.alive;
            self.down_since.get_or_insert(now);
            return (quiet, told(self.asked.take(), if ours { News::Followed } else { News::Down }));
        }
        if !self.alive { return (quiet, vec![]); }
        let since = *self.down_since.get_or_insert(now);
        if !look.game_over.unwrap_or(now - since > NO_FAIRY) { return (quiet, vec![]); }
        self.alive = false;
        (quiet, if std::mem::take(&mut self.asked_fall) { vec![] } else { vec![News::Died] })
    }
}

/// The running game, as the DeathLink needs it: its memory, or a simulated one.
pub trait LinkLife: Send {
    fn look(&mut self, seed_marker: u32) -> Result<Option<Look>, String>;
    fn ask(&mut self, value: i32) -> Result<(), String>;
}

/// Seconds since 1970, as the other clients write the time of a death.
pub fn clock() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) }

#[cfg(test)]
mod tests {
    use super::*;
    fn at(life: i32, game_over: bool, request: i32) -> Option<Look> { Some(Look { life, game_over: Some(game_over), request }) }
    fn autre() -> Death { Death { source: "Autre".into(), cause: String::new() } }
    fn ami() -> Death { Death { source: "Ami".into(), cause: String::new() } }

    #[test]
    fn link_s_own_death_is_told_once() {
        let mut d = DeathLink::default();
        // The title screen, then a load: 0 is not a death.
        assert_eq!(d.step(at(0, false, 7), 0.0), (None, vec![]));
        assert_eq!(d.step(at(0, true, 7), 0.5), (None, vec![]));
        assert_eq!(d.step(at(12, false, 7), 1.0), (None, vec![]));
        assert_eq!(d.step(at(0, false, 7), 2.0), (None, vec![]));
        assert_eq!(d.step(at(0, true, 7), 6.0), (None, vec![News::Died]));
        assert_eq!(d.step(at(0, true, 7), 7.0), (None, vec![]));
        // Continue, and again.
        assert_eq!(d.step(at(12, false, 7), 20.0), (None, vec![]));
        assert_eq!(d.step(at(0, true, 7), 21.0).1, vec![News::Died]);
    }

    #[test]
    fn a_fairy_is_no_death() {
        let mut d = DeathLink::default();
        d.step(at(12, false, 0), 0.0);
        for t in 1..6 { assert_eq!(d.step(at(0, false, 0), t as f64), (None, vec![])); }
        assert_eq!(d.step(at(40, false, 0), 6.0), (None, vec![]));
        // The same without the game over screen to read.
        let blind = |life| Some(Look { life, game_over: None, request: 0 });
        for t in 10..19 { assert_eq!(d.step(blind(0), t as f64), (None, vec![])); }
        assert_eq!(d.step(blind(0), 21.0), (None, vec![News::Died]));
    }

    #[test]
    fn a_fall_asked_by_another_is_not_sent_back() {
        let mut d = DeathLink::default();
        d.step(at(12, false, 7), 0.0);
        d.hear(ami(), 0.1);
        d.hear(autre(), 0.2);
        let (a, _) = d.step(at(12, false, 7), 0.25);
        let (b, _) = d.step(at(12, false, a.unwrap()), 0.5);
        assert!(a != b && a.unwrap() >> 8 == b.unwrap() >> 8 && a.unwrap() >= REQUEST);
        // Down: the counter gets its own value back.
        assert_eq!(d.step(at(0, false, b.unwrap()), 0.75), (Some(7), vec![News::Followed(ami()), News::Followed(autre())]));
        assert_eq!(d.step(at(0, false, 7), 1.0), (None, vec![]));
        assert_eq!(d.step(at(0, true, 7), 5.0), (None, vec![]));
        assert_eq!(d.step(at(0, true, 7), 6.0), (None, vec![]));
        // One more friend while he is down: told, no other fall, nothing sent.
        d.hear(autre(), 6.5);
        assert_eq!(d.step(at(0, true, 7), 6.75), (None, vec![News::Down(autre())]));
        assert_eq!(d.step(at(12, false, 7), 8.0), (None, vec![]));
        // Then a death of his own.
        d.step(at(12, false, 7), 9.0);
        assert_eq!(d.step(at(0, true, 7), 10.0), (None, vec![News::Died]));
        // A second request has a number of its own.
        d.step(at(12, false, 7), 11.0);
        d.hear(ami(), 11.0);
        assert_ne!(d.step(at(12, false, 7), 11.25).0.unwrap() >> 8, b.unwrap() >> 8);
    }

    #[test]
    fn saved_by_a_fairy_from_another_s_death() {
        let mut d = DeathLink::default();
        d.step(at(12, false, 0), 0.0);
        d.hear(ami(), 0.1);
        d.step(at(12, false, 0), 0.25);
        assert_eq!(d.step(at(0, false, 0), 0.5).1, vec![News::Followed(ami())]);
        assert_eq!(d.step(at(40, false, 0), 4.0), (None, vec![]));
        assert_eq!(d.step(at(0, true, 0), 5.0), (None, vec![News::Died]));
    }

    #[test]
    fn a_death_that_cannot_be_followed_is_dropped() {
        let mut d = DeathLink::default();
        d.step(at(12, false, 3), 0.0);
        // Already dying.
        d.step(at(0, false, 3), 1.0);
        d.hear(ami(), 1.1);
        assert_eq!(d.step(at(0, false, 3), 1.25), (None, vec![News::Down(ami())]));
        // Two deaths at the same moment count as one; the next one of his own is told.
        assert_eq!(d.step(at(0, true, 3), 4.0), (None, vec![]));
        d.step(at(12, false, 3), 4.2);
        assert_eq!(d.step(at(0, true, 3), 4.4), (None, vec![News::Died]));
        d.step(at(12, false, 3), 4.6);
        // No save of this seed.
        d.hear(ami(), 5.0);
        assert_eq!(d.step(None, 5.1), (None, vec![News::Dropped(ami())]));
        // Heard at the title or in a load: his next own death is still told.
        d.step(at(12, false, 3), 5.2);
        assert_eq!(d.step(at(0, true, 3), 5.4), (None, vec![News::Died]));
        // The mod is not there: given up, the counter put back.
        let (v, _) = { d.step(at(12, false, 3), 6.0); d.hear(ami(), 6.0); d.step(at(12, false, 3), 6.25) };
        assert_eq!(d.step(at(12, false, v.unwrap()), 97.0), (Some(3), vec![News::Dropped(ami())]));
        // What a Toolbox closed too early left.
        assert_eq!(DeathLink::default().step(at(12, false, v.unwrap()), 0.0), (Some(0), vec![]));
    }
}
