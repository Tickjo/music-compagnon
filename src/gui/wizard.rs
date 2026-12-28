//! Assistant de première installation (plein écran) et onglet « Tuto d'installation » : mêmes écrans.
//!   0 : mes plateformes et mon navigateur      1 : installer l'extension      2 : la relier à Music Compagnon
//!   3 : Spotify appli                          4 : options facultatives (mod Minecraft, Stream Deck, sous-écrans)      5 : terminé
//! Les écrans 1 et 2 apparaissent sauf avec les fichiers locaux seuls (« Spotify appli » demande aussi l'extension), le 3 que si
//! « Spotify appli » est coché.
//! L'écran atteint est enregistré (`setup_step`) : fermer l'application ne fait pas tout recommencer.

use super::{GREEN, GREY, GuiApp, ORANGE, RED, TEXT_DIM, accent, card, dot};
use crate::config::{BROWSERS, Choice, SETUP_DONE, Settings};
use crate::extension_pack;
use crate::state::View;
use eframe::egui::{self, Align, Color32, Layout, RichText, Vec2};

/// Écrans enregistrés (`SETUP_DONE` = assistant fini).
pub const SCREEN_CHOICES: u8 = 0;
pub const SCREEN_EXTENSION: u8 = 1;
pub const SCREEN_LINK: u8 = 2;
pub const SCREEN_SPOTIFY: u8 = 3;
pub const SCREEN_OPTIONS: u8 = 4;
pub const SCREEN_END: u8 = 5;
pub const LAST_STEP: u8 = SCREEN_END;

/// Les écrans qui concernent ces choix, dans l'ordre.
pub fn screens(extension: bool, spotify_app: bool) -> Vec<u8> {
    let mut v = vec![SCREEN_CHOICES];
    if extension {
        v.extend([SCREEN_EXTENSION, SCREEN_LINK]);
    }
    if spotify_app {
        v.push(SCREEN_SPOTIFY);
    }
    v.extend([SCREEN_OPTIONS, SCREEN_END]);
    v
}

/// L'installation demande l'extension pour toute plateforme en ligne, « Spotify appli » comprise.
fn installs_extension(c: Choice) -> bool {
    c != Choice::Local
}

fn screens_for(s: &Settings) -> Vec<u8> {
    screens(Choice::ALL.into_iter().any(|c| installs_extension(c) && c.is_on(s)), Choice::SpotifyApp.is_on(s))
}

/// Ce qui est coché au premier écran avant « Suivant ».
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choices {
    pub platforms: Vec<Choice>,
    pub browser: String,
}

impl Choices {
    /// Première installation : rien n'est coché d'avance. Assistant relancé : ce qui est réglé.
    fn from_settings(s: &Settings) -> Choices {
        let platforms = if s.browser.is_empty() { Vec::new() } else { Choice::ALL.into_iter().filter(|c| c.is_on(s)).collect() };
        Choices { platforms, browser: s.browser.clone() }
    }

    pub fn needs_browser(&self) -> bool {
        self.platforms.iter().any(|c| installs_extension(*c))
    }

    pub fn complete(&self) -> bool {
        !self.platforms.is_empty() && (!self.needs_browser() || !self.browser.is_empty())
    }

    /// Coche / décoche ; une seule des deux versions de Spotify à la fois.
    pub fn toggle(&mut self, c: Choice) {
        if let Some(i) = self.platforms.iter().position(|x| *x == c) {
            self.platforms.remove(i);
        } else {
            if matches!(c, Choice::SpotifyWeb | Choice::SpotifyApp) {
                self.platforms.retain(|x| x.platform() != c.platform());
            }
            self.platforms.push(c);
        }
    }
}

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
            ui.label(RichText::new(txt).font(super::kit::bold(18.0)).strong().color(col));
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
    ui.label(RichText::new(text).font(super::kit::bold(19.0)).color(Color32::WHITE));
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
                // quitter le premier écran en avant : les choix sont appliqués
                if n > SCREEN_CHOICES && self.mgr.settings().setup_step == SCREEN_CHOICES {
                    self.apply_choices();
                }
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

    fn apply_choices(&mut self) {
        let Some(c) = self.wiz_choices.take().filter(Choices::complete) else { return };
        // cocher d'abord, décocher ensuite : il reste toujours une plateforme active
        for p in &c.platforms {
            self.mgr.set_choice(*p, true);
        }
        for p in Choice::ALL.into_iter().filter(|p| !c.platforms.contains(p)) {
            self.mgr.set_choice(p, false);
        }
        self.mgr.update_overlay(|s| s.browser = c.browser.clone());
    }

    pub(super) fn wizard(&mut self, ui: &mut egui::Ui, view: &View) {
        let step = self.mgr.settings().setup_step.min(LAST_STEP);

        ui.horizontal(|ui| {
            ui.add(egui::Image::new(&self.logo).fit_to_exact_size(Vec2::splat(54.0)));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(crate::i18n::tr("Bienvenue dans Music Compagnon")).font(super::kit::bold(26.0)).color(Color32::WHITE));
                ui.label(RichText::new(crate::i18n::tr("Configuration de départ.")).color(TEXT_DIM));
            });
        });
        if step == SCREEN_CHOICES {
            ui.add_space(8.0);
            self.language_picker(ui);
        }
        ui.add_space(12.0);
        card(ui, |ui| {
            // au premier écran, les étapes suivent ce qui vient d'être coché
            let list = match &self.wiz_choices {
                Some(c) if step == SCREEN_CHOICES && !c.platforms.is_empty() => screens(c.needs_browser(), c.platforms.contains(&Choice::SpotifyApp)),
                _ => screens_for(&self.mgr.settings()),
            };
            ui.horizontal_wrapped(|ui| {
                for (i, screen) in list.into_iter().enumerate() {
                    let label = match screen {
                        SCREEN_CHOICES => crate::i18n::ts("Mes choix"),
                        SCREEN_EXTENSION => crate::i18n::ts("Installer l'extension"),
                        SCREEN_LINK => crate::i18n::ts("Connecter l'extension"),
                        SCREEN_SPOTIFY => crate::i18n::ts("Spotify appli"),
                        SCREEN_OPTIONS => crate::i18n::ts("Options facultatives"),
                        _ => crate::i18n::ts("Terminé"),
                    };
                    pill(ui, i, label, pill_state(screen, step));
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
        let list = screens_for(&self.mgr.settings());
        let previous = list.iter().copied().rev().find(|s| *s < step);
        let following = list.iter().copied().find(|s| *s > step).unwrap_or(SCREEN_END);
        let chosen = self.wiz_choices.as_ref().is_some_and(Choices::complete);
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
                if let Some(back) = previous
                    && super::icons::button(ui, super::icons::Icon::Left, &crate::i18n::tr("Précédent"), false).clicked()
                {
                    act = Some(Act::Goto(back));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| match step {
                    SCREEN_CHOICES => {
                        // les écrans suivants dépendent de ces choix : on va au premier après les avoir appliqués
                        if ui.add_enabled(chosen, next(ui)).clicked() {
                            let c = self.wiz_choices.clone().unwrap_or_default();
                            let after = screens(c.needs_browser(), c.platforms.contains(&Choice::SpotifyApp));
                            act = Some(Act::Goto(after[1]));
                        }
                    }
                    SCREEN_EXTENSION | SCREEN_LINK | SCREEN_SPOTIFY => {
                        if ui.add(next(ui)).clicked() {
                            act = Some(Act::Goto(following));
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
            (SCREEN_CHOICES, _) => {
                self.screen_choices(ui);
                None
            }
            (SCREEN_SPOTIFY, _) => {
                self.screen_spotify(ui);
                None
            }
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

    fn screen_choices(&mut self, ui: &mut egui::Ui) {
        let s = self.mgr.settings();
        let c = self.wiz_choices.get_or_insert_with(|| Choices::from_settings(&s));
        card(ui, |ui| {
            heading(ui, crate::i18n::ts("Quelles plateformes veux-tu utiliser ?"));
            dim(ui, crate::i18n::ts("Coche-en une ou plusieurs : tu pourras changer à tout moment."));
            ui.add_space(6.0);
            for p in Choice::ALL {
                let hint = match p {
                    Choice::SpotifyWeb => crate::i18n::ts("open.spotify.com dans ton navigateur (compte gratuit ou Premium)"),
                    Choice::SpotifyApp => crate::i18n::ts("l'application Spotify de ton PC ou téléphone : compte Spotify Premium obligatoire"),
                    Choice::Local => crate::i18n::ts("les fichiers audio de ton PC"),
                    _ => crate::i18n::ts("dans ton navigateur"),
                };
                let mut on = c.platforms.contains(&p);
                ui.horizontal_wrapped(|ui| {
                    if ui.checkbox(&mut on, RichText::new(p.label()).font(super::kit::bold(16.0)).strong()).changed() {
                        c.toggle(p);
                    }
                    ui.label(RichText::new(hint).color(TEXT_DIM).size(12.5));
                });
            }
        });
        ui.add_space(8.0);
        card(ui, |ui| {
            heading(ui, crate::i18n::ts("Quel navigateur utilises-tu ?"));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (id, name) in BROWSERS {
                    if ui.radio(c.browser == id, RichText::new(name).size(16.0)).clicked() {
                        c.browser = id.to_string();
                    }
                }
            });
            dim(ui, crate::i18n::ts("Firefox et Safari ne sont pas pris en charge."));
        });
        if !c.complete() {
            ui.add_space(6.0);
            dim(ui, crate::i18n::ts("Coche au moins une plateforme (et ton navigateur) pour continuer."));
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
            let browser = self.mgr.settings().browser;
            line(ui, crate::i18n::ts("b) Ouvre ton navigateur et entre cette url pour ajouter l'extension"));
            ui.horizontal_wrapped(|ui| {
                // le seul navigateur choisi ; tous tant qu'il n'est pas indiqué (installations d'avant ce choix)
                for (id, _) in BROWSERS.iter().filter(|(id, _)| browser.is_empty() || *id == browser) {
                    let url = format!("{id}://extensions");
                    ui.label(RichText::new(&url).monospace().color(accent()));
                    if ui.small_button(crate::i18n::tr("Copier")).clicked() {
                        ui.ctx().copy_text(url);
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

    /// « Spotify appli » : relier son compte Spotify, pour suivre et commander l'application Spotify sans la page web.
    pub(super) fn screen_spotify(&mut self, ui: &mut egui::Ui) {
        use crate::spotify_api::{LinkStatus, redirect_uri, valid_client_id};
        let s = self.mgr.settings();
        let status = self.mgr.spotify.status();
        let linked = self.mgr.spotify.has_account();
        let official = crate::config::Choice::SpotifyApp.is_on(&s);
        card(ui, |ui| {
            heading(ui, crate::i18n::ts("Spotify appli : relier ton compte"));
            ui.label(RichText::new(crate::i18n::tr("Il faut un compte Spotify Premium. Music Compagnon lit ce que joue ton application Spotify et peut la commander. Aucun mot de passe n'est vu ni gardé : seul un jeton révocable est enregistré sur ce PC.")).size(12.5).color(ORANGE));
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::tr("1. Sur developer.spotify.com/dashboard, crée une application (gratuit) avec cette adresse de retour exacte :")).size(12.5).color(TEXT_DIM));
            ui.horizontal(|ui| {
                ui.label(RichText::new(redirect_uri()).monospace());
                if ui.button(crate::i18n::tr("Copier")).clicked() {
                    ui.ctx().copy_text(redirect_uri());
                    self.notice = Some((crate::i18n::ts("Adresse de retour copiée.").into(), false));
                }
            });
            ui.label(RichText::new(crate::i18n::tr("2. Colle ici son « Client ID » (32 caractères), puis connecte-toi :")).size(12.5).color(TEXT_DIM));
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.spotify_id_edit).desired_width(300.0).hint_text(crate::i18n::tr("Client ID")));
                if r.lost_focus() && self.spotify_id_edit.trim() != s.spotify_client_id {
                    self.mgr.set_spotify_client_id(&self.spotify_id_edit);
                }
                let ok = valid_client_id(self.spotify_id_edit.trim());
                if ui.add_enabled(ok, egui::Button::new(if linked { crate::i18n::ts("Se reconnecter") } else { crate::i18n::ts("Se connecter à Spotify") })).clicked() {
                    self.mgr.set_spotify_client_id(&self.spotify_id_edit);
                    self.mgr.spotify_connect();
                    self.notice = Some((crate::i18n::ts("La page de connexion Spotify s'ouvre dans ton navigateur…").into(), false));
                }
                if linked && ui.button(crate::i18n::tr("Se déconnecter")).clicked() {
                    self.mgr.spotify_disconnect();
                    self.notice = Some((crate::i18n::ts("Compte Spotify oublié.").into(), false));
                }
            });
            let (color, text) = match status {
                LinkStatus::Off => (GREY, crate::i18n::ts("Aucun compte relié").to_string()),
                LinkStatus::Waiting => (ORANGE, crate::i18n::ts("En attente de ta réponse dans le navigateur…").to_string()),
                LinkStatus::Linked(s) if official && s != "arrêté" => (GREEN, crate::i18n::tr(&format!("Compte relié : {s}"))),
                LinkStatus::Linked(_) => (GREY, if official { crate::i18n::ts("Compte relié").to_string() } else { crate::i18n::ts("Compte relié, mais non utilisé (interrupteur éteint)").to_string() }),
                LinkStatus::Failed(e) => (RED, e),
            };
            ui.horizontal_wrapped(|ui| {
                dot(ui, color);
                ui.label(RichText::new(text).color(TEXT_DIM));
            });
            if !official {
                ui.label(RichText::new(crate::i18n::tr("« Spotify appli » n'est pas coché dans le tableau de bord : coche-le pour l'utiliser.")).size(12.5).color(ORANGE));
            }
        });
    }

    /// Options facultatives : deux cases au milieu de l'écran ; celle qui est faite passe au vert.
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
                            ui.label(RichText::new(*name).font(super::kit::bold(19.0)).color(if *done { GREEN } else { Color32::WHITE }));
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
        // l'écran « terminé » est le dernier écran enregistré ; l'assistant fini vient après
        #[allow(clippy::assertions_on_constants)]
        {
            assert!(LAST_STEP < SETUP_DONE);
        }
        assert_eq!(screens(true, true), [0, 1, 2, 3, 4, 5]);
        assert_eq!(screens(true, false), [0, 1, 2, 4, 5]);
        assert_eq!(screens(false, false), [0, 4, 5], "fichiers locaux seuls");
        assert_eq!((pill_state(0, 1), pill_state(1, 1), pill_state(2, 1)), (2, 1, 0));
        assert_eq!(pill_state(3, 3), 1);
    }

    #[test]
    fn first_screen_requires_a_platform_and_a_browser_only_when_needed() {
        let mut c = Choices::default();
        assert!(!c.complete());
        c.toggle(Choice::Local);
        assert!(c.complete() && !c.needs_browser(), "fichiers locaux seuls : pas d'extension");
        c.toggle(Choice::Local);
        c.toggle(Choice::SpotifyApp);
        assert!(c.needs_browser() && !c.complete(), "Spotify appli seul : l'extension est installée aussi");
        c.toggle(Choice::SpotifyWeb);
        assert_eq!(c.platforms, [Choice::SpotifyWeb], "une seule version de Spotify");
        assert!(!c.complete(), "le navigateur manque");
        c.browser = "brave".into();
        assert!(c.complete());
        c.toggle(Choice::SpotifyWeb);
        assert!(!c.complete());
    }
}
