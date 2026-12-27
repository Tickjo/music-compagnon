//! « Écouter avec des amis » : carte du tableau de bord (bouton + état en temps réel) et page dédiée (pseudonyme, plateforme,
//! serveur, création / arrivée dans une session, participants). Toute la logique est dans `crate::party` ; ici, seulement l'affichage.

use super::*;
use crate::config::{Choice, Platform};
use crate::party::{Happening, Mode, PartyView, Status, error_text};

/// Champs de saisie de la page (ce qui n'est pas encore validé).
#[derive(Default)]
pub struct PartyForm {
    name: Option<String>,
    code: String,
    relay: Option<String>,
    /// Message d'erreur de la dernière saisie refusée (pseudonyme, adresse).
    form_error: Option<&'static str>,
    /// Mode choisi pour la prochaine session créée : tous les participants contrôlent la lecture.
    create_all: bool,
}

fn status_chip(st: &Status) -> (Color32, String) {
    match st {
        Status::Connected => (GREEN, crate::i18n::tr("Connecté")),
        Status::Connecting => (ORANGE, crate::i18n::tr("Connexion…")),
        Status::Reconnecting(n) => (ORANGE, crate::i18n::tr(&format!("Reconnexion… (essai {n})"))),
        Status::Failed(_) | Status::Off => (GREY, crate::i18n::tr("Déconnecté")),
    }
}

fn mins(s: u64) -> String {
    match s {
        0..=59 => crate::i18n::tr("moins d'une minute"),
        60..=3599 => crate::i18n::tr(&format!("{} min", s / 60)),
        _ => crate::i18n::tr(&format!("{} h {:02}", s / 3600, (s % 3600) / 60)),
    }
}

/// Ce que la personne écoute : icône lecture / pause suivie du titre (ou un texte si rien ne joue).
fn who_listens(ui: &mut egui::Ui, p: &crate::party::Peer) {
    match &p.now {
        Some((t, playing)) => {
            let line = if t.artist.is_empty() { t.title.clone() } else { format!("{} — {}", t.title, t.artist) };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                super::icons::show(ui, if *playing { super::icons::Icon::Play } else { super::icons::Icon::Pause }, 12.0, TEXT_DIM);
                ui.label(RichText::new(line).color(TEXT_DIM).size(12.5));
            });
        }
        None => {
            ui.label(RichText::new(crate::i18n::tr("n'écoute rien pour l'instant")).color(TEXT_DIM).size(12.5));
        }
    }
}

fn platform_label(id: &str) -> &'static str {
    Platform::from_id(id).map_or("?", Platform::label)
}

impl GuiApp {
    /// Tableau de bord : bouton d'accès, puis (si une session existe ou a échoué) l'état en direct.
    pub(super) fn party_dashboard_card(&mut self, ui: &mut egui::Ui) {
        let v = self.mgr.party.view();
        card(ui, |ui| {
            let btn = egui::Button::new(RichText::new(crate::i18n::tr("Écouter avec des amis")).size(16.0).strong().color(Color32::WHITE))
                .fill(accent().gamma_multiply(0.7))
                .min_size(Vec2::new(ui.available_width(), 38.0));
            if ui.add(btn).on_hover_text(crate::i18n::tr("Crée une session ou rejoins celle d'un ami avec un code : vous écoutez la même chose, en même temps.")).clicked() {
                self.tab = Tab::Party;
            }
            ui.add_space(8.0);
            let (color, label) = status_chip(&v.status);
            ui.horizontal_wrapped(|ui| {
                dot(ui, color);
                ui.label(RichText::new(label).strong());
                if let Some(code) = &v.code {
                    ui.label(RichText::new(crate::i18n::tr(&format!("Code : {}", mc_relay::proto::format_code(code)))).monospace().color(accent()));
                }
            });
            if let Status::Failed(e) = &v.status {
                ui.label(RichText::new(crate::i18n::tr(error_text(e))).size(12.5).color(Color32::from_rgb(0xE8, 0x9A, 0x6A)));
            }
            if v.active() && v.status != Status::Connecting {
                self.party_live_info(ui, &v, false);
            } else if matches!(v.status, Status::Off) {
                ui.label(RichText::new(crate::i18n::tr("Aucune session en cours.")).size(12.5).color(TEXT_DIM));
            }
        });
    }

    /// Participants, nombre, infos de session — mis à jour en direct (la fenêtre se redessine plusieurs fois par seconde).
    fn party_live_info(&mut self, ui: &mut egui::Ui, v: &PartyView, with_kick: bool) {
        let online = v.peers.iter().filter(|p| p.online).count();
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::tr(&format!("Participants : {} / {}  ({online} en ligne)", v.peers.len(), v.max_members))).color(TEXT_DIM));
        let mut kick = None;
        let mut give_host = None;
        for p in &v.peers {
            ui.horizontal_wrapped(|ui| {
                dot(ui, if p.online { GREEN } else { GREY });
                let mut name = RichText::new(&p.name).strong();
                if !p.online {
                    name = name.color(TEXT_DIM);
                }
                ui.label(name);
                if p.host {
                    super::icons::label(ui, super::icons::Icon::Star, RichText::new(crate::i18n::tr("hôte")).size(12.5), accent());
                }
                if p.id == v.you {
                    ui.label(RichText::new(crate::i18n::tr("(toi)")).color(TEXT_DIM).size(12.5));
                }
                ui.label(RichText::new(format!("· {}", platform_label(&p.platform))).color(TEXT_DIM).size(12.5));
                if !p.online {
                    ui.label(RichText::new(crate::i18n::tr("· hors ligne")).color(ORANGE).size(12.5));
                } else if with_kick || !p.host {
                    who_listens(ui, p);
                }
                if with_kick && v.is_host() && p.id != v.you && ui.small_button(crate::i18n::tr("Exclure")).on_hover_text(crate::i18n::tr("Retire cette personne de la session.")).clicked() {
                    kick = Some(p.id);
                }
                if with_kick && v.is_host() && p.id != v.you && p.online && ui.small_button(crate::i18n::tr("Passer l'hôte")).on_hover_text(crate::i18n::tr("Cette personne devient l'hôte de la session ; tu deviens un participant.")).clicked() {
                    give_host = Some(p.id);
                }
            });
        }
        if let Some(id) = kick {
            self.mgr.party.kick(id);
        }
        if let Some(id) = give_host {
            self.mgr.party.transfer_host(id);
        }
        let now = std::time::Instant::now();
        let mut info = vec![];
        if let Some(h) = v.peers.iter().find(|p| p.host) {
            info.push(crate::i18n::tr(&format!("Hôte : {}", h.name)));
        }
        info.push(crate::i18n::tr(if v.mode == Mode::All { "Contrôle : tout le monde" } else { "Contrôle : l'hôte seul" }));
        if let Some(s) = v.since {
            info.push(crate::i18n::tr(&format!("Session ouverte depuis {}", mins(now.saturating_duration_since(s).as_secs()))));
        }
        if let Some(e) = v.expires_at {
            info.push(crate::i18n::tr(&format!("expire dans {} sans activité", mins(e.saturating_duration_since(now).as_secs()))));
        }
        if !info.is_empty() {
            ui.label(RichText::new(info.join("  ·  ")).size(12.5).color(TEXT_DIM));
        }
        if let Some(r) = &v.remote
            && (!v.is_host() || v.mode == Mode::All)
        {
            let line = if r.track.artist.is_empty() { r.track.title.clone() } else { format!("{} — {}", r.track.title, r.track.artist) };
            ui.label(
                RichText::new(crate::i18n::tr(&format!("L'hôte écoute : {line} ({} · {})", fmt_time(r.pos_now(now)), if r.playing { crate::i18n::tr("lecture") } else { crate::i18n::tr("pause") })))
                    .size(12.5)
                    .color(TEXT_DIM),
            );
        }
        if let Some(m) = &v.manual {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tr(&format!("À lancer toi-même sur ta plateforme : {}", m.label))).color(ORANGE).size(13.0));
                if let Some(url) = &m.url
                    && ui.button(crate::i18n::ts("Ouvrir sur ma plateforme")).clicked()
                {
                    let _ = crate::party::open_link(url);
                }
            });
        }
        for h in v.happenings.iter().rev().take(3) {
            let t = match h {
                Happening::Joined(n) => crate::i18n::tr(&format!("{n} a rejoint la session")),
                Happening::Left(n) => crate::i18n::tr(&format!("{n} a quitté la session")),
                Happening::BackOnline(n) => crate::i18n::tr(&format!("{n} est de retour")),
                Happening::Dropped(n) => crate::i18n::tr(&format!("{n} a perdu la connexion")),
                Happening::NewHost(n) => crate::i18n::tr(&format!("{n} est maintenant l'hôte")),
            };
            ui.label(RichText::new(t).size(12.0).color(TEXT_DIM));
        }
    }

    /// Page dédiée.
    pub(super) fn party_tab(&mut self, ui: &mut egui::Ui) {
        if super::icons::button(ui, super::icons::Icon::Left, &crate::i18n::tr("Retour"), false).clicked() {
            self.tab = Tab::Dashboard;
        }
        ui.add_space(6.0);
        title(ui, crate::i18n::ts("Écouter avec des amis"));
        ui.label(RichText::new(crate::i18n::tr("Crée une session et partage le code, ou rejoins celle d'un ami : l'hôte lance, les autres suivent (titre, pause / lecture, position).")).color(TEXT_DIM));
        ui.add_space(8.0);
        let v = self.mgr.party.view();
        let idle = !v.active();

        // 1. Pseudonyme (demandé au premier usage, ensuite conservé)
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Ton pseudonyme")).color(TEXT_DIM));
            let first = v.identity.name.is_empty();
            if first {
                ui.label(RichText::new(crate::i18n::tr("Premier usage : choisis le pseudonyme que les autres verront. Il sera conservé pour tes prochaines sessions.")).size(12.5));
            }
            let name = self.extras.party.name.get_or_insert_with(|| v.identity.name.clone());
            ui.horizontal(|ui| {
                let resp = ui.add_enabled(idle, egui::TextEdit::singleline(name).hint_text(crate::i18n::tr("2 à 24 caractères")).desired_width(220.0).char_limit(40));
                let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.add_enabled(idle, egui::Button::new(crate::i18n::tr(if first { "Valider" } else { "Enregistrer" }))).clicked() || submit) && idle {
                    self.extras.party.form_error = self.mgr.party.set_name(name).err();
                    if self.extras.party.form_error.is_none() {
                        *name = self.mgr.party.identity().name; // forme nettoyée
                    }
                }
            });
            if let Some(e) = self.extras.party.form_error.filter(|e| *e == "bad_name") {
                ui.label(RichText::new(crate::i18n::tr(error_text(e))).size(12.5).color(RED));
            }
        });
        ui.add_space(6.0);

        // 2. Plateforme
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Ta plateforme musicale")).color(TEXT_DIM));
            ui.horizontal_wrapped(|ui| {
                // le lecteur de fichiers locaux n'a pas de morceau à partager avec des amis
                let settings = self.mgr.settings();
                for c in Choice::ALL.into_iter().filter(|c| *c != Choice::Local) {
                    let p = c.platform();
                    // Spotify : la version cochée ici (web tant qu'aucune ne l'est) est celle qui est surlignée
                    let spotify_version = (c == Choice::SpotifyApp) == settings.spotify_official;
                    let on = v.identity.platform == p.id() && (p != Platform::Spotify || spotify_version);
                    let b = egui::Button::new(RichText::new(c.label()).strong().color(if on { Color32::WHITE } else { TEXT_DIM }))
                        .fill(if on { accent().gamma_multiply(0.7) } else { Color32::from_black_alpha(60) })
                        .min_size(Vec2::new(100.0, 30.0));
                    if ui.add(b).clicked() && !on {
                        self.mgr.party.set_platform(p);
                        self.mgr.set_choice(c, true);
                    }
                }
            });
            ui.label(RichText::new(crate::i18n::tr("Le titre est lancé automatiquement chez toi si toi et l'hôte êtes sur Deezer ; sur d'autres plateformes, la pause / lecture et la position sont suivies et le titre à lancer t'est indiqué.")).size(12.5).color(TEXT_DIM));
        });
        ui.add_space(6.0);

        // 3. Serveur relais
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Serveur relais")).color(TEXT_DIM));
            let relay = self.extras.party.relay.get_or_insert_with(|| v.identity.relay.clone());
            ui.horizontal(|ui| {
                ui.add_enabled(idle, egui::TextEdit::singleline(relay).hint_text("wss://mon-relais.onrender.com").desired_width(300.0).char_limit(200));
                if ui.add_enabled(idle, egui::Button::new(crate::i18n::tr("Enregistrer"))).clicked() {
                    self.extras.party.form_error = self.mgr.party.set_relay(relay).err();
                    if self.extras.party.form_error.is_none() {
                        *relay = self.mgr.party.identity().relay;
                    }
                }
            });
            match self.extras.party.form_error.filter(|e| *e == "no_relay") {
                Some(e) => {
                    ui.label(RichText::new(crate::i18n::tr("Adresse refusée : utilise une adresse wss:// (chiffrée).")).size(12.5).color(RED));
                    let _ = e;
                }
                None if v.identity.relay.is_empty() => {
                    ui.label(RichText::new(crate::i18n::tr("Aucun serveur renseigné : héberge le relais fourni (dossier « relay » du projet, guide DEPLOY.md) puis colle son adresse ici. Tous les amis doivent utiliser la même adresse.")).size(12.5).color(ORANGE));
                }
                None => {
                    ui.label(RichText::new(crate::i18n::tr("Seuls ton pseudonyme, ta plateforme et ce que tu écoutes transitent par le relais ; rien n'est conservé après la session.")).size(12.5).color(TEXT_DIM));
                }
            }
        });
        ui.add_space(6.0);

        // 4. Session
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Session")).color(TEXT_DIM));
            let (color, label) = status_chip(&v.status);
            ui.horizontal_wrapped(|ui| {
                dot(ui, color);
                ui.label(RichText::new(label).strong());
            });
            if let Status::Failed(e) = &v.status {
                ui.label(RichText::new(crate::i18n::tr(error_text(e))).color(Color32::from_rgb(0xE8, 0x9A, 0x6A)));
            }
            if !idle {
                if let Some(code) = &v.code {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(mc_relay::proto::format_code(code)).size(28.0).monospace().strong().color(accent()));
                        if ui.button(crate::i18n::tr("Copier le code")).clicked() {
                            ui.ctx().copy_text(mc_relay::proto::format_code(code));
                            self.notice = Some((crate::i18n::tr("Code copié : envoie-le à tes amis."), false));
                        }
                    });
                    ui.label(RichText::new(crate::i18n::tr("Donne ce code à tes amis : ils le saisissent dans « Rejoindre une session ».")).size(12.5).color(TEXT_DIM));
                }
                self.party_live_info(ui, &v, true);
                if v.is_host() && v.status == Status::Connected {
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Qui contrôle la lecture :"));
                        let mut all = v.mode == Mode::All;
                        let a = ui.selectable_value(&mut all, false, crate::i18n::tr("L'hôte seul")).clicked();
                        let b = ui.selectable_value(&mut all, true, crate::i18n::tr("Tout le monde")).clicked();
                        if a || b {
                            self.mgr.party.set_mode(if all { Mode::All } else { Mode::Host });
                        }
                    });
                }
                if (!v.is_host() || v.mode == Mode::All) && v.status == Status::Connected {
                    let mut follow = v.follow;
                    if ui.checkbox(&mut follow, crate::i18n::tr("Suivre l'hôte automatiquement")).on_hover_text(crate::i18n::tr("Décoche pour écouter autre chose sans quitter la session.")).changed() {
                        self.mgr.party.set_follow(follow);
                    }
                }
                ui.add_space(6.0);
                if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("Quitter la session")).color(Color32::WHITE)).fill(RED.gamma_multiply(0.7))).clicked() {
                    self.mgr.party.leave();
                }
            } else {
                ui.add_space(6.0);
                let ready = !v.identity.name.is_empty() && !v.identity.relay.is_empty();
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Qui contrôle la lecture :"));
                    ui.selectable_value(&mut self.extras.party.create_all, false, crate::i18n::tr("L'hôte seul"));
                    ui.selectable_value(&mut self.extras.party.create_all, true, crate::i18n::tr("Tout le monde"))
                        .on_hover_text(crate::i18n::tr("Chaque participant peut mettre en pause, avancer ou changer de titre pour tout le monde."));
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(ready, egui::Button::new(RichText::new(crate::i18n::tr("Créer une session")).strong()).min_size(Vec2::new(160.0, 32.0))).clicked() {
                        self.mgr.party.create_with(if self.extras.party.create_all { Mode::All } else { Mode::Host });
                    }
                    if !ready {
                        ui.label(RichText::new(crate::i18n::tr("Choisis d'abord un pseudonyme et renseigne le serveur.")).size(12.5).color(TEXT_DIM));
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new(crate::i18n::tr("Rejoindre une session")).color(TEXT_DIM));
                ui.horizontal(|ui| {
                    let resp = ui.add(egui::TextEdit::singleline(&mut self.extras.party.code).hint_text("ABCD-EFGH").desired_width(160.0).char_limit(20).font(egui::TextStyle::Monospace));
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let go = ui.add_enabled(ready && !self.extras.party.code.trim().is_empty(), egui::Button::new(crate::i18n::tr("Rejoindre")).min_size(Vec2::new(100.0, 28.0))).clicked();
                    if (go || enter) && ready {
                        let code = self.extras.party.code.clone();
                        self.mgr.party.join(&code);
                    }
                });
            }
        });
    }
}
