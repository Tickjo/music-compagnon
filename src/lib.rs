//! Music Compagnon — cœur de l'application (indépendant de toute interface graphique).

// Fonctions de dessin egui (nombreux paramètres de géométrie) et types d'erreur des bibliothèques : lints de style sans bug.
#![allow(clippy::too_many_arguments, clippy::type_complexity, clippy::result_large_err)]

pub mod autostart;
pub mod bridge;
pub mod config;
pub mod cover;
pub mod coverstore;
pub mod crash;
pub mod history;
pub mod i18n;
pub mod discord;
pub mod extension_pack;
pub mod feedback;
pub mod streamdeck_pack;
pub mod feed;
pub mod gui;
pub mod hotkeys;
pub mod logbuf;
pub mod lyrics;
pub mod media;
pub mod manager;
pub mod notify;
pub mod phonebox;
pub mod phonelink;
pub mod party;
pub mod report;
pub mod single;
pub mod spotify_api;
pub mod stream;
pub mod startlog;
pub mod update;
pub mod visualizer;
pub mod audiolib;
pub mod local;
pub mod loudness;
pub mod globalbot;
pub mod voice;
pub mod state;

use tokio::time::Instant;

/// Millisecondes écoulées depuis le démarrage (horloge Tokio, donc contrôlable dans les tests).
#[cfg(not(test))]
pub fn now_ms() -> i64 {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as i64
}

/// En test, chaque test a sa propre horloge simulée (un thread par test) : origine par thread.
#[cfg(test)]
pub fn now_ms() -> i64 {
    thread_local! { static START: Instant = Instant::now(); }
    START.with(|s| s.elapsed().as_millis() as i64)
}

pub const NEVER_MS: i64 = -1_000_000_000_000;


/// Verrou « résistant » : si un fil a paniqué en tenant un `Mutex`, les autres continuent avec la dernière valeur
/// au lieu de paniquer en chaîne (une seule erreur ne doit pas faire tomber toute l'application).
pub trait LockExt<T> {
    fn relock(&self) -> std::sync::MutexGuard<'_, T>;
}

impl<T> LockExt<T> for std::sync::Mutex<T> {
    fn relock(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
