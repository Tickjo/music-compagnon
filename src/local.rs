//! Plateforme « Fichier local » : lecteur intégré. Il joue les fichiers audio de la bibliothèque (`audiolib::Library`) sur la sortie son
//! du PC et publie son état dans le hub comme n'importe quelle plateforme : statut Discord, overlay, paroles et commandes suivent.
//! Pochette, artiste et paroles viennent des balises du fichier (et d'un `.lrc` voisin) ; sinon les paroles sont cherchées en ligne.
//!
//! Le périphérique son reste dans un thread à lui (il n'est pas `Send`) ; tout passe par des messages. Sans sortie son disponible
//! (autre système que Windows, pas de carte son), les commandes échouent avec un message clair au lieu de planter.

use crate::audiolib::{self, Library, PlaylistInfo};
use crate::state::Hub;
use crate::voice::queue::{Entry, Queue, Repeat};
use crate::LockExt;
use crate::loudness::{Loudness, db_to_linear};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Courbe du curseur de volume : le carré, plus doux dans les bas niveaux (50 % du curseur ≈ 25 % du signal).
pub fn gain(slider: f32) -> f32 {
    let s = if slider.is_finite() { slider.clamp(0.0, 1.0) } else { 0.0 };
    s * s
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalSettings {
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Régulateur de volume : ramène tous les morceaux au même niveau sonore.
    pub normalize: bool,
}

impl Default for LocalSettings {
    fn default() -> Self {
        Self { volume: 0.7, shuffle: false, repeat: Repeat::Off, normalize: true }
    }
}

impl LocalSettings {
    fn sanitized(mut self) -> Self {
        self.volume = if self.volume.is_finite() { self.volume.clamp(0.0, 1.0) } else { 0.7 };
        self
    }
}

fn load_settings(dir: &Path) -> LocalSettings {
    std::fs::read_to_string(dir.join("local.json")).ok().and_then(|t| serde_json::from_str::<LocalSettings>(&t).ok()).unwrap_or_default().sanitized()
}

fn save_settings(dir: &Path, s: &LocalSettings) {
    let _ = crate::config::write_private(&dir.join("local.json"), &serde_json::to_string_pretty(s).unwrap_or_default());
}

// ---------- sortie son ----------

/// Ce dont le lecteur a besoin d'une sortie son. Une seule implémentation réelle (Windows) ; les tests en ont une simulée.
pub trait Output {
    /// Charge le fichier (en pause si `paused`) et se place à `start` secondes ; remplace ce qui jouait.
    fn load(&mut self, path: &Path, start: f64, paused: bool) -> Result<(), String>;
    fn pause(&mut self);
    fn resume(&mut self);
    fn stop(&mut self);
    /// Volume du signal, 0.0 – 1.0.
    fn set_volume(&mut self, v: f32);
    fn seek(&mut self, secs: f64) -> Result<(), String>;
    fn position(&self) -> f64;
    /// Le fichier chargé est arrivé au bout (ou rien n'est chargé).
    fn finished(&self) -> bool;
    /// Oublie le périphérique son (perdu, débranché) : la prochaine lecture le rouvre.
    fn reopen(&mut self) {}
}

/// Pas de sortie son : chaque tentative de lecture échoue proprement.
pub struct NullOutput(pub &'static str);

impl Output for NullOutput {
    fn load(&mut self, _: &Path, _: f64, _: bool) -> Result<(), String> {
        Err(self.0.to_string())
    }
    fn pause(&mut self) {}
    fn resume(&mut self) {}
    fn stop(&mut self) {}
    fn set_volume(&mut self, _: f32) {}
    fn seek(&mut self, _: f64) -> Result<(), String> {
        Err(self.0.to_string())
    }
    fn position(&self) -> f64 {
        0.0
    }
    fn finished(&self) -> bool {
        true
    }
}

#[cfg(windows)]
mod real {
    use super::Output;
    use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
    use std::time::Duration;

    /// Sortie rodio. Le périphérique n'est ouvert qu'à la première lecture (et rouvert si Windows l'a perdu).
    #[derive(Default)]
    pub struct RodioOutput {
        stream: Option<(OutputStream, OutputStreamHandle)>,
        sink: Option<Sink>,
        volume: f32,
    }

    impl Output for RodioOutput {
        fn load(&mut self, path: &std::path::Path, start: f64, paused: bool) -> Result<(), String> {
            self.stop();
            let file = std::fs::File::open(path).map_err(|e| format!("fichier illisible : {e}"))?;
            let source = Decoder::new(std::io::BufReader::new(file)).map_err(|e| format!("format non pris en charge : {e}"))?;
            if self.stream.is_none() {
                self.stream = Some(OutputStream::try_default().map_err(|e| format!("sortie son indisponible : {e}"))?);
            }
            let handle = &self.stream.as_ref().ok_or("sortie son indisponible")?.1;
            let sink = Sink::try_new(handle).map_err(|e| format!("sortie son indisponible : {e}"))?;
            sink.set_volume(self.volume);
            if paused {
                sink.pause();
            }
            sink.append(source);
            if start > 0.5 {
                let _ = sink.try_seek(Duration::from_secs_f64(start));
            }
            self.sink = Some(sink);
            Ok(())
        }
        fn pause(&mut self) {
            if let Some(s) = &self.sink {
                s.pause();
            }
        }
        fn resume(&mut self) {
            if let Some(s) = &self.sink {
                s.play();
            }
        }
        fn stop(&mut self) {
            if let Some(s) = self.sink.take() {
                s.stop();
            }
        }
        fn set_volume(&mut self, v: f32) {
            self.volume = v;
            if let Some(s) = &self.sink {
                s.set_volume(v);
            }
        }
        fn seek(&mut self, secs: f64) -> Result<(), String> {
            let s = self.sink.as_ref().ok_or("rien en lecture")?;
            s.try_seek(Duration::from_secs_f64(secs.max(0.0))).map_err(|e| format!("déplacement impossible : {e}"))
        }
        fn position(&self) -> f64 {
            self.sink.as_ref().map_or(0.0, |s| s.get_pos().as_secs_f64())
        }
        fn finished(&self) -> bool {
            self.sink.as_ref().is_none_or(|s| s.empty())
        }
        fn reopen(&mut self) {
            self.stop();
            self.stream = None;
        }
    }
}

/// La sortie du système : le vrai lecteur sous Windows, sinon une sortie qui refuse proprement.
pub fn system_output() -> Box<dyn Output> {
    #[cfg(windows)]
    {
        Box::new(real::RodioOutput::default())
    }
    #[cfg(not(windows))]
    {
        Box::new(NullOutput("la lecture intégrée n'est disponible que sous Windows"))
    }
}

// ---------- état partagé ----------

/// Ce que l'interface affiche.
#[derive(Debug, Clone, Default)]
pub struct LocalView {
    pub settings: LocalSettings,
    pub active: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Fichier en cours.
    pub path: Option<std::path::PathBuf>,
    pub position: f64,
    pub duration: f64,
    pub queue_len: usize,
    pub queue_number: usize,
    /// Nom de la playlist en cours.
    pub playlist: String,
    pub error: Option<String>,
    pub playlists: Vec<PlaylistInfo>,
    pub single_files: usize,
    /// Les prochains titres de la file (titre, artiste), dans l'ordre de lecture.
    pub upcoming: Vec<(String, String)>,
    /// Fichiers de ces prochains titres (pour leurs pochettes), dans le même ordre.
    pub upcoming_paths: Vec<std::path::PathBuf>,
}

enum Cmd {
    /// `shuffle` : règle l'aléatoire (et le mémorise) avant de lancer ; `None` garde le réglage actuel.
    Play { entries: Vec<Entry>, start: usize, name: String, shuffle: Option<bool> },
    Toggle,
    Pause,
    Resume,
    Next,
    Prev,
    Seek(f64),
    Volume(f32),
    SetShuffle(bool),
    SetNormalize(bool),
    /// Saute au n-ième titre à venir (1 = le suivant).
    Jump(usize),
    SetRepeat(Repeat),
    Stop,
    /// Republie l'état tout de suite (le hub vient d'être branché).
    Republish,
    Quit,
}

/// Recherche d'une pochette en ligne : (artiste, titre) → adresse https d'un hébergeur autorisé.
pub type CoverLookup = Arc<dyn Fn(String, String) -> futures_util::future::BoxFuture<'static, Option<String>> + Send + Sync>;

pub(crate) fn online_cover_lookup() -> CoverLookup {
    Arc::new(|artist, title| Box::pin(async move { itunes_cover(&artist, &title).await }))
}

struct Shared {
    loudness: Arc<Loudness>,
    hub: Arc<Hub>,
    /// Pochette trouvée en ligne pour le titre en cours : (artiste, titre, adresse). Republiée à chaque envoi d'état, sinon
    /// le battement régulier du lecteur effacerait la pochette que le hub vient de recevoir.
    web_cover: Mutex<(String, String, Option<String>)>,
    cover_lookup: Mutex<CoverLookup>,
    lyrics: Arc<crate::lyrics::Store>,
    library: Arc<Library>,
    dir: PathBuf,
    rt: tokio::runtime::Handle,
    view: Mutex<LocalView>,
    on_change: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl Shared {
    fn notify(&self) {
        let f = self.on_change.relock().clone();
        if let Some(f) = f {
            f();
        }
    }
}

/// Lecteur intégré. Se crée une fois ; `enable` le branche ou le débranche du hub selon la plateforme choisie.
pub struct Local {
    shared: Arc<Shared>,
    tx: Mutex<Sender<Cmd>>,
}

/// Informations déjà lues du fichier en cours, gardées pour les republications (position, pause…).
struct Current {
    entry: Entry,
    album: String,
    cover: Option<String>,
    cover_web: Option<String>,
    duration: f64,
}

impl Local {
    pub fn new(hub: Arc<Hub>, lyrics: Arc<crate::lyrics::Store>, library: Arc<Library>, dir: PathBuf, rt: tokio::runtime::Handle) -> Arc<Local> {
        Self::with_output(hub, lyrics, library, dir, rt, system_output)
    }

    /// `make_output` est appelé dans le thread du lecteur (la sortie son n'a pas à être `Send`).
    pub fn with_output(hub: Arc<Hub>, lyrics: Arc<crate::lyrics::Store>, library: Arc<Library>, dir: PathBuf, rt: tokio::runtime::Handle, make_output: impl FnOnce() -> Box<dyn Output> + Send + 'static) -> Arc<Local> {
        let settings = load_settings(&dir);
        let shared = Arc::new(Shared { loudness: Loudness::new(&dir), hub, web_cover: Mutex::new(Default::default()), cover_lookup: Mutex::new(online_cover_lookup()), lyrics, library, dir, rt, view: Mutex::new(LocalView { settings, ..Default::default() }), on_change: Mutex::new(None) });
        let (tx, rx) = channel();
        let sh = shared.clone();
        std::thread::Builder::new().name("local-player".into()).spawn(move || run(rx, sh, make_output())).expect("thread du lecteur");
        Arc::new(Local { shared, tx: Mutex::new(tx) })
    }

    fn send(&self, c: Cmd) {
        let _ = self.tx.relock().send(c);
    }

    pub fn set_on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.shared.on_change.relock() = Some(Arc::new(f));
    }

    /// Branche le lecteur sur le hub (plateforme « Fichier local » choisie) ou le coupe.
    pub fn enable(self: &Arc<Self>, on: bool) {
        if self.shared.view.relock().active == on {
            return;
        }
        if on {
            let me = self.clone();
            self.shared.hub.set_local(true, Some(Arc::new(move |id, cmd| me.command(id, cmd))));
        } else {
            self.shared.hub.set_local(false, None);
            self.send(Cmd::Stop);
        }
        self.shared.view.relock().active = on;
        if on {
            self.send(Cmd::Republish);
        }
        self.shared.notify();
    }

    /// Commande venue du hub (interface, raccourcis, Stream Deck, mod…).
    fn command(&self, id: &str, cmd: &Value) {
        let num = |k: &str| cmd.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
        let res: Result<(), String> = match cmd.get("action").and_then(Value::as_str) {
            Some("play") | Some("resume") => {
                self.send(Cmd::Resume);
                Ok(())
            }
            Some("pause") => {
                self.send(Cmd::Pause);
                Ok(())
            }
            Some("toggle") => {
                self.send(Cmd::Toggle);
                Ok(())
            }
            Some("next") => {
                self.send(Cmd::Next);
                Ok(())
            }
            Some("prev") => {
                self.send(Cmd::Prev);
                Ok(())
            }
            Some("seek") => num("seconds").map(|s| self.send(Cmd::Seek(s.clamp(0.0, 86_400.0)))).ok_or_else(|| "invalid_command".to_string()),
            Some("volume") => num("value").map(|v| self.send(Cmd::Volume(v.clamp(0.0, 1.0) as f32))).ok_or_else(|| "invalid_command".to_string()),
            _ => Err("unsupported_command".into()),
        };
        // le hub tient son verrou pendant qu'il appelle cette fonction : le résultat est rendu juste après, sans le reprendre ici
        let (hub, id) = (self.shared.hub.clone(), id.to_string());
        self.shared.rt.spawn(async move { hub.local_result(&id, res) });
    }

    // ----- ce que l'interface appelle -----

    pub fn view(&self) -> LocalView {
        let mut v = self.shared.view.relock().clone();
        v.playlists = self.shared.library.playlists();
        v.single_files = self.shared.library.single_files();
        v
    }

    pub fn play_playlist(&self, index: usize, start: usize) {
        self.play_playlist_with(index, start, None);
    }

    pub fn play_files(&self, start: usize) {
        self.play_files_with(start, None);
    }

    /// Lance une playlist ; `shuffle: Some(true)` la mélange et démarre sur un titre pris au hasard (sinon le premier serait toujours le même).
    pub fn play_playlist_with(&self, index: usize, start: usize, shuffle: Option<bool>) {
        let entries: Vec<Entry> = self.shared.library.tracks(index).iter().map(|p| audiolib::entry_from_path(p)).collect();
        let name = self.shared.library.playlists().get(index).map(|p| p.name.clone()).unwrap_or_default();
        let start = if shuffle == Some(true) { random_start(entries.len()) } else { start };
        self.send(Cmd::Play { entries, start, name, shuffle });
    }

    pub fn play_files_with(&self, start: usize, shuffle: Option<bool>) {
        let entries: Vec<Entry> = self.shared.library.tracks(self.shared.library.files_index()).iter().map(|p| audiolib::entry_from_path(p)).collect();
        let start = if shuffle == Some(true) { random_start(entries.len()) } else { start };
        self.send(Cmd::Play { entries, start, name: String::new(), shuffle });
    }

    pub fn toggle(&self) {
        self.send(Cmd::Toggle);
    }
    pub fn next(&self) {
        self.send(Cmd::Next);
    }
    pub fn prev(&self) {
        self.send(Cmd::Prev);
    }
    pub fn stop(&self) {
        self.send(Cmd::Stop);
    }
    pub fn seek(&self, secs: f64) {
        self.send(Cmd::Seek(secs));
    }
    pub fn set_volume(&self, v: f32) {
        self.send(Cmd::Volume(v));
    }
    pub fn set_shuffle(&self, on: bool) {
        self.send(Cmd::SetShuffle(on));
    }
    pub fn set_repeat(&self, r: Repeat) {
        self.send(Cmd::SetRepeat(r));
    }
    pub fn set_normalize(&self, on: bool) {
        self.send(Cmd::SetNormalize(on));
    }
    pub fn jump(&self, offset: usize) {
        self.send(Cmd::Jump(offset));
    }
    /// Tests : remplace la recherche de pochette en ligne (jamais de vrai réseau dans les tests).
    pub fn set_cover_lookup(&self, f: CoverLookup) {
        *self.shared.cover_lookup.relock() = f;
    }

    pub fn shutdown(&self) {
        self.send(Cmd::Quit);
    }
}

// ---------- thread du lecteur ----------

/// Titre de départ au hasard pour une file mélangée.
pub fn random_start(n: usize) -> usize {
    use rand::Rng;
    if n <= 1 { 0 } else { rand::thread_rng().gen_range(0..n) }
}

const HEARTBEAT: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(250);
/// Temps laissé à la mesure d'un fichier jamais analysé avant de commencer à le jouer (le titre suivant est mesuré d'avance).
const ANALYSIS_WAIT: Duration = Duration::from_millis(1500);
/// Si la mesure arrive après le début : correction par petits pas, sans saut audible.
const RAMP_DB: f64 = 1.5;
const UPCOMING: usize = 100;

/// Correction de niveau du titre en cours.
#[derive(Default)]
struct Level {
    applied: f64,
    target: f64,
    /// La mesure n'est pas encore prête.
    pending: bool,
}

impl Level {
    fn output(&self, settings: &LocalSettings) -> f32 {
        gain(settings.volume) * if settings.normalize { db_to_linear(self.applied) } else { 1.0 }
    }

    /// Avance d'un cran vers la correction voulue ; vrai si elle a changé.
    fn step(&mut self) -> bool {
        let d = (self.target - self.applied).clamp(-RAMP_DB, RAMP_DB);
        self.applied += d;
        d != 0.0
    }
}

fn run(rx: Receiver<Cmd>, sh: Arc<Shared>, mut out: Box<dyn Output>) {
    let mut queue: Option<Queue> = None;
    let mut cur: Option<Current> = None;
    let mut playing = false;
    let mut settings = sh.view.relock().settings.clone();
    let mut level = Level::default();
    out.set_volume(level.output(&settings));
    let mut last_pub = Instant::now();

    // publie l'état courant dans le hub et dans la vue de l'interface
    let publish = |cur: &Option<Current>, playing: bool, pos: f64, queue: &Option<Queue>, settings: &LocalSettings, error: Option<String>, name: Option<&str>| {
        {
            let mut v = sh.view.relock();
            v.settings = settings.clone();
            v.playing = playing;
            v.position = pos;
            v.error = error;
            if let Some(c) = cur {
                v.path = Some(c.entry.path.clone());
                v.title = c.entry.title.clone();
                v.artist = c.entry.artist.clone();
                v.album = c.album.clone();
                v.duration = c.duration;
            } else {
                v.path = None;
                v.title.clear();
                v.artist.clear();
                v.album.clear();
                v.duration = 0.0;
            }
            v.queue_len = queue.as_ref().map_or(0, |q| q.len());
            v.queue_number = queue.as_ref().map_or(0, |q| q.number());
            v.upcoming = queue.as_ref().map_or_else(Vec::new, |q| q.upcoming(UPCOMING).into_iter().map(|e| (e.title.clone(), e.artist.clone())).collect());
            v.upcoming_paths = queue.as_ref().map_or_else(Vec::new, |q| q.upcoming(UPCOMING).into_iter().map(|e| e.path.clone()).collect());
            if let Some(n) = name {
                v.playlist = n.to_string();
            }
            if cur.is_none() {
                v.playlist.clear();
            }
        }
        let state = cur.as_ref().map(|c| {
            let mut st = state_json(c, playing, pos, settings.volume);
            apply_web_cover(&sh, c, &mut st);
            st
        });
        sh.hub.from_local(state);
        sh.notify();
    };

    // charge l'entrée courante de la file ; saute les fichiers illisibles
    let start_current = |out: &mut Box<dyn Output>, queue: &mut Option<Queue>, cur: &mut Option<Current>, playing: &mut bool, level: &mut Level, settings: &LocalSettings| -> Result<(), String> {
        let mut last_err = String::new();
        for _ in 0..queue.as_ref().map_or(0, |q| q.len()).max(1) {
            let Some(entry) = queue.as_ref().and_then(|q| q.current()).cloned() else { break };
            // niveau du morceau réglé AVANT qu'il ne démarre
            let known = if settings.normalize { sh.loudness.gain_within(&entry.path, ANALYSIS_WAIT) } else { None };
            *level = Level { applied: known.unwrap_or(0.0), target: known.unwrap_or(0.0), pending: settings.normalize && known.is_none() };
            out.set_volume(level.output(settings));
            match out.load(&entry.path, 0.0, false) {
                Ok(()) => {
                    *cur = Some(describe(&sh, entry));
                    *playing = true;
                    if settings.normalize && let Some(next) = queue.as_ref().and_then(|q| q.upcoming(1).first().copied()) {
                        sh.loudness.prefetch(&next.path);
                    }
                    return Ok(());
                }
                Err(e) => {
                    last_err = e;
                    // un fichier supprimé ou corrompu est sauté ; une sortie son absente arrête tout de suite
                    if last_err.starts_with("sortie son") || last_err.contains("n'est disponible") {
                        break;
                    }
                    if queue.as_mut().and_then(|q| q.next(false)).is_none() {
                        break;
                    }
                }
            }
        }
        *cur = None;
        *playing = false;
        Err(if last_err.is_empty() { "aucun fichier lisible".into() } else { last_err })
    };

    loop {
        let msg = rx.recv_timeout(TICK);
        let mut name: Option<String> = None;
        let mut changed = false;
        let mut error: Option<String> = None;
        match msg {
            Ok(Cmd::Quit) | Err(RecvTimeoutError::Disconnected) => {
                out.stop();
                return;
            }
            Ok(Cmd::Play { entries, start, name: n, shuffle }) => {
                if let Some(on) = shuffle {
                    settings.shuffle = on;
                    save_settings(&sh.dir, &settings);
                }
                if entries.is_empty() {
                    error = Some("aucun fichier audio dans cette playlist".into());
                } else {
                    queue = Some(Queue::new(entries, start, settings.shuffle, settings.repeat));
                    name = Some(n);
                    if let Err(e) = start_current(&mut out, &mut queue, &mut cur, &mut playing, &mut level, &settings) {
                        error = Some(e);
                    }
                }
                changed = true;
            }
            Ok(Cmd::Toggle) => {
                if cur.is_some() {
                    playing = !playing;
                    if playing { out.resume() } else { out.pause() }
                    changed = true;
                }
            }
            Ok(Cmd::Pause) => {
                if cur.is_some() && playing {
                    playing = false;
                    out.pause();
                    changed = true;
                }
            }
            Ok(Cmd::Resume) => {
                if cur.is_some() && !playing {
                    playing = true;
                    out.resume();
                    changed = true;
                }
            }
            Ok(Cmd::Next) | Ok(Cmd::Prev) if queue.is_none() => {}
            Ok(c @ (Cmd::Next | Cmd::Prev)) => {
                let q = queue.as_mut().unwrap();
                let moved = if matches!(c, Cmd::Next) { q.next(false).is_some() } else { q.previous().is_some() };
                if moved {
                    if let Err(e) = start_current(&mut out, &mut queue, &mut cur, &mut playing, &mut level, &settings) {
                        error = Some(e);
                    }
                } else {
                    out.stop();
                    cur = None;
                    playing = false;
                }
                changed = true;
            }
            Ok(Cmd::Seek(s)) => {
                if let Some(c) = &cur {
                    let s = if c.duration > 0.0 { s.min(c.duration - 0.5).max(0.0) } else { s };
                    match out.seek(s) {
                        Ok(()) => {}
                        Err(e) => error = Some(e),
                    }
                    changed = true;
                }
            }
            Ok(Cmd::Volume(v)) => {
                settings.volume = v.clamp(0.0, 1.0);
                out.set_volume(level.output(&settings));
                save_settings(&sh.dir, &settings);
                changed = true;
            }
            Ok(Cmd::SetShuffle(on)) => {
                settings.shuffle = on;
                if let Some(q) = queue.as_mut() {
                    q.set_shuffle(on);
                }
                save_settings(&sh.dir, &settings);
                changed = true;
            }
            Ok(Cmd::SetRepeat(r)) => {
                settings.repeat = r;
                if let Some(q) = queue.as_mut() {
                    q.set_repeat(r);
                }
                save_settings(&sh.dir, &settings);
                changed = true;
            }
            Ok(Cmd::SetNormalize(on)) => {
                settings.normalize = on;
                save_settings(&sh.dir, &settings);
                level = Level { pending: on && cur.is_some(), ..Level::default() };
                out.set_volume(level.output(&settings));
                changed = true;
            }
            Ok(Cmd::Jump(offset)) => {
                if queue.as_mut().and_then(|q| q.jump(offset)).is_some() {
                    if let Err(e) = start_current(&mut out, &mut queue, &mut cur, &mut playing, &mut level, &settings) {
                        error = Some(e);
                    }
                    changed = true;
                }
            }
            Ok(Cmd::Republish) => changed = true,
            Ok(Cmd::Stop) => {
                out.stop();
                queue = None;
                cur = None;
                playing = false;
                changed = true;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }

        // le titre est fini : suivant (ou arrêt à la fin de la file)
        if cur.is_some() && playing && out.finished() {
            // un titre « terminé » avant la première seconde : la sortie son a été perdue (périphérique débranché) ; on s'arrête au lieu de
            // défiler toute la file (surtout en répétition), et la prochaine lecture rouvre le périphérique
            if cur.as_ref().is_some_and(|c| c.duration > 3.0) && out.position() < 1.0 {
                out.reopen();
                cur = None;
                playing = false;
                queue = None;
                error = Some("sortie son perdue : vérifie le périphérique audio puis relance la lecture".into());
                changed = true;
            } else {
            let more = queue.as_mut().and_then(|q| q.next(true)).is_some();
            if more {
                if let Err(e) = start_current(&mut out, &mut queue, &mut cur, &mut playing, &mut level, &settings) {
                    error = Some(e);
                }
            } else {
                out.stop();
                cur = None;
                playing = false;
                queue = None;
            }
            changed = true;
            }
        }

        // mesure arrivée après le début du titre : on rejoint le bon niveau en douceur
        if level.pending && let Some(c) = &cur && let Some(g) = sh.loudness.cached(&c.entry.path) {
            level.target = g;
            level.pending = false;
        }
        if level.step() {
            out.set_volume(level.output(&settings));
        }

        let pos = if cur.is_some() { out.position() } else { 0.0 };
        // un réglage du curseur d'une autre source (volume, etc.) est déjà pris en compte ; on republie aussi au rythme du cœur
        if changed || (cur.is_some() && last_pub.elapsed() >= HEARTBEAT) {
            let keep_err = if changed { error } else { None };
            publish(&cur, playing, pos, &queue, &settings, keep_err, name.as_deref());
            last_pub = Instant::now();
        }
    }
}

fn state_json(c: &Current, playing: bool, pos: f64, volume: f32) -> Value {
    let mut s = json!({
        "provider": "local",
        "title": c.entry.title,
        "artist": c.entry.artist,
        "album": c.album,
        "playing": playing,
        "position": pos,
        "duration": c.duration,
        "volume": volume,
        "canVolume": true,
        "canSeek": true,
        "ts": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
    });
    if let Some(cv) = &c.cover {
        s["cover"] = json!(cv);
    }
    if let Some(w) = &c.cover_web {
        s["coverWeb"] = json!(w);
    }
    s
}

/// Lit les balises du fichier, prépare pochette et paroles.
fn describe(sh: &Arc<Shared>, entry: Entry) -> Current {
    let tags = audiolib::read_tags(&entry.path);
    let title = if tags.title.is_empty() { entry.title.clone() } else { tags.title.clone() };
    let artist = if tags.artist.is_empty() { entry.artist.clone() } else { tags.artist.clone() };
    let duration = tags.duration.or(entry.duration).unwrap_or(0.0);
    // image du fichier, sinon celle préparée à l'ajout du dossier
    let cover = tags.cover.clone().or_else(|| crate::coverstore::cached(&entry.path)).map(crate::cover::register_local);
    let mut e = entry;
    e.title = title;
    e.artist = artist;
    e.duration = Some(duration).filter(|d| *d > 0.0);
    let probe = json!({ "title": e.title, "artist": e.artist, "album": tags.album, "duration": duration });
    // paroles intégrées / fichier .lrc voisin : proposées avant la publication, l'appli ne les cherche donc pas en ligne
    if let (Some(lrc), Some((key, _))) = (&tags.lrc, crate::lyrics::track_key(&probe)) {
        sh.lyrics.offer(&key, vec![lrc.clone()]);
    }
    let cover_web = None;
    let cur = Current { entry: e, album: tags.album, cover, cover_web, duration };
    spawn_cover_lookup(sh, &cur);
    cur
}

/// Ajoute à l'état la pochette trouvée en ligne pour CE titre (elle doit survivre aux republications du lecteur).
fn apply_web_cover(sh: &Shared, c: &Current, st: &mut Value) {
    let g = sh.web_cover.relock();
    let Some(url) = g.2.as_deref().filter(|_| g.0 == c.entry.artist && g.1 == c.entry.title) else { return };
    if let Some(o) = st.as_object_mut() {
        o.insert("coverWeb".into(), json!(url));
        if o.get("cover").and_then(Value::as_str).is_none_or(str::is_empty) {
            o.insert("cover".into(), json!(url));
        }
    }
}

/// Cherche en ligne une pochette (https) : pour le statut Discord, qui n'accepte pas les images du PC, et pour les fichiers sans
/// image intégrée. Réseau : sans effet si indisponible. Le résultat est gardé par le lecteur (voir `apply_web_cover`).
fn spawn_cover_lookup(sh: &Arc<Shared>, cur: &Current) {
    let (artist, title) = (cur.entry.artist.clone(), cur.entry.title.clone());
    *sh.web_cover.relock() = (artist.clone(), title.clone(), None);
    if title.is_empty() {
        return;
    }
    let (sh, lookup) = (sh.clone(), sh.cover_lookup.relock().clone());
    let rt = sh.rt.clone();
    rt.spawn(async move {
        if let Some(url) = lookup(artist.clone(), title.clone()).await.filter(|u| crate::cover::allowed(u)) {
            {
                let mut g = sh.web_cover.relock();
                if g.0 != artist || g.1 != title {
                    return; // un autre morceau a pris la suite
                }
                g.2 = Some(url.clone());
            }
            sh.hub.local_cover_web(&artist, &title, &url);
        }
    });
}

/// Pochette trouvée en ligne (adresse https d'un hébergeur autorisé), ou `None` : iTunes d'abord, puis Deezer.
async fn itunes_cover(artist: &str, title: &str) -> Option<String> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(6)).redirect(reqwest::redirect::Policy::none()).build().ok()?;
    if let Some(u) = fetch_cover_json(&client, "https://itunes.apple.com/search", &[("term", format!("{artist} {title}").trim()), ("media", "music"), ("entity", "song"), ("limit", "1")], |v| {
        v["results"][0]["artworkUrl100"].as_str().map(|a| a.replace("100x100bb", "600x600bb"))
    })
    .await
    {
        return Some(u);
    }
    // Deezer : recherche publique, sans compte
    let q = if artist.is_empty() { title.to_string() } else { format!("artist:\"{artist}\" track:\"{title}\"") };
    fetch_cover_json(&client, "https://api.deezer.com/search", &[("q", q.as_str()), ("limit", "1")], |v| v["data"][0]["album"]["cover_xl"].as_str().map(str::to_string)).await
}

async fn fetch_cover_json(client: &reqwest::Client, base: &str, params: &[(&str, &str)], pick: impl Fn(&Value) -> Option<String>) -> Option<String> {
    let url = reqwest::Url::parse_with_params(base, params).ok()?;
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.bytes().await.ok().filter(|b| b.len() < 256 * 1024)?;
    let v: Value = serde_json::from_slice(&body).ok()?;
    pick(&v).filter(|u| crate::cover::allowed(u))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audiolib::tests::{tmp_dir, write_wav};
    use crate::config::Platform;

    /// Sortie simulée : le test la pilote (fin de fichier, panne) et lit ce qu'on lui a demandé.
    #[derive(Default)]
    struct Sim {
        loaded: Option<PathBuf>,
        paused: bool,
        pos: f64,
        done: bool,
        volume: f32,
        loads: usize,
        reopened: usize,
        fail: Option<String>,
    }

    struct SimOutput(Arc<Mutex<Sim>>);

    impl Output for SimOutput {
        fn load(&mut self, path: &Path, _start: f64, paused: bool) -> Result<(), String> {
            let mut s = self.0.relock();
            if let Some(e) = &s.fail {
                return Err(e.clone());
            }
            if !path.is_file() {
                return Err("fichier illisible : introuvable".into());
            }
            s.loaded = Some(path.to_path_buf());
            s.paused = paused;
            s.pos = 0.0;
            s.done = false;
            s.loads += 1;
            Ok(())
        }
        fn pause(&mut self) {
            self.0.relock().paused = true;
        }
        fn resume(&mut self) {
            self.0.relock().paused = false;
        }
        fn stop(&mut self) {
            let mut s = self.0.relock();
            s.loaded = None;
            s.done = true;
        }
        fn set_volume(&mut self, v: f32) {
            self.0.relock().volume = v;
        }
        fn seek(&mut self, secs: f64) -> Result<(), String> {
            self.0.relock().pos = secs;
            Ok(())
        }
        fn position(&self) -> f64 {
            self.0.relock().pos
        }
        fn finished(&self) -> bool {
            self.0.relock().done
        }
        fn reopen(&mut self) {
            self.0.relock().reopened += 1;
        }
    }

    struct Rig {
        local: Arc<Local>,
        hub: Arc<Hub>,
        sim: Arc<Mutex<Sim>>,
        lib: Arc<Library>,
        dir: PathBuf,
    }

    fn rig(name: &str, tracks: &[(&str, u32, Option<(&str, &str)>)]) -> (Rig, tokio::runtime::Runtime) {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let dir = tmp_dir(name);
        let music = dir.join("musique");
        std::fs::create_dir_all(&music).unwrap();
        for (f, secs, tags) in tracks {
            write_wav(&music.join(f), *secs, *tags);
        }
        let lib = Library::load(&dir);
        lib.add_path(music.to_str().unwrap()).unwrap();
        lib.rescan();
        let hub = Arc::new(Hub::new());
        hub.set_flags(crate::state::Flags::ALL_ON);
        hub.set_active(&[Platform::Local], Platform::Local);
        let store = crate::lyrics::Store::new(&hub, &dir);
        let sim = Arc::new(Mutex::new(Sim::default()));
        let s2 = sim.clone();
        let local = Local::with_output(hub.clone(), store, lib.clone(), dir.clone(), rt.handle().clone(), move || Box::new(SimOutput(s2)));
        local.set_cover_lookup(Arc::new(|_, _| Box::pin(async { None })));
        local.enable(true);
        (Rig { local, hub, sim, lib, dir }, rt)
    }

    fn wait(what: &str, mut f: impl FnMut() -> bool) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) {
            if f() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("délai dépassé : {what}");
    }

    fn state(r: &Rig) -> Option<Value> {
        r.hub.view().state
    }

    fn title(r: &Rig) -> String {
        state(r).and_then(|s| s["title"].as_str().map(String::from)).unwrap_or_default()
    }

    #[test]
    fn the_volume_curve_is_gentle() {
        assert_eq!(gain(0.0), 0.0);
        assert_eq!(gain(1.0), 1.0);
        assert!((gain(0.5) - 0.25).abs() < 1e-6);
        assert_eq!(gain(f32::NAN), 0.0);
        assert_eq!(gain(7.0), 1.0);
    }

    #[test]
    fn settings_are_sanitized_and_round_trip() {
        let s = LocalSettings { volume: f32::NAN, ..Default::default() }.sanitized();
        assert_eq!(s.volume, 0.7);
        let d = std::env::temp_dir().join(format!("mc-local-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(load_settings(&d), LocalSettings::default());
        let s = LocalSettings { volume: 0.3, shuffle: true, repeat: Repeat::All, normalize: false };
        std::fs::create_dir_all(&d).unwrap();
        save_settings(&d, &s);
        assert_eq!(load_settings(&d), s);
        std::fs::write(d.join("local.json"), "{ cassé").unwrap();
        assert_eq!(load_settings(&d), LocalSettings::default());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn playing_a_playlist_publishes_the_tags_and_follows_commands() {
        let (r, _rt) = rig("play", &[("a.wav", 30, Some(("Premier", "Artiste A"))), ("b.wav", 40, Some(("Second", "Artiste B")))]);
        assert_eq!(r.local.view().playlists.len(), 1);
        r.local.play_playlist(0, 0);
        wait("premier titre publié", || title(&r) == "Premier");
        let s = state(&r).unwrap();
        assert_eq!((s["artist"].as_str(), s["playing"].as_bool(), s["provider"].as_str()), (Some("Artiste A"), Some(true), Some("local")));
        assert!(s["duration"].as_f64().unwrap() > 29.0, "durée lue dans le fichier");
        assert_eq!(r.hub.platform(), Platform::Local);

        // les commandes de l'application (raccourcis, interface, Stream Deck) arrivent au lecteur par le hub
        r.hub.gui_request(json!({"action":"pause"})).unwrap();
        wait("pause", || state(&r).and_then(|s| s["playing"].as_bool()) == Some(false));
        assert!(r.sim.relock().paused);
        r.hub.gui_request(json!({"action":"play"})).unwrap();
        wait("reprise", || state(&r).and_then(|s| s["playing"].as_bool()) == Some(true));
        r.hub.gui_request(json!({"action":"seek","seconds":12.0})).unwrap();
        wait("position", || r.sim.relock().pos == 12.0);
        r.hub.gui_request(json!({"action":"next"})).unwrap();
        wait("titre suivant", || title(&r) == "Second");
        r.hub.gui_request(json!({"action":"prev"})).unwrap();
        wait("titre précédent", || title(&r) == "Premier");
    }

    #[test]
    fn volume_uses_the_gentle_curve_and_is_remembered() {
        let (r, _rt) = rig("vol", &[("a.wav", 10, None)]);
        r.hub.gui_request(json!({"action":"volume","value":0.5})).unwrap();
        wait("volume appliqué", || (r.sim.relock().volume - 0.25).abs() < 1e-6);
        wait("volume enregistré", || load_settings(&r.dir).volume == 0.5);
        assert_eq!(r.local.view().settings.volume, 0.5);
    }

    #[test]
    fn a_track_that_ends_starts_the_next_and_the_last_one_stops_everything() {
        let (r, _rt) = rig("end", &[("a.wav", 20, Some(("Un", "X"))), ("b.wav", 20, Some(("Deux", "X")))]);
        r.local.play_playlist(0, 0);
        wait("un", || title(&r) == "Un");
        r.sim.relock().pos = 19.9;
        r.sim.relock().done = true;
        wait("deux", || title(&r) == "Deux");
        r.sim.relock().done = true;
        wait("file terminée", || state(&r).is_none());
        assert!(!r.local.view().playing);
    }

    #[test]
    fn a_missing_file_is_skipped_and_a_missing_sound_device_is_reported() {
        let (r, _rt) = rig("err", &[("a.wav", 20, Some(("Un", "X"))), ("b.wav", 20, Some(("Deux", "X")))]);
        let first = r.lib.tracks(0)[0].clone();
        std::fs::remove_file(&first).unwrap();
        r.local.play_playlist(0, 0);
        wait("le fichier manquant est sauté", || title(&r) == "Deux");
        r.sim.relock().fail = Some("sortie son indisponible : aucune carte".into());
        r.local.play_playlist(0, 0);
        wait("erreur affichée", || r.local.view().error.as_deref().is_some_and(|e| e.contains("sortie son")));
    }

    #[test]
    fn losing_the_sound_device_stops_instead_of_racing_through_the_queue() {
        let (r, _rt) = rig("lost", &[("a.wav", 20, Some(("Un", "X"))), ("b.wav", 20, Some(("Deux", "X")))]);
        r.local.set_repeat(Repeat::All);
        r.local.play_playlist(0, 0);
        wait("un", || title(&r) == "Un");
        let loads = r.sim.relock().loads;
        r.sim.relock().done = true; // fini à 0 s : périphérique perdu
        wait("arrêt", || state(&r).is_none());
        assert_eq!(r.sim.relock().loads, loads, "aucun titre suivant n'a été lancé");
        assert_eq!(r.sim.relock().reopened, 1);
        assert!(r.local.view().error.is_some());
    }

    #[test]
    fn embedded_lyrics_are_offered_before_the_state_so_nothing_is_fetched_online() {
        let (r, _rt) = rig("lrc", &[("a.wav", 20, Some(("Chanson", "Chanteur")))]);
        let f = r.lib.tracks(0)[0].clone();
        std::fs::write(f.with_extension("lrc"), "[00:01.00]Bonjour\n[00:05.00]Salut\n").unwrap();
        r.local.play_playlist(0, 0);
        wait("titre", || title(&r) == "Chanson");
        let key = crate::lyrics::track_key(&state(&r).unwrap()).map(|(k, _)| k).unwrap();
        wait("paroles", || r.local.shared.lyrics.cached(&key));
    }

    #[test]
    fn disabling_the_platform_forgets_the_state() {
        let (r, _rt) = rig("off", &[("a.wav", 20, Some(("Un", "X")))]);
        r.local.play_playlist(0, 0);
        wait("titre", || title(&r) == "Un");
        r.local.enable(false);
        wait("oublié", || state(&r).is_none());
        assert!(r.hub.gui_request(json!({"action":"pause"})).is_err() || r.hub.view().state.is_none());
    }

    #[test]
    fn local_covers_stay_in_memory_and_are_never_usable_by_other_outputs() {
        let url = crate::cover::register_local(vec![1, 2, 3]);
        assert!(crate::cover::is_local(&url));
        assert!(!crate::cover::allowed(&url), "Discord, OBS et le mod refusent cette adresse");
        assert!(!crate::cover::link_allowed(&url));
        let mut first = url.clone();
        for _ in 0..40 {
            first = crate::cover::register_local(vec![9]);
        }
        let _ = first;
        assert!(!crate::cover::allowed("https://is1-ssl.mzzstatic.com/x.jpg"));
        assert!(crate::cover::allowed("https://is1-ssl.mzstatic.com/image/x/600x600bb.jpg"));
    }

    #[test]
    fn an_online_cover_fills_a_missing_cover_and_is_checked() {
        let (r, _rt) = rig("webcover", &[("a.wav", 20, Some(("Titre", "Artiste")))]);
        r.local.play_playlist(0, 0);
        wait("titre", || title(&r) == "Titre");
        assert!(state(&r).unwrap().get("cover").is_none(), "pas de pochette dans le fichier");
        r.hub.local_cover_web("Artiste", "Titre", "https://evil.example/x.jpg");
        r.hub.local_cover_web("Autre", "Titre", "https://cdn-images.dzcdn.net/images/cover/x/1000x1000.jpg");
        assert!(state(&r).unwrap().get("coverWeb").is_none(), "adresse refusée, ou autre morceau");
        r.hub.local_cover_web("Artiste", "Titre", "https://cdn-images.dzcdn.net/images/cover/x/1000x1000.jpg");
        let s = state(&r).unwrap();
        assert_eq!(s["coverWeb"], s["cover"]);
        assert!(s["cover"].as_str().unwrap().contains("dzcdn.net"));
    }

    #[test]
    fn the_online_cover_survives_the_players_own_republications() {
        // Bug d'origine : la pochette trouvée en ligne apparaissait quelques secondes puis disparaissait, car le lecteur
        // republiait son propre état (sans elle) à chaque battement, pause ou saut.
        let (r, _rt) = rig("webcover2", &[("a.wav", 20, Some(("Titre", "Artiste"))), ("b.wav", 20, Some(("Autre", "Artiste")))]);
        r.local.set_cover_lookup(Arc::new(|_, title| {
            Box::pin(async move { (title == "Titre").then(|| "https://cdn-images.dzcdn.net/images/cover/x/1000x1000.jpg".to_string()) })
        }));
        r.local.play_playlist(0, 0);
        wait("pochette en ligne", || state(&r).is_some_and(|s| s.get("coverWeb").is_some()));
        let url = state(&r).unwrap()["coverWeb"].clone();
        for _ in 0..3 {
            r.local.toggle();
            std::thread::sleep(Duration::from_millis(150));
            r.local.seek(5.0);
            std::thread::sleep(Duration::from_millis(150));
            let s = state(&r).unwrap();
            assert_eq!(s["coverWeb"], url, "la pochette reste après republication");
            assert_eq!(s["cover"], url);
        }
        // un autre morceau n'hérite pas de la pochette du précédent
        r.local.next();
        wait("autre titre", || title(&r) == "Autre");
        assert!(state(&r).unwrap().get("coverWeb").is_none());
    }

    #[test]
    fn shuffle_starts_on_a_random_track_remembers_the_choice_and_plain_play_keeps_it() {
        assert_eq!(random_start(0), 0);
        assert_eq!(random_start(1), 0);
        let seen: std::collections::HashSet<usize> = (0..200).map(|_| random_start(5)).collect();
        assert_eq!(seen.len(), 5, "tous les titres peuvent sortir en premier");
        let (r, _rt) = rig("shuf", &[("a.wav", 20, None), ("b.wav", 20, None), ("c.wav", 20, None), ("d.wav", 20, None)]);
        r.local.play_playlist_with(0, 0, Some(true));
        wait("aléatoire mémorisé", || load_settings(&r.dir).shuffle);
        wait("réglage visible", || r.local.view().settings.shuffle);
        wait("lecture", || state(&r).is_some());
        // un clic simple sur un titre garde le réglage (aléatoire toujours actif)
        r.local.play_playlist(0, 1);
        std::thread::sleep(Duration::from_millis(300));
        assert!(load_settings(&r.dir).shuffle);
        r.local.play_playlist_with(0, 0, Some(false));
        wait("aléatoire coupé", || !load_settings(&r.dir).shuffle);
    }

    /// WAV 16 bits : sinus très fort (près de la pleine échelle).
    fn loud_wav(path: &Path) {
        let data: Vec<u8> = (0..44_100u32 * 2).flat_map(|i| ((0.95 * (2.0 * std::f64::consts::PI * 440.0 * f64::from(i) / 44_100.0).sin() * 32767.0) as i16).to_le_bytes()).collect();
        let mut f = b"RIFF".to_vec();
        f.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        f.extend_from_slice(b"WAVEfmt ");
        for v in [16u32.to_le_bytes().to_vec(), 1u16.to_le_bytes().to_vec(), 1u16.to_le_bytes().to_vec(), 44_100u32.to_le_bytes().to_vec(), 88_200u32.to_le_bytes().to_vec(), 2u16.to_le_bytes().to_vec(), 16u16.to_le_bytes().to_vec()] {
            f.extend(v);
        }
        f.extend_from_slice(b"data");
        f.extend_from_slice(&(data.len() as u32).to_le_bytes());
        f.extend(data);
        std::fs::write(path, f).unwrap();
    }

    #[test]
    fn a_loud_track_is_turned_down_and_the_regulator_can_be_switched_off() {
        let (r, _rt) = rig("norm", &[("a.wav", 1, None)]);
        loud_wav(&r.dir.join("musique").join("a.wav"));
        r.local.play_playlist(0, 0);
        let slider = gain(LocalSettings::default().volume);
        wait("morceau fort baissé", || r.sim.relock().loaded.is_some() && r.sim.relock().volume < slider * 0.6);
        r.local.set_normalize(false);
        wait("sans régulateur, le curseur seul", || (r.sim.relock().volume - slider).abs() < 1e-6);
        assert!(!load_settings(&r.dir).normalize);
        r.local.set_normalize(true);
        wait("de nouveau baissé", || r.sim.relock().volume < slider * 0.6);
        r.local.shutdown();
    }

    #[test]
    fn the_queue_is_listed_and_a_title_can_be_picked_in_it() {
        let (r, _rt) = rig("queue", &[("a.wav", 2, None), ("b.wav", 2, None), ("c.wav", 2, None)]);
        r.local.play_playlist(0, 0);
        wait("file annoncée", || r.local.view().upcoming.len() == 2);
        let wanted = r.local.view().upcoming[1].0.clone();
        r.local.jump(2);
        wait("titre choisi", || r.local.view().title == wanted);
        assert!(r.local.view().upcoming.is_empty());
        r.local.shutdown();
    }
}
