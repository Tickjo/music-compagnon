//! Page « Fichier local » : dossiers de musique (choisis une fois, mémorisés), lecteur intégré et options. Toute la logique est dans
//! `crate::local` et `crate::audiolib` ; ici, seulement l'affichage.

use super::icons::{self, Icon};
use super::*;
use crate::local::LocalView;
use crate::voice::queue::Repeat;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Saisies de la page et résultats des tâches en arrière-plan (sélecteur de dossiers, ajout).
#[derive(Default)]
pub struct LocalForm {
    path: String,
    /// Dernier message d'erreur (écrit aussi par les tâches en arrière-plan).
    error: Arc<Mutex<Option<String>>>,
    /// Une tâche (sélecteur Windows ou parcours d'un gros dossier) est en cours.
    busy: Arc<AtomicBool>,
}

fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(crate::i18n::tr(text)).size(12.5).color(TEXT_DIM));
}

impl GuiApp {
    /// Ajoute des chemins à la bibliothèque hors du fil de l'interface (parcourir un gros dossier peut prendre un moment).
    fn local_add_paths(&self, ctx: &egui::Context, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let (lib, err, busy, ctx) = (self.mgr.library.clone(), self.extras.local.error.clone(), self.extras.local.busy.clone(), ctx.clone());
        busy.store(true, Ordering::SeqCst);
        std::thread::spawn(move || {
            let mut first_err = None;
            for p in paths {
                if let Err(e) = lib.add_path(&p) {
                    first_err.get_or_insert(e);
                }
            }
            *err.lock().unwrap_or_else(|e| e.into_inner()) = first_err;
            busy.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
    }

    /// Ouvre le sélecteur de dossiers de Windows (un ou plusieurs dossiers) ; le résultat part directement dans la bibliothèque.
    #[cfg(windows)]
    fn local_pick_folders(&self, ctx: &egui::Context) {
        if self.extras.local.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let (lib, err, busy, ctx) = (self.mgr.library.clone(), self.extras.local.error.clone(), self.extras.local.busy.clone(), ctx.clone());
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new().set_title("Music Compagnon").pick_folders().unwrap_or_default();
            let mut first_err = None;
            for p in picked {
                if let Err(e) = lib.add_path(&p.to_string_lossy()) {
                    first_err.get_or_insert(e);
                }
            }
            *err.lock().unwrap_or_else(|e| e.into_inner()) = first_err;
            busy.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
    }

    /// « Mes dossiers de musique » : choisir, glisser-déposer, saisir un chemin ; la liste est mémorisée pour les prochaines fois.
    pub(super) fn local_library_card(&mut self, ui: &mut egui::Ui, heading: &str) {
        let dropped = ui.ctx().input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_string_lossy().into_owned()).collect::<Vec<_>>());
        let ctx = ui.ctx().clone();
        self.local_add_paths(&ctx, dropped);
        let busy = self.extras.local.busy.load(Ordering::SeqCst);
        let lists = self.mgr.library.playlists();
        let files = self.mgr.library.single_files();
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr(heading)).color(TEXT_DIM));
            #[cfg(windows)]
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Choisir des dossiers…"))).clicked() {
                    self.local_pick_folders(&ctx);
                }
                if busy {
                    ui.spinner();
                }
            });
            ui.horizontal(|ui| {
                let resp = ui.add(egui::TextEdit::singleline(&mut self.extras.local.path).hint_text(crate::i18n::tr("Dossier ou fichier (ou glisse-le ici)")).desired_width(320.0).char_limit(400));
                let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Ajouter"))).clicked() || submit) && !self.extras.local.path.trim().is_empty() {
                    let p = std::mem::take(&mut self.extras.local.path);
                    self.local_add_paths(&ctx, vec![p]);
                }
                if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Actualiser"))).clicked() {
                    let lib = self.mgr.library.clone();
                    std::thread::spawn(move || lib.rescan());
                }
            });
            if let Some(e) = self.extras.local.error.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                ui.label(RichText::new(crate::i18n::tr(&e)).size(12.5).color(RED));
            }
            if lists.is_empty() && files == 0 {
                note(ui, "Un dossier devient une playlist : ses sous-dossiers sont inclus. Tes dossiers sont mémorisés pour les prochaines fois.");
            }
            for (i, p) in lists.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(p.tracks > 0, |ui| {
                        if icons::button(ui, Icon::Play, &p.name, false).on_hover_text(&p.path).clicked() {
                            self.mgr.local.play_playlist(i, 0);
                        }
                    });
                    let count = if p.missing { crate::i18n::tr("dossier introuvable") } else { format!("{} {}", p.tracks, crate::i18n::tr("titres")) };
                    ui.label(RichText::new(count).size(12.5).color(if p.missing { RED } else { TEXT_DIM }));
                    if ui.small_button("✕").on_hover_text(crate::i18n::tr("Retirer")).clicked() {
                        let lib = self.mgr.library.clone();
                        std::thread::spawn(move || lib.remove_folder(i));
                    }
                });
            }
            if files > 0 {
                ui.horizontal(|ui| {
                    if icons::button(ui, Icon::Music, &crate::i18n::tr("Fichiers isolés"), false).clicked() {
                        self.mgr.local.play_files(0);
                    }
                    ui.label(RichText::new(format!("{} {}", files, crate::i18n::tr("fichiers"))).size(12.5).color(TEXT_DIM));
                    if ui.small_button("✕").on_hover_text(crate::i18n::tr("Retirer")).clicked() {
                        let lib = self.mgr.library.clone();
                        std::thread::spawn(move || lib.clear_files());
                    }
                });
            }
        });
    }

    /// Lecteur : titre en cours, commandes, volume, aléatoire, répétition, playlists.
    pub(super) fn local_player_card(&mut self, ui: &mut egui::Ui, v: &LocalView) {
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Lecteur")).color(TEXT_DIM));
            let has = !v.title.is_empty();
            if !has {
                note(ui, "Rien en lecture : lance une playlist ci-dessus.");
            } else {
                ui.label(RichText::new(&v.title).size(17.0).strong());
                let sub = [v.artist.as_str(), v.album.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                if !sub.is_empty() {
                    ui.label(RichText::new(sub).color(TEXT_DIM));
                }
                let frac = if v.duration > 0.0 { (v.position / v.duration) as f32 } else { 0.0 };
                let text = if v.duration > 0.0 { format!("{} / {}", clock(v.position), clock(v.duration)) } else { clock(v.position) };
                ui.add(egui::ProgressBar::new(frac.clamp(0.0, 1.0)).text(text).desired_width(ui.available_width().min(420.0)));
                if v.queue_len > 0 {
                    let list = if v.playlist.is_empty() { String::new() } else { format!(" · {}", v.playlist) };
                    ui.label(RichText::new(format!("{} / {}{}", v.queue_number, v.queue_len, list)).size(12.5).color(TEXT_DIM));
                }
            }
            if let Some(e) = &v.error {
                ui.label(RichText::new(crate::i18n::tr(e)).size(12.5).color(Color32::from_rgb(0xE8, 0x9A, 0x6A)));
            }
            ui.horizontal(|ui| {
                ui.add_enabled_ui(has, |ui| {
                    if icons::button(ui, Icon::Left, &crate::i18n::tr("Précédent"), false).clicked() {
                        self.mgr.local.prev();
                    }
                    let (icon, label) = if v.playing { (Icon::Pause, "Pause") } else { (Icon::Play, "Reprendre") };
                    if icons::button(ui, icon, &crate::i18n::tr(label), false).clicked() {
                        self.mgr.local.toggle();
                    }
                    if icons::button(ui, Icon::Right, &crate::i18n::tr("Suivant"), true).clicked() {
                        self.mgr.local.next();
                    }
                    if ui.button(crate::i18n::tr("Arrêter")).clicked() {
                        self.mgr.local.stop();
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Volume"));
                let mut vol = v.settings.volume * 100.0;
                if ui.add(egui::Slider::new(&mut vol, 0.0..=100.0).suffix(" %")).changed() {
                    self.mgr.local.set_volume(vol / 100.0);
                }
            });
            ui.horizontal(|ui| {
                if ui.selectable_label(v.settings.shuffle, crate::i18n::tr("Aléatoire")).clicked() {
                    self.mgr.local.set_shuffle(!v.settings.shuffle);
                }
                let rep = match v.settings.repeat {
                    Repeat::Off => "Répétition : non",
                    Repeat::All => "Répétition : la file",
                    Repeat::One => "Répétition : le titre",
                };
                if ui.selectable_label(v.settings.repeat != Repeat::Off, crate::i18n::tr(rep)).clicked() {
                    self.mgr.local.set_repeat(v.settings.repeat.cycle());
                }
            });
        });
    }

    /// Carte du tableau de bord : tant qu'aucun dossier n'est choisi, la plateforme « Fichier local » le demande.
    pub(super) fn local_prompt_card(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            icons::label(ui, Icon::Music, RichText::new(crate::i18n::tr("Fichier local : choisis tes dossiers de musique")).strong(), ORANGE);
            note(ui, "Ils sont mémorisés pour les prochaines fois. Pochette, artiste, album et paroles sont lus dans tes fichiers.");
        });
        ui.add_space(6.0);
        self.local_library_card(ui, "Mes dossiers de musique");
        ui.add_space(6.0);
    }

    pub(super) fn local_tab(&mut self, ui: &mut egui::Ui) {
        if icons::button(ui, Icon::Left, &crate::i18n::tr("Retour"), false).clicked() {
            self.tab = Tab::Dashboard;
        }
        ui.add_space(6.0);
        title(ui, crate::i18n::ts("Fichier local"));
        ui.label(RichText::new(crate::i18n::tr("Lis tes propres fichiers audio (mp3, flac, ogg, wav, m4a, aac) avec le lecteur de l'application : le statut Discord, l'overlay, les paroles et les raccourcis suivent, comme pour les autres plateformes.")).color(TEXT_DIM));
        ui.add_space(8.0);
        let v = self.mgr.local.view();
        if !self.mgr.platform_enabled(Platform::Local) {
            card(ui, |ui| {
                icons::label(ui, Icon::Warn, RichText::new(crate::i18n::tr("La plateforme « Fichier local » n'est pas activée")).strong(), ORANGE);
                if ui.button(crate::i18n::tr("Activer « Fichier local »")).clicked() {
                    self.mgr.set_platform_enabled(Platform::Local, true);
                }
            });
            ui.add_space(6.0);
        }
        self.local_library_card(ui, "1. Mes dossiers de musique");
        ui.add_space(6.0);
        self.local_player_card(ui, &v);
        ui.add_space(6.0);
        card(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("2. Options")).color(TEXT_DIM));
            let mut on = v.settings.online_cover;
            if ui.checkbox(&mut on, crate::i18n::tr("Chercher la pochette en ligne pour le statut Discord")).changed() {
                self.mgr.local.set_online_cover(on);
            }
            note(ui, "Discord n'accepte pas les images de ton ordinateur : l'artiste et le titre sont envoyés à iTunes (Apple) pour trouver une pochette en ligne. Désactivé, le statut Discord garde l'image par défaut ; l'application affiche toujours la pochette du fichier.");
            ui.add_space(4.0);
            note(ui, "Dans Discord, le statut s'affiche sous le nom de l'application Discord utilisée. Pour y voir « Fichier local », crée ton application sur discord.com/developers, nomme-la « Fichier local », puis colle son identifiant dans Paramètres → Identifiants Discord.");
        });
    }
}
