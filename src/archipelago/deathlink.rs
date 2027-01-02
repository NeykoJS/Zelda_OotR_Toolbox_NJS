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
/// Seconds of play without a break before Link is asked to fall. Longshot refuses while an event runs, not between the two
/// events of one scene (seen in game: he fell in the middle of a dialogue), so the game's own pauses decide, here.
const CALM: f64 = 1.5;
/// Seconds of play, scenes and menus not counted, after which a death that does not make Link fall is dropped: the mod
/// is not there or not allowed. A game without its first save drops it after as long.
const PATIENCE: f64 = 90.0;
/// How much slower that runs when the game does not tell its scenes from play: half an hour in all.
const UNTOLD: f64 = 20.0;
/// Seconds without the save in the game (a load, a look that fails) during which a friend's death still waits.
const GONE: f64 = 3.0;
/// Without the game over screen to read, a life at 0 this long is a death: no fairy came.
const NO_FAIRY: f64 = 10.0;
/// The same when no bottle held a fairy: only against a life that reads 0 for a moment.
const SURE: f64 = 1.5;
/// Seconds during which every look must have found all the bottles readable and without a fairy, just before the fall.
const STEADY: f64 = 3.0;
/// Seconds at 0 after which a game that is left, or a save loaded again, was a death too.
const LEFT_DOWN: f64 = 2.0;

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
    /// Link is not the player's to move: a scene, a dialogue, a menu, a load. None when this game does not let it be read.
    pub busy: Option<bool>,
    /// The counter of the requests.
    pub request: i32,
    /// Whether a bottle holds a fairy; None unless every bottle read as one of the game's own contents.
    pub fairy: Option<bool>,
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
struct Asked { deaths: Vec<Death>, since: f64, id: i32, beat: i32, looked: f64, played: f64, gone: Option<f64> }

/// Decides, look after look, whom to tell and what to ask (pure: no game, no network).
#[derive(Default)]
pub struct DeathLink {
    /// Seen alive since his last death: what reads 0 in a load or on the title screen is no death.
    alive: bool,
    /// This fall goes with another player's death: it is not sent back. Forgotten once Link stands again.
    asked_fall: bool,
    down_since: Option<f64>,
    /// Since when every look has found no fairy in the bottles.
    no_fairy: Option<f64>,
    /// Since when every look has found Link alive and the player's to move.
    calm: Option<f64>,
    asked: Option<Asked>,
    last_id: i32,
    own_value: i32,
    /// The game has no save yet: Link must not fall, since « Continue » would find nothing to load and the game crashes.
    pub unsaved: bool,
}

impl DeathLink {
    /// Turned off: nothing is asked any more, the counter's own value is still known.
    pub fn forget(&mut self) { *self = DeathLink { own_value: self.own_value, last_id: self.last_id, unsaved: self.unsaved, ..Default::default() }; }

    /// Whether a death waits for Link to fall.
    pub fn waiting(&self) -> bool { self.asked.is_some() }

    /// Another player died. Several at once make Link fall once.
    pub fn hear(&mut self, death: Death, now: f64) {
        if let Some(a) = &mut self.asked { a.deaths.push(death); return; }
        self.last_id = self.last_id % 0x3FFF + 1;
        self.asked = Some(Asked { deaths: vec![death], since: now, id: self.last_id, beat: 0, looked: now, played: 0.0, gone: None });
    }

    /// One look: what to write in the counter, and the news.
    pub fn step(&mut self, look: Option<Look>, now: f64) -> (Option<i32>, Vec<News>) {
        let told = |a: Option<Asked>, how: fn(Death) -> News| a.map(|a| a.deaths.into_iter().map(how).collect()).unwrap_or_default();
        match look { Some(Look { life: 1.., busy: Some(false), .. }) => { self.calm.get_or_insert(now); } _ => self.calm = None }
        let Some(look) = look else {
            // Gone from the game while he lay there: « Continue » before the delay below. A fairy never does that.
            let died = self.alive && !self.asked_fall && self.asked.is_none() && self.down_since.is_some_and(|t| now - t >= LEFT_DOWN);
            self.alive = false;
            self.down_since = None;
            self.no_fairy = None;
            self.asked_fall = false;
            if died { return (None, vec![News::Died]); }
            let Some(a) = &mut self.asked else { return (None, vec![]) };
            a.looked = now;
            let over = now - *a.gone.get_or_insert(now) >= GONE;
            return (None, if over { told(self.asked.take(), News::Dropped) } else { vec![] });
        };
        if look.fairy == Some(false) { self.no_fairy.get_or_insert(now); } else { self.no_fairy = None; }
        if look.request < REQUEST { self.own_value = look.request; }
        // A request of an earlier Toolbox, or ours that is over.
        let quiet = (look.request >= REQUEST).then_some(self.own_value);
        if look.life > 0 {
            self.alive = true;
            self.asked_fall = false;
            self.down_since = None;
            let Some(a) = &mut self.asked else { return (quiet, vec![]) };
            a.gone = None;
            let spent = (now - std::mem::replace(&mut a.looked, now)).min(1.0);
            a.played += match look.busy { Some(true) => 0.0, Some(false) => spent, None => spent / UNTOLD };
            if a.played > PATIENCE || self.unsaved && now - a.since > PATIENCE { return (quiet, told(self.asked.take(), News::Dropped)); }
            if self.unsaved || self.calm.is_none_or(|t| now - t < CALM) { return (quiet, vec![]); }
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
        // The screen alone is not enough: seen in game, Link lay on it for a minute and the pause manager never said so.
        let wait = if self.no_fairy.is_some_and(|t| since - t >= STEADY) { SURE } else { NO_FAIRY };
        if look.game_over != Some(true) && now - since <= wait { return (quiet, vec![]); }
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
    fn at(life: i32, game_over: bool, request: i32) -> Option<Look> { Some(Look { life, game_over: Some(game_over), busy: Some(false), request, fairy: None }) }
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

    /// D3, seen in game: a save with a quarter heart, loaded in a burning room, and a game over screen that does not read as one.
    #[test]
    fn a_death_right_after_a_load_is_told_without_the_screen() {
        let mut d = DeathLink::default();
        assert_eq!(d.step(None, 0.0), (None, vec![]));
        assert_eq!(d.step(at(0, false, 7), 0.25), (None, vec![]));
        assert_eq!(d.step(at(1, false, 7), 0.5), (None, vec![]));
        let mut told = vec![];
        for i in 3..260 { told.extend(d.step(at(0, false, 7), i as f64 * 0.25).1); }
        assert_eq!(told, vec![News::Died]);
        // Continue before the delay: the save is loaded again.
        d.step(at(12, false, 7), 70.0);
        for i in 1..16 { assert_eq!(d.step(at(0, false, 7), 70.0 + i as f64 * 0.25).1, vec![]); }
        assert_eq!(d.step(None, 74.0).1, vec![News::Died]);
        assert_eq!(d.step(None, 74.25).1, vec![]);
        assert_eq!(d.step(at(12, false, 7), 80.0).1, vec![]);
    }

    /// D3 bis, with the times and lives read in the game: « Recommencer » 9 s after the death, in a room that burns
    /// Link down again 18 s later. Each of his deaths is told once, and the load between them is none.
    #[test]
    fn a_quick_continue_tells_each_death_once() {
        let mut d = DeathLink::default();
        // (from this second, loaded, life, game over screen)
        let game = [(0.0, true, 1, false), (2.17, true, 0, false), (11.2, true, 0, true), (11.94, true, 0, false), (12.3, false, 12, false), (12.35, true, 12, false),
            (19.6, true, 11, false), (25.5, true, 5, false), (29.56, true, 1, false), (30.57, true, 0, false), (45.0, false, 0, false)];
        for shift in 0..5 {
            let mut told = vec![];
            for i in 0..200 {
                let t = i as f64 * LOOK + shift as f64 * 0.05;
                let (_, loaded, life, over) = *game.iter().rev().find(|g| g.0 <= t).unwrap();
                for n in d.step(loaded.then(|| at(life, over, 0).unwrap()), t).1 { assert_eq!(n, News::Died); told.push(t); }
            }
            assert_eq!(told.len(), 2, "{told:?}");
            assert!((11.0..11.6).contains(&told[0]) && (40.0..41.2).contains(&told[1]), "{told:?}");
            // The same quick click in a place that does not hurt: one death.
            let mut d = DeathLink::default();
            let n: usize = (0..200).map(|i| i as f64 * LOOK).map(|t| {
                let (_, loaded, life, over) = *game[..6].iter().rev().find(|g| g.0 <= t).unwrap();
                d.step(loaded.then(|| at(life, over, 0).unwrap()), t).1.len()
            }).sum();
            assert_eq!(n, 1);
        }
    }

    /// Looks every quarter of a second: (from this second, life, what the bottles say). When the deaths are told.
    fn told(game: &[(f64, i32, Option<bool>)], until: f64) -> Vec<f64> {
        let mut d = DeathLink::default();
        let mut out = vec![];
        for i in 0..(until / LOOK) as usize {
            let t = i as f64 * LOOK;
            let (_, life, fairy) = *game.iter().rev().find(|g| g.0 <= t).unwrap();
            for n in d.step(Some(Look { life, game_over: Some(false), busy: Some(false), request: 0, fairy }), t).1 { assert_eq!(n, News::Died); out.push(t); }
        }
        out
    }

    #[test]
    fn without_a_fairy_the_death_is_told_at_once() {
        const NO: Option<bool> = Some(false);
        const YES: Option<bool> = Some(true);
        assert_eq!(told(&[(0.0, 12, NO), (20.0, 0, NO)], 60.0), [21.75]);
        // A life that reads 0 for a second is none.
        assert_eq!(told(&[(0.0, 12, NO), (20.0, 0, NO), (21.0, 12, NO)], 60.0), [0.0; 0]);
        // D5, as read in the game: the fairy raises him after 6.9 s, her bottle is empty, then the room burns him again.
        // Whether that bottle reads empty at the end of the rescue or from its first moment.
        assert_eq!(told(&[(0.0, 1, YES), (51.0, 0, YES), (57.9, 12, NO), (77.5, 0, NO)], 120.0), [79.25]);
        assert_eq!(told(&[(0.0, 1, YES), (51.0, 0, NO), (57.9, 12, NO), (77.5, 0, NO)], 120.0), [79.25]);
        // Caught just before he falls, or her bottle emptied less than 3 s before.
        assert_eq!(told(&[(0.0, 12, NO), (19.75, 12, YES), (20.0, 0, YES), (26.0, 12, NO)], 60.0), [0.0; 0]);
        assert_eq!(told(&[(0.0, 12, YES), (18.0, 12, NO), (20.0, 0, NO)], 60.0), [30.25]);
        // Bottles that do not read, never or for one look, before or after the fall: the whole wait.
        assert_eq!(told(&[(0.0, 12, None), (20.0, 0, None)], 60.0), [30.25]);
        assert_eq!(told(&[(0.0, 12, NO), (18.0, 12, None), (18.25, 12, NO), (20.0, 0, NO)], 60.0), [30.25]);
        assert_eq!(told(&[(0.0, 12, NO), (20.0, 0, NO), (20.5, 0, None), (20.75, 0, NO)], 60.0), [30.25]);
        // Just loaded: not enough looks yet.
        assert_eq!(told(&[(0.0, 1, NO), (2.0, 0, NO)], 60.0), [12.25]);
    }

    #[test]
    fn a_fairy_is_no_death() {
        let mut d = DeathLink::default();
        d.step(at(12, false, 0), 0.0);
        for t in 1..6 { assert_eq!(d.step(at(0, false, 0), t as f64), (None, vec![])); }
        assert_eq!(d.step(at(40, false, 0), 6.0), (None, vec![]));
        // The same without the game over screen to read.
        let blind = |life| Some(Look { life, game_over: None, busy: None, request: 0, fairy: None });
        for t in 10..19 { assert_eq!(d.step(blind(0), t as f64), (None, vec![])); }
        assert_eq!(d.step(blind(0), 21.0), (None, vec![News::Died]));
    }

    #[test]
    fn a_fall_asked_by_another_is_not_sent_back() {
        let mut d = DeathLink::default();
        d.step(at(12, false, 7), -2.0);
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
        assert_ne!(d.step(at(12, false, 7), 12.5).0.unwrap() >> 8, b.unwrap() >> 8);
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
    fn nobody_falls_before_the_first_save() {
        let mut d = DeathLink { unsaved: true, ..Default::default() };
        d.hear(ami(), 0.0);
        assert_eq!(d.step(at(12, false, 7), 0.25), (None, vec![]));
        // Saved soon after: he falls then. Much later: the death is forgotten.
        d.unsaved = false;
        assert!(d.step(at(12, false, 7), 20.0).0.is_some());
        let mut d = DeathLink { unsaved: true, ..Default::default() };
        d.hear(ami(), 0.0);
        d.step(at(12, false, 7), 0.25);
        assert_eq!(d.step(at(12, false, 7), 91.0), (None, vec![News::Dropped(ami())]));
        // His own death is still told.
        assert_eq!(d.step(at(0, true, 7), 92.0).1, vec![News::Died]);
    }

    /// Looks at a game, (from this second, loaded, busy), where `heard` deaths come; the seconds at which Link is asked to fall.
    fn asks(game: &[(f64, bool, Option<bool>)], heard: &[f64], until: f64) -> Vec<f64> {
        let (mut d, mut value, mut out) = (DeathLink::default(), 7, vec![]);
        for i in 0..(until / LOOK) as usize {
            let t = i as f64 * LOOK;
            for _ in heard.iter().filter(|h| (t..t + LOOK).contains(*h)) { d.hear(ami(), t); }
            let (_, loaded, busy) = *game.iter().rev().find(|g| g.0 <= t).unwrap();
            let (ask, news) = d.step(loaded.then_some(Look { life: 12, game_over: Some(false), busy, request: value, fairy: None }), t);
            assert!(news.is_empty(), "{t} {news:?}");
            if let Some(v) = ask { value = v; if v >= REQUEST { out.push(t); } }
        }
        out
    }

    const PLAY: Option<bool> = Some(false);
    const SCENE: Option<bool> = Some(true);

    /// C3, with the pauses read in the game: out of Link's house, then Saria's dialogue. Her event begins again between the two,
    /// and the controls stay taken all along; Link fell there, 3 s after.
    #[test]
    fn nobody_falls_between_the_two_events_of_a_scene() {
        // (341.6: the scene; 343: the friend dies; 378.35 to 379.36: EventSetupOrRestore as well; 382.4: he fell)
        let game = [(0.0, true, PLAY), (41.6, true, SCENE), (78.35, true, SCENE), (79.36, true, SCENE), (190.0, true, PLAY)];
        assert_eq!(asks(&game, &[53.2], 195.0)[0], 191.5);
        // A scene that gives the controls back for a moment, or loads its next part.
        let game = [(0.0, true, PLAY), (41.6, true, SCENE), (78.35, true, PLAY), (79.36, true, SCENE), (100.0, false, None), (101.0, true, SCENE), (190.0, true, PLAY)];
        assert_eq!(asks(&game, &[53.2], 195.0)[0], 191.5);
        // The same with the menu, and with pauses that do not read for a while.
        assert_eq!(asks(&[(0.0, true, PLAY), (10.0, true, SCENE), (20.0, true, PLAY)], &[12.0], 30.0)[0], 21.5);
        assert_eq!(asks(&[(0.0, true, PLAY), (10.0, true, None), (20.0, true, PLAY)], &[12.0], 30.0)[0], 21.5);
        // In play: at once. A scene that begins before he fell: no longer asked.
        let all = asks(&[(0.0, true, PLAY), (13.0, true, SCENE)], &[12.0], 30.0);
        assert_eq!((all[0], *all.last().unwrap()), (12.0, 12.75));
    }

    /// A dialogue left open for an hour: the death waits for its end, and the two friends' deaths make one fall.
    #[test]
    fn a_death_waits_for_the_end_of_a_scene() {
        let look = |busy, life, request| Some(Look { life, game_over: Some(false), busy, request, fairy: None });
        let mut d = DeathLink::default();
        d.step(look(PLAY, 12, 7), 0.0);
        let mut t = 0.0;
        while t < 3600.0 {
            t += LOOK;
            if t == 1.0 || t == 1800.0 { d.hear(if t == 1.0 { ami() } else { autre() }, t); }
            // One look fails: still waiting.
            assert_eq!(d.step(if t == 3000.0 { None } else { look(SCENE, 12, 7) }, t), (None, vec![]), "{t}");
        }
        for i in 1..7 { assert_eq!(d.step(look(PLAY, 12, 7), t + i as f64 * LOOK), (None, vec![])); }
        let value = d.step(look(PLAY, 12, 7), t + 1.75).0.unwrap();
        assert!(value >= REQUEST);
        assert_eq!(d.step(look(PLAY, 0, value), t + 2.0), (Some(7), vec![News::Followed(ami()), News::Followed(autre())]));
        // One fall, not sent back, and nothing more asked once he stands again.
        for i in 0..80 { assert_eq!(d.step(look(SCENE, 0, 7), t + 2.25 + i as f64 * LOOK), (None, vec![])); }
        for i in 0..80 { assert_eq!(d.step(look(PLAY, 12, 7), t + 30.0 + i as f64 * LOOK), (None, vec![])); }
        // A game that does not tell its scenes: nobody falls, and it is said after half an hour.
        let mut d = DeathLink::default();
        d.hear(ami(), 0.0);
        let end = (1..20_000).map(|i| i as f64 * LOOK).find(|t| { let (ask, news) = d.step(look(None, 12, 0), *t); assert_eq!(ask, None); !news.is_empty() }).unwrap();
        assert!((1800.0..1801.0).contains(&end), "{end}");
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
        assert_eq!(d.step(None, 5.1), (None, vec![]));
        assert_eq!(d.step(None, 8.2), (None, vec![News::Dropped(ami())]));
        // Heard at the title or in a load: his next own death is still told.
        d.step(at(12, false, 3), 8.3);
        assert_eq!(d.step(at(0, true, 3), 8.5), (None, vec![News::Died]));
        // The mod is not there: given up after a while of play, the counter put back.
        let (v, _) = { d.step(at(12, false, 3), 9.0); d.hear(ami(), 9.0); d.step(at(12, false, 3), 10.5) };
        for i in 1..=356 { let (ask, news) = d.step(at(12, false, v.unwrap()), 10.5 + i as f64 * LOOK); assert!(ask.is_some_and(|a| a >= REQUEST) && news.is_empty()); }
        assert_eq!(d.step(at(12, false, v.unwrap()), 99.75), (Some(3), vec![News::Dropped(ami())]));
        // What a Toolbox closed too early left.
        assert_eq!(DeathLink::default().step(at(12, false, v.unwrap()), 0.0), (Some(0), vec![]));
    }
}
