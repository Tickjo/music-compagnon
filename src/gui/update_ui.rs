//! Interface des mises à jour : bandeau « Mise à jour disponible » (toutes les pages) et section des paramètres.

use super::{GREEN, GuiApp, RED, TEXT_DIM, accent, card};
use crate::update::{CURRENT_VERSION, Status};
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText};

impl GuiApp {
    /// Bandeau en haut de la page : seulement quand une version est disponible, en cours d'installation ou installée.
    /// Chargement des pochettes de la musique locale qu'on vient d'ajouter : où il en est.
    pub(super) fn cover_banner(&mut self, ui: &mut egui::Ui) {
        let Some((done, total)) = self.mgr.covers.progress() else {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            return;
        };
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(crate::i18n::tr(&format!("Chargement des pochettes : {done} / {total}")));
        });
        ui.add_space(8.0);
    }

    pub(super) fn update_banner(&mut self, ui: &mut egui::Ui) {
        let status = self.mgr.updater.status();
        let (text, fill) = match &status {
            Status::Available(m) => (crate::i18n::tr(&format!("Mise à jour disponible : version {} (actuelle : {CURRENT_VERSION}).", m.version)), Color32::from_rgb(34, 44, 84)),
            Status::Downloading => (crate::i18n::ts("Téléchargement de la mise à jour…").to_string(), Color32::from_rgb(34, 44, 84)),
            Status::Installed(v) => (crate::i18n::tr(&format!("La version {v} est prête. Redémarre Music Compagnon pour l'installer.")), Color32::from_rgb(26, 58, 40)),
            _ => return,
        };
        let mut install = None;
        let mut restart = false;
        Frame::new().fill(fill).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(text).color(Color32::WHITE));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| match &status {
                    Status::Available(m) => {
                        if ui.button(crate::i18n::tr("Installer")).clicked() {
                            install = Some(m.clone());
                        }
                    }
                    Status::Installed(_)
                        if ui.button(crate::i18n::tr("Redémarrer maintenant")).clicked() => {
                            restart = true;
                        }
                    _ => {}
                });
            });
            if let Status::Available(m) = &status
                && !m.notes.trim().is_empty() {
                    ui.label(RichText::new(m.notes.trim()).color(TEXT_DIM).size(13.0));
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

    /// Bandeau « extension à mettre à jour » : l'extension du navigateur est plus ancienne que celle livrée avec l'application.
    pub(super) fn extension_banner(&mut self, ui: &mut egui::Ui) {
        let connected = self.mgr.hub.status().extension_version;
        let bundled = crate::extension_pack::bundled_version();
        let crate::extension_pack::ExtState::Outdated { from, auto } = crate::extension_pack::ext_state(connected.as_deref(), &bundled) else { return };
        let from_text = if from == "0.0.0" { "ancienne version".to_string() } else { from.clone() };
        let mut go = false;
        Frame::new().fill(Color32::from_rgb(34, 44, 84)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tr(&format!("L'extension du navigateur n'est pas à jour ({from_text} → {bundled})."))).color(Color32::WHITE));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(crate::i18n::tr("Mettre à jour l'extension")).clicked() {
                        go = true;
                    }
                });
            });
            ui.label(RichText::new(if auto { crate::i18n::ts("Les fichiers sont mis à jour, puis l'extension se recharge toute seule.") } else { crate::i18n::ts("Les fichiers sont mis à jour ; il restera à cliquer sur « Recharger » (↻) sur la page des extensions du navigateur.") }).color(TEXT_DIM).size(13.0));
        });
        ui.add_space(8.0);
        if go {
            self.update_extension(auto);
        }
    }

    /// Bandeau « plugin Stream Deck à mettre à jour » : le plugin connecté est plus ancien que celui livré avec l'application.
    pub(super) fn deck_banner(&mut self, ui: &mut egui::Ui) {
        let connected = self.mgr.hub.status().deck_version;
        let bundled = crate::streamdeck_pack::bundled_version();
        if !crate::streamdeck_pack::is_outdated(connected.as_deref(), &bundled) {
            return;
        }
        let from = connected.unwrap_or_default();
        let from_text = if from == "0.0.0" { "ancienne version".to_string() } else { from };
        let mut go = false;
        Frame::new().fill(Color32::from_rgb(34, 44, 84)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tr(&format!("Le plugin Stream Deck n'est pas à jour ({from_text} → {bundled})."))).color(Color32::WHITE));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(crate::i18n::tr("Mettre à jour le plugin")).clicked() {
                        go = true;
                    }
                });
            });
            ui.label(RichText::new(crate::i18n::tr("Les fichiers du plugin sont remplacés ; il faudra ensuite quitter puis rouvrir le logiciel Stream Deck (clic droit sur son icône de la zone de notification → Quitter).")).color(TEXT_DIM).size(13.0));
        });
        ui.add_space(8.0);
        if go {
            self.notice = Some(match crate::streamdeck_pack::plugins_dir().map(|p| crate::streamdeck_pack::install(&p)) {
                Some(Ok(dir)) => (crate::i18n::tr(&format!("Plugin Stream Deck mis à jour dans {}. Quitte puis rouvre le logiciel Stream Deck pour qu'il le recharge.", dir.display())), false),
                Some(Err(e)) => (crate::i18n::tr(&format!("Mise à jour du plugin impossible : {e}")), true),
                None => (crate::i18n::ts("Mise à jour automatique du plugin impossible sur ce système.").to_string(), true),
            });
        }
    }

    fn update_extension(&mut self, auto: bool) {
        use crate::extension_pack as ep;
        let s = self.mgr.settings();
        let known = ep::installed_dir(s.extension_dir.as_deref(), self.mgr.dir());
        let (dir, fresh) = match known {
            Some(d) => (d, false),
            None => match ep::export_for_user(self.mgr.dir()) {
                Ok(d) => (d, true),
                Err(e) => {
                    self.notice = Some((crate::i18n::tr(&format!("Mise à jour de l'extension impossible : {e}")), true));
                    return;
                }
            },
        };
        if !fresh && let Err(e) = ep::refresh(&dir) {
            self.notice = Some((crate::i18n::tr(&format!("Écriture des fichiers de l'extension impossible ({}) : {e}", dir.display())), true));
            return;
        }
        self.mgr.set_extension_dir(Some(dir.display().to_string()));
        self.notice = Some(if fresh {
            (crate::i18n::tr(&format!("L'ancien dossier de l'extension est introuvable : une copie à jour est dans {}. Dans la page des extensions du navigateur, retire l'ancienne puis charge ce dossier.", dir.display())), false)
        } else if auto {
            self.mgr.hub.reload_extensions();
            (crate::i18n::ts("Extension mise à jour : elle se recharge.").to_string(), false)
        } else {
            (crate::i18n::tr(&format!("Fichiers mis à jour dans {}. Ouvre la page des extensions du navigateur et clique sur « Recharger » (↻) sur Music Compagnon.", dir.display())), false)
        });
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
            ui.label(RichText::new(crate::i18n::tr("Mises à jour")).size(16.0).strong());
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::tr(&format!("Version installée : {CURRENT_VERSION}"))).color(TEXT_DIM));
                if ui.small_button(crate::i18n::tr("Notes de la version")).clicked() {
                    self.tab = super::Tab::Versions;
                }
            });
            let mut on = self.mgr.settings().check_updates;
            if ui.checkbox(&mut on, crate::i18n::tr("Rechercher automatiquement les mises à jour (au démarrage puis toutes les heures)")).changed() {
                self.mgr.set_check_updates(on);
            }
            let mut notify = self.mgr.settings().notify_updates;
            if ui.checkbox(&mut notify, crate::i18n::tr("Me prévenir par une notification Windows quand une mise à jour est disponible")).changed() {
                self.mgr.set_notify_updates(notify);
            }
            if !self.mgr.updater.configured() {
                ui.label(RichText::new(crate::i18n::tr("Les mises à jour ne sont pas configurées dans cette version (adresse ou clé de l'éditeur absente).")).color(TEXT_DIM));
                return;
            }
            ui.horizontal(|ui| {
                let busy = matches!(status, Status::Checking | Status::Downloading);
                if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Rechercher maintenant"))).clicked() {
                    self.mgr.check_update_now();
                }
                match &status {
                    Status::Checking => ui.label(RichText::new(crate::i18n::tr("Recherche…")).color(TEXT_DIM)),
                    Status::UpToDate => ui.horizontal(|ui| super::icons::label(ui, super::icons::Icon::Check, RichText::new(crate::i18n::tr("À jour")), GREEN)).response,
                    Status::Available(m) => ui.label(RichText::new(crate::i18n::tr(&format!("Version {} disponible (voir le bandeau en haut)", m.version))).color(accent())),
                    Status::Downloading => ui.label(RichText::new(crate::i18n::tr("Téléchargement…")).color(TEXT_DIM)),
                    Status::Installed(v) => ui.label(RichText::new(crate::i18n::tr(&format!("Version {v} prête : redémarrage nécessaire"))).color(GREEN)),
                    Status::Error(e) => ui.horizontal(|ui| super::icons::label(ui, super::icons::Icon::Warn, RichText::new(e.to_string()), RED)).response,
                    Status::Idle => ui.label(""),
                };
            });
            ui.label(RichText::new(crate::i18n::tr("Chaque mise à jour est signée par l'éditeur : le programme refuse tout fichier dont la signature ou l'empreinte ne correspond pas.")).size(12.5).color(TEXT_DIM));
        });
    }
}
