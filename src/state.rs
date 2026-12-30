//! Hub central : seul endroit qui connaît les extensions et les mods connectés, et qui garde le dernier état musical.
//! Deezer n'est donc lu qu'UNE fois (par l'extension) puis distribué à tous les clients.

use crate::LockExt as _;
use crate::config::Platform;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;
use tokio::sync::{broadcast, mpsc};

/// Message sortant vers une socket.
#[derive(Debug, Clone)]
pub enum Out {
    Text(String),
    Close(u16, &'static str),
}

#[derive(Debug, Clone)]
pub enum Event {
    /// État du lecteur de la SOURCE en cours (None = plus de lecteur). Émis aussi quand la source change de plateforme.
    State(Option<Value>),
    Status(Status),
    /// La plateforme source a changé (Discord doit passer sur l'application Discord de cette plateforme).
    Source(Platform),
}

/// Identifiant propre à ce lancement : les ids de commandes de l'interface ne se répètent pas d'un lancement à l'autre.
fn run_tag() -> &'static str {
    static TAG: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TAG.get_or_init(|| format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0) & 0xFFFFFF))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub extensions: usize,
    pub mods: usize,
    /// Plugins Stream Deck connectés.
    pub decks: usize,
    pub discord: bool,
    /// Version de l'extension connectée (la plus ancienne s'il y en a plusieurs) ; « 0.0.0 » pour une extension qui n'annonce pas sa version.
    pub extension_version: Option<String>,
    /// Version du plugin Stream Deck connecté (la plus ancienne s'il y en a plusieurs) ; « 0.0.0 » pour un plugin qui n'annonce pas sa version.
    pub deck_version: Option<String>,
}

/// Interrupteurs en vigueur. `running` = les services sont démarrés (bouton général).
/// Une fonctionnalité n'est active que si `running` ET son interrupteur est sur ON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flags {
    pub running: bool,
    pub deezer: bool,
    pub minecraft: bool,
    pub discord: bool,
    pub sync: bool,
}

impl Flags {
    pub const ALL_ON: Flags = Flags { running: true, deezer: true, minecraft: true, discord: true, sync: true };
    pub const OFF: Flags = Flags { running: false, deezer: false, minecraft: false, discord: false, sync: false };
    pub fn deezer_on(&self) -> bool {
        self.running && self.deezer
    }
    pub fn minecraft_on(&self) -> bool {
        self.running && self.minecraft
    }
    pub fn discord_on(&self) -> bool {
        self.running && self.discord
    }
    pub fn sync_on(&self) -> bool {
        self.running && self.sync
    }
}

/// Instantané pour l'interface graphique.
#[derive(Debug, Clone)]
pub struct View {
    pub flags: Flags,
    pub status: Status,
    pub state: Option<Value>,
    /// Plateforme SOURCE en cours (celle dont l'état est affiché partout).
    pub platform: Platform,
    /// Plateformes activées (plusieurs possibles).
    pub active: Vec<Platform>,
    /// Spotify est suivi par le compte (« Spotify appli ») : sa page web n'est pas utilisée.
    pub spotify_app: bool,
    /// Âge (ms) du dernier état reçu, pour faire avancer la barre de progression entre deux mises à jour.
    pub state_age_ms: u128,
    /// Paroles synchronisées du morceau en cours : (clé du morceau, lignes), si on les a trouvées.
    pub lyrics: Option<(String, std::sync::Arc<crate::lyrics::Lines>)>,
    pub bridge_error: Option<String>,
}

impl View {
    /// Au moins une plateforme activée se sert-elle de l'extension du navigateur ?
    pub fn needs_extension(&self) -> bool {
        self.active.iter().any(|p| match p {
            Platform::Local => false,
            Platform::Spotify => !self.spotify_app,
            _ => true,
        })
    }
}

/// Interrupteurs pilotables depuis le Stream Deck (mêmes noms que dans « Fonctionnalités »).
pub const FEATURE_IDS: [&str; 10] = ["discord", "minecraft", "overlay", "taskbar", "autostart", "background", "windows", "youtube", "twitch", "stream"];

/// Appelé quand le Stream Deck demande un interrupteur : (identifiant, valeur ou None = inverser).
pub type FeatureHandler = std::sync::Arc<dyn Fn(&str, Option<bool>) -> Result<(), String> + Send + Sync>;

/// Réglage plus riche demandé par le Stream Deck (`{"type":"deck","op":…}`) : plateformes, options et tailles de l'overlay, style…
/// D'où vient un état musical.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Extension,
    Api,
    /// Lecteur intégré (plateforme « Fichier local »).
    Local,
}

/// Fonction qui exécute une commande de lecture auprès de l'API Spotify officielle (identifiant du résultat, commande).
pub type ApiSink = std::sync::Arc<dyn Fn(&str, &Value) + Send + Sync>;
pub type DeckHandler = std::sync::Arc<dyn Fn(&Value) -> Result<(), String> + Send + Sync>;
pub type ActionHandler = std::sync::Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// Action de l'interface graphique demandée par le Stream Deck (traitée par la fenêtre principale, qui seule possède les fenêtres).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UiRequest {
    /// Ouvre (ou ramène au premier plan) le menu des playlists.
    Playlists,
    /// Active / désactive le mode « Déplacer l'overlay ».
    ToggleMove,
}

/// Durée pendant laquelle l'overlay montre le volume après un appui sur le Stream Deck.
pub const VOLUME_FLASH: std::time::Duration = std::time::Duration::from_millis(2200);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Mod,
    Extension,
    /// Plugin Elgato Stream Deck : reçoit l'état, envoie des commandes simples (pas de playlists).
    StreamDeck,
}

/// Dernier état connu d'une plateforme active, avec ce qu'il faut pour choisir la source.
struct Src {
    state: Value,
    at: Instant,
    playing: bool,
    /// Depuis quand elle joue (ne change qu'au passage pause → lecture : la plus récemment lancée devient la source).
    playing_since: Option<Instant>,
}

/// Délai de mesure → réception au-delà duquel on ne compense plus (horloge changée, onglet gelé…).
const MAX_LATENCY_MS: f64 = 10_000.0;

/// Vitesse de lecture annoncée par la page (1 = normale). Bornée : une valeur absurde ne doit pas fausser la position.
pub fn rate_of(state: &Value) -> f64 {
    state.get("rate").and_then(Value::as_f64).filter(|r| r.is_finite() && *r > 0.0).map_or(1.0, |r| r.clamp(0.25, 4.0))
}

/// Position à afficher MAINTENANT : la dernière position reçue, avancée (en lecture seulement) de l'âge de l'état multiplié par
/// la vitesse, et bornée par la durée. Toutes les surfaces (fenêtre, grandes paroles, overlay, écoute à plusieurs) passent par
/// ici : sinon l'une d'elles oublie la vitesse et dérive dès qu'on n'est plus à ×1.
pub fn live_position(state: &Value, age_ms: u128) -> f64 {
    let num = |k: &str| state.get(k).and_then(Value::as_f64).filter(|x| x.is_finite());
    let mut pos = num("position").unwrap_or(0.0).max(0.0);
    if state.get("playing").and_then(Value::as_bool).unwrap_or(false) {
        pos += age_ms as f64 / 1000.0 * rate_of(state);
    }
    num("duration").filter(|d| *d > 0.0).map_or(pos, |d| pos.min(d))
}

fn wall_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// La page horodate chaque état (`ts`, horloge de la machine, identique à la nôtre) au moment exact de la mesure. Entre la mesure et
/// l'arrivée ici il s'écoule un délai variable (échantillonnage de la page, service worker de l'extension, onglet en arrière-plan
/// ralenti par le navigateur…) : sans compensation la position paraissait en retard de ce délai (paroles en retard). On l'ajoute,
/// puis `ts` est remis à l'instant présent pour qu'aucune étape suivante ne le compte deux fois.
fn compensate(state: &mut Value) {
    let playing = state.get("playing").and_then(Value::as_bool).unwrap_or(false);
    let (Some(ts), true) = (state.get("ts").and_then(Value::as_f64), playing) else { return };
    let now = wall_ms();
    let lat = now - ts;
    if !(0.0..=MAX_LATENCY_MS).contains(&lat) {
        return;
    }
    let pos = state.get("position").and_then(Value::as_f64).filter(|p| p.is_finite()).unwrap_or(0.0);
    let dur = state.get("duration").and_then(Value::as_f64).filter(|d| d.is_finite() && *d > 0.0);
    let rate = rate_of(state);
    let mut np = pos + lat / 1000.0 * rate;
    if let Some(d) = dur {
        np = np.min(d);
    }
    state["position"] = json!(np);
    state["ts"] = json!(now);
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    mods: HashMap<u64, mpsc::UnboundedSender<Out>>,
    exts: HashMap<u64, mpsc::UnboundedSender<Out>>,
    /// Version annoncée par chaque extension connectée (« 0.0.0 » = ancienne extension, sans numéro).
    ext_versions: HashMap<u64, String>,
    decks: HashMap<u64, mpsc::UnboundedSender<Out>>,
    /// Version annoncée par chaque plugin Stream Deck connecté (« 0.0.0 » = ancien plugin, sans numéro).
    deck_versions: HashMap<u64, String>,
    features: serde_json::Map<String, Value>,
    feature_handler: Option<FeatureHandler>,
    deck_handler: Option<DeckHandler>,
    action_handler: Option<ActionHandler>,
    /// Spotify officiel (compte) : source de la plateforme Spotify à la place de la page web, et destinataire de ses commandes.
    spotify_api: bool,
    api_sink: Option<ApiSink>,
    /// Lecteur intégré (plateforme « Fichier local ») : source de cette plateforme et destinataire de ses commandes.
    local: bool,
    local_sink: Option<ApiSink>,
    ui_requests: std::collections::VecDeque<UiRequest>,
    volume_flash: Option<std::time::Instant>,
    waker: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    /// Plateformes activées et préférée (affichée quand rien ne joue).
    active: Vec<Platform>,
    preferred: Platform,
    /// Plateforme SOURCE en cours et dernier état de chaque plateforme active.
    platform: Platform,
    srcs: HashMap<Platform, Src>,
    last_state: Option<Value>,
    /// Dernier message `party` (écoute avec des amis) envoyé aux extensions : rejoué à chaque nouvelle extension, et pas renvoyé s'il n'a pas changé.
    party_info: Option<String>,
    last_state_at: Option<std::time::Instant>,
    /// Playlists / titres demandés par l'interface (panneau Playlists de l'overlay) et résultats de ses commandes.
    gui_playlists: Option<Value>,
    gui_tracks: HashMap<String, Value>,
    gui_results: HashMap<String, Result<(), String>>,
    lyrics: Option<(String, std::sync::Arc<crate::lyrics::Lines>)>,
    discord: bool,
    /// Nombre de connexions Discord ouvertes (une par application Discord active) : `discord` = au moins une.
    discord_links: usize,
    flags: Option<Flags>,
    bridge_error: Option<String>,
    gui_cmds: u64,
    last_skip: Option<(String, std::time::Instant)>,
}

impl Inner {
    fn flags(&self) -> Flags {
        self.flags.unwrap_or(Flags::OFF)
    }
}

pub struct Hub {
    inner: Mutex<Inner>,
    events: broadcast::Sender<Event>,
}

const ID_MAX: usize = 20;

fn is_id(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.is_empty() && s.len() <= ID_MAX && s.bytes().all(|b| b.is_ascii_digit()))
}

fn is_num(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| n.is_finite())
}

/// Commandes de playlists / lancement d'un titre précis (propres à Deezer).
fn is_playlist_action(msg: &Value) -> bool {
    matches!(msg.get("action").and_then(Value::as_str), Some("getPlaylists" | "getTracks" | "playTrack" | "playPlaylist"))
}

/// Liste blanche des commandes que le mod peut demander (miroir exact de COMMANDS dans l'ancien bridge/server.js).
pub fn validate_command(msg: &Value) -> bool {
    let Some(action) = msg.get("action").and_then(Value::as_str) else { return false };
    match action {
        "play" | "pause" | "toggle" | "next" | "prev" | "getPlaylists" => true,
        // mode aléatoire : « on » donne l'état voulu ; absent, on l'inverse (état inconnu)
        "shuffle" => msg.get("on").is_none_or(Value::is_boolean),
        "seek" => is_num(msg.get("seconds")).is_some_and(|s| (0.0..86400.0).contains(&s)),
        "volume" => is_num(msg.get("value")).is_some_and(|v| (0.0..=1.0).contains(&v)),
        "playTrack" => msg.get("trackId").is_some_and(is_id),
        "playPlaylist" => {
            let shuffle_ok = match msg.get("shuffle") {
                None => true,
                // lecture aléatoire : booléen, et incompatible avec un titre précis
                Some(v) => v.is_boolean() && msg.get("trackId").is_none(),
            };
            msg.get("playlistId").is_some_and(is_id) && msg.get("trackId").is_none_or(is_id) && shuffle_ok
        }
        "getTracks" => msg.get("playlistId").is_some_and(is_id),
        // lancer un titre précis sur YouTube / Spotify (écoute en groupe) ; l'identifiant doit être bien formé pour CETTE plateforme
        "openTrack" => {
            let provider = msg.get("provider").and_then(Value::as_str).unwrap_or("");
            matches!(provider, "youtube" | "spotify")
                && msg.get("trackId").and_then(Value::as_str).is_some_and(|id| mc_relay::proto::valid_track_id(provider, id))
                && msg.get("seconds").is_none_or(|v| is_num(Some(v)).is_some_and(|s| (0.0..86400.0).contains(&s)))
        }
        _ => false,
    }
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}

impl Hub {
    pub fn new() -> Self {
        let (events, _) = broadcast::channel(256);
        let inner = Inner { flags: Some(Flags::ALL_ON), active: vec![Platform::Deezer], ..Inner::default() };
        Self { inner: Mutex::new(inner), events }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    fn status_locked(g: &Inner) -> Status {
        let mut lowest: Option<&String> = None;
        for v in g.ext_versions.values() {
            if lowest.is_none_or(|l| crate::update::is_newer(l, v)) {
                lowest = Some(v);
            }
        }
        let mut lowest_deck: Option<&String> = None;
        for v in g.deck_versions.values() {
            if lowest_deck.is_none_or(|l| crate::update::is_newer(l, v)) {
                lowest_deck = Some(v);
            }
        }
        Status { extensions: g.exts.len(), mods: g.mods.len(), decks: g.decks.len(), discord: g.discord, extension_version: lowest.cloned(), deck_version: lowest_deck.cloned() }
    }

    pub fn status(&self) -> Status {
        Self::status_locked(&self.inner.relock())
    }

    fn lyrics_msg(l: &Option<(String, std::sync::Arc<crate::lyrics::Lines>)>) -> String {
        match l {
            Some((k, lines)) => json!({ "type": "lyrics", "key": k, "lines": lines.iter().map(|(t, s)| json!([t, s])).collect::<Vec<_>>() }),
            None => json!({ "type": "lyrics", "key": null, "lines": null }),
        }
        .to_string()
    }

    /// Publie (ou retire) les paroles du morceau en cours ; le mod les reçoit si la synchronisation est active.
    pub fn set_lyrics(&self, l: Option<(String, std::sync::Arc<crate::lyrics::Lines>)>) {
        let mut g = self.inner.relock();
        if g.lyrics.is_none() && l.is_none() {
            return;
        }
        g.lyrics = l;
        if g.flags().sync_on() {
            let m = Self::lyrics_msg(&g.lyrics);
            for tx in g.mods.values() {
                let _ = tx.send(Out::Text(m.clone()));
            }
        }
    }

    /// Message `platform` (source en cours). Le champ `playlists` n'apparaît que s'il diffère de « la source est Deezer » : les
    /// playlists restent disponibles tant que Deezer est actif, même quand la source du moment est Spotify.
    fn platform_msg(g: &Inner) -> String {
        let mut m = json!({ "type": "platform", "platform": g.platform.id() });
        let deezer = g.active.contains(&Platform::Deezer);
        if deezer != (g.platform == Platform::Deezer) {
            m["playlists"] = json!(deezer);
        }
        m.to_string()
    }

    fn platforms_msg(g: &Inner) -> String {
        json!({ "type": "platforms", "platforms": g.active.iter().filter(|p| **p != Platform::Local).map(|p| p.id()).collect::<Vec<_>>() }).to_string()
    }

    /// Suivi de l'écoute en groupe pour le menu de l'extension (message `{"type":"party",…}` déjà construit).
    pub fn set_party_info(&self, msg: String) {
        let mut g = self.inner.relock();
        if g.party_info.as_deref() == Some(msg.as_str()) {
            return;
        }
        for tx in g.exts.values() {
            let _ = tx.send(Out::Text(msg.clone()));
        }
        g.party_info = Some(msg);
    }

    /// Plateforme SOURCE en cours.
    pub fn platform(&self) -> Platform {
        self.inner.relock().platform
    }

    pub fn active_platforms(&self) -> Vec<Platform> {
        self.inner.relock().active.clone()
    }

    /// Choisit la source parmi les plateformes actives :
    /// 1. celles qui JOUENT : la dernière lancée (stable : ne change qu'à un démarrage de lecture, pas de va-et-vient) ;
    /// 2. sinon la source actuelle si elle a toujours un état (pause) ;
    /// 3. sinon la plateforme dont l'état est le plus récent ;
    /// 4. sinon (rien nulle part) la plateforme préférée.
    fn choose(g: &Inner) -> Platform {
        let cands: Vec<(Platform, &Src)> = g.active.iter().filter_map(|p| g.srcs.get(p).map(|s| (*p, s))).collect();
        if let Some((p, _)) = cands.iter().filter(|(_, s)| s.playing).max_by_key(|(p, s)| (s.playing_since, *p == g.platform)) {
            return *p;
        }
        if cands.iter().any(|(p, _)| *p == g.platform) {
            return g.platform;
        }
        if let Some((p, _)) = cands.iter().max_by_key(|(_, s)| s.at) {
            return *p;
        }
        if g.active.contains(&g.preferred) { g.preferred } else { g.active[0] }
    }

    /// Recalcule la source et publie ce qui a changé. `touched` : plateforme dont l'état vient d'être reçu (ou retiré).
    fn reselect(&self, g: &mut Inner, touched: Option<Platform>) {
        let old = g.platform;
        let new = Self::choose(g);
        let switched = new != old;
        if switched {
            g.platform = new;
            let (pm, plm) = (Self::platform_msg(g), Self::platforms_msg(g));
            for tx in g.exts.values() {
                let _ = tx.send(Out::Text(pm.clone()));
                let _ = tx.send(Out::Text(plm.clone()));
            }
            // (mods et Stream Deck : après le retrait de l'ancien état, voir plus bas)
            // Paroles de l'ancienne source : retirées partout (la tâche des paroles en cherchera pour la nouvelle).
            if g.lyrics.take().is_some() && g.flags().sync_on() {
                let m = Self::lyrics_msg(&None);
                for tx in g.mods.values() {
                    let _ = tx.send(Out::Text(m.clone()));
                }
            }
            let _ = self.events.send(Event::Source(new));
        }
        // Mods / Stream Deck apprennent la nouvelle source APRÈS le retrait de l'ancien état (l'ancien titre ne reste jamais affiché).
        let announce = |g: &Inner| {
            if switched {
                let pm = Self::platform_msg(g);
                for tx in g.mods.values().chain(g.decks.values()) {
                    let _ = tx.send(Out::Text(pm.clone()));
                }
            }
        };
        if !(switched || touched == Some(new)) {
            return; // une autre plateforme a bougé : rien ne change pour l'affichage
        }
        let had_state = g.last_state.is_some();
        let src = g.srcs.get(&new);
        g.last_state = src.map(|s| s.state.clone());
        g.last_state_at = src.map(|s| s.at);
        let _ = self.events.send(Event::State(g.last_state.clone()));
        if !had_state && g.last_state.is_none() {
            announce(g);
            return; // rien à retirer ni à afficher : pas de message « état vide » inutile aux clients
        }
        let m = json!({ "type": "state", "state": g.last_state }).to_string();
        for tx in g.decks.values() {
            let _ = tx.send(Out::Text(m.clone()));
        }
        if g.flags().sync_on() {
            for tx in g.mods.values() {
                let _ = tx.send(Out::Text(m.clone()));
            }
        }
        announce(g);
    }

    /// Définit les plateformes ACTIVES (au moins une) et la préférée. Les états des plateformes retirées sont oubliés, les
    /// extensions et mods sont prévenus, et la source est recalculée.
    pub fn set_active(&self, active: &[Platform], preferred: Platform) {
        let mut active: Vec<Platform> = Platform::ALL.into_iter().filter(|p| active.contains(p)).collect();
        if active.is_empty() {
            active.push(Platform::Deezer);
        }
        let mut g = self.inner.relock();
        if g.active == active && g.preferred == preferred {
            return;
        }
        g.active = active;
        g.preferred = preferred;
        let act = g.active.clone();
        g.srcs.retain(|p, _| act.contains(p));
        let plm = Self::platforms_msg(&g);
        for tx in g.exts.values() {
            let _ = tx.send(Out::Text(plm.clone()));
        }
        let before = g.platform;
        // Même si la source ne change pas, le champ `playlists` du message `platform` peut avoir changé.
        self.reselect(&mut g, None);
        if g.platform == before {
            let pm = Self::platform_msg(&g);
            for tx in g.exts.values().chain(g.mods.values()).chain(g.decks.values()) {
                let _ = tx.send(Out::Text(pm.clone()));
            }
            if !g.srcs.contains_key(&g.platform) && g.last_state.is_some() {
                g.last_state = None;
                g.last_state_at = None;
                let _ = self.events.send(Event::State(None));
            }
        }
    }

    fn status_msg(g: &Inner) -> String {
        json!({ "type": "status", "extension": !g.exts.is_empty() }).to_string()
    }

    fn broadcast_status(&self, g: &Inner) {
        let m = Self::status_msg(g);
        for tx in g.mods.values().chain(g.decks.values()) {
            let _ = tx.send(Out::Text(m.clone()));
        }
        let _ = self.events.send(Event::Status(Self::status_locked(g)));
    }

    /// Enregistre un client authentifié ; renvoie son identifiant, ou `None` si cette fonctionnalité est désactivée.
    pub fn register(&self, role: Role, tx: mpsc::UnboundedSender<Out>) -> Option<u64> {
        let mut g = self.inner.relock();
        let f = g.flags();
        if (role == Role::Mod && !f.minecraft_on()) || (role != Role::Mod && !f.deezer_on()) {
            return None;
        }
        g.next_id += 1;
        let id = g.next_id;
        match role {
            Role::Mod => {
                let _ = tx.send(Out::Text(Self::status_msg(&g)));
                let _ = tx.send(Out::Text(Self::platform_msg(&g)));
                if f.sync_on() {
                    if let Some(s) = &g.last_state {
                        let _ = tx.send(Out::Text(json!({ "type": "state", "state": s }).to_string()));
                    }
                    if g.lyrics.is_some() {
                        let _ = tx.send(Out::Text(Self::lyrics_msg(&g.lyrics)));
                    }
                }
                g.mods.insert(id, tx);
                let _ = self.events.send(Event::Status(Self::status_locked(&g)));
            }
            Role::Extension => {
                let _ = tx.send(Out::Text(Self::platform_msg(&g)));
                let _ = tx.send(Out::Text(Self::platforms_msg(&g)));
                if let Some(p) = &g.party_info {
                    let _ = tx.send(Out::Text(p.clone()));
                }
                g.exts.insert(id, tx);
                self.broadcast_status(&g);
            }
            Role::StreamDeck => {
                let _ = tx.send(Out::Text(Self::status_msg(&g)));
                let _ = tx.send(Out::Text(Self::platform_msg(&g)));
                let st = g.last_state.clone();
                let _ = tx.send(Out::Text(json!({ "type": "state", "state": st }).to_string()));
                let _ = tx.send(Out::Text(Self::features_msg(&g.features)));
                g.decks.insert(id, tx);
            }
        }
        Some(id)
    }

    pub fn unregister(&self, role: Role, id: u64) {
        let mut g = self.inner.relock();
        match role {
            Role::Mod => {
                g.mods.remove(&id);
                let _ = self.events.send(Event::Status(Self::status_locked(&g)));
            }
            Role::StreamDeck => {
                g.decks.remove(&id);
                g.deck_versions.remove(&id);
            }
            Role::Extension => {
                g.exts.remove(&id);
                g.ext_versions.remove(&id);
                if g.exts.is_empty() {
                    self.drop_state(&mut g);
                }
                self.broadcast_status(&g);
            }
        }
    }

    /// Version annoncée par une extension dans son `hello` (absente chez les anciennes extensions).
    pub fn note_extension_version(&self, id: u64, version: Option<&str>) {
        let v = version.map(str::trim).filter(|v| !v.is_empty() && v.len() <= 32 && v.chars().all(|c| c.is_ascii_digit() || c == '.')).unwrap_or("0.0.0");
        let mut g = self.inner.relock();
        if g.exts.contains_key(&id) {
            g.ext_versions.insert(id, v.to_string()); // lu par l'interface à chaque image : aucun message envoyé aux clients
        }
    }

    /// Version annoncée par un plugin Stream Deck dans son `hello` (absente chez l'ancien plugin).
    pub fn note_deck_version(&self, id: u64, version: Option<&str>) {
        let v = version.map(str::trim).filter(|v| !v.is_empty() && v.len() <= 32 && v.chars().all(|c| c.is_ascii_digit() || c == '.')).unwrap_or("0.0.0");
        let mut g = self.inner.relock();
        if g.decks.contains_key(&id) {
            g.deck_versions.insert(id, v.to_string());
        }
    }

    /// Demande aux extensions connectées de se recharger (elles relisent alors leurs fichiers : nouvelle version installée).
    pub fn reload_extensions(&self) {
        let g = self.inner.relock();
        for tx in g.exts.values() {
            let _ = tx.send(Out::Text(json!({ "type": "reload" }).to_string()));
        }
    }

    /// Message venant d'une extension : seuls certains types sont relayés au(x) mod(s).
    pub fn from_extension(&self, msg: Value) {
        self.ingest(msg, Origin::Extension);
    }

    /// Spotify officiel : un état (`None` = rien en lecture) ou un résultat de commande venant de l'API, sans passer par le navigateur.
    pub fn from_spotify_api(&self, state: Option<Value>) {
        let mut msg = json!({ "type": "state", "provider": "spotify", "state": state });
        if let Some(s) = msg["state"].as_object_mut() {
            s.insert("provider".into(), json!("spotify"));
        }
        self.ingest(msg, Origin::Api);
    }

    /// Résultat d'une commande exécutée par l'API Spotify (mêmes circuits que celui d'une extension).
    pub fn spotify_api_result(&self, id: &str, res: Result<(), String>) {
        let msg = match res {
            Ok(()) => json!({ "type": "result", "id": id, "ok": true }),
            Err(e) => json!({ "type": "result", "id": id, "ok": false, "error": e }),
        };
        self.ingest(msg, Origin::Api);
    }

    /// Active / désactive Spotify officiel. Activé : l'état Spotify de la page web est ignoré ; l'ancien état est oublié dans les deux sens.
    pub fn set_spotify_api(&self, on: bool, sink: Option<ApiSink>) {
        let mut g = self.inner.relock();
        let changed = g.spotify_api != on;
        g.spotify_api = on;
        g.api_sink = if on { sink } else { None };
        if changed && g.srcs.remove(&Platform::Spotify).is_some() {
            self.reselect(&mut g, Some(Platform::Spotify));
        }
    }

    /// Lecteur intégré : un état (`None` = rien en lecture) venant de la plateforme « Fichier local ».
    pub fn from_local(&self, state: Option<Value>) {
        let mut msg = json!({ "type": "state", "provider": "local", "state": state });
        if let Some(s) = msg["state"].as_object_mut() {
            s.insert("provider".into(), json!("local"));
        }
        self.ingest(msg, Origin::Local);
    }

    /// Résultat d'une commande exécutée par le lecteur intégré.
    pub fn local_result(&self, id: &str, res: Result<(), String>) {
        let msg = match res {
            Ok(()) => json!({ "type": "result", "id": id, "ok": true }),
            Err(e) => json!({ "type": "result", "id": id, "ok": false, "error": e }),
        };
        self.ingest(msg, Origin::Local);
    }

    /// Pochette web trouvée pour le titre en cours du lecteur intégré (utilisable par Discord, contrairement à l'image du fichier).
    /// Ignorée si le titre a changé entre-temps ou si l'adresse n'est pas autorisée.
    pub fn local_cover_web(&self, artist: &str, title: &str, url: &str) {
        if !crate::cover::allowed(url) {
            return;
        }
        let mut g = self.inner.relock();
        if !g.local {
            return;
        }
        let Some(src) = g.srcs.get_mut(&Platform::Local) else { return };
        let same = src.state.get("title").and_then(Value::as_str) == Some(title) && src.state.get("artist").and_then(Value::as_str) == Some(artist);
        if !same {
            return;
        }
        if let Some(o) = src.state.as_object_mut() {
            o.insert("coverWeb".into(), json!(url));
            // un fichier sans pochette intégrée affiche aussi celle trouvée en ligne
            if o.get("cover").and_then(Value::as_str).is_none_or(str::is_empty) {
                o.insert("cover".into(), json!(url));
            }
        }
        self.reselect(&mut g, Some(Platform::Local));
    }

    /// Active / désactive le lecteur intégré comme source de la plateforme « Fichier local ». Désactivé : son état est oublié.
    pub fn set_local(&self, on: bool, sink: Option<ApiSink>) {
        let mut g = self.inner.relock();
        let changed = g.local != on;
        g.local = on;
        g.local_sink = if on { sink } else { None };
        if changed && g.srcs.remove(&Platform::Local).is_some() {
            self.reselect(&mut g, Some(Platform::Local));
        }
    }

    pub fn spotify_api_on(&self) -> bool {
        self.inner.relock().spotify_api
    }

    fn ingest(&self, msg: Value, origin: Origin) {
        let Some(t) = msg.get("type").and_then(Value::as_str) else { return };
        if !matches!(t, "state" | "playlists" | "tracks" | "result") {
            return;
        }
        let mut g = self.inner.relock();
        let allowed = match origin {
            Origin::Api => g.flags().running && g.spotify_api,
            Origin::Local => g.flags().running && g.local,
            Origin::Extension => g.flags().deezer_on(),
        };
        if !allowed {
            return;
        }
        if t == "state" {
            let st = msg.get("state").cloned().filter(|s| !s.is_null());
            // Plateforme concernée : celle de l'état ; un état vide porte son `provider` (ancienne extension : la source en cours).
            let p = match &st {
                Some(s) => Platform::of_state(s),
                None => msg.get("provider").and_then(Value::as_str).and_then(Platform::from_id).unwrap_or(g.platform),
            };
            // Plateforme désactivée : ignorée (jamais mélangée, jamais affichée).
            if !g.active.contains(&p) {
                return;
            }
            // « Fichier local » : seul le lecteur intégré en est la source (jamais une extension), et il ne parle que pour lui.
            if (p == Platform::Local) != (origin == Origin::Local) {
                return;
            }
            // Spotify officiel actif : seule l'API fait foi ; la page web ne s'y mêle pas (et inversement).
            if p == Platform::Spotify && g.spotify_api && origin != Origin::Api {
                return;
            }
            let now = Instant::now();
            match st {
                Some(mut s) => {
                    compensate(&mut s);
                    let playing = s.get("playing").and_then(Value::as_bool).unwrap_or(false);
                    let was = g.srcs.get(&p).map(|x| (x.playing, x.playing_since));
                    let since = match (playing, was) {
                        (true, Some((true, since))) => since,
                        (true, _) => Some(now),
                        _ => None,
                    };
                    // mode aléatoire changé : Deezer a réordonné sa liste de lecture, celle qu'on garde n'est plus la bonne
                    if p == Platform::Deezer && g.srcs.get(&p).is_some_and(|x| x.state.get("shuffle") != s.get("shuffle")) {
                        g.gui_tracks.remove("0");
                    }
                    g.srcs.insert(p, Src { state: s, at: now, playing, playing_since: since });
                }
                None => {
                    g.srcs.remove(&p);
                }
            }
            self.reselect(&mut g, Some(p));
            return;
        }
        let text = msg.to_string();
        if t == "playlists" {
            g.gui_playlists = msg.get("items").cloned();
        } else if t == "tracks"
            && let (Some(pid), Some(items)) = (msg.get("playlistId").and_then(Value::as_str), msg.get("items")) {
                if g.gui_tracks.len() >= 64 {
                    g.gui_tracks.clear();
                }
                g.gui_tracks.insert(pid.to_string(), items.clone());
            }
        if t == "result" {
            let id = msg.get("id").and_then(Value::as_str).unwrap_or("");
            // Résultat d'une commande Stream Deck : renvoyé uniquement aux Stream Deck (préfixe retiré).
            if let Some(orig) = id.strip_prefix("sd-") {
                let mut m = msg.clone();
                m["id"] = json!(orig);
                let m = m.to_string();
                for tx in g.decks.values() {
                    let _ = tx.send(Out::Text(m.clone()));
                }
                return;
            }
            // Les résultats de commandes de l'interface graphique ("gui-…") ne concernent pas le mod : on les garde pour l'interface.
            if id.starts_with("gui-") {
                if g.gui_results.len() >= 64 {
                    g.gui_results.clear();
                }
                let ok = msg.get("ok").and_then(Value::as_bool).unwrap_or(false);
                let err = msg.get("error").and_then(Value::as_str).unwrap_or("échec").to_string();
                g.gui_results.insert(id.to_string(), if ok { Ok(()) } else { Err(err) });
                return;
            }
        }
        for tx in g.mods.values() {
            let _ = tx.send(Out::Text(text.clone()));
        }
    }

    /// Efface TOUS les états musicaux (plus d'extension, services arrêtés, jeton changé) et prévient les clients.
    fn drop_state(&self, g: &mut Inner) {
        g.srcs.clear();
        g.last_state = None;
        g.last_state_at = None;
        g.lyrics = None;
        g.gui_playlists = None;
        g.gui_tracks.clear();
        let preferred = if g.active.contains(&g.preferred) { g.preferred } else { g.active[0] };
        if g.platform != preferred {
            g.platform = preferred;
            let pm = Self::platform_msg(g);
            for tx in g.mods.values().chain(g.decks.values()) {
                let _ = tx.send(Out::Text(pm.clone()));
            }
            let _ = self.events.send(Event::Source(preferred));
        }
        let m = json!({ "type": "state", "state": null }).to_string();
        for tx in g.decks.values() {
            let _ = tx.send(Out::Text(m.clone()));
        }
        if g.flags().sync_on() {
            for tx in g.mods.values() {
                let _ = tx.send(Out::Text(m.clone()));
            }
        }
        let _ = self.events.send(Event::State(None));
    }

    /// Applique de nouveaux interrupteurs : ferme réellement les connexions des fonctionnalités désactivées.
    pub fn set_flags(&self, new: Flags) {
        let mut g = self.inner.relock();
        let old = g.flags();
        if old == new && g.flags.is_some() {
            return;
        }
        g.flags = Some(new);
        if old.deezer_on() && !new.deezer_on() {
            let mut closing: Vec<_> = g.exts.drain().collect();
            closing.extend(g.decks.drain());
            for (_, tx) in closing {
                let _ = tx.send(Out::Close(4503, "disabled"));
            }
            self.drop_state(&mut g);
        }
        if old.minecraft_on() && !new.minecraft_on() {
            for (_, tx) in g.mods.drain() {
                let _ = tx.send(Out::Close(4503, "disabled"));
            }
        }
        if old.sync_on() != new.sync_on() {
            let m = if new.sync_on() {
                g.last_state.as_ref().map(|s| json!({ "type": "state", "state": s }).to_string())
            } else {
                Some(json!({ "type": "state", "state": null }).to_string())
            };
            if let Some(m) = m {
                for tx in g.mods.values() {
                    let _ = tx.send(Out::Text(m.clone()));
                }
            }
        }
        self.broadcast_status(&g);
    }

    /// Ferme toutes les connexions (ex. jeton régénéré : les clients doivent se ré-authentifier).
    pub fn disconnect_all(&self) {
        let mut g = self.inner.relock();
        let mut all: Vec<_> = g.exts.drain().collect();
        all.extend(g.mods.drain());
        all.extend(g.decks.drain());
        for (_, tx) in all {
            let _ = tx.send(Out::Close(4503, "restart"));
        }
        self.drop_state(&mut g);
        self.broadcast_status(&g);
    }

    pub fn set_bridge_error(&self, e: Option<String>) {
        self.inner.relock().bridge_error = e;
    }

    pub fn view(&self) -> View {
        let g = self.inner.relock();
        View {
            flags: g.flags(),
            status: Self::status_locked(&g),
            state: g.last_state.clone(),
            platform: g.platform,
            active: g.active.clone(),
            spotify_app: g.spotify_api,
            state_age_ms: g.last_state_at.map(|t| t.elapsed().as_millis()).unwrap_or(0),
            lyrics: g.lyrics.clone(),
            bridge_error: g.bridge_error.clone(),
        }
    }

    /// Prépare une commande pour l'extension : `provider` indique l'onglet visé. Les playlists et le lancement d'un titre précis
    /// sont propres à Deezer (actif ou non, quelle que soit la source du moment) ; les autres commandes vont à la SOURCE en cours.
    /// Les commandes de cette plateforme partent-elles vers l'API Spotify (et non vers l'extension) ?
    fn via_api(g: &Inner, provider: Platform) -> bool {
        (provider == Platform::Spotify && g.spotify_api && g.api_sink.is_some()) || (provider == Platform::Local && g.local && g.local_sink.is_some())
    }

    /// Fonction qui exécute les commandes de cette plateforme quand elle ne passe pas par une extension.
    fn sink_for(g: &Inner, provider: Platform) -> Option<&ApiSink> {
        match provider {
            Platform::Spotify => g.api_sink.as_ref(),
            Platform::Local => g.local_sink.as_ref(),
            _ => None,
        }
    }

    /// Envoie une commande déjà validée et routée : à l'API Spotify ou à toutes les extensions.
    fn deliver(g: &Inner, cmd: &Value) {
        let provider = cmd.get("provider").and_then(Value::as_str).and_then(Platform::from_id);
        if provider.is_some_and(|p| Self::via_api(g, p)) {
            if let (Some(sink), Some(id)) = (provider.and_then(|p| Self::sink_for(g, p)), cmd.get("id").and_then(Value::as_str)) {
                sink(id, cmd);
            }
            return;
        }
        let text = cmd.to_string();
        for tx in g.exts.values() {
            let _ = tx.send(Out::Text(text.clone()));
        }
    }

    fn route(g: &Inner, msg: &mut Value) -> Result<(), &'static str> {
        let provider = if msg.get("action").and_then(Value::as_str) == Some("openTrack") {
            // la plateforme visée est dans la commande ; Spotify n'accepte un titre précis que par l'API officielle (compte)
            let p = msg.get("provider").and_then(Value::as_str).and_then(Platform::from_id).ok_or("unsupported_platform")?;
            if !g.active.contains(&p) || (p == Platform::Spotify && !Self::via_api(g, p)) {
                return Err("unsupported_platform");
            }
            p
        } else if is_playlist_action(msg) {
            if !g.active.contains(&Platform::Deezer) {
                return Err("unsupported_platform");
            }
            Platform::Deezer
        } else {
            g.platform
        };
        msg["provider"] = json!(provider.id());
        if Self::via_api(g, provider) {
            return Ok(());
        }
        if g.exts.is_empty() {
            return Err("extension_offline");
        }
        Ok(())
    }

    /// Commande venue de l'interface graphique (lecture / pause / suivant / précédent / volume / position / playlists).
    /// Renvoie l'identifiant de la commande ; son résultat (ou l'échec côté extension) se lit avec [`Hub::gui_result`].
    pub fn gui_request(&self, mut msg: Value) -> Result<String, &'static str> {
        let mut g = self.inner.relock();
        let api_source = g.flags().running && Self::via_api(&g, g.platform);
        if !g.flags().deezer_on() && !api_source {
            return Err("communication Deezer désactivée");
        }
        // « suivant » / « précédent » : un second ordre identique en moins de 400 ms est un double déclenchement (clic compté
        // deux fois) : ignoré, sinon deux titres seraient sautés d'un coup.
        if let Some(a) = msg.get("action").and_then(Value::as_str).filter(|a| matches!(*a, "next" | "prev")) {
            let now = std::time::Instant::now();
            if g.last_skip.as_ref().is_some_and(|(k, t)| k == a && now.duration_since(*t) < std::time::Duration::from_millis(400)) {
                return Ok(String::new());
            }
            g.last_skip = Some((a.to_string(), now));
        }
        g.gui_cmds += 1;
        let id = format!("gui-{}-{}", run_tag(), g.gui_cmds);
        msg["type"] = json!("cmd");
        msg["id"] = json!(id);
        if !validate_command(&msg) {
            return Err("commande invalide");
        }
        match Self::route(&g, &mut msg) {
            Ok(()) => {}
            Err("extension_offline") => return Err(crate::i18n::ts("Navigateur non connecté")),
            Err("unsupported_platform") if msg.get("action").and_then(Value::as_str) == Some("openTrack") => {
                return Err(crate::i18n::ts("Lancement du titre impossible sur cette plateforme (extension ou compte Spotify requis)"));
            }
            Err("unsupported_platform") => return Err(crate::i18n::ts("Deezer n'est pas activé")),
            Err(e) => return Err(e),
        }
        Self::deliver(&g, &msg);
        Ok(id)
    }

    pub fn command_from_gui(&self, msg: Value) -> Result<(), &'static str> {
        self.gui_request(msg).map(|_| ())
    }

    /// Lecture / pause selon l'état AFFICHÉ de la source (ordre explicite, jamais « inverser » : un inverseur envoyé deux fois
    /// de suite, ou sur un état périmé, annulait le premier).
    pub fn toggle_from_gui(&self) -> Result<(), &'static str> {
        let playing = self.inner.relock().last_state.as_ref().and_then(|s| s.get("playing")).and_then(Value::as_bool).unwrap_or(false);
        self.command_from_gui(json!({ "action": if playing { "pause" } else { "play" } }))
    }

    /// Résultat d'une commande de l'interface (None = pas encore de réponse).
    pub fn gui_result(&self, id: &str) -> Option<Result<(), String>> {
        self.inner.relock().gui_results.get(id).cloned()
    }

    /// Dernières playlists reçues de Deezer (tableau JSON `[{id,title,cover,count}]`), s'il y en a.
    /// Oublie les playlists et titres mémorisés (bouton « Réessayer » de la fenêtre des playlists).
    pub fn clear_gui_cache(&self) {
        let mut g = self.inner.relock();
        g.gui_playlists = None;
        g.gui_tracks.clear();
    }

    /// Oublie les titres gardés pour une liste : ils seront redemandés à Deezer.
    pub fn forget_gui_tracks(&self, playlist_id: &str) {
        self.inner.relock().gui_tracks.remove(playlist_id);
    }

    pub fn gui_playlists(&self) -> Option<Value> {
        self.inner.relock().gui_playlists.clone()
    }

    pub fn gui_tracks(&self, playlist_id: &str) -> Option<Value> {
        self.inner.relock().gui_tracks.get(playlist_id).cloned()
    }

    /// Commande venant d'un mod : validée puis transmise aux extensions.
    pub fn from_mod(&self, from: u64, msg: Value) {
        if msg.get("type").and_then(Value::as_str) != Some("cmd") {
            return;
        }
        let g = self.inner.relock();
        let reply = |error: &str| {
            if let Some(tx) = g.mods.get(&from) {
                let _ = tx.send(Out::Text(
                    json!({ "type": "result", "id": msg.get("id"), "ok": false, "error": error }).to_string(),
                ));
            }
        };
        if !validate_command(&msg) {
            return reply("invalid_command");
        }
        let mut out = msg.clone();
        if let Err(e) = Self::route(&g, &mut out) {
            return reply(e);
        }
        Self::deliver(&g, &out);
    }

    /// Commande venant du plugin Stream Deck : mêmes règles que le mod, mais sans playlists ni lancement de titre précis.
    pub fn from_deck(&self, from: u64, msg: Value) {
        match msg.get("type").and_then(Value::as_str) {
            Some("set") => return self.deck_set(from, &msg),
            Some("deck") => return self.deck_op(from, &msg),
            _ => {}
        }
        if msg.get("type").and_then(Value::as_str) != Some("cmd") {
            return;
        }
        let g = self.inner.relock();
        let reply = |error: &str| {
            if let Some(tx) = g.decks.get(&from) {
                let _ = tx.send(Out::Text(
                    json!({ "type": "result", "id": msg.get("id"), "ok": false, "error": error }).to_string(),
                ));
            }
        };
        if !validate_command(&msg) || is_playlist_action(&msg) || msg.get("action").and_then(Value::as_str) == Some("getPlaylists") {
            return reply("invalid_command");
        }
        let mut out = msg.clone();
        if let Err(e) = Self::route(&g, &mut out) {
            return reply(e);
        }
        let is_volume = msg.get("action").and_then(Value::as_str) == Some("volume");
        // Identifiant préfixé : le résultat revient uniquement aux Stream Deck.
        let id = msg.get("id").and_then(Value::as_str).unwrap_or("0");
        out["id"] = json!(format!("sd-{}", id.chars().take(40).collect::<String>()));
        Self::deliver(&g, &out);
        drop(g);
        if is_volume {
            self.flash_volume(); // l'overlay montre le volume qui change (voir `volume_flash`)
        }
    }

    fn features_msg(f: &serde_json::Map<String, Value>) -> String {
        json!({ "type": "features", "features": f }).to_string()
    }

    /// Installe la fonction qui exécute une action demandée par une touche de PhoneBox (fournie par le gestionnaire).
    pub fn set_action_handler(&self, h: ActionHandler) {
        self.inner.relock().action_handler = Some(h);
    }

    pub fn run_action(&self, id: &str) -> Result<(), String> {
        // Le verrou du hub n'est PAS tenu pendant l'appel : le gestionnaire republie son état.
        let h = self.inner.relock().action_handler.clone();
        h.ok_or_else(|| "unavailable".to_string()).and_then(|h| h(id))
    }

    /// Installe la fonction qui applique un réglage riche demandé par le Stream Deck (fournie par le gestionnaire).
    pub fn set_deck_handler(&self, h: DeckHandler) {
        self.inner.relock().deck_handler = Some(h);
    }

    /// `{"type":"deck","id":…,"op":…,…}` : réglage riche (plateforme, option d'overlay, taille, style, action de l'interface).
    fn deck_op(&self, from: u64, msg: &Value) {
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let (handler, tx) = {
            let g = self.inner.relock();
            (g.deck_handler.clone(), g.decks.get(&from).cloned())
        };
        let Some(tx) = tx else { return };
        // Le verrou du hub n'est PAS tenu pendant l'appel : le gestionnaire republie l'état des touches.
        let res = match handler {
            Some(h) => h(msg),
            None => Err("unavailable".to_string()),
        };
        let m = match res {
            Ok(()) => json!({ "type": "result", "id": id, "ok": true }),
            Err(e) => json!({ "type": "result", "id": id, "ok": false, "error": e }),
        };
        let _ = tx.send(Out::Text(m.to_string()));
    }

    /// Fonction appelée quand l'interface doit se redessiner tout de suite (demande du Stream Deck, volume…).
    pub fn set_waker(&self, f: std::sync::Arc<dyn Fn() + Send + Sync>) {
        self.inner.relock().waker = Some(f);
    }

    fn wake(&self) {
        let w = self.inner.relock().waker.clone();
        if let Some(w) = w {
            w();
        }
    }

    /// Demande à l'interface graphique de faire quelque chose (ouvrir les playlists, déplacer l'overlay).
    pub fn push_ui_request(&self, r: UiRequest) {
        self.inner.relock().ui_requests.push_back(r);
        self.wake();
    }

    /// Demandes en attente (vidées à chaque appel) : lues par la fenêtre principale à chaque image.
    pub fn take_ui_requests(&self) -> Vec<UiRequest> {
        self.inner.relock().ui_requests.drain(..).collect()
    }

    /// Le volume vient d'être changé depuis le Stream Deck : l'overlay doit l'afficher un instant.
    /// Fait apparaître la barre de volume de l'overlay pendant `VOLUME_FLASH`.
    pub fn flash_volume(&self) {
        self.inner.relock().volume_flash = Some(std::time::Instant::now());
        self.wake();
    }

    pub fn volume_flash(&self) -> bool {
        self.inner.relock().volume_flash.is_some_and(|t| t.elapsed() < VOLUME_FLASH)
    }

    /// Installe la fonction qui applique un interrupteur demandé par le Stream Deck (fournie par le gestionnaire).
    pub fn set_feature_handler(&self, h: FeatureHandler) {
        self.inner.relock().feature_handler = Some(h);
    }

    /// Publie l'état des interrupteurs ; les Stream Deck connectés sont prévenus s'il a changé.
    pub fn set_features(&self, f: serde_json::Map<String, Value>) {
        let mut g = self.inner.relock();
        if g.features == f {
            return;
        }
        g.features = f;
        let m = Self::features_msg(&g.features);
        for tx in g.decks.values() {
            let _ = tx.send(Out::Text(m.clone()));
        }
    }

    /// `{"type":"set","id":…,"feature":"overlay","value":true}` (value absent = inverser) : un interrupteur de « Fonctionnalités ».
    fn deck_set(&self, from: u64, msg: &Value) {
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let feature = msg.get("feature").and_then(Value::as_str).unwrap_or("");
        let value = match msg.get("value") {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err("invalid_command"),
        };
        let (handler, tx) = {
            let g = self.inner.relock();
            (g.feature_handler.clone(), g.decks.get(&from).cloned())
        };
        let Some(tx) = tx else { return };
        let reply = |res: Result<(), String>| {
            let m = match res {
                Ok(()) => json!({ "type": "result", "id": id, "ok": true }),
                Err(e) => json!({ "type": "result", "id": id, "ok": false, "error": e }),
            };
            let _ = tx.send(Out::Text(m.to_string()));
        };
        if !FEATURE_IDS.contains(&feature) {
            return reply(Err("invalid_command".into()));
        }
        let value = match value {
            Ok(v) => v,
            Err(e) => return reply(Err(e.into())),
        };
        match handler {
            // Le verrou du hub n'est PAS tenu pendant l'appel : le gestionnaire republie les interrupteurs.
            Some(h) => reply(h(feature, value)),
            None => reply(Err("unavailable".into())),
        }
    }

    pub fn set_discord_connected(&self, on: bool) {
        let mut g = self.inner.relock();
        g.discord_links = usize::from(on);
        if g.discord != on {
            g.discord = on;
            let _ = self.events.send(Event::Status(Self::status_locked(&g)));
        }
    }

    /// Une connexion Discord s'ouvre (`up`) ou se ferme. Plusieurs peuvent coexister (une par application Discord) : l'état
    /// « Discord connecté » est vrai tant qu'au moins une est ouverte.
    pub fn discord_link(&self, up: bool) {
        let mut g = self.inner.relock();
        g.discord_links = if up { g.discord_links + 1 } else { g.discord_links.saturating_sub(1) };
        let on = g.discord_links > 0;
        if g.discord != on {
            g.discord = on;
            let _ = self.events.send(Event::Status(Self::status_locked(&g)));
        }
    }

    /// Paroles du morceau en cours (clé, lignes), sans copier tout l'état.
    pub fn lyrics(&self) -> Option<(String, std::sync::Arc<crate::lyrics::Lines>)> {
        self.inner.relock().lyrics.clone()
    }

    pub fn last_state(&self) -> Option<Value> {
        self.inner.relock().last_state.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deck_version_is_tracked() {
        let h = Hub::new();
        assert_eq!(h.status().deck_version, None);
        let (tx, _rx) = mpsc::unbounded_channel();
        let id = h.register(Role::StreamDeck, tx).unwrap();
        h.note_deck_version(id, None);
        assert_eq!(h.status().deck_version.as_deref(), Some("0.0.0"));
        h.note_deck_version(id, Some("1.1.0"));
        assert_eq!(h.status().deck_version.as_deref(), Some("1.1.0"));
        h.note_deck_version(id, Some("<x>"));
        assert_eq!(h.status().deck_version.as_deref(), Some("0.0.0"));
        h.unregister(Role::StreamDeck, id);
        assert_eq!(h.status().deck_version, None);
    }

    #[test]
    fn extension_version_is_tracked_and_lowest_wins() {
        let h = Hub::new();
        assert_eq!(h.status().extension_version, None);
        let (tx, _rx) = mpsc::unbounded_channel();
        let (tx2, _rx2) = mpsc::unbounded_channel();
        let a = h.register(Role::Extension, tx).unwrap();
        let b = h.register(Role::Extension, tx2).unwrap();
        h.note_extension_version(a, Some("1.10.0"));
        assert_eq!(h.status().extension_version.as_deref(), Some("1.10.0"));
        h.note_extension_version(b, None);
        assert_eq!(h.status().extension_version.as_deref(), Some("0.0.0"), "inconnue = ancienne");
        h.note_extension_version(b, Some("<script>"));
        assert_eq!(h.status().extension_version.as_deref(), Some("0.0.0"), "valeur invalide ignorée");
        h.unregister(Role::Extension, b);
        assert_eq!(h.status().extension_version.as_deref(), Some("1.10.0"));
    }

    #[test]
    fn command_whitelist() {
        assert!(validate_command(&json!({"action":"play"})));
        assert!(validate_command(&json!({"action":"seek","seconds":12.5})));
        assert!(!validate_command(&json!({"action":"seek","seconds":-1})));
        assert!(!validate_command(&json!({"action":"seek","seconds":86400})));
        assert!(validate_command(&json!({"action":"volume","value":0.5})));
        assert!(!validate_command(&json!({"action":"volume","value":1.5})));
        assert!(validate_command(&json!({"action":"playTrack","trackId":"12345"})));
        assert!(!validate_command(&json!({"action":"playTrack","trackId":"12a45"})));
        assert!(!validate_command(&json!({"action":"playTrack","trackId":12345})));
        let open = |v: Value| validate_command(&v);
        assert!(open(json!({"action":"openTrack","provider":"youtube","trackId":"dQw4w9WgXcQ","seconds":12.5})));
        assert!(open(json!({"action":"openTrack","provider":"spotify","trackId":"4uLU6hMCjMI75M1A2tKUQC"})));
        assert!(!open(json!({"action":"openTrack","provider":"youtube","trackId":"4uLU6hMCjMI75M1A2tKUQC"})), "mauvaise forme pour la plateforme");
        assert!(!open(json!({"action":"openTrack","provider":"youtube","trackId":"dQw4w9WgXc&"})));
        assert!(!open(json!({"action":"openTrack","provider":"deezer","trackId":"123"})));
        assert!(!open(json!({"action":"openTrack","provider":"youtube","trackId":"dQw4w9WgXcQ","seconds":-1})));
        assert!(!open(json!({"action":"openTrack","provider":"youtube","trackId":"dQw4w9WgXcQ","seconds":"3"})));
        assert!(validate_command(&json!({"action":"playPlaylist","playlistId":"9"})));
        assert!(validate_command(&json!({"action":"playPlaylist","playlistId":"9","trackId":"7"})));
        assert!(!validate_command(&json!({"action":"playPlaylist","playlistId":"9","trackId":"x"})));
        assert!(validate_command(&json!({"action":"playPlaylist","playlistId":"9","shuffle":true})));
        assert!(!validate_command(&json!({"action":"playPlaylist","playlistId":"9","shuffle":"oui"})));
        assert!(!validate_command(&json!({"action":"playPlaylist","playlistId":"9","trackId":"7","shuffle":true})));
        assert!(validate_command(&json!({"action":"getTracks","playlistId":"9"})));
        assert!(!validate_command(&json!({"action":"rm -rf"})));
        assert!(!validate_command(&json!({"action":"constructor"})));
        assert!(!validate_command(&json!({})));
    }

    fn st(p: &str, title: &str, playing: bool) -> Value {
        json!({"type":"state","state":{"provider":p,"title":title,"artist":"A","playing":playing,"position":1.0,"duration":100.0}})
    }

    fn title_of(h: &Hub) -> String {
        h.view().state.and_then(|s| s["title"].as_str().map(String::from)).unwrap_or_default()
    }

    #[test]
    fn source_follows_the_platform_that_started_playing_last() {
        let h = Hub::new();
        h.set_active(&[Platform::Deezer, Platform::Spotify], Platform::Deezer);
        h.from_extension(st("deezer", "D", true));
        assert_eq!((h.platform(), title_of(&h).as_str()), (Platform::Deezer, "D"));
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.from_extension(st("spotify", "S", true));
        assert_eq!((h.platform(), title_of(&h).as_str()), (Platform::Spotify, "S"), "la dernière lancée devient la source");
        // les mises à jour régulières de l'autre plateforme ne font pas osciller la source
        for _ in 0..3 {
            h.from_extension(st("deezer", "D", true));
            h.from_extension(st("spotify", "S", true));
        }
        assert_eq!(h.platform(), Platform::Spotify, "source stable");
        // la source se met en pause : l'autre qui joue prend le relais
        h.from_extension(st("spotify", "S", false));
        assert_eq!((h.platform(), title_of(&h).as_str()), (Platform::Deezer, "D"));
        // tout en pause : la source courante reste affichée (pas de retour en arrière sans raison)
        h.from_extension(st("deezer", "D", false));
        assert_eq!(h.platform(), Platform::Deezer);
        // une plateforme non activée est ignorée
        h.from_extension(st("youtube", "Y", true));
        assert_eq!(h.platform(), Platform::Deezer);
        assert_eq!(title_of(&h), "D");
    }

    #[test]
    fn removing_a_platform_drops_its_state_and_falls_back() {
        let h = Hub::new();
        h.set_active(&[Platform::Deezer, Platform::Spotify], Platform::Deezer);
        h.from_extension(st("spotify", "S", true));
        assert_eq!(h.platform(), Platform::Spotify);
        h.set_active(&[Platform::Deezer], Platform::Deezer);
        assert_eq!(h.platform(), Platform::Deezer);
        assert!(h.view().state.is_none(), "l'état de la plateforme retirée disparaît");
        assert_eq!(h.view().active, vec![Platform::Deezer]);
    }

    #[test]
    fn extension_latency_is_compensated_but_only_within_bounds() {
        let h = Hub::new();
        let mut m = st("deezer", "D", true);
        m["state"]["position"] = json!(10.0);
        m["state"]["ts"] = json!(wall_ms() - 2000.0);
        h.from_extension(m);
        let p = h.view().state.unwrap()["position"].as_f64().unwrap();
        assert!((11.9..12.6).contains(&p), "2 s de latence rattrapées : {p}");
        // horodatage absurde (futur, ou plus de 10 s) : position inchangée
        for ts in [wall_ms() + 60_000.0, wall_ms() - 60_000.0] {
            let mut m = st("deezer", "D", true);
            m["state"]["position"] = json!(10.0);
            m["state"]["ts"] = json!(ts);
            h.from_extension(m);
            assert_eq!(h.view().state.unwrap()["position"].as_f64(), Some(10.0));
        }
        // en pause : jamais de rattrapage
        let mut m = st("deezer", "D", false);
        m["state"]["position"] = json!(10.0);
        m["state"]["ts"] = json!(wall_ms() - 2000.0);
        h.from_extension(m);
        assert_eq!(h.view().state.unwrap()["position"].as_f64(), Some(10.0));
    }

    #[test]
    fn double_fired_skip_is_dropped_but_other_commands_and_later_skips_pass() {
        let h = Hub::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        h.register(Role::Extension, tx).unwrap();
        while rx.try_recv().is_ok() {}
        h.command_from_gui(json!({"action":"next"})).unwrap();
        h.command_from_gui(json!({"action":"next"})).unwrap();
        h.command_from_gui(json!({"action":"prev"})).unwrap();
        let mut sent = Vec::new();
        while let Ok(Out::Text(t)) = rx.try_recv() {
            sent.push(serde_json::from_str::<Value>(&t).unwrap()["action"].as_str().unwrap().to_string());
        }
        assert_eq!(sent, vec!["next", "prev"], "le second « suivant » immédiat est ignoré");
        std::thread::sleep(std::time::Duration::from_millis(450));
        h.command_from_gui(json!({"action":"next"})).unwrap();
        assert!(matches!(rx.try_recv(), Ok(Out::Text(_))), "un nouveau saut volontaire passe");
    }

    #[test]
    fn commands_are_routed_to_the_source_and_playlists_to_deezer() {
        let h = Hub::new();
        h.set_active(&[Platform::Deezer, Platform::Spotify], Platform::Deezer);
        let (tx, mut rx) = mpsc::unbounded_channel();
        h.register(Role::Extension, tx).unwrap();
        while rx.try_recv().is_ok() {}
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.from_extension(st("spotify", "S", true));
        while rx.try_recv().is_ok() {}
        h.command_from_gui(json!({"action":"next"})).unwrap();
        let Ok(Out::Text(t)) = rx.try_recv() else { panic!("commande non transmise") };
        let v: Value = serde_json::from_str(&t).unwrap();
        assert_eq!((v["action"].as_str(), v["provider"].as_str()), (Some("next"), Some("spotify")), "{v}");
        // playlists : toujours Deezer, même quand Spotify est la source affichée
        h.command_from_gui(json!({"action":"getPlaylists"})).unwrap();
        let Ok(Out::Text(t)) = rx.try_recv() else { panic!("commande non transmise") };
        let v: Value = serde_json::from_str(&t).unwrap();
        assert_eq!((v["action"].as_str(), v["provider"].as_str()), (Some("getPlaylists"), Some("deezer")), "{v}");
        // Deezer désactivé : refus clair
        h.set_active(&[Platform::Spotify], Platform::Spotify);
        assert!(h.command_from_gui(json!({"action":"getPlaylists"})).is_err());
    }

    #[test]
    fn platform_message_tells_the_mod_when_playlists_stay_available() {
        let h = Hub::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        h.register(Role::Mod, tx).unwrap();
        let mut got = Vec::new();
        while let Ok(Out::Text(t)) = rx.try_recv() {
            got.push(serde_json::from_str::<Value>(&t).unwrap());
        }
        assert!(got.iter().any(|m| m == &json!({"type":"platform","platform":"deezer"})), "Deezer seul : message historique inchangé {got:?}");
        h.set_active(&[Platform::Deezer, Platform::Spotify], Platform::Spotify);
        let mut got = Vec::new();
        while let Ok(Out::Text(t)) = rx.try_recv() {
            got.push(serde_json::from_str::<Value>(&t).unwrap());
        }
        assert!(got.iter().any(|m| m["platform"] == "spotify" && m["playlists"] == true), "{got:?}");
    }
}

#[cfg(test)]
mod live_position_tests {
    use super::live_position;
    use serde_json::json;

    #[test]
    fn follows_the_playback_rate_and_stays_in_bounds() {
        let st = |playing: bool, rate: f64| json!({"position": 10.0, "duration": 100.0, "playing": playing, "rate": rate});
        assert_eq!(live_position(&st(true, 2.0), 3000), 16.0, "à ×2, trois secondes en valent six");
        assert_eq!(live_position(&st(true, 1.0), 3000), 13.0);
        assert_eq!(live_position(&st(false, 2.0), 3000), 10.0, "en pause rien n'avance");
        assert_eq!(live_position(&st(true, 2.0), 600_000), 100.0, "jamais au-delà de la durée");
        assert_eq!(live_position(&json!({"position": -4.0}), 0), 0.0);
    }
}
