//! Adult start and Big Poe count (patching/adult_start.py, patching/big_poes.py).
use super::chart::Chart;
use super::flowedit::*;
use crate::evfl::{parse_flow, CValue};
use anyhow::{bail, Result};
use serde_json::{json, Map, Value};

pub const START_ACTORS: [&str; 1] = ["Weapon_Sword_Master"];
const ANCHOR: &str = "Event8";
const ERA_FLAG: &str = "Sequence_IsChildhood";
const ERA_EVENT: &str = "RandoAdultStart_Era";
const WARP_EVENT: &str = "RandoAdultStart_Warp";
const WAIT_EVENT: &str = "RandoAdultStart_Wait";
/// What an adult start never lives through and the game's own maps wait for. Leaving the Temple brings
/// the minimap back; without Kokiri Forest visited, the map of the menu stays shut everywhere.
/// The Temple and the Market are where Link starts: an unvisited place shows no map.
pub const MAP_VALUES: [&str; 4] = ["HavePlayedEvent.Dm_TimeTemple_0065", "IsVisitLocation.KokiriForest", "IsVisitLocation.TimeTemple", "IsVisitLocation.Market"];
const ARRIVAL: [&str; 3] = ["RandoAdultStart_AllSage", "RandoAdultStart_Forest", "RandoAdultStart_GotoAdult"];

pub fn enabled(options: Option<&Map<String, Value>>) -> bool {
    options.and_then(|o| o.get("starting_age")).and_then(|v| v.as_str()) == Some("adult")
}

fn step(challenge: &str) -> crate::evfl::Container {
    container(&[("IsWaitEnd", b(true)), ("IsIgnoreCompletedChallenge", b(false)), ("IsIgnoreChallengeProgressUI", b(false)),
        ("ChallengeName", s(challenge)), ("StepName", s("Step01"))])
}

fn warp_params() -> crate::evfl::Container {
    container(&[("IsWaitEnd", b(true)), ("IsStartOnEvent", b(false)), ("NextStartPos", s("")), ("NextBanc", s("Market_Adult")),
        ("BootEventName", s("Dm_TimeTemple_0085")), ("FadePattern", i(2)), ("EventStarterName", s("")), ("IsItemWarp", b(false)),
        ("NextPosition", CValue::FloatArr(vec![137.20840454101562, 106.12010192871094, -34.0])), ("NextStartRot", CValue::FloatArr(vec![0.0, 90.0, 0.0]))])
}

/// Opening flow where Event8 leads to a short wait, the era flag, then the Temple of Time.
pub fn patch_opening(raw: &[u8]) -> Result<(Vec<u8>, Value)> {
    let mut f = Chart::new(raw)?;
    let anchor = f.ev(ANCHOR, "action")?;
    let warp = f.action(WARP_EVENT, "GameSystemActor", "EventReserveBancChange", warp_params(), None)?;
    let era = f.set_bool(ERA_EVENT, ERA_FLAG, false, Some(warp))?;
    let goto = f.set_bool(ARRIVAL[2], "Market_Child_Firsttime_GotoAdult", true, Some(era))?;
    let forest = f.action(ARRIVAL[1], "ChallengeSystemActor", "EventExecuteProgressChallengeStep", step("SageOfForest"), Some(goto))?;
    let sage = f.action(ARRIVAL[0], "ChallengeSystemActor", "EventExecuteProgressChallengeStep", step("AllSage"), Some(forest))?;
    let wait = f.action(WAIT_EVENT, "EventSystemActor", "EventWait", container(&[("IsWaitEnd", b(true)), ("Frames", i(30))]), Some(sage))?;
    f.set_nxt(anchor, Some(wait))?;
    let out = f.write()?;
    let events = [WAIT_EVENT, ARRIVAL[0], ARRIVAL[1], ARRIVAL[2], ERA_EVENT, WARP_EVENT];
    Ok((out, json!({"after": ANCHOR, "events": events, "banc": "Market_Adult"})))
}

pub const POE_FLOW: &str = "Npc_Hylia_048_BottleShop";

/// Points (100 for a Big Poe) the collector must have counted before the sale that gives the check, then the
/// one that gives his 200 rupees and ends his quest. In the game: the 5th Big Poe, then the 10th. `count` is
/// the second one; the check must come first, for he counts nothing more afterwards.
pub fn poe_points(count: i64) -> (i32, i32) {
    let first = count.min(5) as i32;
    (100 * (first - 1), 100 * first.max(count as i32 - 1))
}

/// Collector flow asking for `count` Big Poes (1 to 10). Also puts right a flow patched before 1.3.0, which
/// ended the quest without the check when `count` was 5 or less.
pub fn patch_big_poes(raw: &[u8], count: i64) -> Result<Vec<u8>> {
    if count == 10 { return Ok(raw.to_vec()); }
    if !(1..=10).contains(&count) { bail!("Big Poe count out of range."); }
    let (first, second) = poe_points(count);
    let old = 100 * (count as i32 - 1);
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    // 265: which offer he makes; 2, 21, 258: the reward itself; 259, 261, 262: what he says of it; 70: the end.
    let firsts = ["Event265", "Event2", "Event21", "Event258", "Event259", "Event261", "Event262"].map(|name| (name, 400, 400.min(old - 100), first));
    for (name, before, earlier, after) in firsts.into_iter().chain([("Event70", 900, old, second)]) {
        let e = event(fc, name);
        let ok = e.and_then(|e| fc.events[e].params()).map(|p| p.get("GameDataName") == Some(&s("GhostShop_CouponNum"))
            && [before, earlier, after].iter().any(|v| p.get("Value") == Some(&i(*v)))).unwrap_or(false);
        if !ok { bail!("Unexpected Big Poe threshold: {name}"); }
        set_param(fc, e.unwrap(), "Value", i(after))?;
    }
    write(&flow)
}
