//! Bandeaux et cartes ajoutés autour de l'interface : rapport de plantage, « Quoi de neuf » et diagnostic.

use super::*;
use crate::update::CURRENT_VERSION;
use std::sync::Mutex;

/// Notes de la version en cours (fichier `RELEASE_NOTES.md`, intégré à l'exécutable).
pub const NOTES: &str = include_str!("../../RELEASE_NOTES.md");

/// Un contrôle du diagnostic : nom, réussi, détail.
pub type DiagRow = (String, bool, String);

#[derive(Default)]
pub struct Extras {
    /// Rapport d'un plantage précédent, en attente de décision de l'utilisateur.
    pub crash: Option<String>,
    crash_sending: bool,
    crash_result: Arc<Mutex<Option<Result<(), String>>>>,
    /// « Quoi de neuf » affiché (après une mise à jour) ou demandé depuis Paramètres.
    pub whats_new: bool,
    /// Contrôles réseau du diagnostic (None = jamais lancé, Some(None) = en cours).
    /// Historique chargé (rechargé à l'ouverture de l'onglet).
    pub(super) hist: Option<(Vec<crate::history::Entry>, crate::history::Stats)>,
    diag: Option<Arc<Mutex<Option<Vec<DiagRow>>>>>,
}

impl Extras {
    /// Au démarrage : plantage laissé par la session précédente, et nouveautés à montrer après une mise à jour.
    pub fn new(dir: &std::path::Path, last_seen: &str, setup_done: bool) -> Self {
        Self { crash: crate::crash::pending(dir), whats_new: setup_done && last_seen != crate::update::CURRENT_VERSION && !NOTES.trim().is_empty(), ..Default::default() }
    }
}

impl GuiApp {
    /// Onglet « Historique » : statistiques d'écoute locales, export CSV, effacement.
    pub(super) fn history_tab(&mut self, ui: &mut egui::Ui) {
        title(ui, "Historique d'écoute");
        let dir = self.mgr.dir().to_path_buf();
        if self.extras.hist.is_none() {
            let e = crate::history::load(&dir);
            let s = crate::history::stats(&e, 10);
            self.extras.hist = Some((e, s));
        }
        card(ui, |ui| {
            let mut on = self.mgr.settings().history_enabled;
            if ui.checkbox(&mut on, "Enregistrer ce que j'écoute").on_hover_text("Un morceau est compté après 30 s d'écoute. Tout reste sur ton ordinateur (fichier history.jsonl).").changed() {
                self.mgr.update_overlay(|s| s.history_enabled = on);
            }
        });
        ui.add_space(8.0);
        let Some((entries, stats)) = self.extras.hist.as_ref() else { return };
        if entries.is_empty() {
            ui.label(RichText::new("Rien pour l'instant : écoute un morceau plus de 30 secondes.").color(TEXT_DIM));
            return;
        }
        let (plays, secs) = (stats.plays, stats.seconds);
        card(ui, |ui| {
            ui.label(RichText::new(format!("{plays} morceaux écoutés · environ {} h {:02} min", secs / 3600, secs % 3600 / 60)).size(16.0).strong());
            ui.add_space(4.0);
            ui.label(RichText::new("Morceaux les plus écoutés").strong());
            for (i, (t, a, n)) in stats.top_tracks.iter().enumerate() {
                ui.label(format!("{}. {t} — {a}  ({n}×)", i + 1));
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Artistes les plus écoutés").strong());
            for (i, (a, n)) in stats.top_artists.iter().enumerate() {
                ui.label(format!("{}. {a}  ({n}×)", i + 1));
            }
        });
        ui.add_space(8.0);
        card(ui, |ui| {
            ui.label(RichText::new("Derniers morceaux").strong());
            for e in entries.iter().rev().take(15) {
                ui.label(RichText::new(format!("{} — {}", e.title, e.artist)).color(TEXT_DIM));
            }
        });
        ui.add_space(8.0);
        let (mut export, mut wipe) = (false, false);
        ui.horizontal(|ui| {
            export = ui.button("Exporter en CSV").clicked();
            wipe = ui.button("Effacer l'historique").clicked();
        });
        if export {
            let out = dir.join("historique.csv");
            self.notice = Some(match std::fs::write(&out, crate::history::to_csv(entries)) {
                Ok(()) => (format!("Exporté : {}", out.display()), false),
                Err(e) => (format!("Export impossible : {e}"), true),
            });
        }
        if wipe {
            crate::history::clear(&dir);
            self.extras.hist = None;
        }
    }

    pub(super) fn extra_banners(&mut self, ui: &mut egui::Ui) {
        self.crash_banner(ui);
        self.whats_new_banner(ui);
    }

    fn crash_banner(&mut self, ui: &mut egui::Ui) {
        let Some(report) = self.extras.crash.clone() else { return };
        // Résultat d'un envoi.
        let done = self.extras.crash_result.lock().ok().and_then(|mut r| r.take());
        if let Some(r) = done {
            self.extras.crash_sending = false;
            match r {
                Ok(()) => {
                    self.notice = Some(("Merci ! Le rapport de plantage est bien arrivé.".into(), false));
                    crate::crash::clear(self.mgr.dir());
                    self.extras.crash = None;
                    return;
                }
                Err(e) => self.notice = Some((e, true)),
            }
        }
        let url = crate::feedback::webhook_url();
        let (mut send, mut ignore) = (false, false);
        Frame::new().fill(Color32::from_rgb(70, 28, 32)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.label(RichText::new("Music Compagnon s'est arrêté de façon inattendue la dernière fois.").color(Color32::WHITE).strong());
            ui.label(RichText::new("Tu peux envoyer un rapport à l'auteur pour que le problème soit corrigé : version, heure, message d'erreur et pile d'appels (ton nom d'utilisateur Windows est masqué). Rien n'est envoyé sans ton clic.").size(12.5).color(Color32::from_rgb(230, 210, 210)));
            ui.horizontal(|ui| {
                let label = if self.extras.crash_sending { "Envoi…" } else { "Envoyer le rapport" };
                if ui.add_enabled(url.is_some() && !self.extras.crash_sending, egui::Button::new(label)).clicked() {
                    send = true;
                }
                if ui.button("Ignorer").clicked() {
                    ignore = true;
                }
                if url.is_none() {
                    ui.label(RichText::new("Envoi indisponible dans cette version.").size(12.0).color(ORANGE));
                }
            });
        });
        ui.add_space(8.0);
        if ignore {
            crate::crash::clear(self.mgr.dir());
            self.extras.crash = None;
        }
        if send && let Some(url) = url {
            let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok();
            let text = crate::report::anonymize(&report, home.as_deref());
            let body = crate::feedback::payload(crate::feedback::Kind::Crash, &text, "", crate::update::CURRENT_VERSION, None);
            self.extras.crash_sending = true;
            let slot = self.extras.crash_result.clone();
            let ctx = ui.ctx().clone();
            self.rt.spawn(async move {
                let r = crate::feedback::send(url, &body).await;
                if let Ok(mut g) = slot.lock() {
                    *g = Some(r);
                }
                ctx.request_repaint();
            });
        }
    }

    fn whats_new_banner(&mut self, ui: &mut egui::Ui) {
        if !self.extras.whats_new {
            return;
        }
        let mut close = false;
        Frame::new().fill(Color32::from_rgb(34, 44, 84)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Quoi de neuf dans la version {CURRENT_VERSION}")).color(Color32::WHITE).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("Fermer").clicked() {
                        close = true;
                    }
                });
            });
            for line in NOTES.lines().filter(|l| !l.trim().is_empty()) {
                ui.label(RichText::new(format!("• {}", line.trim())).size(13.0).color(Color32::from_rgb(220, 224, 240)));
            }
        });
        ui.add_space(8.0);
        if close {
            self.extras.whats_new = false;
        }
        // Montré une fois : la version est mémorisée dès l'affichage.
        if self.mgr.settings().last_seen_version != CURRENT_VERSION {
            self.mgr.update_overlay(|s| s.last_seen_version = CURRENT_VERSION.to_string());
        }
    }

    /// Ligne « Paroles » sous les boutons du lecteur : version affichée, autre version, paroles en grand.
    pub(super) fn lyrics_row(&mut self, ui: &mut egui::Ui, st: &serde_json::Value) {
        if !self.mgr.settings().lyrics_enabled {
            return;
        }
        let Some((key, _)) = crate::lyrics::track_key(st) else { return };
        let info = self.mgr.lyrics_store.info(&key);
        ui.horizontal(|ui| {
            match info {
                Some((n, cur)) => {
                    ui.label(RichText::new(if n > 1 { format!("Paroles : version {}/{n}", cur + 1) } else { "Paroles trouvées".to_string() }).color(TEXT_DIM));
                    if n > 1 && ui.button("Autre version").on_hover_text("Passe à une autre version des paroles (originale, romaji…) ; ton choix est mémorisé pour ce morceau.").clicked() {
                        self.mgr.lyrics_store.cycle(&key);
                    }
                }
                None => {
                    ui.label(RichText::new("Paroles : aucune trouvée").color(TEXT_DIM));
                }
            }
            if ui.button("Paroles en grand").clicked() {
                self.big_lyrics.open(ui.ctx());
            }
        });
    }

    /// Carte « Diagnostic » (bas des Paramètres) : état de chaque composant + contrôles réseau.
    pub(super) fn diagnostic_card(&mut self, ui: &mut egui::Ui, view: &View) {
        card(ui, |ui| {
            ui.label(RichText::new("Diagnostic").size(16.0).strong());
            ui.label(RichText::new("Vérifie chaque composant pour savoir lequel pose problème.").size(12.5).color(TEXT_DIM));
            let chips = [
                ("Extension du navigateur", brave_chip(view)),
                (view.platform.label(), player_chip(view)),
                ("Discord", discord_chip(view)),
                ("Mod Minecraft", minecraft_chip(view)),
            ];
            for (name, c) in chips {
                ui.horizontal(|ui| {
                    dot(ui, c.color);
                    ui.label(RichText::new(name).strong());
                    ui.label(RichText::new(format!("{} — {}", c.label, c.detail)).color(TEXT_DIM));
                });
            }
            ui.horizontal(|ui| {
                let ok = view.bridge_error.is_none();
                dot(ui, if ok { GREEN } else { RED });
                ui.label(RichText::new("Serveur local").strong());
                ui.label(RichText::new(view.bridge_error.clone().unwrap_or_else(|| "à l'écoute".into())).color(TEXT_DIM));
            });
            let running = self.extras.diag.as_ref().is_some_and(|d| d.lock().is_ok_and(|g| g.is_none()));
            if ui.add_enabled(!running, egui::Button::new(if running { "Vérification…" } else { "Tester la connexion (paroles, mises à jour)" })).clicked() {
                let slot: Arc<Mutex<Option<Vec<DiagRow>>>> = Arc::default();
                self.extras.diag = Some(slot.clone());
                let ctx = ui.ctx().clone();
                self.rt.spawn(async move {
                    let rows = run_network_checks().await;
                    if let Ok(mut g) = slot.lock() {
                        *g = Some(rows);
                    }
                    ctx.request_repaint();
                });
            }
            if let Some(rows) = self.extras.diag.as_ref().and_then(|d| d.lock().ok().and_then(|g| g.clone())) {
                for (name, ok, detail) in rows {
                    ui.horizontal(|ui| {
                        dot(ui, if ok { GREEN } else { RED });
                        ui.label(RichText::new(name).strong());
                        ui.label(RichText::new(detail).color(TEXT_DIM));
                    });
                }
            }
        });
    }
}

async fn run_network_checks() -> Vec<DiagRow> {
    let client = match reqwest::Client::builder().timeout(std::time::Duration::from_secs(8)).user_agent(concat!("Music-Compagnon/", env!("CARGO_PKG_VERSION"))).build() {
        Ok(c) => c,
        Err(e) => return vec![("Réseau".into(), false, e.to_string())],
    };
    let mut rows = vec![];
    for (name, url) in [("Paroles (LRCLIB)", "https://lrclib.net/api/search?q=test"), ("Mises à jour (GitHub)", "https://github.com/Tickjo/music-compagnon/releases/latest"), ("Discord", "https://discord.com/api/v10/gateway")] {
        rows.push(match client.get(url).send().await {
            Ok(r) if r.status().is_success() || r.status().is_redirection() => (name.to_string(), true, "accessible".to_string()),
            Ok(r) => (name.to_string(), false, format!("réponse {}", r.status().as_u16())),
            Err(_) => (name.to_string(), false, "injoignable : vérifie ta connexion ou ton pare-feu".to_string()),
        });
    }
    rows
}
