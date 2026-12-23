//! Accueil (maquette H): the chosen game, its progress, « Lancer le jeu », the advised objective,
//! the last session, a card that comes back every 9 s, the floating triforce and « Tes parties ».
use super::app::{App, Page};
use super::style::{self as st, Btn};
use egui::{Align2, RichText, Vec2};

/// Text on one line, made smaller then cut when it is wider than `max`.
fn fit(p: &egui::Painter, s: &str, size: f32, spacing: f32, max: f32) -> std::sync::Arc<egui::Galley> {
    let lay = |size: f32, wrap: bool| {
        let mut job = egui::text::LayoutJob::single_section(s.to_string(), egui::TextFormat { font_id: st::title(size), color: st::TEXT, extra_letter_spacing: spacing, ..Default::default() });
        if wrap { job.wrap = egui::text::TextWrapping::truncate_at_width(max); }
        p.layout_job(job)
    };
    let g = lay(size, false);
    if g.size().x <= max { return g; }
    lay((size * max / g.size().x).max(size * 0.6), true)
}

/// (tag, title, sub line) of the looping card: last Archipelago item, else the last opened check.
fn toast(app: &App, view: Option<&super::tracker::View>) -> (String, String, String) {
    if let Some(c) = &app.ext.ap_client {
        let s = c.summary();
        if let Some(line) = s.log.iter().rev().find(|l| l.starts_with("Reçu ")) {
            let rest = line.trim_start_matches("Reçu ");
            let (item, from) = rest.rsplit_once(" de ").unwrap_or((rest, ""));
            return ("AP".into(), format!("Nouvel objet : {item}"), if from.is_empty() { "Archipelago".into() } else { format!("Envoyé par {from}") });
        }
        return ("AP".into(), if s.connected { "Connecté à Archipelago".into() } else { "Archipelago".into() }, s.status.clone());
    }
    if let Some(v) = view.filter(|v| v.ready) {
        if let Some(u) = v.unlocked.last() {
            return ("+".into(), "Nouveau check accessible".into(), format!("{} : {} check{} débloqué{}", u.item, u.zones.len(), if u.zones.len() > 1 { "s" } else { "" }, if u.zones.len() > 1 { "s" } else { "" }));
        }
        let open = v.rows.iter().filter(|r| r.state == "available").count();
        if open > 0 { return ("+".into(), format!("{open} check{} accessible{}", if open > 1 { "s" } else { "" }, if open > 1 { "s" } else { "" }), "Ouvre le tracker pour les voir sur la carte".into()); }
        return ("+".into(), "Tracker prêt".into(), v.status.clone());
    }
    ("+".into(), "Hyrule t'attend".into(), "Choisis une partie, le tracker la suit tout seul".into())
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let (kind_label, name) = super::ext::adventure(app);
    let view = app.tracker.as_ref().map(|t| t.snapshot());
    let win = ui.ctx().content_rect();
    let t = ui.input(|i| i.time) as f32;
    let mut go: Option<Page> = None;
    ui.set_clip_rect(win);

    // Floating triforce (right 130, top 230, 280 wide) with a light running along it.
    let bob = -12.0 * (0.5 - 0.5 * (t / 6.0 * std::f32::consts::TAU).cos());
    let tri_c = egui::pos2(win.right() - 130.0 - 140.0, win.top() + 230.0 + 126.0 + bob);
    st::triforce(ui.painter(), tri_c, 261.3, st::alpha(st::GOLD, 0.08), Some(egui::Stroke::new(1.9, st::alpha(st::GOLD, 0.25))));
    st::triforce_shine(ui.painter(), tri_c, 261.3, egui::Stroke::new(2.8, st::GOLD), t);

    // The card that comes back every 9 s (right 40, top 110, 330 wide).
    let (tag, title, sub) = toast(app, view.as_ref());
    let (op, dy) = st::loop_card(t);
    if op > 0.01 {
        let r = egui::Rect::from_min_size(egui::pos2(win.right() - 370.0, win.top() + 110.0 + dy), Vec2::new(330.0, 68.0));
        let p = ui.painter();
        p.add(egui::Shadow { offset: [0, 12], blur: 30, spread: 0, color: st::alpha(egui::Color32::BLACK, 0.4 * op) }.as_shape(r, 18.0));
        p.rect(r, 18.0, st::alpha(st::SURFACE, 0.92 * op), egui::Stroke::new(1.0, st::alpha(st::GOLD, 0.5 * op)), egui::StrokeKind::Inside);
        let icon = egui::Rect::from_min_size(r.min + Vec2::new(17.0, 15.0), Vec2::splat(38.0));
        p.rect_filled(icon, 12.0, st::alpha(st::GOLD, 0.15 * op));
        p.text(icon.center(), Align2::CENTER_CENTER, &tag, st::extra(12.0), st::alpha(st::GOLD, op));
        let tw: String = title.chars().take(34).collect();
        let sw: String = sub.chars().take(44).collect();
        p.text(egui::pos2(icon.right() + 12.0, r.top() + 16.0), Align2::LEFT_TOP, tw, st::extra(14.0), st::alpha(st::TEXT, op));
        p.text(egui::pos2(icon.right() + 12.0, r.top() + 35.5), Align2::LEFT_TOP, sw, st::text(12.0), st::alpha(st::MUTED, op));
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));

    // Left: the adventure (left 72, top 140, 620 wide).
    super::ext_updates::reminder(app, ui, win.min + Vec2::new(72.0, 98.0));
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(win.min + Vec2::new(72.0, 140.0), Vec2::new(620.0, 400.0))));
    left.spacing_mut().item_spacing.y = 0.0;
    let ready = if app.longshot.is_some() { "prête à lancer" } else if app.ext.first_launcher.is_some() { "Longshot à préparer" } else { "Longshot introuvable" };
    left.painter().text(win.min + Vec2::new(72.0, 140.0), Align2::LEFT_TOP, format!("{kind_label} · {ready}"), st::semi(14.0), if app.longshot.is_some() { st::GREEN } else { st::AMBER });
    let g = fit(left.painter(), &name, 66.0, -1.5, 640.0);
    left.painter().galley(egui::pos2(win.left() + 72.0, win.top() + 206.0 - g.size().y / 2.0), g, st::TEXT);
    left.add_space(118.5);
    let party_id = app.party_context.as_ref().map(|p| p.id()).unwrap_or_else(|| "standard".into());
    let progress = view.as_ref().filter(|v| v.ready).map(|v| (v.done(), v.rows.len())).or_else(|| super::ext::party_progress(app, &party_id));
    left.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let (d, n) = progress.unwrap_or((0, 0));
        st::progress(ui, if n > 0 { d as f32 / n as f32 } else { 0.0 }, 384.0);
        ui.label(RichText::new(if n > 0 { format!("{d} / {n}") } else { "— / —".into() }).font(st::extra(15.0)));
    });
    left.add_space(27.5);
    left.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let (label, can) = if app.ext.game_running { ("Jeu en cours", false) } else if app.ext.launching.is_some() { ("Lancement…", false) } else { ("Lancer le jeu", app.longshot.is_some() && !app.busy()) };
        if let Some(exe) = app.ext.first_launcher.clone() {
            if st::hero_button(ui, "Préparer Longshot", true).clicked() { app.open_first_launcher(&exe); }
        } else if st::hero_button(ui, label, can).clicked() { app.launch_game(); }
        if st::pill_sized(ui, Btn::Panel, "Ouvrir le tracker", true, 58.0, 15.0).clicked() { go = Some(Page::Tracker); }
    });
    left.add_space(22.0);
    let standard = app.ext.artifact.is_none() && app.party_context.as_ref().map(|p| p.is_standard()).unwrap_or(true);
    left.horizontal_wrapped(|ui| {
        // One line in a low window, where the games come right under it.
        let low = win.height() < 760.0;
        ui.set_max_width(if low { 590.0 } else { 460.0 });
        ui.spacing_mut().item_spacing.x = 4.0;
        match view.as_ref().filter(|v| v.ready) {
            _ if app.ext.first_launcher.is_some() => {
                ui.label(RichText::new("Première fois :").font(st::extra(14.0)).color(st::GOLD));
                let t = if app.nup.is_empty() { "mets ton fichier du jeu (.nup) dans le dossier GAME, puis ouvre Longshot pour le préparer." }
                    else { "dans Longshot, crée un profil, choisis le fichier du dossier GAME et lance la construction. La Toolbox le retrouve ensuite toute seule." };
                ui.label(RichText::new(t).font(st::text(14.0)).color(st::MUTED));
            }
            Some(v) => {
                let last_zone = v.zone.clone().or_else(|| v.prev_zone.clone());
                if standard {
                    ui.label(RichText::new("Reprendre :").font(st::extra(14.0)).color(st::GOLD));
                    let z = last_zone.map(|z| format!("{}, là où tu t'es arrêté.", super::labels::zone(&z))).unwrap_or_else(|| "lance le jeu, le tracker retrouve tout seul où tu en es.".into());
                    ui.label(RichText::new(z).font(st::text(14.0)).color(st::MUTED));
                } else {
                    let model = super::map::game_model(app, Some(v));
                    let target = super::tracker::target(app, v).cloned();
                    let near = match &target {
                        Some(t) => model.as_ref().and_then(|m| super::gamemap::distance_to(m, &t.id)).map(|d| (t.clone(), d)),
                        None => model.as_ref().and_then(|m| super::gamemap::nearest(m).map(|(p, d)| (p.row.clone(), d))),
                    };
                    let next = target.clone().or_else(|| near.as_ref().map(|n| n.0.clone())).or_else(|| super::map::next_check(v, v.zone.as_deref()).cloned());
                    ui.label(RichText::new(if target.is_some() { "Ton objectif :" } else { "Prochain check conseillé :" }).font(st::extra(14.0)).color(st::GOLD));
                    let txt = match (&next, &near) {
                        (Some(r), Some((_, d))) => format!("{}, à {} ({} m de Link).", r.name, r.zone_fr, d.round()),
                        (Some(r), None) => format!("{}, à {}.", r.name, r.zone_fr),
                        _ => v.status.clone(),
                    };
                    ui.label(RichText::new(txt).font(st::text(14.0)).color(st::MUTED));
                }
            }
            None => { ui.label(RichText::new("Choisis une partie : le tracker la suit tout seul dès que le jeu tourne.").font(st::text(14.0)).color(st::MUTED)); }
        }
    });
    if let Some(s) = super::ext::session_text(app) {
        left.add_space(20.0);
        left.label(RichText::new(s).font(st::text(13.0)).color(st::MUTED));
    }

    // « Tes parties » (left/right 72, bottom 40).
    let parties: Vec<crate::parties::Party> = app.active_library().and_then(|l| l.list().ok()).unwrap_or_default();
    let active = app.active_library().and_then(|l| l.active_id().ok().flatten());
    let cards_top = win.bottom() - 40.0 - 146.0;
    let title = ui.painter().text(egui::pos2(win.left() + 72.0, cards_top - 14.0), Align2::LEFT_BOTTOM, "Tes parties", st::title(22.0), st::TEXT);
    if win.height() >= 760.0 { ui.painter().text(egui::pos2(win.right() - 72.0, title.bottom() - 3.0), Align2::RIGHT_BOTTOM, "Clique une carte pour la choisir", st::text(13.0), st::MUTED); }
    let mut b = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_max(egui::pos2(win.left() + 72.0, cards_top), egui::pos2(win.right() - 72.0, win.bottom() - 40.0))));
    let shown: Vec<&crate::parties::Party> = {
        let mut v: Vec<&crate::parties::Party> = parties.iter().collect();
        v.sort_by_key(|p| Some(p.id()) != active);
        v.into_iter().take(4).collect()
    };
    let mut pick: Option<String> = None;
    b.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let n = shown.len().max(1) as f32;
        let w = (ui.available_width() - 150.0 - 16.0 * n) / n;
        for (i, p) in shown.iter().enumerate() {
            let is_active = Some(p.id()) == active;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 146.0), egui::Sense::click());
            let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.3);
            let appear = ((ui.input(|x| x.time) - app.page_opened_at) as f32 / 0.6 - i as f32 * 0.08).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - appear).powi(3);
            let r = rect.translate(Vec2::new(0.0, -8.0 * h + 22.0 * (1.0 - ease)));
            let pt = ui.painter();
            if h > 0.01 { pt.add(egui::Shadow { offset: [0, 18], blur: 40, spread: 0, color: st::alpha(egui::Color32::BLACK, 0.45 * h) }.as_shape(r, 22.0)); }
            let ring = if is_active { st::GOLD } else { st::LINE };
            pt.rect_filled(r, 22.0, st::alpha(st::SURFACE, 0.9 * ease));
            let (kind, logo) = super::saves::seed_logo(app, p);
            let tint = match (kind, logo) { ("Standard", _) => (0x3D, 0x2E, 0x46), ("Archipelago", _) => (0x22, 0x3D, 0x4A), (_, Some(0)) => (0x2E, 0x4A, 0x34), _ => (0x4A, 0x3A, 0x22) };
            let top = egui::Rect::from_min_size(r.min + Vec2::splat(1.0), Vec2::new(r.width() - 2.0, 73.0));
            pt.rect_filled(top, egui::CornerRadius { nw: 21, ne: 21, sw: 0, se: 0 }, st::alpha(egui::Color32::from_rgb(tint.0, tint.1, tint.2), ease));
            pt.rect_stroke(r, 22.0, egui::Stroke::new(2.0, st::alpha(ring, ease)), egui::StrokeKind::Inside);
            let g = pt.layout_no_wrap(super::saves::kind_fr(kind).to_string(), st::extra(11.0), st::alpha(egui::Color32::from_rgb(0xF7, 0xEB, 0xC8), ease));
            let chip = egui::Rect::from_min_size(egui::pos2(r.left() + 18.0, r.top() + 64.0 - g.size().y - 6.0), g.size() + Vec2::new(16.0, 6.0));
            pt.rect_filled(chip, 8.0, st::alpha(egui::Color32::BLACK, 0.35 * ease));
            pt.galley(chip.center() - g.size() / 2.0, g, st::TEXT);
            if let Some(l) = logo { st::seed_icon(ui, pt, l, egui::pos2(r.right() - 32.0, r.top() + 48.0), 30.0); }
            let prog = if is_active { progress } else { super::ext::party_progress(app, &p.id()) };
            let line = prog.map(|(d, n)| format!("{d} / {n} vérifications")).unwrap_or_else(|| "Pas encore suivie".into());
            for (y, s, f, c) in [(86.0, p.name(), st::extra(16.0), st::TEXT), (112.0, line, st::text(13.0), st::MUTED)] {
                let mut job = egui::text::LayoutJob::simple_singleline(s, f, st::alpha(c, ease));
                job.wrap = egui::text::TextWrapping::truncate_at_width(w - 36.0);
                let g = pt.layout_job(job);
                pt.galley(r.min + Vec2::new(18.0, y), g, c);
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { pick = Some(p.id()); }
        }
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(150.0, 146.0), egui::Sense::click());
        let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.3);
        let r = rect.translate(Vec2::new(0.0, -8.0 * h));
        st::dashed_rect(ui.painter(), r, 22.0, st::alpha(st::BG, 0.6), egui::Stroke::new(2.0, st::LINE.lerp_to_gamma(st::GOLD, h * 0.6)), 6.0);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, "+ Nouvelle partie", st::semi(14.0), st::MUTED.lerp_to_gamma(st::TEXT, h));
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { go = Some(Page::Saves); }
    });
    if let Some(id) = pick { super::saves::activate_party(app, &id); }
    if let Some(page) = go { app.show_page(page); }
}
