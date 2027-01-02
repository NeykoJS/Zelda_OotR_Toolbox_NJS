//! Mods: every mod of the game and the ones waiting aside, read only (the Toolbox switches them
//! by itself when a game is chosen), plus the comfort options of standard games.
use super::app::App;
use super::style::{self as st, Btn};
use crate::mods_overview::{installed_qol, mods_overview, qol_install_allowed};
use egui::Vec2;

pub fn refresh(app: &mut App) {
    let lib = app.active_library();
    let mods = app.mods.trim().to_string();
    app.ext.mods_active_text = match lib.as_ref().and_then(|l| l.get_active()) {
        None => tr!("Aucune partie choisie : le dossier des mods est montré tel quel.", "No playthrough chosen: the mods folder is shown as it is.").into(),
        Some(a) if a.is_standard() => trf!("Partie active : « {} » (standard). Elle joue avec OoT_QoL et sans seed.", "Active playthrough: “{}” (standard). It plays with OoT_QoL and no seed.", a.name()),
        Some(a) => trf!("Partie active : « {} ». Elle joue avec sa seed ; OoT_QoL attend de côté.", "Active playthrough: “{}”. It plays with its seed; OoT_QoL waits aside.", a.name()),
    };
    let mut rows = mods_overview(&mods, lib.as_deref());
    let order = |s: &str| match s { "Active" => 0, "Set aside" => 1, "Kept with its save" => 2, _ => 3 };
    rows.sort_by_key(|r| order(&r.state));
    app.ext.mods_rows = rows;
    let (options, where_) = installed_qol(&mods, app.library.as_deref());
    let opts: Vec<(String, bool)> = match options {
        Some(o) => o,
        None => {
            let saved = app.state.get("qol_options").and_then(|v| v.as_object()).cloned().unwrap_or_default();
            ["intro_skip", "fast_chests", "tracking_markers"].iter()
                .map(|n| (n.to_string(), saved.get(*n).map(crate::randomizer::save_patch::truthy).unwrap_or(true))).collect()
        }
    };
    for slot in app.qol_options.iter_mut() {
        if let Some((_, v)) = opts.iter().find(|(n, _)| n == slot.0) { slot.1 = *v; }
    }
    app.qol_options[2].1 = true;
    app.ext.qol_where = where_;
    app.ext.qol_allowed = qol_install_allowed(&mods, lib.as_deref());
}

fn state_fr(s: &str) -> (&'static str, egui::Color32) {
    match s {
        "Active" => ("Active", st::GREEN),
        "Set aside" => (tr!("De côté", "Set aside"), st::MUTED),
        "Kept with its save" => (tr!("Rangée", "Stored"), egui::Color32::from_rgb(0x6F, 0xB7, 0xD8)),
        _ => (tr!("Autre", "Other"), st::MUTED),
    }
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    if app.ext.mods_rows.is_empty() && app.ext.mods_active_text.is_empty() { refresh(app); }
    st::head(ui, "Mods", tr!("Les mods de ton jeu", "Your game's mods"), tr!("La Toolbox range et ressort les mods toute seule quand tu changes de partie.", "The Toolbox puts mods away and back on its own when you switch playthroughs."));
    ui.add_space(20.0);
    let w = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        ui.allocate_ui_with_layout(Vec2::new(w - 510.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            st::panel().inner_margin(egui::Margin::symmetric(24, 20)).show(ui, |ui| {
                ui.set_width(w - 510.0 - 50.0);
                let r = st::line(ui, tr!("Installés", "Installed"), st::title(22.0), st::TEXT);
                r.on_hover_text(&app.ext.mods_active_text);
                ui.add_space(14.0);
                if app.ext.mods_rows.is_empty() {
                    st::muted(ui, if app.mods.trim().is_empty() { tr!("Le dossier des mods n'est pas trouvé : vois la page Configuration.", "The mods folder was not found: see the Setup page.") } else { tr!("Aucun mod pour l'instant. La Toolbox installe la seed ou OoT_QoL toute seule quand tu choisis une partie.", "No mod yet. The Toolbox installs the seed or OoT_QoL on its own when you choose a playthrough.") });
                }
                let palette = [egui::Color32::from_rgb(0x2E, 0x4A, 0x34), egui::Color32::from_rgb(0x3D, 0x2E, 0x46), egui::Color32::from_rgb(0x4A, 0x3A, 0x22), egui::Color32::from_rgb(0x22, 0x3D, 0x4A)];
                for (i, r) in app.ext.mods_rows.iter().enumerate() {
                    let (label, color) = state_fr(&r.state);
                    if i > 0 { ui.add_space(6.0); }
                    st::tinted(16, 16, 14).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(14.0, 0.0);
                            let (t, _) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
                            ui.painter().rect_filled(t, 12.0, palette[i % 4]);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let g = ui.painter().layout_no_wrap(label.to_string(), st::extra(12.0), color);
                                let (c, _) = ui.allocate_exact_size(g.size() + Vec2::new(24.0, 10.0), egui::Sense::hover());
                                ui.painter().rect_filled(c, 12.0, st::alpha(color, if color == st::MUTED { 0.12 } else { 0.15 }));
                                ui.painter().galley(c.center() - g.size() / 2.0, g, color);
                                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                    ui.add_space(1.0);
                                    let name = if r.kind == "Randomizer seed" { format!("Seed {}", r.name.trim_start_matches("OoT_Randomizer_").chars().take(8).collect::<String>()) } else { r.name.clone() };
                                    st::cut(ui, name, st::extra(15.0), st::TEXT);
                                    st::cut(ui, &r.detail, st::text(13.0), st::MUTED);
                                });
                            });
                        });
                    });
                }
            });
        });
        ui.allocate_ui_with_layout(Vec2::new(490.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            st::panel().inner_margin(24).show(ui, |ui| {
                ui.set_width(440.0);
                st::line(ui, tr!("Confort de jeu", "Quality of life"), st::title(22.0), st::TEXT);
                ui.add_space(6.0);
                st::muted(ui, tr!("Ces options restent actives avec toutes tes parties, à côté du mod de la seed. Longshot demande une fois ton accord pour chaque mod, au lancement du jeu.", "These options stay on with all your playthroughs, next to the seed's mod. Longshot asks for your approval once per mod, when the game starts."));
                ui.add_space(10.0);
                for (key, label, sub) in comfort() {
                    let mut on = app.pref(key, false);
                    if st::toggle(ui, &mut on, label, sub) { set_comfort(app, key, on); }
                }
                ui.add_space(6.0);
                st::muted(ui, tr!("Ocarina : sors-le, garde ZL (L2, LT) pour ouvrir la liste des chants. Gauche et droite de la croix directionnelle choisissent, bas joue. B arrête. Si tu as réassigné ces touches dans Longshot, prends les tiennes. Les « Commandes de l'ocarina » de Longshot doivent rester sur « Switch 2 ».", "Ocarina: take it out, hold ZL (L2, LT) to open the song list. Left and right on the D-pad choose, down plays. B stops. If you remapped these buttons in Longshot, use yours. Longshot's “Ocarina controls” must stay on “Switch 2”."));
                ui.add_space(6.0);
                st::muted(ui, tr!("Les scènes doublées gardent le rythme de la voix, même avec Turbo A. Si le jeu affiche « Passer », garde X une deuxième fois. L'ouverture du jeu ne se passe pas avec X.", "Voiced scenes keep the pace of the voices, even with Turbo A. If the game shows “Skip”, hold X a second time. The game's opening cannot be skipped with X."));
                ui.add_space(4.0);
                st::muted(ui, tr!("Devant une question, garder A répond comme la touche B (annuler). Pour accepter, appuie brièvement sur A. Relâche A avant de jouer un chant.", "When the game asks a question, holding A answers like the B button (cancel). To accept, press A briefly. Let go of A before playing a song."));
                ui.add_space(16.0);
                st::line(ui, tr!("Sans randomizer", "Without randomizer"), st::extra(15.0), st::TEXT);
                ui.add_space(4.0);
                let (allowed, reason) = app.ext.qol_allowed.clone();
                st::muted(ui, tr!("Le mod OoT_QoL ne sert qu'aux parties standard. Avec une seed, la Toolbox le met de côté, puis le remet quand tu reviens sur une partie standard.", "The OoT_QoL mod is only for standard playthroughs. With a seed, the Toolbox sets it aside, then puts it back when you return to a standard playthrough."));
                if !allowed { ui.add_space(4.0); st::muted(ui, &reason); }
                ui.add_space(10.0);
                ui.scope(|ui| {
                    // A seed brings its own: these rows wait for a standard party.
                    if !allowed { ui.set_opacity(0.5); }
                    let mut a = app.qol_options[0].1;
                    if st::toggle_row(ui, &mut a, tr!("Intro passable", "Skippable intro"), tr!("Une scène du début se passe avec +, pas la tapisserie", "One early scene can be skipped with +, but not the tapestry"), allowed) { app.qol_options[0].1 = a; }
                    st::muted(ui, tr!("Pour sauter toute l'ouverture, tapisserie comprise : en jeu, touche Inser, puis « Passer l'introduction » dans Longshot.", "To skip the whole opening, tapestry included: in game, press Insert, then turn on the intro skip in Longshot."));
                    ui.add_space(4.0);
                    let mut b = app.qol_options[1].1;
                    if st::toggle_row(ui, &mut b, tr!("Coffres sans cinématique", "Chests without cutscene"), tr!("Petits et grands coffres s'ouvrent vite", "Small and big chests open fast"), allowed) { app.qol_options[1].1 = b; }
                    let mut c = true;
                    st::toggle_row(ui, &mut c, tr!("Marqueurs de suivi", "Tracking markers"), tr!("Toujours actifs : le tracker en a besoin", "Always on: the tracker needs them"), false);
                });
                ui.add_space(16.0);
                let note = if allowed { tr!("Ferme le jeu avant de mettre à jour.", "Close the game before updating.").to_string() } else { tr!("Le confort de jeu se règle avec toutes les parties.", "These options can be set with any playthrough.").to_string() };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if st::pill_sized(ui, Btn::Gold, tr!("Mettre à jour les réglages", "Update the settings"), allowed && !app.busy(), 46.0, 15.0).clicked() { install_qol_only(app); }
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| { let g = ui.painter().layout(note.clone(), st::text(13.0), st::MUTED, ui.available_width()); let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), g.size().y.max(46.0)), egui::Sense::hover()); ui.painter().galley(egui::pos2(r.left(), r.center().y - g.size().y / 2.0), g, st::MUTED); });
                    });
                });
            });
        });
    });
}

fn comfort() -> [(&'static str, &'static str, &'static str); 3] {
    [
    ("turbo_a", "Turbo A", tr!("Garde A appuyé : les dialogues défilent vite", "Hold A: dialogue scrolls fast")),
    ("pref_skip_x", tr!("Passer avec X", "Skip with X"), tr!("Garder X une seconde passe la cinématique", "Hold X for one second to skip the cutscene")),
    ("pref_auto_ocarina", tr!("Ocarina automatique", "Automatic ocarina"), tr!("Joue à ta place les chants déjà appris", "Plays the songs you have learned for you")),
    ]
}

pub fn comfort_options(app: &App) -> crate::comfort_mod::Options {
    crate::comfort_mod::Options { turbo_a: app.pref("turbo_a", false), skip_x: app.pref("pref_skip_x", false), ocarina: app.pref("pref_auto_ocarina", false), death_link: super::archipelago::death_link(app) }
}

fn set_comfort(app: &mut App, key: &str, on: bool) {
    // Not saved: the switch goes back. Said at each click, over the page: write_state's own message comes once, at its top.
    if !app.write_state(key, serde_json::Value::Bool(on)) {
        app.state.insert(key.into(), serde_json::Value::Bool(!on));
        return app.notify(tr!("Choix non enregistré : le fichier des réglages de la Toolbox refuse l'écriture.", "Choice not saved: the Toolbox settings file cannot be written."));
    }
    // The running game writes its profile itself: launching the game installs what was chosen.
    if app.ext.game_running { return app.notify(tr!("Pris en compte au prochain lancement du jeu.", "Takes effect next time the game starts.")); }
    if app.mods.trim().is_empty() { return app.error(tr!("Le dossier des mods de Longshot n'est pas trouvé. Vérifie la page Configuration.", "The Longshot mods folder was not found. Check the Setup page.")); }
    match crate::comfort_mod::apply(std::path::Path::new(app.mods.trim()), comfort_options(app)) {
        Ok(()) => refresh(app),
        Err(e) => { app.write_state(key, serde_json::Value::Bool(!on)); app.error(e); app.notify(tr!("Choix non appliqué : l'explication est en haut de la page.", "Choice not applied: the reason is at the top of the page.")); }
    }
}

fn install_qol_only(app: &mut App) {
    let nup = std::path::PathBuf::from(app.nup.trim());
    if !nup.is_file() { app.error(tr!("Le fichier du jeu (.nup) est introuvable.", "The game file (.nup) was not found.")); return; }
    let mods = match crate::randomizer::mods_folder::validate_mod_directory(std::path::Path::new(app.mods.trim())) { Ok(m) => m, Err(e) => { app.error(e); return; } };
    app.qol_options[2].1 = true;
    let (allowed, reason) = qol_install_allowed(app.mods.trim(), app.active_library().as_deref());
    if !allowed { app.error(reason); return; }
    let options: serde_json::Map<String, serde_json::Value> = app.qol_options.iter().map(|(n, v)| (n.to_string(), (*v).into())).collect();
    app.write_state("qol_options", serde_json::Value::Object(options));
    let (intro, fast) = (app.qol_options[0].1, app.qol_options[1].1);
    app.run_job(move |pr| super::ext_seed::install_qol(&nup, &mods, intro, fast, true, pr), |app, warnings: Vec<String>| {
        refresh(app);
        if warnings.is_empty() { app.notify(tr!("Confort de jeu installé.", "Options installed.")); }
        else { app.show_notice(super::app::NoticeKind::Warn, tr!("Confort de jeu installé, avec une remarque", "Options installed, with a remark"), warnings.join("\n\n"), vec![]); }
    });
}
