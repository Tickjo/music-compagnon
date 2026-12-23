//! Statut du salon vocal : la ligne de paroles du titre que le bot joue, écrite sous le nom du salon.
//! Partagé par le bot personnel et le bot global.

use super::api::{self, ApiError, Auth, Endpoints};
use crate::lyrics::{Fetcher, Lines, NOTE};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;

/// Longueur maximale d'un statut de salon chez Discord.
pub const MAX_STATUS: usize = 500;
/// Écart minimal entre deux changements : Discord limite ces requêtes, des lignes très courtes sont donc sautées.
pub const MIN_GAP: Duration = Duration::from_millis(3500);

const CACHE_MAX: usize = 64;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ce que le bot joue, pour composer le statut.
pub struct Track<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub duration: Option<f64>,
    pub position: f64,
    pub paused: bool,
}

/// Cherche (une fois par morceau) et garde les paroles des titres joués par un bot.
#[derive(Clone, Default)]
pub struct Feed {
    fetcher: Arc<Mutex<Option<Fetcher>>>,
    /// `None` : recherche en cours ; `Some` vide : pas de paroles.
    cache: Arc<Mutex<HashMap<String, Option<Arc<Lines>>>>>,
}

impl Feed {
    pub fn set_fetcher(&self, f: Fetcher) {
        *lock(&self.fetcher) = Some(f);
    }

    /// Paroles du morceau si elles sont déjà là ; sinon lance la recherche (jamais d'attente).
    fn lines(&self, rt: &Handle, t: &Track) -> Option<Arc<Lines>> {
        let st = serde_json::json!({"title": t.title, "artist": t.artist, "duration": t.duration});
        let (key, query) = crate::lyrics::track_key(&st)?;
        let mut cache = lock(&self.cache);
        if let Some(found) = cache.get(&key) {
            return found.clone();
        }
        let fetcher = lock(&self.fetcher).clone()?;
        if cache.len() >= CACHE_MAX {
            cache.clear();
        }
        cache.insert(key.clone(), None);
        let store = self.cache.clone();
        rt.spawn(async move {
            let found = fetcher(query).await;
            let lines = found.iter().map(|c| crate::lyrics::parse_lrc(c)).find(|l| !l.is_empty()).unwrap_or_default();
            lock(&store).insert(key, Some(Arc::new(lines)));
        });
        None
    }

    /// Texte du statut : la ligne chantée, ♫ pendant les passages sans paroles, sinon le titre.
    pub fn text(&self, rt: &Handle, t: &Track) -> String {
        if t.title.trim().is_empty() {
            return String::new();
        }
        let name = if t.artist.trim().is_empty() { t.title.trim().to_string() } else { format!("{} · {}", t.title.trim(), t.artist.trim()) };
        if t.paused {
            return clean(&format!("⏸ {name}"));
        }
        let line = self.lines(rt, t).map(|l| crate::lyrics::shown_at(&l, t.position)).unwrap_or_default();
        match line.as_str() {
            "" => clean(&format!("{NOTE} {name}")),
            NOTE => NOTE.to_string(),
            _ => clean(&format!("{NOTE} {line}")),
        }
    }
}

/// Une seule ligne, sans caractères de contrôle, à la longueur permise.
pub fn clean(s: &str) -> String {
    let flat: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    flat.trim().chars().take(MAX_STATUS).collect()
}

/// Décide quand écrire : jamais deux fois le même texte, pas plus d'une fois par `MIN_GAP`, et une pause après un refus.
#[derive(Default)]
pub struct Pacer {
    sent: String,
    at: Option<Instant>,
    wait_until: Option<Instant>,
}

impl Pacer {
    pub fn next(&mut self, want: &str, now: Instant) -> Option<String> {
        if want == self.sent || self.wait_until.is_some_and(|t| now < t) || self.at.is_some_and(|t| now.duration_since(t) < MIN_GAP) {
            return None;
        }
        self.sent = want.to_string();
        self.at = Some(now);
        Some(want.to_string())
    }

    pub fn pause_for(&mut self, d: Duration, now: Instant) {
        self.wait_until = Some(now + d);
        self.sent.clear();
    }

    /// Ce qui est affiché en ce moment dans le salon (à effacer avant de le quitter).
    pub fn shown(&self) -> bool {
        !self.sent.is_empty()
    }

    pub fn reset(&mut self) {
        *self = Pacer::default();
    }
}

/// `PUT /channels/{salon}/voice-status` : un texte vide efface le statut.
pub async fn write(ep: &Endpoints, bot: &Auth, channel: u64, text: &str) -> Result<(), ApiError> {
    api::put(ep, bot, &format!("/channels/{channel}/voice-status"), &serde_json::json!({ "status": clean(text) })).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(position: f64, paused: bool) -> Track<'static> {
        Track { title: "Titre", artist: "Artiste", duration: Some(100.0), position, paused }
    }

    #[tokio::test]
    async fn the_status_follows_the_lyrics_and_falls_back_to_the_title() {
        let rt = Handle::current();
        let feed = Feed::default();
        assert_eq!(feed.text(&rt, &track(0.0, false)), "♫ Titre · Artiste", "sans recherche possible : le titre");
        feed.set_fetcher(Arc::new(|_| Box::pin(async { vec!["[00:20.00]Une ligne\n[00:23.00]Deux".to_string()] })));
        feed.text(&rt, &track(21.0, false));
        for _ in 0..100 {
            if feed.text(&rt, &track(21.0, false)) == "♫ Une ligne" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(feed.text(&rt, &track(21.0, false)), "♫ Une ligne");
        assert_eq!(feed.text(&rt, &track(1.0, false)), "♫", "introduction");
        assert_eq!(feed.text(&rt, &track(21.0, true)), "⏸ Titre · Artiste");
        assert_eq!(clean(&format!("a\nb{}", "x".repeat(600))).chars().count(), MAX_STATUS);
    }

    #[test]
    fn writes_are_spaced_deduplicated_and_paused_after_a_refusal() {
        let mut p = Pacer::default();
        let t = Instant::now();
        assert_eq!(p.next("a", t).as_deref(), Some("a"));
        assert_eq!(p.next("a", t + MIN_GAP), None, "inchangé");
        assert_eq!(p.next("b", t + Duration::from_secs(1)), None, "trop tôt");
        assert_eq!(p.next("c", t + MIN_GAP).as_deref(), Some("c"), "seule la dernière ligne part");
        p.pause_for(Duration::from_secs(60), t + MIN_GAP);
        assert_eq!(p.next("d", t + Duration::from_secs(30)), None);
        assert_eq!(p.next("d", t + Duration::from_secs(90)).as_deref(), Some("d"));
    }
}
