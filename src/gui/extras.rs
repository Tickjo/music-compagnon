//! Bandeaux et cartes ajoutés autour de l'interface : rapport de plantage, « Quoi de neuf » et diagnostic.

use super::*;
use crate::update::CURRENT_VERSION;
use std::sync::Mutex;

/// Notes de la version en cours (fichier `RELEASE_NOTES.md`, intégré à l'exécutable).
pub const NOTES: &str = include_str!("../../RELEASE_NOTES.md");
/// Même contenu en anglais (`RELEASE_NOTES.en.md`) ; vide = on montre le français.
const NOTES_EN: &str = include_str!("../../RELEASE_NOTES.en.md");

/// Historique complet des versions (`CHANGELOG.md` : un `## 1.8.0` par version, puis une ligne `- …` par changement).
const CHANGELOG: &str = include_str!("../../CHANGELOG.md");
const CHANGELOG_EN: &str = include_str!("../../CHANGELOG.en.md");

/// Découpe un journal des versions en (numéro, changements), de la plus récente à la plus ancienne.
pub fn parse_changelog(text: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines().map(str::trim_end) {
        if let Some(v) = line.strip_prefix("## ") {
            out.push((v.trim().to_string(), Vec::new()));
        } else if let Some(item) = line.trim_start().strip_prefix("- ")
            && let Some(last) = out.last_mut()
        {
            last.1.push(item.trim().to_string());
        }
    }
    out
}

/// Journal des versions dans la langue de l'interface (le français si la version anglaise est vide).
pub fn changelog() -> Vec<(String, Vec<String>)> {
    let en = parse_changelog(CHANGELOG_EN);
    if crate::i18n::get() == crate::i18n::Lang::En && !en.is_empty() { en } else { parse_changelog(CHANGELOG) }
}

/// Notes à afficher selon la langue de l'interface.
pub fn notes() -> &'static str {
    if crate::i18n::get() == crate::i18n::Lang::En && !NOTES_EN.trim().is_empty() { NOTES_EN } else { NOTES }
}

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
    /// Versions de retard, quand il y en a assez pour le signaler par une fenêtre (voir `watch_age`).
    outdated: Arc<Mutex<Option<usize>>>,
    /// Contrôles réseau du diagnostic (None = jamais lancé, Some(None) = en cours).
    /// Historique chargé (rechargé à l'ouverture de l'onglet).
    pub(super) hist: Option<(Vec<crate::history::Entry>, crate::history::Stats)>,
    /// Moment du dernier chargement et plateforme choisie pour trier (None = toutes ; Some("") = anciens sans plateforme).
    pub(super) hist_loaded: Option<std::time::Instant>,
    pub(super) hist_filter: Option<String>,
    /// L'utilisateur a cliqué sur « Effacer l'historique » : on attend sa confirmation (en rouge).
    pub(super) hist_confirm: bool,
    diag: Option<Arc<Mutex<Option<Vec<DiagRow>>>>>,
    /// Saisies de la page « Écouter avec des amis ».
    pub(super) party: super::party_ui::PartyForm,
    /// Saisies de la page « Bot Discord ».
    pub(super) global: super::global_ui::GlobalForm,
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
        title(ui, crate::i18n::ts("Historique d'écoute"));
        let dir = self.mgr.dir().to_path_buf();
        // Rechargé à chaque ouverture de l'onglet puis toutes les 2 s : un morceau compté apparaît sans redémarrer l'application.
        let stale = self.extras.hist_loaded.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(2));
        if self.extras.hist.is_none() || stale {
            let e = crate::history::load(&dir);
            let s = crate::history::stats(&Self::history_view(&e, &self.extras.hist_filter), 10);
            self.extras.hist = Some((e, s));
            self.extras.hist_loaded = Some(std::time::Instant::now());
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
        card(ui, |ui| {
            let mut on = self.mgr.settings().history_enabled;
            if ui.checkbox(&mut on, crate::i18n::tr("Enregistrer ce que j'écoute")).on_hover_text(crate::i18n::tr("Un morceau est compté après 30 s d'écoute. Tout reste sur ton ordinateur (fichier history.jsonl).")).changed() {
                self.mgr.update_overlay(|s| s.history_enabled = on);
            }
        });
        ui.add_space(8.0);
        let Some((entries, stats)) = self.extras.hist.as_ref() else { return };
        if entries.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("Rien pour l'instant : écoute un morceau plus de 30 secondes.")).color(TEXT_DIM));
            return;
        }
        // Tri par plateforme : « Toutes » ou une plateforme précise (les anciens enregistrements sans plateforme sont regroupés sous « Autre »).
        let services = crate::history::services(entries);
        if services.len() > 1 || self.extras.hist_filter.is_some() {
            let mut chosen = self.extras.hist_filter.clone();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tr("Plateforme :")).color(TEXT_DIM));
                if ui.selectable_label(chosen.is_none(), crate::i18n::tr("Toutes")).clicked() {
                    chosen = None;
                }
                for (name, n) in &services {
                    let label = if name.is_empty() { crate::i18n::tr("Autre") } else { name.clone() };
                    if ui.selectable_label(chosen.as_deref() == Some(name.as_str()), format!("{label} ({n})")).clicked() {
                        chosen = Some(name.clone());
                    }
                }
            });
            if chosen != self.extras.hist_filter {
                self.extras.hist_filter = chosen;
                self.extras.hist_loaded = None; // recalcule les statistiques avec le nouveau tri
                ui.ctx().request_repaint();
            }
            ui.add_space(6.0);
        }
        let (plays, secs) = (stats.plays, stats.seconds);
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr(&format!("{plays} morceaux écoutés · environ {} h {:02} min", secs / 3600, secs % 3600 / 60))).size(16.0).strong());
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::tr("Morceaux les plus écoutés")).strong());
            for (i, (t, a, n)) in stats.top_tracks.iter().enumerate() {
                ui.label(format!("{}. {t} — {a}  ({n}×)", i + 1));
            }
            ui.add_space(6.0);
            ui.label(RichText::new(crate::i18n::tr("Artistes les plus écoutés")).strong());
            for (i, (a, n)) in stats.top_artists.iter().enumerate() {
                ui.label(format!("{}. {a}  ({n}×)", i + 1));
            }
        });
        ui.add_space(8.0);
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Derniers morceaux")).strong());
            let shown = Self::history_view(entries, &self.extras.hist_filter);
            for e in shown.iter().rev().take(15) {
                let tail = if e.service.is_empty() { String::new() } else { format!("  ·  {}", e.service) };
                ui.label(RichText::new(format!("{} — {}{tail}", e.title, e.artist)).color(TEXT_DIM));
            }
        });
        ui.add_space(8.0);
        let (mut export, mut wipe) = (false, false);
        ui.horizontal(|ui| {
            export = ui.button(crate::i18n::tr("Exporter en CSV")).clicked();
            if ui.button(crate::i18n::tr("Effacer l'historique")).clicked() {
                self.extras.hist_confirm = true;
            }
        });
        if self.extras.hist_confirm {
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::tr("Effacer tout l'historique d'écoute ? Cette action est définitive.")).color(super::RED).strong());
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("Oui, effacer")).color(Color32::WHITE)).fill(super::RED)).clicked() {
                    wipe = true;
                    self.extras.hist_confirm = false;
                }
                if ui.button(crate::i18n::tr("Annuler")).clicked() {
                    self.extras.hist_confirm = false;
                }
            });
        }
        if export {
            let out = dir.join("historique.csv");
            self.notice = Some(match std::fs::write(&out, crate::history::to_csv(entries)) {
                Ok(()) => (crate::i18n::tr(&format!("Exporté : {}", out.display())), false),
                Err(e) => (crate::i18n::tr(&format!("Export impossible : {e}")), true),
            });
        }
        if wipe {
            crate::history::clear(&dir);
            self.extras.hist = None;
        }
    }

    /// Page « Notes de version » : toutes les versions, de la plus récente à la plus ancienne, avec le détail des changements.
    pub(super) fn versions_tab(&mut self, ui: &mut egui::Ui) {
        if super::icons::button(ui, super::icons::Icon::Left, &crate::i18n::tr("Retour"), false).clicked() {
            self.tab = super::Tab::Settings;
        }
        ui.add_space(6.0);
        title(ui, crate::i18n::ts("Notes de version"));
        for (version, items) in changelog() {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::tr(&format!("Version {version}"))).size(16.0).strong());
                    if version == CURRENT_VERSION {
                        ui.label(RichText::new(crate::i18n::tr("installée")).color(GREEN));
                    }
                });
                ui.add_space(2.0);
                for item in items {
                    ui.label(RichText::new(format!("•  {item}")).size(13.5).color(TEXT_DIM));
                }
            });
            ui.add_space(8.0);
        }
    }

    /// Entrées à afficher selon la plateforme choisie.
    fn history_view(entries: &[crate::history::Entry], filter: &Option<String>) -> Vec<crate::history::Entry> {
        entries.iter().filter(|e| filter.as_ref().is_none_or(|f| &e.service == f)).cloned().collect()
    }

    /// Au démarrage (y compris masqué, avec Windows) : si l'application a plus de dix versions de retard, la fenêtre se montre.
    /// Rien n'est demandé sur Internet quand la recherche des mises à jour est décochée.
    pub(super) fn watch_age(&self, ctx: &egui::Context) {
        let (mgr, ctx, slot) = (self.mgr.clone(), ctx.clone(), self.extras.outdated.clone());
        self.rt.spawn(async move {
            // le réseau n'est pas toujours prêt juste après l'allumage du PC
            for wait in [15, 60, 300] {
                tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                if !mgr.settings().check_updates || !mgr.updater.configured() {
                    return;
                }
                let Some(n) = mgr.updater.releases_behind().await else { continue };
                if n > crate::update::TOO_FAR_BEHIND {
                    if let Ok(mut g) = slot.lock() {
                        *g = Some(n);
                    }
                    super::tray::show_main_window(&ctx, mgr.window_handle());
                }
                return;
            }
        });
    }

    pub(super) fn outdated_popup(&mut self, ctx: &egui::Context) {
        let Some(n) = self.extras.outdated.lock().ok().and_then(|g| *g) else { return };
        let (mut update, mut close) = (false, false);
        egui::Modal::new(egui::Id::unique("outdated")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.label(RichText::new(crate::i18n::tr("Music Compagnon n'est plus à jour")).size(18.0).strong());
            ui.add_space(6.0);
            ui.label(crate::i18n::tr(&format!("Ta version a {n} mises à jour de retard. Mets-la à jour pour profiter des corrections et des nouveautés.")));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                update = ui.button(crate::i18n::tr("Mettre à jour")).clicked();
                close = ui.button(crate::i18n::tr("Plus tard")).clicked();
            });
        });
        if update {
            self.mgr.update_now();
        }
        if (update || close)
            && let Ok(mut g) = self.extras.outdated.lock()
        {
            *g = None;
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
                    self.notice = Some((crate::i18n::ts("Merci ! Le rapport de plantage est bien arrivé.").into(), false));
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
            ui.label(RichText::new(crate::i18n::tr("Music Compagnon s'est arrêté de façon inattendue la dernière fois.")).color(Color32::WHITE).strong());
            ui.label(RichText::new(crate::i18n::tr("Tu peux envoyer un rapport à l'auteur pour que le problème soit corrigé : version, heure, message d'erreur et pile d'appels (ton nom d'utilisateur Windows est masqué). Rien n'est envoyé sans ton clic.")).size(12.5).color(Color32::from_rgb(230, 210, 210)));
            ui.horizontal(|ui| {
                let label = if self.extras.crash_sending { crate::i18n::ts("Envoi…") } else { crate::i18n::ts("Envoyer le rapport") };
                if ui.add_enabled(url.is_some() && !self.extras.crash_sending, egui::Button::new(label)).clicked() {
                    send = true;
                }
                if ui.button(crate::i18n::tr("Ignorer")).clicked() {
                    ignore = true;
                }
                if url.is_none() {
                    ui.label(RichText::new(crate::i18n::tr("Envoi indisponible dans cette version.")).size(12.0).color(ORANGE));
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
                ui.label(RichText::new(crate::i18n::tr(&format!("Quoi de neuf dans la version {CURRENT_VERSION}"))).color(Color32::WHITE).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button(crate::i18n::tr("Fermer")).clicked() {
                        close = true;
                    }
                });
            });
            for line in notes().lines().filter(|l| !l.trim().is_empty()) {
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
        let Some((key, _)) = crate::lyrics::track_key(st) else { return };
        let info = self.mgr.lyrics_store.info(&key);
        ui.horizontal(|ui| {
            match info {
                Some((n, cur)) => {
                    ui.label(RichText::new(if n > 1 { crate::i18n::tr(&format!("Paroles : version {}/{n}", cur + 1)) } else { "Paroles trouvées".to_string() }).color(TEXT_DIM));
                    if n > 1 {
                        // Menu des versions trouvées (originale, romaji, etc.) ; le choix est mémorisé pour ce morceau.
                        let previews = self.mgr.lyrics_store.previews(&key);
                        ui.menu_button(crate::i18n::tr("Autre version"), |ui| {
                            for (i, label) in previews.iter().enumerate() {
                                if ui.selectable_label(i == cur, label.replace(" lignes", &format!(" {}", crate::i18n::tr("lignes")))).clicked() {
                                    self.mgr.lyrics_store.select(&key, i);
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text(crate::i18n::tr("Choisis la version des paroles (originale, romaji…) ; ton choix est mémorisé pour ce morceau."));
                    }
                }
                None => {
                    ui.label(RichText::new(crate::i18n::tr("Paroles : aucune trouvée")).color(TEXT_DIM));
                }
            }
            if info.is_some() {
                // Réglage fin quand la version trouvée n'est pas calée sur le morceau (live, remaster…) ; mémorisé pour ce morceau.
                let off = self.mgr.lyrics_store.offset(&key);
                if ui.small_button("−").on_hover_text(crate::i18n::tr("Paroles plus tôt (0,10 s par clic)")).clicked() {
                    self.mgr.lyrics_store.set_offset(&key, off - 0.10);
                }
                let shown = if off == 0.0 { crate::i18n::tr("Calage") } else { format!("{off:+.2} s") };
                if ui.add(egui::Label::new(RichText::new(shown).color(TEXT_DIM)).sense(egui::Sense::click())).on_hover_text(crate::i18n::tr("Calage des paroles sur la musique, mémorisé pour ce morceau. Clique pour remettre à zéro.")).clicked() {
                    self.mgr.lyrics_store.set_offset(&key, 0.0);
                }
                if ui.small_button("+").on_hover_text(crate::i18n::tr("Paroles plus tard (0,10 s par clic)")).clicked() {
                    self.mgr.lyrics_store.set_offset(&key, off + 0.10);
                }
            }
            if ui.button(crate::i18n::tr("Paroles en grand")).clicked() {
                self.big_lyrics.open(ui.ctx());
            }
        });
    }

    /// Carte « Diagnostic » (bas des Paramètres) : état de chaque composant + contrôles réseau.
    pub(super) fn diagnostic_card(&mut self, ui: &mut egui::Ui, view: &View) {
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Diagnostic")).size(16.0).strong());
            ui.label(RichText::new(crate::i18n::tr("Vérifie chaque composant pour savoir lequel pose problème.")).size(12.5).color(TEXT_DIM));
            let chips = [
                (crate::i18n::ts("Extension du navigateur"), brave_chip(view)),
                (view.platform.label(), player_chip(view)),
                ("Discord", discord_chip(view)),
                (crate::i18n::ts("Mod Minecraft"), minecraft_chip(view)),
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
                ui.label(RichText::new(crate::i18n::tr("Serveur local")).strong());
                ui.label(RichText::new(view.bridge_error.clone().unwrap_or_else(|| crate::i18n::ts("à l'écoute").into())).color(TEXT_DIM));
            });
            let running = self.extras.diag.as_ref().is_some_and(|d| d.lock().is_ok_and(|g| g.is_none()));
            if ui.add_enabled(!running, egui::Button::new(if running { crate::i18n::ts("Vérification…") } else { crate::i18n::ts("Tester la connexion (paroles, mises à jour)") })).clicked() {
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
        Err(e) => return vec![(crate::i18n::ts("Réseau").into(), false, e.to_string())],
    };
    let mut rows = vec![];
    for (name, url) in [("Paroles (LRCLIB)", "https://lrclib.net/api/search?q=test"), (crate::i18n::ts("Mises à jour (GitHub)"), "https://github.com/Tickjo/music-compagnon/releases/latest"), ("Discord", "https://discord.com/api/v10/gateway")] {
        rows.push(match client.get(url).send().await {
            Ok(r) if r.status().is_success() || r.status().is_redirection() => (name.to_string(), true, "accessible".to_string()),
            Ok(r) => (name.to_string(), false, crate::i18n::tr(&format!("réponse {}", r.status().as_u16()))),
            Err(_) => (name.to_string(), false, crate::i18n::ts("injoignable : vérifie ta connexion ou ton pare-feu").to_string()),
        });
    }
    rows
}
