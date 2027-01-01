//! Parties: the game Longshot starts, every kept game by type, the trash.
use crate::i18n;
use super::app::{App, Dialog, NoticeKind, Page};
use super::style::{self as st, Btn};
use crate::parties::{validate_save_root, DeletedGame, Party, PartyLibrary};
use crate::randomizer::artifact::{is_randomizer_seed, read_artifact};
use crate::randomizer::mods_folder::validate_mod_directory;
use crate::tracker::save_locations::{backup_saves, longshot_account, save_accounts, save_slots};
use egui::{RichText, Vec2};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const GROUPS: [(&str, &str, &str, egui::Color32); 3] = [
    ("Standard", "Standard", "Le jeu tel quel, sans randomizer", egui::Color32::from_rgb(0x9A, 0xA4, 0xA0)),
    ("Randomizer", "Randomizer", "Seeds solo avec le tracker", st::GOLD),
    ("Archipelago", "Archipelago", "Multimonde avec tes amis", egui::Color32::from_rgb(0x6F, 0xB7, 0xD8)),
];

pub fn kind_fr(kind: &str) -> &'static str { match kind { "Standard" => "Standard", "Archipelago" => "Archipelago", _ => "Randomizer" } }

pub fn game_type(party: Option<&Party>, manifest: Option<&Value>) -> &'static str {
    if party.map(|p| p.is_standard()).unwrap_or(false) { return "Standard"; }
    let ap = manifest.and_then(|m| m.get("settings")).and_then(|s| s.get("archipelago")).map(crate::randomizer::save_patch::truthy).unwrap_or(false);
    if ap { "Archipelago" } else { "Randomizer" }
}

/// (kind, preset logo) of a kept game: 0 Par défaut, 1 100 %+, 2 Tout mélangé, 3 Archipelago,
/// 4 Archipelago+, 5 100 %;
/// no logo for a standard game. The preset is read from the seed's own settings.
pub fn seed_logo(app: &App, party: &Party) -> (&'static str, Option<usize>) {
    if party.is_standard() { return ("Standard", None); }
    let key = egui::Id::new(("seed-logo", party.id()));
    if let Some(x) = app.ctx.data(|d| d.get_temp::<(&'static str, Option<usize>)>(key)) { return x; }
    let manifest = app.library.as_ref().and_then(|l| l.bundle(party).ok()).and_then(|b| crate::pyjson::read(&b.join("seed").join("manifest.json")).ok());
    let kind = game_type(Some(party), manifest.as_ref());
    let near = manifest.as_ref().and_then(|m| m.pointer("/settings/full")).and_then(|v| v.as_object()).map(super::newseed::closest_preset);
    let logo = if kind == "Archipelago" { if near == Some(1) { 4 } else { 3 } } else { near.unwrap_or(2) };
    app.ctx.data_mut(|d| d.insert_temp(key, (kind, Some(logo))));
    (kind, Some(logo))
}

pub fn size_text(size: u64) -> String {
    let mut s = size as f64;
    for (k, unit) in [tr!("octets", "bytes"), tr!("Ko", "KB"), tr!("Mo", "MB"), tr!("Go", "GB")].into_iter().enumerate() {
        if s < 1024.0 || k == 3 { return if k == 0 { format!("{s:.0} {unit}") } else if crate::i18n::en() { format!("{s:.1} {unit}") } else { format!("{s:.1} {unit}").replace('.', ",") }; }
        s /= 1024.0;
    }
    unreachable!()
}

/// A kept game; `read` = its saves were looked at.
pub struct Game { pub party: Party, active: bool, kind: &'static str, saves: Option<PathBuf>, slots: Vec<(u32, chrono::DateTime<chrono::Local>)>, error: String, read: bool }
impl Game {
    pub fn unread(party: Party, active_id: &Option<String>) -> Game {
        let active = active_id.as_deref() == Some(party.id().as_str());
        Game { kind: if party.is_standard() { "Standard" } else { "Randomizer" }, party, active, saves: None, slots: vec![], error: String::new(), read: false }
    }
}

fn party_saves(lib: &PartyLibrary, party: &Party) -> anyhow::Result<PathBuf> {
    let bundle = lib.bundle(party)?;
    let active = lib.active_id()?.as_deref() == Some(party.id().as_str());
    let mods = PathBuf::from(party.mods());
    let live = crate::tracker::save_locations::resolve_party_save_root(&party.saves(), Some(&mods), Some(&bundle.join("save")));
    let snap = bundle.join("save");
    let has = |d: &Path| crate::fsutil::walk_files(d).iter().any(|f| crate::fsutil::name_of(f) == "progress.sav");
    if active && has(&live) { return Ok(live); }
    if snap.is_dir() && has(&snap) { return Ok(snap); }
    Ok(if active { live } else { snap })
}

pub fn describe(ctx: &egui::Context, lib: &PartyLibrary, party: Party, active_id: &Option<String>) -> Game {
    let mut g = Game { read: true, ..Game::unread(party, active_id) };
    let r = (|| -> anyhow::Result<()> {
        g.saves = Some(party_saves(lib, &g.party)?);
        if !g.party.is_standard() {
            // A kept revision never changes: its manifest (400 KB) is read once, not at every frame.
            let key = egui::Id::new(("seed-kind", g.party.id(), g.party.revision()));
            g.kind = match ctx.data(|d| d.get_temp::<&'static str>(key)) {
                Some(kind) => kind,
                None => {
                    let m = crate::pyjson::read(&lib.bundle(&g.party)?.join("seed").join("manifest.json"))?;
                    let kind = game_type(Some(&g.party), Some(&m));
                    ctx.data_mut(|d| d.insert_temp(key, kind));
                    kind
                }
            };
        }
        g.slots = save_slots(g.saves.as_deref());
        Ok(())
    })();
    if let Err(e) = r { g.error = e.to_string(); }
    g
}

fn info_line(g: &Game) -> String {
    match g.slots.iter().map(|s| s.1).max() {
        Some(last) => trf!("{} sauvegarde{} · {}", "{} save{} · {}", g.slots.len(), i18n::s(g.slots.len()), last.format(tr!("%d/%m %H:%M", "%b %-d, %H:%M"))),
        None if !g.read => tr!("Lecture des sauvegardes…", "Reading the saves…").into(),
        None => tr!("Pas encore de sauvegarde", "No save yet").into(),
    }
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    if app.library.is_none() { app.open_library(); }
    let Some(lib) = app.library.clone() else {
        st::head(ui, tr!("Parties", "Playthroughs"), tr!("Tes parties", "Your playthroughs"), "");
        st::panel().show(ui, |ui| { st::h2(ui, tr!("Bibliothèque indisponible", "Library unavailable")); st::body(ui, &app.library_error.clone()); });
        return;
    };
    let shelf = super::shelf::shelf(app, &lib);
    let (games, deleted, reading) = (&shelf.games, &shelf.trash, shelf.trash_reading);

    let trash_open = app.show_trash;
    st::head_with(ui, tr!("Parties", "Playthroughs"), if trash_open { tr!("La corbeille", "The trash") } else { tr!("Tes parties", "Your playthroughs") },
        if trash_open { tr!("Une partie supprimée attend ici : restaure-la ou efface-la pour de bon.", "A deleted playthrough waits here: restore it or erase it for good.") } else { tr!("Choisis celle que Longshot lancera au prochain démarrage.", "Choose the one Longshot will start next time.") }, |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if !trash_open {
            let r = st::pill_sized(ui, Btn::Gold, tr!("+ Nouvelle partie", "+ New playthrough"), !app.busy(), 46.0, 15.0);
            egui::Popup::menu(&r).show(|ui| {
                ui.set_min_width(230.0);
                if ui.button(tr!("Partie standard (sans randomizer)", "Standard playthrough (no randomizer)")).clicked() { new_standard_party(app); }
                if ui.button(tr!("Nouvelle seed randomizer", "New randomizer seed")).clicked() { super::ext_seed::new_party(app); }
                if ui.button(tr!("Nouvelle partie Archipelago", "New Archipelago playthrough")).clicked() { super::ext_seed::new_archipelago(app); }
                if ui.button(tr!("Importer une seed…", "Import a seed…")).clicked() { import_party(app); }
            });
            if st::pill_sized(ui, Btn::Ghost, &trf!("Corbeille ({})", "Trash ({})", deleted.len() + reading), true, 46.0, 14.0).clicked() { app.show_trash = true; }
            st::field_sized(ui, &mut app.party_search, tr!("Chercher une partie…", "Search a playthrough…"), Vec2::new(240.0, 46.0), 23.0, 14.0, false);
        } else if st::pill_sized(ui, Btn::Ghost, tr!("← Retour aux parties", "← Back to playthroughs"), true, 46.0, 14.0).clicked() { app.show_trash = false; }
    });
    ui.add_space(20.0);
    if app.show_trash { return trash(app, ui, &lib, deleted, reading); }
    if !games.iter().any(|g| g.active) { not_kept_card(app, ui, &shelf.installed); ui.add_space(14.0); }
    let query = crate::paths::casefold(app.party_search.trim());
    let w = (ui.available_width() - 36.0) / 3.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        for (kind, title, sub, color) in GROUPS {
            let sub = i18n::t(sub);
            let members: Vec<&Game> = games.iter().filter(|g| g.kind == kind && crate::paths::casefold(&g.party.name()).contains(&query)).collect();
            let extra: Vec<&serde_json::Map<String, Value>> = if kind == "Archipelago" { shelf.pending.iter().collect() } else { vec![] };
            ui.allocate_ui_with_layout(Vec2::new(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                st::panel().inner_margin(20).show(ui, |ui| {
                    ui.set_width(w - 42.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let (r, _) = ui.allocate_exact_size(Vec2::new(12.0, 25.0), egui::Sense::hover());
                        ui.painter().rect_filled(egui::Rect::from_center_size(r.center(), Vec2::splat(12.0)), 4.0, color);
                        ui.label(RichText::new(title).font(st::title(20.0)));
                        ui.label(RichText::new(format!("({})", members.len() + extra.len())).font(st::text(13.0)).color(st::MUTED));
                    });
                    ui.add_space(6.0);
                    st::muted(ui, sub);
                    if members.is_empty() && extra.is_empty() { ui.add_space(12.0); st::small(ui, if query.is_empty() { tr!("Aucune partie de ce type.", "No playthrough of this kind.") } else { tr!("Rien à ce nom.", "Nothing with this name.") }); }
                    for e in &extra {
                        ui.add_space(12.0);
                        let id = e.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        card_frame(false).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 8.0;
                            st::cut(ui, e.get("name").and_then(|v| v.as_str()).unwrap_or(""), st::extra(16.0), st::TEXT);
                            st::small(ui, &trf!("Joueur {} · en attente de ton patch (.aprmk)", "Player {} · waiting for your patch (.aprmk)", e.get("player").and_then(|v| v.as_str()).unwrap_or("?")));
                            ui.horizontal(|ui| {
                                if st::pill(ui, Btn::Gold, tr!("Ajouter le patch…", "Add the patch…"), true).clicked() { super::ext_seed::generate_from_patch(app, Some(id.clone())); }
                                if st::pill(ui, Btn::Ghost, tr!("Retirer", "Remove"), true).clicked() {
                                    let lib2 = lib.clone(); let id2 = id.clone();
                                    app.dialog = Some(Dialog::Confirm { title: tr!("Retirer cette partie ?", "Remove this entry?").into(), text: tr!("Son YAML et son apworld restent dans leur dossier.", "Its YAML and apworld stay in their folder.").into(),
                                        ok: tr!("Retirer", "Remove").into(), on_ok: Some(Box::new(move |app: &mut App| { if let Err(e) = lib2.remove_pending_archipelago(&id2) { app.error(e); } })) });
                                }
                            });
                        });
                    }
                    for g in members { ui.add_space(12.0); game_card(app, ui, &lib, g, color); }
                });
            });
        }
    });
    // The chosen game as its save shows it, under the three lists.
    if let (None, Some(c)) = (games.iter().find(|g| g.active), super::tracker::fake_card()) { ui.add_space(18.0); super::savecard::full(ui, Some(&c), tr!("Aventure de test", "Trial adventure"), Some((142, 412))); }
    if let Some(g) = games.iter().find(|g| g.active) {
        let view = app.tracker.as_ref().map(|t| t.snapshot()).filter(|v| v.ready);
        let progress = view.as_ref().map(|v| (v.done(), v.rows.len())).or_else(|| super::ext::party_progress(app, &g.party.id()));
        ui.add_space(18.0);
        super::savecard::full(ui, view.as_ref().and_then(|v| v.card.as_ref()), &g.party.name(), progress);
    }
    for (folder, err) in &shelf.unreadable {
        ui.add_space(10.0);
        st::panel().show(ui, |ui| { st::h2(ui, tr!("Partie illisible", "Unreadable playthrough")); st::body(ui, &trf!("Parties/{folder}/party.json n'a pas pu être lu ({err}). Les autres parties marchent ; restaure ce fichier ou déplace le dossier.", "Parties/{folder}/party.json could not be read ({err}). The other playthroughs work; restore this file or move the folder.")); });
    }
    ui.add_space(12.0);
    st::small(ui, &trf!("Parties gardées dans : {}", "Playthroughs kept in: {}", lib.root.display()));
}

fn card_frame(active: bool) -> egui::Frame {
    egui::Frame::new().fill(st::alpha(st::BG, 0.55)).stroke(egui::Stroke::new(2.0, if active { st::GOLD } else { st::LINE })).corner_radius(18).inner_margin(egui::Margin::symmetric(16, 14))
}

fn game_card(app: &mut App, ui: &mut egui::Ui, lib: &Arc<PartyLibrary>, g: &Game, color: egui::Color32) {
    let ident = g.party.id();
    card_frame(g.active).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = Vec2::splat(8.0);
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), if g.active { 24.0 } else { 22.0 }), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if g.active { st::chip(ui, "Active", st::GOLD); }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| st::cut(ui, g.party.name(), st::extra(16.0), st::TEXT));
        });
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 3.0, st::LINE);
        let progress = super::ext::party_progress(app, &ident);
        let frac = progress.map(|(d, n)| if n > 0 { d as f32 / n as f32 } else { 0.0 }).unwrap_or(0.0);
        let mut f = r; f.set_width((r.width() * frac).max(6.0));
        if frac > 0.0 { ui.painter().rect_filled(f, 3.0, color); }
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 32.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let more = st::more_button(ui).on_hover_text(tr!("Plus d'actions", "More actions"));
                egui::Popup::menu(&more).show(|ui| {
                    ui.set_min_width(200.0);
                    if ui.button(tr!("Renommer", "Rename")).clicked() { rename_party(app, &ident); }
                    if ui.button(tr!("Ouvrir le dossier", "Open the folder")).clicked() { if let Ok(f) = lib.folder(&ident) { app.open_path(&f); } }
                    if ui.button(tr!("Vérifier la partie", "Check this playthrough")).clicked() { health(app, lib, &ident); }
                    if !g.slots.is_empty() { if let Some(s) = &g.saves { if ui.button(tr!("Copie de sécurité des sauvegardes", "Back up the saves")).clicked() { backup_current(app, vec![s.clone()]); } } }
                    ui.separator();
                    if ui.button(RichText::new(tr!("Supprimer", "Delete")).color(st::RED)).clicked() { delete_party(app, &ident); }
                });
                if g.active {
                    if st::soft_pill(ui, "Active", st::GOLD).on_hover_text(tr!("Ouvrir le tracker", "Open the tracker")).clicked() { app.show_page(Page::Tracker); }
                } else if st::pill_pad(ui, Btn::Gold, tr!("Choisir", "Choose"), !app.busy(), 32.0, 13.0, 14.0).clicked() { activate_party(app, &ident); }
                let saves = if g.error.is_empty() { info_line(g) } else { g.error.clone() };
                let info = match progress { Some((d, n)) if g.error.is_empty() => format!("{d} / {n}"), _ => saves.clone() };
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| st::cut(ui, info, st::text(13.0), st::MUTED).on_hover_text(saves));
        });
    });
}

/// No game is kept yet: offer to keep what Longshot holds now (standard game or seed).
fn not_kept_card(app: &mut App, ui: &mut egui::Ui, installed: &super::shelf::Installed) {
    let mods = if app.mods.is_empty() { None } else { Some(PathBuf::from(&app.mods)) };
    let (seeds, accounts, slots) = (&installed.seeds, &installed.accounts, installed.slots);
    egui::Frame::new().fill(st::alpha(st::GOLD, 0.08)).stroke(egui::Stroke::new(1.0, st::alpha(st::GOLD, 0.35))).corner_radius(20).inner_margin(egui::Margin::symmetric(20, 14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(tr!("La partie de Longshot n'est pas encore gardée", "Longshot's current game is not kept yet")).font(st::extra(15.0)).color(st::GOLD));
        let what = match seeds.first() {
            Some(s) => trf!("Longshot contient la seed {}", "Longshot holds the seed {}", crate::fsutil::name_of(s)),
            None => tr!("Longshot contient le jeu sans randomizer", "Longshot holds the game without randomizer").into(),
        } + &if slots == 0 { ".".to_string() } else { trf!(" et {} sauvegarde{}.", " and {} save{}.", slots, i18n::s(slots)) };
        st::body(ui, &trf!("{what} Garde-la pour ne jamais la perdre quand tu changes de partie.", "{what} Keep it so you never lose it when you switch playthroughs."));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if mods.is_none() {
                if st::pill(ui, Btn::Gold, tr!("Configurer Longshot", "Set up Longshot"), true).clicked() { app.show_page(Page::Setup); }
            } else if seeds.len() > 1 {
                st::small(ui, tr!("Plusieurs seeds sont installées : garde une seule seed dans le dossier des mods.", "Several seeds are installed: keep a single seed in the mods folder."));
            } else if st::pill(ui, Btn::Gold, tr!("Garder comme partie active…", "Keep as the active playthrough…"), !app.busy()).clicked() {
                if seeds.is_empty() { capture_standard(app); } else { capture_party(app); }
            }
            if !accounts.is_empty() && st::pill(ui, Btn::Ghost, tr!("Copie de sécurité des sauvegardes", "Back up the saves"), true).clicked() { backup_current(app, accounts.clone()); }
        });
    });
}

/// Games in the trash, and how many are still being read in the background.
fn trash_games(app: &App, lib: &Arc<PartyLibrary>) -> (Vec<DeletedGame>, usize) {
    let ctx = app.ctx.clone();
    lib.deleted_cached(move || ctx.request_repaint())
}

fn trash(app: &mut App, ui: &mut egui::Ui, lib: &Arc<PartyLibrary>, entries: &[DeletedGame], reading: usize) {
    let total: u64 = entries.iter().map(|e| e.size).sum();
    st::panel().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            st::h2(ui, &trf!("Dans la corbeille ({})", "In the trash ({})", entries.len() + reading));
            if !entries.is_empty() && reading == 0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if st::pill(ui, Btn::Danger, tr!("Tout effacer pour de bon", "Erase everything for good"), true).clicked() { purge(app, entries.iter().map(|e| e.key.clone()).collect()); }
                });
            }
        });
        if entries.is_empty() && reading == 0 { st::muted(ui, tr!("La corbeille est vide.", "The trash is empty.")); return; }
        st::muted(ui, &if reading > 0 { tr!("Calcul de la place prise sur le disque…", "Measuring the disk space used…").to_string() } else { trf!("Place prise sur le disque : {}.", "Disk space used: {}.", size_text(total)) });
        ui.add_space(6.0);
        for e in entries {
            st::row_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(e.party.as_ref().map(|p| p.name()).unwrap_or_else(|| e.key.clone())).font(st::extra(15.0)));
                        let mut meta = vec![kind_fr(&e.kind).to_string()];
                        if let Some(d) = e.deleted { meta.push(trf!("supprimée le {}", "deleted on {}", d.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M"))); }
                        meta.push(size_text(e.size));
                        st::small(ui, &meta.join(" · "));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if st::pill(ui, Btn::Danger, tr!("Effacer pour de bon", "Erase for good"), true).clicked() { purge(app, vec![e.key.clone()]); }
                        if e.party.is_some() && st::pill(ui, Btn::Gold, tr!("Restaurer", "Restore"), true).clicked() {
                            match lib.restore_deleted(&e.key) { Ok(pt) => app.notify(trf!("« {} » est revenue dans tes parties.", "“{}” is back in your playthroughs.", pt.name())), Err(err) => app.error(err) }
                        }
                    });
                });
            });
            ui.add_space(4.0);
        }
    });
}

fn purge(app: &mut App, keys: Vec<String>) {
    let Some(lib) = app.library.clone() else { return };
    let (entries, _) = trash_games(app, &lib);
    let keys: Vec<String> = keys.into_iter().filter(|k| entries.iter().any(|e| &e.key == k)).collect();
    if keys.is_empty() { return; }
    let size = size_text(entries.iter().filter(|e| keys.contains(&e.key)).map(|e| e.size).sum());
    let (title, text) = if keys.len() == 1 {
        let name = entries.iter().find(|e| e.key == keys[0]).and_then(|e| e.party.as_ref().map(|p| p.name())).unwrap_or_else(|| keys[0].clone());
        (trf!("Effacer « {name} » pour de bon ?", "Erase “{name}” for good?"), trf!("Ses sauvegardes, le mod de sa seed et son tracker sont effacés du disque ({size}). Impossible de revenir en arrière.", "Its saves, its seed's mod and its tracker are erased from the disk ({size}). This cannot be undone."))
    } else {
        (trf!("Effacer les {} parties pour de bon ?", "Erase the {} playthroughs for good?", keys.len()), trf!("Leurs sauvegardes, les mods de leurs seeds et leurs trackers sont effacés du disque ({size}). Impossible de revenir en arrière.", "Their saves, their seeds' mods and their trackers are erased from the disk ({size}). This cannot be undone."))
    };
    app.show_notice(NoticeKind::Warn, title, text, vec![
        (tr!("Effacer pour de bon", "Erase for good").into(), Some(Box::new(move |app: &mut App| {
            let n = keys.len();
            app.run_job(move |progress| {
                for (i, k) in keys.iter().enumerate() { progress.report(&trf!("Effacement {}/{n}…", "Erasing {}/{n}…", i + 1)); lib.purge_deleted(k)?; }
                Ok(())
            }, move |app, _| app.notify(trf!("Effacé : {size} libérés sur le disque.", "Erased: {size} freed on the disk.")));
        }))),
        (tr!("Annuler", "Cancel").into(), None)]);
}

fn ready(app: &mut App) -> Option<Arc<PartyLibrary>> {
    if app.busy() { app.notify(tr!("Une opération est déjà en cours.", "Something is already running.")); return None; }
    match app.library.clone() {
        Some(l) => Some(l),
        None => { app.error(trf!("Bibliothèque indisponible : {}\nFerme le jeu puis relance la Toolbox.", "Library unavailable: {}\nClose the game, then restart the Toolbox.", app.library_error)); None }
    }
}

fn backup_current(app: &mut App, accounts: Vec<PathBuf>) {
    let Some(lib) = app.library.clone() else { return };
    let r = crate::randomizer::save_patch::ensure_closed().and_then(|_| backup_saves(&accounts, &lib.root));
    match r {
        Ok(folder) => {
            let f2 = folder.clone();
            app.show_notice(NoticeKind::Info, tr!("Sauvegardes copiées", "Saves copied"), trf!("Une copie est dans {}.", "A copy is in {}.", folder.display()),
                vec![(tr!("Ouvrir le dossier", "Open the folder").into(), Some(Box::new(move |app: &mut App| app.open_path(&f2))))]);
        }
        Err(e) => app.error(e),
    }
}

fn health(app: &mut App, lib: &Arc<PartyLibrary>, ident: &str) {
    let r = crate::party_health::check_party_health(lib, ident);
    let body = r.checks.iter().map(|c| format!("{} {}", match c.level { "ok" => "✓", "warn" => "⚠", "error" => "✕", _ => "•" }, c.message)).collect::<Vec<_>>().join("\n");
    let warn = r.checks.iter().any(|c| c.level == "warn" || c.level == "error");
    let name = if r.name.is_empty() { ident.chars().take(8).collect() } else { r.name };
    app.dialog = Some(Dialog::Info { title: trf!("Vérification : {name}", "Check: {name}"), body, warn });
}

/// Bind an exact save account once; never infer it again from timestamps.
pub fn party_destination(app: &mut App, lib: &PartyLibrary, mods: &Path) -> anyhow::Result<Option<PathBuf>> {
    if let Some(active) = lib.get_active() { if Path::new(&active.mods()) == mods { return Ok(Some(PathBuf::from(active.saves()))); } }
    if let Some(account) = longshot_account(Some(mods)) { return Ok(Some(validate_save_root(&account)?)); }
    // Longshot 4 with no save yet: the profile's account folder is known.
    if let Some(profile) = crate::longshot4::profile_dir_for_mods(mods) {
        let root = profile.join("saves").join("save");
        let accounts: Vec<PathBuf> = crate::fsutil::children(&root).into_iter().filter(|d| d.is_dir()).collect();
        if accounts.len() == 1 { return Ok(Some(validate_save_root(&accounts[0])?)); }
    }
    let mut initial = if !app.save_path.is_empty() { Path::new(&app.save_path).parent().and_then(|p| p.parent()).map(PathBuf::from) } else { None };
    if !initial.as_ref().map(|i| i.is_dir()).unwrap_or(false) {
        let root = if crate::fsutil::name_of(mods).to_lowercase() == "mods" { mods.parent() } else { None };
        let mut cands = crate::tracker::save_locations::save_roots(root, Some(mods));
        cands.extend(crate::tracker::save_locations::default_port_save_roots());
        initial = cands.into_iter().find(|c| c.is_dir());
    }
    let dir = initial.filter(|i| i.is_dir()).unwrap_or_else(|| mods.parent().unwrap_or(mods).to_path_buf());
    match rfd::FileDialog::new().set_title(tr!("Dossier du compte de sauvegarde : celui qui contient slot_00, slot_01…", "Save account folder: the one that holds slot_00, slot_01…")).set_directory(dir).pick_folder() {
        Some(c) => Ok(Some(validate_save_root(&c)?)),
        None => Ok(None),
    }
}

/// Before installing another game: keep the one Longshot holds now.
pub fn ensure_party_destination(app: &mut App, lib: &PartyLibrary, mods: &Path) -> anyhow::Result<bool> {
    if lib.active_id()?.is_some() { return Ok(true); }
    let seeds: Vec<PathBuf> = if mods.exists() { crate::fsutil::children(mods).into_iter().filter(|p| is_randomizer_seed(p)).collect() } else { vec![] };
    if seeds.len() > 1 {
        app.show_page(Page::Saves);
        app.show_notice(NoticeKind::Warn, tr!("Plusieurs seeds sont installées", "Several seeds are installed"), tr!("Garde une seule seed dans le dossier des mods, puis réessaie.", "Keep a single seed in the mods folder, then try again."), vec![]);
        return Ok(false);
    }
    let account = longshot_account(Some(mods));
    if seeds.is_empty() && !account.as_ref().map(|a| !save_slots(Some(a)).is_empty()).unwrap_or(false) { return Ok(true); }
    let Some(saves) = party_destination(app, lib, mods)? else { return Ok(false) };
    let base = match seeds.first() {
        Some(s) => read_artifact(s).ok().and_then(|a| a.manifest["settings"]["seed"].as_str().map(|x| format!("Seed {x}"))).unwrap_or_else(|| crate::fsutil::name_of(s)),
        None => tr!("Partie standard", "Standard playthrough").into(),
    };
    let names: Vec<String> = lib.list()?.iter().map(|p| crate::paths::casefold(&p.name())).collect();
    let (mut name, mut n) = (base.clone(), 2);
    while names.contains(&crate::paths::casefold(&name)) { name = format!("{base} ({n})"); n += 1; }
    match seeds.first() {
        Some(s) => { lib.create(&name, s, mods, &saves, true, super::ext_seed::manual_tracker_for(app, s).as_deref(), &super::ext_seed::ap_address(app), false)?; }
        None => { lib.create_standard(&name, mods, &saves, true)?; }
    }
    app.notify(trf!("Ta partie actuelle est gardée sous le nom « {name} ».", "Your current game is kept under the name “{name}”."));
    Ok(true)
}

fn prompt(app: &mut App, title: &str, text: &str, initial: &str, f: impl FnOnce(&mut App, String) + 'static) {
    app.dialog = Some(Dialog::Prompt { title: title.into(), text: text.into(), value: initial.into(), on_ok: Some(Box::new(f)) });
}

fn mods_dir(app: &mut App) -> Option<PathBuf> {
    match validate_mod_directory(Path::new(&app.mods)) { Ok(m) => Some(m), Err(_) => { app.error(tr!("Le dossier des mods de Longshot n'est pas trouvé. Vérifie la page Configuration.", "The Longshot mods folder was not found. Check the Setup page.")); None } }
}

fn capture_standard(app: &mut App) {
    let Some(lib) = ready(app) else { return };
    let Some(mods) = mods_dir(app) else { return };
    prompt(app, tr!("Partie standard", "Standard playthrough"), tr!("Nom de la partie que tu joues maintenant, sans randomizer :", "Name of the game you are playing now, without randomizer:"), tr!("Partie standard", "Standard playthrough"), move |app, name| {
        let saves = match party_destination(app, &lib, &mods) { Ok(Some(s)) => s, Ok(None) => return, Err(e) => return app.error(e) };
        pause_party_services(app);
        app.run_job(move |_| lib.create_standard(&name, &mods, &saves, true), |app, party| party_opened(app, party));
    });
}

fn capture_party(app: &mut App) {
    let Some(lib) = ready(app) else { return };
    let r = (|| -> anyhow::Result<(PathBuf, PathBuf)> {
        if lib.active_id()?.is_some() { anyhow::bail!(trf!("Une partie est déjà gardée. Elle est enregistrée toute seule au prochain changement.", "A playthrough is already kept. It is saved on its own at the next switch.")); }
        let mods = validate_mod_directory(Path::new(&app.mods))?;
        let installed: Vec<PathBuf> = if mods.exists() { crate::fsutil::children(&mods).into_iter().filter(|p| is_randomizer_seed(p)).collect() } else { vec![] };
        if installed.len() != 1 { anyhow::bail!(trf!("Il faut exactement une seed dans le dossier des mods.", "There must be exactly one seed in the mods folder.")); }
        Ok((mods, installed[0].clone()))
    })();
    let (mods, seed) = match r { Ok(v) => v, Err(e) => return app.error(e) };
    let initial = crate::fsutil::name_of(&seed);
    prompt(app, tr!("Nom de la partie", "Playthrough name"), tr!("Comment veux-tu appeler cette partie ?", "What do you want to call this playthrough?"), &initial, move |app, name| {
        let saves = match party_destination(app, &lib, &mods) { Ok(Some(s)) => s, Ok(None) => return, Err(e) => return app.error(e) };
        let manual = super::ext_seed::manual_tracker_for(app, &seed);
        let address = super::ext_seed::ap_address(app);
        pause_party_services(app);
        app.run_job(move |_| lib.create(&name, &seed, &mods, &saves, true, manual.as_deref(), &address, false), |app, party| party_opened(app, party));
    });
}

fn new_standard_party(app: &mut App) {
    let Some(lib) = ready(app) else { return };
    let Some(mods) = mods_dir(app) else { return };
    match ensure_party_destination(app, &lib, &mods) { Ok(true) => {}, Ok(false) => return, Err(e) => return app.error(e) }
    prompt(app, tr!("Partie standard", "Standard playthrough"), tr!("Nom de cette partie sans randomizer :", "Name of this playthrough without randomizer:"), tr!("Partie standard", "Standard playthrough"), move |app, name| {
        let saves = match party_destination(app, &lib, &mods) { Ok(Some(s)) => s, Ok(None) => return, Err(e) => return app.error(e) };
        app.run_job(move |pr| { pr.report("Création de la partie standard…"); lib.create_standard(&name, &mods, &saves, false) }, |app, _| {
            app.show_page(Page::Saves);
            app.notify(tr!("Partie standard créée. Clique « Choisir » (jeu fermé) pour la jouer.", "Standard playthrough created. Click “Choose” (game closed) to play it."));
        });
    });
}

fn import_party(app: &mut App) {
    let Some(lib) = ready(app) else { return };
    let Some(mods) = mods_dir(app) else { return };
    match ensure_party_destination(app, &lib, &mods) { Ok(true) => {}, Ok(false) => return, Err(e) => return app.error(e) }
    let Some(seed) = rfd::FileDialog::new().set_title(tr!("Seed à importer : le dossier qui contient manifest.json", "Seed to import: the folder that holds manifest.json")).pick_folder() else { return };
    let manifest = match read_artifact(&seed) { Ok(a) => a.manifest, Err(e) => return app.error(e) };
    let initial = manifest["settings"]["seed"].as_str().unwrap_or("").to_string();
    prompt(app, tr!("Nom de la partie", "Playthrough name"), tr!("Comment veux-tu appeler cette partie ?", "What do you want to call this playthrough?"), &initial, move |app, name| {
        let saves = match party_destination(app, &lib, &mods) { Ok(Some(s)) => s, Ok(None) => return, Err(e) => return app.error(e) };
        let address = super::ext_seed::ap_address(app);
        app.run_job(move |pr| { pr.report("Copie de la seed…"); lib.create(&name, &seed, &mods, &saves, false, None, &address, false) }, |app, _| {
            app.show_page(Page::Saves);
            app.notify(tr!("Seed importée. Clique « Choisir » pour la jouer.", "Seed imported. Click “Choose” to play it."));
        });
    });
}

pub fn pause_party_services(app: &mut App) {
    app.ext.party_job_paused = true;
    app.tracker = None;
    super::ext_seed::pause_services(app);
}

pub fn activate_party(app: &mut App, ident: &str) {
    let Some(lib) = ready(app) else { return };
    if lib.active_id().ok().flatten().as_deref() == Some(ident) {
        if app.party_context.as_ref().map(|p| p.id()) != Some(ident.to_string()) {
            match lib.get(ident) { Ok(p) => party_opened(app, p), Err(e) => return app.error(e) }
        }
        app.show_page(Page::Tracker);
        return;
    }
    if let Err(e) = crate::randomizer::save_patch::ensure_closed() { return app.error(e); }
    let address = if app.party_context.is_some() { Some(super::ext_seed::ap_address(app)) } else { None };
    pause_party_services(app);
    let plan = vanilla_mod_plan(app);
    let nup = app.longshot.as_ref().and_then(|l| l.nup.clone());
    let ident = ident.to_string();
    let chosen = lib.get(&ident).ok().map(|p| (p.name(), seed_logo(app, &p).0));
    app.run_job(move |pr| {
        pr.report("Je range la partie actuelle et j'installe celle choisie…");
        let party = lib.activate(&ident, address.as_deref())?;
        if party.is_standard() { ensure_vanilla_mod(&party, &plan, pr); }
        // Longshot 4 only loads the mods its profile lists.
        let mods = PathBuf::from(party.mods());
        if crate::longshot4::is_v4_mods_dir(&mods) { pr.report("Mise à jour du profil Longshot…"); crate::longshot4::sync_profile(&mods, nup.as_deref())?; }
        Ok(party)
    }, |app, party| { let name = party.name(); party_opened(app, party); super::smith::party_ready(app, &name); });
    if let Some((name, kind)) = chosen { super::smith::start_party(app, &name, kind); }
}

#[derive(Clone)]
pub struct VanillaModPlan { pub nup: String, pub options: Vec<(String, bool)> }

pub fn vanilla_mod_plan(app: &App) -> VanillaModPlan {
    let mut options: Vec<(String, bool)> = app.qol_options.iter().map(|(n, v)| (n.to_string(), *v)).collect();
    for o in options.iter_mut() { if o.0 == "tracking_markers" { o.1 = true; } }
    VanillaModPlan { nup: app.nup.trim().to_string(), options }
}

/// A standard game plays with OoT_QoL; installed here only when it never was.
pub fn ensure_vanilla_mod(party: &Party, plan: &VanillaModPlan, pr: &super::app::Progress) {
    let mods = PathBuf::from(party.mods());
    if mods.join(crate::randomizer::artifact::QOL_FOLDER).exists() || plan.nup.is_empty() || !Path::new(&plan.nup).is_file() { return; }
    pr.report("Installation du mod de confort (OoT_QoL)…");
    let get = |n: &str| plan.options.iter().find(|o| o.0 == n).map(|o| o.1).unwrap_or(true);
    let _ = super::ext_seed::install_qol(Path::new(&plan.nup), &mods, get("intro_skip"), get("fast_chests"), true, pr);
}

pub fn party_opened(app: &mut App, mut party: Party) {
    app.ext.party_job_paused = false;
    if !Path::new(&party.mods()).exists() {
        let old = party.mods();
        let pid = party.id();
        let old2 = old.clone();
        let resolved = resolve_longshot_mods(app, &old2, Box::new(move |app: &mut App, dir: PathBuf| {
            if let Some(lib) = app.library.clone() {
                if let Err(e) = lib.migrate_mods_directory(&dir, Some(Path::new(&old)), None) { app.error(e); }
                if let Ok(p) = lib.get(&pid) { party_opened(app, p); }
            }
        }));
        if !resolved.is_empty() {
            if let Some(lib) = app.library.clone() {
                match lib.migrate_mods_directory(Path::new(&resolved), Some(Path::new(&party.mods())), None) {
                    Ok(_) => if let Ok(p) = lib.get(&party.id()) { party = p; },
                    Err(e) => app.error(e),
                }
            }
        }
    }
    app.set_mods(party.mods());
    app.save_path.clear();
    app.auto_save = true;
    super::ext_seed::party_opened(app, &party);
    app.notify(trf!("Partie active : {}. Tu peux lancer le jeu.", "Active playthrough: {}. You can launch the game.", party.name()));
}

pub fn restore_party(app: &mut App) -> bool {
    if !app.parties_enabled { return false; }
    let Some(lib) = app.library.clone() else { return false };
    match lib.active_id() {
        Ok(Some(id)) => { match lib.get(&id) { Ok(p) => party_opened(app, p), Err(e) => app.error(e) } true }
        _ => false,
    }
}

fn rename_party(app: &mut App, ident: &str) {
    let Some(lib) = ready(app) else { return };
    let current = match lib.get(ident) { Ok(p) => p.name(), Err(e) => return app.error(e) };
    let ident = ident.to_string();
    prompt(app, tr!("Nom de la partie", "Playthrough name"), tr!("Comment veux-tu appeler cette partie ?", "What do you want to call this playthrough?"), &current, move |app, name| {
        if let Err(e) = lib.rename(&ident, &name) { return app.error(e); }
        if app.party_context.as_ref().map(|p| p.id()) == Some(ident.clone()) { app.party_context = lib.get(&ident).ok(); }
    });
}

fn delete_party(app: &mut App, ident: &str) {
    let Some(lib) = ready(app) else { return };
    let party = match lib.get(ident) { Ok(p) => p, Err(e) => return app.error(e) };
    let ident = ident.to_string();
    let name = party.name();
    app.show_notice(NoticeKind::Warn, trf!("Mettre « {name} » à la corbeille ?", "Move “{name}” to the trash?"),
        tr!("Elle part dans la corbeille avec ses sauvegardes et le mod de sa seed : tu peux la restaurer, ou l'effacer pour de bon pour libérer le disque.", "It goes to the trash with its saves and its seed's mod: you can restore it, or erase it for good to free disk space."),
        vec![(tr!("Mettre à la corbeille", "Move to trash").into(), Some(Box::new(move |app: &mut App| match lib.delete(&ident) {
            Ok(_) => app.notify(trf!("« {name} » est dans la corbeille.", "“{name}” is in the trash.")),
            Err(e) => app.error(e),
        }))), (tr!("Annuler", "Cancel").into(), None)]);
}

/// The mods folder a saved or picked Longshot path stands for now ("" when none, or when a dialog asks).
pub fn resolve_longshot_mods(app: &mut App, path: &str, on_choice: Box<dyn FnOnce(&mut App, PathBuf)>) -> String {
    if crate::longshot4::is_v4_mods_dir(Path::new(path)) { return String::new(); }
    let info = crate::pc_port::resolve_longshot_update(path);
    match info.status {
        crate::pc_port::UpdateStatus::Upgraded => info.recommended.map(|c| c.mods_dir.to_string_lossy().to_string()).unwrap_or_default(),
        crate::pc_port::UpdateStatus::ChooseChannel => {
            let selected = info.channels.iter().position(|c| Some(c.channel) == info.current_channel).unwrap_or(0);
            app.dialog = Some(Dialog::ChooseChannel { channels: info.channels, selected, on_ok: Some(on_choice) });
            String::new()
        }
        _ => String::new(),
    }
}

/// Follow a Longshot 3 update which deleted the saved mods folder. Longshot 4 profiles never move.
pub fn reconcile_longshot_installation(app: &mut App) -> String {
    if crate::longshot4::is_v4_mods_dir(Path::new(app.mods.trim())) { return String::new(); }
    let mut candidates = vec![app.mods.trim().to_string()];
    if let Some(a) = app.library.as_ref().and_then(|l| l.get_active()) { candidates.push(a.mods()); }
    let mut found = None;
    for c in candidates.iter().filter(|c| !c.is_empty() && !crate::longshot4::is_v4_mods_dir(Path::new(c))) {
        let info = crate::pc_port::resolve_longshot_update(c);
        if info.status != crate::pc_port::UpdateStatus::NotLongshot { found = Some((c.clone(), info)); break; }
    }
    let Some((source, info)) = found else { return String::new() };
    let src2 = source.clone();
    let root = info.root.clone();
    let new_mods = if info.status == crate::pc_port::UpdateStatus::Unchanged { source.clone() } else {
        resolve_longshot_mods(app, &source, Box::new(move |app: &mut App, dir: PathBuf| { apply_new_mods(app, &src2, &dir.to_string_lossy(), root.as_deref()); }))
    };
    if new_mods.is_empty() { return String::new(); }
    apply_new_mods(app, &source, &new_mods, info.root.as_deref())
}

fn apply_new_mods(app: &mut App, source: &str, new_mods: &str, root: Option<&Path>) -> String {
    let mut migrated = vec![];
    let mut notice = String::new();
    if let Some(lib) = app.library.clone() {
        match lib.migrate_mods_directory(Path::new(new_mods), Some(Path::new(source)), root) { Ok(m) => migrated = m, Err(e) => notice = trf!(" Parties non mises à jour : {e}", " Playthroughs not updated: {e}") }
    }
    let port = Path::new(new_mods).parent().map(crate::fsutil::name_of).unwrap_or_default();
    if new_mods == source {
        if migrated.is_empty() { return notice.trim().to_string(); }
        return trf!("Longshot : {} partie(s) déplacée(s) vers {port}.{notice}", "Longshot: {} playthrough(s) moved to {port}.{notice}", migrated.len());
    }
    app.set_mods(new_mods.to_string());
    let nup = app.nup.trim().to_string();
    if !nup.is_empty() && !Path::new(&nup).is_file() {
        if let Some(f) = crate::pc_port::resolve_stale_nup_path(&nup, new_mods, root) { app.set_nup(f.to_string_lossy().to_string()); }
    }
    let save = app.save_path.trim().to_string();
    if !save.is_empty() && !Path::new(&save).exists() {
        match crate::pc_port::resolve_stale_port_subpath(&save, source, new_mods) { Some(f) => app.save_path = f.to_string_lossy().to_string(), None => if app.auto_save { app.save_path.clear(); } }
    }
    let moved = if migrated.is_empty() { String::new() } else { trf!(" ({} partie(s) déplacée(s))", " ({} playthrough(s) moved)", migrated.len()) };
    trf!("Longshot mis à jour : {port}{moved}.{notice}", "Longshot updated: {port}{moved}.{notice}")
}
