//! Deezer (Brave) → Discord.
//!
//! Port de la logique de l'ancienne extension Discord (`content/deezer.js` + `background.js`), appliquée à l'état
//! UNIQUE fourni par l'extension du mod (une seule lecture de Deezer pour tous les clients) :
//! - lecture : mise à jour quand le titre / l'artiste / l'état change, ou quand la position saute (> 5 s : seek,
//!   répétition) pour recaler la barre de progression ;
//! - pause / arrêt / plus de lecteur : le statut est vidé après 5 s (anti faux positifs) ;
//! - **correction par rapport à l'ancien code** : une reprise avant ces 5 s annule bien le vidage (avant, le
//!   statut pouvait disparaître alors que la musique jouait).

use crate::discord::{PresenceData, Presenter};
use crate::now_ms;
use crate::state::{Event, Hub};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::AbortHandle;

pub const CLEAR_DELAY: Duration = Duration::from_secs(5);
const RESYNC_THRESHOLD_S: f64 = 5.0;

pub struct Feed {
    presenter: Presenter,
    /// Pause : garder le statut (« en pause ») plutôt que le retirer. Modifiable en direct.
    show_paused: Arc<AtomicBool>,
    last_key: Option<String>,
    last_pos: Option<(f64, i64, f64)>,
    clear_timer: Option<AbortHandle>,
    /// Paroles synchronisées du morceau en cours (variable `{lyric}` du statut) ; `None` = fonctionnalité absente.
    lyrics: Option<LyricsSource>,
}

/// Fournit les paroles actuelles : (clé du morceau, lignes).
pub type LyricsSource = Box<dyn Fn() -> Option<(String, Arc<crate::lyrics::Lines>)> + Send>;

impl Feed {
    pub fn new(presenter: Presenter) -> Self {
        Self::with_paused(presenter, Arc::new(AtomicBool::new(true)))
    }

    pub fn with_paused(presenter: Presenter, show_paused: Arc<AtomicBool>) -> Self {
        Self { presenter, show_paused, last_key: None, last_pos: None, clear_timer: None, lyrics: None }
    }

    pub fn with_lyrics(mut self, source: LyricsSource) -> Self {
        self.lyrics = Some(source);
        self
    }

    /// Ligne de paroles chantée à cet instant (vide si pas de paroles synchronisées pour CE morceau).
    fn lyric_at(&self, st: &Value, position: f64) -> String {
        let Some(src) = &self.lyrics else { return String::new() };
        let Some((key, lines)) = src() else { return String::new() };
        if crate::lyrics::track_key(st).is_none_or(|(k, _)| k != key) {
            return String::new();
        }
        // petite avance : le statut met un instant à s'afficher chez Discord
        crate::lyrics::lines_at(&lines, position + 0.15).0
    }

    fn cancel_timer(&mut self) {
        if let Some(t) = self.clear_timer.take() {
            t.abort();
        }
    }

    pub fn on_state(&mut self, st: Option<&Value>) {
        let info = st.and_then(|s| {
            let title = s.get("title").and_then(Value::as_str).filter(|t| !t.trim().is_empty())?;
            Some((s, title.to_string()))
        });
        let Some((s, title)) = info else {
            return self.stopped("none".into());
        };
        let artist = s
            .get("artist")
            .and_then(Value::as_str)
            .filter(|a| !a.is_empty())
            .unwrap_or("Artiste inconnu")
            .to_string();
        let playing = s.get("playing").and_then(Value::as_bool).unwrap_or(false);
        let cur = s.get("position").and_then(Value::as_f64).unwrap_or(0.0).max(0.0).floor();
        let total = s.get("duration").and_then(Value::as_f64).unwrap_or(0.0).max(0.0).floor();
        let now = now_ms();
        let rate = crate::state::rate_of(s);

        // Saut de position (seek, répétition du même titre) → on renvoie pour recaler la barre Discord.
        let mut resync = false;
        if let Some((t, ts, r)) = self.last_pos
            && playing && total > 0.0 {
                let expected = t + (now - ts) as f64 / 1000.0 * r;
                if (cur - expected).abs() > RESYNC_THRESHOLD_S {
                    resync = true;
                }
            }
        self.last_pos = Some((cur, now, rate));

        // La vitesse fait partie de la clé : changer de vitesse renvoie tout de suite le statut avec la barre recalée.
        let lyric = self.lyric_at(s, s.get("position").and_then(Value::as_f64).unwrap_or(0.0).max(0.0));
        // La ligne de paroles ne fait partie de la clé que si un modèle l'affiche : sinon elle ne doit rien renvoyer.
        let key = if self.presenter.uses_lyric() {
            format!("{title}|{artist}|{playing}|{rate:.2}|{lyric}")
        } else {
            format!("{title}|{artist}|{playing}|{rate:.2}")
        };
        if !playing && !self.show_paused.load(Ordering::Relaxed) {
            return self.stopped(key);
        }
        if self.last_key.as_deref() == Some(key.as_str()) && !resync {
            return;
        }
        self.last_key = Some(key);
        self.cancel_timer();
        let cover = s.get("cover").and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_string);
        let url = s.get("url").and_then(Value::as_str).filter(|u| !u.is_empty()).map(str::to_string);
        self.presenter.set(PresenceData {
            track: title,
            artist,
            source: crate::config::Platform::of_state(s).label().into(),
            album: s.get("album").and_then(Value::as_str).unwrap_or("").trim().to_string(),
            lyric,
            lines: Default::default(),
            is_playing: playing,
            album_art: cover,
            current_time: cur,
            total_duration: total,
            rate,
            url,
            activity_type: None,
        });
    }

    fn stopped(&mut self, key: String) {
        if self.last_key.as_deref() == Some(key.as_str()) {
            return; // déjà en attente de vidage
        }
        self.last_key = Some(key);
        self.cancel_timer();
        let p = self.presenter.clone();
        self.clear_timer = Some(
            tokio::spawn(async move {
                tokio::time::sleep(CLEAR_DELAY).await;
                p.clear();
            })
            .abort_handle(),
        );
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.cancel_timer(); // un vidage différé ne doit pas survivre à l'arrêt du flux
    }
}

/// Démarre le flux Deezer → Discord. Rejoue tout de suite l'état courant (activation en cours de musique).
/// Arrêter le flux = `abort()` sur le handle renvoyé.
pub fn spawn(hub: &Arc<Hub>, presenter: Presenter, show_paused: Arc<AtomicBool>) -> tokio::task::AbortHandle {
    let mut rx = hub.subscribe();
    let initial = hub.last_state();
    let h = hub.clone();
    tokio::spawn(async move {
        let mut feed = Feed::with_paused(presenter, show_paused).with_lyrics(Box::new(move || h.lyrics()));
        if initial.is_some() {
            feed.on_state(initial.as_ref());
        }
        loop {
            match rx.recv().await {
                Ok(Event::State(s)) => feed.on_state(s.as_ref()),
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            }
        }
    })
    .abort_handle()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn st(title: &str, playing: bool, pos: f64) -> Value {
        json!({"title": title, "artist": "Art", "cover": "https://c/x.jpg", "playing": playing, "position": pos, "duration": 200.0})
    }

    async fn settle() {
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn play_dedupe_pause_clear_resume_cancel() {
        let (p, mut rx) = Presenter::for_test();
        let mut f = Feed::with_paused(p, Arc::new(AtomicBool::new(false))); // ancien comportement : vidage après la pause

        f.on_state(Some(&st("T", true, 10.0)));
        let d = rx.next().unwrap().unwrap();
        assert_eq!((d.track.as_str(), d.artist.as_str(), d.source.as_str()), ("T", "Art", "Deezer"));
        assert_eq!(d.current_time, 10.0);
        assert_eq!(d.total_duration, 200.0);

        // même état envoyé chaque seconde par l'extension : aucun envoi
        tokio::time::advance(Duration::from_secs(1)).await;
        f.on_state(Some(&st("T", true, 11.0)));
        assert!(rx.next().is_none());

        // pause : pas de vidage immédiat, vidage après 5 s
        f.on_state(Some(&st("T", false, 11.0)));
        settle().await;
        assert!(rx.next().is_none());
        tokio::time::advance(Duration::from_millis(5100)).await;
        settle().await;
        assert!(matches!(rx.next(), Some(None)), "statut vidé");

        // reprise : nouvel envoi
        f.on_state(Some(&st("T", true, 11.0)));
        assert!(rx.next().unwrap().is_some());

        // pause courte puis reprise AVANT 5 s : le vidage est annulé
        f.on_state(Some(&st("T", false, 12.0)));
        tokio::time::advance(Duration::from_secs(3)).await;
        f.on_state(Some(&st("T", true, 12.0)));
        assert!(rx.next().unwrap().is_some());
        tokio::time::advance(Duration::from_secs(10)).await;
        settle().await;
        assert!(rx.next().is_none(), "aucun vidage après une reprise rapide");
    }

    #[tokio::test(start_paused = true)]
    async fn double_speed_playback_does_not_resync_but_rate_change_does() {
        let (p, mut rx) = Presenter::for_test();
        let mut f = Feed::new(p);
        let at = |pos: f64, rate: f64| {
            let mut s = st("T", true, pos);
            s["rate"] = json!(rate);
            s
        };
        f.on_state(Some(&at(10.0, 2.0)));
        let d = rx.next().unwrap().unwrap();
        assert_eq!(d.rate, 2.0);
        // 4 s plus tard la vidéo a avancé de 8 s : c'est normal à 2x, aucun renvoi
        tokio::time::advance(Duration::from_secs(4)).await;
        f.on_state(Some(&at(18.0, 2.0)));
        assert!(rx.next().is_none(), "à 2x, +8 s en 4 s n'est pas un saut");
        // retour à la vitesse normale : renvoi immédiat avec la barre recalée
        tokio::time::advance(Duration::from_secs(1)).await;
        f.on_state(Some(&at(20.0, 1.0)));
        assert_eq!(rx.next().unwrap().unwrap().rate, 1.0);
        // un vrai saut reste détecté
        tokio::time::advance(Duration::from_secs(1)).await;
        f.on_state(Some(&at(120.0, 1.0)));
        assert_eq!(rx.next().unwrap().unwrap().current_time, 120.0);
    }

    #[tokio::test(start_paused = true)]
    async fn seek_triggers_resync_and_track_change_sends() {
        let (p, mut rx) = Presenter::for_test();
        let mut f = Feed::new(p);
        f.on_state(Some(&st("T", true, 10.0)));
        rx.next().unwrap();
        tokio::time::advance(Duration::from_secs(1)).await;
        f.on_state(Some(&st("T", true, 90.0))); // saut de +79 s
        assert_eq!(rx.next().unwrap().unwrap().current_time, 90.0);
        tokio::time::advance(Duration::from_secs(1)).await;
        f.on_state(Some(&st("U", true, 0.0))); // nouveau titre
        assert_eq!(rx.next().unwrap().unwrap().track, "U");
    }

    #[tokio::test(start_paused = true)]
    async fn player_gone_clears_after_delay() {
        let (p, mut rx) = Presenter::for_test();
        let mut f = Feed::new(p);
        f.on_state(Some(&st("T", true, 1.0)));
        rx.next().unwrap();
        f.on_state(None);
        settle().await;
        tokio::time::advance(Duration::from_millis(5100)).await;
        settle().await;
        assert!(matches!(rx.next(), Some(None)));
    }

    #[tokio::test(start_paused = true)]
    async fn pause_is_shown_not_cleared_and_url_forwarded() {
        let (p, mut rx) = Presenter::for_test();
        let mut f = Feed::new(p);
        let mut s = st("T", true, 10.0);
        s["url"] = json!("https://www.deezer.com/track/5");
        f.on_state(Some(&s));
        let d = rx.next().unwrap().unwrap();
        assert!(d.is_playing);
        assert_eq!(d.url.as_deref(), Some("https://www.deezer.com/track/5"));
        f.on_state(Some(&st("T", false, 12.0)));
        let d = rx.next().unwrap().unwrap();
        assert!(!d.is_playing, "la pause est envoyée comme statut « en pause »");
        tokio::time::advance(Duration::from_secs(60)).await;
        settle().await;
        assert!(rx.next().is_none(), "jamais vidé pendant la pause");
        f.on_state(Some(&st("T", true, 12.0)));
        assert!(rx.next().unwrap().unwrap().is_playing);
        // lecteur disparu : là, on vide
        f.on_state(None);
        settle().await;
        tokio::time::advance(Duration::from_millis(5100)).await;
        settle().await;
        assert!(matches!(rx.next(), Some(None)));
    }

    #[tokio::test(start_paused = true)]
    async fn lyric_follows_position_and_only_for_the_same_track() {
        let (p, mut rx) = Presenter::for_test();
        let lines = Arc::new(crate::lyrics::parse_lrc("[00:05.00]Première\n[00:20.00]Seconde"));
        let st = |pos: f64| json!({"title": "T", "artist": "Art", "album": "Alb", "playing": true, "position": pos, "duration": 200.0});
        let key = crate::lyrics::track_key(&st(0.0)).unwrap().0;
        let mut f = Feed::with_paused(p, Arc::new(AtomicBool::new(true))).with_lyrics(Box::new(move || Some((key.clone(), lines.clone()))));
        f.on_state(Some(&st(10.0)));
        let d = rx.next().unwrap().unwrap();
        assert_eq!((d.lyric.as_str(), d.album.as_str()), ("Première", "Alb"));
        assert_eq!(f.lyric_at(&st(25.0), 25.0), "Seconde");
        assert_eq!(f.lyric_at(&st(1.0), 1.0), "", "avant la première ligne");
        let autre = json!({"title": "Autre", "artist": "Art", "album": "Alb"});
        assert_eq!(f.lyric_at(&autre, 25.0), "", "paroles d'un autre morceau : jamais affichées");
    }
}
