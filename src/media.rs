//! Intégration multimédia native du système : **System Media Transport Controls (SMTC)** sous Windows
//! (panneau média / touches multimédia / écran de verrouillage), MPRIS sous Linux.
//!
//! Aucune nouvelle lecture de Deezer : on s'abonne au même `Hub` que Discord et Minecraft.
//! - `Publisher` (logique pure, testée) décide quoi publier : métadonnées au changement de titre, état lecture /
//!   pause et position quand ils changent ou sautent, arrêt quand plus rien ne joue.
//! - Un thread dédié possède l'objet système (créé et détruit dans ce thread) ; il n'existe que si la fonctionnalité
//!   est active. À l'arrêt : état « arrêté », métadonnées vidées, session retirée.
//! - Les boutons du système (lecture, pause, suivant, précédent, position) repartent comme commandes via le Hub.

use crate::now_ms;
use crate::state::{Event, Hub};
use serde_json::{Value, json};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::AbortHandle;

const POSITION_JUMP_S: f64 = 3.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    SetMetadata { title: String, artist: String, album: Option<String>, cover: Option<String>, duration: f64 },
    SetPlayback { playing: bool, position: f64 },
    /// Plus rien en lecture : état « arrêté » et métadonnées vidées.
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaStatus {
    /// Fonctionnalité inactive (désactivée, services arrêtés, ou en attente de la fenêtre sous Windows).
    Off,
    Starting,
    Active,
    Failed(String),
}

/// Dernier titre publié, pour ne renvoyer que ce qui change.
#[derive(Default)]
pub struct Publisher {
    meta: Option<(String, String, Option<String>, Option<String>, u64)>,
    playing: Option<bool>,
    pos: Option<(f64, i64)>,
    stopped: bool,
}

impl Publisher {
    pub fn on_state(&mut self, st: Option<&Value>) -> Vec<Action> {
        let title = st.and_then(|s| s.get("title")).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
        let (Some(s), Some(title)) = (st, title) else {
            if self.stopped {
                return vec![];
            }
            *self = Publisher { stopped: true, ..Publisher::default() };
            return vec![Action::Stop];
        };
        let text = |k: &str| s.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
        let artist = text("artist").unwrap_or_default();
        let album = text("album");
        let cover = text("cover");
        let duration = s.get("duration").and_then(Value::as_f64).filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0).floor();
        let playing = s.get("playing").and_then(Value::as_bool).unwrap_or(false);
        let position = s.get("position").and_then(Value::as_f64).filter(|p| p.is_finite()).unwrap_or(0.0).max(0.0);
        let now = now_ms();

        let mut out = vec![];
        let meta = (title.to_string(), artist.clone(), album.clone(), cover.clone(), duration as u64);
        let meta_changed = self.meta.as_ref() != Some(&meta);
        if meta_changed {
            out.push(Action::SetMetadata { title: title.to_string(), artist, album, cover, duration });
            self.meta = Some(meta);
        }
        let jumped = match self.pos {
            Some((p, t)) if playing && self.playing == Some(true) => {
                (position - (p + (now - t) as f64 / 1000.0)).abs() > POSITION_JUMP_S
            }
            _ => false,
        };
        if meta_changed || self.playing != Some(playing) || jumped || self.stopped {
            out.push(Action::SetPlayback { playing, position });
            self.playing = Some(playing);
            self.pos = Some((position, now));
        } else if playing {
            // La position avance normalement : on mémorise seulement la référence, rien à publier.
            if self.pos.is_none() {
                self.pos = Some((position, now));
            }
        }
        self.stopped = false;
        out
    }
}

/// Destination des actions : l'objet système réel, ou un enregistreur dans les tests.
pub trait Sink {
    fn apply(&mut self, a: &Action);
}

/// Construit le `Sink` DANS le thread dédié (l'objet système n'a pas à être `Send`).
pub type SinkFactory = Arc<dyn Fn(Arc<Hub>) -> Result<Box<dyn Sink>, String> + Send + Sync>;

enum Msg {
    Do(Action),
    Stop,
}

pub struct MediaHandle {
    task: AbortHandle,
    tx: Sender<Msg>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl MediaHandle {
    /// Arrête proprement : vide la session système puis la détruit. Bloquant (court) : à appeler via `spawn_blocking`.
    pub fn stop(mut self) {
        self.task.abort();
        let _ = self.tx.send(Msg::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub fn spawn(hub: Arc<Hub>, factory: SinkFactory, status: Arc<Mutex<MediaStatus>>) -> MediaHandle {
    let (tx, rx) = channel::<Msg>();
    *status.lock().unwrap() = MediaStatus::Starting;
    let thread = {
        let hub = hub.clone();
        std::thread::Builder::new()
            .name("media-session".into())
            .spawn(move || {
                let mut sink = match factory(hub) {
                    Ok(s) => s,
                    Err(e) => {
                        tracing::warn!("intégration multimédia indisponible : {e}");
                        *status.lock().unwrap() = MediaStatus::Failed(e);
                        return;
                    }
                };
                *status.lock().unwrap() = MediaStatus::Active;
                tracing::info!("intégration multimédia du système active");
                while let Ok(m) = rx.recv() {
                    match m {
                        Msg::Do(a) => sink.apply(&a),
                        Msg::Stop => break,
                    }
                }
                sink.apply(&Action::Stop);
                drop(sink); // détache la session du système
                tracing::info!("intégration multimédia du système arrêtée");
            })
            .expect("thread media")
    };
    let mut events = hub.subscribe();
    let initial = hub.last_state();
    let tx2 = tx.clone();
    let task = tokio::spawn(async move {
        let mut p = Publisher::default();
        let send = |p: &mut Publisher, st: Option<&Value>| {
            for a in p.on_state(st) {
                let _ = tx2.send(Msg::Do(a));
            }
        };
        send(&mut p, initial.as_ref());
        loop {
            match events.recv().await {
                Ok(Event::State(s)) => send(&mut p, s.as_ref()),
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            }
        }
    })
    .abort_handle();
    MediaHandle { task, tx, thread: Some(thread) }
}

/// Boutons du système → commandes Deezer (même chemin que les boutons de l'interface).
pub fn command_for(event: &souvlaki::MediaControlEvent) -> Option<Value> {
    use souvlaki::MediaControlEvent as E;
    Some(match event {
        E::Play => json!({"action": "play"}),
        E::Pause | E::Stop => json!({"action": "pause"}),
        E::Toggle => json!({"action": "toggle"}),
        E::Next => json!({"action": "next"}),
        E::Previous => json!({"action": "prev"}),
        E::SetPosition(p) => json!({"action": "seek", "seconds": p.0.as_secs_f64().floor()}),
        _ => return None,
    })
}

/// Implémentation réelle (souvlaki : SMTC sous Windows, MPRIS sous Linux).
struct SystemSink {
    controls: souvlaki::MediaControls,
}

impl Sink for SystemSink {
    fn apply(&mut self, a: &Action) {
        use souvlaki::{MediaMetadata, MediaPlayback, MediaPosition};
        let r = match a {
            Action::SetMetadata { title, artist, album, cover, duration } => {
                // L'adresse de la pochette est remise au système : mêmes règles que pour notre propre téléchargement.
                let cover = cover.as_deref().filter(|c| crate::cover::allowed(c));
                self.controls.set_metadata(MediaMetadata {
                    title: Some(title),
                    artist: Some(artist),
                    album: album.as_deref(),
                    cover_url: cover,
                    duration: (*duration > 0.0).then(|| Duration::from_secs_f64(*duration)),
                })
            }
            Action::SetPlayback { playing, position } => {
                let progress = Some(MediaPosition(Duration::from_secs_f64(position.max(0.0))));
                self.controls.set_playback(if *playing { MediaPlayback::Playing { progress } } else { MediaPlayback::Paused { progress } })
            }
            Action::Stop => {
                let _ = self.controls.set_metadata(MediaMetadata { title: Some(""), artist: Some(""), album: Some(""), ..Default::default() });
                self.controls.set_playback(MediaPlayback::Stopped)
            }
        };
        if let Err(e) = r {
            tracing::debug!("session multimédia : {e:?}");
        }
    }
}

/// Fabrique du vrai `Sink`. `hwnd` : poignée de la fenêtre principale (obligatoire sous Windows).
pub fn system_factory(hwnd: Option<usize>) -> SinkFactory {
    Arc::new(move |hub: Arc<Hub>| {
        #[cfg(windows)]
        let handle = Some(hwnd.ok_or("fenêtre principale indisponible (mode sans interface)")? as *mut std::ffi::c_void);
        #[cfg(not(windows))]
        let handle = {
            let _ = hwnd;
            None
        };
        let mut controls = souvlaki::MediaControls::new(souvlaki::PlatformConfig {
            display_name: "Music Compagnon",
            dbus_name: "music_compagnon",
            hwnd: handle,
        })
        .map_err(|e| format!("{e:?}"))?;
        controls
            .attach(move |ev| {
                if let Some(cmd) = command_for(&ev) {
                    if let Err(e) = hub.command_from_gui(cmd) {
                        tracing::debug!("commande du système ignorée : {e}");
                    }
                }
            })
            .map_err(|e| format!("{e:?}"))?;
        Ok(Box::new(SystemSink { controls }) as Box<dyn Sink>)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(title: &str, playing: bool, pos: f64) -> Value {
        json!({"title": title, "artist": "Art", "album": "Alb", "cover": "https://c/x.jpg", "playing": playing, "position": pos, "duration": 200.4})
    }

    #[tokio::test(start_paused = true)]
    async fn publishes_only_what_changes() {
        let mut p = Publisher::default();
        let a = p.on_state(Some(&st("T", true, 10.0)));
        assert_eq!(a.len(), 2);
        assert!(matches!(&a[0], Action::SetMetadata { title, duration, .. } if title == "T" && *duration == 200.0));
        assert_eq!(a[1], Action::SetPlayback { playing: true, position: 10.0 });
        // même titre, la position avance normalement : rien
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(p.on_state(Some(&st("T", true, 11.0))).is_empty());
        // pause
        assert_eq!(p.on_state(Some(&st("T", false, 11.5))), vec![Action::SetPlayback { playing: false, position: 11.5 }]);
        assert!(p.on_state(Some(&st("T", false, 11.5))).is_empty());
        // reprise
        assert_eq!(p.on_state(Some(&st("T", true, 11.5))), vec![Action::SetPlayback { playing: true, position: 11.5 }]);
        // saut de position (seek)
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(p.on_state(Some(&st("T", true, 120.0))), vec![Action::SetPlayback { playing: true, position: 120.0 }]);
        // nouveau titre
        let a = p.on_state(Some(&st("U", true, 0.0)));
        assert!(matches!(&a[0], Action::SetMetadata { title, .. } if title == "U"));
        assert_eq!(a.len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn stop_when_nothing_plays_then_resume() {
        let mut p = Publisher::default();
        assert_eq!(p.on_state(None), vec![Action::Stop], "arrêt initial : on vide la session");
        assert!(p.on_state(None).is_empty());
        assert!(p.on_state(Some(&json!({"title": "  ", "playing": true}))).is_empty(), "titre vide = rien");
        let a = p.on_state(Some(&st("T", true, 0.0)));
        assert_eq!(a.len(), 2, "après un arrêt, tout est republié");
        assert_eq!(p.on_state(None), vec![Action::Stop]);
        assert_eq!(p.on_state(Some(&st("T", true, 0.0))).len(), 2, "même titre après un arrêt : republié");
    }

    #[test]
    fn system_buttons_map_to_valid_commands() {
        use souvlaki::{MediaControlEvent as E, MediaPosition};
        for (ev, action) in [(E::Play, "play"), (E::Pause, "pause"), (E::Toggle, "toggle"), (E::Next, "next"), (E::Previous, "prev"), (E::Stop, "pause")] {
            let c = command_for(&ev).unwrap();
            assert_eq!(c["action"], action);
            assert!(crate::state::validate_command(&c));
        }
        let c = command_for(&E::SetPosition(MediaPosition(Duration::from_millis(61_900)))).unwrap();
        assert_eq!(c["seconds"], 61.0);
        assert!(crate::state::validate_command(&c));
        assert!(command_for(&E::Raise).is_none() && command_for(&E::Quit).is_none(), "jamais de fermeture/raise commandés par le système");
    }
}
