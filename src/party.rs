//! « Écouter avec des amis » : client du serveur relais (`relay/`).
//!
//! Une session = un code d'invitation + des participants reliés au relais par WebSocket. L'hôte (celui qui a créé la session, ou son
//! successeur) publie ce qu'il écoute (titre, position, lecture / pause) ; les autres le suivent. Tout le monde publie aussi un résumé
//! de ce qu'il écoute (« présence »). Cette partie ne touche à aucune interface : elle lit l'état du `Hub` et lui envoie des commandes.
//!
//! Synchronisation, ce qui est (et n'est pas) possible : le titre n'est lancé automatiquement que lorsque l'hôte et l'ami sont sur
//! Deezer (identifiant de titre commun) ; la lecture / pause et la position se calent sur tout titre identique, quelle que soit la
//! plateforme. Entre plateformes différentes, l'ami voit le titre à lancer lui-même (aucune API ne permet de retrouver
//! fiablement un titre équivalent sans compte ni clé).

use crate::config::Platform;
use crate::state::Hub;
use futures_util::{SinkExt, StreamExt};
use mc_relay::proto::{self, Track};
use rand::{Rng, rngs::OsRng};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio_tungstenite::{connect_async, tungstenite::Message};

/// Relais public hébergé par le projet (Render, offre gratuite : voir `relay/DEPLOY.md`). Chacun peut en saisir un autre dans les
/// réglages ; `MC_RELAY_URL` le remplace (essais).
pub const DEFAULT_RELAY: &str = "wss://music-compagnon-relais.onrender.com";

/// Tentatives de reconnexion avant d'abandonner (≈ 2,5 minutes ; le serveur garde la place 45 s, au-delà on revient en simple invité).
const MAX_RECONNECTS: u32 = 12;
/// Délai d'une tentative de connexion au relais, et nombre de tentatives tant qu'il se réveille (≈ 10 × 13 s ≈ 2 min).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const WAKE_TRIES: u32 = 9;

/// Erreur typique d'un serveur qui démarre (réponse HTTP d'attente, connexion coupée en route) ; un refus de connexion ou une
/// adresse introuvable n'en font pas partie : là, personne n'écoute et l'erreur est immédiate.
fn is_waking(e: &tokio_tungstenite::tungstenite::Error) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, TimedOut, UnexpectedEof};
    use tokio_tungstenite::tungstenite::Error::{ConnectionClosed, Http, Io, Protocol};
    match e {
        Http(_) | ConnectionClosed | Protocol(_) => true,
        Io(io) => matches!(io.kind(), ConnectionReset | ConnectionAborted | BrokenPipe | UnexpectedEof | TimedOut),
        _ => false,
    }
}

// ---------- identité locale (jamais envoyée en clair aux autres) ----------

/// Ce qui survit entre deux lancements : jeton secret, pseudonyme, adresse du relais, plateforme choisie.
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Identity {
    /// Jeton secret (22 à 64 signes) : prouve qu'on est le même participant après une coupure. Gardé dans `party.json`, jamais affiché.
    pub token: String,
    pub name: String,
    pub relay: String,
    /// `deezer`, `spotify`, `youtube` ou `twitch`.
    pub platform: String,
}

fn identity_path(dir: &Path) -> PathBuf {
    dir.join("party.json")
}

fn new_token() -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    (0..32).map(|_| A[OsRng.gen_range(0..A.len())] as char).collect()
}

pub fn load_identity(dir: &Path) -> Identity {
    let mut id: Identity = std::fs::read_to_string(identity_path(dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if !proto::valid_token(&id.token) {
        id.token = new_token(); // enregistré au premier usage (voir `Party::start`), pas à chaque lancement de l'appli
    }
    if id.relay.is_empty() {
        id.relay = std::env::var("MC_RELAY_URL").unwrap_or_else(|_| DEFAULT_RELAY.to_string());
    }
    if !proto::valid_platform(&id.platform) {
        id.platform = "deezer".into();
    }
    id
}

pub fn save_identity(dir: &Path, id: &Identity) -> std::io::Result<()> {
    let tmp = identity_path(dir).with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(id).unwrap_or_default())?;
    std::fs::rename(tmp, identity_path(dir))
}

/// Adresse du relais acceptée : `wss://` (chiffré) partout ; `ws://` seulement vers cette machine ou un réseau local (essais).
pub fn valid_relay_url(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/');
    if url.len() > 200 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let (secure, rest) = if let Some(r) = url.strip_prefix("wss://") { (true, r) } else { (false, url.strip_prefix("ws://")?) };
    let authority = rest.split('/').next().unwrap_or("");
    let host = authority.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map_or(authority, |(h, _)| h);
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '[' | ']' | ':')) {
        return None;
    }
    let private = host == "localhost" || host == "[::1]" || host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback() || ip.is_private());
    (secure || private).then(|| url.to_string())
}

// ---------- état visible par l'interface ----------

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Off,
    Connecting,
    Connected,
    /// Connexion perdue : nouvelle tentative n.
    Reconnecting(u32),
    /// Arrêtée, avec le code d'erreur (voir `error_text`).
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Peer {
    pub id: u32,
    pub name: String,
    pub platform: String,
    pub host: bool,
    pub online: bool,
    pub now: Option<(Track, bool)>,
}

/// Qui contrôle la lecture de la session : l'hôte seul, ou tous les participants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Host,
    All,
}

impl Mode {
    pub fn id(self) -> &'static str {
        match self {
            Mode::Host => "host",
            Mode::All => "all",
        }
    }
    pub fn from_id(s: &str) -> Mode {
        if s == "all" { Mode::All } else { Mode::Host }
    }
}

/// Dernière synchronisation de la session (publiée par l'hôte, ou par n'importe qui en mode « tous »).
#[derive(Clone, Debug)]
pub struct Remote {
    pub track: Track,
    pub playing: bool,
    pub pos: f64,
    pub received: Instant,
}

impl Remote {
    /// Position estimée maintenant (la lecture a continué depuis la réception).
    pub fn pos_now(&self, now: Instant) -> f64 {
        let p = self.pos + if self.playing { now.saturating_duration_since(self.received).as_secs_f64() } else { 0.0 };
        if self.track.duration > 0.0 { p.min(self.track.duration) } else { p }
    }
}

/// Ce qui s'est passé dans la session (affiché dans « informations de la session »).
#[derive(Clone, Debug, PartialEq)]
pub enum Happening {
    Joined(String),
    Left(String),
    BackOnline(String),
    Dropped(String),
    NewHost(String),
}

#[derive(Clone, Debug)]
pub struct PartyView {
    pub status: Status,
    pub mode: Mode,
    pub code: Option<String>,
    pub you: u32,
    pub host: u32,
    pub peers: Vec<Peer>,
    pub max_members: usize,
    pub since: Option<Instant>,
    pub expires_at: Option<Instant>,
    pub follow: bool,
    pub remote: Option<Remote>,
    /// Titre que l'hôte écoute et que cet ami doit lancer lui-même (autre plateforme).
    pub manual: Option<Manual>,
    pub happenings: Vec<Happening>,
    pub identity: Identity,
}

impl PartyView {
    pub fn is_host(&self) -> bool {
        self.you != 0 && self.you == self.host
    }
    pub fn active(&self) -> bool {
        !matches!(self.status, Status::Off | Status::Failed(_))
    }
}

/// Texte lisible d'un code d'erreur du relais ou du client.
pub fn error_text(code: &str) -> &'static str {
    match code {
        "invalid_code" => "Ce code n'existe pas. Vérifie-le auprès de la personne qui t'invite.",
        "expired" => "Cette session a expiré. Demande un nouveau code.",
        "full" => "Cette session est complète.",
        "name_taken" => "Ce pseudonyme est déjà utilisé dans cette session : choisis-en un autre.",
        "rate_limited" => "Trop de tentatives. Patiente quelques minutes avant de réessayer.",
        "busy" => "Le serveur est saturé, réessaie dans un instant.",
        "kicked" => "L'hôte t'a retiré de la session.",
        "empty" => "La session est terminée.",
        "replaced" => "Tu t'es connecté depuis un autre appareil ou une autre fenêtre : cette connexion est fermée.",
        "bad_name" => "Pseudonyme invalide (2 à 24 caractères : lettres, chiffres, espaces, _ - . ').",
        "bad_platform" | "bad_message" => "Demande refusée par le serveur.",
        "no_relay" => "Renseigne d'abord l'adresse du serveur relais.",
        "unreachable" => "Impossible de joindre le serveur. Vérifie l'adresse et ta connexion.",
        "lost" => "Connexion perdue et impossible à rétablir.",
        _ => "Erreur inattendue.",
    }
}

// ---------- ce que l'on écoute ici ----------

/// Lecture locale, telle que vue par le `Hub`.
#[derive(Clone, Debug, PartialEq)]
pub struct Local {
    pub track: Track,
    pub playing: bool,
    pub pos: f64,
}

/// Identifiant Deezer d'un lien `https://www.deezer.com/track/123` (le seul identifiant de titre que l'on sait relancer).
/// Identifiant du titre dans l'adresse de la page, selon la plateforme (vide si introuvable ou mal formé).
pub fn track_id(provider: &str, url: &str) -> String {
    let id = match provider {
        "deezer" => deezer_id(url),
        "spotify" => url.split_once("open.spotify.com/track/").map(|(_, r)| r.chars().take_while(char::is_ascii_alphanumeric).collect()).unwrap_or_default(),
        "youtube" => youtube_id(url),
        _ => String::new(),
    };
    if proto::valid_track_id(provider, &id) { id } else { String::new() }
}

fn youtube_id(url: &str) -> String {
    let take = |r: &str| r.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect::<String>();
    if let Some((_, r)) = url.split_once("youtu.be/") {
        return take(r);
    }
    url.split_once('?').and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("v=")).map(take)).unwrap_or_default()
}

pub fn deezer_id(url: &str) -> String {
    url.split_once("deezer.com/track/").map(|(_, r)| r.chars().take_while(char::is_ascii_digit).take(15).collect()).unwrap_or_default()
}

/// Lecture locale d'un état du hub ; `None` si rien ne joue ou si la source n'est pas la plateforme choisie pour la session.
pub fn local_from_state(state: &Value, age_ms: u128, platform: &str) -> Option<Local> {
    let provider = Platform::of_state(state).id();
    if provider != platform {
        return None;
    }
    let s = |k: &str| state.get(k).and_then(Value::as_str).unwrap_or("");
    let playing = state.get("playing").and_then(Value::as_bool).unwrap_or(false);
    let mut pos = state.get("position").and_then(Value::as_f64).unwrap_or(0.0);
    if playing {
        pos += age_ms as f64 / 1000.0;
    }
    let id = track_id(provider, s("url"));
    let track = Track::from_json(&json!({
        "title": s("title"), "artist": s("artist"), "id": id, "provider": provider,
        "duration": state.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
    }))?;
    Some(Local { track, playing, pos: proto::clean_pos(&json!(pos)) })
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Est-ce le même titre ? Même identifiant sur la même plateforme, sinon même titre et même artiste.
pub fn same_track(a: &Track, b: &Track) -> bool {
    if !a.id.is_empty() && !b.id.is_empty() && a.provider == b.provider {
        return a.id == b.id;
    }
    let (ta, tb) = (norm(&a.title), norm(&b.title));
    !ta.is_empty() && ta == tb && (a.artist.is_empty() || b.artist.is_empty() || norm(&a.artist) == norm(&b.artist))
}

/// Délais entre deux interventions du suiveur (évite de se battre avec le lecteur).
#[derive(Default)]
pub struct FollowMemory {
    last_start: Option<(String, Instant)>,
    /// Identifiant de la vidéo/du titre que l'on suit déjà (lancé par nous, ou déjà calé sur la session) : peut être remplacé.
    owned: Option<String>,
    /// Jusqu'à quand les changements locaux sont attribués à nos propres commandes (et non à une action de l'utilisateur).
    quiet_until: Option<Instant>,
    last_seek: Option<Instant>,
    last_toggle: Option<Instant>,
    /// Dernier titre de la session vu ici (pour repérer un changement de titre).
    seen_session: Option<Track>,
    /// Titre que la session vient de quitter, et jusqu'à quand : tant que mon lecteur le joue encore (chargement du nouveau titre,
    /// parfois long), ce n'est PAS une action de ma part et il ne doit pas être republié (sinon l'ancien titre revient en boucle).
    leaving: Option<(Track, Instant)>,
}

/// Combien de temps après un changement de titre de la session l'ancien titre est ignoré s'il joue encore ici.
const LEAVING_FOR: Duration = Duration::from_secs(25);

impl FollowMemory {
    /// À appeler à chaque tour avec le titre de la session et celui joué ici.
    fn session_tick(&mut self, session: Option<&Track>, local: Option<&Track>, now: Instant) {
        if let Some(t) = session {
            if let Some(old) = self.seen_session.as_ref().filter(|o| !same_track(o, t)) {
                self.leaving = Some((old.clone(), now + LEAVING_FOR));
            }
            self.seen_session = Some(t.clone());
            if local.is_some_and(|l| same_track(l, t)) {
                self.leaving = None; // arrivé sur le nouveau titre
            }
        }
        if self.leaving.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.leaving = None;
        }
    }

    /// Mon lecteur joue-t-il encore le titre que la session vient de quitter ?
    fn is_leaving(&self, local: &Track) -> bool {
        self.leaving.as_ref().is_some_and(|(t, _)| same_track(t, local))
    }
}

/// Titre à lancer soi-même : son nom, et une adresse à ouvrir (page du titre, ou recherche sur sa plateforme) si on en connaît une.
#[derive(Debug, Clone, PartialEq)]
pub struct Manual {
    pub label: String,
    pub url: Option<String>,
}

/// Adresse à ouvrir pour lancer ce titre sur la plateforme choisie : sa page si c'est la même plateforme que l'hôte, sinon une
/// recherche « titre artiste ». Uniquement des adresses https des plateformes connues (voir [`open_link`]).
pub fn open_url(platform: &str, t: &Track, pos: f64) -> Option<String> {
    if !t.id.is_empty() && t.provider == platform {
        return match platform {
            "deezer" => Some(format!("https://www.deezer.com/track/{}", t.id)),
            "spotify" => Some(format!("https://open.spotify.com/track/{}", t.id)),
            "youtube" => Some(format!("https://www.youtube.com/watch?v={}&t={}s", t.id, pos.max(0.0) as u64)),
            _ => None,
        };
    }
    let q = pct_encode(&if t.artist.is_empty() { t.title.clone() } else { format!("{} {}", t.title, t.artist) });
    match platform {
        "deezer" => Some(format!("https://www.deezer.com/search/{q}")),
        "spotify" => Some(format!("https://open.spotify.com/search/{q}")),
        "youtube" => Some(format!("https://www.youtube.com/results?search_query={q}")),
        _ => None,
    }
}

fn pct_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Ouvre une adresse dans le navigateur par défaut, seulement si elle est en https sur une plateforme musicale connue.
pub fn open_link(url: &str) -> std::io::Result<()> {
    let host = url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or("");
    if !matches!(host, "www.deezer.com" | "open.spotify.com" | "www.youtube.com" | "music.youtube.com") || url.chars().any(|c| c.is_control() || c == ' ') {
        return Err(std::io::Error::other("adresse refusée"));
    }
    #[cfg(windows)]
    let prog = "explorer";
    #[cfg(target_os = "macos")]
    let prog = "open";
    #[cfg(not(any(windows, target_os = "macos")))]
    let prog = "xdg-open";
    std::process::Command::new(prog).arg(url).spawn().map(|_| ())
}

#[derive(Debug, PartialEq)]
pub enum Plan {
    Nothing,
    Commands(Vec<Value>),
    /// L'hôte écoute ce titre, que l'on ne peut pas lancer automatiquement.
    Manual(String),
}

const SEEK_DRIFT_S: f64 = 3.0;
const SEEK_EVERY: Duration = Duration::from_secs(6);
const START_EVERY: Duration = Duration::from_secs(10);
const TOGGLE_EVERY: Duration = Duration::from_secs(3);
/// Après une commande envoyée au lecteur, ses effets ne sont pas pris pour une action de l'utilisateur (mode « tous »).
const QUIET_AFTER_COMMANDS: Duration = Duration::from_secs(4);

/// Que faire ici pour suivre l'hôte ? (`can_start` : cet ami est sur la plateforme du titre et peut le lancer lui-même — Deezer ou
/// YouTube activés dans l'appli, ou Spotify relié à un compte —, sinon il doit le lancer à la main.)
pub fn follow_plan(local: Option<&Local>, remote: &Remote, mem: &mut FollowMemory, now: Instant, can_start: bool) -> Plan {
    let t = &remote.track;
    let label = if t.artist.is_empty() { t.title.clone() } else { format!("{} — {}", t.title, t.artist) };
    let Some(l) = local.filter(|l| same_track(&l.track, t)) else {
        // pas le bon titre : on ne démarre quoi que ce soit tant que l'hôte est en pause
        if !remote.playing {
            return Plan::Nothing;
        }
        if !t.id.is_empty() && can_start {
            // YouTube : on ne remplace pas la vidéo que tu regardes (sauf si c'est déjà celle de la session) ; l'accueil, lui, est
            // remplacé. À toi de cliquer sur « Ouvrir sur ma plateforme » pour la quitter.
            if t.provider == "youtube" && local.is_some_and(|l| mem.owned.as_deref() != Some(l.track.id.as_str())) {
                return Plan::Manual(label);
            }
            let recent = mem.last_start.as_ref().is_some_and(|(id, at)| *id == t.id && now.saturating_duration_since(*at) < START_EVERY);
            if recent {
                return Plan::Nothing;
            }
            mem.last_start = Some((t.id.clone(), now));
            mem.owned = Some(t.id.clone());
            let cmd = if t.provider == "deezer" {
                json!({"action": "playTrack", "trackId": t.id})
            } else {
                // YouTube : ouvre la vidéo à la bonne seconde ; Spotify : lance le titre par l'API du compte
                json!({"action": "openTrack", "provider": t.provider, "trackId": t.id, "seconds": (remote.pos_now(now) * 10.0).round() / 10.0})
            };
            return Plan::Commands(vec![cmd]);
        }
        return Plan::Manual(label);
    };
    mem.owned = Some(l.track.id.clone());
    let mut cmds = vec![];
    if l.playing != remote.playing && mem.last_toggle.is_none_or(|at| now.saturating_duration_since(at) >= TOGGLE_EVERY) {
        mem.last_toggle = Some(now);
        cmds.push(json!({"action": if remote.playing { "play" } else { "pause" }}));
    }
    let target = remote.pos_now(now);
    if (l.pos - target).abs() > SEEK_DRIFT_S && mem.last_seek.is_none_or(|at| now.saturating_duration_since(at) >= SEEK_EVERY) {
        mem.last_seek = Some(now);
        cmds.push(json!({"action": "seek", "seconds": (target * 10.0).round() / 10.0}));
    }
    if cmds.is_empty() { Plan::Nothing } else { Plan::Commands(cmds) }
}

/// L'hôte doit-il publier une nouvelle synchro ? (changement de titre ou d'état, saut de position, ou signe de vie périodique)
pub fn host_should_sync(last: Option<(&Local, Instant)>, now_local: &Local, now: Instant) -> bool {
    let Some((prev, at)) = last else { return true };
    let elapsed = now.saturating_duration_since(at).as_secs_f64();
    let expected = prev.pos + if prev.playing { elapsed } else { 0.0 };
    !same_track(&prev.track, &now_local.track) || prev.playing != now_local.playing || (now_local.pos - expected).abs() > 2.5 || elapsed >= 5.0
}

/// Mode « tous contrôlent » : cette lecture locale est-elle une ACTION de l'utilisateur à publier aux autres ? Oui si elle vient de
/// changer (titre, lecture/pause, saut de position) hors de nos propres commandes ET si elle s'écarte de la session. Sinon on suit :
/// c'est ce qui évite que deux lecteurs se renvoient indéfiniment leurs corrections.
pub fn should_publish_as_member(prev: Option<(&Local, Instant)>, l: &Local, session: Option<&Remote>, quiet_until: Option<Instant>, now: Instant) -> bool {
    if quiet_until.is_some_and(|q| now < q) {
        return false;
    }
    let Some(s) = session else { return true }; // rien n'a encore été publié : la première lecture lance la session
    let Some((p, at)) = prev else { return false }; // première observation : on suit d'abord
    let expected = p.pos + if p.playing { now.saturating_duration_since(at).as_secs_f64() } else { 0.0 };
    let changed = !same_track(&p.track, &l.track) || p.playing != l.playing || (l.pos - expected).abs() > 2.5;
    changed && (!same_track(&s.track, &l.track) || s.playing != l.playing || (l.pos - s.pos_now(now)).abs() > 2.5)
}

// ---------- le client ----------

struct Inner {
    identity: Identity,
    status: Status,
    code: Option<String>,
    you: u32,
    host: u32,
    peers: Vec<Peer>,
    max_members: usize,
    since: Option<Instant>,
    expires_at: Option<Instant>,
    follow: bool,
    mode: Mode,
    remote: Option<Remote>,
    manual: Option<Manual>,
    happenings: VecDeque<Happening>,
    stop: Option<watch::Sender<bool>>,
    run: u64,
    on_change: Option<Arc<dyn Fn() + Send + Sync>>,
}

pub struct Party {
    hub: Arc<Hub>,
    dir: PathBuf,
    rt: Handle,
    inner: Mutex<Inner>,
    /// Canal vers la connexion en cours (l'interface y dépose « exclure »).
    out: Mutex<Option<tokio::sync::mpsc::UnboundedSender<Value>>>,
}

#[derive(Clone)]
enum Goal {
    Create(Mode),
    Join(String),
}

fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Party {
    pub fn new(hub: Arc<Hub>, rt: Handle, dir: PathBuf) -> Arc<Party> {
        let identity = load_identity(&dir);
        Arc::new(Party {
            hub,
            dir,
            rt,
            out: Mutex::new(None),
            inner: Mutex::new(Inner {
                identity,
                status: Status::Off,
                code: None,
                you: 0,
                host: 0,
                peers: vec![],
                max_members: 8,
                since: None,
                expires_at: None,
                follow: true,
                mode: Mode::Host,
                remote: None,
                manual: None,
                happenings: VecDeque::new(),
                stop: None,
                run: 0,
                on_change: None,
            }),
        })
    }

    pub fn set_on_change(&self, f: Arc<dyn Fn() + Send + Sync>) {
        lock(&self.inner).on_change = Some(f);
    }

    /// Résumé de la session pour le menu de l'extension du navigateur (jamais de secret : ni identifiant, ni adresse).
    fn info_message(v: &PartyView) -> String {
        let status = match &v.status {
            Status::Off => "off",
            Status::Connecting => "connecting",
            Status::Connected => "connected",
            Status::Reconnecting(_) => "reconnecting",
            Status::Failed(_) => "failed",
        };
        let label = |t: &Track| if t.artist.is_empty() { t.title.clone() } else { format!("{} — {}", t.artist, t.title) };
        let members: Vec<Value> = v
            .peers
            .iter()
            .map(|p| {
                json!({ "name": p.name, "platform": p.platform, "host": p.host, "online": p.online, "you": p.id == v.you,
                        "track": p.now.as_ref().map(|(t, playing)| json!({ "label": label(t), "playing": playing })) })
            })
            .collect();
        json!({
            "type": "party", "active": v.active(), "status": status,
            "mode": v.mode.id(), "code": v.code, "host": v.is_host(), "count": v.peers.iter().filter(|p| p.online).count(),
            "max": v.max_members, "members": members, "follow": v.follow,
            "session": v.remote.as_ref().map(|r| json!({ "label": label(&r.track), "playing": r.playing })),
        })
        .to_string()
    }

    fn changed(&self) {
        self.hub.set_party_info(Self::info_message(&self.view()));
        let f = lock(&self.inner).on_change.clone();
        if let Some(f) = f {
            f();
        }
    }

    pub fn view(&self) -> PartyView {
        let g = lock(&self.inner);
        PartyView {
            status: g.status.clone(),
            mode: g.mode,
            code: g.code.clone(),
            you: g.you,
            host: g.host,
            peers: g.peers.clone(),
            max_members: g.max_members,
            since: g.since,
            expires_at: g.expires_at,
            follow: g.follow,
            remote: g.remote.clone(),
            manual: g.manual.clone(),
            happenings: g.happenings.iter().cloned().collect(),
            identity: g.identity.clone(),
        }
    }

    pub fn identity(&self) -> Identity {
        lock(&self.inner).identity.clone()
    }

    fn update_identity(&self, f: impl FnOnce(&mut Identity)) {
        let mut g = lock(&self.inner);
        f(&mut g.identity);
        let _ = save_identity(&self.dir, &g.identity);
    }

    /// Premier lancement : pas encore de pseudonyme.
    pub fn needs_name(&self) -> bool {
        lock(&self.inner).identity.name.is_empty()
    }

    pub fn set_name(&self, name: &str) -> Result<(), &'static str> {
        let n = proto::clean_name(name).ok_or("bad_name")?;
        self.update_identity(|i| i.name = n);
        Ok(())
    }

    pub fn set_relay(&self, url: &str) -> Result<(), &'static str> {
        let u = if url.trim().is_empty() { String::new() } else { valid_relay_url(url).ok_or("no_relay")? };
        self.update_identity(|i| i.relay = u);
        Ok(())
    }

    pub fn set_platform(&self, p: Platform) {
        self.update_identity(|i| i.platform = p.id().to_string());
        // en session : le relais prévient les autres, et la lecture suivie change de plateforme sans recréer de salon
        self.outgoing(json!({"t": "platform", "platform": p.id()}));
        self.changed();
    }

    pub fn set_follow(&self, on: bool) {
        lock(&self.inner).follow = on;
        self.changed();
    }

    pub fn create(self: &Arc<Self>) {
        self.create_with(Mode::Host);
    }

    /// Crée une session ; en mode « tous », chaque participant peut piloter la lecture de tout le monde.
    pub fn create_with(self: &Arc<Self>, mode: Mode) {
        self.start(Goal::Create(mode));
    }

    /// Hôte : change qui contrôle la lecture (le relais refuse les autres).
    pub fn set_mode(&self, mode: Mode) {
        self.outgoing(json!({"t": "mode", "mode": mode.id()}));
    }

    /// Rejoint avec un code saisi (espaces, tirets et casse libres).
    pub fn join(self: &Arc<Self>, code: &str) {
        match proto::normalize_code(code) {
            Some(c) => self.start(Goal::Join(c)),
            None => self.fail("invalid_code"),
        }
    }

    fn fail(&self, code: &str) {
        {
            let mut g = lock(&self.inner);
            g.status = Status::Failed(code.to_string());
            g.code = None;
        }
        self.changed();
    }

    fn start(self: &Arc<Self>, goal: Goal) {
        self.leave();
        self.update_identity(|_| {}); // enregistre le jeton tiré au premier lancement
        let id = self.identity();
        if id.name.is_empty() {
            return self.fail("bad_name");
        }
        let Some(url) = valid_relay_url(&id.relay) else { return self.fail("no_relay") };
        let (stop_tx, stop_rx) = watch::channel(false);
        let run = {
            let mut g = lock(&self.inner);
            g.run += 1;
            g.status = Status::Connecting;
            g.mode = if let Goal::Create(m) = &goal { *m } else { Mode::Host };
            g.code = None;
            g.you = 0;
            g.host = 0;
            g.peers.clear();
            g.remote = None;
            g.manual = None;
            g.happenings.clear();
            g.since = None;
            g.expires_at = None;
            g.stop = Some(stop_tx);
            g.run
        };
        self.changed();
        let me = self.clone();
        self.rt.spawn(async move { me.run(run, url, id, goal, stop_rx).await });
    }

    /// Quitte la session (prévient le relais, qui prévient les autres).
    pub fn leave(&self) {
        let stop = {
            let mut g = lock(&self.inner);
            let s = g.stop.take();
            if matches!(g.status, Status::Connecting | Status::Connected | Status::Reconnecting(_)) {
                g.status = Status::Off;
            }
            g.code = None;
            g.you = 0;
            g.peers.clear();
            g.remote = None;
            g.manual = None;
            s
        };
        if let Some(s) = stop {
            let _ = s.send(true);
        }
        self.changed();
    }

    /// Exclut un participant (hôte seulement ; le relais vérifie).
    /// Hôte : passe le rôle d'hôte à un participant présent (le relais vérifie).
    pub fn transfer_host(&self, id: u32) {
        self.outgoing(json!({"t": "transfer", "id": id}));
    }

    pub fn kick(&self, id: u32) {
        self.outgoing(json!({"t": "kick", "id": id}));
    }

    fn outgoing(&self, v: Value) {
        if let Some(tx) = self.out.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(v);
        }
    }

    fn current(&self, run: u64) -> bool {
        lock(&self.inner).run == run
    }

    async fn run(self: Arc<Self>, run: u64, url: String, id: Identity, goal: Goal, mut stop: watch::Receiver<bool>) {
        let mut code = match &goal {
            Goal::Join(c) => Some(c.clone()),
            Goal::Create(_) => None,
        };
        let create_mode = if let Goal::Create(m) = &goal { *m } else { Mode::Host };
        let mut attempt = 0u32;
        let mut wakes = 0u32;
        loop {
            if *stop.borrow() || !self.current(run) {
                return;
            }
            if attempt > 0 {
                {
                    let mut g = lock(&self.inner);
                    g.status = if attempt > MAX_RECONNECTS { Status::Failed("lost".into()) } else { Status::Reconnecting(attempt) };
                }
                self.changed();
                if attempt > MAX_RECONNECTS {
                    return;
                }
                let wait = Duration::from_secs((1u64 << attempt.min(4)).min(15));
                tokio::select! { _ = tokio::time::sleep(wait) => {}, _ = stop.changed() => return }
            }
            let ws = match tokio::time::timeout(CONNECT_TIMEOUT, connect_async(url.as_str())).await {
                Ok(Ok((ws, _))) => ws,
                failure => {
                    // Un hébergeur gratuit endort le relais après quelques minutes sans activité et met jusqu'à ~1 min à le
                    // réveiller : il répond alors par une erreur HTTP ou ne répond pas. On patiente (statut « Connexion… »)
                    // au lieu d'abandonner. Une adresse introuvable ou un refus de connexion échouent tout de suite.
                    let waking = match &failure {
                        Err(_) => true,
                        Ok(Err(e)) => is_waking(e),
                        Ok(Ok(_)) => false,
                    };
                    if code.is_none() && attempt == 0 {
                        if !waking {
                            return self.end(run, Some("unreachable"));
                        }
                        wakes += 1;
                        if wakes > WAKE_TRIES {
                            return self.end(run, Some("unreachable"));
                        }
                        tokio::select! { _ = tokio::time::sleep(Duration::from_secs(3)) => {}, _ = stop.changed() => return }
                        continue;
                    }
                    attempt += 1;
                    continue;
                }
            };
            wakes = 0;
            let (mut sink, mut stream) = ws.split();
            let hello = match &code {
                None => json!({"t": "create", "token": id.token, "name": id.name, "platform": id.platform, "mode": create_mode.id()}),
                Some(c) => json!({"t": "join", "code": c, "token": id.token, "name": id.name, "platform": id.platform}),
            };
            let _ = sink.send(Message::text(hello.to_string())).await;
            let (otx, mut orx) = tokio::sync::mpsc::unbounded_channel::<Value>();
            *self.out.lock().unwrap_or_else(|e| e.into_inner()) = Some(otx);
            let mut welcomed = false;
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            let mut ping = tokio::time::interval(Duration::from_secs(20));
            let mut mem = FollowMemory::default();
            let mut last_sync: Option<(Local, Instant)> = None;
            let mut last_now: Option<(Option<Track>, bool, Instant)> = None;
            let outcome: Option<&'static str> = loop {
                tokio::select! {
                    _ = stop.changed() => {
                        let _ = sink.send(Message::text(json!({"t": "leave"}).to_string())).await;
                        let _ = sink.close().await;
                        *self.out.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        return;
                    }
                    Some(v) = orx.recv() => { let _ = sink.send(Message::text(v.to_string())).await; }
                    _ = ping.tick() => { let _ = sink.send(Message::text(json!({"t": "ping"}).to_string())).await; }
                    _ = tick.tick(), if welcomed => {
                        self.tick(&mut sink, &mut mem, &mut last_sync, &mut last_now).await;
                    }
                    msg = stream.next() => {
                        let Some(Ok(frame)) = msg else { break None };
                        let Message::Text(text) = frame else { if matches!(frame, Message::Close(_)) { break None } else { continue } };
                        let Ok(v) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                        if let Some(end) = self.on_message(run, &v, &mut code, &mut welcomed) {
                            break Some(end);
                        }
                    }
                }
            };
            *self.out.lock().unwrap_or_else(|e| e.into_inner()) = None;
            match outcome {
                Some(end) => return self.end(run, Some(end)),
                None => {
                    if code.is_none() {
                        return self.end(run, Some("unreachable"));
                    }
                    attempt = if welcomed { 1 } else { attempt + 1 };
                }
            }
        }
    }

    /// Fin définitive de la connexion (erreur ou fermeture décidée par le serveur).
    fn end(&self, run: u64, why: Option<&str>) {
        if !self.current(run) {
            return;
        }
        {
            let mut g = lock(&self.inner);
            g.status = match why {
                Some(w) => Status::Failed(w.to_string()),
                None => Status::Off,
            };
            g.code = None;
            g.you = 0;
            g.peers.clear();
            g.remote = None;
            g.manual = None;
            g.stop = None;
        }
        self.changed();
    }

    /// Traite un message du relais ; `Some(code)` = la connexion doit s'arrêter pour de bon.
    fn on_message(&self, run: u64, v: &Value, code: &mut Option<String>, welcomed: &mut bool) -> Option<&'static str> {
        if !self.current(run) {
            return Some("replaced");
        }
        let kind = v["t"].as_str().unwrap_or("");
        match kind {
            "welcome" => {
                let c = v["code"].as_str().and_then(proto::normalize_code)?;
                *code = Some(c.clone());
                *welcomed = true;
                let peers = parse_peers(v);
                let now = Instant::now();
                {
                    let mut g = lock(&self.inner);
                    g.status = Status::Connected;
                    g.code = Some(c);
                    g.you = v["you"].as_u64().unwrap_or(0) as u32;
                    g.host = v["host"].as_u64().unwrap_or(0) as u32;
                    g.mode = Mode::from_id(v["mode"].as_str().unwrap_or("host"));
                    g.max_members = v["max_members"].as_u64().unwrap_or(8) as usize;
                    g.since = Some(now.checked_sub(Duration::from_secs(v["created_ago_s"].as_u64().unwrap_or(0))).unwrap_or(now));
                    g.expires_at = Some(now + Duration::from_secs(v["expires_in_s"].as_u64().unwrap_or(0)));
                    g.peers = peers;
                    g.remote = remote_from(&v["sync"], v["sync"]["age_ms"].as_u64().unwrap_or(0));
                    g.manual = None;
                }
                self.changed();
                None
            }
            "members" => {
                {
                    let mut g = lock(&self.inner);
                    let new = parse_peers(v);
                    let new_host = v["host"].as_u64().unwrap_or(0) as u32;
                    let you = g.you;
                    for h in diff(&g.peers, &new, g.host, new_host, you) {
                        g.happenings.push_back(h);
                        while g.happenings.len() > 6 {
                            g.happenings.pop_front();
                        }
                    }
                    if new_host != g.host && g.mode == Mode::Host {
                        g.remote = None; // l'ancienne synchro venait de l'ancien hôte (en mode « tous », elle reste valable)
                    }
                    g.host = new_host;
                    g.peers = new;
                }
                self.changed();
                None
            }
            "now" => {
                {
                    let mut g = lock(&self.inner);
                    let id = v["id"].as_u64().unwrap_or(0) as u32;
                    let now = parse_now(&v["now"]);
                    if let Some(p) = g.peers.iter_mut().find(|p| p.id == id) {
                        p.now = now;
                    }
                }
                self.changed();
                None
            }
            "sync" => {
                {
                    let mut g = lock(&self.inner);
                    if g.mode == Mode::All || v["from"].as_u64().map(|f| f as u32) == Some(g.host) {
                        g.remote = remote_from(v, 0);
                    }
                }
                self.changed();
                None
            }
            "mode" => {
                lock(&self.inner).mode = Mode::from_id(v["mode"].as_str().unwrap_or("host"));
                self.changed();
                None
            }
            "closed" => Some(match v["reason"].as_str() {
                Some("kicked") => "kicked",
                Some("expired") => "expired",
                _ => "empty",
            }),
            "error" => match v["code"].as_str().unwrap_or("") {
                "invalid_code" => Some("invalid_code"),
                "expired" => Some("expired"),
                "full" => Some("full"),
                "name_taken" => Some("name_taken"),
                "rate_limited" if !*welcomed => Some("rate_limited"),
                "busy" => Some("busy"),
                "replaced" => Some("replaced"),
                "bad_name" => Some("bad_name"),
                "bad_platform" | "bad_message" if !*welcomed => Some("bad_message"),
                _ => None, // erreurs sans gravité une fois dans la session (not_host, rate_limited ponctuel…)
            },
            _ => None,
        }
    }

    /// Une fois par seconde : publier ce que l'on écoute, et (invité) suivre l'hôte.
    async fn tick<S>(&self, sink: &mut S, mem: &mut FollowMemory, last_sync: &mut Option<(Local, Instant)>, last_now: &mut Option<(Option<Track>, bool, Instant)>)
    where
        S: SinkExt<Message> + Unpin,
    {
        let view = self.hub.view();
        let (platform, you, host, follow, mut remote, mode) = {
            let g = lock(&self.inner);
            (g.identity.platform.clone(), g.you, g.host, g.follow, g.remote.clone(), g.mode)
        };
        // Publicité en cours (YouTube) : la position et la durée y sont nulles. Publier « position 0 » ferait revenir tous les amis au
        // début, et pour un ami ce serait « pas la bonne vidéo » (la vidéo serait rouverte). On ne touche donc à rien jusqu'à la fin.
        if view.state.as_ref().is_some_and(|s| s.get("ad").and_then(Value::as_bool) == Some(true)) {
            return;
        }
        let local = view.state.as_ref().and_then(|s| local_from_state(s, view.state_age_ms, &platform));
        let now = Instant::now();
        // présence : changement de titre / d'état, sinon un signe de vie toutes les 15 s
        let cur = local.as_ref().map(|l| l.track.clone());
        let playing = local.as_ref().is_some_and(|l| l.playing);
        let changed = last_now.as_ref().is_none_or(|(t, p, at)| {
            t.as_ref().zip(cur.as_ref()).is_none_or(|(a, b)| !same_track(a, b)) && (t.is_some() || cur.is_some()) || *p != playing || t.is_some() != cur.is_some() || now.saturating_duration_since(*at) >= Duration::from_secs(15)
        });
        if changed {
            *last_now = Some((cur.clone(), playing, now));
            // le relais ne me renvoie pas mes propres « now » : je mets à jour ma ligne ici (sinon elle garde l'ancien titre)
            {
                let mut g = lock(&self.inner);
                let you = g.you;
                if let Some(p) = g.peers.iter_mut().find(|p| p.id == you) {
                    p.now = cur.clone().map(|t| (t, playing));
                }
            }
            self.changed();
            let _ = sink.send(Message::text(json!({"t": "now", "track": cur.as_ref().map(Track::to_json), "playing": playing}).to_string())).await;
        }
        if you != 0 && you == host && mode == Mode::Host {
            if let Some(l) = &local
                && host_should_sync(last_sync.as_ref().map(|(l, at)| (l, *at)), l, now)
            {
                *last_sync = Some((l.clone(), now));
                let _ = sink.send(Message::text(json!({"t": "sync", "track": l.track.to_json(), "playing": l.playing, "pos": l.pos}).to_string())).await;
            }
            lock(&self.inner).manual = None;
        } else {
            if mode == Mode::All && you != 0 {
                // tous contrôlent : mes actions (pause, saut, nouveau titre) deviennent celles de la session…
                match &local {
                    Some(l) => {
                        mem.session_tick(remote.as_ref().map(|r| &r.track), Some(&l.track), now);
                        if !mem.is_leaving(&l.track) && should_publish_as_member(last_sync.as_ref().map(|(l, at)| (l, *at)), l, remote.as_ref(), mem.quiet_until, now) {
                            let _ = sink.send(Message::text(json!({"t": "sync", "track": l.track.to_json(), "playing": l.playing, "pos": l.pos}).to_string())).await;
                            // la session, c'est maintenant ce que je viens de publier (le relais me renverra la même chose)
                            remote = Some(Remote { track: l.track.clone(), playing: l.playing, pos: l.pos, received: now });
                            lock(&self.inner).remote = remote.clone();
                        }
                        *last_sync = Some((l.clone(), now));
                    }
                    None => {
                        mem.session_tick(remote.as_ref().map(|r| &r.track), None, now);
                        *last_sync = None;
                    }
                }
            } else {
                *last_sync = None;
            }
            // …et je suis celles des autres
            let (plan, manual) = match (&remote, follow) {
                // le titre n'est lancé tout seul que si CET ami est sur la plateforme du titre et peut le démarrer
                (Some(r), true) => {
                    let platform = platform.as_str();
                    let reachable = match platform {
                        "deezer" | "youtube" => Platform::from_id(platform).is_some_and(|p| self.hub.active_platforms().contains(&p)),
                        "spotify" => self.hub.spotify_api_on(),
                        _ => false,
                    };
                    match follow_plan(local.as_ref(), r, mem, now, r.track.provider == platform && reachable) {
                        Plan::Manual(label) => (Plan::Nothing, Some(Manual { label, url: open_url(platform, &r.track, r.pos_now(now)) })),
                        p => (p, None),
                    }
                }
                _ => (Plan::Nothing, None),
            };
            if let Plan::Commands(cmds) = plan {
                mem.quiet_until = Some(now + QUIET_AFTER_COMMANDS);
                for c in cmds {
                    let _ = self.hub.command_from_gui(c); // un refus (extension absente…) se voit déjà ailleurs dans l'appli
                }
            }
            let changed = {
                let mut g = lock(&self.inner);
                let c = g.manual != manual;
                g.manual = manual;
                c
            };
            if changed {
                self.changed();
            }
        }
    }
}

fn parse_now(v: &Value) -> Option<(Track, bool)> {
    Some((Track::from_json(&v["track"])?, v["playing"].as_bool().unwrap_or(false)))
}

fn parse_peers(v: &Value) -> Vec<Peer> {
    let host = v["host"].as_u64().unwrap_or(0);
    v["members"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| {
                    let id = m["id"].as_u64()? as u32;
                    Some(Peer {
                        id,
                        name: proto::clean_text(m["name"].as_str()?, proto::MAX_NAME_CHARS),
                        platform: m["platform"].as_str().filter(|p| proto::valid_platform(p)).unwrap_or("").to_string(),
                        host: id as u64 == host,
                        online: m["online"].as_bool().unwrap_or(false),
                        now: parse_now(&m["now"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn remote_from(v: &Value, age_ms: u64) -> Option<Remote> {
    let track = Track::from_json(&v["track"])?;
    Some(Remote {
        track,
        playing: v["playing"].as_bool().unwrap_or(false),
        pos: proto::clean_pos(&v["pos"]),
        received: Instant::now().checked_sub(Duration::from_millis(age_ms)).unwrap_or_else(Instant::now),
    })
}

/// Ce qui a changé entre deux listes de participants.
fn diff(old: &[Peer], new: &[Peer], old_host: u32, new_host: u32, you: u32) -> Vec<Happening> {
    let mut out = vec![];
    for n in new.iter().filter(|n| n.id != you) {
        match old.iter().find(|o| o.id == n.id) {
            None => out.push(Happening::Joined(n.name.clone())),
            Some(o) if o.online && !n.online => out.push(Happening::Dropped(n.name.clone())),
            Some(o) if !o.online && n.online => out.push(Happening::BackOnline(n.name.clone())),
            _ => {}
        }
    }
    for o in old.iter().filter(|o| o.id != you && !new.iter().any(|n| n.id == o.id)) {
        out.push(Happening::Left(o.name.clone()));
    }
    if new_host != old_host && let Some(h) = new.iter().find(|p| p.id == new_host) {
        out.push(Happening::NewHost(h.name.clone()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artist: &str, id: &str, provider: &str) -> Track {
        Track { title: title.into(), artist: artist.into(), id: id.into(), provider: provider.into(), duration: 200.0 }
    }

    #[test]
    fn relay_urls_must_be_encrypted_unless_local() {
        assert_eq!(valid_relay_url(" wss://relay.exemple.fr/ ").as_deref(), Some("wss://relay.exemple.fr"));
        assert_eq!(valid_relay_url("wss://x.fly.dev:443").as_deref(), Some("wss://x.fly.dev:443"));
        assert!(valid_relay_url("ws://127.0.0.1:8787").is_some() && valid_relay_url("ws://192.168.1.5:8787").is_some() && valid_relay_url("ws://172.20.0.2").is_some());
        for bad in ["ws://relay.exemple.fr", "http://x", "relay.exemple.fr", "wss://", "wss://a b", "ws://172.40.0.1", "ws://10.evil.com", "ws://192.168.1.5.evil.com", "wss://x/\u{7}", &format!("wss://{}", "a".repeat(300))] {
            assert!(valid_relay_url(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn identity_is_created_once_persisted_and_secret_token_is_valid() {
        let dir = std::env::temp_dir().join(format!("mc-party-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = load_identity(&dir);
        assert!(proto::valid_token(&a.token) && a.name.is_empty() && a.platform == "deezer");
        let mut b = a.clone();
        b.name = "Alice".into();
        save_identity(&dir, &b).unwrap();
        let c = load_identity(&dir);
        assert_eq!((c.token.as_str(), c.name.as_str()), (a.token.as_str(), "Alice"), "pseudo et jeton conservés");
        std::fs::write(dir.join("party.json"), "{cassé").unwrap();
        assert!(proto::valid_token(&load_identity(&dir).token), "fichier abîmé : nouvelle identité valide");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_state_is_read_only_for_the_chosen_platform() {
        let st = json!({"provider":"deezer","title":"T","artist":"A","playing":true,"position":10.0,"duration":200.0,"url":"https://www.deezer.com/track/987654?x=1"});
        let l = local_from_state(&st, 2000, "deezer").unwrap();
        assert_eq!((l.track.id.as_str(), l.pos, l.playing), ("987654", 12.0, true));
        assert!(local_from_state(&st, 0, "spotify").is_none(), "autre plateforme : rien n'est partagé");
        let sp = json!({"provider":"spotify","title":"S","artist":"B","playing":false,"position":5.0,"duration":100.0,"url":"https://www.deezer.com/track/1"});
        let l = local_from_state(&sp, 9000, "spotify").unwrap();
        assert_eq!((l.track.id.as_str(), l.pos), ("", 5.0), "en pause la position ne bouge pas ; pas d'id hors Deezer");
        assert_eq!(deezer_id("https://www.deezer.com/search/abc"), "");
    }

    #[test]
    fn same_track_uses_ids_then_names() {
        assert!(same_track(&track("A", "B", "1", "deezer"), &track("Autre", "x", "1", "deezer")));
        assert!(!same_track(&track("A", "B", "1", "deezer"), &track("A", "B", "2", "deezer")));
        assert!(same_track(&track("Hello (Live)", "Adele", "", "spotify"), &track("hello (live)", "ADELE", "5", "deezer")));
        assert!(!same_track(&track("", "x", "", ""), &track("", "x", "", "")));
    }

    #[test]
    fn follower_starts_the_track_on_deezer_aligns_play_state_and_seeks_only_on_drift() {
        let t0 = Instant::now();
        let mut mem = FollowMemory::default();
        let remote = |playing, pos| Remote { track: track("T", "A", "42", "deezer"), playing, pos, received: t0 };
        // rien chez moi : on lance le titre (une seule fois dans la fenêtre de 10 s)
        assert_eq!(follow_plan(None, &remote(true, 30.0), &mut mem, t0, true), Plan::Commands(vec![json!({"action":"playTrack","trackId":"42"})]));
        assert_eq!(follow_plan(None, &remote(true, 30.0), &mut mem, t0 + Duration::from_secs(2), true), Plan::Nothing);
        // hôte en pause : on ne lance rien
        assert_eq!(follow_plan(None, &remote(false, 30.0), &mut FollowMemory::default(), t0, true), Plan::Nothing);
        // pas Deezer chez moi / titre d'une autre plateforme : à lancer à la main
        assert_eq!(follow_plan(None, &remote(true, 1.0), &mut FollowMemory::default(), t0, false), Plan::Manual("T — A".into()));
        let spot = Remote { track: track("S", "B", "", "spotify"), playing: true, pos: 1.0, received: t0 };
        assert_eq!(follow_plan(None, &spot, &mut FollowMemory::default(), t0, true), Plan::Manual("S — B".into()));
        // bon titre, bien calé : rien
        let here = |playing, pos| Local { track: track("T", "A", "42", "deezer"), playing, pos };
        let mut m = FollowMemory::default();
        assert_eq!(follow_plan(Some(&here(true, 31.0)), &remote(true, 30.0), &mut m, t0 + Duration::from_secs(1), true), Plan::Nothing);
        // l'hôte est en pause et moi je joue : pause ; ensuite pas de rafale (anti-rebond)
        assert_eq!(follow_plan(Some(&here(true, 30.0)), &remote(false, 30.0), &mut m, t0, true), Plan::Commands(vec![json!({"action":"pause"})]));
        assert_eq!(follow_plan(Some(&here(true, 30.0)), &remote(false, 30.0), &mut m, t0 + Duration::from_secs(1), true), Plan::Nothing);
        // dérive de 10 s pendant que l'hôte joue : saut à la bonne position (estimée avec le temps écoulé), puis pas avant 6 s
        let mut m = FollowMemory::default();
        assert_eq!(follow_plan(Some(&here(true, 20.0)), &remote(true, 30.0), &mut m, t0 + Duration::from_secs(2), true), Plan::Commands(vec![json!({"action":"seek","seconds":32.0})]));
        assert_eq!(follow_plan(Some(&here(true, 20.0)), &remote(true, 30.0), &mut m, t0 + Duration::from_secs(3), true), Plan::Nothing);
    }

    #[test]
    fn youtube_and_spotify_tracks_are_identified_and_started_by_their_own_platform() {
        assert_eq!(track_id("youtube", "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1"), "dQw4w9WgXcQ");
        assert_eq!(track_id("youtube", "https://www.youtube.com/watch?list=PL1&v=dQw4w9WgXcQ"), "dQw4w9WgXcQ");
        assert_eq!(track_id("youtube", "https://youtu.be/dQw4w9WgXcQ?t=3"), "dQw4w9WgXcQ");
        assert_eq!(track_id("youtube", "https://www.youtube.com/watch?v=court"), "");
        assert_eq!(track_id("spotify", "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?si=x"), "4uLU6hMCjMI75M1A2tKUQC");
        assert_eq!(track_id("spotify", "https://open.spotify.com/episode/4uLU6hMCjMI75M1A2tKUQC"), "", "seuls les titres, pas les podcasts");
        assert_eq!(track_id("twitch", "https://www.twitch.tv/ninja"), "");
        let t0 = Instant::now();
        let yt = Remote { track: track("Never Gonna", "Rick", "dQw4w9WgXcQ", "youtube"), playing: true, pos: 10.0, received: t0 };
        let want = Plan::Commands(vec![json!({"action":"openTrack","provider":"youtube","trackId":"dQw4w9WgXcQ","seconds":12.0})]);
        assert_eq!(follow_plan(None, &yt, &mut FollowMemory::default(), t0 + Duration::from_secs(2), true), want, "ouvre la vidéo à la seconde de l'hôte");
        assert_eq!(follow_plan(None, &yt, &mut FollowMemory::default(), t0, false), Plan::Manual("Never Gonna — Rick".into()), "pas de YouTube chez moi : à la main");
        let sp = Remote { track: track("Hello", "Adele", "4uLU6hMCjMI75M1A2tKUQC", "spotify"), playing: true, pos: 0.0, received: t0 };
        assert_eq!(follow_plan(None, &sp, &mut FollowMemory::default(), t0, true), Plan::Commands(vec![json!({"action":"openTrack","provider":"spotify","trackId":"4uLU6hMCjMI75M1A2tKUQC","seconds":0.0})]));
        assert_eq!(follow_plan(None, &sp, &mut FollowMemory::default(), t0, false), Plan::Manual("Hello — Adele".into()), "Spotify sans compte relié : à la main");
    }

    #[test]
    fn manual_hint_links_to_the_track_or_to_a_search_on_my_platform() {
        let yt = track("Never Gonna", "Rick Astley", "dQw4w9WgXcQ", "youtube");
        assert_eq!(open_url("youtube", &yt, 61.9).as_deref(), Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=61s"));
        assert_eq!(open_url("spotify", &yt, 0.0).as_deref(), Some("https://open.spotify.com/search/Never%20Gonna%20Rick%20Astley"));
        assert_eq!(open_url("deezer", &track("Été & co", "", "", "spotify"), 0.0).as_deref(), Some("https://www.deezer.com/search/%C3%89t%C3%A9%20%26%20co"));
        assert_eq!(open_url("twitch", &yt, 0.0), None);
        // le navigateur n'ouvre que des adresses https de plateformes musicales
        for bad in ["file:///etc/passwd", "http://www.youtube.com/", "https://evil.example/", "https://www.youtube.com.evil.example/", "https://www.youtube.com/a b", "javascript:alert(1)"] {
            assert!(open_link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_youtube_video_being_watched_is_never_replaced_unless_it_is_the_sessions() {
        let t0 = Instant::now();
        let yt = Remote { track: track("Never Gonna", "Rick", "dQw4w9WgXcQ", "youtube"), playing: true, pos: 0.0, received: t0 };
        let other = Local { track: track("Autre vidéo", "Chaîne", "aaaaaaaaaaa", "youtube"), playing: true, pos: 50.0 };
        let mut mem = FollowMemory::default();
        assert_eq!(follow_plan(Some(&other), &yt, &mut mem, t0, true), Plan::Manual("Never Gonna — Rick".into()), "tu regardes autre chose : on ne remplace pas");
        assert!(mem.last_start.is_none(), "rien n'a été lancé");
        // sur l'accueil (aucune vidéo), on ouvre
        assert!(matches!(follow_plan(None, &yt, &mut mem, t0, true), Plan::Commands(_)));
        // la vidéo de la session a été ouverte par nous : quand l'hôte passe à la suivante, on la suit
        let next = Remote { track: track("Suite", "Rick", "bbbbbbbbbbb", "youtube"), playing: true, pos: 0.0, received: t0 };
        let ours = Local { track: track("Never Gonna", "Rick", "dQw4w9WgXcQ", "youtube"), playing: true, pos: 5.0 };
        assert!(matches!(follow_plan(Some(&ours), &next, &mut mem, t0 + Duration::from_secs(20), true), Plan::Commands(_)));
        // Deezer, lui, remplace toujours (comportement d'origine)
        let dz = Remote { track: track("T", "A", "42", "deezer"), playing: true, pos: 0.0, received: t0 };
        let busy = Local { track: track("X", "Y", "7", "deezer"), playing: true, pos: 9.0 };
        assert!(matches!(follow_plan(Some(&busy), &dz, &mut FollowMemory::default(), t0, true), Plan::Commands(_)));
    }

    #[test]
    fn in_all_mode_only_a_real_user_action_is_published() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let song = track("Titre", "Art", "42", "deezer");
        let l = |playing: bool, pos: f64| Local { track: song.clone(), playing, pos };
        let session = |playing: bool, pos: f64| Remote { track: song.clone(), playing, pos, received: t0 };
        // rien n'est encore publié : la première lecture lance la session
        assert!(should_publish_as_member(None, &l(true, 3.0), None, None, t0));
        // première observation avec une session existante : on suit d'abord, on ne publie pas
        assert!(!should_publish_as_member(None, &l(false, 0.0), Some(&session(true, 0.0)), None, t0));
        // tout concorde : rien à publier
        assert!(!should_publish_as_member(Some((&l(true, 10.0), at(9))), &l(true, 11.0), Some(&session(true, 0.0)), None, at(10)));
        // je mets en pause alors que la session joue : action de l'utilisateur
        assert!(should_publish_as_member(Some((&l(true, 10.0), at(9))), &l(false, 11.0), Some(&session(true, 0.0)), None, at(10)));
        // … sauf si c'est l'effet de ma propre commande (suivre la pause d'un autre)
        assert!(!should_publish_as_member(Some((&l(true, 10.0), at(9))), &l(false, 11.0), Some(&session(true, 0.0)), Some(at(13)), at(10)));
        // je me cale sur la pause de la session : ça change localement, mais ça ne s'écarte pas de la session
        assert!(!should_publish_as_member(Some((&l(true, 10.0), at(9))), &l(false, 11.0), Some(&session(false, 11.0)), None, at(10)));
        // saut de position fait par l'utilisateur
        assert!(should_publish_as_member(Some((&l(true, 10.0), at(9))), &l(true, 90.0), Some(&session(true, 0.0)), None, at(10)));
        // un autre titre lancé par l'utilisateur
        let other = Local { track: track("Autre", "Art", "7", "deezer"), playing: true, pos: 0.0 };
        assert!(should_publish_as_member(Some((&l(true, 10.0), at(9))), &other, Some(&session(true, 11.0)), None, at(10)));
    }

    #[test]
    fn the_track_the_session_just_left_is_not_republished_while_the_new_one_loads() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let old = track("Ancien", "A", "1", "deezer");
        let new = track("Nouveau", "A", "2", "deezer");
        let mut mem = FollowMemory::default();
        mem.session_tick(Some(&old), Some(&old), at(0));
        assert!(!mem.is_leaving(&old));
        // la session passe au nouveau titre ; mon lecteur joue encore l'ancien (chargement lent)
        mem.session_tick(Some(&new), Some(&old), at(1));
        assert!(mem.is_leaving(&old), "même 10 s plus tard, quand le silence après commande est fini");
        mem.session_tick(Some(&new), Some(&old), at(12));
        assert!(mem.is_leaving(&old));
        // mon lecteur arrive sur le nouveau titre : fini
        mem.session_tick(Some(&new), Some(&new), at(13));
        assert!(!mem.is_leaving(&old));
        // un titre quitté mais jamais atteint finit par être de nouveau pris pour une action de l'utilisateur
        mem.session_tick(Some(&old), Some(&new), at(20));
        assert!(mem.is_leaving(&new));
        mem.session_tick(Some(&old), Some(&new), at(60));
        assert!(!mem.is_leaving(&new));
    }

    #[test]
    fn host_publishes_on_change_jump_or_heartbeat_only() {
        let t0 = Instant::now();
        let l = |playing, pos| Local { track: track("T", "A", "1", "deezer"), playing, pos };
        assert!(host_should_sync(None, &l(true, 0.0), t0));
        let prev = l(true, 10.0);
        assert!(!host_should_sync(Some((&prev, t0)), &l(true, 12.0), t0 + Duration::from_secs(2)), "lecture normale : rien");
        assert!(host_should_sync(Some((&prev, t0)), &l(false, 12.0), t0 + Duration::from_secs(2)), "pause");
        assert!(host_should_sync(Some((&prev, t0)), &l(true, 40.0), t0 + Duration::from_secs(2)), "saut de position");
        assert!(host_should_sync(Some((&prev, t0)), &l(true, 15.0), t0 + Duration::from_secs(5)), "signe de vie");
        let other = Local { track: track("U", "A", "2", "deezer"), playing: true, pos: 12.0 };
        assert!(host_should_sync(Some((&prev, t0)), &other, t0 + Duration::from_secs(2)), "autre titre");
    }

    #[test]
    fn member_changes_become_readable_happenings() {
        let p = |id, name: &str, online| Peer { id, name: name.into(), platform: "deezer".into(), host: false, online, now: None };
        let old = vec![p(1, "Alice", true), p(2, "Bob", true)];
        let new = vec![p(1, "Alice", true), p(2, "Bob", false), p(3, "Cy", true)];
        assert_eq!(diff(&old, &new, 1, 1, 1), vec![Happening::Dropped("Bob".into()), Happening::Joined("Cy".into())]);
        assert_eq!(diff(&new, &[p(2, "Bob", true), p(3, "Cy", true)], 1, 2, 2), vec![Happening::Left("Alice".into()), Happening::NewHost("Bob".into())]);
        assert_eq!(error_text("full"), "Cette session est complète.");
    }
}
