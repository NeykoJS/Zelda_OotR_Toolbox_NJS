//! Developer aid (OOT_TOOLBOX_CLICKS=1): `clicks.log`, beside the saved choices, says what each click of the mouse
//! reached: where it fell, the layer and the switch under it, and what the interface made of it.
use egui::{Context, Event, Id, Rect, Response, Ui};
use std::io::Write;
use std::sync::OnceLock;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("OOT_TOOLBOX_CLICKS").is_some())
}

/// The switches drawn in this frame.
fn switches() -> Id { Id::new("clicks-switches") }

pub fn name(ui: &Ui, resp: &Response, label: &str) {
    if !on() { return; }
    let one = (resp.id, format!("{label}{}", if resp.enabled() && resp.sense.senses_click() { "" } else { " (off)" }), resp.rect);
    ui.data_mut(|d| d.get_temp_mut_or_default::<Vec<(Id, String, Rect)>>(switches()).push(one));
}

/// At the end of each frame.
pub fn follow(ctx: &Context, page: &str) {
    if !on() { return; }
    let drawn: Vec<(Id, String, Rect)> = ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default(switches())));
    let events: Vec<(egui::Pos2, bool)> = ctx.input(|i| i.events.iter().filter_map(|e| match e { Event::PointerButton { pos, pressed, button: egui::PointerButton::Primary, .. } => Some((*pos, *pressed)), _ => None }).collect());
    let (clicked, time, focused) = (ctx.interaction_snapshot(|s| s.clicked), ctx.input(|i| i.time), ctx.input(|i| i.focused));
    if events.is_empty() && clicked.is_none() { return; }
    let called = |id: Id| drawn.iter().find(|d| d.0 == id).map(|d| d.1.clone()).unwrap_or_else(|| format!("{id:?}"));
    let mut text = String::new();
    for (pos, pressed) in events {
        let under: Vec<&str> = drawn.iter().filter(|d| d.2.contains(pos)).map(|d| d.1.as_str()).collect();
        text += &format!("{time:.2} {page} {} at {:.0},{:.0} of {:.0?}, scale {:.2}, focused {focused}, layer {:?}, switch {under:?}\n", if pressed { "down" } else { "up" }, pos.x, pos.y, ctx.content_rect().size(), ctx.pixels_per_point(), ctx.layer_id_at(pos));
    }
    if let Some(id) = clicked { text += &format!("{time:.2} {page} clicked: {}\n", called(id)); }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(crate::paths::state_dir().join("clicks.log")) { let _ = f.write_all(text.as_bytes()); }
}
