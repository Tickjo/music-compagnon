//! Bot vocal Discord : diffuse dans un salon vocal les fichiers audio locaux de l'utilisateur.
//!
//! Ce module ne lit JAMAIS Deezer, Spotify ni YouTube : leurs conditions d'utilisation interdisent de rediffuser leur contenu par
//! un bot. Seuls des fichiers audio présents sur l'ordinateur de l'utilisateur sont acceptés (voir `library`).
//!
//! Architecture : tout tourne dans l'application (aucun serveur à héberger, aucun jeton qui voyage). L'utilisateur crée sa propre
//! application Discord : son bot (jeton collé dans l'application, chiffré), et sa connexion OAuth2 (PKCE, sans secret) qui permet de
//! lister SES serveurs. Seuls les serveurs où il est membre ET où le bot est présent sont proposés.

pub mod api;
pub mod engine;
use crate::audiolib as library;
pub mod oauth;
pub mod queue;
pub mod secrets;
pub mod settings;
pub mod status;
#[cfg(test)]
pub(crate) mod testutil;

use api::{ApiError, Auth, Guild, VoiceChannel};
use engine::{Bot, BotEvent};
use queue::{Entry, Queue, Repeat};
use secrets::{Secret, SecretStore};
use serenity::all::{ChannelId, GuildId};
use serenity::async_trait;
use settings::VoiceSettings;
use songbird::events::{Event, EventContext, EventHandler, TrackEvent};
use songbird::tracks::{PlayMode, TrackHandle};
use songbird::{Call, CoreEvent};
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

const BOT_TOKEN: &str = "bot-token";

/// Gain réel appliqué au son pour une position de curseur (0 à 1). Les fichiers audio sont masterisés fort et Discord ne baisse pas
/// le niveau : à gain 1 (ou même 0,05) le bot est écrasant. Courbe quadratique plafonnée à 0,3 (environ −10 dB à 100 %, −22 dB à 50 %,
/// −34 dB à 25 %), pour que tout le curseur soit utile à volume d'écoute normal.
pub fn gain(slider: f32) -> f32 {
    let s = if slider.is_finite() { slider.clamp(0.0, 1.0) } else { 0.0 };
    0.3 * s * s
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum BotStatus {
    /// Aucun jeton enregistré.
    #[default]
    NoToken,
    /// Jeton enregistré, bot déconnecté volontairement.
    Off,
    Connecting,
    Ready(String),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum AccountStatus {
    #[default]
    Out,
    LoggingIn,
    In(String),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum ConnStatus {
    #[default]
    Idle,
    Joining,
    Connected,
    Reconnecting,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    pub state: PlayState,
    pub title: String,
    pub artist: String,
    pub duration: Option<f64>,
    pub position: f64,
    /// Numéro dans l'ordre de lecture et taille de la file.
    pub number: usize,
    pub total: usize,
}

pub use crate::audiolib::PlaylistInfo;

/// Tout ce que l'interface affiche (copie instantanée).
#[derive(Clone, Debug, Default)]
pub struct VoiceView {
    pub bot: BotStatus,
    pub account: AccountStatus,
    pub servers: Vec<Guild>,
    pub servers_loading: bool,
    pub channels: Vec<VoiceChannel>,
    pub channels_loading: bool,
    pub conn: ConnStatus,
    pub now: NowPlaying,
    pub playlists: Vec<PlaylistInfo>,
    /// Fichiers isolés choisis (nombre).
    pub single_files: usize,
    pub settings: VoiceSettings,
    /// Dernier message pour l'utilisateur (erreur ou information).
    pub message: Option<String>,
    pub shuffle: bool,
    pub repeat: Repeat,
}

/// Position de lecture : cumul du temps joué (pas d'interrogation du moteur audio).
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
struct Session {
    bot: Option<Arc<Bot>>,
    call: Option<Arc<tokio::sync::Mutex<Call>>>,
    queue: Option<Queue>,
    handle: Option<TrackHandle>,
    /// Génération du titre en cours : les événements d'un titre remplacé sont ignorés.
    generation: u64,
    /// Titres de suite impossibles à lire (fichier supprimé ou corrompu) : au-delà d'un seuil, on arrête au lieu de boucler.
    failures: u32,
    joined: Option<(GuildId, ChannelId)>,
    events_attached: bool,
    /// Utilisé pour quitter le salon après une période sans lecture.
    idle_since: Option<Instant>,
}

struct Inner {
    rt: Handle,
    dir: PathBuf,
    store: SecretStore,
    ep: api::Endpoints,
    view: Mutex<VoiceView>,
    settings: Mutex<VoiceSettings>,
    /// Pistes de chaque dossier (même ordre que `settings.folders`) et fichiers isolés.
    library: Arc<crate::audiolib::Library>,
    session: tokio::sync::Mutex<Session>,
    on_change: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    bot_gen: AtomicU64,
    login_gen: AtomicU64,
    clock: Mutex<Clock>,
    bot_id: Mutex<Option<String>>,
    /// Paroles du titre joué et rythme d'écriture du statut du salon.
    feed: status::Feed,
    pacer: Mutex<status::Pacer>,
}

#[derive(Clone)]
pub struct Voice {
    inner: Arc<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Voice {
    pub fn new(rt: Handle, dir: PathBuf, library: Arc<crate::audiolib::Library>) -> Voice {
        Self::with_endpoints(rt, dir, api::Endpoints::default(), library)
    }

    pub fn with_endpoints(rt: Handle, dir: PathBuf, ep: api::Endpoints, library: Arc<crate::audiolib::Library>) -> Voice {
        let mut settings = settings::load(&dir);
        // Anciennes versions : les dossiers étaient dans les réglages du bot ; ils passent dans la bibliothèque commune.
        if !settings.folders.is_empty() || !settings.files.is_empty() {
            library.migrate_from(&settings.folders, &settings.files);
            settings.folders.clear();
            settings.files.clear();
            let _ = settings::save(&dir, &settings);
        }
        let store = SecretStore::new(&dir);
        let inner = Arc::new(Inner {
            rt,
            dir,
            store,
            ep,
            view: Mutex::new(VoiceView::default()),
            settings: Mutex::new(settings),
            library,
            session: tokio::sync::Mutex::new(Session::default()),
            on_change: Mutex::new(None),
            bot_gen: AtomicU64::new(0),
            login_gen: AtomicU64::new(0),
            clock: Mutex::new(Clock::default()),
            bot_id: Mutex::new(None),
            feed: status::Feed::default(),
            pacer: Mutex::default(),
        });
        {
            let mut v = lock(&inner.view);
            v.bot = if inner.store.exists(BOT_TOKEN) { BotStatus::Off } else { BotStatus::NoToken };
            if oauth::load(&inner.store).is_some() {
                v.account = AccountStatus::In(String::new()); // nom connu après la première vérification
            }
        }
        inner.sync_settings_into_view();
        Voice { inner }
    }

    /// Recherche de paroles utilisée pour le statut du salon vocal.
    pub fn set_lyrics_fetcher(&self, f: crate::lyrics::Fetcher) {
        self.inner.feed.set_fetcher(f);
    }

    pub fn set_status_lyrics(&self, on: bool) {
        self.inner.update_settings(|s| s.status_lyrics = on);
    }

    /// Appelé à chaque changement d'état (pour rafraîchir l'écran).
    pub fn set_on_change(&self, f: Arc<dyn Fn() + Send + Sync>) {
        *lock(&self.inner.on_change) = Some(f);
    }

    /// Copie de l'état pour l'affichage (la position de lecture est calculée à l'instant).
    pub fn view(&self) -> VoiceView {
        let mut v = lock(&self.inner.view).clone();
        v.playlists = self.inner.library.playlists();
        v.single_files = self.inner.library.single_files();
        if v.now.state != PlayState::Stopped {
            let pos = lock(&self.inner.clock).position();
            v.now.position = v.now.duration.map_or(pos, |d| pos.min(d));
        }
        v
    }

    /// À appeler au démarrage de l'application : reconnecte le bot et le compte si l'utilisateur les avait activés.
    pub fn start(&self) {
        let i = &self.inner;
        i.rescan_library();
        i.spawn_idle_watch();
        i.spawn_status_watch();
        if lock(&i.settings).enabled && i.store.exists(BOT_TOKEN) {
            i.start_bot();
        }
        if oauth::load(&i.store).is_some() {
            i.spawn(|i| async move { i.verify_account().await });
        }
    }

    /// À appeler à la fermeture : quitte le salon et ferme la passerelle (4 s au plus).
    pub async fn shutdown(&self) {
        let i = self.inner.clone();
        i.bot_gen.fetch_add(1, Ordering::SeqCst);
        i.login_gen.fetch_add(1, Ordering::SeqCst);
        let _ = tokio::time::timeout(Duration::from_secs(4), i.disconnect_bot_now()).await;
    }

    // ----- réglages -----

    pub fn set_client_id(&self, id: &str) -> Result<(), &'static str> {
        let id = id.trim();
        if !id.is_empty() && !api::valid_snowflake(id) {
            return Err("l'identifiant d'application (« Client ID ») est un nombre de 17 à 20 chiffres");
        }
        self.inner.update_settings(|s| s.client_id = id.to_string());
        Ok(())
    }

    pub fn invite_url(&self) -> Option<String> {
        let id = lock(&self.inner.settings).client_id.clone();
        api::valid_snowflake(&id).then(|| api::invite_url(&self.inner.ep, &id))
    }

    /// Enregistre le jeton du bot (chiffré) après l'avoir vérifié auprès de Discord, puis connecte le bot.
    pub fn save_bot_token(&self, token: &str) {
        let token = token.trim().to_string();
        self.inner.spawn(move |i| async move {
            if !api::plausible_bot_token(&token) {
                return i.fail_bot("ce texte n'a pas la forme d'un jeton de bot (3 parties séparées par des points)");
            }
            i.set_bot(BotStatus::Connecting);
            match api::current_user(&i.ep, &Auth::Bot(Secret::new(token.clone()))).await {
                Ok((id, _)) => {
                    let wanted = lock(&i.settings).client_id.clone();
                    if !wanted.is_empty() && wanted != id {
                        return i.fail_bot("ce jeton n'est pas celui du bot de l'application indiquée (le « Client ID » ne correspond pas)");
                    }
                    if i.store.save(BOT_TOKEN, &token).is_err() {
                        return i.fail_bot("impossible d'enregistrer le jeton sur cet ordinateur");
                    }
                    i.update_settings(|s| {
                        s.enabled = true;
                        if s.client_id.is_empty() {
                            s.client_id = id.clone();
                        }
                    });
                    i.set_message(None);
                    i.start_bot();
                }
                Err(e) => i.fail_bot(&match e {
                    ApiError::Unauthorized => "Discord a refusé ce jeton : recolle-le (Portail développeur → Bot → Reset Token)".to_string(),
                    other => other.friendly(),
                }),
            }
        });
    }

    /// Déconnecte le bot et oublie son jeton.
    pub fn forget_bot_token(&self) {
        self.inner.spawn(|i| async move {
            i.bot_gen.fetch_add(1, Ordering::SeqCst);
            i.disconnect_bot_now().await;
            i.store.delete(BOT_TOKEN);
            i.update_settings(|s| s.enabled = false);
            i.set_bot(BotStatus::NoToken);
            lock(&i.view).servers.clear();
            lock(&i.view).channels.clear();
            i.notify();
        });
    }

    /// Connecte ou déconnecte le bot (le jeton reste enregistré).
    pub fn set_bot_enabled(&self, on: bool) {
        self.inner.spawn(move |i| async move {
            i.update_settings(|s| s.enabled = on);
            if on && i.store.exists(BOT_TOKEN) {
                i.start_bot();
            } else {
                i.bot_gen.fetch_add(1, Ordering::SeqCst);
                i.disconnect_bot_now().await;
                i.set_bot(if i.store.exists(BOT_TOKEN) { BotStatus::Off } else { BotStatus::NoToken });
            }
        });
    }

    // ----- compte Discord (OAuth2) -----

    pub fn login(&self) {
        self.inner.spawn(|i| async move { i.login().await });
    }

    pub fn cancel_login(&self) {
        self.inner.login_gen.fetch_add(1, Ordering::SeqCst);
        let mut v = lock(&self.inner.view);
        if v.account == AccountStatus::LoggingIn {
            v.account = AccountStatus::Out;
        }
        drop(v);
        self.inner.notify();
    }

    pub fn logout(&self) {
        self.inner.spawn(|i| async move {
            let cid = lock(&i.settings).client_id.clone();
            if let Some(t) = oauth::load(&i.store) {
                oauth::revoke(&i.ep, &cid, &t).await;
            }
            oauth::forget(&i.store);
            let mut v = lock(&i.view);
            v.account = AccountStatus::Out;
            v.servers.clear();
            v.channels.clear();
            drop(v);
            i.notify();
        });
    }

    // ----- serveurs et salons -----

    pub fn refresh_servers(&self) {
        self.inner.spawn(|i| async move { i.refresh_servers().await });
    }

    pub fn select_server(&self, guild_id: &str) {
        let g = guild_id.to_string();
        self.inner.spawn(move |i| async move {
            if !api::valid_snowflake(&g) || !lock(&i.view).servers.iter().any(|s| s.id == g) {
                return i.set_message(Some("serveur inconnu : actualise la liste".into()));
            }
            i.update_settings(|s| {
                if s.guild_id != g {
                    s.channel_id.clear();
                }
                s.guild_id = g.clone();
            });
            i.load_channels().await;
        });
    }

    pub fn select_channel(&self, channel_id: &str) {
        let c = channel_id.to_string();
        let i = &self.inner;
        let ok = lock(&i.view).channels.iter().find(|x| x.id == c).map(|x| x.usable);
        match ok {
            Some(true) => i.update_settings(|s| s.channel_id = c.clone()),
            Some(false) => i.set_message(Some("le bot n'a pas les permissions dans ce salon (voir, se connecter, parler)".into())),
            None => i.set_message(Some("salon inconnu : actualise la liste".into())),
        }
    }

    // ----- bibliothèque -----

    /// Ajoute un dossier (playlist) ou un fichier saisi ou déposé (bibliothèque commune avec « Fichier local »).
    pub fn add_path(&self, raw: &str) -> Result<(), String> {
        self.inner.library.add_path(raw)?;
        self.inner.notify();
        Ok(())
    }

    pub fn remove_folder(&self, index: usize) {
        self.inner.library.remove_folder(index);
        self.inner.notify();
    }

    pub fn clear_files(&self) {
        self.inner.library.clear_files();
        self.inner.notify();
    }

    pub fn rescan(&self) {
        self.inner.rescan_library();
    }

    // ----- lecture -----

    /// Lance la playlist `index` (un dossier) à partir de son titre `start`.
    pub fn play_playlist(&self, index: usize, start: usize) {
        let entries = {
            let tracks = self.inner.library.tracks(index);
            (!tracks.is_empty()).then(|| tracks.iter().map(|p| library::entry_from_path(p)).collect::<Vec<_>>())
        };
        match entries {
            Some(e) if !e.is_empty() => self.inner.spawn(move |i| async move { i.start_queue(e, start).await }),
            _ => self.inner.set_message(Some("cette playlist est vide ou introuvable".into())),
        }
    }

    /// Lance les fichiers isolés choisis.
    pub fn play_files(&self, start: usize) {
        let entries: Vec<Entry> = {
            let lib = &self.inner.library;
            lib.tracks(lib.files_index()).iter().map(|p| library::entry_from_path(p)).collect()
        };
        if entries.is_empty() {
            return self.inner.set_message(Some("aucun fichier isolé à lire".into()));
        }
        self.inner.spawn(move |i| async move { i.start_queue(entries, start).await });
    }

    pub fn pause(&self) {
        self.inner.spawn(|i| async move { i.pause_resume(true).await });
    }
    pub fn resume(&self) {
        self.inner.spawn(|i| async move { i.pause_resume(false).await });
    }
    pub fn next(&self) {
        self.inner.spawn(|i| async move { i.step(true).await });
    }
    pub fn previous(&self) {
        self.inner.spawn(|i| async move { i.step(false).await });
    }
    /// Arrête la lecture et quitte le salon vocal.
    pub fn stop(&self) {
        self.inner.spawn(|i| async move { i.stop(None).await });
    }

    pub fn set_volume(&self, v: f32) {
        let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 };
        self.inner.update_settings(|s| s.volume = v);
        self.inner.spawn(move |i| async move {
            if let Some(h) = &i.session.lock().await.handle {
                let _ = h.set_volume(gain(v));
            }
        });
    }

    pub fn toggle_shuffle(&self) {
        let on = !lock(&self.inner.settings).shuffle;
        self.inner.update_settings(|s| s.shuffle = on);
        self.inner.spawn(move |i| async move {
            if let Some(q) = &mut i.session.lock().await.queue {
                q.set_shuffle(on);
            }
            i.refresh_now_numbers().await;
        });
    }

    pub fn cycle_repeat(&self) {
        let r = lock(&self.inner.settings).repeat.cycle();
        self.inner.update_settings(|s| s.repeat = r);
        self.inner.spawn(move |i| async move {
            if let Some(q) = &mut i.session.lock().await.queue {
                q.set_repeat(r);
            }
        });
    }

    pub fn set_idle_minutes(&self, m: u32) {
        self.inner.update_settings(|s| s.idle_leave_minutes = m);
    }
}

impl Inner {
    fn spawn<F, Fut>(self: &Arc<Self>, f: F)
    where
        F: FnOnce(Arc<Inner>) -> Fut,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let fut = f(self.clone());
        self.rt.spawn(fut);
    }

    fn notify(&self) {
        let cb = lock(&self.on_change).clone();
        if let Some(cb) = cb {
            cb();
        }
    }

    fn set_message(&self, m: Option<String>) {
        lock(&self.view).message = m;
        self.notify();
    }

    fn set_bot(&self, s: BotStatus) {
        lock(&self.view).bot = s;
        self.notify();
    }

    fn fail_bot(&self, msg: &str) {
        let mut v = lock(&self.view);
        v.bot = if self.store.exists(BOT_TOKEN) { BotStatus::Failed(msg.to_string()) } else { BotStatus::NoToken };
        v.message = Some(msg.to_string());
        drop(v);
        self.notify();
    }

    fn set_conn(&self, c: ConnStatus) {
        lock(&self.view).conn = c;
        self.notify();
    }

    fn sync_settings_into_view(&self) {
        let s = lock(&self.settings).clone();
        let mut v = lock(&self.view);
        v.shuffle = s.shuffle;
        v.repeat = s.repeat;
        v.settings = s;
    }

    fn update_settings(&self, f: impl FnOnce(&mut VoiceSettings)) {
        {
            let mut s = lock(&self.settings);
            f(&mut s);
            *s = s.clone().sanitized();
            if let Err(e) = settings::save(&self.dir, &s) {
                tracing::warn!("réglages du bot vocal non enregistrés : {e}");
            }
        }
        self.sync_settings_into_view();
        self.notify();
    }

    fn rescan_library(self: &Arc<Self>) {
        self.spawn(|i| async move {
            let lib = i.library.clone();
            let _ = tokio::task::spawn_blocking(move || lib.rescan()).await;
            i.notify();
        });
    }

    // ----- bot -----

    fn start_bot(self: &Arc<Self>) {
        let generation = self.bot_gen.fetch_add(1, Ordering::SeqCst) + 1;
        self.spawn(move |i| async move {
            let mut delay = 5u64;
            loop {
                if i.bot_gen.load(Ordering::SeqCst) != generation {
                    return;
                }
                let Some(token) = i.store.load(BOT_TOKEN) else { return i.set_bot(BotStatus::NoToken) };
                i.set_bot(BotStatus::Connecting);
                let (tx, mut rx) = mpsc::unbounded_channel();
                match engine::start_bot(&token, tx).await {
                    Ok(bot) => {
                        if i.bot_gen.load(Ordering::SeqCst) != generation {
                            bot.shutdown(None).await;
                            return;
                        }
                        delay = 5;
                        *lock(&i.bot_id) = Some(bot.user_id.clone());
                        i.session.lock().await.bot = Some(Arc::new(bot));
                        tracing::info!("bot vocal connecté");
                        i.set_bot(BotStatus::Ready(String::new()));
                        i.refresh_bot_name().await;
                        i.refresh_servers().await;
                        let ev = rx.recv().await;
                        if i.bot_gen.load(Ordering::SeqCst) != generation {
                            return;
                        }
                        i.on_bot_lost().await;
                        match ev {
                            Some(BotEvent::Stopped { message, fatal }) => {
                                i.fail_bot(&message);
                                if fatal {
                                    return;
                                }
                            }
                            None => {}
                        }
                    }
                    Err((message, fatal)) => {
                        if i.bot_gen.load(Ordering::SeqCst) != generation {
                            return;
                        }
                        i.fail_bot(&message);
                        if fatal {
                            return;
                        }
                    }
                }
                tracing::warn!("bot vocal : nouvelle tentative dans {delay} s");
                tokio::time::sleep(Duration::from_secs(delay)).await;
                delay = (delay * 2).min(60);
            }
        });
    }

    async fn refresh_bot_name(self: &Arc<Self>) {
        let Some(token) = self.store.load(BOT_TOKEN) else { return };
        if let Ok((_, name)) = api::current_user(&self.ep, &Auth::Bot(token)).await {
            self.set_bot(BotStatus::Ready(name));
        }
    }

    /// La passerelle est tombée : plus de salon ni de lecture.
    async fn on_bot_lost(self: &Arc<Self>) {
        let mut s = self.session.lock().await;
        s.bot = None;
        s.call = None;
        s.handle = None;
        s.queue = None;
        s.joined = None;
        s.events_attached = false;
        s.generation += 1;
        drop(s);
        lock(&self.clock).stop();
        let mut v = lock(&self.view);
        v.now = NowPlaying::default();
        v.conn = ConnStatus::Idle;
        drop(v);
        self.notify();
    }

    async fn disconnect_bot_now(self: &Arc<Self>) {
        let (bot, joined) = {
            let mut s = self.session.lock().await;
            s.generation += 1;
            if let Some(h) = s.handle.take() {
                let _ = h.stop();
            }
            s.queue = None;
            s.call = None;
            s.events_attached = false;
            (s.bot.take(), s.joined.take())
        };
        if let Some(b) = bot {
            if let Some((_, c)) = joined {
                self.clear_status(c).await;
            }
            b.shutdown(joined.map(|(g, _)| g)).await;
        }
        lock(&self.clock).stop();
        let mut v = lock(&self.view);
        v.now = NowPlaying::default();
        v.conn = ConnStatus::Idle;
        drop(v);
        self.notify();
    }

    // ----- compte -----

    async fn login(self: &Arc<Self>) {
        let cid = lock(&self.settings).client_id.clone();
        if !api::valid_snowflake(&cid) {
            return self.fail_account("renseigne d'abord le « Client ID » de ton application Discord");
        }
        let generation = self.login_gen.fetch_add(1, Ordering::SeqCst) + 1;
        lock(&self.view).account = AccountStatus::LoggingIn;
        self.notify();
        let listener = match tokio::net::TcpListener::bind(("127.0.0.1", crate::spotify_api::REDIRECT_PORT)).await {
            Ok(l) => l,
            Err(_) => return self.fail_account("le port 47655 est déjà utilisé (une connexion Spotify en cours ?) : réessaie dans un instant"),
        };
        let verifier = crate::spotify_api::new_verifier();
        let state = crate::config::random_token(16);
        let url = oauth::authorize_url(&self.ep, &cid, &crate::spotify_api::pkce_challenge(&verifier), &state);
        if crate::spotify_api::open_url(&url, "https://discord.com/").is_err() {
            return self.fail_account("impossible d'ouvrir le navigateur");
        }
        let code = match crate::spotify_api::wait_for_code_from(listener, &state, "Discord").await {
            Ok(c) => c,
            Err(e) => return self.fail_account(&e),
        };
        if self.login_gen.load(Ordering::SeqCst) != generation {
            return; // annulée entre-temps
        }
        match oauth::exchange_code(&self.ep, &cid, &code, &verifier).await {
            Ok(t) => {
                if oauth::save(&self.store, &t).is_err() {
                    return self.fail_account("impossible d'enregistrer la connexion sur cet ordinateur");
                }
                self.verify_account().await;
                self.refresh_servers().await;
            }
            Err(e) => self.fail_account(&e),
        }
    }

    fn fail_account(&self, msg: &str) {
        let mut v = lock(&self.view);
        v.account = AccountStatus::Failed(msg.to_string());
        drop(v);
        self.notify();
    }

    /// Vérifie le jeton enregistré et retrouve le nom du compte.
    async fn verify_account(self: &Arc<Self>) {
        let cid = lock(&self.settings).client_id.clone();
        match oauth::fresh_access(&self.ep, &cid, &self.store).await {
            Ok(t) => match api::current_user(&self.ep, &Auth::Bearer(t)).await {
                Ok((_, name)) => {
                    lock(&self.view).account = AccountStatus::In(name);
                    self.notify();
                }
                Err(ApiError::Unauthorized) => {
                    oauth::forget(&self.store);
                    self.fail_account("connexion expirée : reconnecte-toi");
                }
                Err(e) => self.fail_account(&e.friendly()),
            },
            Err(e) => {
                if oauth::load(&self.store).is_none() {
                    lock(&self.view).account = AccountStatus::Out;
                    self.notify();
                }
                self.fail_account(&e);
            }
        }
    }

    // ----- serveurs / salons -----

    async fn bot_auth(&self) -> Option<Auth> {
        self.store.load(BOT_TOKEN).map(Auth::Bot)
    }

    async fn refresh_servers(self: &Arc<Self>) {
        let cid = lock(&self.settings).client_id.clone();
        let (Some(bot), true) = (self.bot_auth().await, oauth::load(&self.store).is_some()) else {
            return;
        };
        lock(&self.view).servers_loading = true;
        self.notify();
        let result = async {
            let user = oauth::fresh_access(&self.ep, &cid, &self.store).await?;
            let mine = api::user_guilds(&self.ep, &Auth::Bearer(user)).await.map_err(|e| e.friendly())?;
            let bots = api::bot_guilds(&self.ep, &bot).await.map_err(|e| e.friendly())?;
            Ok::<_, String>(api::mutual(&mine, &bots))
        }
        .await;
        match result {
            Ok(list) => {
                let gone = {
                    let mut v = lock(&self.view);
                    v.servers = list;
                    v.servers_loading = false;
                    let g = lock(&self.settings).guild_id.clone();
                    !g.is_empty() && !v.servers.iter().any(|s| s.id == g)
                };
                if gone {
                    self.update_settings(|s| {
                        s.guild_id.clear();
                        s.channel_id.clear();
                    });
                    lock(&self.view).channels.clear();
                }
                self.notify();
                self.load_channels().await;
            }
            Err(e) => {
                let mut v = lock(&self.view);
                v.servers_loading = false;
                v.message = Some(e);
                drop(v);
                self.notify();
            }
        }
    }

    async fn load_channels(self: &Arc<Self>) {
        let guild = lock(&self.settings).guild_id.clone();
        if guild.is_empty() {
            lock(&self.view).channels.clear();
            return self.notify();
        }
        let Some(bot) = self.bot_auth().await else { return };
        lock(&self.view).channels_loading = true;
        self.notify();
        let cached = lock(&self.bot_id).clone();
        let bot_id = match cached {
            Some(id) => Ok(id),
            None => api::current_user(&self.ep, &bot).await.map(|(id, _)| id),
        };
        let res = match bot_id {
            Ok(id) => {
                *lock(&self.bot_id) = Some(id.clone());
                api::voice_channels(&self.ep, &bot, &guild, &id).await
            }
            Err(e) => Err(e),
        };
        let mut v = lock(&self.view);
        v.channels_loading = false;
        match res {
            Ok(list) => {
                let chosen = lock(&self.settings).channel_id.clone();
                let keep = list.iter().any(|c| c.id == chosen && c.usable);
                v.channels = list;
                drop(v);
                if !keep && !chosen.is_empty() {
                    self.update_settings(|s| s.channel_id.clear());
                }
            }
            Err(e) => {
                v.channels.clear();
                v.message = Some(e.friendly());
            }
        }
        self.notify();
    }

    // ----- lecture -----

    async fn start_queue(self: &Arc<Self>, entries: Vec<Entry>, start: usize) {
        let s = lock(&self.settings).clone();
        let queue = Queue::new(entries, start, s.shuffle, s.repeat);
        let mut sess = self.session.lock().await;
        let Some(bot) = sess.bot.clone() else {
            return self.set_message(Some("le bot n'est pas connecté : ajoute son jeton et active-le".into()));
        };
        let (Ok(g), Ok(c)) = (s.guild_id.parse::<u64>(), s.channel_id.parse::<u64>()) else {
            return self.set_message(Some("choisis d'abord un serveur et un salon vocal".into()));
        };
        let target = (GuildId::new(g), ChannelId::new(c));
        // arrivée réelle dans le salon (pas une simple relance d'un titre alors que le bot y est déjà)
        let fresh = !(sess.joined == Some(target) && sess.call.is_some() && lock(&self.view).conn == ConnStatus::Connected);
        if let Err(e) = self.ensure_joined(&mut sess, &bot, target).await {
            self.set_conn(ConnStatus::Failed(e.clone()));
            return self.set_message(Some(e));
        }
        if fresh {
            self.spawn(move |i| async move { i.announce_join(target.1).await });
        }
        sess.queue = Some(queue);
        sess.failures = 0;
        sess.idle_since = None;
        self.play_current(&mut sess).await;
    }

    /// Écrit dans le chat du salon vocal que le bot l'a rejoint et qui l'a invité (le compte Discord connecté à l'appli, celui qui
    /// lance la musique). Sans effet sur la lecture : si Discord refuse (droit d'écrire absent), ce n'est qu'une remarque.
    async fn announce_join(self: &Arc<Self>, channel: ChannelId) {
        let Some(auth) = self.bot_auth().await else { return };
        let id = channel.get().to_string();
        let name = api::channel_name(&self.ep, &auth, &id).await.unwrap_or_default();
        let inviter = self.inviter_name().await;
        let text = api::join_notice(&name, inviter.as_deref());
        match api::post_message(&self.ep, &auth, &id, &text).await {
            Ok(()) => {}
            Err(ApiError::Forbidden) => {
                tracing::warn!("bot vocal : message d'arrivée refusé (pas le droit d'écrire dans le salon)");
                self.set_message(Some("le message d'arrivée n'a pas pu être envoyé : le bot n'a pas le droit d'écrire dans ce salon (réinvite-le avec « Inviter le bot »)".into()));
            }
            Err(e) => tracing::warn!("bot vocal : message d'arrivée non envoyé : {e}"),
        }
    }

    /// Pseudo du compte Discord connecté (connu après la première vérification ; sinon on le demande à Discord).
    async fn inviter_name(&self) -> Option<String> {
        let known = lock(&self.view).account.clone();
        if let AccountStatus::In(n) = known
            && !n.is_empty()
        {
            return Some(n);
        }
        let cid = lock(&self.settings).client_id.clone();
        let t = oauth::fresh_access(&self.ep, &cid, &self.store).await.ok()?;
        api::current_user(&self.ep, &Auth::Bearer(t)).await.ok().map(|(_, n)| n)
    }

    /// Rejoint le salon (ou change de salon) si nécessaire.
    async fn ensure_joined(self: &Arc<Self>, sess: &mut Session, bot: &Arc<Bot>, target: (GuildId, ChannelId)) -> Result<(), String> {
        if sess.joined == Some(target) && sess.call.is_some() && lock(&self.view).conn == ConnStatus::Connected {
            return Ok(());
        }
        self.set_conn(ConnStatus::Joining);
        if let Some((_, old)) = sess.joined
            && old != target.1
        {
            self.clear_status(old).await;
        }
        if sess.joined.is_some_and(|(g, _)| g != target.0) {
            if let Some((g, _)) = sess.joined {
                let _ = bot.sb.remove(g).await;
            }
            sess.call = None;
            sess.events_attached = false;
        }
        let joined = tokio::time::timeout(Duration::from_secs(25), bot.sb.join(target.0, target.1)).await;
        let call = match joined {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => {
                if e.should_leave_server() {
                    let _ = bot.sb.remove(target.0).await;
                }
                return Err(describe_join_error(&e));
            }
            Err(_) => {
                let _ = bot.sb.remove(target.0).await;
                return Err("Discord n'a pas répondu à temps : réessaie".into());
            }
        };
        if !sess.events_attached {
            let mut h = call.lock().await;
            let ev = VoiceEvents { inner: Arc::downgrade(self) };
            h.add_global_event(Event::Core(CoreEvent::DriverConnect), ev.clone_handler());
            h.add_global_event(Event::Core(CoreEvent::DriverReconnect), ev.clone_handler());
            h.add_global_event(Event::Core(CoreEvent::DriverDisconnect), ev.clone_handler());
            sess.events_attached = true;
        }
        sess.call = Some(call);
        sess.joined = Some(target);
        self.set_conn(ConnStatus::Connected);
        Ok(())
    }

    /// Lance le titre en cours de la file (en sautant les fichiers illisibles).
    async fn play_current(self: &Arc<Self>, sess: &mut Session) {
        loop {
            let Some(queue) = sess.queue.as_mut() else { return };
            let Some(entry) = queue.current().cloned() else { return self.finish(sess, "la file de lecture est vide") };
            if !library::is_playable_file(&entry.path) {
                sess.failures += 1;
                if sess.failures as usize >= queue.len().min(5) {
                    return self.finish(sess, "aucun fichier de la file n'est lisible (supprimés ou déplacés ?)");
                }
                if queue.next(true).is_none() {
                    return self.finish(sess, "fin de la file");
                }
                continue;
            }
            let path = entry.path.clone();
            let meta = tokio::task::spawn_blocking(move || library::read_meta(&path)).await.unwrap_or(entry);
            if let Some(q) = sess.queue.as_mut() {
                q.update_current(meta.clone());
            }
            let Some(call) = sess.call.clone() else { return };
            let input: songbird::input::Input = songbird::input::File::new(meta.path.clone()).into();
            let handle = call.lock().await.play_only_input(input);
            let vol = lock(&self.settings).volume;
            let _ = handle.set_volume(gain(vol));
            sess.generation += 1;
            let generation = sess.generation;
            let end = TrackEnd { inner: Arc::downgrade(self), generation };
            let _ = handle.add_event(Event::Track(TrackEvent::End), end.clone_handler());
            let _ = handle.add_event(Event::Track(TrackEvent::Error), end.clone_handler());
            sess.handle = Some(handle);
            lock(&self.clock).restart();
            let (number, total) = sess.queue.as_ref().map_or((0, 0), |q| (q.number(), q.len()));
            lock(&self.view).now = NowPlaying { state: PlayState::Playing, title: meta.title, artist: meta.artist, duration: meta.duration, position: 0.0, number, total };
            lock(&self.view).message = None;
            self.notify();
            return;
        }
    }

    /// La lecture est terminée (ou impossible) : on garde le bot dans le salon jusqu'au délai d'inactivité.
    fn finish(&self, sess: &mut Session, why: &str) {
        sess.handle = None;
        sess.queue = None;
        sess.idle_since = Some(Instant::now());
        lock(&self.clock).stop();
        let mut v = lock(&self.view);
        v.now = NowPlaying::default();
        v.message = Some(why.to_string());
        drop(v);
        self.notify();
    }

    async fn refresh_now_numbers(self: &Arc<Self>) {
        let s = self.session.lock().await;
        if let Some(q) = &s.queue {
            let (n, t) = (q.number(), q.len());
            let mut v = lock(&self.view);
            v.now.number = n;
            v.now.total = t;
        }
        drop(s);
        self.notify();
    }

    /// Fin (ou erreur) d'un titre : passe au suivant si l'événement concerne bien le titre en cours.
    async fn on_track_end(self: &Arc<Self>, generation: u64, errored: bool) {
        let mut sess = self.session.lock().await;
        if sess.generation != generation || sess.queue.is_none() {
            return;
        }
        let played = lock(&self.clock).position();
        if errored || played < 0.5 {
            sess.failures += 1;
        } else if played >= 3.0 {
            sess.failures = 0;
        }
        let limit = sess.queue.as_ref().map_or(1, |q| q.len().clamp(1, 5)) as u32;
        if sess.failures >= limit {
            return self.finish(&mut sess, "la lecture a échoué plusieurs fois de suite (fichiers corrompus ?)");
        }
        sess.generation += 1; // revendique l'événement : l'autre (Fin / Erreur) du même titre sera ignoré
        let next = sess.queue.as_mut().and_then(|q| q.next(true).map(|_| ()));
        if next.is_none() {
            return self.finish(&mut sess, "fin de la file");
        }
        self.play_current(&mut sess).await;
    }

    async fn pause_resume(self: &Arc<Self>, pause: bool) {
        let mut s = self.session.lock().await;
        let Some(h) = s.handle.clone() else { return };
        let state = lock(&self.view).now.state;
        if pause && state == PlayState::Playing {
            let _ = h.pause();
            lock(&self.clock).pause();
            lock(&self.view).now.state = PlayState::Paused;
            s.idle_since = Some(Instant::now());
        } else if !pause && state == PlayState::Paused {
            let _ = h.play();
            lock(&self.clock).resume();
            lock(&self.view).now.state = PlayState::Playing;
            s.idle_since = None;
        }
        drop(s);
        self.notify();
    }

    async fn step(self: &Arc<Self>, forward: bool) {
        let mut sess = self.session.lock().await;
        let Some(q) = sess.queue.as_mut() else { return };
        let moved = if forward { q.next(false).is_some() } else { q.previous().is_some() };
        if !moved {
            return self.finish(&mut sess, "fin de la file");
        }
        sess.failures = 0;
        sess.idle_since = None;
        self.play_current(&mut sess).await;
    }

    /// Arrête et quitte le salon ; `why` = information à montrer.
    /// Texte voulu pour le statut du salon (vide : rien).
    fn wanted_status(&self) -> String {
        let (enabled, now) = (lock(&self.settings).status_lyrics, lock(&self.view).now.clone());
        if !enabled || now.state == PlayState::Stopped {
            return String::new();
        }
        let position = lock(&self.clock).position();
        let track = status::Track { title: &now.title, artist: &now.artist, duration: now.duration, position, paused: now.state == PlayState::Paused };
        self.feed.text(&self.rt, &track)
    }

    fn spawn_status_watch(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        self.rt.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(400)).await;
                let Some(i) = weak.upgrade() else { return };
                i.update_status().await;
            }
        });
    }

    async fn update_status(self: &Arc<Self>) {
        let Some((_, channel)) = i_joined(self).await else { return };
        let want = self.wanted_status();
        let Some(text) = lock(&self.pacer).next(&want, std::time::Instant::now()) else { return };
        let Some(auth) = self.bot_auth().await else { return };
        match status::write(&self.ep, &auth, channel.get(), &text).await {
            Ok(()) => {}
            Err(ApiError::Forbidden) => {
                lock(&self.pacer).pause_for(Duration::from_secs(600), std::time::Instant::now());
                self.set_message(Some("les paroles ne peuvent pas être mises en statut du salon : le bot n'a pas le droit « Définir le statut du salon vocal » (réinvite-le avec « Inviter le bot »)".into()));
            }
            Err(e) => {
                lock(&self.pacer).pause_for(Duration::from_secs(15), std::time::Instant::now());
                tracing::warn!("bot vocal : statut du salon non écrit : {e}");
            }
        }
    }

    /// Efface le statut tant que le bot est encore dans le salon (ensuite Discord le lui refuserait).
    async fn clear_status(&self, channel: ChannelId) {
        let shown = lock(&self.pacer).shown();
        lock(&self.pacer).reset();
        if shown && let Some(auth) = self.bot_auth().await {
            let _ = tokio::time::timeout(Duration::from_secs(2), status::write(&self.ep, &auth, channel.get(), "")).await;
        }
    }

    async fn stop(self: &Arc<Self>, why: Option<&str>) {
        let (bot, joined) = {
            let mut s = self.session.lock().await;
            s.generation += 1;
            if let Some(h) = s.handle.take() {
                let _ = h.stop();
            }
            s.queue = None;
            s.call = None;
            s.events_attached = false;
            s.idle_since = None;
            (s.bot.clone(), s.joined.take())
        };
        if let (Some(b), Some((g, c))) = (bot, joined) {
            self.clear_status(c).await;
            let _ = b.sb.remove(g).await;
        }
        lock(&self.clock).stop();
        let mut v = lock(&self.view);
        v.now = NowPlaying::default();
        v.conn = ConnStatus::Idle;
        v.message = why.map(String::from);
        drop(v);
        self.notify();
    }

    fn spawn_idle_watch(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        self.rt.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(15)).await;
                let Some(i) = weak.upgrade() else { return };
                let minutes = lock(&i.settings).idle_leave_minutes as u64;
                let due = {
                    let s = i.session.lock().await;
                    s.joined.is_some() && s.idle_since.is_some_and(|t| t.elapsed() >= Duration::from_secs(minutes * 60))
                };
                if due {
                    i.stop(Some("le bot a quitté le salon après un moment sans lecture")).await;
                }
            }
        });
    }

    /// Déconnexion inattendue de la voix : on attend que le moteur se reconnecte, sinon on rejoint le salon de nous-mêmes.
    async fn recover_voice(self: &Arc<Self>) {
        for wait in [6u64, 10, 20] {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            if lock(&self.view).conn == ConnStatus::Connected {
                return;
            }
            let mut sess = self.session.lock().await;
            let (Some(bot), Some(target)) = (sess.bot.clone(), sess.joined) else { return };
            if let Err(e) = self.ensure_joined_force(&mut sess, &bot, target).await {
                tracing::warn!("reconnexion vocale impossible : {e}");
                continue;
            }
            if sess.queue.is_some() {
                self.play_current(&mut sess).await; // le titre en cours reprend depuis le début
            }
            return;
        }
        self.stop(Some("connexion vocale perdue : le bot a quitté le salon")).await;
    }

    async fn ensure_joined_force(self: &Arc<Self>, sess: &mut Session, bot: &Arc<Bot>, target: (GuildId, ChannelId)) -> Result<(), String> {
        let _ = bot.sb.remove(target.0).await;
        sess.call = None;
        sess.events_attached = false;
        lock(&self.view).conn = ConnStatus::Idle;
        self.ensure_joined(sess, bot, target).await
    }
}

/// Le salon où le bot se trouve.
async fn i_joined(i: &Inner) -> Option<(GuildId, ChannelId)> {
    i.session.lock().await.joined
}

/// Texte lisible pour une erreur de connexion vocale.
pub fn describe_join_error(e: &songbird::error::JoinError) -> String {
    use songbird::error::JoinError;
    match e {
        JoinError::TimedOut => "Discord n'a pas répondu : le bot est peut-être déjà dans un autre salon de ce serveur, réessaie".into(),
        JoinError::NoSender => "le bot n'est pas connecté à Discord".into(),
        JoinError::Dropped => "la connexion au salon a été annulée".into(),
        JoinError::NoCall => "le bot n'est dans aucun salon".into(),
        _ => "connexion au salon vocal impossible : vérifie les permissions du bot (voir, se connecter, parler)".into(),
    }
}

/// Événements de la connexion vocale (connectée, reconnectée, perdue).
#[derive(Clone)]
struct VoiceEvents {
    inner: Weak<Inner>,
}

impl VoiceEvents {
    fn clone_handler(&self) -> VoiceEvents {
        self.clone()
    }
}

#[async_trait]
impl EventHandler for VoiceEvents {
    async fn act(&self, ctx: &EventContext<'_>) -> Option<Event> {
        let i = self.inner.upgrade()?;
        match ctx {
            EventContext::DriverConnect(_) | EventContext::DriverReconnect(_) => i.set_conn(ConnStatus::Connected),
            EventContext::DriverDisconnect(d) => {
                use songbird::model::CloseCode;
                use songbird::events::context_data::DisconnectReason;
                match d.reason {
                    None | Some(DisconnectReason::Requested) => {} // départ voulu (arrêt, changement de salon)
                    Some(DisconnectReason::WsClosed(Some(CloseCode::Disconnected))) => {
                        // retiré du salon (ou salon supprimé) : on ne s'obstine pas
                        let i2 = i.clone();
                        i.rt.spawn(async move { i2.stop(Some("le bot a été retiré du salon (ou le salon a été supprimé)")).await });
                    }
                    Some(_) => {
                        i.set_conn(ConnStatus::Reconnecting);
                        let i2 = i.clone();
                        i.rt.spawn(async move { i2.recover_voice().await });
                    }
                }
            }
            _ => {}
        }
        None
    }
}

/// Fin ou erreur d'un titre.
#[derive(Clone)]
struct TrackEnd {
    inner: Weak<Inner>,
    generation: u64,
}

impl TrackEnd {
    fn clone_handler(&self) -> TrackEnd {
        self.clone()
    }
}

#[async_trait]
impl EventHandler for TrackEnd {
    async fn act(&self, ctx: &EventContext<'_>) -> Option<Event> {
        let errored = matches!(ctx, EventContext::Track(t) if t.first().is_some_and(|(s, _)| matches!(s.playing, PlayMode::Errored(_))));
        if let Some(i) = self.inner.upgrade() {
            let generation = self.generation;
            let i2 = i.clone();
            i.rt.spawn(async move { i2.on_track_end(generation, errored).await });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use crate::audiolib::tests::{tmp_dir, write_wav};
    use super::testutil::{mock, Route};
    use super::*;

    /// Faux jeton assemblé à l'exécution (un jeton complet en toutes lettres déclencherait la protection des secrets de GitHub).
    fn token() -> String {
        ["MTIzNDU2Nzg5MDEyMzQ1Njc4", "GabcdE", "abcdefghijklmnopqrstuvwxyz0123456789"].join(".")
    }

    fn voice(name: &str) -> (Voice, PathBuf) {
        let dir = tmp_dir(name);
        (Voice::new(Handle::current(), dir.clone(), crate::audiolib::Library::load(&dir)), dir)
    }

    async fn settle() {
        tokio::time::sleep(Duration::from_millis(400)).await;
    }

    #[test]
    fn the_volume_curve_is_gentle_monotonic_and_capped() {
        assert_eq!(gain(0.0), 0.0);
        assert!(gain(1.0) <= 0.3 + f32::EPSILON);
        assert!(gain(0.05) < 0.001, "5 % doit être presque inaudible : {}", gain(0.05));
        assert!(gain(0.5) < 0.1 && gain(0.5) > gain(0.25));
        let mut last = -1.0;
        for i in 0..=100 {
            let g = gain(i as f32 / 100.0);
            assert!(g >= last);
            last = g;
        }
        assert_eq!(gain(f32::NAN), 0.0);
        assert_eq!(gain(9.0), gain(1.0));
    }

    #[test]
    fn the_clock_counts_only_the_time_spent_playing() {
        let mut c = Clock::default();
        assert_eq!(c.position(), 0.0);
        c.restart();
        std::thread::sleep(Duration::from_millis(60));
        c.pause();
        let paused = c.position();
        assert!((0.05..1.0).contains(&paused));
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(c.position(), paused, "en pause, la position ne bouge plus");
        c.resume();
        std::thread::sleep(Duration::from_millis(40));
        assert!(c.position() > paused);
        c.stop();
        assert_eq!(c.position(), 0.0);
    }

    #[tokio::test]
    async fn songbird_really_decodes_a_wav_and_refuses_garbage() {
        use songbird::input::{codecs::{get_codec_registry, get_probe}, Input, File};
        let dir = tmp_dir("decode");
        let wav = dir.join("a.wav");
        write_wav(&wav, 1, None);
        let input: Input = File::new(wav).into();
        let playable = input.make_playable_async(get_codec_registry(), get_probe()).await;
        assert!(playable.is_ok(), "un WAV valide doit se décoder : {:?}", playable.err());
        let junk = dir.join("b.mp3");
        std::fs::write(&junk, b"ceci n'est pas de l'audio du tout, vraiment pas").unwrap();
        let bad: Input = File::new(junk).into();
        assert!(bad.make_playable_async(get_codec_registry(), get_probe()).await.is_err(), "un faux fichier doit être refusé sans planter");
    }

    #[tokio::test]
    async fn the_client_id_is_validated_and_saved_without_secrets() {
        let (v, dir) = voice("clientid");
        assert!(v.set_client_id("abc").is_err());
        assert!(v.set_client_id("12345678901234567").is_ok());
        assert_eq!(v.view().settings.client_id, "12345678901234567");
        assert!(v.invite_url().unwrap().contains("permissions=281474979859456"));
        let json = std::fs::read_to_string(dir.join("voice.json")).unwrap();
        assert!(json.contains("12345678901234567") && !json.to_lowercase().contains("token"));
        let again = Voice::new(Handle::current(), dir.clone(), crate::audiolib::Library::load(&dir));
        assert_eq!(again.view().settings.client_id, "12345678901234567", "le réglage survit au redémarrage");
    }

    #[tokio::test]
    async fn folders_and_files_are_validated_listed_and_removed() {
        let (v, dir) = voice("library");
        let music = dir.join("musique");
        std::fs::create_dir_all(&music).unwrap();
        assert!(v.add_path(music.to_str().unwrap()).is_err(), "dossier sans audio");
        write_wav(&music.join("un.wav"), 1, None);
        write_wav(&music.join("deux.wav"), 1, None);
        assert!(v.add_path("https://exemple.com/a.mp3").is_err());
        assert!(v.add_path("relatif/a.mp3").is_err());
        assert!(v.add_path(dir.join("absent").to_str().unwrap()).is_err());
        let txt = dir.join("notes.txt");
        std::fs::write(&txt, "x").unwrap();
        assert!(v.add_path(txt.to_str().unwrap()).is_err());
        v.add_path(music.to_str().unwrap()).unwrap();
        v.add_path(music.to_str().unwrap()).unwrap(); // pas de doublon
        v.add_path(music.join("un.wav").to_str().unwrap()).unwrap();
        settle().await;
        let view = v.view();
        assert_eq!(view.playlists.len(), 1);
        assert_eq!(view.playlists[0].tracks, 2);
        assert_eq!(view.single_files, 1);
        v.remove_folder(0);
        v.clear_files();
        settle().await;
        let view = v.view();
        assert!(view.playlists.is_empty() && view.single_files == 0);
    }

    #[tokio::test]
    async fn playing_without_a_bot_or_a_channel_explains_what_is_missing() {
        let (v, dir) = voice("nobot");
        let music = dir.join("m");
        std::fs::create_dir_all(&music).unwrap();
        write_wav(&music.join("a.wav"), 1, None);
        v.add_path(music.to_str().unwrap()).unwrap();
        settle().await;
        v.play_playlist(0, 0);
        settle().await;
        let m = v.view().message.unwrap();
        assert!(m.contains("bot n'est pas connecté"), "{m}");
        assert_eq!(v.view().now.state, PlayState::Stopped);
        v.play_playlist(7, 0); // playlist inexistante : pas de panique
        settle().await;
        assert!(v.view().message.unwrap().contains("vide ou introuvable"));
        v.play_files(0);
        v.pause();
        v.resume();
        v.next();
        v.previous();
        v.stop();
        settle().await;
        assert_eq!(v.view().conn, ConnStatus::Idle, "les commandes sans lecture sont sans effet");
    }

    #[tokio::test]
    async fn a_bad_bot_token_is_refused_and_a_good_one_is_never_written_in_clear() {
        let me = r#"{"id":"123456789012345678","username":"bot"}"#;
        let m = mock(vec![Route::get("/users/@me", 200, me)]).await;
        let dir = tmp_dir("token");
        let v = Voice::with_endpoints(Handle::current(), dir.clone(), api::Endpoints { api: m.base.clone(), authorize: format!("{}/authorize", m.base) }, crate::audiolib::Library::load(&dir));
        v.save_bot_token("pas un jeton");
        settle().await;
        assert!(matches!(v.view().bot, BotStatus::NoToken));
        assert!(v.view().message.unwrap().contains("forme d'un jeton"));
        assert!(m.requests().is_empty(), "un texte absurde n'est même pas envoyé à Discord");
        // jeton bien formé mais d'une autre application : refusé avant tout enregistrement
        v.set_client_id("999999999999999999").unwrap();
        v.save_bot_token(&token());
        settle().await;
        assert!(v.view().message.unwrap().contains("Client ID"));
        assert!(!dir.join("voice-bot-token.sec").exists(), "rien n'est enregistré quand la vérification échoue");
        // aucun fichier du dossier ne contient le jeton
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            if e.path().is_file() {
                let bytes = std::fs::read(e.path()).unwrap();
                assert!(!String::from_utf8_lossy(&bytes).contains("GabcdE"), "jeton en clair dans {:?}", e.path());
            }
        }
    }

    #[tokio::test]
    async fn the_bot_announces_its_arrival_with_the_channel_and_the_connected_account() {
        let ch = "222222222222222222";
        let m = mock(vec![
            Route::get(&format!("/channels/{ch}"), 200, &format!(r#"{{"id":"{ch}","name":"Salon musique"}}"#)),
            Route::post(&format!("/channels/{ch}/messages"), 200, "{}"),
        ])
        .await;
        let dir = tmp_dir("announce");
        let ep = api::Endpoints { api: m.base.clone(), authorize: format!("{}/authorize", m.base) };
        let v = Voice::with_endpoints(Handle::current(), dir.clone(), ep, crate::audiolib::Library::load(&dir));
        v.inner.store.save(BOT_TOKEN, &token()).unwrap();
        lock(&v.inner.view).account = AccountStatus::In("Tickjo".into());
        v.inner.announce_join(ChannelId::new(222222222222222222)).await;
        let posted = m.requests().into_iter().filter(|(r, _)| r.starts_with("POST")).count();
        assert_eq!(posted, 1);
        let body: serde_json::Value = serde_json::from_str(m.bodies().last().unwrap()).unwrap();
        assert_eq!(body["content"], "Music Compagnon a rejoint le vocal **Salon musique** et a été invité par **Tickjo**");
        assert_eq!(body["allowed_mentions"]["parse"], serde_json::json!([]));
    }

    #[tokio::test]
    async fn a_forbidden_arrival_message_never_blocks_anything_and_explains_itself() {
        let ch = "222222222222222222";
        let m = mock(vec![Route::get(&format!("/channels/{ch}"), 200, r#"{"name":"Salon"}"#), Route::post(&format!("/channels/{ch}/messages"), 403, "{}")]).await;
        let dir = tmp_dir("announce403");
        let ep = api::Endpoints { api: m.base.clone(), authorize: format!("{}/authorize", m.base) };
        let v = Voice::with_endpoints(Handle::current(), dir.clone(), ep, crate::audiolib::Library::load(&dir));
        v.inner.store.save(BOT_TOKEN, &token()).unwrap();
        v.inner.announce_join(ChannelId::new(222222222222222222)).await;
        assert!(v.view().message.unwrap().contains("pas le droit d'écrire"));
        // sans jeton de bot : rien n'est envoyé
        let (v2, _d) = voice("announce-none");
        v2.inner.announce_join(ChannelId::new(222222222222222222)).await;
        assert!(v2.view().message.is_none());
    }

    #[tokio::test]
    async fn the_channel_status_is_written_while_playing_and_cleared_before_leaving() {
        let ch = "222222222222222222";
        let m = mock(vec![Route::put(&format!("/channels/{ch}/voice-status"), 204, "")]).await;
        let dir = tmp_dir("status");
        let ep = api::Endpoints { api: m.base.clone(), authorize: format!("{}/authorize", m.base) };
        let v = Voice::with_endpoints(Handle::current(), dir.clone(), ep, crate::audiolib::Library::load(&dir));
        v.inner.store.save(BOT_TOKEN, &token()).unwrap();
        v.inner.session.lock().await.joined = Some((GuildId::new(111111111111111111), ChannelId::new(222222222222222222)));
        lock(&v.inner.view).now = NowPlaying { state: PlayState::Playing, title: "Titre".into(), artist: "Artiste".into(), ..Default::default() };
        v.inner.update_status().await;
        v.inner.update_status().await; // inchangé : une seule requête
        v.inner.clear_status(ChannelId::new(222222222222222222)).await;
        let bodies: Vec<serde_json::Value> = m.bodies().iter().map(|b| serde_json::from_str(b).unwrap()).collect();
        assert_eq!(bodies, [serde_json::json!({"status": "♫ Titre · Artiste"}), serde_json::json!({"status": ""})]);
        assert!(m.requests().iter().all(|(r, _)| r == &format!("PUT /channels/{ch}/voice-status")));
        // option coupée : rien n'est écrit
        v.set_status_lyrics(false);
        v.inner.update_status().await;
        assert_eq!(m.requests().len(), 2);
    }

    #[tokio::test]
    async fn the_view_never_contains_a_secret() {
        let (v, _dir) = voice("view");
        let dump = format!("{:?}", v.view());
        assert!(!dump.contains(&token()) && !dump.to_lowercase().contains("bearer"));
    }

    #[tokio::test]
    async fn choosing_an_unknown_server_or_channel_is_refused() {
        let (v, _dir) = voice("choose");
        v.select_server("111111111111111111");
        settle().await;
        assert!(v.view().message.unwrap().contains("serveur inconnu"));
        v.select_channel("222222222222222222");
        assert!(v.view().message.unwrap().contains("salon inconnu"));
        v.select_server("pas un nombre");
        settle().await;
        assert!(v.view().settings.guild_id.is_empty());
    }

    #[tokio::test]
    async fn volume_and_modes_are_clamped_saved_and_survive_a_restart() {
        let (v, dir) = voice("modes");
        v.set_volume(7.0);
        assert_eq!(v.view().settings.volume, 1.0);
        v.set_volume(f32::NAN);
        assert_eq!(v.view().settings.volume, 0.5);
        v.set_volume(0.25);
        v.toggle_shuffle();
        v.cycle_repeat();
        v.set_idle_minutes(0);
        settle().await;
        let again = Voice::new(Handle::current(), dir.clone(), crate::audiolib::Library::load(&dir)).view();
        assert_eq!(again.settings.volume, 0.25);
        assert!(again.shuffle);
        assert_ne!(again.repeat, Repeat::Off);
        assert!(again.settings.idle_leave_minutes >= 1, "au moins une minute avant de quitter");
    }
}
