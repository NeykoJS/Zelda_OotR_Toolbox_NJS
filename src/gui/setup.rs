//! Configuration: the Longshot install (read from the launcher), what was found, preferences.
use super::app::App;
use super::style::{self as st, Btn};
use egui::{RichText, Vec2};
use serde_json::Value;
use std::path::Path;

pub fn check_nup(nup: &str) -> (bool, String) {
    let nup = nup.trim();
    if nup.is_empty() { return (false, "Mets ton fichier du jeu (.nup) dans le dossier GAME, à côté de la Toolbox.".into()); }
    let path = Path::new(nup);
    if !path.is_file() { return (false, "Aucun fichier à cet endroit.".into()); }
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) as f64 / 1e9;
    (true, format!("Fichier .nup du jeu trouvé ({} Go)", format!("{size:.1}").replace('.', ",")))
}

pub fn check_mods(mods: &str) -> (bool, String) {
    let mods = mods.trim();
    if mods.is_empty() { return (false, "Dossier des mods pas encore trouvé.".into()); }
    match crate::randomizer::mods_folder::validate_mod_directory(Path::new(mods)) {
        Ok(_) => (true, format!("Dossier des mods : {mods}")),
        Err(_) => (false, "Ce n'est pas un dossier de mods de Longshot.".into()),
    }
}

/// A folder picked with Parcourir: a Longshot 4 install (or one of its folders).
fn use_folder(app: &mut App, folder: &Path) {
    match crate::longshot4::discover(folder) {
        Some(ls) => {
            app.set_mods(ls.mods_dir().to_string_lossy().to_string());
            if let Some(n) = &ls.nup { app.set_nup(n.to_string_lossy().to_string()); }
            app.write_state("longshot_dir", Value::from(folder.to_string_lossy().to_string()));
            app.notify(format!("{} trouvé.", ls.label()));
            app.longshot = Some(ls);
            if app.library.is_none() { app.open_library(); }
        }
        None => app.error("Aucune installation de Longshot 4 dans ce dossier. Choisis le dossier qui contient LongshotLauncher.exe."),
    }
}

fn check_row(ui: &mut egui::Ui, ok: bool, warn: bool, title: &str, detail: &str) {
    st::tinted(14, 14, 12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 38.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(12.0, 0.0);
            let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::hover());
            let good = ok && !warn;
            let c = if good { st::GREEN } else { st::AMBER };
            ui.painter().circle_filled(r.center(), 14.0, st::alpha(c, 0.15));
            if good { st::check(ui.painter(), r.center(), 16.0, 1.8, c); }
            else { ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "!", st::extra(15.0), c); }
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                st::line(ui, title, st::semi(15.0), st::TEXT);
                st::line(ui, detail, st::text(13.0), st::MUTED);
            });
        });
    });
}

const PREFS: [(&str, &str, &str, bool, bool); 11] = [
    ("pref_notifications", "Notifications en jeu", "Objets reçus et envoyés affichés par-dessus le jeu", true, true),
    ("pref_close_on_launch", "Fermer la Toolbox au lancement", "Elle se rouvre quand tu quittes le jeu", false, true),
    ("pref_sound", "Son quand un check se débloque", "Un petit son discret", true, true),
    ("pref_minimap", "Checks sur la minimap du jeu", "Dessinés sur la minimap du jeu · F9 les affiche ou les masque", true, true),
    ("pref_map_on_top", "Carte toujours au premier plan", "La carte détachée reste visible pendant que tu joues", true, true),
    ("pref_backup", "Copie de sécurité des sauvegardes", "Avant chaque lancement, les 5 dernières sont gardées", true, true),
    ("pref_tick_kept", "Cocher les rubis et cœurs gardés", "Avec « Garder rubis et cœurs si plein », la source compte comme faite", false, false),
    ("turbo_a", "Turbo A", "Garde A appuyé : les dialogues défilent vite", false, false),
    ("pref_skip_x", "Passer avec X", "Un appui sur X passe la cinématique (X puis + automatiquement)", false, false),
    ("check_updates", "Mises à jour au démarrage", "Demande à GitHub s'il existe une nouvelle version", true, true),
    ("experimental_updates", "Versions de test", "Signaler aussi les préversions", false, true),
];

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let (nup_ok, nup_text) = check_nup(&app.nup);
    let (mods_ok, _) = check_mods(&app.mods);
    let title = if app.longshot.is_some() && nup_ok && mods_ok { "Tout est prêt pour jouer" } else { "Encore un petit réglage" };
    st::head(ui, "Configuration", title, "La Toolbox vérifie ton installation à chaque démarrage.");
    ui.add_space(20.0);
    // For one frame, a window made smaller is not zoomed out yet: the widths below stay positive.
    let w = ui.available_width().max(800.0);
    let h = st::rest(ui).max(420.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        ui.allocate_ui_with_layout(Vec2::new(w - 510.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            st::panel().show(ui, |ui| {
                ui.set_width(w - 510.0 - 50.0);
                st::line(ui, "Dossier de Longshot", st::title(22.0), st::TEXT);
                ui.add_space(14.0);
                let mut dir = app.longshot.as_ref().map(|l| l.home.parent().and_then(|p| p.parent()).unwrap_or(&l.home).to_string_lossy().to_string()).unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    st::field(ui, &mut dir, "Dossier qui contient LongshotLauncher.exe", ui.available_width() - 123.0);
                    if st::pill_sized(ui, Btn::Ghost, "Parcourir", true, 46.0, 14.0).clicked() {
                        if let Some(f) = rfd::FileDialog::new().set_title("Dossier de Longshot (celui de LongshotLauncher.exe)").pick_folder() { use_folder(app, &f); }
                    }
                });
                let gap = |ui: &mut egui::Ui| { ui.add_space(14.0); };
                ui.add_space(14.0);
                match &app.longshot {
                    Some(ls) if ls.tested() => check_row(ui, true, false, &format!("{} trouvé", ls.label()), &format!("Le jeu se lance directement depuis la Toolbox · profil « {} »", ls.profile_name)),
                    Some(ls) => check_row(ui, true, true, &format!("{} trouvé", ls.label()), "Version pas encore testée avec la Toolbox : tout devrait marcher, signale un souci sur GitHub."),
                    None if app.ext.first_launcher.is_some() => check_row(ui, false, true, "Longshot à préparer", "Ouvre-le une première fois pour créer un profil et construire le jeu."),
                    None => check_row(ui, false, true, "Longshot 4 introuvable", "Place la Toolbox à côté du dossier Longshot, ou choisis-le avec Parcourir."),
                }
                gap(ui);
                check_row(ui, nup_ok, false, if nup_ok { "Fichiers du jeu présents" } else { "Fichiers du jeu introuvables" }, &nup_text);
                gap(ui);
                let n_parties = app.library.as_ref().and_then(|l| l.list().ok()).map(|v| v.len()).unwrap_or(0);
                let mods = if app.mods.is_empty() { None } else { Some(std::path::PathBuf::from(&app.mods)) };
                let slots = crate::tracker::save_locations::save_slots(crate::tracker::save_locations::longshot_account(mods.as_deref()).as_deref()).len();
                check_row(ui, mods_ok, false, if slots > 0 || n_parties > 0 { "Sauvegardes trouvées" } else { "Pas encore de sauvegarde" },
                    &format!("{slots} emplacement{} utilisé{} · {n_parties} partie{} gardée{}", if slots > 1 { "s" } else { "" }, if slots > 1 { "s" } else { "" }, if n_parties > 1 { "s" } else { "" }, if n_parties > 1 { "s" } else { "" }));
                gap(ui);
                check_row(ui, true, false, "Archipelago prêt", "Client intégré, rien à installer (AP 0.6.6)");
                gap(ui);
                if !super::tracker::catalogue_path().is_file() {
                    check_row(ui, false, false, "Tracker 100 % incomplet", "vanilla_catalogue.json doit être dans data\\app");
                    gap(ui);
                }
                super::ext_updates::row(app, ui);
                if let Some(exe) = app.ext.first_launcher.clone() {
                    ui.add_space(14.0);
                    if st::pill_sized(ui, Btn::Ghost, "Ouvrir Longshot", true, 46.0, 14.0).clicked() { app.open_first_launcher(&exe); }
                }
                if let Some(ls) = app.longshot.clone().filter(|l| l.launcher_exe.is_some()) {
                    ui.add_space(8.0);
                    let r = ui.add(egui::Label::new(RichText::new("Graphismes, manette, résolution : ouvrir les réglages Longshot").font(st::text(12.0)).color(st::MUTED)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.hovered() { ui.painter().hline(r.rect.x_range(), r.rect.bottom(), egui::Stroke::new(1.0, st::MUTED)); }
                    if r.clicked() { if let Err(e) = crate::longshot4::open_launcher(&ls) { app.error(e); } }
                }
            });
        });
        ui.allocate_ui_with_layout(Vec2::new(490.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            st::panel().show(ui, |ui| {
                ui.set_width(440.0);
                st::line(ui, "Préférences", st::title(22.0), st::TEXT);
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height((h.min(555.0) - 50.0 - 35.0).max(200.0)).min_scrolled_height((h.min(555.0) - 85.0).max(200.0)).show(ui, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 8, top: 0, bottom: 0 }).show(ui, |ui| {
                        for (key, label, sub, default, ready) in PREFS {
                            let mut on = ready && app.pref(key, default);
                            let sub = if ready { sub.to_string() } else { format!("{sub} · bientôt") };
                            if st::toggle_row(ui, &mut on, label, &sub, ready) {
                                app.write_state(key, Value::Bool(on));
                                match key { "turbo_a" => app.turbo_enabled = on, "experimental_updates" => super::ext_updates::check_for_updates(app), "check_updates" if on => super::ext_updates::check_for_updates(app), _ => {} }
                            }
                        }
                    });
                });
            });
        });
    });
}
