//! Plateforme « Fichier local » sur le tableau de bord : invitation à choisir des dossiers (ils se gèrent dans le menu Playlists) et
//! outil d'ajout partagé avec ce menu. Toute la logique est dans `crate::local` et `crate::audiolib` ; ici, seulement l'affichage.

use super::icons::{self, Icon};
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Ajout de dossiers à la bibliothèque (sélecteur de dossiers, glisser-déposer), hors du fil de l'interface : parcourir un gros
/// dossier peut prendre un moment. Utilisé par le menu Playlists.
#[derive(Default)]
pub struct LocalAdder {
    /// Dernier message d'erreur (écrit par les tâches en arrière-plan).
    error: Arc<Mutex<Option<String>>>,
    /// Une tâche (sélecteur Windows ou parcours d'un gros dossier) est en cours.
    busy: Arc<AtomicBool>,
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(crate::i18n::tr(text)).size(12.5).color(TEXT_DIM));
}

impl LocalAdder {
    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Ajoute des chemins (dossiers ou fichiers) à la bibliothèque.
    pub fn add_paths(&self, lib: &Arc<crate::audiolib::Library>, ctx: &egui::Context, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let (lib, err, busy, ctx) = (lib.clone(), self.error.clone(), self.busy.clone(), ctx.clone());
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
    pub fn pick_folders(&self, lib: &Arc<crate::audiolib::Library>, ctx: &egui::Context) {
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let (lib, err, busy, ctx) = (lib.clone(), self.error.clone(), self.busy.clone(), ctx.clone());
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
}

impl GuiApp {
    /// Carte du tableau de bord quand la plateforme « Fichier local » est activée et qu'aucun dossier n'est choisi : renvoie vers le menu
    /// Playlists, où les dossiers se choisissent (une fois, ils sont mémorisés). Le lecteur lui-même (titre, commandes, aléatoire,
    /// répétition, volume) est la carte « En cours de lecture ».
    pub(super) fn local_dashboard_card(&mut self, ui: &mut egui::Ui) {
        if !self.mgr.library.is_empty() {
            return;
        }
        card(ui, |ui| {
            icons::label(ui, Icon::Music, RichText::new(crate::i18n::tr("Fichier local : choisis tes dossiers de musique")).strong(), ORANGE);
            note(ui, "Ouvre le menu Playlists, onglet « Fichier local », puis ajoute un ou plusieurs dossiers : ils sont mémorisés pour les prochaines fois. Pochette, artiste, album et paroles sont lus dans tes fichiers, ou cherchés en ligne.");
            ui.add_space(4.0);
            if icons::button(ui, Icon::Music, &crate::i18n::tr("Ouvrir les playlists"), false).clicked() {
                self.overlay.playlists().open_local(ui.ctx());
            }
        });
        ui.add_space(6.0);
    }
}
