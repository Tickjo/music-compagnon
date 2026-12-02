//! Music Compagnon — cœur de l'application (indépendant de toute interface graphique).

pub mod autostart;
pub mod bridge;
pub mod config;
pub mod cover;
pub mod discord;
pub mod extension_pack;
pub mod streamdeck_pack;
pub mod feed;
pub mod gui;
pub mod hotkeys;
pub mod logbuf;
pub mod lyrics;
pub mod media;
pub mod manager;
pub mod single;
pub mod startlog;
pub mod update;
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

