//! Page « Bot Discord » (un seul bot hébergé pour tout le monde), carte du tableau de bord et télécommande des amis autorisés.

use super::icons::{self, Icon};
use super::*;
use crate::globalbot::{GlobalView, Link, Person, StatusMode};
use crate::voice::queue::Repeat;
use crate::voice::{AccountStatus, PlayState};

/// Saisies de la page (réglages avancés et ajout d'un dossier).
#[derive(Default)]
pub struct GlobalForm {
    url: Option<String>,
    client_id: Option<String>,
    settings_error: Option<String>,
    /// Volume en cours de glissement d'un ami : envoyé seulement au relâchement, pour ne pas saturer le serveur.
    remote_volume: Option<f32>,
    /// Personne à qui passer l'hôte, en attente de confirmation.
    transfer_to: Option<String>,
}

pub(super) fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

pub(super) fn chip(ui: &mut egui::Ui, color: Color32, text: String) {
    ui.horizontal_wrapped(|ui| {
        dot(ui, color);
        ui.label(RichText::new(text).strong());
    });
}

pub(super) fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(crate::i18n::tr(text)).size(12.5).color(TEXT_DIM));
}

fn problem(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(crate::i18n::tr(text)).size(12.5).color(Color32::from_rgb(0xE8, 0x9A, 0x6A)));
}

impl GuiApp {
    pub(super) fn bot_tab(&mut self, ui: &mut egui::Ui) {
        if icons::button(ui, Icon::Left, &crate::i18n::tr("Retour"), false).clicked() {
            self.tab = Tab::Dashboard;
        }
        ui.add_space(6.0);
        title(ui, crate::i18n::ts("Bot Discord"));
        ui.label(RichText::new(crate::i18n::tr("Fais jouer tes propres fichiers audio dans un salon vocal Discord : connecte ton compte, entre dans un salon vocal, lance le bot.")).color(TEXT_DIM));
        ui.add_space(8.0);
        card(ui, |ui| {
            icons::label(ui, Icon::Warn, RichText::new(crate::i18n::tr("Fichiers audio à toi uniquement")).strong(), ORANGE);
            note(ui, "Le bot ne lit que des fichiers qui sont sur cet ordinateur (mp3, flac, ogg, wav, m4a, aac) : tes achats, tes créations, de la musique libre de droits. Il ne diffuse jamais Deezer, Spotify ni YouTube : leurs conditions d'utilisation interdisent de rediffuser leur contenu par un bot.");
        });
        ui.add_space(6.0);
        let v = self.mgr.global.view();
        self.global_account_card(ui, &v);
        ui.add_space(6.0);
        let logged_in = matches!(v.account, AccountStatus::In(_));
        if logged_in {
            self.global_servers_card(ui, &v);
            ui.add_space(6.0);
        }
        // Le lecteur est toujours là (comme avant), sauf quand on suit la session d'un ami : c'est alors sa télécommande.
        match v.session.clone() {
            Some(s) => {
                self.global_session_card(ui, &v, &s);
                ui.add_space(6.0);
                if s.mine {
                    self.global_player_card(ui, &v);
                } else {
                    self.global_remote_card(ui, &v, &s);
                }
                ui.add_space(6.0);
            }
            None => {
                self.global_player_card(ui, &v);
                ui.add_space(6.0);
            }
        }
        if logged_in {
            self.global_settings_card(ui, &v);
        }
    }

    /// 1. Compte Discord + état de la connexion au serveur du bot.
    fn global_account_card(&mut self, ui: &mut egui::Ui, v: &GlobalView) {
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("1. Ton compte Discord")).color(TEXT_DIM));
            match &v.account {
                AccountStatus::Out => chip(ui, GREY, crate::i18n::tr("Non connecté")),
                AccountStatus::LoggingIn => chip(ui, ORANGE, crate::i18n::tr("Connexion en cours : termine dans ton navigateur…")),
                AccountStatus::In(n) if n.is_empty() => chip(ui, GREEN, crate::i18n::tr("Connecté")),
                AccountStatus::In(n) => chip(ui, GREEN, format!("{} {}", crate::i18n::tr("Connecté :"), n)),
                AccountStatus::Failed(e) => {
                    chip(ui, RED, crate::i18n::tr("Connexion impossible"));
                    problem(ui, e);
                }
            }
            if matches!(v.account, AccountStatus::In(_)) {
                match &v.link {
                    Link::Off => chip(ui, GREY, crate::i18n::tr("Bot : déconnecté")),
                    Link::Connecting => chip(ui, ORANGE, crate::i18n::tr("Bot : connexion…")),
                    Link::Waking => {
                        chip(ui, ORANGE, crate::i18n::tr("Bot : le serveur gratuit se réveille…"));
                        note(ui, "Il dort après quelques minutes sans utilisation et met environ une minute à démarrer.");
                    }
                    Link::Online => chip(ui, GREEN, crate::i18n::tr("Bot : connecté")),
                    Link::Failed(e) => {
                        chip(ui, RED, crate::i18n::tr("Bot : injoignable"));
                        problem(ui, e);
                    }
                }
            }
            ui.horizontal(|ui| match &v.account {
                AccountStatus::LoggingIn => {
                    if ui.button(crate::i18n::tr("Annuler")).clicked() {
                        self.mgr.global.cancel_login();
                    }
                }
                AccountStatus::In(_) => {
                    if ui.button(crate::i18n::tr("Se déconnecter")).clicked() {
                        self.mgr.global.logout();
                    }
                    if ui.button(crate::i18n::tr("Actualiser")).clicked() {
                        self.mgr.global.refresh();
                    }
                }
                _ => {
                    if ui.add_enabled(!v.settings.client_id.is_empty(), egui::Button::new(crate::i18n::tr("Se connecter avec Discord"))).clicked() {
                        self.mgr.global.login();
                    }
                }
            });
            note(ui, "Seules les autorisations « identify » et « guilds » sont demandées : ton nom et la liste de tes serveurs. Le bot ne lit aucun message.");
            if let Some(m) = &v.message {
                ui.label(RichText::new(m).size(12.5).color(Color32::from_rgb(0xE8, 0x9A, 0x6A)));
            }
        });
    }

    /// 2. Serveurs où le bot est présent : lancer le bot dans son salon vocal, ou rejoindre la commande d'un ami.
    fn global_servers_card(&mut self, ui: &mut egui::Ui, v: &GlobalView) {
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("2. Serveur et salon vocal")).color(TEXT_DIM));
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Actualiser les serveurs")).clicked() {
                    self.mgr.global.refresh();
                }
                if !v.settings.client_id.is_empty() && ui.button(crate::i18n::tr("Inviter le bot")).on_hover_text(crate::i18n::tr("Ajoute le bot à un serveur dont tu gères les membres")).clicked() {
                    let url = crate::voice::api::invite_url(&crate::voice::api::Endpoints::default(), &v.settings.client_id);
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            });
            if v.guilds.is_empty() {
                note(ui, "Aucun serveur à proposer : invite le bot sur un serveur dont tu es membre, puis actualise.");
                return;
            }
            note(ui, "Place-toi dans un salon vocal du serveur : le bot rejoint celui où tu es.");
            for g in &v.guilds {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&g.name).strong());
                    match (&g.channel, &g.session) {
                        (_, Some((owner, mine, allowed))) => {
                            let tag = if *mine { crate::i18n::tr("ta session") } else { format!("{} {}", crate::i18n::tr("session de"), owner) };
                            ui.label(RichText::new(tag).size(12.5).color(GREEN));
                            if !*mine && *allowed {
                                ui.label(RichText::new(crate::i18n::tr("tu peux contrôler")).size(12.5).color(TEXT_DIM));
                            }
                        }
                        (Some(c), None) => {
                            ui.label(RichText::new(format!("🔊 {c}")).size(12.5).color(TEXT_DIM));
                        }
                        (None, None) => {
                            ui.label(RichText::new(crate::i18n::tr("pas dans un salon vocal")).size(12.5).color(TEXT_DIM));
                        }
                    }
                    let mine_session = v.session.as_ref().is_some_and(|s| s.guild == g.id);
                    match &g.session {
                        None if g.channel.is_some() => {
                            if ui.button(crate::i18n::tr("Lancer le bot ici")).clicked() {
                                self.mgr.global.start_session(&g.id);
                            }
                        }
                        Some((_, mine, _))
                            if !*mine
                                && !mine_session
                                && ui.button(crate::i18n::tr("Contrôler")).on_hover_text(crate::i18n::tr("Suivre la session : tu pourras la commander si son hôte t'y autorise")).clicked() =>
                        {
                            self.mgr.global.join_session(&g.id);
                        }
                        _ => {}
                    }
                });
            }
        });
    }

    /// Session en cours : hôte, salon, personnes présentes et autorisations.
    fn global_session_card(&mut self, ui: &mut egui::Ui, v: &GlobalView, s: &crate::globalbot::SessionInfo) {
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Session")).color(TEXT_DIM));
            chip(ui, GREEN, format!("{} · {}", s.guild_name, s.channel_name));
            if s.mine {
                note(ui, "Tu es l'hôte : toi seul et les personnes autorisées ci-dessous commandent la lecture.");
                note(ui, "Commandes Discord : tape /aide dans le salon pour les voir (pause, suivant, volume, playlists…).");
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Actualiser la liste")).clicked() {
                        self.mgr.global.refresh_members();
                    }
                    if ui.button(crate::i18n::tr("Arrêter et faire quitter le bot")).clicked() {
                        self.mgr.global.leave();
                    }
                });
                let others: Vec<&Person> = v.members.iter().collect();
                if others.is_empty() {
                    note(ui, "Personne d'autre dans le salon vocal.");
                }
                for p in others {
                    ui.horizontal(|ui| {
                        ui.label(&p.name);
                        if p.allowed {
                            ui.label(RichText::new(crate::i18n::tr("autorisé")).size(12.5).color(GREEN));
                            if ui.small_button(crate::i18n::tr("Retirer")).clicked() {
                                self.mgr.global.deny(&p.id);
                            }
                        } else if ui.small_button(crate::i18n::tr("Autoriser")).on_hover_text(crate::i18n::tr("Cette personne pourra mettre en pause, passer, changer le volume")).clicked() {
                            self.mgr.global.allow(&p.id);
                        }
                        // un second clic confirme : le geste arrête la musique
                        let asked = self.extras.global.transfer_to.as_deref() == Some(p.id.as_str());
                        let label = if asked { crate::i18n::tr("Confirmer") } else { crate::i18n::tr("Passer l'hôte") };
                        if ui.small_button(label).on_hover_text(crate::i18n::tr("La musique viendra de ses fichiers : son Music Compagnon doit être ouvert")).clicked() {
                            if asked {
                                self.mgr.global.transfer_host(&p.id);
                                self.extras.global.transfer_to = None;
                            } else {
                                self.extras.global.transfer_to = Some(p.id.clone());
                            }
                        }
                    });
                }
            } else {
                ui.label(RichText::new(format!("{} {}", crate::i18n::tr("Hôte :"), s.owner)).color(TEXT_DIM));
                if ui.button(crate::i18n::tr("Ne plus suivre")).clicked() {
                    self.mgr.global.part_session();
                }
            }
        });
    }

    /// Lecteur de l'hôte.
    pub(super) fn global_player_card(&mut self, ui: &mut egui::Ui, v: &GlobalView) {
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Bot Discord")).color(TEXT_DIM));
            let n = &v.now;
            if v.preparing {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(crate::i18n::tr("Préparation du titre…")).size(12.5).color(TEXT_DIM));
                });
            }
            if v.session.is_none() {
                note(ui, "Le bot n'est dans aucun salon : entre dans un salon vocal, puis clique sur « Lancer le bot ici » dans la page « Bot Discord ».");
            } else if n.state == PlayState::Stopped {
                if !v.preparing {
                    note(ui, "Rien en lecture : lance une playlist.");
                }
            } else {
                ui.label(RichText::new(&n.title).size(17.0).strong());
                if !n.artist.is_empty() {
                    ui.label(RichText::new(&n.artist).color(TEXT_DIM));
                }
                let frac = n.duration.filter(|d| *d > 0.0).map_or(0.0, |d| (n.position / d) as f32);
                let text = match n.duration {
                    Some(d) => format!("{} / {}", clock(n.position), clock(d)),
                    None => clock(n.position),
                };
                ui.add(egui::ProgressBar::new(frac.clamp(0.0, 1.0)).text(text).desired_width(ui.available_width().min(420.0)));
                ui.label(RichText::new(format!("{} / {}", n.number, n.total)).size(12.5).color(TEXT_DIM));
            }
            let active = n.state != PlayState::Stopped;
            ui.horizontal(|ui| {
                ui.add_enabled_ui(active, |ui| {
                    if icons::tool(ui, Icon::SkipBack, &crate::i18n::tr("Précédent")).clicked() {
                        self.mgr.global.previous();
                    }
                    if n.state == PlayState::Playing {
                        if icons::tool(ui, Icon::Pause, &crate::i18n::tr("Pause")).clicked() {
                            self.mgr.global.pause();
                        }
                    } else if icons::tool(ui, Icon::Play, &crate::i18n::tr("Reprendre")).clicked() {
                        self.mgr.global.resume();
                    }
                    if icons::tool(ui, Icon::SkipForward, &crate::i18n::tr("Suivant")).clicked() {
                        self.mgr.global.next();
                    }
                });
                ui.add_enabled_ui(v.session.is_some(), |ui| {
                    if icons::tool(ui, Icon::Stop, &crate::i18n::tr("Arrêter et quitter le salon")).clicked() {
                        self.mgr.global.leave();
                    }
                });
                if ui.button(crate::i18n::tr("Playlists")).on_hover_text(crate::i18n::tr("Choisir une playlist à jouer dans le salon vocal")).clicked() {
                    self.overlay.playlists().open_for_bot(ui.ctx());
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Volume"));
                let mut vol = v.volume * 100.0;
                if ui.add(egui::Slider::new(&mut vol, 0.0..=100.0).suffix(" %")).changed() {
                    self.mgr.global.set_volume(vol / 100.0);
                }
            });
            ui.horizontal(|ui| {
                if icons::toggle(ui, Icon::Shuffle, v.shuffle, &crate::i18n::tr("Aléatoire")).clicked() {
                    self.mgr.global.toggle_shuffle();
                }
                let (rep_icon, rep) = match v.repeat {
                    Repeat::Off => (Icon::Repeat, "Répétition : non"),
                    Repeat::All => (Icon::Repeat, "Répétition : la file"),
                    Repeat::One => (Icon::RepeatOne, "Répétition : le titre"),
                };
                if icons::toggle(ui, rep_icon, v.repeat != Repeat::Off, &crate::i18n::tr(rep)).clicked() {
                    self.mgr.global.cycle_repeat();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::i18n::tr("Statut du salon vocal :"));
                let current = v.settings.status();
                for (mode, label) in [(StatusMode::Lyrics, "Paroles"), (StatusMode::Title, "Titre et artiste"), (StatusMode::Off, "Rien")] {
                    if ui.radio(current == mode, crate::i18n::tr(label)).clicked() {
                        self.mgr.global.set_status(mode);
                    }
                }
            });
        });
    }

    /// Télécommande d'un ami autorisé : voit ce que l'hôte joue et envoie des commandes que l'hôte exécute.
    fn global_remote_card(&mut self, ui: &mut egui::Ui, v: &GlobalView, s: &crate::globalbot::SessionInfo) {
        let allowed = v.guilds.iter().find(|g| g.id == s.guild).and_then(|g| g.session.as_ref()).is_some_and(|x| x.2);
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Télécommande")).color(TEXT_DIM));
            // même quand l'hôte ne joue rien : c'est justement là qu'on choisit quoi lancer
            if allowed && ui.button(crate::i18n::tr("Playlists")).on_hover_text(crate::i18n::tr("Choisir une playlist de l'hôte, voir la file d'attente")).clicked() {
                self.overlay.playlists().open_for_bot(ui.ctx());
            }
            let Some(r) = &v.remote else {
                note(ui, "L'hôte ne joue rien pour l'instant.");
                return;
            };
            ui.label(RichText::new(&r.title).size(17.0).strong());
            if !r.artist.is_empty() {
                ui.label(RichText::new(&r.artist).color(TEXT_DIM));
            }
            ui.label(RichText::new(format!("{} / {}", r.number, r.total)).size(12.5).color(TEXT_DIM));
            if !allowed {
                note(ui, "L'hôte ne t'a pas encore autorisé à commander la lecture.");
                return;
            }
            ui.horizontal(|ui| {
                if icons::tool(ui, Icon::SkipBack, &crate::i18n::tr("Précédent")).clicked() {
                    self.mgr.global.remote("prev", None);
                }
                if icons::tool(ui, if r.playing { Icon::Pause } else { Icon::Play }, &crate::i18n::tr(if r.playing { "Pause" } else { "Reprendre" })).clicked() {
                    self.mgr.global.remote("toggle", None);
                }
                if icons::tool(ui, Icon::SkipForward, &crate::i18n::tr("Suivant")).clicked() {
                    self.mgr.global.remote("next", None);
                }
                if icons::toggle(ui, Icon::Shuffle, r.shuffle, &crate::i18n::tr("Aléatoire")).clicked() {
                    self.mgr.global.remote("shuffle", None);
                }
                let (rep_icon, rep) = match r.repeat {
                    Repeat::Off => (Icon::Repeat, "Répétition : non"),
                    Repeat::All => (Icon::Repeat, "Répétition : la file"),
                    Repeat::One => (Icon::RepeatOne, "Répétition : le titre"),
                };
                if icons::toggle(ui, rep_icon, r.repeat != Repeat::Off, &crate::i18n::tr(rep)).clicked() {
                    self.mgr.global.remote("repeat", None);
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Volume"));
                let mut vol = self.extras.global.remote_volume.unwrap_or(r.volume) * 100.0;
                let resp = ui.add(egui::Slider::new(&mut vol, 0.0..=100.0).suffix(" %"));
                if resp.changed() {
                    self.extras.global.remote_volume = Some(vol / 100.0);
                }
                // Une seule commande au relâchement : le serveur limite le rythme des ordres.
                if (resp.drag_stopped() || (resp.changed() && !resp.dragged()))
                    && let Some(x) = self.extras.global.remote_volume.take()
                {
                    self.mgr.global.remote("volume", Some(x));
                }
            });
        });
    }

    /// Réglages avancés : adresse du serveur du bot et identifiant de l'application Discord.
    fn global_settings_card(&mut self, ui: &mut egui::Ui, v: &GlobalView) {
        egui::CollapsingHeader::new(crate::i18n::tr("Réglages avancés")).id_salt("global_adv").show(ui, |ui| {
            let url = self.extras.global.url.get_or_insert_with(|| v.settings.url.clone());
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Serveur du bot"));
                ui.add(egui::TextEdit::singleline(url).desired_width(300.0).char_limit(200));
            });
            let cid = self.extras.global.client_id.get_or_insert_with(|| v.settings.client_id.clone());
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Client ID"));
                ui.add(egui::TextEdit::singleline(cid).desired_width(200.0).char_limit(24));
            });
            if ui.button(crate::i18n::tr("Enregistrer")).clicked() {
                let (u, c) = (self.extras.global.url.clone().unwrap_or_default(), self.extras.global.client_id.clone().unwrap_or_default());
                self.extras.global.settings_error = self.mgr.global.set_server(&u, &c).err().map(str::to_string);
            }
            if let Some(e) = &self.extras.global.settings_error {
                ui.label(RichText::new(crate::i18n::tr(e)).size(12.5).color(RED));
            }
            note(ui, "Ne change ces valeurs que pour utiliser un autre bot hébergé : changer le Client ID te déconnecte de Discord.");
        });
    }

    /// Carte du tableau de bord : lecteur de l'hôte ou télécommande. Renvoie vrai si quelque chose est affiché.
    pub(super) fn global_dash_card(&mut self, ui: &mut egui::Ui) -> bool {
        let v = self.mgr.global.view();
        match v.session.clone() {
            Some(s) if !s.mine => self.global_remote_card(ui, &v, &s),
            None if !matches!(v.account, AccountStatus::In(_)) => return false,
            _ => self.global_player_card(ui, &v),
        }
        true
    }
}
