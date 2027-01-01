//! Updates on screen: the row of the Configuration page and the reminder of the Accueil.
use super::app::App;
use super::style::{self as st, Btn};
use crate::updates::{State, PAGE};
use egui::Vec2;

pub fn check_for_updates(app: &mut App) {
    app.ext.updates.start(app.pref("experimental_updates", false), app.ctx.clone());
}

/// At startup, unless « Mises à jour au démarrage » is off.
pub fn started(app: &mut App) {
    if app.pref("check_updates", true) { check_for_updates(app); }
}

/// Configuration: this version, what the last check said, and the button to check again or go to GitHub.
pub fn row(app: &mut App, ui: &mut egui::Ui) {
    let state = app.ext.updates.state();
    let (title, detail) = match &state {
        State::Available(v) => (trf!("Version {v} disponible", "Version {v} available"), tr!("Il suffit de remplacer l'exe : parties et réglages restent.", "Just replace the exe: playthroughs and settings stay.")),
        other => (trf!("Toolbox {} prête", "Toolbox {} ready", crate::paths::VERSION), match other {
            State::Checking => tr!("Vérification sur GitHub…", "Checking GitHub…"),
            State::UpToDate => tr!("C'est la dernière version", "You have the latest version"),
            State::Failed => tr!("GitHub ne répond pas. La Toolbox marche aussi sans internet.", "GitHub is not responding. The Toolbox works offline too."),
            _ => tr!("Mises à jour pas encore vérifiées", "Updates not checked yet"),
        }),
    };
    let new = matches!(state, State::Available(_));
    st::tinted(14, 14, 12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 38.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(12.0, 0.0);
            let (kind, label) = if new { (Btn::Gold, tr!("Voir sur GitHub", "See on GitHub")) } else { (Btn::Ghost, tr!("Mises à jour", "Updates")) };
            if st::pill(ui, kind, label, state != State::Checking).clicked() {
                if new { crate::winapi::open_url(PAGE) } else { check_for_updates(app) }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::hover());
                let c = if new { st::GOLD } else { st::GREEN };
                ui.painter().circle_filled(r.center(), 14.0, st::alpha(c, 0.15));
                if new { ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "+", st::extra(16.0), c); }
                else { st::check(ui.painter(), r.center(), 16.0, 1.8, c); }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    st::line(ui, title, st::semi(15.0), if new { st::GOLD } else { st::TEXT });
                    st::line(ui, detail, st::text(13.0), st::MUTED);
                });
            });
        });
    });
}

/// Accueil: shown above the name of the game only when there is a newer version.
pub fn reminder(app: &App, ui: &mut egui::Ui, at: egui::Pos2) {
    let State::Available(v) = app.ext.updates.state() else { return };
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(at, Vec2::new(420.0, 30.0))));
    if st::soft_pill(&mut ui, &trf!("Version {v} disponible · Voir sur GitHub", "Version {v} available · See on GitHub"), st::GOLD).clicked() { crate::winapi::open_url(PAGE); }
}
