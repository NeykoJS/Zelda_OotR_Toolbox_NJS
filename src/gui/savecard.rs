//! The save as the game's file-select screen shows it (party_save_card.py): hearts, Gold
//! Skulltulas, spiritual stones, medallions, the item grid with the game's own icons, songs.
use crate::i18n;
use super::style as st;
use crate::tracker::auto_tracker::SaveCard;
use crate::tracker::icons::{self, GRID, MEDALLIONS, SONGS, STONES};
use egui::{Align2, Color32, Pos2, Rect, Vec2};

fn c(hex: u32) -> Color32 { Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8) }
fn level(card: Option<&SaveCard>, item: &str) -> i64 { card.and_then(|c| c.counts.get(item).copied()).unwrap_or(0) }

fn heart(p: &egui::Painter, at: Pos2, s: f32, full: bool) {
    let col = if full { c(0xE04848) } else { st::alpha(st::MUTED, 0.25) };
    p.circle_filled(at + Vec2::new(-s * 0.25, -s * 0.1), s * 0.28, col);
    p.circle_filled(at + Vec2::new(s * 0.25, -s * 0.1), s * 0.28, col);
    p.add(egui::Shape::convex_polygon(vec![at + Vec2::new(-s * 0.52, 0.0), at + Vec2::new(s * 0.52, 0.0), at + Vec2::new(0.0, s * 0.5)], col, egui::Stroke::NONE));
}

/// The 3×9 item grid with the game's icons (greyed when missing), `cell` px per square.
pub fn grid(ui: &mut egui::Ui, card: Option<&SaveCard>, cell: f32) {
    let gap = 4.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(9.0 * cell + 8.0 * gap, 3.0 * cell + 2.0 * gap), egui::Sense::hover());
    for (r, row) in GRID.iter().enumerate() {
        for (i, (item, label, levels, colour)) in row.iter().enumerate() {
            let lv = level(card, item);
            let (label, owned) = (i18n::t(label), lv > 0);
            let cr = Rect::from_min_size(rect.min + Vec2::new(i as f32 * (cell + gap), r as f32 * (cell + gap)), Vec2::splat(cell));
            let p = ui.painter();
            p.rect(cr, cell * 0.22, if owned { st::alpha(c(*colour), 0.22) } else { st::alpha(st::BG, 0.55) }, egui::Stroke::new(1.0, if owned { st::alpha(c(*colour), 0.7) } else { st::LINE }), egui::StrokeKind::Inside);
            let name = icons::icon_name(item, lv);
            match name.and_then(|n| st::item_icon(ui.ctx(), n, owned)) {
                Some(t) => { ui.painter().image(t.id(), cr.shrink(cell * 0.1), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE); }
                None => { ui.painter().text(cr.center(), Align2::CENTER_CENTER, label.chars().next().unwrap_or('?').to_string(), st::extra(cell * 0.4), if owned { st::TEXT } else { st::alpha(st::MUTED, 0.5) }); }
            }
            if *levels > 1 && lv > 1 {
                let b = Pos2::new(cr.right() - 3.0, cr.bottom() - 2.0);
                ui.painter().text(b + Vec2::splat(1.0), Align2::RIGHT_BOTTOM, lv.to_string(), st::extra(cell * 0.3), Color32::BLACK);
                ui.painter().text(b, Align2::RIGHT_BOTTOM, lv.to_string(), st::extra(cell * 0.3), st::GOLD);
            }
            let tip = if owned { if *levels > 1 { trf!("{label} (niveau {lv})", "{label} (level {lv})") } else { label.to_string() } } else { trf!("{label} : pas encore", "{label}: not yet") };
            st::hover_name(ui, cr, &tip);
        }
    }
}

/// Stones, the medallion ring and the songs, in a block `w` wide.
pub fn quest(ui: &mut egui::Ui, card: Option<&SaveCard>, w: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 92.0), egui::Sense::hover());
    let p = ui.painter();
    // Stones: three gems.
    for (i, (item, label, col)) in STONES.iter().enumerate() {
        let (label, owned) = (i18n::t(label), level(card, item) > 0);
        let at = rect.min + Vec2::new(11.0 + i as f32 * 22.0, 46.0);
        let colr = if owned { c(*col) } else { st::alpha(st::MUTED, 0.2) };
        p.add(egui::Shape::convex_polygon(vec![at + Vec2::new(0.0, -12.0), at + Vec2::new(9.0, 0.0), at + Vec2::new(0.0, 12.0), at + Vec2::new(-9.0, 0.0)], colr, egui::Stroke::new(1.0, st::alpha(Color32::WHITE, if owned { 0.5 } else { 0.1 }))));
        st::hover_name(ui, Rect::from_center_size(at, Vec2::splat(22.0)), &if owned { label.to_string() } else { trf!("{label} : pas encore", "{label}: not yet") });
    }
    // Medallions: a ring, clockwise from the top.
    let mc = rect.min + Vec2::new(116.0, 46.0);
    for (i, (item, label, col)) in MEDALLIONS.iter().enumerate() {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 6.0;
        let at = mc + Vec2::new(a.cos(), a.sin()) * 28.0;
        let (label, owned) = (i18n::t(label), level(card, item) > 0);
        ui.painter().circle(at, 10.0, if owned { c(*col) } else { st::alpha(st::MUTED, 0.18) }, egui::Stroke::new(1.5, st::alpha(Color32::WHITE, if owned { 0.55 } else { 0.1 })));
        st::hover_name(ui, Rect::from_center_size(at, Vec2::splat(20.0)), &trf!("Médaillon : {label}{}", "Medallion: {label}{}", if owned { "" } else { tr!(" (pas encore)", " (not yet)") }));
    }
    // Songs: two rows of six notes.
    let sx = rect.left() + 170.0;
    let sw = ((w - 180.0) / 6.0).clamp(18.0, 34.0);
    for (i, (item, label, col)) in SONGS.iter().enumerate() {
        let (label, owned) = (i18n::t(label), level(card, item) > 0);
        let at = Pos2::new(sx + (i % 6) as f32 * sw + sw / 2.0, rect.top() + 26.0 + (i / 6) as f32 * 38.0);
        let colr = if owned { c(*col) } else { st::alpha(st::MUTED, 0.22) };
        ui.painter().circle_filled(at + Vec2::new(-3.0, 6.0), 5.5, colr);
        ui.painter().line_segment([at + Vec2::new(2.0, 6.0), at + Vec2::new(2.0, -10.0)], egui::Stroke::new(2.0, colr));
        ui.painter().line_segment([at + Vec2::new(2.0, -10.0), at + Vec2::new(8.0, -6.0)], egui::Stroke::new(2.0, colr));
        st::hover_name(ui, Rect::from_center_size(at, Vec2::new(sw, 30.0)), &if owned { label.to_string() } else { trf!("{label} : pas encore", "{label}: not yet") });
    }
}

/// Hearts, Gold Skulltulas and rupees, each with its picture.
pub fn counters(ui: &mut egui::Ui, card: &SaveCard) {
    let rupees = card.rupees.map(|r| r.to_string()).unwrap_or_else(|| "—".into());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (icon, n, name) in [("", card.hearts.to_string(), tr!("Cœurs", "Hearts")), ("Item_Token_Gold", card.skulltulas.to_string(), tr!("Skulltulas d'or", "Gold Skulltulas")), ("Obj_Rupee_Green", rupees, tr!("Rubis, à la dernière sauvegarde du jeu", "Rupees, at the game's last save"))] {
            let g = ui.painter().layout_no_wrap(n, st::extra(15.0), st::TEXT);
            let (r, _) = ui.allocate_exact_size(Vec2::new(26.0 + g.size().x + 14.0, 26.0), egui::Sense::hover());
            let at = Rect::from_min_size(r.min, Vec2::splat(26.0));
            match if icon.is_empty() { None } else { st::item_icon(ui.ctx(), icon, true) } {
                Some(t) => { ui.painter().image(t.id(), at.shrink(1.0), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE); }
                None if icon.is_empty() => heart(ui.painter(), at.center(), 18.0, true),
                None => { ui.painter().circle_filled(at.center(), 7.0, if icon == "Obj_Rupee_Green" { st::GREEN } else { st::GOLD }); }
            }
            ui.painter().galley(Pos2::new(at.right() + 6.0, r.center().y - g.size().y / 2.0), g, st::TEXT);
            st::hover_name(ui, r, name);
        }
    });
}

/// The whole card (Parties page): name, slot, hearts, Skulltulas, checks, then grid and quest.
pub fn full(ui: &mut egui::Ui, card: Option<&SaveCard>, name: &str, progress: Option<(usize, usize)>) {
    egui::Frame::new().fill(st::alpha(st::SURFACE, 0.92)).stroke(egui::Stroke::new(1.5, st::alpha(st::GOLD, 0.45))).corner_radius(22).inner_margin(egui::Margin::symmetric(20, 16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(name).font(st::title(20.0)));
                let slot = card.map(|c| if c.slot.is_empty() { tr!("Partie en cours", "Current game").to_string() } else { trf!("Emplacement {}", "Slot {}", c.slot) }).unwrap_or_else(|| tr!("Pas encore de sauvegarde lue", "No save read yet").into());
                ui.label(egui::RichText::new(slot).font(st::text(12.5)).color(st::MUTED));
            });
            ui.add_space(18.0);
            let hearts = card.map(|c| c.hearts).unwrap_or(3);
            let (hr, _) = ui.allocate_exact_size(Vec2::new(10.0 * 17.0, 34.0), egui::Sense::hover());
            for i in 0..20 {
                if i >= hearts.max(3) as usize && i >= 3 { break; }
                heart(ui.painter(), hr.min + Vec2::new(8.0 + (i % 10) as f32 * 17.0, 8.0 + (i / 10) as f32 * 16.0), 13.0, (i as i64) < hearts);
            }
            ui.add_space(12.0);
            if let Some(t) = st::item_icon(ui.ctx(), "Item_Token_Gold", true) { ui.add(egui::Image::new(&t).fit_to_exact_size(Vec2::splat(24.0))); }
            ui.label(egui::RichText::new(card.map(|c| c.skulltulas).unwrap_or(0).to_string()).font(st::extra(15.0)));
            if let Some(n) = card.and_then(|c| c.rupees) {
                ui.add_space(8.0);
                if let Some(t) = st::item_icon(ui.ctx(), "Obj_Rupee_Green", true) { ui.add(egui::Image::new(&t).fit_to_exact_size(Vec2::splat(24.0))); }
                let r = ui.label(egui::RichText::new(trf!("{n} rubis", "{n} rupees")).font(st::extra(15.0))).rect;
                st::hover_name(ui, r, tr!("À la dernière sauvegarde du jeu", "At the game's last save"));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some((d, n)) = progress {
                    ui.label(egui::RichText::new(trf!("{d} / {n} vérifications", "{d} / {n} checks")).font(st::extra(14.0)).color(st::GOLD));
                }
            });
        });
        ui.add_space(10.0);
        ui.horizontal_top(|ui| {
            let cell = ((ui.available_width() - 360.0 - 32.0) / 9.0).clamp(30.0, 46.0);
            grid(ui, card, cell);
            ui.add_space(20.0);
            quest(ui, card, 360.0);
        });
    });
}
