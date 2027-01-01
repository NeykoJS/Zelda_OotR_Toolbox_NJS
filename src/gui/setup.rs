//! Configuration: the Longshot install (read from the launcher), what was found, preferences.
use crate::i18n;
use super::app::App;
use super::style::{self as st, Btn};
use egui::{RichText, Vec2};
use serde_json::Value;
use std::path::Path;

pub fn check_nup(nup: &str) -> (bool, String) {
    let nup = nup.trim();
    if nup.is_empty() { return (false, tr!("Mets ton fichier du jeu (.nup) dans le dossier GAME, à côté de la Toolbox.", "Put your game file (.nup) in the GAME folder, next to the Toolbox.").into()); }
    let path = Path::new(nup);
    if !path.is_file() { return (false, tr!("Aucun fichier à cet endroit.", "No file at this place.").into()); }
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) as f64 / 1e9;
    (true, trf!("Fichier .nup du jeu trouvé ({} Go)", "Game .nup file found ({} GB)", if i18n::en() { format!("{size:.1}") } else { format!("{size:.1}").replace('.', ",") }))
}

pub fn check_mods(mods: &str) -> (bool, String) {
    let mods = mods.trim();
    if mods.is_empty() { return (false, tr!("Dossier des mods pas encore trouvé.", "Mods folder not found yet.").into()); }
    match crate::randomizer::mods_folder::validate_mod_directory(Path::new(mods)) {
        Ok(_) => (true, trf!("Dossier des mods : {mods}", "Mods folder: {mods}")),
        Err(_) => (false, tr!("Ce n'est pas un dossier de mods de Longshot.", "This is not a Longshot mods folder.").into()),
    }
}

/// A folder picked with Parcourir: a Longshot 4 install (or one of its folders).
fn use_folder(app: &mut App, folder: &Path) {
    match crate::longshot4::discover(folder) {
        Some(ls) => {
            app.set_mods(ls.mods_dir().to_string_lossy().to_string());
            if let Some(n) = &ls.nup { app.set_nup(n.to_string_lossy().to_string()); }
            app.write_state("longshot_dir", Value::from(folder.to_string_lossy().to_string()));
            app.notify(trf!("{} trouvé.", "{} found.", ls.label()));
            app.longshot = Some(ls);
            if app.library.is_none() { app.open_library(); }
        }
        None => app.error(tr!("Aucune installation de Longshot 4 dans ce dossier. Choisis le dossier qui contient LongshotLauncher.exe.", "No Longshot 4 installation in this folder. Choose the folder that holds LongshotLauncher.exe.")),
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

fn prefs() -> [(&'static str, &'static str, &'static str, bool); 8] {
    [
    ("pref_notifications", tr!("Notifications en jeu", "In-game notifications"), tr!("Objets reçus et envoyés affichés par-dessus le jeu", "Items received and sent, shown over the game"), true),
    ("pref_close_on_launch", tr!("Fermer la Toolbox au lancement", "Minimize the Toolbox at launch"), tr!("Elle se rouvre quand tu quittes le jeu", "It comes back when you quit the game"), false),
    ("pref_sound", tr!("Son quand un check se débloque", "Sound when a check unlocks"), tr!("Un petit son discret", "A soft little chime"), true),
    ("pref_minimap", tr!("Checks sur la minimap du jeu", "Checks on the game's minimap"), tr!("Dessinés sur la minimap du jeu · F9 les affiche ou les masque", "Drawn on the game's minimap · F9 shows or hides them"), true),
    ("pref_map_on_top", tr!("Carte toujours au premier plan", "Map always on top"), tr!("La carte détachée reste visible pendant que tu joues", "The detached map stays visible while you play"), true),
    ("pref_backup", tr!("Copie de sécurité des sauvegardes", "Back up the saves"), tr!("Avant chaque lancement, les 5 dernières sont gardées", "Before each launch, the last 5 are kept"), true),
    ("check_updates", tr!("Mises à jour au démarrage", "Updates at startup"), tr!("Demande à GitHub s'il existe une nouvelle version", "Asks GitHub whether a new version exists"), true),
    ("experimental_updates", tr!("Versions de test", "Test versions"), tr!("Signaler aussi les préversions", "Tell me about pre-releases too"), false),
    ]
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let (nup_ok, nup_text) = check_nup(&app.nup);
    let (mods_ok, _) = check_mods(&app.mods);
    let title = if app.longshot.is_some() && nup_ok && mods_ok { tr!("Tout est prêt pour jouer", "Everything is ready to play") } else { tr!("Encore un petit réglage", "One more small thing") };
    st::head(ui, tr!("Configuration", "Setup"), title, tr!("La Toolbox vérifie ton installation à chaque démarrage.", "The Toolbox checks your installation every time it starts."));
    ui.add_space(20.0);
    // For one frame, a window made smaller is not zoomed out yet: the widths below stay positive.
    let w = ui.available_width().max(800.0);
    let h = st::rest(ui).max(420.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        ui.allocate_ui_with_layout(Vec2::new(w - 510.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            st::panel().show(ui, |ui| {
                ui.set_width(w - 510.0 - 50.0);
                st::line(ui, tr!("Dossier de Longshot", "Longshot folder"), st::title(22.0), st::TEXT);
                ui.add_space(14.0);
                let mut dir = app.longshot.as_ref().map(|l| l.home.parent().and_then(|p| p.parent()).unwrap_or(&l.home).to_string_lossy().to_string()).unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    st::field(ui, &mut dir, tr!("Dossier qui contient LongshotLauncher.exe", "Folder that holds LongshotLauncher.exe"), ui.available_width() - 123.0);
                    if st::pill_sized(ui, Btn::Ghost, tr!("Parcourir", "Browse"), true, 46.0, 14.0).clicked() {
                        if let Some(f) = rfd::FileDialog::new().set_title(tr!("Dossier de Longshot (celui de LongshotLauncher.exe)", "Longshot folder (the one with LongshotLauncher.exe)")).pick_folder() { use_folder(app, &f); }
                    }
                });
                let gap = |ui: &mut egui::Ui| { ui.add_space(14.0); };
                ui.add_space(14.0);
                match &app.longshot {
                    Some(ls) if ls.tested() => check_row(ui, true, false, &trf!("{} trouvé", "{} found", ls.label()), &trf!("Le jeu se lance directement depuis la Toolbox · profil « {} »", "The game starts straight from the Toolbox · profile “{}”", ls.profile_name)),
                    Some(ls) => check_row(ui, true, true, &trf!("{} trouvé", "{} found", ls.label()), tr!("Version pas encore testée avec la Toolbox : tout devrait marcher, signale un souci sur GitHub.", "Version not tried with the Toolbox yet: everything should work, report any problem on GitHub.")),
                    None if app.ext.first_launcher.is_some() => check_row(ui, false, true, tr!("Longshot à préparer", "Longshot to set up"), tr!("Ouvre-le une première fois pour créer un profil et construire le jeu.", "Open it once to create a profile and build the game.")),
                    None => check_row(ui, false, true, tr!("Longshot 4 introuvable", "Longshot 4 not found"), tr!("Place la Toolbox à côté du dossier Longshot, ou choisis-le avec Parcourir.", "Put the Toolbox next to the Longshot folder, or choose it with Browse.")),
                }
                gap(ui);
                check_row(ui, nup_ok, false, if nup_ok { tr!("Fichiers du jeu présents", "Game files present") } else { tr!("Fichiers du jeu introuvables", "Game files not found") }, &nup_text);
                gap(ui);
                let (n_parties, slots) = match &app.library { Some(l) => { let s = super::shelf::shelf(app, l); (s.games.len(), s.installed.slots) } None => (0, 0) };
                check_row(ui, mods_ok, false, if slots > 0 || n_parties > 0 { tr!("Sauvegardes trouvées", "Saves found") } else { tr!("Pas encore de sauvegarde", "No save yet") },
                    &format!("{} · {}", i18n::plural(slots as usize, tr!("emplacement utilisé", "slot used"), tr!("emplacements utilisés", "slots used")), i18n::plural(n_parties, tr!("partie gardée", "playthrough kept"), tr!("parties gardées", "playthroughs kept"))));
                gap(ui);
                check_row(ui, true, false, tr!("Archipelago prêt", "Archipelago ready"), tr!("Client intégré, rien à installer (AP 0.6.6)", "Built-in client, nothing to install (AP 0.6.6)"));
                gap(ui);
                if !super::tracker::catalogue_path().is_file() {
                    check_row(ui, false, false, tr!("Tracker 100 % incomplet", "100% tracker incomplete"), tr!("vanilla_catalogue.json doit être dans data\\app", "vanilla_catalogue.json must be in data\\app"));
                    gap(ui);
                }
                super::ext_updates::row(app, ui);
                if let Some(exe) = app.ext.first_launcher.clone() {
                    ui.add_space(14.0);
                    if st::pill_sized(ui, Btn::Ghost, tr!("Ouvrir Longshot", "Open Longshot"), true, 46.0, 14.0).clicked() { app.open_first_launcher(&exe); }
                }
                if let Some(ls) = app.longshot.clone().filter(|l| l.launcher_exe.is_some()) {
                    ui.add_space(8.0);
                    let r = ui.add(egui::Label::new(RichText::new(tr!("Graphismes, manette, résolution : ouvrir les réglages Longshot", "Graphics, controller, resolution: open the Longshot settings")).font(st::text(12.0)).color(st::MUTED)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if r.hovered() { ui.painter().hline(r.rect.x_range(), r.rect.bottom(), egui::Stroke::new(1.0, st::MUTED)); }
                    if r.clicked() { if let Err(e) = crate::longshot4::open_launcher(&ls) { app.error(e); } }
                }
            });
        });
        ui.allocate_ui_with_layout(Vec2::new(490.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            st::panel().show(ui, |ui| {
                ui.set_width(440.0);
                ui.horizontal(|ui| {
                    st::line(ui, tr!("Préférences", "Preferences"), st::title(22.0), st::TEXT);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(8.0);
                        // Each language in its own words: whoever needs the other one can find it.
                        ui.allocate_ui(Vec2::new(190.0, 36.0), |ui| {
                            let now = i18n::en() as usize;
                            let chosen = st::segmented(ui, &["Français", "English"], now, 28.0);
                            if chosen != now { app.set_language(chosen == 1); }
                        });
                    });
                });
                ui.add_space(12.0);
                egui::ScrollArea::vertical().max_height((h.min(555.0) - 50.0 - 35.0).max(200.0)).min_scrolled_height((h.min(555.0) - 85.0).max(200.0)).show(ui, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 8, top: 0, bottom: 0 }).show(ui, |ui| {
                        for (key, label, sub, default) in prefs() {
                            let mut on = app.pref(key, default);
                            if st::toggle(ui, &mut on, label, sub) {
                                app.write_state(key, Value::Bool(on));
                                match key { "experimental_updates" => super::ext_updates::check_for_updates(app), "check_updates" if on => super::ext_updates::check_for_updates(app), _ => {} }
                            }
                        }
                    });
                });
            });
        });
    });
}
