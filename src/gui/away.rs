//! « Dernière absence »: what came while the player was away, kept on disk to be read again
//! after its card has gone from the screen.
use super::app::App;
use super::{item_names, style as st};
use crate::archipelago::client::{Absence, ItemEvent, Way};
use serde_json::{json, Map, Value};

/// Returns kept for each player of each seed, and seeds kept, the latest.
const KEPT: usize = 5;
const SEEDS: usize = 10;

#[derive(Clone, PartialEq, Debug)]
pub struct Past {
    /// When the player came back (seconds since 1970).
    pub at: u64,
    pub opened: usize,
    pub absence: Absence,
}

#[derive(Default)]
pub struct Away {
    /// The seed and player read from the disk, and their returns, latest first.
    read: Option<(String, Vec<Past>)>,
    open: bool,
}

fn file() -> std::path::PathBuf { crate::paths::state_dir().join("absences.json") }

/// Names stay as the server gives them: the page translates them when it shows them.
fn to_json(p: &Past) -> Value {
    json!({"at": p.at, "opened": p.opened, "seconds": p.absence.seconds, "items": p.absence.items.iter().map(|(e, needed)|
        json!({"item": e.item, "player": e.player, "location": e.location, "ours": e.location_ours, "needed": needed})).collect::<Vec<_>>()})
}
fn from_json(v: &Value) -> Past {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    Past { at: v["at"].as_u64().unwrap_or(0), opened: v["opened"].as_u64().unwrap_or(0) as usize, absence: Absence { seconds: v["seconds"].as_u64(), items: v["items"].as_array().into_iter().flatten().map(|i| (ItemEvent {
        way: Way::Received, item: text(&i["item"]), ours: true, player: text(&i["player"]), location: text(&i["location"]), location_ours: i["ours"] == true, gid: None, important: i["needed"] == true }, i["needed"] == true)).collect() } }
}

fn with(mut all: Map<String, Value>, key: &str, past: &Past) -> Map<String, Value> {
    let mut list = all.remove(key).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    list.insert(0, to_json(past));
    list.truncate(KEPT);
    all.insert(key.to_string(), list.into());
    while all.len() > SEEDS {
        let Some(oldest) = all.iter().min_by_key(|(_, v)| v[0]["at"].as_u64().unwrap_or(0)).map(|(k, _)| k.clone()) else { break };
        all.remove(&oldest);
    }
    all
}

fn read() -> Map<String, Value> { crate::pyjson::read(&file()).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default() }

/// Keep a return for this seed and player.
pub fn keep(app: &mut App, key: &str, past: &Past) {
    let _ = std::fs::create_dir_all(crate::paths::state_dir());
    if let Err(e) = crate::paths::write_ours(&file(), &crate::pyjson::pretty(&Value::Object(with(read(), key, past)))) { crate::paths::write_error_log(&format!("absences: {e}")); }
    app.ext.away.read = None;
}

/// The button of the page, and its window.
pub fn button(app: &mut App, ui: &mut egui::Ui, key: &str) {
    if app.ext.away.read.as_ref().is_none_or(|(k, _)| k != key) {
        let list = read().get(key).and_then(|v| v.as_array()).map(|a| a.iter().map(from_json).collect()).unwrap_or_default();
        app.ext.away.read = Some((key.to_string(), list));
    }
    let any = app.ext.away.read.as_ref().is_some_and(|(_, l)| !l.is_empty());
    let r = st::pill_pad(ui, st::Btn::Ghost, tr!("Dernière absence", "Last absence"), any, 30.0, 12.0, 13.0);
    let r = if any { r } else { r.on_disabled_hover_text(tr!("Ce que tes amis trouvent pour toi pendant ton absence sera gardé ici.", "What your friends find for you while you are away will be kept here.")) };
    if r.clicked() { app.ext.away.open = true; }
    if app.ext.away.open { window(app, ui.ctx()); }
}

/// « 2 janvier » is long for a line of details: « 02/01 à 14:05 ».
fn date(at: u64) -> String {
    let d = chrono::DateTime::from_timestamp(at as i64, 0).unwrap_or_default().with_timezone(&chrono::Local);
    d.format(tr!("%d/%m à %H:%M", "%b %-d at %H:%M")).to_string()
}

fn window(app: &mut App, ctx: &egui::Context) {
    let list = app.ext.away.read.as_ref().map(|(_, l)| l.clone()).unwrap_or_default();
    let modal = egui::Modal::new(egui::Id::new("last-absence")).frame(st::panel().fill(st::SURFACE).inner_margin(24)).backdrop_color(st::alpha(st::BG, 0.75)).show(ctx, |ui| {
        ui.set_width(560.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let high = (ctx.content_rect().height() - 220.0).clamp(160.0, 560.0);
        egui::ScrollArea::vertical().max_height(high).show(ui, |ui| for (k, p) in list.iter().enumerate() {
            if k > 0 { ui.add_space(22.0); }
            past(ui, p, k == 0);
        });
        ui.add_space(18.0);
        st::pill(ui, st::Btn::Gold, tr!("Fermer", "Close"), true).clicked()
    });
    if modal.inner || modal.should_close() { app.ext.away.open = false; }
}

fn past(ui: &mut egui::Ui, p: &Past, latest: bool) {
    let n = p.absence.items.len();
    let mut when = trf!("Retour le {}", "Back on {}", date(p.at));
    let lasted = p.absence.seconds.map(super::prefs::duration).unwrap_or_default();
    if !lasted.is_empty() { when += &trf!(" · absent {lasted}", " · away {lasted}"); }
    st::line(ui, if latest { tr!("Pendant ton absence", "While you were away") } else { tr!("Avant", "Before") }, st::extra(13.5), if latest { st::GREEN } else { st::MUTED });
    ui.add_space(2.0);
    st::line(ui, crate::i18n::plural(n, tr!("objet reçu", "item received"), tr!("objets reçus", "items received")), st::title(if latest { 24.0 } else { 18.0 }), st::TEXT);
    ui.add_space(3.0);
    st::line(ui, when, st::text(12.5), st::MUTED);
    if p.opened > 0 { ui.add_space(3.0); st::line(ui, crate::i18n::plural(p.opened, tr!("check débloqué", "check unlocked"), tr!("checks débloqués", "checks unlocked")), st::semi(13.0), st::GREEN); }
    ui.add_space(10.0);
    let mut items: Vec<&(ItemEvent, bool)> = p.absence.items.iter().collect();
    items.sort_by_key(|(_, needed)| !needed);
    for (e, needed) in items {
        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width() - 10.0, 44.0), egui::Sense::hover());
        ui.painter().hline(r.x_range(), r.top() + 0.5, egui::Stroke::new(1.0, st::LINE));
        let one = |text: String, font: egui::FontId, color: egui::Color32, width: f32| {
            let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width);
            ui.painter().layout_job(job)
        };
        if *needed { super::ingame::star(ui.painter(), egui::pos2(r.left() + 8.0, r.center().y), 7.0, st::GOLD); }
        let from = one(trf!("de {}", "from {}", e.player), st::text(13.0), st::MUTED, r.width() * 0.3);
        let (x, w) = (r.left() + 26.0, r.width() - 26.0 - from.size().x - 14.0);
        ui.painter().galley(egui::pos2(r.right() - from.size().x, r.center().y - from.size().y / 2.0), from, st::MUTED);
        ui.painter().galley(egui::pos2(x, r.top() + 5.0), one(item_names::name(&e.item), st::semi(14.0), st::TEXT, w), st::TEXT);
        let place = if e.location_ours { item_names::place(&e.location) } else { e.location.clone() };
        ui.painter().galley(egui::pos2(x, r.top() + 24.0), one(place, st::text(12.0), st::MUTED, w), st::MUTED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_are_kept_as_they_were() {
        let past = |at| Past { at, opened: 21, absence: Absence { seconds: Some(12_000), items: vec![(ItemEvent { way: Way::Received, item: "Boomerang".into(), ours: true, player: "Saria".into(),
            location: "LLR Tower Chest".into(), location_ours: true, gid: None, important: true }, true)] } };
        assert_eq!(from_json(&to_json(&past(5))), past(5));
        let mut all = Map::new();
        for at in 1..=8 { all = with(all, "a|Neyko", &past(at)); }
        assert_eq!(all["a|Neyko"].as_array().unwrap().iter().map(|p| p["at"].as_u64().unwrap()).collect::<Vec<_>>(), [8, 7, 6, 5, 4]);
        for k in 0..12 { all = with(all, &format!("s{k}"), &past(100 + k)); }
        assert!(all.len() == SEEDS && !all.contains_key("a|Neyko") && all.contains_key("s11"));
    }
}
