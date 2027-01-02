//! « Demander un indice »: the field that completes the names of the items, in French or English.
use super::{item_names, style as st};
use crate::archipelago::bridge;
use egui::{RichText, Vec2};
use std::collections::HashMap;

/// An item of this player somewhere in the multiworld.
struct Item {
    english: String,
    french: String,
    /// Both names without case nor accents, for the search.
    search: [String; 2],
    copies: usize,
}

#[derive(Default)]
pub struct HintBox {
    pub text: String,
    /// The seed `items` was read from.
    seed: String,
    /// The language its names were written in.
    in_english: bool,
    items: Vec<Item>,
    /// English name of the suggestion taken, while the text still says it.
    taken: Option<String>,
    /// Suggestion under the arrows.
    row: Option<usize>,
    shut: bool,
    /// The button only completed the name: what it says now, until it was told.
    pub completed: Option<String>,
}

const SHOWN: usize = 8;
const ROW: f32 = 34.0;

/// Lower case, without accents, ligatures nor typographic apostrophes.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.trim().to_lowercase().chars() {
        match c {
            'à' | 'â' | 'ä' => out.push('a'), 'é' | 'è' | 'ê' | 'ë' => out.push('e'), 'î' | 'ï' => out.push('i'), 'ô' | 'ö' => out.push('o'),
            'ù' | 'û' | 'ü' => out.push('u'), 'ç' => out.push('c'), 'œ' => out.push_str("oe"), '’' => out.push('\''), c => out.push(c),
        }
    }
    out
}

/// How well a name answers what is typed (smaller is better).
fn rank(name: &str, typed: &str) -> Option<u8> {
    if name == typed { return Some(0); }
    if name.starts_with(typed) { return Some(1); }
    if name.split([' ', '\'', '(', '-']).any(|w| w.starts_with(typed)) { return Some(2); }
    name.contains(typed).then_some(3)
}

impl HintBox {
    /// Read the items of the seed when it changed.
    pub fn follow(&mut self, seed: &str, manifest: &serde_json::Value) {
        if self.seed == seed && self.in_english == crate::i18n::en() && !self.items.is_empty() { return; }
        let patch = manifest.pointer("/settings/archipelago").unwrap_or(&serde_json::Value::Null);
        self.items = bridge::my_items(patch).into_iter().map(|(english, copies)| {
            let french = item_names::name(&english);
            Item { search: [plain(&french), plain(&english)], english, french, copies }
        }).collect();
        self.seed = seed.to_string();
        self.in_english = crate::i18n::en();
        self.taken = None;
        self.row = None;
    }

    /// Items answering the text, best first; those already received in full come last.
    fn matches(&self, owned: &HashMap<String, usize>) -> Vec<(usize, bool)> {
        let typed = plain(&self.text);
        let mut found: Vec<(bool, u8, &str, usize)> = self.items.iter().enumerate().filter_map(|(k, i)| {
            // Nothing typed yet: « 20 rubis » and the like leave the first lines to the real items.
            let best = if typed.is_empty() { i.search[0].starts_with(|c: char| c.is_ascii_digit()) as u8 } else { i.search.iter().filter_map(|n| rank(n, &typed)).min()? };
            Some((owned.get(&i.english).copied().unwrap_or(0) >= i.copies, best, i.search[0].as_str(), k))
        }).collect();
        found.sort();
        found.into_iter().map(|(all, _, _, k)| (k, all)).collect()
    }

    /// The name the server knows for the text: the suggestion taken, or an item named exactly so.
    fn english(&self) -> Option<&str> {
        if let Some(t) = &self.taken { return Some(t); }
        let typed = plain(&self.text);
        self.items.iter().find(|i| i.search.contains(&typed)).map(|i| i.english.as_str())
    }

    fn take(&mut self, k: usize) {
        self.text = self.items[k].french.clone();
        self.taken = Some(self.items[k].english.clone());
        self.row = None;
        self.shut = true;
    }

    /// What to ask the server when the player confirms; None when Enter only completed the name.
    /// A text no item answers goes as it is: the server says which name it did not find.
    fn confirm(&mut self, owned: &HashMap<String, usize>) -> Option<String> {
        if self.text.trim().is_empty() { return None; }
        if let Some(k) = self.row.and_then(|r| self.matches(owned).get(r).copied()) { self.take(k.0); return None; }
        if self.english().is_none() { if let Some((k, _)) = self.matches(owned).first().copied() { self.take(k); return None; } }
        let name = self.english().map(String::from).unwrap_or_else(|| self.text.trim().to_string());
        self.text.clear();
        self.taken = None;
        Some(name)
    }

    /// The field with its list. `send`: the button beside it was pressed. Returns the item to ask.
    pub fn ui(&mut self, ui: &mut egui::Ui, width: f32, send: bool, owned: &HashMap<String, usize>) -> Option<String> {
        let r = st::field_sized(ui, &mut self.text, tr!("Objet (ex. Grappin)", "Item (e.g. Hookshot)"), Vec2::new(width, 32.0), 16.0, 13.0, false);
        if r.changed() { self.taken = None; self.row = None; self.shut = false; }
        if r.gained_focus() { self.shut = false; }
        let found = self.matches(owned);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let (up, down, escape) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::Escape)));
        if escape { self.shut = true; }
        let shown = found.len().min(SHOWN);
        if r.has_focus() && shown > 0 {
            if down { self.shut = false; self.row = Some(self.row.map(|k| (k + 1) % shown).unwrap_or(0)); }
            if up { self.row = Some(self.row.map(|k| (k + shown - 1) % shown).unwrap_or(shown - 1)); }
        }
        let mut again = false;
        // The list stays while the mouse is on it: pressing it takes the focus off the field.
        let over_id = ui.id().with("hint-list-over");
        let over = ui.data(|d| d.get_temp::<bool>(over_id)).unwrap_or(false);
        let open = !self.shut && shown > 0 && (r.has_focus() || over);
        let mut now_over = false;
        if open {
            let (mut rect, screen) = (r.rect.expand2(Vec2::new(15.0, 8.0)), ui.ctx().content_rect());
            rect.set_width(rect.width().max(320.0));
            let more = found.len() - shown;
            let height = shown as f32 * ROW + 12.0 + if more > 0 { 24.0 } else { 0.0 };
            let y = if rect.bottom() + 4.0 + height > screen.bottom() - 8.0 { rect.top() - 4.0 - height } else { rect.bottom() + 4.0 };
            let x = rect.left().min(screen.right() - rect.width() - 8.0).max(8.0);
            let area = egui::Area::new(ui.id().with("hint-list")).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, y)).show(ui.ctx(), |ui| {
                egui::Frame::new().fill(st::SURFACE).stroke(egui::Stroke::new(1.0, st::LINE)).corner_radius(14).inner_margin(6).shadow(st::shadow()).show(ui, |ui| {
                    ui.set_width(rect.width() - 12.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (n, (k, all)) in found.iter().take(shown).enumerate() {
                        let item = &self.items[*k];
                        let (row, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), egui::Sense::click());
                        if resp.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) { self.row = Some(n); }
                        if self.row == Some(n) { ui.painter().rect_filled(row, 10.0, st::alpha(st::GOLD, 0.16)); }
                        let mut line = ui.new_child(egui::UiBuilder::new().max_rect(row.shrink2(Vec2::new(10.0, 0.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
                        line.spacing_mut().item_spacing.x = 10.0;
                        let side = if *all { tr!("déjà reçu", "already received") } else if item.french == item.english { "" } else { item.english.as_str() };
                        if !side.is_empty() { line.add(egui::Label::new(RichText::new(side).font(st::text(11.0)).color(st::MUTED)).selectable(false)); }
                        line.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(&item.french).font(st::semi(13.0)).color(if *all { st::MUTED } else { st::TEXT })).truncate().selectable(false));
                        });
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { again = true; self.row = Some(n); }
                    }
                    if more > 0 {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), egui::Sense::hover());
                        ui.painter().text(r.left_center() + Vec2::new(10.0, 0.0), egui::Align2::LEFT_CENTER, trf!(("et {more} autre{}", if more > 1 { "s" } else { "" }), ("and {more} more")), st::text(11.0), st::MUTED);
                    }
                });
            });
            now_over = ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| area.response.rect.contains(p));
            ui.ctx().request_repaint();
        }
        ui.data_mut(|d| d.insert_temp(over_id, now_over));
        if again { if let Some((k, _)) = self.row.and_then(|n| found.get(n)).copied() { self.take(k); } }
        let ask = if (send || enter) && !again { let ask = self.confirm(owned); again = ask.is_none() && !self.text.is_empty(); if send && again { self.completed = Some(self.text.clone()); } ask } else { None };
        if again {
            // The name is complete: back in the field, cursor at its end, one more Enter asks.
            r.request_focus();
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), r.id) {
                state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(self.text.chars().count()))));
                state.store(ui.ctx(), r.id);
            }
        }
        ask
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hints() -> HintBox {
        let mut h = HintBox::default();
        let own = |i: &str| json!({"item": i, "own": true});
        h.follow("s", &json!({"settings": {"archipelago": {"placements": {"a": own("Progressive Hookshot"), "b": own("Boomerang"), "c": {"item": "Clef", "own": false}, "d": own("Zeldas Lullaby")},
            "remote": [{"item": "Progressive Hookshot"}, {"item": "Megaton Hammer"}]}}}));
        h
    }

    #[test]
    fn names_are_completed_in_both_languages() {
        let mut h = hints();
        assert_eq!(h.items.len(), 4, "the items of the others are theirs");
        let owned = HashMap::from([("Boomerang".to_string(), 1), ("Progressive Hookshot".to_string(), 1)]);
        for typed in ["grap", "HOOK", "Grappin"] {
            h.text = typed.into();
            assert_eq!(h.matches(&owned).iter().map(|(k, all)| (h.items[*k].english.as_str(), *all)).collect::<Vec<_>>(), [("Progressive Hookshot", false)], "{typed}");
        }
        h.text = "boom".into();
        assert!(h.matches(&owned)[0].1, "received in full");
    }

    #[test]
    fn enter_completes_then_asks() {
        let (mut h, owned) = (hints(), HashMap::new());
        h.text = "masse".into();
        assert_eq!(h.confirm(&owned), None);
        assert_eq!(h.text, "Masse des Titans");
        assert_eq!(h.confirm(&owned).as_deref(), Some("Megaton Hammer"));
        assert!(h.text.is_empty());
        h.text = "Grappin".into();
        assert_eq!(h.confirm(&owned).as_deref(), Some("Progressive Hookshot"), "typed in full");
        h.text = "Truc".into();
        assert_eq!(h.confirm(&owned).as_deref(), Some("Truc"), "unknown: the server answers");
        assert_eq!(plain("Œuf d’Épée"), "oeuf d'epee");
    }
}
