//! Bot Discord global : l'application envoie ses pistes (Ogg/Opus) à un serveur `mc-bot` qui les joue dans le salon vocal de
//! l'utilisateur. Le jeton du bot n'est jamais dans l'application ; l'utilisateur s'identifie avec son propre compte Discord (OAuth2,
//! client public + PKCE, sans secret) et le serveur vérifie ce compte auprès de Discord.
//!
//! * L'hôte (celui qui lance le bot depuis son salon vocal) garde seul la file de lecture : il encode ses fichiers, les envoie piste par
//!   piste (la suivante à l'avance) et commande le bot. Aucun audio ne vient de Deezer, Spotify ni YouTube.
//! * Un ami autorisé par l'hôte (et présent dans le salon) peut envoyer des commandes : elles passent par le serveur jusqu'à
//!   l'application de l'hôte, qui les exécute. Il voit en direct ce qui joue.

pub mod encode;
mod browse;
mod commands;
pub use browse::{Browse, Item, Page};
mod conn;

use crate::audiolib::Library;
use crate::voice::queue::{Entry, Queue, Repeat};
use crate::voice::secrets::SecretStore;
use crate::voice::{AccountStatus, NowPlaying, PlayState, api, oauth};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

/// Serveur du bot Discord hébergé par le projet (Render, offre gratuite : voir `bot/DEPLOY.md`). Modifiable dans la page.
pub const DEFAULT_URL: &str = "wss://music-compagnon-bot.onrender.com";
/// Application Discord du bot Discord (identifiant public, pas un secret). Modifiable dans la page.
pub const DEFAULT_CLIENT_ID: &str = "1583210249689501901";
/// La lecture commence dès que ce volume est envoyé (environ 6 s de musique) : le reste suit pendant l'écoute.
const EARLY_BYTES: usize = 96 * 1024;
/// Discord affiche un nouveau statut de salon avec du retard : la ligne de paroles est choisie d'autant en avance.
const LYRICS_LEAD: f64 = 2.0;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ───────────────────────── réglages ─────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalSettings {
    pub url: String,
    pub client_id: String,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Écrire un statut sous le nom du salon vocal (paroles, ou titre et artiste).
    pub status_lyrics: bool,
    /// Le statut montre le titre et l'artiste au lieu des paroles.
    pub status_title: bool,
}

impl Default for GlobalSettings {
    fn default() -> Self {
        Self { url: DEFAULT_URL.into(), client_id: DEFAULT_CLIENT_ID.into(), volume: 0.5, shuffle: false, repeat: Repeat::Off, status_lyrics: true, status_title: false }
    }
}

/// Adresse du serveur : `wss://` (chiffré) ou `ws://` seulement vers cet ordinateur (le jeton Discord ne circule jamais en clair sur Internet).
pub fn valid_url(url: &str) -> bool {
    if url.len() > 200 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    if let Some(rest) = url.strip_prefix("wss://") {
        return !rest.is_empty() && rest.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
    }
    url.strip_prefix("ws://").is_some_and(|rest| rest.starts_with("127.0.0.1") || rest.starts_with("localhost") || rest.starts_with("[::1]"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusMode {
    Lyrics,
    Title,
    Off,
}

impl GlobalSettings {
    pub fn status(&self) -> StatusMode {
        match (self.status_lyrics, self.status_title) {
            (false, _) => StatusMode::Off,
            (true, false) => StatusMode::Lyrics,
            (true, true) => StatusMode::Title,
        }
    }

    pub fn sanitized(mut self) -> Self {
        if !valid_url(&self.url) {
            self.url = DEFAULT_URL.into();
        }
        if !api::valid_snowflake(&self.client_id) {
            self.client_id = DEFAULT_CLIENT_ID.into();
        }
        self.volume = if self.volume.is_finite() { self.volume.clamp(0.0, 1.0) } else { 0.5 };
        self
    }
}

fn load_settings(dir: &std::path::Path) -> GlobalSettings {
    std::fs::read_to_string(dir.join("global.json")).ok().and_then(|t| serde_json::from_str::<GlobalSettings>(&t).ok()).unwrap_or_default().sanitized()
}

fn save_settings(dir: &std::path::Path, s: &GlobalSettings) {
    let _ = crate::config::write_private(&dir.join("global.json"), &serde_json::to_string_pretty(s).unwrap_or_default());
}

// ───────────────────────── ce que l'interface affiche ─────────────────────────

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Link {
    #[default]
    Off,
    Connecting,
    /// Le serveur gratuit dort : il met environ une minute à se réveiller.
    Waking,
    Online,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub allowed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuildEntry {
    pub id: String,
    pub name: String,
    /// Salon vocal où l'utilisateur se trouve en ce moment dans ce serveur.
    pub channel: Option<String>,
    /// Une session est ouverte : (hôte, c'est moi, je suis autorisé).
    pub session: Option<(String, bool, bool)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionInfo {
    pub guild: String,
    pub guild_name: String,
    pub channel_name: String,
    pub owner: String,
    pub mine: bool,
    pub allowed: Vec<Person>,
}

/// Ce que l'hôte joue, vu par un ami.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RemoteState {
    pub title: String,
    pub artist: String,
    pub number: u64,
    pub total: u64,
    pub playing: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub volume: f32,
}

#[derive(Clone, Debug, Default)]
pub struct GlobalView {
    pub account: AccountStatus,
    pub link: Link,
    pub guilds: Vec<GuildEntry>,
    /// Une actualisation demandée à la main est en cours.
    pub refreshing: bool,
    pub session: Option<SessionInfo>,
    /// Personnes présentes dans le salon vocal du bot (pour autoriser des amis).
    pub members: Vec<Person>,
    pub now: NowPlaying,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub volume: f32,
    pub playlists: Vec<crate::audiolib::PlaylistInfo>,
    pub single_files: usize,
    /// Une piste est en cours d'encodage / d'envoi.
    pub preparing: bool,
    /// Ami connecté à la session d'un autre : ce que l'hôte joue.
    pub remote: Option<RemoteState>,
    pub message: Option<String>,
    pub settings: GlobalSettings,
}

// ───────────────────────── moteur (côté hôte) ─────────────────────────

/// Piste envoyée au serveur.
#[derive(Clone)]
struct Slot {
    id: u32,
    entry: Entry,
}

#[derive(Default)]
struct Clock {
    accumulated: f64,
    started: Option<Instant>,
}

impl Clock {
    fn restart(&mut self) {
        self.accumulated = 0.0;
        self.started = Some(Instant::now());
    }
    fn pause(&mut self) {
        if let Some(s) = self.started.take() {
            self.accumulated += s.elapsed().as_secs_f64();
        }
    }
    fn resume(&mut self) {
        if self.started.is_none() {
            self.started = Some(Instant::now());
        }
    }
    fn stop(&mut self) {
        *self = Clock::default();
    }
    fn position(&self) -> f64 {
        self.accumulated + self.started.map_or(0.0, |s| s.elapsed().as_secs_f64())
    }
}

#[derive(Default)]
struct Engine {
    queue: Option<Queue>,
    cur: Option<Slot>,
    next: Option<Slot>,
    next_id: u32,
    /// Chaque (re)démarrage de la file l'incrémente : le travail asynchrone d'une file remplacée est abandonné.
    generation: u64,
    cancel: Option<Arc<AtomicBool>>,
    failures: u32,
    paused: bool,
    prefetching: bool,
}

pub(crate) struct Inner {
    rt: Handle,
    dir: PathBuf,
    store: SecretStore,
    ep: api::Endpoints,
    library: Arc<Library>,
    view: Mutex<GlobalView>,
    settings: Mutex<GlobalSettings>,
    eng: Mutex<Engine>,
    clock: Mutex<Clock>,
    on_change: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Canal d'écriture de la connexion en cours (absent : pas connecté).
    tx: Mutex<Option<mpsc::Sender<Message>>>,
    /// Envois de pistes en attente de la confirmation du serveur.
    pending: Mutex<HashMap<u32, oneshot::Sender<Result<(), String>>>>,
    /// Numéro de la tâche de connexion en cours : une nouvelle tâche (ou l'arrêt) rend l'ancienne obsolète.
    conn_gen: AtomicU64,
    login_gen: AtomicU64,
    feed: crate::voice::status::Feed,
    pacer: Mutex<crate::voice::status::Pacer>,
    /// Une seule piste en cours d'envoi à la fois (leurs morceaux ne portent pas de numéro).
    upload: tokio::sync::Mutex<()>,
    /// Le serveur sait écrire le statut du salon (les anciens ne le savent pas).
    server_status: AtomicBool,
    /// Ami : pages reçues des playlists et de la file de l'hôte.
    library_cache: Mutex<HashMap<(browse::Browse, usize), browse::Cached>>,
    /// Hôte : pochettes annoncées à un ami (identifiant → fichier).
    shared_art: Mutex<HashMap<String, PathBuf>>,
    /// Ami : pochettes demandées, et quand.
    art_asked: Mutex<HashMap<String, Instant>>,
}

#[derive(Clone)]
pub struct GlobalBot {
    inner: Arc<Inner>,
}

impl GlobalBot {
    pub fn new(rt: Handle, dir: PathBuf, library: Arc<Library>) -> GlobalBot {
        Self::with_endpoints(rt, dir, api::Endpoints::default(), library)
    }

    pub fn with_endpoints(rt: Handle, dir: PathBuf, ep: api::Endpoints, library: Arc<Library>) -> GlobalBot {
        let settings = load_settings(&dir);
        let sdir = dir.join("global");
        let _ = std::fs::create_dir_all(&sdir);
        let store = SecretStore::new(&sdir);
        let inner = Arc::new(Inner {
            rt, dir, store, ep, library,
            view: Mutex::new(GlobalView { settings: settings.clone(), shuffle: settings.shuffle, repeat: settings.repeat, volume: settings.volume, ..GlobalView::default() }),
            settings: Mutex::new(settings),
            eng: Mutex::new(Engine::default()),
            clock: Mutex::new(Clock::default()),
            on_change: Mutex::new(None),
            tx: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            conn_gen: AtomicU64::new(0),
            login_gen: AtomicU64::new(0),
            feed: Default::default(),
            pacer: Mutex::default(),
            upload: Default::default(),
            server_status: AtomicBool::new(false),
            library_cache: Mutex::default(),
            shared_art: Mutex::default(),
            art_asked: Mutex::default(),
        });
        if oauth::load(&inner.store).is_some() {
            lock(&inner.view).account = AccountStatus::In(String::new()); // nom connu à la première connexion
        }
        GlobalBot { inner }
    }

    pub fn set_on_change(&self, f: Arc<dyn Fn() + Send + Sync>) {
        *lock(&self.inner.on_change) = Some(f);
    }

    pub fn view(&self) -> GlobalView {
        let i = &self.inner;
        let mut v = lock(&i.view).clone();
        v.playlists = i.library.playlists();
        v.single_files = i.library.single_files();
        if v.now.state != PlayState::Stopped {
            let pos = lock(&i.clock).position();
            v.now.position = v.now.duration.map_or(pos, |d| pos.min(d));
        }
        v
    }

    /// À appeler au démarrage de l'application.
    pub fn set_lyrics_fetcher(&self, f: crate::lyrics::Fetcher) {
        self.inner.feed.set_fetcher(f);
    }

    /// Ce que montre le statut du salon vocal.
    pub fn set_status(&self, mode: StatusMode) {
        self.inner.set_status(mode);
    }

    pub fn start(&self) {
        self.inner.spawn_status_watch();
        self.inner.connect(); // sans compte connecté, rien ne se passe
    }

    /// À appeler à la fermeture : coupe la connexion (le serveur fait quitter le salon au bot après un court délai).
    pub async fn shutdown(&self) {
        let i = &self.inner;
        i.conn_gen.fetch_add(1, Ordering::SeqCst);
        i.login_gen.fetch_add(1, Ordering::SeqCst);
        let tx = lock(&i.tx).take();
        if let Some(tx) = tx {
            let _ = tx.try_send(Message::text(json!({"t": "leave"}).to_string()));
            let _ = tx.try_send(Message::Close(None));
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    // ----- réglages -----

    pub fn set_server(&self, url: &str, client_id: &str) -> Result<(), &'static str> {
        let (url, client_id) = (url.trim(), client_id.trim());
        if !valid_url(url) {
            return Err("adresse du serveur invalide (elle doit commencer par wss://)");
        }
        if !api::valid_snowflake(client_id) {
            return Err("identifiant d'application invalide (15 à 20 chiffres)");
        }
        let i = &self.inner;
        let (changed, app_changed) = {
            let mut s = lock(&i.settings);
            let changed = s.url != url || s.client_id != client_id;
            let app_changed = s.client_id != client_id;
            s.url = url.into();
            s.client_id = client_id.into();
            save_settings(&i.dir, &s);
            (changed, app_changed)
        };
        if changed {
            if app_changed && oauth::load(&i.store).is_some() {
                oauth::forget(&i.store); // un compte connecté à une autre application Discord ne vaut plus
                lock(&i.view).account = AccountStatus::Out;
            }
            lock(&i.view).settings = lock(&i.settings).clone();
            i.connect();
        }
        i.notify();
        Ok(())
    }

    // ----- compte -----

    pub fn login(&self) {
        self.inner.spawn(|i| async move { i.login().await });
    }

    pub fn cancel_login(&self) {
        let i = &self.inner;
        i.login_gen.fetch_add(1, Ordering::SeqCst);
        let mut v = lock(&i.view);
        if v.account == AccountStatus::LoggingIn {
            v.account = if oauth::load(&i.store).is_some() { AccountStatus::In(String::new()) } else { AccountStatus::Out };
        }
        drop(v);
        i.notify();
    }

    pub fn logout(&self) {
        let i = &self.inner;
        i.login_gen.fetch_add(1, Ordering::SeqCst);
        i.disconnect("");
        let cid = lock(&i.settings).client_id.clone();
        if let Some(t) = oauth::load(&i.store) {
            let ep = i.ep.clone();
            i.rt.spawn(async move { oauth::revoke(&ep, &cid, &t).await });
        }
        oauth::forget(&i.store);
        let mut v = lock(&i.view);
        v.account = AccountStatus::Out;
        v.guilds.clear();
        v.session = None;
        drop(v);
        i.notify();
    }

    // ----- serveur / session -----

    /// Actualisation demandée à la main : le jeton est joint pour que le serveur relise la liste de tes serveurs Discord
    /// (sans lui, il ne connaît que ceux que tu avais à la connexion).
    pub fn refresh(&self) {
        if lock(&self.inner.tx).is_none() {
            return self.inner.set_message(Some("Pas connecté au serveur du bot".into()));
        }
        lock(&self.inner.view).refreshing = true;
        self.inner.notify();
        self.inner.spawn(|i| async move {
            let client_id = lock(&i.settings).client_id.clone();
            let message = match oauth::fresh_access(&i.ep, &client_id, &i.store).await {
                Ok(token) => json!({"t": "refresh", "token": token.expose()}),
                Err(_) => json!({"t": "refresh"}),
            };
            i.send(message);
        });
    }

    /// Le bot rejoint le salon vocal où l'on se trouve dans ce serveur.
    pub fn start_session(&self, guild: &str) {
        let lang = if crate::i18n::get() == crate::i18n::Lang::En { "en" } else { "fr" };
        self.inner.send(json!({"t": "start", "guild": guild, "lang": lang}));
    }

    /// Arrête la lecture et fait quitter le salon au bot.
    pub fn leave(&self) {
        let i = &self.inner;
        i.reset_engine();
        i.send(json!({"t": "leave"}));
    }

    pub fn allow(&self, user: &str) {
        self.inner.send(json!({"t": "allow", "user": user}));
    }

    pub fn deny(&self, user: &str) {
        self.inner.send(json!({"t": "deny", "user": user}));
    }

    /// Hôte : passe la main à une personne du salon (son application doit être connectée).
    pub fn transfer_host(&self, user: &str) {
        self.inner.send(json!({"t": "transfer", "user": user}));
    }

    pub fn refresh_members(&self) {
        self.inner.send(json!({"t": "members"}));
    }

    /// Ami autorisé : rejoint la session d'un autre pour la suivre et la commander.
    pub fn join_session(&self, guild: &str) {
        self.inner.forget_library();
        self.inner.send(json!({"t": "join", "guild": guild}));
    }

    pub fn part_session(&self) {
        let i = &self.inner;
        i.send(json!({"t": "part"}));
        i.forget_library();
        let mut v = lock(&i.view);
        v.remote = None;
        if v.session.as_ref().is_some_and(|s| !s.mine) {
            v.session = None;
        }
        drop(v);
        i.notify();
    }

    /// Ami : commande envoyée à l'hôte (`pause`, `resume`, `toggle`, `next`, `prev`, `shuffle`, `repeat`, `stop`, `volume`).
    pub fn remote(&self, action: &str, value: Option<f32>) {
        self.inner.send(json!({"t": "ctl", "a": action, "v": value}));
    }

    // ----- lecture (hôte) -----

    pub fn play_playlist(&self, index: usize, start: usize) {
        let i = &self.inner;
        let tracks: Vec<Entry> = i.library.tracks(index).iter().map(|p| crate::audiolib::entry_from_path(p)).collect();
        i.play_queue(tracks, start);
    }

    pub fn play_files(&self, start: usize) {
        let i = &self.inner;
        let tracks: Vec<Entry> = i.library.tracks(i.library.files_index()).iter().map(|p| crate::audiolib::entry_from_path(p)).collect();
        i.play_queue(tracks, start);
    }

    pub fn pause(&self) {
        self.inner.pause_resume(true);
    }

    pub fn resume(&self) {
        self.inner.pause_resume(false);
    }

    pub fn next(&self) {
        self.inner.step(true);
    }

    pub fn previous(&self) {
        self.inner.step(false);
    }

    /// Arrête la lecture (le bot reste dans le salon).
    pub fn stop_playback(&self) {
        let i = &self.inner;
        i.reset_engine();
        i.send(json!({"t": "stop"}));
        i.publish_state();
    }

    pub fn set_volume(&self, v: f32) {
        self.inner.set_volume(v);
    }

    pub fn toggle_shuffle(&self) {
        self.inner.toggle_shuffle();
    }

    pub fn cycle_repeat(&self) {
        self.inner.cycle_repeat();
    }
}

/// Texte lisible pour un code d'erreur du serveur.
pub fn describe_error(code: &str, msg: &str) -> String {
    match code {
        "unauthorized" => "Discord a refusé ton compte : reconnecte-toi".into(),
        "id_unavailable" => "Discord ne répond pas au serveur du bot : réessaie dans un instant".into(),
        "no_bot" => "Le bot n'est pas sur ce serveur : invite-le d'abord".into(),
        "status_denied" => "Les paroles ne peuvent pas être mises en statut du salon : le bot n'a pas le droit « Définir le statut du salon vocal » sur ce serveur (réinvite-le avec « Inviter le bot »)".into(),
        "not_in_voice" => "Rejoins d'abord un salon vocal de ce serveur (le bot vient dans ton salon)".into(),
        "busy" => "Une session du bot est déjà ouverte sur ce serveur (ou tu en as déjà une ailleurs)".into(),
        "server_full" => "Le serveur du bot est plein pour le moment : réessaie plus tard".into(),
        "join_failed" => if msg.is_empty() { "Le bot n'a pas pu rejoindre le salon".into() } else { msg.to_string() },
        "play_failed" => if msg.is_empty() { "Le bot n'a pas pu lancer la piste".into() } else { msg.to_string() },
        "no_session" => "Aucune session du bot n'est ouverte".into(),
        "not_allowed" => "L'hôte ne t'a pas autorisé à contrôler le bot".into(),
        "too_big" => "Ce fichier est trop long pour être envoyé au bot".into(),
        "too_many" | "bad_upload" | "no_track" => "Envoi d'une piste refusé par le serveur".into(),
        "rate_limited" => "Trop de commandes à la suite : un instant".into(),
        "owner_away" => "L'hôte n'est plus connecté".into(),
        "no_app" => "Cette personne doit d'abord ouvrir Music Compagnon et se connecter avec Discord".into(),
        "replaced" => "Connecté depuis un autre appareil : cette connexion est fermée".into(),
        _ => "Réponse inattendue du serveur du bot".into(),
    }
}

/// Texte lisible pour la fin d'une session (`closed`).
pub fn describe_closed(reason: &str) -> Option<&'static str> {
    Some(match reason {
        "left" => return None,
        "owner_left" => "L'hôte a quitté : la session est terminée",
        "idle" => "Session arrêtée : plus de musique depuis longtemps",
        "empty" => "Session arrêtée : plus personne dans le salon vocal",
        "kicked" => "Le bot a été retiré du salon vocal",
        "expired" => "Session arrêtée : durée maximale atteinte",
        "denied" => "L'hôte ne t'autorise plus à contrôler le bot",
        "transferred" => "Tu as passé l'hôte à quelqu'un d'autre : tu peux toujours commander le bot",
        "server_stopping" => "Le serveur du bot redémarre : relance la session dans un instant",
        _ => "Session terminée",
    })
}

impl Inner {
    fn notify(&self) {
        let f = lock(&self.on_change).clone();
        if let Some(f) = f {
            f();
        }
    }

    fn spawn<F, Fut>(self: &Arc<Self>, f: F)
    where
        F: FnOnce(Arc<Inner>) -> Fut,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.rt.spawn(f(self.clone()));
    }

    fn set_message(&self, m: Option<String>) {
        lock(&self.view).message = m;
        self.notify();
    }

    fn send(&self, v: Value) {
        let tx = lock(&self.tx).clone();
        match tx {
            Some(tx) => {
                if tx.try_send(Message::text(v.to_string())).is_err() {
                    self.set_message(Some("Connexion au serveur du bot saturée : réessaie".into()));
                }
            }
            None => self.set_message(Some("Pas connecté au serveur du bot".into())),
        }
    }

    /// Lance (ou relance) la connexion au serveur si le compte est connecté.
    fn connect(self: &Arc<Self>) {
        let generation = self.conn_gen.fetch_add(1, Ordering::SeqCst) + 1;
        *lock(&self.tx) = None;
        if oauth::load(&self.store).is_none() {
            lock(&self.view).link = Link::Off;
            self.notify();
            return;
        }
        lock(&self.view).link = Link::Connecting;
        self.notify();
        self.spawn(move |i| async move { conn::run(i, generation).await });
    }

    /// Ferme la connexion et remet l'état à zéro.
    fn disconnect(&self, message: &str) {
        self.conn_gen.fetch_add(1, Ordering::SeqCst);
        if let Some(tx) = lock(&self.tx).take() {
            let _ = tx.try_send(Message::Close(None));
        }
        self.reset_engine();
        let mut v = lock(&self.view);
        v.link = Link::Off;
        v.session = None;
        v.members.clear();
        v.guilds.clear();
        v.remote = None;
        v.message = (!message.is_empty()).then(|| message.to_string());
        drop(v);
        self.notify();
    }

    // ----- compte -----

    async fn login(self: &Arc<Self>) {
        let cid = lock(&self.settings).client_id.clone();
        let generation = self.login_gen.fetch_add(1, Ordering::SeqCst) + 1;
        lock(&self.view).account = AccountStatus::LoggingIn;
        self.notify();
        let fail = |i: &Inner, msg: &str| {
            lock(&i.view).account = AccountStatus::Failed(msg.to_string());
            i.notify();
        };
        let listener = match tokio::net::TcpListener::bind(("127.0.0.1", crate::spotify_api::REDIRECT_PORT)).await {
            Ok(l) => l,
            Err(_) => return fail(self, "le port 47655 est déjà utilisé (une autre connexion en cours ?) : réessaie dans un instant"),
        };
        let verifier = crate::spotify_api::new_verifier();
        let state = crate::config::random_token(16);
        let url = oauth::authorize_url(&self.ep, &cid, &crate::spotify_api::pkce_challenge(&verifier), &state);
        if crate::spotify_api::open_url(&url, "https://discord.com/").is_err() {
            return fail(self, "impossible d'ouvrir le navigateur");
        }
        let code = match crate::spotify_api::wait_for_code_from(listener, &state, "Discord").await {
            Ok(c) => c,
            Err(e) => return fail(self, &e),
        };
        if self.login_gen.load(Ordering::SeqCst) != generation {
            return;
        }
        match oauth::exchange_code(&self.ep, &cid, &code, &verifier).await {
            Ok(t) => {
                if oauth::save(&self.store, &t).is_err() {
                    return fail(self, "impossible d'enregistrer la connexion sur cet ordinateur");
                }
                lock(&self.view).account = AccountStatus::In(String::new());
                self.notify();
                self.connect();
            }
            Err(e) => fail(self, &e),
        }
    }

    // ----- statut du salon -----

    /// Envoie au serveur la ligne de paroles à écrire sous le nom du salon (vide : effacer).
    fn update_status(&self) {
        if !self.server_status.load(Ordering::SeqCst) || !self.session_is_mine() || lock(&self.tx).is_none() {
            return;
        }
        let (mode, now) = (lock(&self.settings).status(), lock(&self.view).now.clone());
        let want = if mode == StatusMode::Off || now.state == PlayState::Stopped {
            String::new()
        } else {
            let lead = if now.state == PlayState::Playing { LYRICS_LEAD } else { 0.0 };
            let position = lock(&self.clock).position() + lead;
            let track = crate::voice::status::Track { title: &now.title, artist: &now.artist, duration: now.duration, position, paused: now.state == PlayState::Paused };
            if mode == StatusMode::Title { crate::voice::status::title_text(&track) } else { self.feed.text(&self.rt, &track) }
        };
        let Some(text) = lock(&self.pacer).next(&want, Instant::now()) else { return };
        self.send_quiet(json!({"t": "status", "text": text}));
    }

    fn spawn_status_watch(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        self.rt.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let Some(i) = weak.upgrade() else { return };
                i.update_status();
            }
        });
    }

    // ----- état publié aux amis -----

    fn publish_state(&self) {
        let (mine, st) = {
            let v = lock(&self.view);
            let mine = v.session.as_ref().is_some_and(|s| s.mine);
            let eng = lock(&self.eng);
            let (number, total) = eng.queue.as_ref().map_or((0, 0), |q| (q.number(), q.len()));
            (mine, json!({
                "t": "state", "title": v.now.title, "artist": v.now.artist, "number": number, "total": total,
                "playing": v.now.state == PlayState::Playing, "shuffle": v.shuffle,
                "repeat": match v.repeat { Repeat::Off => "off", Repeat::All => "all", Repeat::One => "one" }, "volume": v.volume,
            }))
        };
        if mine {
            self.send_quiet(st);
        }
    }

    /// Comme `send`, sans message d'erreur si la connexion est absente (l'état est republié à la reconnexion).
    fn send_quiet(&self, v: Value) {
        if let Some(tx) = lock(&self.tx).clone() {
            let _ = tx.try_send(Message::text(v.to_string()));
        }
    }

    // ----- moteur -----

    fn session_is_mine(&self) -> bool {
        lock(&self.view).session.as_ref().is_some_and(|s| s.mine)
    }

    /// Abandonne la file, les pistes préparées et tout travail en cours.
    fn reset_engine(&self) {
        {
            let mut e = lock(&self.eng);
            if let Some(c) = e.cancel.take() {
                c.store(true, Ordering::SeqCst);
            }
            e.generation += 1;
            e.queue = None;
            e.cur = None;
            e.next = None;
            e.failures = 0;
            e.paused = false;
            e.prefetching = false;
        }
        lock(&self.clock).stop();
        let mut v = lock(&self.view);
        v.now = NowPlaying::default();
        v.preparing = false;
        drop(v);
        self.notify();
    }

    fn play_queue(self: &Arc<Self>, tracks: Vec<Entry>, start: usize) {
        if !self.session_is_mine() {
            return self.set_message(Some("Lance d'abord le bot dans ton salon vocal".into()));
        }
        if tracks.is_empty() {
            return self.set_message(Some("Cette playlist est vide".into()));
        }
        let (shuffle, repeat) = {
            let s = lock(&self.settings);
            (s.shuffle, s.repeat)
        };
        // le travail en cours est annulé, puis les pistes précédemment envoyées sont retirées du serveur
        if let Some(c) = lock(&self.eng).cancel.take() {
            c.store(true, Ordering::SeqCst);
        }
        self.drop_slots();
        let generation = {
            let mut e = lock(&self.eng);
            if let Some(c) = e.cancel.take() {
                c.store(true, Ordering::SeqCst);
            }
            e.generation += 1;
            e.queue = Some(Queue::new(tracks, start, shuffle, repeat));
            e.cur = None;
            e.next = None;
            e.failures = 0;
            e.paused = false;
            e.prefetching = false;
            e.generation
        };
        self.set_message(None);
        self.spawn(move |i| async move { i.start_current(generation).await });
    }

    fn drop_slots(&self) {
        let ids: Vec<u32> = {
            let e = lock(&self.eng);
            e.cur.iter().chain(e.next.iter()).map(|s| s.id).collect()
        };
        for id in ids {
            self.send_quiet(json!({"t": "drop", "id": id}));
        }
    }

    /// Encode et envoie une piste au serveur, au fil de l'encodage. Avec `play_early`, la lecture est demandée dès que les premières
    /// secondes sont parties. Rend la référence de la piste et dit si la lecture est déjà lancée.
    async fn prepare(self: &Arc<Self>, entry: Entry, generation: u64, play_early: bool) -> Result<(Slot, bool), String> {
        let _one_at_a_time = self.upload.lock().await;
        let cancel = {
            let mut e = lock(&self.eng);
            if e.generation != generation {
                return Err("annulé".into());
            }
            e.cancel.get_or_insert_with(|| Arc::new(AtomicBool::new(false))).clone()
        };
        if cancel.load(Ordering::SeqCst) {
            return Err("annulé".into());
        }
        let tx = lock(&self.tx).clone().ok_or("pas connecté au serveur du bot")?;
        // titre, artiste et durée lus dans les balises du fichier (sinon « Artiste - Titre » dans son nom)
        let file = entry.path.clone();
        let entry = tokio::task::spawn_blocking(move || crate::audiolib::read_meta(&file)).await.unwrap_or(entry);
        let id = {
            let mut e = lock(&self.eng);
            e.next_id += 1;
            e.next_id
        };
        let (part_tx, mut parts) = mpsc::channel::<(Vec<u8>, Option<f64>)>(8);
        let (path, stop) = (entry.path.clone(), cancel.clone());
        let encoder = tokio::task::spawn_blocking(move || encode::encode_stream(&path, &stop, &mut |p, d| part_tx.blocking_send((p, d)).map_err(|_| "annulé".to_string())));
        let (done_tx, mut done_rx) = oneshot::channel();
        lock(&self.pending).insert(id, done_tx);
        let abort = |why: String| {
            lock(&self.pending).remove(&id);
            self.send_quiet(json!({"t": "drop", "id": id}));
            Err(why)
        };
        // le premier morceau est attendu avant d'annoncer la piste : un fichier illisible n'atteint pas le serveur
        let mut next = parts.recv().await;
        if next.is_none() {
            lock(&self.pending).remove(&id);
            return Err(encoder.await.map_err(|_| "encodage interrompu".to_string())?.err().unwrap_or_else(|| "fichier audio vide".into()));
        }
        if tx.send(Message::text(json!({"t": "track", "id": id, "stream": true}).to_string())).await.is_err() {
            return abort("connexion perdue".into());
        }
        let (mut sent, mut early) = (0usize, None::<Slot>);
        while let Some((part, announced)) = next {
            for piece in part.chunks(mc_bot::proto::MAX_CHUNK) {
                if cancel.load(Ordering::SeqCst) || self.eng_generation() != generation {
                    return abort("annulé".into());
                }
                if tx.send(Message::binary(piece.to_vec())).await.is_err() {
                    return abort("connexion perdue".into());
                }
                sent += piece.len();
            }
            // refus du serveur en cours de route (mémoire pleine, session fermée…)
            if let Ok(Err(e)) = done_rx.try_recv() {
                return abort(e);
            }
            if play_early && early.is_none() && sent >= EARLY_BYTES && self.eng_generation() == generation {
                let slot = Slot { id, entry: Entry { duration: announced.or(entry.duration), ..entry.clone() } };
                self.play_slot(slot.clone(), generation);
                early = Some(slot);
            }
            next = parts.recv().await;
        }
        let seconds = match encoder.await.map_err(|_| "encodage interrompu".to_string())? {
            Ok(s) => s,
            // une fin de fichier abîmée après le début de la lecture : ce qui est parti est joué
            Err(e) if early.is_some() && e != "annulé" => sent as f64 / 16_000.0,
            Err(e) => return abort(e),
        };
        if tx.send(Message::text(json!({"t": "track_end", "id": id}).to_string())).await.is_err() {
            return abort("connexion perdue".into());
        }
        match tokio::time::timeout(Duration::from_secs(60), done_rx).await {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(e))) => return abort(e),
            _ => return abort("le serveur n'a pas confirmé la piste à temps".into()),
        }
        if let Some(mut slot) = early {
            self.set_duration(id, seconds);
            slot.entry.duration = Some(seconds);
            return Ok((slot, true));
        }
        if self.eng_generation() != generation {
            return abort("annulé".into());
        }
        Ok((Slot { id, entry: Entry { duration: Some(seconds), ..entry } }, false))
    }

    /// Durée exacte, connue à la fin de l'envoi d'une piste déjà en lecture (celle du fichier, si proche, est gardée : les paroles
    /// ne sont pas recherchées une seconde fois).
    fn set_duration(&self, id: u32, seconds: f64) {
        let changed = {
            let mut e = lock(&self.eng);
            match e.cur.as_mut().filter(|c| c.id == id) {
                Some(c) if c.entry.duration.is_none_or(|d| (d - seconds).abs() > 2.0) => {
                    c.entry.duration = Some(seconds);
                    true
                }
                _ => false,
            }
        };
        if changed {
            lock(&self.view).now.duration = Some(seconds);
            self.notify();
        }
    }

    /// Le serveur vient de lancer la piste : la position repart de cet instant.
    fn on_started(&self, id: u32) {
        let playing = {
            let e = lock(&self.eng);
            e.cur.as_ref().is_some_and(|c| c.id == id) && !e.paused
        };
        if playing {
            lock(&self.clock).restart();
        }
    }

    fn eng_generation(&self) -> u64 {
        lock(&self.eng).generation
    }

    fn set_preparing(&self, on: bool) {
        lock(&self.view).preparing = on;
        self.notify();
    }

    /// Lance le titre en cours de la file (les fichiers illisibles sont sautés).
    async fn start_current(self: &Arc<Self>, generation: u64) {
        loop {
            let entry = {
                let e = lock(&self.eng);
                if e.generation != generation {
                    return;
                }
                match e.queue.as_ref().and_then(|q| q.current().cloned()) {
                    Some(en) => en,
                    None => return,
                }
            };
            let ready = {
                let mut e = lock(&self.eng);
                match e.next.take() {
                    Some(s) if s.entry.path == entry.path => Some(s),
                    other => {
                        e.next = other;
                        None
                    }
                }
            };
            let slot = match ready {
                Some(s) => s,
                None => {
                    self.set_preparing(true);
                    let before = lock(&self.eng).cur.as_ref().map(|c| c.id);
                    let r = self.prepare(entry.clone(), generation, true).await;
                    // un changement de titre entre-temps a sa propre préparation : son indicateur reste affiché
                    if self.eng_generation() == generation {
                        self.set_preparing(false);
                    }
                    match r {
                        Ok((_, true)) => return, // lecture déjà lancée pendant l'envoi
                        Ok((s, false)) => s,
                        Err(e) if e == "annulé" => return,
                        // l'envoi a échoué alors que le titre jouait déjà : la fin de ce qui est parti fera avancer la file
                        Err(e) if lock(&self.eng).cur.as_ref().map(|c| c.id) != before => return self.set_message(Some(e)),
                        Err(e) => {
                            let more = {
                                let mut g = lock(&self.eng);
                                if g.generation != generation {
                                    return;
                                }
                                g.failures += 1;
                                let limit = g.queue.as_ref().map_or(0, |q| q.len().min(5)) as u32;
                                let stop = g.failures >= limit || g.queue.as_mut().and_then(|q| q.next(true).map(|_| ())).is_none();
                                !stop
                            };
                            if !more {
                                // la session s'est déjà terminée (bot retiré, hôte parti…) : son message explique mieux la situation
                                let ended = lock(&self.view).session.is_none();
                                self.reset_engine();
                                if !ended {
                                    self.set_message(Some(format!("Lecture impossible : {e}")));
                                }
                                self.send_quiet(json!({"t": "stop"}));
                                self.publish_state();
                                return;
                            }
                            continue;
                        }
                    }
                }
            };
            if self.eng_generation() != generation {
                self.send_quiet(json!({"t": "drop", "id": slot.id}));
                return;
            }
            self.play_slot(slot, generation);
            return;
        }
    }

    /// Demande au serveur de jouer `slot` et met l'affichage à jour ; prépare ensuite la suite.
    fn play_slot(self: &Arc<Self>, slot: Slot, generation: u64) {
        let old = {
            let mut e = lock(&self.eng);
            e.failures = 0;
            e.paused = false;
            let old = e.cur.replace(slot.clone());
            old.filter(|o| o.id != slot.id)
        };
        self.send(json!({"t": "play", "id": slot.id}));
        if let Some(o) = old {
            self.send_quiet(json!({"t": "drop", "id": o.id}));
        }
        lock(&self.clock).restart();
        {
            let e = lock(&self.eng);
            let (number, total) = e.queue.as_ref().map_or((0, 0), |q| (q.number(), q.len()));
            let mut v = lock(&self.view);
            v.now = NowPlaying { state: PlayState::Playing, title: slot.entry.title.clone(), artist: slot.entry.artist.clone(), duration: slot.entry.duration, position: 0.0, number, total };
            v.message = None;
            v.preparing = false;
        }
        self.notify();
        self.publish_state();
        self.spawn_prefetch(generation);
    }

    /// Encode la piste suivante pendant que la courante joue.
    fn spawn_prefetch(self: &Arc<Self>, generation: u64) {
        let target = {
            let mut e = lock(&self.eng);
            if e.generation != generation || e.next.is_some() || e.prefetching {
                return;
            }
            let (Some(q), Some(cur)) = (e.queue.as_ref(), e.cur.as_ref()) else { return };
            let mut peek = q.clone();
            match peek.next(true).cloned() {
                Some(n) if n.path != cur.entry.path => {
                    e.prefetching = true;
                    n
                }
                _ => return, // répétition du titre, ou fin de file
            }
        };
        self.spawn(move |i| async move {
            let r = i.prepare(target, generation, false).await;
            let mut e = lock(&i.eng);
            if e.generation != generation {
                return;
            }
            e.prefetching = false;
            if let Ok((s, _)) = r {
                e.next = Some(s);
            }
        });
    }

    /// Le serveur annonce la fin du titre `id`.
    pub(crate) fn on_ended(self: &Arc<Self>, id: u32) {
        let (generation, replay) = {
            let mut e = lock(&self.eng);
            if e.cur.as_ref().map(|c| c.id) != Some(id) {
                return;
            }
            let Some(q) = e.queue.as_mut() else { return };
            match q.next(true).cloned() {
                None => (e.generation, None),
                Some(n) => {
                    let same = e.cur.as_ref().is_some_and(|c| c.entry.path == n.path);
                    (e.generation, Some(same))
                }
            }
        };
        match replay {
            None => {
                self.reset_engine();
                self.send_quiet(json!({"t": "stop"}));
                self.publish_state();
            }
            Some(true) => {
                // même titre (répétition) : la piste est déjà chez le serveur
                let slot = lock(&self.eng).cur.clone();
                if let Some(s) = slot {
                    self.play_slot(s, generation);
                }
            }
            Some(false) => {
                self.spawn(move |i| async move { i.start_current(generation).await });
            }
        }
    }

    fn pause_resume(self: &Arc<Self>, pause: bool) {
        let changed = {
            let mut e = lock(&self.eng);
            if e.cur.is_none() || e.paused == pause {
                false
            } else {
                e.paused = pause;
                true
            }
        };
        if !changed {
            return;
        }
        if pause {
            lock(&self.clock).pause();
        } else {
            lock(&self.clock).resume();
        }
        lock(&self.view).now.state = if pause { PlayState::Paused } else { PlayState::Playing };
        self.send(json!({"t": if pause { "pause" } else { "resume" }}));
        self.notify();
        self.publish_state();
    }

    /// Titre suivant (`forward`) ou précédent. `false` : il n'y en a pas.
    fn step(self: &Arc<Self>, forward: bool) -> bool {
        self.switch(|q| if forward { q.next(false).is_some() } else { q.previous().is_some() })
    }

    /// Change de titre dans la file avec `pick` et le lance.
    fn switch(self: &Arc<Self>, pick: impl FnOnce(&mut Queue) -> bool) -> bool {
        let (generation, old) = {
            let mut e = lock(&self.eng);
            if !e.queue.as_mut().is_some_and(pick) {
                return false;
            }
            e.generation += 1;
            if let Some(c) = e.cancel.take() {
                c.store(true, Ordering::SeqCst);
            }
            e.prefetching = false;
            e.paused = false;
            // l'ancien titre n'est plus suivi : sa fin ne doit pas faire avancer la file une seconde fois
            (e.generation, e.cur.take())
        };
        if let Some(o) = old {
            self.send_quiet(json!({"t": "drop", "id": o.id}));
        }
        self.spawn(move |i| async move { i.start_current(generation).await });
        true
    }

    fn set_status(&self, mode: StatusMode) {
        let s = {
            let mut s = lock(&self.settings);
            s.status_lyrics = mode != StatusMode::Off;
            s.status_title = mode == StatusMode::Title;
            s.clone()
        };
        save_settings(&self.dir, &s);
        lock(&self.view).settings = s;
        self.notify();
    }

    fn set_volume(self: &Arc<Self>, v: f32) {
        let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 };
        {
            let mut s = lock(&self.settings);
            s.volume = v;
            save_settings(&self.dir, &s);
        }
        lock(&self.view).volume = v;
        self.send_quiet(json!({"t": "volume", "v": v}));
        self.notify();
        self.publish_state();
    }

    fn toggle_shuffle(self: &Arc<Self>) {
        let on = {
            let mut s = lock(&self.settings);
            s.shuffle = !s.shuffle;
            save_settings(&self.dir, &s);
            s.shuffle
        };
        let generation = {
            let mut e = lock(&self.eng);
            if let Some(q) = e.queue.as_mut() {
                q.set_shuffle(on);
            }
            // la suite change : la piste préparée n'est plus la bonne
            let stale = e.next.take();
            e.prefetching = false;
            drop(e);
            if let Some(s) = stale {
                self.send_quiet(json!({"t": "drop", "id": s.id}));
            }
            self.eng_generation()
        };
        lock(&self.view).shuffle = on;
        self.notify();
        self.publish_state();
        self.spawn_prefetch(generation);
    }

    fn cycle_repeat(self: &Arc<Self>) {
        let next = lock(&self.settings).repeat.cycle();
        self.set_repeat(next);
    }

    fn set_repeat(self: &Arc<Self>, r: Repeat) {
        {
            let mut s = lock(&self.settings);
            s.repeat = r;
            save_settings(&self.dir, &s);
        }
        let (generation, stale) = {
            let mut e = lock(&self.eng);
            if let Some(q) = e.queue.as_mut() {
                q.set_repeat(r);
            }
            let stale = e.next.take();
            e.prefetching = false;
            (e.generation, stale)
        };
        if let Some(s) = stale {
            self.send_quiet(json!({"t": "drop", "id": s.id}));
        }
        lock(&self.view).repeat = r;
        self.notify();
        self.publish_state();
        self.spawn_prefetch(generation);
    }

    /// Commande d'un ami autorisé (déjà vérifiée par le serveur ; revérifiée ici).
    pub(crate) fn on_remote_ctl(self: &Arc<Self>, from_id: &str, from_name: &str, msg: &Value) {
        let allowed = lock(&self.view).session.as_ref().is_some_and(|s| s.mine && s.allowed.iter().any(|p| p.id == from_id));
        if !allowed {
            return;
        }
        let index = |k: &str| msg[k].as_u64().and_then(|x| usize::try_from(x).ok()).unwrap_or(0);
        let value = msg["v"].as_f64();
        let said = match msg["a"].as_str().unwrap_or("") {
            "jump" => {
                let n = index("i");
                if !self.switch(|q| q.jump(n).is_some()) {
                    return;
                }
                "a choisi un titre de la file"
            }
            a @ ("playlist" | "shuffled") => {
                let tracks: Vec<crate::voice::queue::Entry> = self.library.tracks(index("list")).iter().map(|p| crate::audiolib::entry_from_path(p)).collect();
                if tracks.is_empty() {
                    return;
                }
                let shuffle = a == "shuffled";
                if shuffle && !lock(&self.settings).shuffle {
                    self.toggle_shuffle();
                }
                let start = if shuffle { crate::local::random_start(tracks.len()) } else { index("i") };
                self.play_queue(tracks, start);
                "a lancé une playlist"
            }
            "pause" => {
                self.pause_resume(true);
                "a mis en pause"
            }
            "resume" => {
                self.pause_resume(false);
                "a repris la lecture"
            }
            "toggle" => {
                let paused = lock(&self.eng).paused;
                self.pause_resume(!paused);
                if paused { "a repris la lecture" } else { "a mis en pause" }
            }
            "next" => {
                self.step(true);
                "est passé au titre suivant"
            }
            "prev" => {
                self.step(false);
                "est revenu au titre précédent"
            }
            "shuffle" => {
                self.toggle_shuffle();
                "a changé l'aléatoire"
            }
            "repeat" => {
                self.cycle_repeat();
                "a changé la répétition"
            }
            "stop" => {
                self.reset_engine();
                self.send_quiet(json!({"t": "stop"}));
                self.publish_state();
                "a arrêté la lecture"
            }
            "volume" => {
                if let Some(v) = value {
                    self.set_volume(v as f32);
                }
                "a changé le volume"
            }
            _ => return,
        };
        self.set_message(Some(format!("{} {said}", mc_bot::proto::clean_text(from_name, 30))));
    }
}
