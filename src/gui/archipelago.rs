//! Archipelago page: add the host's patch, then connect. Checks found in game (chests
//! included) and manual ticks go to the server in real time; items from the other worlds are
//! handed to the running game on their own.
use super::app::App;
use super::style::{self as st, Btn};
use crate::archipelago::client::{archipelago_info, ArchipelagoClient};
use egui::{RichText, Vec2};

fn seed_id(m: &serde_json::Value) -> String { m.get("seed_id").map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).unwrap_or_default() }

fn ap_manifest(app: &App) -> Option<serde_json::Value> {
    app.ext.artifact_manifest.as_ref().filter(|m| archipelago_info(m).is_ok()).cloned()
}

fn card(ui: &mut egui::Ui, pad: i8, body: impl FnOnce(&mut egui::Ui)) {
    st::panel().inner_margin(egui::Margin::symmetric(24, pad)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
}

/// One small card of « Anti-blocage ».
fn guard(ui: &mut egui::Ui, w: f32, title: &str, color: egui::Color32, sub: &str) {
    st::tinted(14, 12, 10).show(ui, |ui| {
        ui.set_width(w - 24.0);
        ui.set_min_height(51.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            st::line(ui, title, st::extra(13.0), color);
            ui.add_space(3.0);
            st::line(ui, sub, st::text(11.0), st::MUTED);
        });
    });
}

/// A line of the client's log as (kind, what, who).
fn feed_line(l: &str, hints: bool) -> (&'static str, String, String) {
    if let Some(r) = l.strip_prefix("Reçu ") { let (i, w) = r.rsplit_once(" de ").unwrap_or((r, "")); return ("Reçu", i.into(), if w.is_empty() { String::new() } else { format!("de {w}") }); }
    if let Some(r) = l.strip_prefix("Envoyé : ") { return ("Envoyé", r.into(), String::new()); }
    if hints { return ("Indice", l.trim_start_matches("[Indice]").trim().into(), String::new()); }
    ("Info", l.into(), String::new())
}

const PLAYER_COLORS: [egui::Color32; 5] = [st::GOLD, st::GREEN, egui::Color32::from_rgb(0x6F, 0xB7, 0xD8), egui::Color32::from_rgb(0xE0, 0x8A, 0xB8), egui::Color32::from_rgb(0xB8, 0x9C, 0xF0)];

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    st::head(ui, "Archipelago", "Jouer à plusieurs mondes", "Connecte-toi au serveur de la partie, les objets arrivent tout seuls dans ton jeu.");
    ui.add_space(20.0);
    let manifest = ap_manifest(app);
    let connected = app.ext.ap_client.is_some();
    if let Some(m) = &manifest {
        if app.ext.ap_server.is_empty() { app.ext.ap_server = super::ext_seed::ap_address(app); }
        if app.ext.ap_slot.is_empty() { app.ext.ap_slot = archipelago_info(m).map(|i| i.0).unwrap_or_default(); }
    }
    // A patch dropped anywhere on the window.
    let dropped: Option<std::path::PathBuf> = ui.ctx().input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).find(|p| p.extension().map(|e| e.eq_ignore_ascii_case("aprmk") || e.eq_ignore_ascii_case("zip")).unwrap_or(false)));
    if let Some(p) = dropped { super::ext_seed::generate_from_patch_file(app, None, p); }
    let hovering = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
    let summary = app.ext.ap_client.as_ref().map(|c| c.summary());
    let h = st::rest(ui).max(562.0);
    let full_w = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        // Left: Connexion.
        ui.allocate_ui_with_layout(Vec2::new(450.0, h), egui::Layout::top_down(egui::Align::Min), |ui| card(ui, 24, |ui| {
            ui.set_min_height(h - 50.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let w = ui.available_width();
            let bottom = ui.max_rect().top() + h - 50.0;
            st::line(ui, "Connexion", st::title(22.0), st::TEXT);
            let editable = !connected;
            let label = |ui: &mut egui::Ui, t: &str| { ui.add_space(12.0); st::line(ui, t, st::text(13.0), st::MUTED); ui.add_space(12.0); };
            label(ui, "Serveur");
            ui.add_enabled_ui(editable, |ui| st::field(ui, &mut app.ext.ap_server, "archipelago.gg:38281", w));
            label(ui, "Nom du joueur");
            ui.add_enabled_ui(editable, |ui| st::field(ui, &mut app.ext.ap_slot, "Ton nom", w));
            label(ui, "Mot de passe (si besoin)");
            ui.add_enabled_ui(editable, |ui| st::field_sized(ui, &mut app.ext.ap_password, "", Vec2::new(w, 46.0), 14.0, 14.0, true));
            ui.add_space(18.0);
            st::line(ui, "Patch de la partie (.aprmk)", st::text(12.0), st::MUTED);
            ui.add_space(12.0);
            // Drop zone of the host's patch.
            let ok = manifest.is_some();
            let (r, _) = ui.allocate_exact_size(Vec2::new(w, 70.0), egui::Sense::hover());
            let tone = if hovering { st::GOLD } else { st::GREEN };
            st::dashed_rect(ui.painter(), r, 14.0, st::alpha(tone, if hovering { 0.12 } else { 0.06 }), egui::Stroke::new(1.0, st::alpha(tone, 0.45)), 3.0);
            let c = egui::pos2(r.left() + 27.0, r.center().y);
            ui.painter().circle_filled(c, 14.0, st::alpha(tone, 0.15));
            if ok { st::check(ui.painter(), c, 14.0, 1.8, tone); }
            else {
                let s = egui::Stroke::new(1.8, tone);
                ui.painter().line_segment([c + Vec2::new(0.0, -5.0), c + Vec2::new(0.0, 5.0)], s);
                ui.painter().add(egui::Shape::line(vec![c + Vec2::new(-4.0, 1.0), c + Vec2::new(0.0, 5.0), c + Vec2::new(4.0, 1.0)], s));
            }
            let mut z = ui.new_child(egui::UiBuilder::new().id_salt("patch").max_rect(r.shrink2(Vec2::new(13.0, 0.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
            if st::pill_pad(&mut z, Btn::Ghost, "Parcourir", !app.busy(), 30.0, 12.0, 13.0).clicked() { super::ext_seed::generate_from_patch(app, None); }
            let tw = z.available_width() - 38.0 - 10.0;
            let title = if ok { let n = app.ext.artifact.as_ref().map(|_| app.party_context.as_ref().map(|p| p.name()).unwrap_or_else(|| app.ext.seed_name.clone())).unwrap_or_default(); format!("{n} installé") } else if hovering { "Lâche le fichier ici".into() } else { "Aucun patch pour l'instant".into() };
            let mut job = egui::text::LayoutJob::simple_singleline(title, st::extra(13.0), st::TEXT);
            job.wrap = egui::text::TextWrapping::truncate_at_width(tw);
            let g1 = ui.painter().layout_job(job);
            let g2 = ui.painter().layout("Glisse ici le fichier reçu de l'hôte : la partie se crée toute seule".into(), st::text(11.0), st::MUTED, tw);
            let y = r.center().y - (g1.size().y + g2.size().y) / 2.0;
            let gy = g1.size().y;
            ui.painter().galley(egui::pos2(r.left() + 51.0, y), g1, st::TEXT);
            ui.painter().galley(egui::pos2(r.left() + 51.0, y + gy), g2, st::MUTED);
            // State of the connection, in the space above the button.
            let status = match &summary {
                Some(s) => {
                    let mut t = format!("{} · {}/{} checks connus du serveur", s.status, s.checks, s.total);
                    if s.received > 0 { t += &format!(" · {} objets reçus", s.received); }
                    if s.goal { t += " · objectif envoyé"; }
                    t
                }
                None => app.ext.ap_error.clone(),
            };
            let free = egui::Rect::from_min_max(egui::pos2(r.left(), r.bottom()), egui::pos2(r.right(), bottom - 52.0));
            if !status.is_empty() {
                let mut job = egui::text::LayoutJob::simple(status.clone(), st::text(11.5), st::MUTED, w);
                job.wrap.max_rows = 2;
                let g = ui.painter().layout_job(job);
                ui.painter().galley(egui::pos2(free.left(), free.center().y - g.size().y / 2.0), g, st::MUTED);
                ui.interact(free, ui.id().with("ap-status"), egui::Sense::hover()).on_hover_text(status);
            } else if manifest.is_none() {
                let mut f = ui.new_child(egui::UiBuilder::new().max_rect(free).layout(egui::Layout::left_to_right(egui::Align::Center)));
                f.spacing_mut().item_spacing.x = 5.0;
                f.label(RichText::new("Pas encore de YAML ?").font(st::text(12.0)).color(st::MUTED));
                if f.add(egui::Label::new(RichText::new("Prépare-le ici").font(st::extra(12.0)).color(st::GOLD)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { super::ext_seed::new_archipelago(app); }
            }
            let mut b = ui.new_child(egui::UiBuilder::new().id_salt("connect").max_rect(egui::Rect::from_min_max(egui::pos2(r.left(), bottom - 52.0), egui::pos2(r.right(), bottom))));
            if st::wide_button(&mut b, if connected { "Se déconnecter" } else { "Se connecter" }, true).clicked() {
                if connected { stop(app); app.ext.ap_error = "Déconnecté.".into(); }
                else if let Some(m) = manifest.clone() { connect(app, &m); }
                else { app.notify("Ajoute d'abord le patch de ta partie : le fichier .aprmk reçu de l'hôte."); }
            }
        }));
        // Right: Joueurs, Anti-blocage, Échanges / Indices.
        let w = full_w - 470.0;
        ui.allocate_ui_with_layout(Vec2::new(w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let top = ui.cursor().top();
            card(ui, 20, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Joueurs").font(st::title(22.0)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (t, c) = match &summary { Some(s) if s.connected => (format!("Connecté · {} joueur{}", s.players.len(), if s.players.len() > 1 { "s" } else { "" }), st::GREEN), Some(_) => ("Connexion…".into(), st::GOLD), None => ("Hors ligne".into(), st::MUTED) };
                        ui.label(RichText::new(t).font(st::extra(13.0)).color(c));
                    });
                });
                ui.add_space(12.0);
                let players = summary.as_ref().map(|s| s.players.clone()).unwrap_or_default();
                let cw = (ui.available_width() - 24.0) / 3.0;
                if players.is_empty() {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 80.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 18.0, st::alpha(st::LINE, 0.4));
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "Les joueurs de la partie apparaissent ici une fois connecté.", st::text(13.0), st::MUTED);
                }
                egui::ScrollArea::vertical().id_salt("ap-players").max_height(172.0).show(ui, |ui| {
                    for (row, chunk) in players.chunks(3).enumerate() {
                        if row > 0 { ui.add_space(12.0); }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            for (k, (slot, name, game)) in chunk.iter().enumerate() {
                                let me = summary.as_ref().and_then(|s| s.slot) == Some(*slot);
                                let c = if me { st::GOLD } else { PLAYER_COLORS[1 + (row * 3 + k) % (PLAYER_COLORS.len() - 1)] };
                                let (r, resp) = ui.allocate_exact_size(Vec2::new(cw, 80.0), egui::Sense::hover());
                                let p = ui.painter();
                                p.rect_filled(r, 18.0, st::alpha(st::LINE, 0.4));
                                let a = r.min + Vec2::new(33.0, 33.0);
                                p.circle_filled(a, 17.0, c);
                                p.text(a, egui::Align2::CENTER_CENTER, name.chars().next().unwrap_or('?').to_uppercase().to_string(), st::extra(16.0), st::BG);
                                for (y, t, f, col) in [(13.0, name, st::extra(15.0), st::TEXT), (33.0, game, st::text(12.0), st::MUTED)] {
                                    let mut job = egui::text::LayoutJob::simple_singleline(t.clone(), f, col);
                                    job.wrap = egui::text::TextWrapping::truncate_at_width(cw - 76.0);
                                    let g = p.layout_job(job);
                                    p.galley(r.min + Vec2::new(60.0, y), g, col);
                                }
                                // The server tells only our own progress.
                                if let Some(s) = summary.as_ref().filter(|s| me && s.total > 0) {
                                    let bar = egui::Rect::from_min_size(egui::pos2(r.left() + 16.0, r.bottom() - 20.0), Vec2::new(cw - 32.0, 6.0));
                                    p.rect_filled(bar, 3.0, st::LINE);
                                    let mut f = bar; f.set_width((bar.width() * s.checks as f32 / s.total as f32).max(6.0));
                                    if s.checks > 0 { p.rect_filled(f, 3.0, c); }
                                }
                                resp.on_hover_text(if me { format!("{name} (toi) · {game}") } else { format!("{name} · {game}") });
                            }
                        });
                    }
                });
            });
            ui.add_space(20.0);
            card(ui, 16, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(RichText::new("Anti-blocage").font(st::title(20.0)));
                    ui.label(RichText::new("· automatique").font(st::extra(12.0)).color(st::GREEN));
                });
                ui.add_space(10.0);
                let cw = (ui.available_width() - 10.0) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let waiting = summary.as_ref().map(|s| s.waiting).unwrap_or(0);
                    guard(ui, cw, &format!("Objets en attente : {waiting}"), if waiting == 0 { st::GREEN } else { st::AMBER }, "Un objet que le jeu n'a pas pris est réessayé tout seul");
                    let (t, c, d) = match (&summary, &manifest) {
                        (Some(s), _) if s.connected => ("Partie vérifiée", st::GREEN, "Seed installée et apworld identiques à celles du serveur"),
                        (_, Some(_)) => ("Partie installée", st::GREEN, "Vérifiée avec le serveur à la connexion"),
                        _ => ("Pas encore de partie", st::MUTED, "Ajoute le patch de l'hôte, la vérification est automatique"),
                    };
                    guard(ui, cw, t, c, d);
                });
            });
            ui.add_space(20.0);
            let rest = (top + h - ui.cursor().top()).max(160.0);
            card(ui, 20, |ui| {
                ui.set_min_height(rest - 42.0);
                let hints = app.ext.ap_tab == 1;
                ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 32.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (i, t) in ["Échanges", "Indices"].iter().enumerate() {
                        let on = app.ext.ap_tab == i;
                        let col = if on { st::GOLD } else { st::MUTED };
                        let g = ui.painter().layout_no_wrap(t.to_string(), st::title(16.0), col);
                        let (r, resp) = ui.allocate_exact_size(Vec2::new((g.size().x + 30.0).ceil(), 32.0), egui::Sense::click());
                        let fill = if on { st::alpha(st::GOLD, 0.14) } else if resp.hovered() { st::alpha(st::LINE, 0.5) } else { egui::Color32::TRANSPARENT };
                        ui.painter().rect(r, 16.0, fill, egui::Stroke::new(1.0, if on { st::alpha(st::GOLD, 0.45) } else { st::LINE }), egui::StrokeKind::Inside);
                        ui.painter().galley(r.center() - g.size() / 2.0, g, col);
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { app.ext.ap_tab = i; }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let send = st::pill_pad(ui, Btn::Gold, if hints { "Demander un indice" } else { "Envoyer" }, true, 32.0, 13.0, 14.0).clicked();
                        let r = st::field_sized(ui, &mut app.ext.ap_chat, if hints { "Objet (ex. Grappin)" } else { "Message ou commande (!release…)" }, Vec2::new((if hints { 170.0f32 } else { 230.0 }).min(ui.available_width() - 12.0).max(80.0), 32.0), 16.0, 13.0, false);
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if send || enter {
                            let typed = app.ext.ap_chat.trim().to_string();
                            if !connected { app.notify("Connecte-toi d'abord à la partie."); }
                            else if !typed.is_empty() {
                                if let Some(c) = &app.ext.ap_client { c.say(&if hints { format!("!hint {typed}") } else { typed }); }
                                app.ext.ap_chat.clear();
                            }
                        }
                    });
                });
                ui.add_space(12.0);
                let lines: Vec<String> = summary.as_ref().map(|s| s.log.iter().rev().filter(|l| l.starts_with("[Indice]") == hints).cloned().collect()).unwrap_or_default();
                if lines.is_empty() {
                    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top() + 0.5, egui::Stroke::new(1.0, st::LINE));
                    ui.add_space(12.0);
                    st::muted(ui, if hints { "Les indices demandés et reçus s'affichent ici." } else { "Les objets envoyés, reçus et les messages s'affichent ici, le plus récent en haut." });
                }
                // Newest first; the list takes what is left of the card.
                egui::ScrollArea::vertical().id_salt("ap-feed").max_height((rest - 42.0 - 44.0).max(80.0)).auto_shrink([false, true]).show(ui, |ui| {
                    for l in &lines {
                        let (kind, what, who) = feed_line(l, hints);
                        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top() + 0.5, egui::Stroke::new(1.0, st::LINE));
                        ui.add_space(9.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let (r, _) = ui.allocate_exact_size(Vec2::new(70.0, 19.0), egui::Sense::hover());
                            ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, kind, st::extra(12.0), if kind == "Info" { st::MUTED } else { st::GOLD });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if !who.is_empty() { ui.label(RichText::new(who).font(st::text(13.0)).color(st::MUTED)); }
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| st::line(ui, what, if kind == "Info" { st::text(13.0) } else { st::semi(14.0) }, st::TEXT));
                            });
                        });
                        ui.add_space(8.0);
                    }
                });
            });
        });
    });
}
fn connect(app: &mut App, manifest: &serde_json::Value) {
    let ctx = app.ctx.clone();
    match ArchipelagoClient::start(manifest, &app.ext.ap_server, &app.ext.ap_password, &app.ext.ap_slot, std::sync::Arc::new(move || ctx.request_repaint())) {
        Ok(client) => {
            app.ext.ap_error.clear();
            app.ext.ap_address = app.ext.ap_server.trim().to_string();
            if let (Some(lib), Some(p)) = (app.library.clone(), app.party_context.clone()) { let _ = lib.set_address(&p.id(), &app.ext.ap_address); }
            app.ext.ap_seed = seed_id(manifest);
            app.ext.ap_client = Some(client);
            tick(app);
        }
        Err(e) => app.ext.ap_error = e.0,
    }
}

pub fn stop(app: &mut App) { if let Some(c) = app.ext.ap_client.take() { c.stop(); } }

/// Every frame: feed the client the tracker's checks, drop it on a fatal error or another seed.
pub fn tick(app: &mut App) {
    // Developer aid: connect at start (OOT_TOOLBOX_AP_CONNECT=server) for screenshots.
    if app.ext.ap_client.is_none() && app.ext.ap_error.is_empty() {
        if let (Ok(server), Some(m)) = (std::env::var("OOT_TOOLBOX_AP_CONNECT"), ap_manifest(app)) {
            app.ext.ap_server = server;
            if app.ext.ap_slot.is_empty() { app.ext.ap_slot = archipelago_info(&m).map(|i| i.0).unwrap_or_default(); }
            std::env::remove_var("OOT_TOOLBOX_AP_CONNECT");
            connect(app, &m);
        }
    }
    let Some(client) = &app.ext.ap_client else { return };
    if app.ext.party_job_paused { stop(app); app.ext.ap_error = "Déconnecté pendant le changement de partie : reconnecte-toi.".into(); return; }
    if ap_manifest(app).map(|m| seed_id(&m) != app.ext.ap_seed).unwrap_or(true) { stop(app); app.ext.ap_error = "La partie ouverte a changé : reconnecte-toi.".into(); return; }
    if let Some(t) = &app.tracker {
        if let Ok(v) = t.view.lock() { if v.ready { client.update(&v.completed, v.goal); } }
    }
    let s = client.summary();
    if s.fatal { app.ext.ap_error = s.status; stop(app); }
}
