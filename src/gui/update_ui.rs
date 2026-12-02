//! Interface des mises à jour : bandeau « Mise à jour disponible » (toutes les pages) et section des paramètres.

use super::{GREEN, GuiApp, RED, TEXT_DIM, accent, card};
use crate::update::{CURRENT_VERSION, Status};
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText};

impl GuiApp {
    /// Bandeau en haut de la page : seulement quand une version est disponible, en cours d'installation ou installée.
    pub(super) fn update_banner(&mut self, ui: &mut egui::Ui) {
        let status = self.mgr.updater.status();
        let (text, fill) = match &status {
            Status::Available(m) => (format!("Mise à jour disponible : version {} (actuelle : {CURRENT_VERSION}).", m.version), Color32::from_rgb(34, 44, 84)),
            Status::Downloading => ("Téléchargement de la mise à jour…".to_string(), Color32::from_rgb(34, 44, 84)),
            Status::Installed(v) => (format!("La version {v} est installée. Redémarre Music Compagnon pour l'utiliser."), Color32::from_rgb(26, 58, 40)),
            _ => return,
        };
        let mut install = None;
        let mut restart = false;
        Frame::new().fill(fill).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(text).color(Color32::WHITE));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| match &status {
                    Status::Available(m) => {
                        if ui.button("Installer").clicked() {
                            install = Some(m.clone());
                        }
                    }
                    Status::Installed(_) => {
                        if ui.button("Redémarrer maintenant").clicked() {
                            restart = true;
                        }
                    }
                    _ => {}
                });
            });
            if let Status::Available(m) = &status {
                if !m.notes.trim().is_empty() {
                    ui.label(RichText::new(m.notes.trim()).color(TEXT_DIM).size(13.0));
                }
            }
        });
        ui.add_space(8.0);
        if let Some(m) = install {
            self.mgr.install_update(m);
        }
        if restart {
            self.restart_after_update(ui.ctx());
        }
    }

    /// Lance la nouvelle version (qui attend la fin de celle-ci) puis quitte proprement.
    fn restart_after_update(&mut self, ctx: &egui::Context) {
        match self.mgr.updater.relaunch() {
            Ok(()) => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => self.notice = Some((e, true)),
        }
    }

    pub(super) fn update_settings(&mut self, ui: &mut egui::Ui) {
        let status = self.mgr.updater.status();
        card(ui, |ui| {
            ui.label(RichText::new("Mises à jour").size(16.0).strong());
            ui.label(RichText::new(format!("Version installée : {CURRENT_VERSION}")).color(TEXT_DIM));
            let mut on = self.mgr.settings().check_updates;
            if ui.checkbox(&mut on, "Rechercher automatiquement les mises à jour (au démarrage puis toutes les 6 h)").changed() {
                self.mgr.set_check_updates(on);
            }
            if !self.mgr.updater.configured() {
                ui.label(RichText::new("Les mises à jour ne sont pas configurées dans cette version (adresse ou clé de l'éditeur absente).").color(TEXT_DIM));
                return;
            }
            ui.horizontal(|ui| {
                let busy = matches!(status, Status::Checking | Status::Downloading);
                if ui.add_enabled(!busy, egui::Button::new("Rechercher maintenant")).clicked() {
                    self.mgr.check_update_now();
                }
                match &status {
                    Status::Checking => ui.label(RichText::new("Recherche…").color(TEXT_DIM)),
                    Status::UpToDate => ui.label(RichText::new("✔ À jour").color(GREEN)),
                    Status::Available(m) => ui.label(RichText::new(format!("Version {} disponible (voir le bandeau en haut)", m.version)).color(accent())),
                    Status::Downloading => ui.label(RichText::new("Téléchargement…").color(TEXT_DIM)),
                    Status::Installed(v) => ui.label(RichText::new(format!("Version {v} installée : redémarrage nécessaire")).color(GREEN)),
                    Status::Error(e) => ui.label(RichText::new(format!("⚠ {e}")).color(RED)),
                    Status::Idle => ui.label(""),
                };
            });
            ui.label(RichText::new("Chaque mise à jour est signée par l'éditeur : le programme refuse tout fichier dont la signature ou l'empreinte ne correspond pas.").size(12.5).color(TEXT_DIM));
        });
    }
}
