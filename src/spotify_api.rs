//! Spotify « officiel » (optionnel) : connexion par compte (OAuth PKCE) et lecture via l'API Web de Spotify, sans dépendre de la
//! page web. Utile à ceux qui écoutent avec l'application Spotify. Lecture seule + commandes de lecture ; jamais de mot de passe :
//! seul un jeton révocable est conservé, dans un fichier privé du dossier de configuration.
//!
//! Il faut un « Client ID » : chacun crée sa propre application sur developer.spotify.com (gratuit) et y déclare l'adresse de
//! retour [`redirect_uri`]. Les commandes (pause, suivant, volume…) exigent un compte Premium (règle de Spotify).

use crate::state::Hub;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Notify;

pub const REDIRECT_PORT: u16 = 47655;
/// `playlist-read-*` : liste et contenu des playlists (onglet Spotify du menu Playlists) ; `user-read-private` : type d'abonnement.
const SCOPES: &str = "user-read-playback-state user-modify-playback-state user-read-currently-playing playlist-read-private playlist-read-collaborative user-read-private";
const AUTH_FILE: &str = "spotify-auth.json";

pub fn redirect_uri() -> String {
    format!("http://127.0.0.1:{REDIRECT_PORT}/callback")
}

/// Un Client ID Spotify : 32 caractères hexadécimaux.
pub fn valid_client_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Clone)]
pub struct Endpoints {
    pub accounts: String,
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self { accounts: "https://accounts.spotify.com".into(), api: "https://api.spotify.com".into() }
    }
}

// ---------- PKCE ----------

pub(crate) fn b64url(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

pub fn new_verifier() -> String {
    use rand::RngCore;
    let mut b = [0u8; 48];
    rand::thread_rng().fill_bytes(&mut b);
    b64url(&b) // 64 caractères
}

pub fn pkce_challenge(verifier: &str) -> String {
    use sha2::{Digest, Sha256};
    b64url(&Sha256::digest(verifier.as_bytes()))
}

pub(crate) fn urlenc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

pub(crate) fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", urlenc(k), urlenc(v))).collect::<Vec<_>>().join("&")
}

pub fn authorize_url(ep: &Endpoints, client_id: &str, challenge: &str, state: &str) -> String {
    format!(
        "{}/authorize?{}",
        ep.accounts,
        form(&[
            ("client_id", client_id),
            ("response_type", "code"),
            ("redirect_uri", &redirect_uri()),
            ("code_challenge_method", "S256"),
            ("code_challenge", challenge),
            ("state", state),
            ("scope", SCOPES),
        ])
    )
}

// ---------- jetons ----------

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
    /// Secondes Unix.
    pub expires_at: u64,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tokens(***)") // jamais dans un journal
    }
}

pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn auth_path(dir: &Path) -> PathBuf {
    dir.join(AUTH_FILE)
}

pub fn load_tokens(dir: &Path) -> Option<Tokens> {
    serde_json::from_str(&std::fs::read_to_string(auth_path(dir)).ok()?).ok()
}

pub fn save_tokens(dir: &Path, t: &Tokens) -> std::io::Result<()> {
    crate::config::write_private(&auth_path(dir), &serde_json::to_string(t).unwrap_or_default())
}

pub fn forget_tokens(dir: &Path) {
    let _ = std::fs::remove_file(auth_path(dir));
}

/// Réponse du service de jetons → jetons (le jeton de renouvellement peut rester l'ancien).
fn parse_tokens(body: &str, old_refresh: Option<&str>) -> Result<Tokens, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| "réponse illisible de Spotify".to_string())?;
    if let Some(e) = v.get("error").and_then(Value::as_str) {
        let d = v.get("error_description").and_then(Value::as_str).unwrap_or("");
        return Err(format!("{e} {d}").trim().to_string());
    }
    let access = v.get("access_token").and_then(Value::as_str).ok_or("pas de jeton dans la réponse")?.to_string();
    let refresh = v.get("refresh_token").and_then(Value::as_str).or(old_refresh).ok_or("pas de jeton de renouvellement")?.to_string();
    let ttl = v.get("expires_in").and_then(Value::as_u64).unwrap_or(3600).min(86_400);
    Ok(Tokens { access, refresh, expires_at: now_secs() + ttl })
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("MusicCompagnon/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

async fn token_request(ep: &Endpoints, body: String, old_refresh: Option<&str>) -> Result<Tokens, String> {
    let resp = client()?
        .post(format!("{}/api/token", ep.accounts))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Spotify injoignable : {e}"))?;
    let text = resp.text().await.map_err(|e| e.to_string())?;
    parse_tokens(&text, old_refresh)
}

pub async fn exchange_code(ep: &Endpoints, client_id: &str, code: &str, verifier: &str) -> Result<Tokens, String> {
    token_request(
        ep,
        form(&[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", &redirect_uri()), ("client_id", client_id), ("code_verifier", verifier)]),
        None,
    )
    .await
}

pub async fn refresh_tokens(ep: &Endpoints, client_id: &str, t: &Tokens) -> Result<Tokens, String> {
    token_request(ep, form(&[("grant_type", "refresh_token"), ("refresh_token", &t.refresh), ("client_id", client_id)]), Some(&t.refresh)).await
}

// ---------- retour du navigateur ----------

/// Lit la requête de retour (`GET /callback?code=…&state=…`) : le code si l'état correspond, sinon l'erreur lisible.
pub fn parse_callback(request_line: &str, expected_state: &str) -> Result<String, String> {
    parse_callback_for(request_line, expected_state, "Spotify")
}

/// Comme [`parse_callback`], pour un autre service (nom utilisé dans les messages d'erreur).
pub fn parse_callback_for(request_line: &str, expected_state: &str, service: &str) -> Result<String, String> {
    let target = request_line.split(' ').nth(1).unwrap_or("");
    let Some(query) = target.strip_prefix("/callback?") else { return Err("adresse inattendue".into()) };
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for kv in query.split('&') {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        match k {
            "code" => code = Some(v.to_string()),
            "state" => state = Some(v.to_string()),
            "error" => error = Some(v.to_string()),
            _ => {}
        }
    }
    if !state.as_deref().is_some_and(|s| crate::config::safe_eq(s, expected_state)) {
        return Err("réponse non reconnue (état différent) : recommence la connexion".into());
    }
    if let Some(e) = error {
        return Err(if e == "access_denied" { format!("connexion refusée dans {service}") } else { format!("{service} a répondu : {}", e.chars().take(40).collect::<String>()) });
    }
    code.filter(|c| !c.is_empty() && c.len() < 2048 && c.bytes().all(|b| b.is_ascii_graphic())).ok_or_else(|| "pas de code dans la réponse".into())
}

/// Attend le retour du navigateur sur 127.0.0.1 (une seule réponse acceptée, 3 minutes maximum).
pub async fn wait_for_code(listener: TcpListener, expected_state: &str) -> Result<String, String> {
    wait_for_code_from(listener, expected_state, "Spotify").await
}

/// Comme [`wait_for_code`], pour un autre service (nom utilisé dans la page de retour et les messages).
pub async fn wait_for_code_from(listener: TcpListener, expected_state: &str, service: &str) -> Result<String, String> {
    let work = async {
        loop {
            let (mut s, _) = listener.accept().await.map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 4096];
            let n = tokio::time::timeout(Duration::from_secs(5), s.read(&mut buf)).await.ok().and_then(Result::ok).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let line = req.lines().next().unwrap_or("");
            if !line.starts_with("GET /callback?") {
                let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                continue; // favicon, sondes : on continue d'attendre
            }
            let res = parse_callback_for(line, expected_state, service);
            let (title, msg) = match &res {
                Ok(_) => ("Connecté", format!("Music Compagnon est connecté à {service}. Tu peux fermer cet onglet.")),
                Err(_) => ("Échec", format!("La connexion à {service} a échoué. Reviens dans Music Compagnon pour réessayer.")),
            };
            let body = format!("<!doctype html><meta charset=utf-8><title>{title}</title><body style=\"font-family:sans-serif;background:#111;color:#eee;text-align:center;padding-top:20vh\"><h1>{title}</h1><p>{msg}</p>");
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(head.as_bytes()).await;
            let _ = s.write_all(body.as_bytes()).await;
            let _ = s.shutdown().await;
            return res;
        }
    };
    tokio::time::timeout(Duration::from_secs(180), work).await.map_err(|_| format!("délai dépassé : aucune réponse de {service}"))?
}

/// Ouvre la page de connexion dans le navigateur par défaut (uniquement une adresse Spotify en https).
pub fn open_in_browser(url: &str) -> std::io::Result<()> {
    open_url(url, "https://accounts.spotify.com/")
}

/// Ouvre une adresse dans le navigateur : uniquement `https_prefix` (https) ou la boucle locale.
pub fn open_url(url: &str, https_prefix: &str) -> std::io::Result<()> {
    if !url.starts_with(https_prefix) && !url.starts_with("http://127.0.0.1:") {
        return Err(std::io::Error::other("adresse refusée"));
    }
    // Windows : `explorer <adresse>` ouvre parfois un dossier au lieu du navigateur dès que l'adresse est longue ou contient « & » ou « % »
    // (c'est le cas de l'adresse d'autorisation Discord). `url.dll,FileProtocolHandler` ouvre toujours le navigateur par défaut,
    // et l'adresse lui est passée telle quelle (pas d'interprétation par un shell).
    #[cfg(windows)]
    let cmd = {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler").arg(url);
        c
    };
    #[cfg(target_os = "macos")]
    let cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    let mut cmd = cmd;
    cmd.spawn().map(|_| ())
}

// ---------- lecture en cours ----------

/// `GET /v1/me/player` → état au format des extensions (None : rien en lecture ou contenu sans titre).
pub fn player_state(v: &Value) -> Option<Value> {
    let item = v.get("item").filter(|i| i.is_object())?;
    let title = item.get("name").and_then(Value::as_str).filter(|t| !t.trim().is_empty())?;
    let is_episode = item.get("type").and_then(Value::as_str) == Some("episode");
    let artist = if is_episode {
        item.pointer("/show/name").and_then(Value::as_str).map(str::to_string)
    } else {
        let names: Vec<&str> = item.get("artists").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.get("name").and_then(Value::as_str)).collect()).unwrap_or_default();
        (!names.is_empty()).then(|| names.join(", "))
    };
    let album = if is_episode { None } else { item.pointer("/album/name").and_then(Value::as_str) };
    let images = if is_episode { item.get("images") } else { item.pointer("/album/images") };
    // la plus petite image d'au moins 300 px (sinon la plus grande), pour une pochette nette sans télécharger trop lourd
    let cover = images.and_then(Value::as_array).and_then(|a| {
        let mut v: Vec<(u64, &str)> = a.iter().filter_map(|i| Some((i.get("width").and_then(Value::as_u64).unwrap_or(0), i.get("url")?.as_str()?))).collect();
        v.sort();
        v.iter().find(|(w, _)| *w >= 300).or(v.last()).map(|(_, u)| u.to_string())
    });
    let url = item.pointer("/external_urls/spotify").and_then(Value::as_str).filter(|u| u.starts_with("https://open.spotify.com/"));
    let duration = item.get("duration_ms").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0;
    let position = v.get("progress_ms").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0;
    let volume = v.pointer("/device/volume_percent").and_then(Value::as_f64).map(|p| (p / 100.0).clamp(0.0, 1.0));
    Some(json!({
        "provider": "spotify",
        "title": title,
        "artist": artist,
        "album": album,
        "cover": cover,
        "url": url,
        "playing": v.get("is_playing").and_then(Value::as_bool).unwrap_or(false),
        "position": position,
        "duration": duration,
        "volume": volume,
        "canVolume": volume.is_some() && v.pointer("/device/supports_volume").and_then(Value::as_bool).unwrap_or(true),
        "canSeek": true,
        "shuffle": v.get("shuffle_state").and_then(Value::as_bool),
        "ts": now_ms(),
    }))
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

// ---------- commandes ----------

/// Commande de l'application → requête de l'API (méthode, chemin avec paramètres). `None` : non prise en charge.
pub fn command_request(cmd: &Value, playing: bool) -> Option<(&'static str, String)> {
    let num = |k: &str| cmd.get(k).and_then(Value::as_f64).filter(|x| x.is_finite());
    Some(match cmd.get("action").and_then(Value::as_str)? {
        "play" => ("PUT", "/v1/me/player/play".into()),
        "pause" => ("PUT", "/v1/me/player/pause".into()),
        "toggle" => ("PUT", if playing { "/v1/me/player/pause" } else { "/v1/me/player/play" }.into()),
        "next" => ("POST", "/v1/me/player/next".into()),
        "prev" => ("POST", "/v1/me/player/previous".into()),
        "seek" => ("PUT", format!("/v1/me/player/seek?position_ms={}", (num("seconds")?.clamp(0.0, 86_400.0) * 1000.0).round() as u64)),
        "volume" => ("PUT", format!("/v1/me/player/volume?volume_percent={}", (num("value")?.clamp(0.0, 1.0) * 100.0).round() as u64)),
        "shuffle" => ("PUT", format!("/v1/me/player/shuffle?state={}", cmd.get("on").and_then(Value::as_bool)?)),
        "openTrack" => {
            cmd.get("trackId").and_then(Value::as_str).filter(|id| mc_relay::proto::valid_track_id("spotify", id))?;
            ("PUT", "/v1/me/player/play".into())
        }
        _ => return None, // playlists : propres à Deezer
    })
}

/// Corps JSON de la requête, pour les commandes qui en ont un (lancer un titre précis, éventuellement à une position donnée).
pub fn command_body(cmd: &Value) -> Option<String> {
    if cmd.get("action").and_then(Value::as_str) != Some("openTrack") {
        return None;
    }
    let id = cmd.get("trackId").and_then(Value::as_str).filter(|id| mc_relay::proto::valid_track_id("spotify", id))?;
    let mut body = json!({ "uris": [format!("spotify:track:{id}")] });
    if let Some(s) = cmd.get("seconds").and_then(Value::as_f64).filter(|s| s.is_finite()) {
        body["position_ms"] = json!((s.clamp(0.0, 86_400.0) * 1000.0).round() as u64);
    }
    Some(body.to_string())
}

/// Explication lisible d'un refus de l'API.
fn describe_failure(status: u16, body: &str) -> String {
    let reason = serde_json::from_str::<Value>(body).ok().and_then(|v| v.pointer("/error/reason").and_then(Value::as_str).map(str::to_string)).unwrap_or_default();
    match (status, reason.as_str()) {
        (403, "PREMIUM_REQUIRED") => "Spotify Premium est nécessaire pour commander la lecture".into(),
        (404, _) | (_, "NO_ACTIVE_DEVICE") => "aucun appareil Spotify actif : lance une lecture dans l'application".into(),
        (429, _) => "Spotify limite temporairement les requêtes, réessaie dans un instant".into(),
        (401, _) => "session Spotify expirée".into(),
        _ => format!("Spotify a refusé la commande (HTTP {status})"),
    }
}

// ---------- boucle de lecture ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkStatus {
    /// Pas de compte relié.
    Off,
    /// En attente de la réponse du navigateur.
    Waiting,
    /// Relié ; l'étiquette est le dernier état connu (« en lecture », « aucun appareil »…).
    Linked(String),
    Failed(String),
}

/// Lien avec un compte Spotify : une tâche interroge l'API et alimente le hub.
pub struct Link {
    ep: Endpoints,
    dir: PathBuf,
    hub: Arc<Hub>,
    status: Mutex<LinkStatus>,
    client_id: Mutex<String>,
    wake: Notify,
    playing: std::sync::atomic::AtomicBool,
    tokens: tokio::sync::Mutex<Option<Tokens>>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    listener: Mutex<Option<tokio::task::JoinHandle<()>>>,
    changed: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    lib: Mutex<Lib>,
}

impl Link {
    pub fn new(hub: Arc<Hub>, dir: PathBuf, ep: Endpoints) -> Arc<Self> {
        Arc::new(Self {
            ep,
            dir,
            hub,
            status: Mutex::new(LinkStatus::Off),
            client_id: Mutex::new(String::new()),
            wake: Notify::new(),
            playing: Default::default(),
            tokens: tokio::sync::Mutex::new(None),
            task: Mutex::new(None),
            listener: Mutex::new(None),
            changed: Mutex::new(None),
            lib: Mutex::default(),
        })
    }

    /// Fonction appelée quand la connexion aboutit (le gestionnaire réapplique alors ses réglages).
    pub fn set_on_change(&self, f: Arc<dyn Fn() + Send + Sync>) {
        *self.changed.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// La lecture tourne-t-elle déjà pour ce Client ID ?
    pub fn running_for(&self, client_id: &str) -> bool {
        self.task.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|h| !h.is_finished()) && *self.client_id.lock().unwrap_or_else(|e| e.into_inner()) == client_id
    }

    pub fn running(&self) -> bool {
        self.task.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|h| !h.is_finished())
    }

    pub fn status(&self) -> LinkStatus {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set_status(&self, s: LinkStatus) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }

    pub fn has_account(&self) -> bool {
        load_tokens(&self.dir).is_some()
    }

    /// Démarre (ou redémarre) la lecture si un compte est relié ; sinon ne fait rien.
    pub fn start(self: &Arc<Self>, client_id: &str) {
        self.stop_poll();
        *self.client_id.lock().unwrap_or_else(|e| e.into_inner()) = client_id.to_string();
        if load_tokens(&self.dir).is_none() {
            if !matches!(self.status(), LinkStatus::Waiting) {
                self.set_status(LinkStatus::Off);
            }
            return;
        }
        if !valid_client_id(client_id) {
            self.set_status(LinkStatus::Failed("Client ID manquant ou invalide".into()));
            return;
        }
        self.set_status(LinkStatus::Linked("connexion…".into()));
        let me = self.clone();
        let cid = client_id.to_string();
        let h = tokio::spawn(async move { me.run(cid).await });
        *self.task.lock().unwrap_or_else(|e| e.into_inner()) = Some(h);
    }

    /// Arrête la lecture (le compte reste relié) et prévient le hub.
    pub fn stop(&self) {
        self.stop_poll();
        self.hub.from_spotify_api(None);
        if !matches!(self.status(), LinkStatus::Failed(_)) {
            self.set_status(if self.has_account() { LinkStatus::Linked("arrêté".into()) } else { LinkStatus::Off });
        }
    }

    fn stop_poll(&self) {
        if let Some(h) = self.task.lock().unwrap_or_else(|e| e.into_inner()).take() {
            h.abort();
        }
    }

    /// Oublie le compte : jetons effacés, état retiré.
    pub fn disconnect(&self) {
        if let Some(h) = self.listener.lock().unwrap_or_else(|e| e.into_inner()).take() {
            h.abort(); // abandonne une connexion en cours
        }
        self.stop();
        forget_tokens(&self.dir);
        // ce qui venait de ce compte ne doit pas rester affiché pour le suivant
        *self.lib() = Lib::default();
        self.set_status(LinkStatus::Off);
    }

    /// Ouvre la page de connexion Spotify, attend le retour, enregistre le jeton puis lance la lecture.
    pub async fn connect(self: &Arc<Self>, client_id: &str, open: impl FnOnce(&str) -> std::io::Result<()>) -> Result<(), String> {
        if !valid_client_id(client_id) {
            let e = "Client ID invalide : colle les 32 caractères du tableau de bord Spotify".to_string();
            self.set_status(LinkStatus::Failed(e.clone()));
            return Err(e);
        }
        // une tentative précédente vient d'être abandonnée : son port peut mettre un instant à se libérer
        let mut bound = TcpListener::bind(("127.0.0.1", REDIRECT_PORT)).await;
        for _ in 0..10 {
            if bound.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            bound = TcpListener::bind(("127.0.0.1", REDIRECT_PORT)).await;
        }
        let listener = bound.map_err(|e| {
            let m = format!("le port {REDIRECT_PORT} est occupé ({e})");
            self.set_status(LinkStatus::Failed(m.clone()));
            m
        })?;
        let (verifier, state) = (new_verifier(), crate::config::random_token(16));
        let url = authorize_url(&self.ep, client_id, &pkce_challenge(&verifier), &state);
        self.set_status(LinkStatus::Waiting);
        if let Err(e) = open(&url) {
            let m = format!("impossible d'ouvrir le navigateur : {e}");
            self.set_status(LinkStatus::Failed(m.clone()));
            return Err(m);
        }
        let result = async {
            let code = wait_for_code(listener, &state).await?;
            let t = exchange_code(&self.ep, client_id, &code, &verifier).await?;
            save_tokens(&self.dir, &t).map_err(|e| format!("jeton non enregistré : {e}"))?;
            Ok::<_, String>(())
        }
        .await;
        match result {
            Ok(()) => {
                self.start(client_id);
                let f = self.changed.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if let Some(f) = f {
                    f();
                }
                Ok(())
            }
            Err(e) => {
                self.set_status(LinkStatus::Failed(e.clone()));
                Err(e)
            }
        }
    }

    /// Lance [`Link::connect`] en arrière-plan (bouton de l'interface).
    pub fn connect_in_background(self: &Arc<Self>, rt: &tokio::runtime::Handle, client_id: String) {
        let me = self.clone();
        let mut slot = self.listener.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(old) = slot.take() {
            old.abort(); // nouvelle tentative : l'ancienne libère son port
        }
        *slot = Some(rt.spawn(async move {
            let _ = me.connect(&client_id, open_in_browser).await;
        }));
    }

    /// Jeton valable (renouvelé au besoin).
    async fn access(&self, client_id: &str) -> Result<String, String> {
        let mut g = self.tokens.lock().await;
        if g.is_none() {
            *g = load_tokens(&self.dir);
        }
        let t = g.clone().ok_or("pas de compte relié")?;
        if t.expires_at > now_secs() + 60 {
            return Ok(t.access);
        }
        match refresh_tokens(&self.ep, client_id, &t).await {
            Ok(n) => {
                let _ = save_tokens(&self.dir, &n);
                let a = n.access.clone();
                *g = Some(n);
                Ok(a)
            }
            Err(e) => {
                // refus définitif (compte révoqué) : on oublie le jeton ; panne réseau : on réessaiera
                if e.contains("invalid_grant") || e.contains("invalid_client") {
                    forget_tokens(&self.dir);
                    *g = None;
                    return Err("session Spotify révoquée : reconnecte ton compte".into());
                }
                Err(e)
            }
        }
    }

    async fn api(&self, client_id: &str, method: &str, path: &str) -> Result<(u16, String), String> {
        self.api_with(client_id, method, path, None).await
    }

    async fn api_with(&self, client_id: &str, method: &str, path: &str, body: Option<String>) -> Result<(u16, String), String> {
        let tok = self.access(client_id).await?;
        let c = client()?;
        let url = format!("{}{}", self.ep.api, path);
        let rb = if method == "GET" {
            c.get(&url)
        } else if method == "POST" {
            c.post(&url).header("Content-Length", "0")
        } else if let Some(b) = body {
            c.put(&url).header("Content-Type", "application/json").body(b)
        } else {
            c.put(&url).header("Content-Length", "0")
        };
        let r = rb.bearer_auth(tok).send().await.map_err(|e| format!("Spotify injoignable : {e}"))?;
        let st = r.status().as_u16();
        if st == 429 {
            let wait = r.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok()).unwrap_or(5).clamp(1, 120);
            tokio::time::sleep(Duration::from_secs(wait)).await;
        }
        Ok((st, r.text().await.unwrap_or_default()))
    }

    async fn run(self: Arc<Self>, client_id: String) {
        let mut failures = 0u32;
        let mut profile_done = false;
        loop {
            let delay = match self.api(&client_id, "GET", "/v1/me/player?additional_types=episode").await {
                Ok((200, body)) => {
                    failures = 0;
                    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                    let st = player_state(&v);
                    let playing = st.as_ref().and_then(|s| s["playing"].as_bool()).unwrap_or(false);
                    self.playing.store(playing, std::sync::atomic::Ordering::Relaxed);
                    self.set_status(LinkStatus::Linked(if st.is_none() { "aucune lecture".into() } else if playing { "en lecture".into() } else { "en pause".into() }));
                    self.hub.from_spotify_api(st);
                    if !profile_done {
                        profile_done = true;
                        self.fetch_profile(&client_id).await;
                    }
                    if playing { 2 } else { 5 }
                }
                Ok((204, _)) => {
                    failures = 0;
                    self.playing.store(false, std::sync::atomic::Ordering::Relaxed);
                    self.set_status(LinkStatus::Linked("aucun appareil actif".into()));
                    self.hub.from_spotify_api(None);
                    10
                }
                Ok((401, _)) => {
                    // le jeton a été refusé : on force un renouvellement au tour suivant
                    if let Some(t) = self.tokens.lock().await.as_mut() {
                        t.expires_at = 0;
                    }
                    failures += 1;
                    3
                }
                Ok((429, _)) => 5, // l'attente demandée a déjà eu lieu dans `api`
                Ok((st, _)) => {
                    failures += 1;
                    self.set_status(LinkStatus::Linked(format!("erreur HTTP {st}")));
                    10
                }
                Err(e) => {
                    failures += 1;
                    if e.contains("révoquée") || e.contains("pas de compte") {
                        self.hub.from_spotify_api(None);
                        self.set_status(LinkStatus::Failed(e));
                        return;
                    }
                    if failures >= 3 {
                        self.hub.from_spotify_api(None);
                        self.set_status(LinkStatus::Failed(format!("{e} (nouvelle tentative automatique)")));
                    }
                    (5 * failures as u64).min(60)
                }
            };
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
                _ = self.wake.notified() => {}
            }
        }
    }

    /// Exécute une commande de lecture (appelée par le hub) ; le résultat revient au hub, puis la lecture est relue tout de suite.
    pub fn command(self: &Arc<Self>, rt: &tokio::runtime::Handle, id: &str, cmd: &Value) {
        let (me, id, cmd) = (self.clone(), id.to_string(), cmd.clone());
        let cid = self.client_id.lock().unwrap_or_else(|e| e.into_inner()).clone();
        rt.spawn(async move {
            let playing = me.playing.load(std::sync::atomic::Ordering::Relaxed);
            let res = match command_request(&cmd, playing) {
                None => Err("commande non disponible avec Spotify (playlists : Deezer uniquement)".to_string()),
                Some((m, path)) => match me.api_with(&cid, m, &path, command_body(&cmd)).await {
                    Ok((s, _)) if (200..300).contains(&s) => Ok(()),
                    Ok((s, body)) => {
                        me.note_premium_refusal(s, &body);
                        Err(describe_failure(s, &body))
                    }
                    Err(e) => Err(e),
                },
            };
            let ok = res.is_ok();
            me.hub.spotify_api_result(&id, res);
            if ok {
                tokio::time::sleep(Duration::from_millis(350)).await; // laisse Spotify appliquer le changement
                me.wake.notify_one();
            }
        });
    }
}

// ---------- playlists (onglet Spotify du menu Playlists) ----------

/// Une playlist du compte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub tracks: u32,
    pub image: Option<String>,
}

/// Un titre d'une playlist.
#[derive(Debug, Clone, PartialEq)]
pub struct SpTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub duration: f64,
    pub image: Option<String>,
}

/// Contenu d'une playlist : en cours de chargement, prêt ou refusé.
#[derive(Debug, Clone, PartialEq)]
pub enum TrackList {
    Loading,
    Ready(Vec<SpTrack>),
    Failed(String),
}

#[derive(Default)]
struct Lib {
    /// `Some(true)` : abonnement Premium ; `Some(false)` : refusé ou gratuit ; `None` : inconnu (Spotify ne renseigne plus toujours le type).
    premium: Option<bool>,
    playlists: Option<Result<Vec<Playlist>, String>>,
    loading: bool,
    tracks: std::collections::HashMap<String, TrackList>,
    error: Option<String>,
    queue: Option<TrackList>,
    queue_at: Option<std::time::Instant>,
    queue_loading: bool,
}

/// La file d'attente change avec la lecture : on la redemande après ce délai quand elle est affichée.
const QUEUE_FRESH: Duration = Duration::from_secs(5);

const PAGE_PLAYLISTS: usize = 50;
const PAGE_ITEMS: usize = 100;
/// Bornes de lecture : une playlist énorme ne doit ni bloquer ni saturer l'API.
const MAX_PLAYLISTS: usize = 200;
const MAX_ITEMS: usize = 500;

/// Identifiant de playlist sûr pour un chemin d'API (base 62).
pub fn valid_playlist_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn small_image(v: &Value) -> Option<String> {
    let url = v.get("images")?.as_array()?.iter().rev().find_map(|i| i.get("url")?.as_str())?;
    (url.starts_with("https://") && url.len() <= 300).then(|| url.to_string())
}

/// Playlists d'une page de `GET /v1/me/playlists` (le nombre de titres est dans `items` depuis 2026, `tracks` avant).
pub fn parse_playlists(v: &Value) -> Vec<Playlist> {
    v.get("items").and_then(Value::as_array).into_iter().flatten().filter_map(|p| {
        let id = p.get("id")?.as_str().filter(|i| valid_playlist_id(i))?.to_string();
        let name = p.get("name").and_then(Value::as_str).unwrap_or("").chars().take(120).collect::<String>();
        let tracks = p.pointer("/items/total").or_else(|| p.pointer("/tracks/total")).and_then(Value::as_u64).unwrap_or(0).min(100_000) as u32;
        Some(Playlist { id, name, tracks, image: small_image(p) })
    }).collect()
}

/// Titres d'une page de `GET /v1/playlists/{id}/items` : seuls les morceaux (pas les épisodes ni les titres retirés).
pub fn parse_items(v: &Value) -> Vec<SpTrack> {
    v.get("items").and_then(Value::as_array).into_iter().flatten().filter_map(|it| {
        let t = it.get("item").filter(|t| !t.is_null()).or_else(|| it.get("track"))?;
        parse_track(t)
    }).collect()
}

/// Les titres à venir de `GET /v1/me/player/queue`.
pub fn parse_queue(v: &Value) -> Vec<SpTrack> {
    v.get("queue").and_then(Value::as_array).into_iter().flatten().filter_map(parse_track).collect()
}

fn parse_track(t: &Value) -> Option<SpTrack> {
        if t.get("type").and_then(Value::as_str) != Some("track") {
            return None;
        }
        let id = t.get("id")?.as_str().filter(|i| mc_relay::proto::valid_track_id("spotify", i))?.to_string();
        let title = t.get("name").and_then(Value::as_str).unwrap_or("").chars().take(160).collect::<String>();
        let artist = t.get("artists").and_then(Value::as_array).into_iter().flatten().filter_map(|a| a.get("name")?.as_str()).take(4).collect::<Vec<_>>().join(", ");
        let duration = t.get("duration_ms").and_then(Value::as_f64).filter(|d| d.is_finite()).unwrap_or(0.0).clamp(0.0, 86_400_000.0) / 1000.0;
        Some(SpTrack { id, title, artist, duration, image: t.get("album").and_then(small_image) })
}

/// Corps de la requête qui lance une playlist (à partir d'un titre si on en donne un).
pub fn play_context_body(playlist: &str, track: Option<&str>) -> Option<String> {
    if !valid_playlist_id(playlist) {
        return None;
    }
    let mut b = json!({ "context_uri": format!("spotify:playlist:{playlist}") });
    if let Some(t) = track {
        mc_relay::proto::valid_track_id("spotify", t).then_some(())?;
        b["offset"] = json!({ "uri": format!("spotify:track:{t}") });
    }
    Some(b.to_string())
}

/// Explication d'un refus pour les playlists : les anciens jetons n'ont pas l'autorisation de lire les playlists.
fn describe_library_failure(status: u16, body: &str) -> String {
    match status {
        401 | 403 if !body.contains("PREMIUM_REQUIRED") => "Spotify refuse l'accès aux playlists : reconnecte ton compte Spotify (Tuto d'installation → Spotify appli) pour donner l'autorisation".into(),
        404 => "Playlist introuvable".into(),
        _ => describe_failure(status, body),
    }
}

impl Link {
    fn lib(&self) -> std::sync::MutexGuard<'_, Lib> {
        self.lib.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Abonnement Premium ? `None` tant que Spotify ne l'a pas dit.
    pub fn premium(&self) -> Option<bool> {
        self.lib().premium
    }

    pub fn playlists(&self) -> Option<Result<Vec<Playlist>, String>> {
        self.lib().playlists.clone()
    }

    pub fn playlists_loading(&self) -> bool {
        self.lib().loading
    }

    pub fn tracks(&self, id: &str) -> Option<TrackList> {
        self.lib().tracks.get(id).cloned()
    }

    /// Dernière erreur de lancement d'une lecture.
    pub fn play_error(&self) -> Option<String> {
        self.lib().error.clone()
    }

    /// Type d'abonnement : le champ `product` n'est plus toujours renvoyé ; absent, on ne conclut rien.
    async fn fetch_profile(&self, client_id: &str) {
        if let Ok((200, body)) = self.api(client_id, "GET", "/v1/me").await
            && let Some(product) = serde_json::from_str::<Value>(&body).ok().and_then(|v| v.get("product").and_then(Value::as_str).map(str::to_string))
        {
            self.lib().premium = Some(product == "premium");
        }
    }

    /// Un ordre de lecture refusé pour cause d'abonnement : le compte n'est pas Premium.
    fn note_premium_refusal(&self, status: u16, body: &str) {
        if status == 403 && body.contains("PREMIUM_REQUIRED") {
            self.lib().premium = Some(false);
        }
    }

    fn client_id_now(&self) -> String {
        self.client_id.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Charge (ou recharge, avec `force`) la liste des playlists du compte, en arrière-plan.
    pub fn load_playlists(self: &Arc<Self>, rt: &tokio::runtime::Handle, force: bool) {
        {
            let mut l = self.lib();
            if l.loading || (!force && matches!(l.playlists, Some(Ok(_)))) {
                return;
            }
            l.loading = true;
            if force {
                l.tracks.clear();
            }
        }
        let (me, cid) = (self.clone(), self.client_id_now());
        rt.spawn(async move {
            let mut all: Vec<Playlist> = Vec::new();
            let mut failure = None;
            while all.len() < MAX_PLAYLISTS {
                let path = format!("/v1/me/playlists?limit={PAGE_PLAYLISTS}&offset={}", all.len());
                match me.api(&cid, "GET", &path).await {
                    Ok((200, body)) => {
                        let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                        let page = parse_playlists(&v);
                        let raw = v.get("items").and_then(Value::as_array).map_or(0, Vec::len);
                        all.extend(page);
                        if raw < PAGE_PLAYLISTS {
                            break;
                        }
                    }
                    Ok((s, body)) => {
                        failure = Some(describe_library_failure(s, &body));
                        break;
                    }
                    Err(e) => {
                        failure = Some(e);
                        break;
                    }
                }
            }
            let mut l = me.lib();
            l.loading = false;
            l.playlists = Some(match failure {
                Some(e) if all.is_empty() => Err(e),
                _ => Ok(all),
            });
        });
    }

    /// Charge le contenu d'une playlist (une seule fois ; `force` pour réessayer).
    pub fn load_tracks(self: &Arc<Self>, rt: &tokio::runtime::Handle, id: &str, force: bool) {
        if !valid_playlist_id(id) {
            return;
        }
        {
            let mut l = self.lib();
            match l.tracks.get(id) {
                Some(TrackList::Loading) => return,
                Some(TrackList::Ready(_)) if !force => return,
                _ => {}
            }
            l.tracks.insert(id.to_string(), TrackList::Loading);
        }
        let (me, cid, id) = (self.clone(), self.client_id_now(), id.to_string());
        rt.spawn(async move {
            let mut all: Vec<SpTrack> = Vec::new();
            let mut offset = 0usize;
            let result = loop {
                let path = format!("/v1/playlists/{id}/items?limit={PAGE_ITEMS}&offset={offset}&additional_types=track&market=from_token");
                match me.api(&cid, "GET", &path).await {
                    Ok((200, body)) => {
                        let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                        let raw = v.get("items").and_then(Value::as_array).map_or(0, Vec::len);
                        all.extend(parse_items(&v));
                        offset += raw;
                        if raw < PAGE_ITEMS || offset >= MAX_ITEMS {
                            break Ok(());
                        }
                    }
                    Ok((s, body)) => break Err(describe_library_failure(s, &body)),
                    Err(e) => break Err(e),
                }
            };
            all.truncate(MAX_ITEMS);
            me.lib().tracks.insert(id, match result {
                Ok(()) => TrackList::Ready(all),
                Err(e) if all.is_empty() => TrackList::Failed(e),
                Err(_) => TrackList::Ready(all),
            });
        });
    }

    pub fn queue(&self) -> Option<TrackList> {
        self.lib().queue.clone()
    }

    /// Charge la file d'attente (lecture seule : l'API ne permet ni d'y sauter ni de la réordonner). La liste affichée reste en
    /// place pendant qu'on la rafraîchit.
    pub fn load_queue(self: &Arc<Self>, rt: &tokio::runtime::Handle, force: bool) {
        {
            let mut l = self.lib();
            if l.queue_loading || (!force && l.queue_at.is_some_and(|t| t.elapsed() < QUEUE_FRESH)) {
                return;
            }
            l.queue_loading = true;
            if l.queue.is_none() {
                l.queue = Some(TrackList::Loading);
            }
        }
        let (me, cid) = (self.clone(), self.client_id_now());
        rt.spawn(async move {
            let result = match me.api(&cid, "GET", "/v1/me/player/queue").await {
                Ok((200, body)) => Ok(parse_queue(&serde_json::from_str(&body).unwrap_or(Value::Null))),
                Ok((204, _)) => Ok(Vec::new()),
                Ok((s, body)) => Err(describe_failure(s, &body)),
                Err(e) => Err(e),
            };
            let mut l = me.lib();
            l.queue_loading = false;
            l.queue_at = Some(std::time::Instant::now());
            l.queue = Some(match result {
                Ok(v) => TrackList::Ready(v),
                Err(e) => TrackList::Failed(e),
            });
        });
    }

    /// Lance une playlist sur l'appareil Spotify actif, à partir d'un titre, avec ou sans lecture aléatoire.
    pub fn play_playlist(self: &Arc<Self>, rt: &tokio::runtime::Handle, playlist: &str, track: Option<&str>, shuffle: bool) {
        let Some(body) = play_context_body(playlist, track) else {
            self.lib().error = Some("Playlist ou titre invalide".into());
            return;
        };
        self.lib().error = None;
        let (me, cid) = (self.clone(), self.client_id_now());
        rt.spawn(async move {
            // l'état aléatoire de Spotify est conservé d'une lecture à l'autre : on le fixe à chaque fois
            let mut result = me.api_with(&cid, "PUT", &format!("/v1/me/player/shuffle?state={shuffle}"), None).await;
            if matches!(result, Ok((s, _)) if (200..300).contains(&s)) {
                result = me.api_with(&cid, "PUT", "/v1/me/player/play", Some(body)).await;
            }
            match result {
                Ok((s, _)) if (200..300).contains(&s) => {
                    tokio::time::sleep(Duration::from_millis(350)).await;
                    me.wake.notify_one();
                }
                Ok((s, b)) => {
                    me.note_premium_refusal(s, &b);
                    me.lib().error = Some(describe_failure(s, &b));
                }
                Err(e) => me.lib().error = Some(e),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_the_rfc7636_example() {
        assert_eq!(pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let v = new_verifier();
        assert_eq!(v.len(), 64);
        assert!(v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert_ne!(v, new_verifier());
    }

    #[test]
    fn authorize_url_carries_everything_needed_and_no_secret() {
        let u = authorize_url(&Endpoints::default(), "0123456789abcdef0123456789abcdef", "CHAL", "ST");
        assert!(u.starts_with("https://accounts.spotify.com/authorize?"));
        for part in ["client_id=0123456789abcdef0123456789abcdef", "response_type=code", "code_challenge_method=S256", "code_challenge=CHAL", "state=ST", "redirect_uri=http%3A%2F%2F127.0.0.1%3A47655%2Fcallback", "user-read-playback-state%20user-modify-playback-state"] {
            assert!(u.contains(part), "{part} absent de {u}");
        }
        assert!(!u.contains("client_secret") && !u.contains("verifier"));
    }

    #[test]
    fn client_id_validation() {
        assert!(valid_client_id("0123456789abcdef0123456789ABCDEF"));
        assert!(!valid_client_id("") && !valid_client_id("zz23456789abcdef0123456789abcdef") && !valid_client_id("0123"));
    }

    #[test]
    fn callback_checks_state_and_reports_errors() {
        assert_eq!(parse_callback("GET /callback?code=AQB-1_2&state=XYZ HTTP/1.1", "XYZ"), Ok("AQB-1_2".into()));
        assert!(parse_callback("GET /callback?code=C&state=AUTRE HTTP/1.1", "XYZ").unwrap_err().contains("état"));
        assert!(parse_callback("GET /callback?code=C HTTP/1.1", "XYZ").is_err(), "sans état : refusé");
        assert!(parse_callback("GET /callback?error=access_denied&state=XYZ HTTP/1.1", "XYZ").unwrap_err().contains("refusée"));
        assert!(parse_callback("GET /callback?state=XYZ HTTP/1.1", "XYZ").is_err());
        assert!(parse_callback("GET /autre?code=C&state=XYZ HTTP/1.1", "XYZ").is_err());
    }

    #[test]
    fn tokens_parse_keep_the_old_refresh_and_never_print() {
        let t = parse_tokens(r#"{"access_token":"A","refresh_token":"R","expires_in":3600}"#, None).unwrap();
        assert_eq!((t.access.as_str(), t.refresh.as_str()), ("A", "R"));
        assert!(t.expires_at > now_secs() + 3000);
        let t2 = parse_tokens(r#"{"access_token":"B","expires_in":10}"#, Some("R")).unwrap();
        assert_eq!(t2.refresh, "R", "le renouvellement garde l'ancien jeton");
        assert!(parse_tokens(r#"{"error":"invalid_grant","error_description":"Refresh token revoked"}"#, None).unwrap_err().contains("invalid_grant"));
        assert!(parse_tokens("pas du json", None).is_err());
        assert!(!format!("{t:?}").contains('A') || format!("{t:?}") == "Tokens(***)");
    }

    #[test]
    fn player_state_maps_track_episode_and_idle() {
        let v = json!({"is_playing":true,"progress_ms":12500,"device":{"volume_percent":40},"item":{"type":"track","name":"Titre","duration_ms":200000,
            "artists":[{"name":"A"},{"name":"B"}],"album":{"name":"Alb","images":[{"url":"https://i.scdn.co/image/grand","width":640},{"url":"https://i.scdn.co/image/moyen","width":300},{"url":"https://i.scdn.co/image/petit","width":64}]},
            "external_urls":{"spotify":"https://open.spotify.com/track/x"}}});
        let s = player_state(&v).unwrap();
        assert_eq!((s["title"].as_str(), s["artist"].as_str(), s["album"].as_str()), (Some("Titre"), Some("A, B"), Some("Alb")));
        assert_eq!(s["cover"], "https://i.scdn.co/image/moyen", "la plus petite image d'au moins 300 px");
        assert_eq!((s["playing"].as_bool(), s["position"].as_f64(), s["duration"].as_f64(), s["volume"].as_f64()), (Some(true), Some(12.5), Some(200.0), Some(0.4)));
        assert_eq!(s["url"], "https://open.spotify.com/track/x");
        let ep = player_state(&json!({"is_playing":false,"item":{"type":"episode","name":"Épisode","duration_ms":60000,"show":{"name":"Podcast"},"images":[{"url":"https://i.scdn.co/image/e","width":640}]}})).unwrap();
        assert_eq!((ep["artist"].as_str(), ep["cover"].as_str(), ep["playing"].as_bool()), (Some("Podcast"), Some("https://i.scdn.co/image/e"), Some(false)));
        assert!(player_state(&json!({"is_playing":false})).is_none());
        assert!(player_state(&json!({"item":null})).is_none());
        assert!(player_state(&json!({"item":{"name":"  "}})).is_none());
        let evil = player_state(&json!({"item":{"name":"T","external_urls":{"spotify":"https://evil.example/x"}}})).unwrap();
        assert_eq!(evil["url"], Value::Null, "lien hors open.spotify.com jamais transmis");
    }

    #[test]
    fn commands_map_to_the_web_api() {
        let c = |v: Value, p| command_request(&v, p);
        assert_eq!(c(json!({"action":"play"}), false), Some(("PUT", "/v1/me/player/play".into())));
        assert_eq!(c(json!({"action":"pause"}), true), Some(("PUT", "/v1/me/player/pause".into())));
        assert_eq!(c(json!({"action":"toggle"}), true).unwrap().1, "/v1/me/player/pause");
        assert_eq!(c(json!({"action":"toggle"}), false).unwrap().1, "/v1/me/player/play");
        assert_eq!(c(json!({"action":"next"}), false), Some(("POST", "/v1/me/player/next".into())));
        assert_eq!(c(json!({"action":"prev"}), false), Some(("POST", "/v1/me/player/previous".into())));
        assert_eq!(c(json!({"action":"seek","seconds":61.4}), false).unwrap().1, "/v1/me/player/seek?position_ms=61400");
        assert_eq!(c(json!({"action":"volume","value":0.35}), false).unwrap().1, "/v1/me/player/volume?volume_percent=35");
        assert_eq!(c(json!({"action":"volume","value":7.0}), false).unwrap().1, "/v1/me/player/volume?volume_percent=100", "borné");
        assert_eq!(c(json!({"action":"playPlaylist","playlistId":"1"}), false), None);
        assert_eq!(c(json!({"action":"seek"}), false), None);
        assert_eq!(c(json!({"action":"shuffle","on":true}), false), Some(("PUT", "/v1/me/player/shuffle?state=true".into())));
        let open = json!({"action":"openTrack","provider":"spotify","trackId":"4uLU6hMCjMI75M1A2tKUQC","seconds":61.4});
        assert_eq!(c(open.clone(), false), Some(("PUT", "/v1/me/player/play".into())));
        let body: Value = serde_json::from_str(&command_body(&open).unwrap()).unwrap();
        assert_eq!((body["uris"][0].as_str(), body["position_ms"].as_u64()), (Some("spotify:track:4uLU6hMCjMI75M1A2tKUQC"), Some(61_400)));
        assert_eq!(c(json!({"action":"openTrack","trackId":"../x"}), false), None, "identifiant mal formé refusé");
        assert_eq!(command_body(&json!({"action":"play"})), None);
    }

    #[test]
    fn failures_are_explained() {
        assert!(describe_failure(403, r#"{"error":{"status":403,"reason":"PREMIUM_REQUIRED"}}"#).contains("Premium"));
        assert!(describe_failure(404, r#"{"error":{"reason":"NO_ACTIVE_DEVICE"}}"#).contains("appareil"));
        assert!(describe_failure(500, "").contains("500"));
    }

    #[test]
    fn browser_opener_only_accepts_spotify_login_urls() {
        assert!(open_in_browser("file:///etc/passwd").is_err());
        assert!(open_in_browser("https://evil.example/").is_err());
        assert!(open_in_browser("https://accounts.spotify.com.evil.example/").is_err());
    }
}
