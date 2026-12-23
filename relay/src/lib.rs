//! Serveur relais de « Écouter avec des amis ».
//!
//! Architecture : WebSocket (une connexion persistante par participant), JSON. Tout l'état est en mémoire (une session ne survit
//! pas à un redémarrage du serveur, par conception : pas de base de données, aucune donnée personnelle conservée).
//!
//! Sécurité, en bref :
//! * code d'invitation de 8 signes tirés du générateur du système (≈ 39,6 bits), unique parmi les sessions vivantes ;
//! * tentatives de code erroné limitées par adresse IP (blocage temporaire) : pas de recherche exhaustive possible ;
//! * identité d'un participant = jeton secret tiré par son appli, jamais renvoyé aux autres ni conservé en clair (empreinte SHA-256) ;
//! * un même jeton ne peut avoir qu'une connexion : la plus récente remplace l'ancienne (pas de doublon), un pseudo est unique ;
//! * toutes les entrées sont revérifiées (taille, types, longueurs, caractères), aucune n'est jamais interprétée comme du code ;
//! * seul l'hôte peut exclure quelqu'un (et choisir le mode) ; en mode « hôte seul » lui seul pilote la synchronisation, en mode « tout le monde » chacun le peut ;
//!   limites de débit par connexion, par IP et globales ;
//! * déconnexion brutale : le participant garde sa place pendant un délai de grâce ; session expirée après inactivité / durée max.

#![allow(clippy::result_large_err)] // le type de retour du rappel de poignée de main est imposé par tokio-tungstenite

pub mod proto;

use futures_util::{SinkExt, StreamExt};
use proto::{Track, clean_name, clean_pos, normalize_code, valid_platform, valid_token};
use rand::{Rng, rngs::OsRng};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::{Message, handshake::server::{Request, Response}, protocol::WebSocketConfig};

/// Réglages du serveur (les valeurs par défaut sont celles de la production ; les tests les raccourcissent).
#[derive(Clone, Debug)]
pub struct Config {
    pub max_members: usize,
    pub max_sessions: usize,
    /// Une session sans aucune activité (création, arrivée, synchro, titre) pendant ce temps expire.
    pub idle_ttl: Duration,
    /// Durée de vie maximale d'une session.
    pub max_life: Duration,
    /// Temps pendant lequel un participant déconnecté garde sa place (reconnexion).
    pub grace: Duration,
    /// Silence maximal d'une connexion (le client envoie un « ping » toutes les 20 s).
    pub conn_idle: Duration,
    /// Temps accordé pour envoyer le premier message utile après la connexion.
    pub hello_timeout: Duration,
    /// Codes erronés tolérés par IP et par minute avant blocage de `block_for`.
    pub max_bad_codes: usize,
    pub block_for: Duration,
    /// Sessions créées par IP et par minute.
    pub max_creates_per_min: usize,
    pub max_conns_per_ip: usize,
    /// Connexions simultanées au total (y compris celles qui n'ont pas fini la poignée de main WebSocket).
    pub max_conns_total: usize,
    /// Derrière un proxy de confiance (Fly.io, Railway, nginx…), l'IP réelle est lue dans `Fly-Client-IP` / `X-Forwarded-For`.
    pub trust_proxy: bool,
    /// Nombre de proxys de confiance devant le relais (avec `trust_proxy`) : l'IP du joueur est l'entrée `X-Forwarded-For` située
    /// `proxy_hops` places avant la fin (1 = la dernière). Render ajoute deux entrées (Cloudflare puis lui-même) : 2.
    pub proxy_hops: usize,
    /// Hébergement Fly.io : lui seul écrit `Fly-Client-IP`. Partout ailleurs cet en-tête vient du client, qui pourrait changer
    /// d'adresse à volonté et contourner toutes les limites par IP.
    pub fly: bool,
    /// Messages par seconde acceptés par connexion (rafale de 4×).
    pub msgs_per_sec: f64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            max_members: 8,
            max_sessions: 5000,
            idle_ttl: Duration::from_secs(2 * 3600),
            max_life: Duration::from_secs(12 * 3600),
            grace: Duration::from_secs(45),
            conn_idle: Duration::from_secs(60),
            hello_timeout: Duration::from_secs(10),
            max_bad_codes: 8,
            block_for: Duration::from_secs(300),
            max_creates_per_min: 6,
            max_conns_per_ip: 20,
            max_conns_total: 2000,
            trust_proxy: false,
            proxy_hops: 1,
            fly: false,
            msgs_per_sec: 5.0,
        }
    }
}

type Tx = mpsc::Sender<Message>;

struct Conn {
    id: u64,
    tx: Tx,
}

struct Member {
    id: u32,
    token_hash: [u8; 32],
    name: String,
    platform: String,
    conn: Option<Conn>,
    gone_since: Option<Instant>,
    now: Option<(Track, bool)>,
}

struct SyncState {
    /// Qui l'a publiée (l'hôte, ou n'importe quel participant en mode « tous contrôlent »).
    from: u32,
    track: Track,
    playing: bool,
    pos: f64,
    at: Instant,
}

struct Session {
    members: Vec<Member>,
    host: u32,
    next_id: u32,
    created: Instant,
    last_active: Instant,
    sync: Option<SyncState>,
    /// Mode « tous contrôlent » : chaque participant peut publier la synchro (sinon seul l'hôte).
    all: bool,
}

#[derive(Default)]
struct IpInfo {
    bad_codes: VecDeque<Instant>,
    creates: VecDeque<Instant>,
    blocked_until: Option<Instant>,
    conns: usize,
}

struct Registry {
    sessions: HashMap<String, Session>,
    /// Codes expirés récemment (pour répondre « expiré » plutôt que « invalide »).
    expired: HashMap<String, Instant>,
    ips: HashMap<IpAddr, IpInfo>,
    next_conn: u64,
}

pub struct Shared {
    cfg: Config,
    reg: Mutex<Registry>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.reg.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn hash(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

fn send(tx: &Tx, v: &Value) {
    let _ = tx.try_send(Message::text(v.to_string()));
}

/// Demande la fermeture de la connexion (le message de fermeture passe après ceux déjà en attente).
fn close(tx: &Tx) {
    let _ = tx.try_send(Message::Close(None));
}

fn err(tx: &Tx, code: &str) {
    send(tx, &json!({"t": "error", "code": code}));
}

impl Session {
    fn member(&self, id: u32) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
    }

    fn members_json(&self) -> Value {
        Value::Array(
            self.members
                .iter()
                .map(|m| {
                    json!({
                        "id": m.id, "name": m.name, "platform": m.platform, "host": m.id == self.host, "online": m.conn.is_some(),
                        "now": m.now.as_ref().map(|(t, p)| json!({"track": t.to_json(), "playing": p})),
                    })
                })
                .collect(),
        )
    }

    fn broadcast(&self, v: &Value, except: Option<u32>) {
        let text = v.to_string();
        for m in self.members.iter().filter(|m| Some(m.id) != except) {
            if let Some(c) = &m.conn {
                let _ = c.tx.try_send(Message::text(text.clone()));
            }
        }
    }

    fn mode(&self) -> &'static str {
        if self.all { "all" } else { "host" }
    }

    fn broadcast_members(&self) {
        self.broadcast(&json!({"t": "members", "host": self.host, "members": self.members_json()}), None);
    }

    /// Si l'hôte n'est plus là, le plus ancien participant connecté (à défaut, le plus ancien) prend le relais.
    fn fix_host(&mut self) {
        if self.members.iter().any(|m| m.id == self.host) {
            return;
        }
        if let Some(m) = self.members.iter().find(|m| m.conn.is_some()).or(self.members.first()) {
            self.host = m.id;
            if !self.all {
                self.sync = None; // l'ancienne synchro venait de l'ancien hôte (en mode « tous », elle reste valable)
            }
        }
    }

    fn welcome(&self, code: &str, you: u32, cfg: &Config) -> Value {
        let now = Instant::now();
        json!({
            "t": "welcome", "code": code, "you": you, "host": self.host, "mode": self.mode(), "members": self.members_json(),
            "max_members": cfg.max_members,
            "created_ago_s": now.saturating_duration_since(self.created).as_secs(),
            "expires_in_s": cfg.max_life.saturating_sub(now.saturating_duration_since(self.created)).min(cfg.idle_ttl.saturating_sub(now.saturating_duration_since(self.last_active))).as_secs(),
            "sync": self.sync.as_ref().map(|s| json!({"from": s.from, "track": s.track.to_json(), "playing": s.playing, "pos": s.pos, "age_ms": now.saturating_duration_since(s.at).as_millis() as u64})),
        })
    }
}

fn fresh_code(reg: &Registry) -> String {
    loop {
        let code: String = (0..proto::CODE_LEN).map(|_| proto::code_chars()[OsRng.gen_range(0..proto::code_chars().len())] as char).collect();
        if !reg.sessions.contains_key(&code) && !reg.expired.contains_key(&code) {
            return code;
        }
    }
}

/// Fait expirer / nettoie : participants absents trop longtemps, sessions vides, périmées ou trop vieilles, blocages terminés.
fn reap(sh: &Shared) {
    let mut reg = sh.lock();
    let now = Instant::now();
    let cfg = &sh.cfg;
    let mut dead = vec![];
    for (code, s) in reg.sessions.iter_mut() {
        let before = s.members.len();
        s.members.retain(|m| m.gone_since.is_none_or(|t| now.saturating_duration_since(t) < cfg.grace));
        let expired = now.saturating_duration_since(s.created) > cfg.max_life || now.saturating_duration_since(s.last_active) > cfg.idle_ttl;
        if expired || s.members.is_empty() {
            s.broadcast(&json!({"t": "closed", "reason": if expired { "expired" } else { "empty" }}), None);
            for c in s.members.iter().filter_map(|m| m.conn.as_ref()) {
                close(&c.tx);
            }
            dead.push((code.clone(), expired));
        } else if s.members.len() != before {
            s.fix_host();
            s.broadcast_members();
        }
    }
    for (code, expired) in dead {
        reg.sessions.remove(&code);
        if expired {
            reg.expired.insert(code, now);
        }
    }
    reg.expired.retain(|_, t| now.saturating_duration_since(*t) < Duration::from_secs(600));
    reg.ips.retain(|_, i| {
        i.bad_codes.retain(|t| now.saturating_duration_since(*t) < Duration::from_secs(60));
        i.creates.retain(|t| now.saturating_duration_since(*t) < Duration::from_secs(60));
        i.blocked_until = i.blocked_until.filter(|t| *t > now);
        i.conns > 0 || !i.bad_codes.is_empty() || !i.creates.is_empty() || i.blocked_until.is_some()
    });
}

/// Ce que la connexion sait d'elle-même une fois entrée dans une session.
struct Joined {
    code: String,
    member: u32,
    conn_id: u64,
}

fn is_blocked(reg: &mut Registry, ip: IpAddr) -> bool {
    reg.ips.get(&ip).and_then(|i| i.blocked_until).is_some_and(|t| t > Instant::now())
}

fn note_bad_code(sh: &Shared, reg: &mut Registry, ip: IpAddr) {
    let now = Instant::now();
    let i = reg.ips.entry(ip).or_default();
    i.bad_codes.retain(|t| now.saturating_duration_since(*t) < Duration::from_secs(60));
    i.bad_codes.push_back(now);
    if i.bad_codes.len() >= sh.cfg.max_bad_codes {
        i.blocked_until = Some(now + sh.cfg.block_for);
        i.bad_codes.clear();
    }
}

/// Création ou arrivée dans une session. Retourne `Err(code d'erreur)` sans rien modifier en cas de refus.
fn enter(sh: &Shared, ip: IpAddr, msg: &Value, tx: &Tx) -> Result<Joined, &'static str> {
    let create = msg["t"] == "create";
    let token = msg["token"].as_str().filter(|t| valid_token(t)).ok_or("bad_message")?;
    let name = msg["name"].as_str().and_then(clean_name).ok_or("bad_name")?;
    let platform = msg["platform"].as_str().filter(|p| valid_platform(p)).ok_or("bad_platform")?.to_string();
    let th = hash(token);
    let now = Instant::now();
    let mut reg = sh.lock();
    if is_blocked(&mut reg, ip) {
        return Err("rate_limited");
    }
    reg.next_conn += 1;
    let conn_id = reg.next_conn;
    let conn = Conn { id: conn_id, tx: tx.clone() };

    if create {
        if reg.sessions.len() >= sh.cfg.max_sessions {
            return Err("busy");
        }
        let info = reg.ips.entry(ip).or_default();
        info.creates.retain(|t| now.saturating_duration_since(*t) < Duration::from_secs(60));
        if info.creates.len() >= sh.cfg.max_creates_per_min {
            return Err("rate_limited");
        }
        info.creates.push_back(now);
        let code = fresh_code(&reg);
        let s = Session {
            members: vec![Member { id: 1, token_hash: th, name, platform, conn: Some(conn), gone_since: None, now: None }],
            host: 1,
            next_id: 2,
            created: now,
            last_active: now,
            sync: None,
            all: msg["mode"] == "all",
        };
        send(tx, &s.welcome(&code, 1, &sh.cfg));
        reg.sessions.insert(code.clone(), s);
        return Ok(Joined { code, member: 1, conn_id });
    }

    let Some(code) = msg["code"].as_str().and_then(normalize_code) else {
        note_bad_code(sh, &mut reg, ip);
        return Err("invalid_code");
    };
    if !reg.sessions.contains_key(&code) {
        let was_expired = reg.expired.contains_key(&code);
        note_bad_code(sh, &mut reg, ip);
        return Err(if was_expired { "expired" } else { "invalid_code" });
    }
    let s = reg.sessions.get_mut(&code).expect("vérifié");
    // pseudo unique (sans tenir compte de la casse) : refus si un AUTRE participant le porte déjà — vérifié AVANT toute modification
    let lname = name.to_lowercase();
    if s.members.iter().any(|m| m.token_hash != th && m.name.to_lowercase() == lname) {
        return Err("name_taken");
    }
    let id = match s.members.iter().position(|m| m.token_hash == th) {
        Some(i) => {
            // reconnexion (ou second appareil avec le même jeton) : la plus récente remplace l'ancienne connexion, une seule place
            let m = &mut s.members[i];
            if let Some(old) = m.conn.take() {
                err(&old.tx, "replaced");
                close(&old.tx);
            }
            m.conn = Some(conn);
            m.gone_since = None;
            m.platform = platform;
            m.name = name;
            m.id
        }
        None => {
            if s.members.len() >= sh.cfg.max_members {
                return Err("full");
            }
            let id = s.next_id;
            s.next_id += 1;
            s.members.push(Member { id, token_hash: th, name, platform, conn: Some(conn), gone_since: None, now: None });
            id
        }
    };
    s.last_active = now;
    send(tx, &s.welcome(&code, id, &sh.cfg));
    s.broadcast_members();
    Ok(Joined { code, member: id, conn_id })
}

/// Retire explicitement un participant (« quitter », exclusion).
fn remove_member(sh: &Shared, code: &str, member: u32, reason: Option<&str>) {
    let mut reg = sh.lock();
    let Some(s) = reg.sessions.get_mut(code) else { return };
    if let Some(i) = s.members.iter().position(|m| m.id == member) {
        let m = s.members.remove(i);
        if let (Some(c), Some(r)) = (m.conn, reason) {
            send(&c.tx, &json!({"t": "closed", "reason": r}));
            close(&c.tx);
        }
    }
    if s.members.is_empty() {
        reg.sessions.remove(code);
        return;
    }
    s.fix_host();
    s.broadcast_members();
}

/// La connexion est tombée : le participant garde sa place le temps de la grâce (sauf si une connexion plus récente l'a remplacée).
fn disconnected(sh: &Shared, j: &Joined) {
    let mut reg = sh.lock();
    let Some(s) = reg.sessions.get_mut(&j.code) else { return };
    let Some(m) = s.members.iter_mut().find(|m| m.id == j.member) else { return };
    if m.conn.as_ref().is_some_and(|c| c.id == j.conn_id) {
        m.conn = None;
        m.gone_since = Some(Instant::now());
        s.broadcast_members();
    }
}

/// Messages d'un participant déjà entré. `false` = fermer la connexion.
fn handle(sh: &Shared, j: &Joined, msg: &Value, tx: &Tx) -> bool {
    {
        // une connexion remplacée ou dont le participant a été retiré ne doit plus rien pouvoir faire
        let reg = sh.lock();
        let alive = reg.sessions.get(&j.code).and_then(|s| s.member(j.member)).and_then(|m| m.conn.as_ref()).is_some_and(|c| c.id == j.conn_id);
        if !alive {
            return false;
        }
    }
    let t = msg["t"].as_str().unwrap_or("");
    match t {
        "ping" => send(tx, &json!({"t": "pong"})),
        "leave" => {
            remove_member(sh, &j.code, j.member, None);
            return false;
        }
        "sync" | "now" | "kick" | "mode" | "platform" | "transfer" => {
            let mut reg = sh.lock();
            let Some(s) = reg.sessions.get_mut(&j.code) else { return false };
            let is_host = s.host == j.member;
            match t {
                "sync" => {
                    if !is_host && !s.all {
                        err(tx, "not_host");
                        return true;
                    }
                    let Some(track) = Track::from_json(&msg["track"]) else {
                        err(tx, "bad_message");
                        return true;
                    };
                    let (playing, pos) = (msg["playing"].as_bool().unwrap_or(false), clean_pos(&msg["pos"]));
                    s.sync = Some(SyncState { from: j.member, track: track.clone(), playing, pos, at: Instant::now() });
                    s.last_active = Instant::now();
                    // en mode « tous », l'auteur reçoit aussi sa synchro : tous les participants voient les messages dans le même ordre
                    let except = if s.all { None } else { Some(j.member) };
                    s.broadcast(&json!({"t": "sync", "from": j.member, "track": track.to_json(), "playing": playing, "pos": pos}), except);
                }
                "mode" => {
                    if !is_host {
                        err(tx, "not_host");
                    } else if let Some(all) = msg["mode"].as_str().and_then(|m| match m { "all" => Some(true), "host" => Some(false), _ => None }) {
                        s.all = all;
                        s.last_active = Instant::now();
                        s.broadcast(&json!({"t": "mode", "mode": s.mode()}), None);
                    } else {
                        err(tx, "bad_message");
                    }
                }
                "transfer" => {
                    // l'hôte passe la main à un participant présent (jamais à soi-même, à un absent ou à un inconnu)
                    if !is_host {
                        err(tx, "not_host");
                        return true;
                    }
                    let target = msg["id"].as_u64().and_then(|n| u32::try_from(n).ok());
                    let Some(id) = target.filter(|id| *id != j.member && s.member(*id).is_some_and(|m| m.conn.is_some())) else {
                        err(tx, "bad_message");
                        return true;
                    };
                    s.host = id;
                    if !s.all {
                        s.sync = None; // la synchro actuelle venait de l'ancien hôte ; le nouveau publie sa lecture tout de suite
                    }
                    s.last_active = Instant::now();
                    s.broadcast_members();
                }
                "platform" => {
                    // un participant change de plateforme sans quitter la session : tout le monde le voit
                    let Some(p) = msg["platform"].as_str().filter(|p| valid_platform(p)) else {
                        err(tx, "bad_platform");
                        return true;
                    };
                    if let Some(m) = s.members.iter_mut().find(|m| m.id == j.member) {
                        m.platform = p.to_string();
                    }
                    s.last_active = Instant::now();
                    s.broadcast_members();
                }
                "now" => {
                    let now = Track::from_json(&msg["track"]).map(|t| (t, msg["playing"].as_bool().unwrap_or(false)));
                    if let Some(m) = s.members.iter_mut().find(|m| m.id == j.member) {
                        m.now = now.clone();
                    }
                    s.last_active = Instant::now();
                    s.broadcast(&json!({"t": "now", "id": j.member, "now": now.map(|(t, p)| json!({"track": t.to_json(), "playing": p}))}), Some(j.member));
                }
                _ => {
                    // exclusion : réservée à l'hôte, jamais de soi-même
                    let target = msg["id"].as_u64().and_then(|n| u32::try_from(n).ok());
                    if !is_host {
                        err(tx, "not_host");
                    } else if let Some(id) = target.filter(|id| *id != j.member && s.member(*id).is_some()) {
                        drop(reg);
                        remove_member(sh, &j.code, id, Some("kicked"));
                    } else {
                        err(tx, "bad_message");
                    }
                }
            }
        }
        _ => err(tx, "bad_message"),
    }
    true
}

struct IpGuard<'a> {
    sh: &'a Shared,
    ip: IpAddr,
}

impl Drop for IpGuard<'_> {
    fn drop(&mut self) {
        if let Some(i) = self.sh.lock().ips.get_mut(&self.ip) {
            i.conns = i.conns.saturating_sub(1);
        }
    }
}

/// Réponse HTTP minimale pour les sondes de santé des hébergeurs (`GET /health`) ; `true` si la requête était de ce type.
async fn health(stream: &mut TcpStream) -> bool {
    let mut buf = [0u8; 64];
    let Ok(n) = stream.peek(&mut buf).await else { return false };
    if !buf[..n].starts_with(b"GET /health") {
        return false;
    }
    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").await;
    let _ = stream.shutdown().await;
    // lire (et jeter) la requête avant de fermer : sinon le système remet la connexion à zéro et la réponse peut se perdre
    let mut sink = [0u8; 1024];
    let _ = tokio::time::timeout(Duration::from_millis(300), stream.read(&mut sink)).await;
    true
}

async fn connection(sh: Arc<Shared>, mut stream: TcpStream, peer: IpAddr) {
    // Une connexion qui ne dit rien (ou ne finit pas la poignée de main) est coupée au bout de `hello_timeout` : pas de « slowloris ».
    match tokio::time::timeout(sh.cfg.hello_timeout, health(&mut stream)).await {
        Ok(true) | Err(_) => return,
        Ok(false) => {}
    }
    let mut real_ip = peer;
    let (trust, hops, fly) = (sh.cfg.trust_proxy, sh.cfg.proxy_hops.max(1), sh.cfg.fly);
    let cb = |req: &Request, resp: Response| {
        if trust {
            let h = |n: &str| req.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
            // Fly-Client-IP n'est lu que sur Fly.io (ailleurs le client le forge) ; pour X-Forwarded-For on compte depuis la FIN (les entrées de gauche
            // peuvent être inventées par le client), en sautant les `hops - 1` proxys de confiance situés après le joueur.
            let ip = h("fly-client-ip").filter(|_| fly).or_else(|| h("x-forwarded-for").and_then(|v| client_from_xff(&v, hops)));
            if let Some(ip) = ip.and_then(|s| s.parse::<IpAddr>().ok()) {
                real_ip = ip;
            }
        }
        Ok(resp)
    };
    let cfg = WebSocketConfig::default().max_message_size(Some(proto::MAX_MESSAGE)).max_frame_size(Some(proto::MAX_MESSAGE));
    let Ok(Ok(ws)) = tokio::time::timeout(sh.cfg.hello_timeout, tokio_tungstenite::accept_hdr_async_with_config(stream, cb, Some(cfg))).await else { return };
    let ip = real_ip;
    {
        let mut reg = sh.lock();
        let i = reg.ips.entry(ip).or_default();
        if i.conns >= sh.cfg.max_conns_per_ip {
            return;
        }
        i.conns += 1;
    }
    let _guard = IpGuard { sh: &sh, ip };
    let (mut sink, mut stream) = ws.split();
    let (tx, mut rx) = mpsc::channel::<Message>(256);
    let mut writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            let close = matches!(m, Message::Close(_));
            if sink.send(m).await.is_err() || close {
                break;
            }
        }
        let _ = sink.close().await;
    });

    let mut joined: Option<Joined> = None;
    let mut tokens = 4.0 * sh.cfg.msgs_per_sec;
    let mut last = Instant::now();
    let started = Instant::now();
    loop {
        let wait = if joined.is_some() { sh.cfg.conn_idle } else { sh.cfg.hello_timeout.saturating_sub(started.elapsed()) };
        let next = tokio::select! {
            n = tokio::time::timeout(wait, stream.next()) => n,
            _ = &mut writer => break, // le serveur a fermé cette connexion (exclusion, remplacement, expiration)
        };
        let Ok(next) = next else { break };
        let Some(Ok(frame)) = next else { break };
        let text = match frame {
            Message::Text(t) => t,
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => break, // binaire / fragments inattendus
        };
        // limite de débit (seau à jetons)
        let now = Instant::now();
        tokens = (tokens + now.saturating_duration_since(last).as_secs_f64() * sh.cfg.msgs_per_sec).min(4.0 * sh.cfg.msgs_per_sec);
        last = now;
        if tokens < 1.0 {
            err(&tx, "rate_limited");
            if joined.is_none() {
                break;
            }
            continue;
        }
        tokens -= 1.0;
        let Ok(msg) = serde_json::from_str::<Value>(text.as_str()) else {
            err(&tx, "bad_message");
            if joined.is_none() {
                break;
            }
            continue;
        };
        match &joined {
            None => match msg["t"].as_str() {
                Some("create" | "join") => match enter(&sh, ip, &msg, &tx) {
                    Ok(j) => joined = Some(j),
                    Err(code) => {
                        err(&tx, code);
                        break;
                    }
                },
                Some("ping") => send(&tx, &json!({"t": "pong"})),
                _ => {
                    err(&tx, "bad_message");
                    break;
                }
            },
            Some(j) => {
                if !handle(&sh, j, &msg, &tx) {
                    break;
                }
            }
        }
    }
    if let Some(j) = &joined {
        disconnected(&sh, j);
    }
    close(&tx);
    drop(tx);
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
    // Fermeture propre : on laisse le client finir d'envoyer et répondre à la fermeture avant de lâcher la socket. Fermer d'un coup
    // alors qu'il a encore des données en route provoque une réinitialisation (RST) qui lui fait perdre l'erreur qu'on vient de lui
    // envoyer (« pseudo pris »…) : il croirait à une coupure réseau.
    let _ = tokio::time::timeout(sh.cfg.hello_timeout.min(Duration::from_secs(1)), async { while let Some(Ok(_)) = stream.next().await {} }).await;
}

/// Lance le serveur sur `listener` jusqu'à ce que `stop` passe à `true`.
pub async fn serve(listener: TcpListener, cfg: Config, mut stop: watch::Receiver<bool>) {
    let sh = Arc::new(Shared { cfg, reg: Mutex::new(Registry { sessions: HashMap::new(), expired: HashMap::new(), ips: HashMap::new(), next_conn: 0 }) });
    let slots = Arc::new(tokio::sync::Semaphore::new(sh.cfg.max_conns_total));
    let reaper = {
        let sh = sh.clone();
        let tick = (sh.cfg.grace / 4).clamp(Duration::from_millis(20), Duration::from_secs(5));
        tokio::spawn(async move {
            let mut iv = tokio::time::interval(tick);
            loop {
                iv.tick().await;
                reap(&sh);
            }
        })
    };
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            acc = listener.accept() => {
                let Ok((stream, addr)) = acc else { continue };
                let Ok(slot) = slots.clone().try_acquire_owned() else { continue }; // saturé : la connexion est simplement refusée
                let sh = sh.clone();
                tokio::spawn(async move {
                    connection(sh, stream, addr.ip()).await;
                    drop(slot);
                });
            }
        }
    }
    reaper.abort();
}


/// Entrée `X-Forwarded-For` du joueur, comptée depuis la fin (`hops` = 1 : la dernière). Trop peu d'entrées : la première.
fn client_from_xff(header: &str, hops: usize) -> Option<String> {
    let parts: Vec<&str> = header.split(',').map(str::trim).collect();
    let i = parts.len().saturating_sub(hops.max(1));
    parts.get(i).map(|s| s.to_string())
}

#[cfg(test)]
mod xff_tests {
    use super::client_from_xff;

    #[test]
    fn counts_from_the_end_so_forged_entries_are_ignored() {
        assert_eq!(client_from_xff("6.6.6.6, 1.2.3.4, 10.0.0.1", 2).as_deref(), Some("1.2.3.4"));
        assert_eq!(client_from_xff("6.6.6.6, 1.2.3.4", 1).as_deref(), Some("1.2.3.4"));
        assert_eq!(client_from_xff("1.2.3.4", 3).as_deref(), Some("1.2.3.4"));
    }
}
