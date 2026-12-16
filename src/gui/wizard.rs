//! Assistant de première installation (plein écran) et onglet « Tuto d'installation » : mêmes écrans.
//!   Écran 1 : installer l'extension dans le navigateur   Écran 2 : la relier à Music Compagnon
//!   Écran 3 : options facultatives (mod Minecraft, Stream Deck) → écrans 4 (mod) et 4 bis (Stream Deck), puis retour à l'écran 3
//!   Écran 5 : terminé.
//! L'écran atteint est enregistré (`setup_step`) : fermer l'application ne fait pas tout recommencer. Les écrans 4 et 4 bis sont des
//! sous-écrans de l'écran 3 (non enregistrés).

use super::{GREEN, GREY, GuiApp, RED, TEXT_DIM, accent, card, dot};
use crate::config::SETUP_DONE;
use crate::extension_pack;
use crate::state::View;
use eframe::egui::{self, Align, Color32, Layout, RichText, Vec2};

/// Écrans enregistrés : 0 extension, 1 connexion, 2 options facultatives, 3 terminé (`SETUP_DONE` = assistant fini).
pub const SCREEN_EXTENSION: u8 = 0;
pub const SCREEN_LINK: u8 = 1;
pub const SCREEN_OPTIONS: u8 = 2;
pub const SCREEN_END: u8 = 3;
pub const LAST_STEP: u8 = SCREEN_END;

/// Sous-écrans de l'écran des options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sub {
    Mod,
    Deck,
}

/// Ce qu'un clic demande à l'assistant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Goto(u8),
    Sub(Option<Sub>),
    Finish,
}

/// Captures d'écran du tuto (intégrées au programme).
pub struct TutoImages {
    pub mode_dev: egui::TextureHandle,
    pub charger: egui::TextureHandle,
    pub popup: egui::TextureHandle,
}

impl TutoImages {
    pub fn load(ctx: &egui::Context) -> Self {
        let tex = |name: &str, bytes: &[u8]| {
            let img = image::load_from_memory(bytes).expect("capture intégrée").to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR)
        };
        Self {
            mode_dev: tex("tuto-mode-dev", include_bytes!("../../assets/tuto/mode_dev.png")),
            charger: tex("tuto-charger", include_bytes!("../../assets/tuto/charger.png")),
            popup: tex("tuto-popup", include_bytes!("../../assets/tuto/popup.png")),
        }
    }
}

/// État d'une pastille de l'en-tête : 0 à venir, 1 en cours, 2 terminée.
fn pill_state(i: u8, step: u8) -> u8 {
    if i < step {
        2
    } else if i == step {
        1
    } else {
        0
    }
}

fn pill(ui: &mut egui::Ui, n: usize, label: &str, state: u8) {
    let (txt, col) = match state {
        2 => (String::new(), GREEN),
        1 => ((n + 1).to_string(), accent()),
        _ => ((n + 1).to_string(), GREY),
    };
    ui.horizontal(|ui| {
        if state == 2 {
            super::icons::show(ui, super::icons::Icon::Check, 18.0, col);
        } else {
            ui.label(RichText::new(txt).size(18.0).strong().color(col));
        }
        ui.label(RichText::new(label).size(15.0).color(if state == 1 { Color32::WHITE } else { TEXT_DIM }));
    });
}

fn line(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(Color32::from_gray(215))).wrap());
}

fn dim(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(TEXT_DIM).size(13.0)).wrap());
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(19.0).strong().color(Color32::WHITE));
}

fn status_row(ui: &mut egui::Ui, ok: bool, yes: &str, no: &str) {
    ui.horizontal(|ui| {
        dot(ui, if ok { GREEN } else { GREY });
        ui.label(RichText::new(if ok { yes } else { no }).strong().color(if ok { GREEN } else { TEXT_DIM }));
    });
}

fn screenshot(ui: &mut egui::Ui, tex: &egui::TextureHandle, max_w: f32) {
    let sz = tex.size_vec2();
    let w = sz.x.min(max_w);
    ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(w, w * sz.y / sz.x)).corner_radius(6.0));
}

impl GuiApp {
    fn set_setup_step(&mut self, n: u8) {
        self.mgr.update_overlay(|s| s.setup_step = n);
    }

    pub(super) fn mod_done(&self, view: &View) -> bool {
        view.status.mods > 0 || self.wiz_mod_dl
    }

    pub(super) fn deck_done(&self, view: &View) -> bool {
        view.status.decks > 0 || crate::streamdeck_pack::plugins_dir().is_some_and(|p| crate::streamdeck_pack::is_installed(&p))
    }

    /// Applique ce que demande un clic de l'assistant de première installation (l'écran est enregistré).
    pub(super) fn apply_act(&mut self, act: Act) {
        match act {
            Act::Goto(n) => {
                self.wiz_sub = None;
                self.set_setup_step(n.min(LAST_STEP));
            }
            Act::Sub(sub) => self.wiz_sub = sub,
            Act::Finish => {
                self.set_setup_step(SETUP_DONE);
                self.wiz_sub = None;
                self.tab = super::Tab::Dashboard;
            }
        }
    }

    pub(super) fn wizard(&mut self, ui: &mut egui::Ui, view: &View) {
        let step = self.mgr.settings().setup_step.min(LAST_STEP);

        ui.horizontal(|ui| {
            ui.add(egui::Image::new(&self.logo).fit_to_exact_size(Vec2::splat(54.0)));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(crate::i18n::tr("Bienvenue dans Music Compagnon")).size(26.0).strong().color(Color32::WHITE));
                ui.label(RichText::new(crate::i18n::tr("Configuration de départ.")).color(TEXT_DIM));
            });
        });
        if step == SCREEN_EXTENSION {
            ui.add_space(8.0);
            self.language_picker(ui);
        }
        ui.add_space(12.0);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, label) in [crate::i18n::ts("Installer l'extension"), crate::i18n::ts("Connecter l'extension"), crate::i18n::ts("Options facultatives"), crate::i18n::ts("Terminé")].iter().enumerate() {
                    pill(ui, i, label, pill_state(i as u8, step));
                    ui.add_space(18.0);
                }
            });
        });
        ui.add_space(10.0);
        self.flow_banners(ui, view);
        let sub = self.wiz_sub;
        if let Some(act) = self.flow_screen(ui, view, step, sub) {
            self.apply_act(act);
        }
    }

    /// Avertissements communs (pont réseau en erreur, services arrêtés).
    pub(super) fn flow_banners(&mut self, ui: &mut egui::Ui, view: &View) {
        if let Some(err) = &view.bridge_error {
            super::icons::label(ui, super::icons::Icon::Warn, RichText::new(err.to_string()), RED);
            if ui.button(crate::i18n::tr("Réessayer")).clicked() {
                self.mgr.reapply();
            }
            ui.add_space(6.0);
        }
        if !view.flags.running {
            card(ui, |ui| {
                ui.label(RichText::new(crate::i18n::tr("Les services sont arrêtés : l'extension ne pourra pas se connecter.")).color(RED));
                if ui.button(crate::i18n::tr("Démarrer les services")).clicked() {
                    self.mgr.set_running(true);
                }
            });
            ui.add_space(8.0);
        }
    }

    /// Boutons du bas de l'assistant (toujours visibles, même si la fenêtre est petite).
    pub(super) fn wizard_nav(&mut self, ui: &mut egui::Ui, view: &View) {
        let step = self.mgr.settings().setup_step.min(LAST_STEP);
        let sub = self.wiz_sub;
        if let Some(act) = self.flow_nav(ui, view, step, sub) {
            self.apply_act(act);
        }
    }

    /// Boutons « Précédent / Suivant » d'un écran.
    pub(super) fn flow_nav(&mut self, ui: &mut egui::Ui, view: &View, step: u8, sub: Option<Sub>) -> Option<Act> {
        let mut act = None;
        let primary = |t: &str| egui::Button::new(RichText::new(t).strong().color(Color32::WHITE)).fill(accent().gamma_multiply(0.8)).min_size(Vec2::new(150.0, 36.0));
        let next = |ui: &egui::Ui| {
            egui::Button::new((RichText::new(crate::i18n::tr("Suivant")).strong().color(Color32::WHITE), super::icons::image(ui.ctx(), super::icons::Icon::Right, 15.0, Color32::WHITE)))
                .fill(accent().gamma_multiply(0.8))
                .min_size(Vec2::new(150.0, 36.0))
        };
        let any = self.mod_done(view) || self.deck_done(view);
        ui.horizontal(|ui| match (step, sub) {
            (SCREEN_OPTIONS, Some(_)) => {
                if super::icons::button(ui, super::icons::Icon::Left, &crate::i18n::tr("Retour"), false).clicked() {
                    act = Some(Act::Sub(None));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary(crate::i18n::ts("Terminé"))).clicked() {
                        act = Some(Act::Sub(None));
                    }
                });
            }
            _ => {
                if step > SCREEN_EXTENSION && super::icons::button(ui, super::icons::Icon::Left, &crate::i18n::tr("Précédent"), false).clicked() {
                    act = Some(Act::Goto(step - 1));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| match step {
                    SCREEN_EXTENSION | SCREEN_LINK => {
                        if ui.add(next(ui)).clicked() {
                            act = Some(Act::Goto(step + 1));
                        }
                    }
                    SCREEN_OPTIONS => {
                        // « Ignorer » : le setup est terminé, les options restent activables plus tard
                        if ui.add(if any { next(ui) } else { primary(crate::i18n::ts("Ignorer")) }).clicked() {
                            act = Some(Act::Goto(SCREEN_END));
                        }
                        ui.label(RichText::new(crate::i18n::tr("activable plus tard")).color(TEXT_DIM).size(13.0));
                    }
                    _ => {
                        if ui.add(primary(crate::i18n::ts("Terminer"))).clicked() {
                            act = Some(Act::Finish);
                        }
                    }
                });
            }
        });
        act
    }

    /// Contenu d'un écran.
    pub(super) fn flow_screen(&mut self, ui: &mut egui::Ui, view: &View, step: u8, sub: Option<Sub>) -> Option<Act> {
        match (step, sub) {
            (SCREEN_EXTENSION, _) => {
                self.screen_extension(ui);
                None
            }
            (SCREEN_LINK, _) => {
                self.screen_link(ui, view);
                None
            }
            (SCREEN_OPTIONS, Some(Sub::Mod)) => {
                self.screen_mod(ui, view);
                None
            }
            (SCREEN_OPTIONS, Some(Sub::Deck)) => {
                self.screen_deck(ui, view);
                None
            }
            (SCREEN_OPTIONS, None) => self.screen_options(ui, view),
            _ => {
                card(ui, |ui| {
                    heading(ui, crate::i18n::ts("Terminé"));
                    ui.add_space(6.0);
                    ui.label(RichText::new(crate::i18n::tr("Setup terminé, vous pouvez maintenant profiter de Music Compagnon :)")).size(17.0).color(GREEN));
                });
                None
            }
        }
    }

    pub(super) fn screen_extension(&mut self, ui: &mut egui::Ui) {
        let planned = extension_pack::planned_extension_dir(self.mgr.dir());
        let shown = self.wiz_ext_path.clone().unwrap_or(planned);
        card(ui, |ui| {
            heading(ui, crate::i18n::ts("Installer l'extension dans le navigateur"));
            ui.add_space(6.0);
            line(ui, crate::i18n::ts("a) Clique sur « Télécharger l'extension »"));
            if ui.button(crate::i18n::tr("Télécharger l'extension")).clicked() {
                self.notice = Some(match extension_pack::export_for_user(self.mgr.dir()) {
                    Ok(p) => {
                        let _ = extension_pack::open_folder(&p);
                        self.wiz_ext_path = Some(p.clone());
                        self.mgr.set_extension_dir(Some(p.display().to_string()));
                        (crate::i18n::tr(&format!("Extension téléchargée dans : {}", p.display())), false)
                    }
                    Err(e) => (crate::i18n::tr(&format!("Impossible de télécharger l'extension : {e}")), true),
                });
            }
            if self.wiz_ext_path.is_some() {
                status_row(ui, true, crate::i18n::ts("Extension téléchargée"), "");
            }
            ui.add_space(8.0);
            line(ui, crate::i18n::ts("b) Ouvre ton navigateur et entre l'url [navigateur]://extensions pour ajouter l'extension"));
            ui.horizontal_wrapped(|ui| {
                for url in ["brave://extensions", "chrome://extensions", "edge://extensions", "opera://extensions"] {
                    ui.label(RichText::new(url).monospace().color(accent()));
                    if ui.small_button(crate::i18n::tr("Copier")).clicked() {
                        ui.ctx().copy_text(url.to_string());
                    }
                    ui.add_space(10.0);
                }
            });
            ui.add_space(8.0);
            line(ui, crate::i18n::ts("c) Active le « mode développeur » en haut à droite"));
            screenshot(ui, &self.tuto_imgs.mode_dev, 260.0);
            ui.add_space(8.0);
            line(ui, crate::i18n::ts("d) Clique sur « Charger l'extension non empaquetée » puis sélectionne le dossier de l'extension"));
            screenshot(ui, &self.tuto_imgs.charger, 520.0);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tr("Il est par défaut dans :")).color(Color32::from_gray(215)));
                ui.label(RichText::new(shown.display().to_string()).monospace().color(accent()));
                if ui.small_button(crate::i18n::tr("Copier")).clicked() {
                    ui.ctx().copy_text(shown.display().to_string());
                }
            });
            ui.add_space(10.0);
            dim(ui, crate::i18n::ts("Clique sur « Suivant » lorsque toutes ces étapes sont faites et que l'extension est bien présente dans le navigateur."));
        });
    }

    pub(super) fn screen_link(&mut self, ui: &mut egui::Ui, view: &View) {
        card(ui, |ui| {
            heading(ui, crate::i18n::ts("Connecter l'extension à Music Compagnon"));
            ui.add_space(6.0);
            line(ui, crate::i18n::ts("a) Copie ton jeton (ne le partage à personne)"));
            if ui.button(crate::i18n::tr("Copier mon jeton")).clicked() {
                ui.ctx().copy_text(self.mgr.bridge_cfg().token);
                self.notice = Some((crate::i18n::ts("Jeton copié. Colle-le dans l'extension (étape b).").to_string(), false));
            }
            ui.add_space(8.0);
            line(ui, crate::i18n::ts("b) Dans ton navigateur, clique sur l'icône de l'extension puis colle le jeton dans le champ « Jeton Music Compagnon », puis « Enregistrer ». Le port par défaut convient."));
            screenshot(ui, &self.tuto_imgs.popup, 356.0);
            ui.add_space(8.0);
            status_row(ui, view.status.extensions > 0, crate::i18n::ts("Bridge : connecté"), crate::i18n::ts("Bridge : en attente de l'extension…"));
            ui.add_space(6.0);
            dim(ui, crate::i18n::ts("Si le bridge est bien marqué comme connecté, clique sur « Suivant »."));
        });
    }

    /// Écran 3 : deux cases au milieu de l'écran ; celle qui est faite passe au vert.
    fn screen_options(&mut self, ui: &mut egui::Ui, view: &View) -> Option<Act> {
        let mut act = None;
        let opts = [
            (Sub::Mod, crate::i18n::ts("Mod Minecraft"), crate::i18n::ts("Le mod affiche la musique en jeu et permet de la contrôler. Minecraft Java 1.21.11 avec Fabric."), self.mod_done(view)),
            (
                Sub::Deck,
                "Stream Deck",
                crate::i18n::ts("Un plugin Stream Deck qui ajoute des touches lecture/pause, suivant, précédent, volume, options… Il demande un Stream Deck et le logiciel Elgato Stream Deck 6.4 ou plus sur Windows."),
                self.deck_done(view),
            ),
        ];
        ui.add_space(4.0);
        heading(ui, crate::i18n::ts("Options facultatives"));
        ui.add_space(8.0);
        ui.columns(2, |cols| {
            for (i, (sub, name, text, done)) in opts.iter().enumerate() {
                let stroke = if *done { GREEN } else { accent().gamma_multiply(0.6) };
                let r = egui::Frame::new()
                    .fill(Color32::from_black_alpha(70))
                    .stroke(egui::Stroke::new(if *done { 2.0 } else { 1.0 }, stroke))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(16))
                    .show(&mut cols[i], |ui| {
                        ui.set_min_height(170.0);
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            if *done {
                                super::icons::show(ui, super::icons::Icon::Check, 19.0, GREEN);
                            }
                            ui.label(RichText::new(*name).size(19.0).strong().color(if *done { GREEN } else { Color32::WHITE }));
                        });
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(RichText::new(*text).color(Color32::from_gray(215))).wrap());
                    })
                    .response
                    .interact(egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if r.clicked() {
                    act = Some(Act::Sub(Some(*sub)));
                }
            }
        });
        ui.add_space(10.0);
        dim(ui, crate::i18n::ts("Clique sur une option pour l'installer, ou sur « Ignorer » : tu pourras les activer plus tard."));
        act
    }

    pub(super) fn screen_mod(&mut self, ui: &mut egui::Ui, view: &View) {
        card(ui, |ui| {
            heading(ui, crate::i18n::ts("Mod Minecraft (facultatif)"));
            ui.add_space(4.0);
            line(ui, crate::i18n::ts("Le mod affiche la musique en jeu et permet de la contrôler. Minecraft Java 1.21.11 avec Fabric."));
            ui.add_space(8.0);
            line(ui, crate::i18n::ts("a) Télécharger le mod"));
            if ui.button(crate::i18n::tr("Télécharger le mod")).clicked() {
                self.notice = Some(match extension_pack::export_mod_for_user(self.mgr.dir()) {
                    Ok(p) => {
                        if let Some(d) = p.parent() {
                            let _ = extension_pack::open_folder(d);
                        }
                        self.wiz_mod_dl = true;
                        (crate::i18n::tr(&format!("Mod téléchargé : {}", p.display())), false)
                    }
                    Err(e) => (crate::i18n::tr(&format!("Impossible de télécharger le mod : {e}")), true),
                });
            }
            ui.add_space(8.0);
            line(ui, crate::i18n::ts("b) Installer le mod sur Minecraft 1.21.11 Fabric. Le mod trouve tout seul le jeton, rien à configurer."));
            ui.add_space(6.0);
            if view.status.mods > 0 {
                status_row(ui, true, crate::i18n::ts("Mod connecté"), "");
            } else if self.wiz_mod_dl {
                status_row(ui, true, crate::i18n::ts("Mod téléchargé"), "");
            }
        });
    }

    pub(super) fn screen_deck(&mut self, ui: &mut egui::Ui, view: &View) {
        card(ui, |ui| {
            heading(ui, crate::i18n::ts("Stream Deck (facultatif)"));
            ui.add_space(4.0);
            line(ui, crate::i18n::ts("Un plugin Stream Deck qui ajoute des touches lecture/pause, suivant, précédent, volume, options… Il demande un Stream Deck et le logiciel Elgato Stream Deck 6.4 ou plus sur Windows."));
            ui.add_space(8.0);
            line(ui, crate::i18n::ts("a) Installer le plugin dans Stream Deck automatiquement"));
            if ui.button(crate::i18n::tr("Installer le plugin dans Stream Deck automatiquement")).clicked() {
                self.notice = Some(self.install_deck_plugin());
            }
            ui.add_space(8.0);
            line(ui, crate::i18n::ts("b) Redémarrer le logiciel Elgato Stream Deck. Le plugin devrait être installé et il trouve tout seul le port et le jeton, rien à configurer."));
            ui.add_space(6.0);
            let copied = crate::streamdeck_pack::plugins_dir().is_some_and(|p| crate::streamdeck_pack::is_installed(&p));
            if view.status.decks > 0 {
                status_row(ui, true, crate::i18n::ts("Plugin Stream Deck connecté"), "");
            } else if copied {
                status_row(ui, true, crate::i18n::ts("Plugin installé : redémarre le logiciel Stream Deck"), "");
            }
        });
    }

    /// Copie le plugin dans le dossier des plugins du logiciel Stream Deck ; renvoie le message à afficher (texte, erreur ?).
    pub(super) fn install_deck_plugin(&self) -> (String, bool) {
        use crate::streamdeck_pack as pack;
        let Some(plugins) = pack::plugins_dir() else {
            return (crate::i18n::ts("Le plugin Stream Deck s'installe uniquement sous Windows.").into(), true);
        };
        if !pack::software_found(&plugins) {
            return (crate::i18n::ts("Logiciel Stream Deck introuvable (dossier %APPDATA%\\Elgato\\StreamDeck absent). Installe-le puis lance-le une fois, et réessaie.").into(), true);
        }
        match pack::install(&plugins) {
            Ok(dir) => (crate::i18n::tr(&format!("Plugin installé dans {}. Quitte puis relance le logiciel Stream Deck pour le voir.", dir.display())), false),
            Err(e) => (crate::i18n::tr(&format!("Installation impossible : {e} (le logiciel Stream Deck est-il fermé ?)")), true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_are_consistent_with_the_saved_setup_step() {
        // l'écran « terminé » est le dernier écran enregistré ; l'assistant fini vient après (valeur déjà écrite par les anciennes versions)
        #[allow(clippy::assertions_on_constants)]
        {
            assert!(LAST_STEP < SETUP_DONE);
        }
        assert_eq!((SCREEN_EXTENSION, SCREEN_LINK, SCREEN_OPTIONS, SCREEN_END), (0, 1, 2, 3));
        assert_eq!((pill_state(0, 1), pill_state(1, 1), pill_state(2, 1)), (2, 1, 0));
        assert_eq!(pill_state(3, 3), 1);
    }
}
