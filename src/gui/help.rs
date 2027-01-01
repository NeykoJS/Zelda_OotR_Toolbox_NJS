//! Aide: three guides and the frequent questions.
use crate::i18n;
use super::app::{App, Page};
use super::style as st;
use egui::{RichText, Vec2};

const GUIDES: [(&str, &str, &str, Page); 3] = [
    ("Débuter", "Ta première seed", "Créer, lancer, suivre sa partie", Page::NewSeed),
    ("Archipelago", "Jouer avec des amis", "Héberger ou rejoindre un multimonde", Page::Archipelago),
    ("Tracker", "Lire la carte", "Couleurs, zones et suivi auto", Page::Tracker),
];

const FAQ: [(&str, &str); 6] = [
    ("Le jeu ne démarre pas après avoir choisi une partie", "Ferme complètement Longshot puis relance depuis la Toolbox : elle installe la bonne seed et les bons mods juste avant le lancement. Avec de nouveaux mods, le premier lancement prend un peu plus de temps."),
    ("Mes objets Archipelago n'arrivent pas", "Vérifie que la Toolbox est connectée (page Archipelago) et qu'une sauvegarde de cette partie est chargée. Les objets reçus hors ligne arrivent à la reconnexion. Un objet que le jeu n'a pas pris est réessayé tout seul chaque minute."),
    ("Je suis bloqué en plein Archipelago", "Le tracker montre l'objet qui te manque (« Ce qui te bloque »). Dans l'onglet Indices de la page Archipelago, demande un indice sur cet objet pour savoir chez qui il est. Tout ce que tu trouves part chez les autres en temps réel."),
    ("Où sont rangées mes sauvegardes ?", "Chaque partie garde ses sauvegardes dans le dossier Parties de la Toolbox. Changer de partie ne perd jamais rien."),
    ("Une Skulltula n'apparaît pas", "Certaines ne sortent que la nuit : elles portent l'étiquette ☾ dans le tracker. Joue le Chant du soleil, ou active « Skulltulas de nuit présentes aussi le jour » en créant ta seed."),
    ("La carte ne suit pas Link", "Le suivi auto lit la mémoire du jeu : lance le jeu depuis la Toolbox et charge une sauvegarde. Sur l'écran titre, rien n'est encore lisible. Si un check fait ne se coche pas tout seul, clique le point à sa gauche."),
];

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    st::head(ui, tr!("Aide", "Help"), tr!("On t'explique tout", "Everything explained"), "");
    ui.add_space(20.0);
    let w = (ui.available_width() - 32.0) / 3.0;
    let mut go = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        for (k, t, d, page) in GUIDES {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 114.0), egui::Sense::click());
            let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.25);
            let r = rect.translate(Vec2::new(0.0, -8.0 * h));
            let p = ui.painter();
            p.add(st::shadow().as_shape(r, 24.0));
            p.rect(r, 24.0, st::alpha(st::SURFACE, 0.9), egui::Stroke::new(1.0, st::LINE), egui::StrokeKind::Inside);
            p.text(r.min + Vec2::new(21.0, 21.0), egui::Align2::LEFT_TOP, i18n::t(k), st::extra(12.0), st::GOLD);
            p.text(r.min + Vec2::new(21.0, 43.5), egui::Align2::LEFT_TOP, i18n::t(t), st::title(20.0), st::TEXT);
            p.text(r.min + Vec2::new(21.0, 75.0), egui::Align2::LEFT_TOP, i18n::t(d), st::text(13.0), st::MUTED);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { go = Some(page); }
        }
    });
    ui.add_space(20.0);
    st::panel().inner_margin(egui::Margin::symmetric(24, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for (i, (q, a)) in FAQ.iter().enumerate() {
            let open = app.faq_open == Some(i);
            ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top() + 0.5, egui::Stroke::new(1.0, st::LINE));
            ui.add_space(1.0);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), egui::Sense::click());
            ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, i18n::t(q), st::extra(16.0), if resp.hovered() { st::GOLD_LIGHT } else { st::TEXT });
            let rot = ui.ctx().animate_bool_with_time(resp.id, open, 0.3);
            let c = egui::pos2(rect.right() - 7.0, rect.center().y);
            for base in [0.0f32, std::f32::consts::FRAC_PI_2] {
                let d = Vec2::angled(base + rot * std::f32::consts::FRAC_PI_4) * 5.0;
                ui.painter().line_segment([c - d, c + d], egui::Stroke::new(2.0, st::GOLD));
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { app.faq_open = if open { None } else { Some(i) }; }
            if open {
                ui.add(egui::Label::new(RichText::new(i18n::t(a)).font(st::text(14.0)).line_height(Some(22.4)).color(st::MUTED)).wrap());
                ui.add_space(14.0);
            }
        }
    });
    if let Some(p) = go { app.show_page(p); }
}
