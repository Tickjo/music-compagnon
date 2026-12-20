//! Page « Bot vocal Discord » : configuration guidée (application Discord, jeton du bot, compte), choix du serveur et du salon,
//! bibliothèque de fichiers audio locaux et lecteur. Toute la logique est dans `crate::voice` ; ici, seulement l'affichage.

use super::icons::{self, Icon};
use super::*;
use crate::voice::queue::Repeat;
use crate::voice::{AccountStatus, BotStatus, ConnStatus, PlayState, VoiceView};

/// Saisies de la page (ce qui n'est pas encore validé).
#[derive(Default)]
pub struct VoiceForm {
    client_id: Option<String>,
    /// Jeton collé par l'utilisateur : vidé dès qu'il est envoyé, jamais réaffiché.
    token: String,
    path: String,
    path_error: Option<String>,
    client_error: Option<String>,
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

impl GuiApp {
    pub(super) fn voice_tab(&mut self, ui: &mut egui::Ui) {
        if icons::button(ui, Icon::Left, &crate::i18n::tr("Retour"), false).clicked() {
            self.tab = Tab::Dashboard;
        }
        ui.add_space(6.0);
        title(ui, crate::i18n::ts("Bot vocal Discord"));
        ui.label(RichText::new(crate::i18n::tr("Fais jouer tes propres fichiers audio dans un salon vocal Discord, depuis l'application : lecture, pause, titre suivant, arrêt.")).color(TEXT_DIM));
        ui.add_space(8.0);
        // Deux façons de faire jouer ses fichiers : son propre bot (jeton à soi) ou le bot global (un seul bot pour tout le monde).
        let global = self.mgr.global.enabled();
        ui.horizontal(|ui| {
            if ui.selectable_label(!global, crate::i18n::tr("Mon propre bot")).on_hover_text(crate::i18n::tr("Tu crées ton bot Discord et gardes son jeton sur cet ordinateur")).clicked() && global {
                self.mgr.global.set_enabled(false);
            }
            if ui.selectable_label(global, crate::i18n::tr("Bot global")).on_hover_text(crate::i18n::tr("Un seul bot pour tout le monde : rien à créer, tu te connectes avec ton compte Discord")).clicked() && !global {
                self.mgr.global.set_enabled(true);
            }
        });
        ui.add_space(6.0);
        if global {
            self.global_tab(ui);
            return;
        }
        let v = self.mgr.voice.view();

        card(ui, |ui| {
            icons::label(ui, Icon::Warn, RichText::new(crate::i18n::tr("Fichiers audio à toi uniquement")).strong(), ORANGE);
            note(ui, "Le bot ne lit que des fichiers qui sont sur cet ordinateur (mp3, flac, ogg, wav, m4a, aac) : tes achats, tes créations, de la musique libre de droits. Il ne diffuse jamais Deezer, Spotify ni YouTube : leurs conditions d'utilisation interdisent de rediffuser leur contenu par un bot.");
        });
        ui.add_space(6.0);

        let ready = matches!(v.bot, BotStatus::Ready(_)) && matches!(v.account, AccountStatus::In(_));
        if !ready {
            card(ui, |ui| {
                icons::label(ui, Icon::Warn, RichText::new(crate::i18n::tr("Configuration à terminer")).strong(), ORANGE);
                note(ui, "Il faut ton bot Discord (jeton) et ton compte Discord connectés. L'installation se fait pas à pas dans le tuto.");
                if ui.button(crate::i18n::tr("Ouvrir le tuto du bot vocal")).clicked() {
                    self.tab = Tab::Tuto;
                    self.tuto_page = Some(super::tuto::TutoPage::VoiceBot);
                }
            });
            ui.add_space(6.0);
        }
        self.voice_target_card(ui, &v);
        ui.add_space(6.0);
        self.voice_library_card(ui, &v);
        ui.add_space(6.0);
        self.voice_player_card(ui, &v, "3. Lecteur");
        if let Some(m) = &v.message {
            ui.add_space(6.0);
            ui.label(RichText::new(crate::i18n::tr(m)).color(Color32::from_rgb(0xE8, 0x9A, 0x6A)));
        }
        if v.now.state == PlayState::Playing {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// 1. Application Discord : identifiant public + jeton du bot (chiffré sur cet ordinateur).
    pub(super) fn voice_setup_card(&mut self, ui: &mut egui::Ui, v: &VoiceView) {
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("1. Ton bot Discord")).color(TEXT_DIM));
            ui.collapsing(crate::i18n::tr("Comment le créer ? (une seule fois)"), |ui| {
                for step in [
                    "Ouvre discord.com/developers/applications et crée une « New Application ».",
                    "Onglet « Bot » : « Reset Token » puis copie le jeton, et colle-le plus bas. Les « Privileged Gateway Intents » restent désactivés.",
                    "Onglet « OAuth2 » : copie le « Client ID » (champ ci-dessous) et active l'option « Public Client ».",
                    "Toujours dans « OAuth2 » : ajoute la redirection http://127.0.0.1:47655/callback .",
                    "Clique sur « Inviter le bot » et choisis ton serveur. Le bot demande seulement : voir le salon, se connecter, parler, et écrire une phrase à son arrivée.",
                ] {
                    ui.label(RichText::new(format!("• {}", crate::i18n::tr(step))).size(12.5));
                }
            });
            let cid = self.extras.voice.client_id.get_or_insert_with(|| v.settings.client_id.clone());
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Client ID"));
                ui.add(egui::TextEdit::singleline(cid).hint_text("123456789012345678").desired_width(200.0).char_limit(24));
                if ui.button(crate::i18n::tr("Enregistrer")).clicked() {
                    self.extras.voice.client_error = self.mgr.voice.set_client_id(cid).err().map(String::from);
                }
                if let Some(url) = self.mgr.voice.invite_url()
                    && icons::button(ui, Icon::Globe, &crate::i18n::tr("Inviter le bot"), false).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
            });
            if let Some(e) = &self.extras.voice.client_error {
                ui.label(RichText::new(crate::i18n::tr(e)).size(12.5).color(RED));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Jeton du bot"));
                ui.add(egui::TextEdit::singleline(&mut self.extras.voice.token).password(true).hint_text(crate::i18n::tr("colle le jeton ici")).desired_width(240.0).char_limit(120));
                let can = !self.extras.voice.token.trim().is_empty();
                if ui.add_enabled(can, egui::Button::new(crate::i18n::tr("Enregistrer et connecter"))).clicked() {
                    self.mgr.voice.save_bot_token(&std::mem::take(&mut self.extras.voice.token));
                }
            });
            note(ui, "Le jeton est chiffré sur cet ordinateur (Windows), n'apparaît jamais dans les réglages ni le journal, et ne quitte pas l'application sauf vers Discord.");
            ui.add_space(4.0);
            match &v.bot {
                BotStatus::NoToken => chip(ui, GREY, crate::i18n::tr("Aucun jeton enregistré")),
                BotStatus::Off => chip(ui, GREY, crate::i18n::tr("Bot déconnecté")),
                BotStatus::Connecting => chip(ui, ORANGE, crate::i18n::tr("Connexion du bot…")),
                BotStatus::Ready(name) => chip(ui, GREEN, format!("{} {}", crate::i18n::tr("Bot connecté :"), name)),
                BotStatus::Failed(e) => {
                    chip(ui, RED, crate::i18n::tr("Bot déconnecté"));
                    ui.label(RichText::new(crate::i18n::tr(e)).size(12.5).color(Color32::from_rgb(0xE8, 0x9A, 0x6A)));
                }
            }
            if v.bot != BotStatus::NoToken {
                ui.horizontal(|ui| {
                    let on = !matches!(v.bot, BotStatus::Off);
                    if on {
                        if ui.button(crate::i18n::tr("Déconnecter le bot")).clicked() {
                            self.mgr.voice.set_bot_enabled(false);
                        }
                    } else if ui.button(crate::i18n::tr("Connecter le bot")).clicked() {
                        self.mgr.voice.set_bot_enabled(true);
                    }
                    if ui.button(crate::i18n::tr("Oublier le jeton")).clicked() {
                        self.mgr.voice.forget_bot_token();
                    }
                });
            }
        });
    }

    /// 2. Compte Discord de l'utilisateur (OAuth2) : sert uniquement à lister ses serveurs.
    pub(super) fn voice_account_card(&mut self, ui: &mut egui::Ui, v: &VoiceView) {
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("2. Ton compte Discord")).color(TEXT_DIM));
            match &v.account {
                AccountStatus::Out => chip(ui, GREY, crate::i18n::tr("Non connecté")),
                AccountStatus::LoggingIn => chip(ui, ORANGE, crate::i18n::tr("Connexion en cours : termine dans ton navigateur…")),
                AccountStatus::In(n) if n.is_empty() => chip(ui, GREEN, crate::i18n::tr("Connecté")),
                AccountStatus::In(n) => chip(ui, GREEN, format!("{} {}", crate::i18n::tr("Connecté :"), n)),
                AccountStatus::Failed(e) => {
                    chip(ui, RED, crate::i18n::tr("Connexion impossible"));
                    ui.label(RichText::new(crate::i18n::tr(e)).size(12.5).color(Color32::from_rgb(0xE8, 0x9A, 0x6A)));
                }
            }
            ui.horizontal(|ui| match &v.account {
                AccountStatus::LoggingIn => {
                    if ui.button(crate::i18n::tr("Annuler")).clicked() {
                        self.mgr.voice.cancel_login();
                    }
                }
                AccountStatus::In(_) => {
                    if ui.button(crate::i18n::tr("Se déconnecter")).clicked() {
                        self.mgr.voice.logout();
                    }
                }
                _ => {
                    if ui.add_enabled(!v.settings.client_id.is_empty(), egui::Button::new(crate::i18n::tr("Se connecter avec Discord"))).clicked() {
                        self.mgr.voice.login();
                    }
                }
            });
            note(ui, "Seules les autorisations « identify » et « guilds » sont demandées : ton nom et la liste de tes serveurs. Le bot ne lit aucun message.");
        });
    }

    /// 3. Serveur et salon vocal.
    fn voice_target_card(&mut self, ui: &mut egui::Ui, v: &VoiceView) {
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("1. Serveur et salon vocal")).color(TEXT_DIM));
            ui.horizontal(|ui| {
                if ui.add_enabled(!v.servers_loading, egui::Button::new(crate::i18n::tr("Actualiser les serveurs"))).clicked() {
                    self.mgr.voice.refresh_servers();
                }
                if v.servers_loading {
                    ui.add(egui::Spinner::new());
                }
            });
            if v.servers.is_empty() {
                if !v.servers_loading {
                    note(ui, "Aucun serveur à proposer : connecte le bot et ton compte, et invite le bot sur un serveur dont tu es membre.");
                }
                return;
            }
            let guild_name = v.servers.iter().find(|s| s.id == v.settings.guild_id).map(|s| s.name.clone()).unwrap_or_else(|| crate::i18n::tr("Choisir un serveur"));
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Serveur"));
                egui::ComboBox::from_id_salt("voice_server").selected_text(guild_name).width(240.0).show_ui(ui, |ui| {
                    for s in &v.servers {
                        if ui.selectable_label(s.id == v.settings.guild_id, &s.name).clicked() {
                            self.mgr.voice.select_server(&s.id);
                        }
                    }
                });
            });
            if v.settings.guild_id.is_empty() {
                return;
            }
            let chan_name = v.channels.iter().find(|c| c.id == v.settings.channel_id).map(|c| c.name.clone()).unwrap_or_else(|| crate::i18n::tr("Choisir un salon"));
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Salon"));
                egui::ComboBox::from_id_salt("voice_channel").selected_text(chan_name).width(240.0).show_ui(ui, |ui| {
                    for c in &v.channels {
                        let text = match c.missing {
                            Some(why) => format!("{}  ({})", c.name, crate::i18n::tr(why)),
                            None => c.name.clone(),
                        };
                        if ui.add_enabled(c.usable, egui::Button::selectable(c.id == v.settings.channel_id, text)).clicked() {
                            self.mgr.voice.select_channel(&c.id);
                        }
                    }
                });
                if v.channels_loading {
                    ui.add(egui::Spinner::new());
                }
            });
            if v.channels.is_empty() && !v.channels_loading {
                note(ui, "Aucun salon vocal visible pour le bot sur ce serveur.");
            }
        });
    }

    /// 4. Fichiers audio : dossiers (playlists) et fichiers isolés, ajoutés par chemin ou par glisser-déposer.
    fn voice_library_card(&mut self, ui: &mut egui::Ui, v: &VoiceView) {
        let dropped = ui.ctx().input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>());
        for p in dropped {
            self.extras.voice.path_error = self.mgr.voice.add_path(&p.to_string_lossy()).err();
        }
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("2. Tes fichiers audio")).color(TEXT_DIM));
            ui.horizontal(|ui| {
                let resp = ui.add(egui::TextEdit::singleline(&mut self.extras.voice.path).hint_text(crate::i18n::tr("Dossier ou fichier (ou glisse-le ici)")).desired_width(320.0).char_limit(400));
                let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button(crate::i18n::tr("Ajouter")).clicked() || submit) && !self.extras.voice.path.trim().is_empty() {
                    match self.mgr.voice.add_path(&self.extras.voice.path) {
                        Ok(()) => {
                            self.extras.voice.path.clear();
                            self.extras.voice.path_error = None;
                        }
                        Err(e) => self.extras.voice.path_error = Some(e),
                    }
                }
                if ui.button(crate::i18n::tr("Actualiser")).clicked() {
                    self.mgr.voice.rescan();
                }
            });
            if let Some(e) = &self.extras.voice.path_error {
                ui.label(RichText::new(crate::i18n::tr(e)).size(12.5).color(RED));
            }
            if v.playlists.is_empty() && v.single_files == 0 {
                note(ui, "Un dossier devient une playlist : ses sous-dossiers sont inclus.");
            }
            for (i, p) in v.playlists.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(p.tracks > 0, |ui| {
                        if icons::button(ui, Icon::Play, &p.name, false).on_hover_text(&p.path).clicked() {
                            self.mgr.voice.play_playlist(i, 0);
                        }
                    });
                    let count = if p.missing { crate::i18n::tr("dossier introuvable") } else { format!("{} {}", p.tracks, crate::i18n::tr("titres")) };
                    ui.label(RichText::new(count).size(12.5).color(if p.missing { RED } else { TEXT_DIM }));
                    if ui.small_button("✕").on_hover_text(crate::i18n::tr("Retirer")).clicked() {
                        self.mgr.voice.remove_folder(i);
                    }
                });
            }
            if v.single_files > 0 {
                ui.horizontal(|ui| {
                    if icons::button(ui, Icon::Music, &crate::i18n::tr("Fichiers isolés"), false).clicked() {
                        self.mgr.voice.play_files(0);
                    }
                    ui.label(RichText::new(format!("{} {}", v.single_files, crate::i18n::tr("fichiers"))).size(12.5).color(TEXT_DIM));
                    if ui.small_button("✕").on_hover_text(crate::i18n::tr("Retirer")).clicked() {
                        self.mgr.voice.clear_files();
                    }
                });
            }
        });
    }

    /// 5. Lecteur : titre en cours, commandes, volume, aléatoire, répétition.
    pub(super) fn voice_player_card(&mut self, ui: &mut egui::Ui, v: &VoiceView, heading: &str) {
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr(heading)).color(TEXT_DIM));
            match &v.conn {
                ConnStatus::Idle => chip(ui, GREY, crate::i18n::tr("Pas dans un salon")),
                ConnStatus::Joining => chip(ui, ORANGE, crate::i18n::tr("Arrivée dans le salon…")),
                ConnStatus::Connected => chip(ui, GREEN, crate::i18n::tr("Dans le salon vocal")),
                ConnStatus::Reconnecting => chip(ui, ORANGE, crate::i18n::tr("Reconnexion au salon…")),
                ConnStatus::Failed(e) => {
                    chip(ui, RED, crate::i18n::tr("Salon inaccessible"));
                    ui.label(RichText::new(crate::i18n::tr(e)).size(12.5).color(Color32::from_rgb(0xE8, 0x9A, 0x6A)));
                }
            }
            let n = &v.now;
            if n.state == PlayState::Stopped {
                note(ui, "Rien en lecture : lance une playlist ci-dessus.");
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
                        self.mgr.voice.previous();
                    }
                    if n.state == PlayState::Playing {
                        if icons::tool(ui, Icon::Pause, &crate::i18n::tr("Pause")).clicked() {
                            self.mgr.voice.pause();
                        }
                    } else if icons::tool(ui, Icon::Play, &crate::i18n::tr("Reprendre")).clicked() {
                        self.mgr.voice.resume();
                    }
                    if icons::tool(ui, Icon::SkipForward, &crate::i18n::tr("Suivant")).clicked() {
                        self.mgr.voice.next();
                    }
                });
                ui.add_enabled_ui(active || v.conn != ConnStatus::Idle, |ui| {
                    if icons::tool(ui, Icon::Stop, &crate::i18n::tr("Arrêter et quitter le salon")).clicked() {
                        self.mgr.voice.stop();
                    }
                });
                if ui.button(crate::i18n::tr("Playlists")).on_hover_text(crate::i18n::tr("Choisir une playlist à jouer dans le salon vocal")).clicked() {
                    self.overlay.playlists().open_for_bot(ui.ctx());
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Volume"));
                let mut vol = v.settings.volume * 100.0;
                if ui.add(egui::Slider::new(&mut vol, 0.0..=100.0).suffix(" %")).changed() {
                    self.mgr.voice.set_volume(vol / 100.0);
                }
            });
            ui.horizontal(|ui| {
                if icons::toggle(ui, Icon::Shuffle, v.shuffle, &crate::i18n::tr("Aléatoire")).clicked() {
                    self.mgr.voice.toggle_shuffle();
                }
                let (rep_icon, rep) = match v.repeat {
                    Repeat::Off => (Icon::Repeat, "Répétition : non"),
                    Repeat::All => (Icon::Repeat, "Répétition : la file"),
                    Repeat::One => (Icon::RepeatOne, "Répétition : le titre"),
                };
                if icons::toggle(ui, rep_icon, v.repeat != Repeat::Off, &crate::i18n::tr(rep)).clicked() {
                    self.mgr.voice.cycle_repeat();
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Quitter le salon après"));
                let mut m = v.settings.idle_leave_minutes;
                if ui.add(egui::DragValue::new(&mut m).range(1..=120).suffix(" min")).changed() {
                    self.mgr.voice.set_idle_minutes(m);
                }
                ui.label(crate::i18n::tr("sans lecture"));
            });
        });
    }

}
