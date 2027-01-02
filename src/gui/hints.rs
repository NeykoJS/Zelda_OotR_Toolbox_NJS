//! Archipelago hints on the map: the places of our world that a hint speaks of shine, and say
//! what the hint said. The other places never tell what they hold.
use super::app::App;
use super::style as st;
use super::tracker::{CheckRow, View};
use crate::archipelago::hints::Hint;
use egui::{Color32, Painter, Pos2, Shape, Stroke, Vec2};
use std::collections::HashMap;
use std::sync::Arc;

pub const COLOR: Color32 = st::hex(0xFF9CE6);
pub type Hints = Arc<HashMap<String, Hint>>;

/// The hints received so far, by check; empty out of Archipelago.
pub fn all(app: &App) -> Hints { app.ext.ap_client.as_ref().map(|c| c.hints()).unwrap_or_default() }

/// Does this check shine? Not once it is done, nor for a hint marked « to avoid ».
pub fn shines(hints: &Hints, r: &CheckRow) -> bool { r.state != "done" && hints.get(&r.id).is_some_and(|h| !h.avoid) }

pub fn count(hints: &Hints, v: &View) -> usize { if hints.is_empty() { 0 } else { v.rows.iter().filter(|r| shines(hints, r)).count() } }

/// « Indice : Arc, pour Zelda », for a check still to do.
pub fn text(hints: &Hints, r: &CheckRow) -> Option<String> {
    let h = hints.get(&r.id).filter(|_| r.state != "done")?;
    let item = if h.ours { super::item_names::name(&h.item) } else { h.item.clone() };
    let who = if h.player.is_empty() { tr!("toi", "you") } else { &h.player };
    Some(trf!("Indice : {item}, pour {who}", "Hint: {item}, for {who}") + if h.avoid { tr!(" (à éviter)", " (to avoid)") } else { "" })
}

/// The light behind a check of radius `r`; `t` in seconds.
pub fn glow(p: &Painter, c: Pos2, r: f32, t: f32, a: f32) {
    let beat = 0.5 + 0.5 * (t * 3.2).sin();
    for (size, al) in [(3.6, 0.14), (2.7, 0.20), (1.9, 0.30)] { p.circle_filled(c, r * (size + 0.35 * beat), st::alpha(COLOR, al * (0.6 + 0.4 * beat) * a)); }
    star(p, c, r * (3.0 + 0.8 * beat), st::alpha(COLOR, (0.75 + 0.25 * beat) * a));
    p.ctx().request_repaint_after(std::time::Duration::from_millis(40));
}

/// A star with four points.
pub fn star(p: &Painter, c: Pos2, r: f32, color: Color32) {
    for turn in 0..4 {
        let d = Vec2::angled(turn as f32 * std::f32::consts::FRAC_PI_2);
        let side = d.rot90() * r * 0.24;
        p.add(Shape::convex_polygon(vec![c + d * r, c + side, c - side], color, Stroke::NONE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(state: &'static str) -> CheckRow {
        CheckRow { id: "K#1".into(), name: String::new(), en: String::new(), zone: "KokiriForest".into(), zone_fr: String::new(), age: None, state, manual: false, night: false, minigame: false, mixed: true, need: None }
    }
    fn hint(item: &str, ours: bool, player: &str, avoid: bool) -> Hints { Arc::new([("K#1".to_string(), Hint { item: item.into(), ours, player: player.into(), avoid })].into()) }

    #[test]
    fn a_check_says_what_its_hint_said() {
        let h = hint("Small Key (Fire Temple)", true, "Zelda", false);
        assert!(text(&h, &row("blocked")).unwrap().starts_with("Indice : Petite clé"));
        assert!(text(&h, &row("blocked")).unwrap().ends_with(", pour Zelda"));
        assert!(shines(&h, &row("blocked")) && shines(&h, &row("available")));
        // Of another game: its name as it is. Ours: « toi ».
        assert_eq!(text(&hint("Moon Pearl", false, "", false), &row("available")).unwrap(), "Indice : Moon Pearl, pour toi");
    }
    #[test]
    fn done_or_without_a_hint_it_says_nothing() {
        let h = hint("Bow", true, "", false);
        assert!(text(&h, &row("done")).is_none() && !shines(&h, &row("done")));
        assert!(text(&Hints::default(), &row("available")).is_none() && !shines(&Hints::default(), &row("available")));
        let trap = hint("Ice Trap", true, "Zelda", true);
        assert!(!shines(&trap, &row("available")));
        assert_eq!(text(&trap, &row("available")).unwrap(), "Indice : Piège de glace, pour Zelda (à éviter)");
        let v = View { rows: vec![row("available")], ..Default::default() };
        assert_eq!((count(&h, &v), count(&trap, &v)), (1, 0));
    }
}
