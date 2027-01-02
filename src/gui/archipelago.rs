//! Archipelago page: add the host's patch, then connect. Checks found in game (chests
//! included) and manual ticks go to the server in real time; items from the other worlds are
//! handed to the running game on their own.
use crate::i18n::{self, plural};
use super::app::App;
use super::style::{self as st, Btn};
use crate::archipelago::client::{archipelago_info, ArchipelagoClient, LogLine, PlayerState, Presence};
use egui::{RichText, Vec2};
use std::collections::HashMap;
use std::ops::Range;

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

/// What a hint of the log says; the log keeps the lines of both languages.
fn hint(l: &str) -> Option<&str> { crate::i18n::strip(l, "[Indice]", "[Hint]") }

/// A line of the client's log as (kind, what, who): the bytes of each part.
fn feed_line(l: &LogLine, hints: bool) -> (&'static str, Range<usize>, Range<usize>) {
    let end = l.text.len();
    if let Some(r) = crate::i18n::strip(l, "Reçu ", "Received ") {
        // The name closes the line, whatever words it holds.
        let who = l.names.last().map(|(n, _)| n.start.saturating_sub(if l.text[..n.start].ends_with("from ") { 5 } else { "de ".len() })).unwrap_or(end);
        return (tr!("Reçu", "Received"), end - r.len()..who.saturating_sub(usize::from(who < end)), who..end);
    }
    if let Some(r) = crate::i18n::strip(l, "Envoyé : ", "Sent: ") { return (tr!("Envoyé", "Sent"), end - r.len()..end, end..end); }
    if hints { return (tr!("Indice", "Hint"), end - hint(l).unwrap_or(l).trim_start().len()..end, end..end); }
    ("Info", 0..end, end..end)
}

/// Gold for us, then one colour for each of the others. Made to be told apart (two by two, and
/// with a poor sight of red and green for the most part) and read on the cards: contrast of 5 or more.
const PLAYER_COLORS: [egui::Color32; 20] = [st::GOLD, st::hex(0x6685FF), st::hex(0xFF99EB), st::hex(0x4DFFA6), st::hex(0xFF4D4D), st::hex(0x66F0FF), st::hex(0xEC3DFF),
    st::hex(0x94BF2E), st::hex(0xFF9980), st::hex(0x99ADFF), st::hex(0xBF8273), st::hex(0xFFFF3D), st::hex(0x2EBF94), st::hex(0xD96CAD), st::hex(0x3997BF),
    st::hex(0xA582D9), st::hex(0xD8EB8D), st::hex(0x46CAEB), st::hex(0x82D99C), st::hex(0x9EFF3D)];

/// The colour of every player, by slot. It follows the order of the slots, which the game keeps
/// from one connection to the next.
fn player_colors(players: &[PlayerState], me: Option<i64>) -> HashMap<i64, egui::Color32> {
    let mut slots: Vec<i64> = players.iter().map(|p| p.slot).filter(|s| Some(*s) != me).collect();
    slots.sort_unstable();
    let others = &PLAYER_COLORS[1..];
    slots.into_iter().enumerate().map(|(k, s)| (s, others[k % others.len()])).chain(me.map(|s| (s, PLAYER_COLORS[0]))).collect()
}

/// A part of a line, its players in their colours.
fn colored(l: &LogLine, part: Range<usize>, font: egui::FontId, color: egui::Color32, colors: &HashMap<i64, egui::Color32>) -> egui::text::LayoutJob {
    let name_font = st::extra(font.size);
    let mut job = egui::text::LayoutJob::default();
    let mut at = part.start;
    for (name, slot) in &l.names {
        let Some(c) = colors.get(slot).filter(|_| name.start >= at && name.end <= part.end) else { continue };
        job.append(&l.text[at..name.start], 0.0, egui::TextFormat::simple(font.clone(), color));
        job.append(&l.text[name.clone()], 0.0, egui::TextFormat::simple(name_font.clone(), *c));
        at = name.end;
    }
    job.append(&l.text[at..part.end], 0.0, egui::TextFormat::simple(font, color));
    job
}

const CARD_H: f32 = 92.0;
/// Narrowest player card that still shows « 1017 restants ».
const CARD_MIN: f32 = 200.0;

/// Whole percentage that says 100 only when everything is done.
fn percent(done: usize, total: usize) -> usize { if total == 0 { 100 } else { done * 100 / total } }

/// « 3 checks faits », « 1 check fait ».


/// The progress of all the worlds together, once the server has counted every player.
fn team_line(players: &[PlayerState]) -> String {
    let counts: Option<Vec<(usize, usize)>> = players.iter().map(|p| p.checks).collect();
    match counts {
        Some(c) => {
            let (done, total) = c.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
            trf!("Tous ensemble : {} % · {} · {}", "All together: {}% · {} · {}", percent(done, total), plural(done, tr!("check fait", "check done"), tr!("checks faits", "checks done")), plural(total.saturating_sub(done), tr!("restant", "left"), tr!("restants", "left")))
        }
        None => tr!("Le serveur compte les checks de chaque joueur…", "The server is counting everyone's checks…").into(),
    }
}

/// One player: name, game, percentage, bar, checks done and left.
fn player_card(ui: &mut egui::Ui, player: &PlayerState, me: bool, color: egui::Color32, w: f32) {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, CARD_H), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 18.0, st::alpha(st::LINE, 0.4));
    let a = r.min + Vec2::new(31.0, 29.0);
    p.circle_filled(a, 15.0, color);
    p.text(a, egui::Align2::CENTER_CENTER, player.name.chars().next().unwrap_or('?').to_uppercase().to_string(), st::extra(15.0), st::BG);
    let (state, dot) = match player.presence {
        Presence::Finished => (tr!(" · objectif atteint", " · goal reached"), Some(st::GOLD)),
        Presence::Here => (tr!(" · connecté", " · connected"), Some(st::GREEN)),
        Presence::Away => (tr!(" · absent", " · away"), Some(st::MUTED)),
        Presence::Unknown => ("", None),
    };
    if let Some(d) = dot {
        p.circle_filled(a + Vec2::new(11.0, 11.0), 5.5, st::SURFACE);
        p.circle_filled(a + Vec2::new(11.0, 11.0), 4.0, d);
    }
    let mut right = r.right() - 16.0;
    if let Some((done, total)) = player.checks {
        let g = p.layout_no_wrap(trf!("{} %", "{}%", percent(done, total)), st::title(18.0), color);
        right -= g.size().x;
        p.galley(egui::pos2(right, r.top() + 29.0 - g.size().y / 2.0), g, color);
        right -= 8.0;
    }
    let left = r.left() + 56.0;
    for (y, t, f, col) in [(10.0, &player.name, st::extra(15.0), st::TEXT), (30.0, &player.game, st::text(12.0), st::MUTED)] {
        let mut job = egui::text::LayoutJob::simple_singleline(t.clone(), f, col);
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(20.0));
        let g = p.layout_job(job);
        p.galley(egui::pos2(left, r.top() + y), g, col);
    }
    let y = r.bottom() - 17.0;
    let detail = match player.checks {
        Some((done, total)) => {
            let bar = egui::Rect::from_min_max(egui::pos2(r.left() + 16.0, y - 18.0), egui::pos2(r.right() - 16.0, y - 12.0));
            p.rect_filled(bar, 3.0, st::LINE);
            if done > 0 { let mut f = bar; f.set_width((bar.width() * done as f32 / total.max(1) as f32).clamp(6.0, bar.width())); p.rect_filled(f, 3.0, color); }
            let left = total.saturating_sub(done);
            p.text(egui::pos2(bar.left(), y), egui::Align2::LEFT_CENTER, plural(done, tr!("fait", "done"), tr!("faits", "done")), st::semi(12.0), st::TEXT);
            p.text(egui::pos2(bar.right(), y), egui::Align2::RIGHT_CENTER, plural(left, tr!("restant", "left"), tr!("restants", "left")), st::text(12.0), st::MUTED);
            trf!("\n{done} checks faits sur {total}, {}", "\n{done} checks done out of {total}, {}", plural(left, tr!("restant", "left"), tr!("restants", "left")))
        }
        None => { p.text(egui::pos2(r.left() + 16.0, y), egui::Align2::LEFT_CENTER, tr!("Checks pas encore connus", "Checks not known yet"), st::text(12.0), st::MUTED); String::new() }
    };
    resp.on_hover_text(format!("{}{} · {}{state}{detail}", player.name, if me { tr!(" (toi)", " (you)") } else { "" }, player.game));
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    st::head(ui, "Archipelago", tr!("Jouer à plusieurs mondes", "Play across several worlds"), tr!("Connecte-toi au serveur de la partie, les objets arrivent tout seuls dans ton jeu.", "Connect to the room's server and items reach your game on their own."));
    ui.add_space(20.0);
    let manifest = ap_manifest(app);
    let connected = app.ext.ap_client.is_some();
    if let Some(m) = &manifest {
        if app.ext.ap_server.is_empty() { app.ext.ap_server = super::ext_seed::ap_address(app); }
        if app.ext.ap_slot.is_empty() { app.ext.ap_slot = archipelago_info(m).map(|i| i.0).unwrap_or_default(); }
    }
    // No game yet: the name given for the files, so that nothing is left to type.
    else if app.ext.ap_slot.is_empty() && !app.ext.ap_named { app.ext.ap_slot = super::newseed::saved_player(app); app.ext.ap_named = true; }
    // A patch dropped anywhere on the window.
    let dropped: Option<std::path::PathBuf> = ui.ctx().input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).find(|p| p.extension().map(|e| e.eq_ignore_ascii_case("aprmk") || e.eq_ignore_ascii_case("zip")).unwrap_or(false)));
    if let Some(p) = dropped { super::ext_seed::generate_from_patch_file(app, None, p); }
    let hovering = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
    let summary = app.ext.ap_client.as_ref().map(|c| c.summary());
    let colors = summary.as_ref().map(|s| player_colors(&s.players, s.slot)).unwrap_or_default();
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
            st::line(ui, tr!("Connexion", "Connection"), st::title(22.0), st::TEXT);
            let editable = !connected;
            let label = |ui: &mut egui::Ui, t: &str| { ui.add_space(12.0); st::line(ui, t, st::text(13.0), st::MUTED); ui.add_space(12.0); };
            label(ui, tr!("Serveur", "Server"));
            ui.add_enabled_ui(editable, |ui| st::field(ui, &mut app.ext.ap_server, "archipelago.gg:38281", w));
            label(ui, tr!("Nom du joueur", "Player name"));
            ui.add_enabled_ui(editable, |ui| st::field(ui, &mut app.ext.ap_slot, tr!("Ton nom", "Your name"), w));
            label(ui, tr!("Mot de passe (si besoin)", "Password (if needed)"));
            ui.add_enabled_ui(editable, |ui| st::field_sized(ui, &mut app.ext.ap_password, "", Vec2::new(w, 46.0), 14.0, 14.0, true));
            ui.add_space(18.0);
            st::line(ui, tr!("Patch de la partie (.aprmk)", "Room patch (.aprmk)"), st::text(12.0), st::MUTED);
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
            if st::pill_pad(&mut z, Btn::Ghost, tr!("Parcourir", "Browse"), !app.busy(), 30.0, 12.0, 13.0).clicked() { super::ext_seed::generate_from_patch(app, None); }
            let tw = z.available_width() - 38.0 - 10.0;
            let title = if ok { let n = app.ext.artifact.as_ref().map(|_| app.party_context.as_ref().map(|p| p.name()).unwrap_or_else(|| app.ext.seed_name.clone())).unwrap_or_default(); trf!("{n} installé", "{n} installed") } else if hovering { tr!("Lâche le fichier ici", "Drop the file here").into() } else { tr!("Aucun patch pour l'instant", "No patch yet").into() };
            let mut job = egui::text::LayoutJob::simple_singleline(title, st::extra(13.0), st::TEXT);
            job.wrap = egui::text::TextWrapping::truncate_at_width(tw);
            let g1 = ui.painter().layout_job(job);
            let g2 = ui.painter().layout(if ok { tr!("Pour une autre partie, glisse son fichier ici", "For another room, drag its file here") } else { tr!("Télécharge-le sur la page de la partie, puis glisse-le ici", "Download it from the room page, then drag it here") }.into(), st::text(11.0), st::MUTED, tw);
            let y = r.center().y - (g1.size().y + g2.size().y) / 2.0;
            let gy = g1.size().y;
            ui.painter().galley(egui::pos2(r.left() + 51.0, y), g1, st::TEXT);
            ui.painter().galley(egui::pos2(r.left() + 51.0, y + gy), g2, st::MUTED);
            // State of the connection, in the space above the button.
            let status = match &summary {
                Some(s) => {
                    let mut t = trf!("{} · {}/{} checks connus du serveur", "{} · {}/{} checks known to the server", s.status, s.checks, s.total);
                    if s.received > 0 { t += &trf!(" · {} objets reçus", " · {} items received", s.received); }
                    if s.goal { t += tr!(" · objectif envoyé", " · goal sent"); }
                    t
                }
                None => app.ext.ap_error.to_string(),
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
                f.label(RichText::new(tr!("Pas encore de YAML ?", "No YAML yet?")).font(st::text(12.0)).color(st::MUTED));
                if f.add(egui::Label::new(RichText::new(tr!("Prépare-le ici", "Create it here")).font(st::extra(12.0)).color(st::GOLD)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { super::ext_seed::new_archipelago(app); }
            }
            let mut b = ui.new_child(egui::UiBuilder::new().id_salt("connect").max_rect(egui::Rect::from_min_max(egui::pos2(r.left(), bottom - 52.0), egui::pos2(r.right(), bottom))));
            if st::wide_button(&mut b, if connected { tr!("Se déconnecter", "Disconnect") } else { tr!("Se connecter", "Connect") }, true).clicked() {
                if connected { stop(app); app.ext.ap_error = i18n::Words::of(|| tr!("Déconnecté.", "Disconnected.")); }
                else if let Some(m) = manifest.clone() { connect(app, &m); }
                else { app.notify(tr!("Ajoute d'abord ton patch : le fichier .aprmk à télécharger sur la page de la partie.", "Add your patch first: the .aprmk file to download from the room page.")); }
            }
        }));
        // Right: Joueurs, Anti-blocage, Échanges / Indices.
        let w = full_w - 470.0;
        ui.allocate_ui_with_layout(Vec2::new(w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let top = ui.cursor().top();
            card(ui, 20, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr!("Joueurs", "Players")).font(st::title(22.0)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (t, c) = match &summary { Some(s) if s.connected => (trf!("Connecté · {} joueur{}", "Connected · {} player{}", s.players.len(), i18n::s(s.players.len())), st::GREEN), Some(_) => (tr!("Connexion…", "Connecting…").into(), st::GOLD), None => (tr!("Hors ligne", "Offline").into(), st::MUTED) };
                        ui.label(RichText::new(t).font(st::extra(13.0)).color(c));
                        if manifest.as_ref().is_some_and(death_link_of) {
                            ui.label(RichText::new(tr!("DeathLink activé", "DeathLink on")).font(st::extra(13.0)).color(st::hex(0xF0565E))).on_hover_text(tr!("Quand un joueur meurt, tous ceux qui l'ont activé meurent aussi", "When a player dies, everyone who turned it on dies too"));
                        }
                    });
                });
                ui.add_space(12.0);
                let players = summary.as_ref().map(|s| s.players.clone()).unwrap_or_default();
                // The team's line, with the last absence at its right: that button stays there offline too.
                if manifest.is_some() || players.len() > 1 {
                    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 30.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(m) = &manifest {
                            let slot = app.ext.ap_client.as_ref().map(|c| c.slot_name.clone()).unwrap_or_else(|| app.ext.ap_slot.trim().to_string());
                            super::away::button(app, ui, &seen_key(&seed_id(m), &slot));
                            ui.add_space(4.0);
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| if players.len() > 1 { st::cut(ui, team_line(&players), st::semi(13.0), st::TEXT); });
                    });
                    ui.add_space(10.0);
                }
                if players.is_empty() {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 80.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 18.0, st::alpha(st::LINE, 0.4));
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, tr!("Les joueurs de la partie apparaissent ici une fois connecté.", "The players of the room show up here once you are connected."), st::text(13.0), st::MUTED);
                }
                let columns = ((ui.available_width() + 12.0) / (CARD_MIN + 12.0)).floor().clamp(1.0, 3.0) as usize;
                let cw = (ui.available_width() - 12.0 * (columns as f32 - 1.0)) / columns as f32;
                egui::ScrollArea::vertical().id_salt("ap-players").max_height(2.0 * CARD_H + 12.0).show(ui, |ui| {
                    for (row, chunk) in players.chunks(columns).enumerate() {
                        if row > 0 { ui.add_space(12.0); }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            for player in chunk {
                                let me = summary.as_ref().and_then(|s| s.slot) == Some(player.slot);
                                player_card(ui, player, me, colors.get(&player.slot).copied().unwrap_or(st::MUTED), cw);
                            }
                        });
                    }
                });
            });
            ui.add_space(20.0);
            card(ui, 16, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(RichText::new(tr!("Anti-blocage", "Anti-softlock")).font(st::title(20.0)));
                    ui.label(RichText::new(tr!("· automatique", "· automatic")).font(st::extra(12.0)).color(st::GREEN));
                });
                ui.add_space(10.0);
                let cw = (ui.available_width() - 10.0) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let waiting = summary.as_ref().map(|s| s.waiting).unwrap_or(0);
                    guard(ui, cw, &trf!("Objets en attente : {waiting}", "Items waiting: {waiting}"), if waiting == 0 { st::GREEN } else { st::AMBER }, tr!("Un objet que le jeu n'a pas pris est réessayé tout seul", "An item the game did not take is tried again on its own"));
                    let (t, c, d) = match (&summary, &manifest) {
                        (Some(s), _) if s.connected => (tr!("Partie vérifiée", "Playthrough verified"), st::GREEN, tr!("Seed installée et apworld identiques à celles du serveur", "Installed seed and apworld match the server's")),
                        (_, Some(_)) => (tr!("Partie installée", "Playthrough installed"), st::GREEN, tr!("Vérifiée avec le serveur à la connexion", "Checked with the server when you connect")),
                        _ => (tr!("Pas encore de partie", "No playthrough yet"), st::MUTED, tr!("Ajoute ton patch, la vérification est automatique", "Add your patch, the check is automatic")),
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
                    for (i, t) in [tr!("Échanges", "Feed"), tr!("Indices", "Hints")].iter().enumerate() {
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
                        let send = st::pill_pad(ui, Btn::Gold, if hints { tr!("Demander un indice", "Ask for a hint") } else { tr!("Envoyer", "Send") }, true, 32.0, 13.0, 14.0).clicked();
                        if hints {
                            let mut none = Default::default();
                            let hint = if let Some(m) = &manifest { app.ext.ap_hint.follow(&seed_id(m), m); &mut app.ext.ap_hint } else { &mut none };
                            let owned = app.ext.ap_client.as_ref().map(|c| c.owned_items()).unwrap_or_default();
                            let width = 250.0f32.min(ui.available_width() - 12.0).max(80.0);
                            if send && !connected { app.notify(tr!("Connecte-toi d'abord à la partie.", "Connect to the room first.")); }
                            else if let Some(item) = hint.ui(ui, width, send, &owned) {
                                match &app.ext.ap_client { Some(c) => c.ask_hint(&item), None => app.notify(tr!("Connecte-toi d'abord à la partie.", "Connect to the room first.")) }
                            }
                            else if let Some(name) = hint.completed.take() { app.notify(trf!("Nom complété : « {name} ». Appuie encore une fois pour demander l'indice.", "Name completed: “{name}”. Press once more to ask for the hint.")); }
                            return;
                        }
                        let r = st::field_sized(ui, &mut app.ext.ap_chat, tr!("Message ou commande (!release…)", "Message or command (!release…)"), Vec2::new(230.0f32.min(ui.available_width() - 12.0).max(80.0), 32.0), 16.0, 13.0, false);
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if send || enter {
                            let typed = app.ext.ap_chat.trim().to_string();
                            if !connected { app.notify(tr!("Connecte-toi d'abord à la partie.", "Connect to the room first.")); }
                            else if !typed.is_empty() {
                                if let Some(c) = &app.ext.ap_client { c.say(&typed); }
                                app.ext.ap_chat.clear();
                            }
                        }
                    });
                });
                ui.add_space(12.0);
                if let Some(s) = summary.as_ref().filter(|s| hints && s.connected) {
                    let (cost, points) = s.hint;
                    let text = if cost == 0 { tr!("Les indices sont gratuits dans cette partie.", "Hints are free in this room.").to_string() }
                        else if points >= cost { trf!("Un indice coûte {cost} points, tu en as {points}.", "A hint costs {cost} points, you have {points}.") }
                        else { trf!("Un indice coûte {cost} points, tu en as {points} : fais encore des checks pour en gagner.", "A hint costs {cost} points, you have {points}: do more checks to earn some.") };
                    st::line(ui, text, st::text(12.0), if points >= cost { st::MUTED } else { st::AMBER });
                    ui.add_space(10.0);
                }
                let lines: Vec<LogLine> = summary.as_ref().map(|s| s.log.iter().rev().filter(|l| hint(l).is_some() == hints).cloned().collect()).unwrap_or_default();
                if lines.is_empty() {
                    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top() + 0.5, egui::Stroke::new(1.0, st::LINE));
                    ui.add_space(12.0);
                    st::muted(ui, if hints { tr!("Les indices demandés et reçus s'affichent ici.", "Hints you ask for and receive show up here.") } else { tr!("Les objets envoyés, reçus et les messages s'affichent ici, le plus récent en haut.", "Items sent and received and messages show up here, latest first.") });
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
                            ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, kind, st::extra(12.0), st::MUTED);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_space(10.0); // Room for the scroll bar.
                                if !who.is_empty() { ui.label(colored(l, who, st::text(13.0), st::MUTED, &colors)); }
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| ui.add(egui::Label::new(colored(l, what, if kind == "Info" { st::text(13.0) } else { st::semi(14.0) }, st::TEXT, &colors)).wrap()));
                            });
                        });
                        ui.add_space(8.0);
                    }
                });
            });
        });
    });
}

/// Whether the game was made with the DeathLink: an option of its YAML, kept in the patch. Older games have none.
fn death_link_of(manifest: &serde_json::Value) -> bool { manifest["settings"]["archipelago"]["death_link"].as_bool().unwrap_or(false) }
pub fn death_link(app: &App) -> bool { ap_manifest(app).is_some_and(|m| death_link_of(&m)) }

fn connect(app: &mut App, manifest: &serde_json::Value) {
    let ctx = app.ctx.clone();
    match ArchipelagoClient::start(manifest, &app.ext.ap_server, &app.ext.ap_password, &app.ext.ap_slot, std::sync::Arc::new(move || ctx.request_repaint())) {
        Ok(client) => {
            app.ext.ap_error = Default::default();
            app.ext.ap_address = app.ext.ap_server.trim().to_string();
            if let (Some(lib), Some(p)) = (app.library.clone(), app.party_context.clone()) { let _ = lib.set_address(&p.id(), &app.ext.ap_address); }
            app.ext.ap_seed = seed_id(manifest);
            let (told, at) = seen_of(&app.state, &seen_key(&app.ext.ap_seed, &client.slot_name));
            client.resume(told, at);
            client.set_saves(super::prefs::saves_account(app));
            client.set_death_link(death_link_of(manifest));
            app.ext.ap_client = Some(client);
            tick(app);
        }
        Err(e) => app.ext.ap_error = e.0,
    }
}

/// Under which each player of each seed keeps how many received items were told, and when.
const SEEN: &str = "ap_seen";
/// Seeds kept there, the latest played.
const SEEN_KEPT: usize = 30;
pub fn seen_key(seed: &str, slot: &str) -> String { format!("{seed}|{slot}") }

fn seen_of(state: &serde_json::Map<String, serde_json::Value>, key: &str) -> (usize, Option<u64>) {
    let kept = state.get(SEEN).and_then(|s| s.get(key));
    (kept.and_then(|k| k["told"].as_u64()).unwrap_or(0) as usize, kept.and_then(|k| k["at"].as_u64()))
}

/// The list with this news in it; None when it is worth no writing (the same items, less than a minute later).
fn seen_with(state: &serde_json::Map<String, serde_json::Value>, key: &str, told: usize, at: u64) -> Option<serde_json::Value> {
    if matches!(seen_of(state, key), (n, Some(t)) if n == told && at.abs_diff(t) < 60) { return None; }
    let mut all = state.get(SEEN).and_then(|s| s.as_object()).cloned().unwrap_or_default();
    all.insert(key.to_string(), serde_json::json!({"told": told, "at": at}));
    while all.len() > SEEN_KEPT {
        let oldest = all.iter().min_by_key(|(_, v)| v["at"].as_u64().unwrap_or(0)).map(|(k, _)| k.clone())?;
        all.remove(&oldest);
    }
    Some(all.into())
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
    if app.ext.party_job_paused { stop(app); app.ext.ap_error = i18n::Words::of(|| tr!("Déconnecté pendant le changement de partie : reconnecte-toi.", "Disconnected while switching playthroughs: connect again.")); return; }
    if app.ext.artifact_manifest.as_ref().map(|m| seed_id(m) != app.ext.ap_seed).unwrap_or(true) { stop(app); app.ext.ap_error = i18n::Words::of(|| tr!("La partie ouverte a changé : reconnecte-toi.", "The open playthrough has changed: connect again.")); return; }
    if let Some(t) = &app.tracker {
        if let Ok(v) = t.view.lock() { if v.ready { client.update(&v.completed, v.goal); } }
    }
    let seen = client.seen().and_then(|(told, at)| seen_with(&app.state, &seen_key(&app.ext.ap_seed, &client.slot_name), told, at));
    if let Some(status) = client.fatal() { app.ext.ap_error = status; stop(app); }
    if let Some(all) = seen { app.write_state(SEEN, all); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn death_link_is_the_game_s_own() {
        let game = |patch: serde_json::Value| serde_json::json!({"seed_id": "a", "settings": {"archipelago": patch}});
        assert_eq!([serde_json::json!({"seed_key": "k"}), serde_json::json!({"death_link": false}), serde_json::json!({"death_link": true})].map(|p| death_link_of(&game(p))), [false, false, true]);
    }

    fn player(slot: i64) -> PlayerState { PlayerState { slot, name: format!("J{slot}"), game: String::new(), checks: None, presence: Presence::Unknown } }

    #[test]
    fn every_player_has_a_colour_of_their_own() {
        let mut players: Vec<PlayerState> = (1..=20).map(player).collect();
        let colors = player_colors(&players, Some(7));
        assert_eq!(colors[&7], st::GOLD);
        assert_eq!(colors.values().map(|c| c.to_array()).collect::<std::collections::HashSet<_>>().len(), 20);
        players.reverse();
        assert_eq!(player_colors(&players, Some(7)), colors);
        // More players than colours: they come back, nobody is left without one.
        assert_eq!(player_colors(&(1..=45).map(player).collect::<Vec<_>>(), Some(1)).len(), 45);
    }

    #[test]
    fn what_was_told_is_kept_for_the_next_start() {
        let mut state = serde_json::Map::new();
        let key = seen_key("s1", "Neyko");
        assert_eq!(seen_of(&state, &key), (0, None));
        let mut keep = |k: &str, told, at| { let new = seen_with(&state, k, told, at); if let Some(v) = &new { state.insert(SEEN.into(), v.clone()); } (new.is_some(), state.clone()) };
        assert!(keep(&key, 3, 1000).0);
        assert!(!keep(&key, 3, 1030).0, "once a minute is enough");
        assert!(keep(&key, 4, 1031).0, "a new item is kept at once");
        assert!(keep(&key, 4, 1100).0);
        for k in 0..40 { keep(&format!("t{k}"), 1, 2000 + k); }
        let state = keep("t39", 2, 3000).1;
        assert_eq!((state[SEEN].as_object().unwrap().len(), seen_of(&state, "t39"), seen_of(&state, &key)), (SEEN_KEPT, (2, Some(3000)), (0, None)));
    }

    #[test]
    fn lines_are_cut_at_the_name() {
        let l = LogLine { text: "Reçu Clef de Zoé de l'île".into(), names: vec![(14..28, 2)] };
        assert_eq!(&l.text[14..], "Zoé de l'île");
        let (kind, what, who) = feed_line(&l, false);
        assert_eq!((kind, &l.text[what], &l.text[who.clone()]), ("Reçu", "Clef", "de Zoé de l'île"));
        let job = colored(&l, who, st::text(13.0), st::MUTED, &[(2, st::GREEN)].into());
        assert_eq!(job.text, "de Zoé de l'île");
        assert_eq!(job.sections.iter().map(|s| (&job.text[s.byte_range.clone()], s.format.color)).collect::<Vec<_>>()[..2], [("de ", st::MUTED), ("Zoé de l'île", st::GREEN)]);
        let l = LogLine::from("Reçu Clef");
        assert_eq!(&l.text[feed_line(&l, false).1], "Clef");
        let l = LogLine::from("[Indice] [Hint]: x");
        assert_eq!(&l.text[feed_line(&l, true).1], "[Hint]: x");
    }
}
