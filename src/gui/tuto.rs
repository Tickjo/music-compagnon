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
            Some(true) => super::icons::label(ui, super::icons::Icon::Check, RichText::new(crate::i18n::tr("fait")).strong(), GREEN),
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

/// Pages du tuto, ouvertes au choix depuis le menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TutoPage {
    Extension,
    Link,
    Mod,
    Deck,
    Discord,
    /// Installation du bot vocal Discord (application Discord, jeton, compte).
    VoiceBot,
    Help,
}

impl GuiApp {
    pub(super) fn tuto(&mut self, ui: &mut egui::Ui, view: &View) {
        title(ui, crate::i18n::ts("Tuto d'installation"));
        let Some(page) = self.tuto_page else {
            self.tuto_menu(ui, view);
            return;
        };
        if super::icons::button(ui, super::icons::Icon::Left, &crate::i18n::tr("Retour au menu"), false).clicked() {
            self.tuto_page = None;
            return;
        }
        ui.add_space(8.0);
        self.flow_banners(ui, view);
        match page {
            TutoPage::Extension => self.screen_extension(ui),
            TutoPage::Link => self.screen_link(ui, view),
            TutoPage::Mod => self.screen_mod(ui, view),
            TutoPage::Deck => self.screen_deck(ui, view),
            TutoPage::Discord => card(ui, |ui| {
                step_head(ui, "i", "Discord", Some(view.status.discord));
                line(ui, crate::i18n::ts("Lance l'application Discord sur ton PC (pas la version web), puis dans Paramètres → Confidentialité de l'activité, active « Partager mon activité détectée ». Lance une musique : ton statut se met à jour en quelques secondes."));
            }),
            TutoPage::VoiceBot => self.tuto_voice_bot(ui),
            TutoPage::Help => card(ui, |ui| {
                step_head(ui, "?", crate::i18n::ts("Ça ne marche pas ?"), None);
                line(ui, crate::i18n::ts("• « Port déjà utilisé » : une autre instance de Music Compagnon est ouverte. Ferme-la puis clique sur « Réessayer »."));
                line(ui, crate::i18n::ts("• Extension non connectée : vérifie que le jeton collé est le bon (étape 2)."));
                line(ui, crate::i18n::ts("• Pas de statut Discord : Discord de bureau ouvert ? « Discord Rich Presence » sur ON ?"));
                line(ui, crate::i18n::ts("• L'onglet « Journal » explique ce qui se passe ; tu peux en copier le contenu pour demander de l'aide."));
            }),
        }
    }

    /// Menu : une carte par étape, à ouvrir dans l'ordre que l'on veut.
    fn tuto_menu(&mut self, ui: &mut egui::Ui, view: &View) {
        dim(ui, crate::i18n::ts("Choisis l'étape que tu veux revoir. Les options (mod Minecraft, Stream Deck) sont facultatives."));
        ui.add_space(8.0);
        let entries = [
            (TutoPage::Extension, crate::i18n::ts("Installer l'extension"), crate::i18n::ts("Charger l'extension dans ton navigateur."), None),
            (TutoPage::Link, crate::i18n::ts("Connecter l'extension"), crate::i18n::ts("Relier l'extension à l'appli avec le jeton."), Some(view.status.extensions > 0)),
            (TutoPage::Discord, "Discord", crate::i18n::ts("Afficher ta musique dans ton statut Discord."), Some(view.status.discord)),
            (TutoPage::VoiceBot, crate::i18n::ts("Bot vocal Discord"), crate::i18n::ts("Créer ton bot et connecter ton compte Discord (facultatif)."), Some(self.voice_setup_done())),
            (TutoPage::Mod, crate::i18n::ts("Mod Minecraft"), crate::i18n::ts("Voir et contrôler la musique en jeu (facultatif)."), Some(self.mod_done(view))),
            (TutoPage::Deck, "Stream Deck", crate::i18n::ts("Touches de contrôle sur ton Stream Deck (facultatif)."), Some(self.deck_done(view))),
            (TutoPage::Help, crate::i18n::ts("Ça ne marche pas ?"), crate::i18n::ts("Les problèmes les plus courants."), None),
        ];
        for (page, name, desc, done) in entries {
            let resp = egui::Frame::new()
                .fill(Color32::from_white_alpha(10))
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(name).size(16.0).strong().color(Color32::WHITE));
                            ui.label(RichText::new(desc).size(13.0).color(TEXT_DIM));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match done {
                            Some(true) => super::icons::label(ui, super::icons::Icon::Check, RichText::new(crate::i18n::tr("fait")).strong(), GREEN),
                            Some(false) => {
                                ui.label(RichText::new(crate::i18n::tr("à faire")).color(TEXT_DIM));
                            }
                            None => {}
                        });
                    });
                })
                .response
                .interact(egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                self.tuto_page = Some(page);
            }
            ui.add_space(6.0);
        }
        ui.add_space(8.0);
        if ui.button(crate::i18n::tr("Relancer l'assistant de première installation")).clicked() {
            self.wiz_sub = None;
            self.mgr.update_overlay(|s| s.setup_step = 0);
        }
    }
}

impl GuiApp {
    /// Bot Discord enregistré et compte connecté : l'installation du bot vocal est terminée.
    fn voice_setup_done(&self) -> bool {
        let v = self.mgr.voice.view();
        matches!(v.bot, crate::voice::BotStatus::Ready(_)) && matches!(v.account, crate::voice::AccountStatus::In(_))
    }

    /// Installation du bot vocal : application Discord + jeton (1), compte Discord (2).
    fn tuto_voice_bot(&mut self, ui: &mut egui::Ui) {
        dim(ui, crate::i18n::ts("Le bot joue tes propres fichiers audio dans un salon vocal de ton serveur. À faire une seule fois ; ensuite tout se passe dans la page « Bot vocal Discord »."));
        ui.add_space(6.0);
        let v = self.mgr.voice.view();
        self.voice_setup_card(ui, &v);
        ui.add_space(6.0);
        self.voice_account_card(ui, &v);
        ui.add_space(6.0);
        if self.voice_setup_done() && ui.button(crate::i18n::tr("Choisir le serveur et le salon")).clicked() {
            self.tab = super::Tab::Voice;
        }
    }
}
