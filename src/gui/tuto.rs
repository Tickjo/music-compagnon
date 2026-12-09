//! Onglet « Tuto d'installation » : pas à pas, de l'extension Brave au mod Minecraft (optionnel).
//! Chaque étape affiche en direct si elle est réussie (extension connectée, Discord connecté, mod connecté).

use super::{GREEN, GuiApp, TEXT_DIM, accent, card, title};
use crate::state::View;
use eframe::egui::{self, Color32, RichText};

fn step_head(ui: &mut egui::Ui, n: &str, text: &str, done: Option<bool>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(n).size(18.0).strong().color(accent()));
        ui.label(RichText::new(text).size(17.0).strong().color(Color32::WHITE));
        match done {
            Some(true) => {
                ui.label(RichText::new(crate::i18n::tr("✔ fait")).color(GREEN).strong());
            }
            Some(false) => {
                ui.label(RichText::new(crate::i18n::tr("à faire")).color(TEXT_DIM));
            }
            None => {}
        }
    });
}

fn line(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(Color32::from_gray(215))).wrap());
}

fn dim(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(TEXT_DIM).size(13.0)).wrap());
}

impl GuiApp {
    pub(super) fn tuto(&mut self, ui: &mut egui::Ui, view: &View) {
        title(ui, crate::i18n::ts("Tuto d'installation"));
        dim(ui, crate::i18n::ts("Les mêmes écrans que l'assistant de première installation. Les options (mod Minecraft, Stream Deck) sont facultatives."));
        ui.add_space(4.0);
        if ui.button(crate::i18n::tr("Relancer l'assistant de première installation")).clicked() {
            self.wiz_sub = None;
            self.mgr.update_overlay(|s| s.setup_step = 0);
        }
        ui.add_space(8.0);
        self.flow_banners(ui, view);
        let (step, sub) = (self.tuto_step, self.tuto_sub);
        if let Some(act) = self.flow_screen(ui, view, step, sub) {
            self.apply_act(act, false);
        }
        ui.add_space(6.0);
        let (step, sub) = (self.tuto_step, self.tuto_sub);
        if let Some(act) = self.flow_nav(ui, view, step, sub) {
            self.apply_act(act, false);
        }
        ui.add_space(10.0);

        card(ui, |ui| {
            step_head(ui, "i", "Discord", Some(view.status.discord));
            line(ui, crate::i18n::ts("Lance l'application Discord sur ton PC (pas la version web), puis dans Paramètres → Confidentialité de l'activité, active « Partager mon activité détectée ». Lance une musique : ton statut se met à jour en quelques secondes."));
        });
        ui.add_space(10.0);

        card(ui, |ui| {
            step_head(ui, "?", crate::i18n::ts("Ça ne marche pas ?"), None);
            line(ui, crate::i18n::ts("• « Port déjà utilisé » : une autre instance de Music Compagnon est ouverte. Ferme-la puis clique sur « Réessayer »."));
            line(ui, crate::i18n::ts("• Extension non connectée : vérifie que le jeton collé est le bon (étape 2)."));
            line(ui, crate::i18n::ts("• Pas de statut Discord : Discord de bureau ouvert ? « Discord Rich Presence » sur ON ?"));
            line(ui, crate::i18n::ts("• L'onglet « Journal » explique ce qui se passe ; tu peux en copier le contenu pour demander de l'aide."));
        });
    }
}
