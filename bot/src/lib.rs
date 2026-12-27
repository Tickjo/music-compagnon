//! Serveur du bot Discord global de Music Compagnon.
//!
//! Le jeton du bot reste ICI (variable d'environnement du serveur) : aucune application n'en a jamais connaissance. Chaque application
//! s'identifie avec son propre jeton OAuth2 Discord (vérifié auprès de Discord, jamais conservé), puis envoie au serveur les pistes
//! de ses fichiers locaux, déjà encodées en Ogg/Opus, que le bot joue dans le salon vocal où l'utilisateur se trouve réellement.
//!
//! Sécurité, en bref :
//! * identité = compte Discord vérifié par Discord ; aucun pseudo ni identifiant n'est cru sur parole ;
//! * le bot ne rejoint que le salon vocal où l'hôte est présent à cet instant (vérifié par la passerelle Discord), une session par serveur ;
//! * seul l'hôte lance, arrête, envoie des pistes et autorise des amis ; un ami autorisé doit être présent dans le salon vocal pour
//!   envoyer des commandes (depuis l'application ou Discord), qui ne font que passer par le serveur jusqu'à l'application de l'hôte ;
//! * toutes les entrées sont revérifiées (taille, types, identifiants, format Ogg), avec limites de débit, de mémoire et de connexions ;
//! * déconnexion de l'hôte : délai de grâce puis arrêt et départ du salon ; session expirée après inactivité, salon vide ou durée max ;
//! * rien de sensible n'est renvoyé aux clients (ni jeton, ni adresse IP) et aucun message du bot n'interprète de mention.

#![allow(clippy::result_large_err)] // le type de retour du rappel de poignée de main est imposé par tokio-tungstenite

pub mod discord;
pub mod fake;
pub mod proto;
pub mod track;
#[cfg(feature = "discord")]
pub mod real;

use discord::{Command, Discord, DiscordEvent, IdError, Identity, Kind, Reply};
use futures_util::{SinkExt, StreamExt};
use proto::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use track::Track;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::{Message, handshake::server::{Request, Response}, protocol::WebSocketConfig};

/// Réglages du serveur (les valeurs par défaut sont celles de la production ; les tests les raccourcissent).
#[derive(Clone, Debug)]
pub struct Config {
    pub max_sessions: usize,
    /// Mémoire maximale occupée par les pistes de toutes les sessions (octets).
    pub max_total_bytes: usize,
    /// Une session sans lecture (rien ou pause) depuis ce temps est arrêtée.
    pub idle_ttl: Duration,
    pub max_life: Duration,
    /// Temps accordé à l'hôte déconnecté pour revenir avant l'arrêt de sa session.
    pub owner_grace: Duration,
    /// Temps sans aucun humain dans le salon vocal avant que le bot le quitte.
    pub empty_ttl: Duration,
    pub conn_idle: Duration,
    pub hello_timeout: Duration,
    /// Délai accordé à Discord pour vérifier un jeton.
    pub id_timeout: Duration,
    pub max_bad_hellos: usize,
    pub block_for: Duration,
    pub max_conns_per_ip: usize,
    pub max_conns_total: usize,
    pub trust_proxy: bool,
    pub proxy_hops: usize,
    /// Hébergement Fly.io : lui seul écrit `Fly-Client-IP`. Partout ailleurs cet en-tête vient du client, qui pourrait changer
    /// d'adresse à volonté et contourner toutes les limites par IP.
    pub fly: bool,
    pub msgs_per_sec: f64,
    /// Intervalle minimal entre deux commandes d'un même ami.
    pub ctl_interval: Duration,
    /// Écart minimal entre deux changements du statut d'un salon.
    pub status_gap: Duration,
    pub max_allowed: usize,
    pub reap_every: Duration,
    /// Délai laissé à l'application de l'hôte pour répondre à une commande Discord.
    pub cmd_timeout: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            max_sessions: 40,
            max_total_bytes: 128 * 1024 * 1024,
            idle_ttl: Duration::from_secs(30 * 60),
            max_life: Duration::from_secs(8 * 3600),
            owner_grace: Duration::from_secs(30),
            empty_ttl: Duration::from_secs(180),
            conn_idle: Duration::from_secs(60),
            hello_timeout: Duration::from_secs(10),
            id_timeout: Duration::from_secs(8),
            max_bad_hellos: 10,
            block_for: Duration::from_secs(300),
            max_conns_per_ip: 10,
            max_conns_total: 400,
            trust_proxy: false,
            proxy_hops: 1,
            fly: false,
            // une application enchaîne plusieurs messages par titre (piste, lecture, état, paroles) : « suivant » répété ne
            // doit pas faire perdre un arrêt ou un départ
            msgs_per_sec: 25.0,
            ctl_interval: Duration::from_millis(250),
            status_gap: Duration::from_millis(2500),
            max_allowed: 8,
            reap_every: Duration::from_secs(5),
            cmd_timeout: Duration::from_secs(10),
        }
    }
}

type Tx = mpsc::Sender<Message>;

struct Me {
    conn: u64,
    tx: Tx,
}

struct Session {
    guild: u64,
    guild_name: String,
    channel: u64,
    channel_name: String,
    owner: u64,
    owner_name: String,
    allowed: BTreeMap<u64, String>,
    /// Amis autorisés actuellement connectés à cette session.
    joined: BTreeSet<u64>,
    tracks: HashMap<u32, Arc<Track>>,
    current: Option<u32>,
    generation: u64,
    paused: bool,
    volume: f32,
    last_state: Option<Value>,
    /// Statut écrit sous le nom du salon, et quand.
    status: String,
    status_at: Option<Instant>,
    created: Instant,
    last_active: Instant,
    owner_gone: Option<Instant>,
    empty_since: Option<Instant>,
}

impl Session {
    fn bytes(&self) -> usize {
        self.tracks.values().map(|t| t.len()).sum()
    }
}

#[derive(Default)]
struct IpInfo {
    bad: VecDeque<Instant>,
    blocked_until: Option<Instant>,
    conns: usize,
}

#[derive(Default)]
struct Registry {
    sessions: HashMap<u64, Session>,
    conns: HashMap<u64, Me>,
    ips: HashMap<IpAddr, IpInfo>,
    next_conn: u64,
    /// Commandes Discord transmises à un hôte et en attente de sa réponse : numéro → (hôte, réponse).
    replies: HashMap<u64, (u64, oneshot::Sender<Reply>)>,
    next_rid: u64,
    /// Dernière commande Discord de chaque personne.
    last_cmd: HashMap<u64, Instant>,
}

pub struct Shared {
    cfg: Config,
    reg: Mutex<Registry>,
    discord: Arc<dyn Discord>,
    identity: Arc<dyn Identity>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.reg.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn send(tx: &Tx, v: &Value) {
    let _ = tx.try_send(Message::text(v.to_string()));
}

fn close(tx: &Tx) {
    let _ = tx.try_send(Message::Close(None));
}

fn err(tx: &Tx, code: &str) {
    send(tx, &json!({"t": "error", "code": code}));
}

fn err_msg(tx: &Tx, code: &str, msg: &str) {
    send(tx, &json!({"t": "error", "code": code, "msg": clean_text(msg, 200)}));
}

fn people(list: impl Iterator<Item = (u64, String)>) -> Vec<Value> {
    list.map(|(id, name)| json!({"id": id.to_string(), "name": name})).collect()
}

fn session_json(s: &Session, me: u64) -> Value {
    json!({
        "t": "session", "guild": s.guild.to_string(), "guild_name": s.guild_name,
        "channel": {"id": s.channel.to_string(), "name": s.channel_name},
        "owner": {"id": s.owner.to_string(), "name": s.owner_name}, "mine": s.owner == me,
        "allowed": people(s.allowed.iter().map(|(i, n)| (*i, n.clone()))),
        "paused": s.paused, "volume": s.volume, "current": s.current,
    })
}

/// Connexion d'un utilisateur identifié.
struct Ctx {
    id: u64,
    name: String,
    conn: u64,
    tx: Tx,
    guilds: Vec<u64>,
    last_ctl: Option<Instant>,
    /// Dernière relecture de l'identité à la demande (limitée : elle interroge Discord).
    last_identify: Option<Instant>,
}

/// Piste en cours de réception.
struct Incoming {
    guild: u64,
    id: u32,
    /// Taille annoncée ; `None` : envoi au fil de l'encodage, terminé par `track_end`.
    size: Option<usize>,
    track: Arc<Track>,
    /// Piste retirée pendant son envoi : les morceaux déjà en route sont ignorés sans erreur.
    discard: bool,
}

/// Un envoi abandonné (connexion coupée, piste retirée) ne fait pas attendre le lecteur.
impl Drop for Incoming {
    fn drop(&mut self) {
        self.track.close();
    }
}

async fn guilds_json(sh: &Shared, cx: &Ctx) -> Value {
    let mut out = Vec::new();
    for g in sh.discord.guilds().await.into_iter().filter(|g| cx.guilds.contains(&g.id)).take(100) {
        let ch = sh.discord.voice_of(g.id, cx.id).await;
        let session = sh.lock().sessions.get(&g.id).map(|s| json!({"owner": s.owner_name, "mine": s.owner == cx.id, "allowed": s.allowed.contains_key(&cx.id)}));
        out.push(json!({"id": g.id.to_string(), "name": clean_text(&g.name, 100), "channel": ch.map(|c| json!({"id": c.id.to_string(), "name": clean_text(&c.name, 100)})), "session": session}));
    }
    json!({"t": "guilds", "guilds": out})
}

fn owned(reg: &Registry, user: u64) -> Option<u64> {
    reg.sessions.values().find(|s| s.owner == user).map(|s| s.guild)
}

/// Termine une session : l'hôte et les amis connectés sont prévenus, le bot s'arrête et quitte le salon, les pistes sont libérées.
async fn end_session(sh: &Shared, guild: u64, reason: &str) {
    let (txs, written): (Vec<Tx>, Option<u64>) = {
        let mut reg = sh.lock();
        let Some(s) = reg.sessions.remove(&guild) else { return };
        let written = (!s.status.is_empty()).then_some(s.channel);
        (std::iter::once(s.owner).chain(s.joined.iter().copied()).filter_map(|u| reg.conns.get(&u).map(|m| m.tx.clone())).collect(), written)
    };
    // on efface avant de quitter le salon : ensuite le bot n'en a plus le droit
    if let Some(channel) = written {
        let _ = sh.discord.status(channel, String::new()).await;
    }
    sh.discord.stop(guild).await;
    sh.discord.leave(guild).await;
    for tx in txs {
        send(&tx, &json!({"t": "closed", "guild": guild.to_string(), "reason": reason}));
    }
}

/// Le bot rejoint le salon vocal où `user` se trouve et ouvre sa session. `Err` : code d'erreur et détail.
async fn open_session(sh: &Shared, guild: u64, user: u64, name: &str, english: bool) -> Result<(), (&'static str, String)> {
    let fail = |code: &'static str| (code, String::new());
    let Some(g) = sh.discord.guilds().await.into_iter().find(|g| g.id == guild) else { return Err(fail("no_bot")) };
    // l'hôte doit être dans un salon vocal de ce serveur MAINTENANT (la passerelle Discord en fait foi, pas le client)
    let Some(chan) = sh.discord.voice_of(guild, user).await else { return Err(fail("not_in_voice")) };
    {
        let mut reg = sh.lock();
        if reg.sessions.contains_key(&guild) || owned(&reg, user).is_some() {
            return Err(fail("busy"));
        }
        if reg.sessions.len() >= sh.cfg.max_sessions {
            return Err(fail("server_full"));
        }
        let now = Instant::now();
        // la place est réservée avant d'attendre Discord : deux demandes simultanées ne peuvent pas déplacer le bot l'une sur l'autre
        reg.sessions.insert(guild, Session {
            guild, guild_name: clean_text(&g.name, 100), channel: chan.id, channel_name: clean_text(&chan.name, 100),
            owner: user, owner_name: name.to_string(), allowed: BTreeMap::new(), joined: BTreeSet::new(), tracks: HashMap::new(),
            current: None, generation: 0, paused: false, volume: 0.5, last_state: None, status: String::new(), status_at: None, created: now, last_active: now, owner_gone: None, empty_since: None,
        });
    }
    if let Err(why) = sh.discord.join(guild, chan.id).await {
        let mut reg = sh.lock();
        if reg.sessions.get(&guild).is_some_and(|s| s.owner == user) {
            reg.sessions.remove(&guild);
        }
        return Err(("join_failed", why));
    }
    sh.discord.say(chan.id, join_notice(english, &chan.name, name)).await;
    Ok(())
}

async fn start(sh: &Shared, cx: &Ctx, msg: &Value) {
    let tx = &cx.tx;
    let Some(guild) = parse_id(&msg["guild"]) else { return err(tx, "bad_message") };
    let english = msg["lang"].as_str() == Some("en");
    if let Err((code, why)) = open_session(sh, guild, cx.id, &cx.name, english).await {
        return if why.is_empty() { err(tx, code) } else { err_msg(tx, code, &why) };
    }
    let reply = sh.lock().sessions.get(&guild).map(|s| session_json(s, cx.id));
    match reply {
        Some(r) => send(tx, &r),
        None => err(tx, "no_session"), // la session a été fermée entre-temps (délai de grâce, arrêt du serveur…)
    }
}

async fn join(sh: &Shared, cx: &Ctx, msg: &Value) {
    let tx = &cx.tx;
    let Some(guild) = parse_id(&msg["guild"]) else { return err(tx, "bad_message") };
    let channel = {
        let reg = sh.lock();
        let Some(s) = reg.sessions.get(&guild) else { return err(tx, "no_session") };
        if s.owner == cx.id || !s.allowed.contains_key(&cx.id) {
            return err(tx, "not_allowed");
        }
        s.channel
    };
    if sh.discord.voice_of(guild, cx.id).await.map(|c| c.id) != Some(channel) {
        return err(tx, "not_in_voice");
    }
    let reply = {
        let mut reg = sh.lock();
        let Some(s) = reg.sessions.get_mut(&guild) else { return err(tx, "no_session") };
        if !s.allowed.contains_key(&cx.id) {
            return err(tx, "not_allowed");
        }
        s.joined.insert(cx.id);
        (session_json(s, cx.id), s.last_state.clone())
    };
    send(tx, &reply.0);
    if let Some(st) = reply.1 {
        send(tx, &st);
    }
}

/// Commande d'un ami autorisé : relayée telle quelle (après vérification) à l'application de l'hôte, qui l'exécute ou non.
async fn ctl(sh: &Shared, cx: &mut Ctx, msg: &Value) {
    let tx = cx.tx.clone();
    let Some(a) = msg["a"].as_str().filter(|a| CTL_ACTIONS.contains(a)) else { return err(&tx, "bad_message") };
    let v = match msg.get("v") {
        None | Some(Value::Null) => None,
        Some(x) => match x.as_f64().filter(|f| f.is_finite()) {
            Some(f) => Some(f.clamp(0.0, 1.0)),
            None => return err(&tx, "bad_message"),
        },
    };
    let now = Instant::now();
    if cx.last_ctl.is_some_and(|t| now.saturating_duration_since(t) < sh.cfg.ctl_interval) {
        return err(&tx, "rate_limited");
    }
    cx.last_ctl = Some(now);
    let n = |k: &str| msg[k].as_u64().map(|x| x.min(100_000));
    match host_of_friend(sh, cx).await {
        Ok(o) => send(&o, &json!({"t": "ctl", "from": {"id": cx.id.to_string(), "name": cx.name}, "a": a, "v": v, "list": n("list"), "i": n("i")})),
        Err(code) => err(&tx, code),
    }
}

/// L'application de l'hôte de la session que suit cet ami, s'il est autorisé et dans le salon vocal.
async fn host_of_friend(sh: &Shared, cx: &Ctx) -> Result<Tx, &'static str> {
    let (guild, channel) = {
        let reg = sh.lock();
        match reg.sessions.values().find(|s| s.joined.contains(&cx.id)) {
            Some(s) if s.allowed.contains_key(&cx.id) => (s.guild, s.channel),
            _ => return Err("not_allowed"),
        }
    };
    // l'autorisation ne vaut que tant que l'ami est dans le salon vocal
    if sh.discord.voice_of(guild, cx.id).await.map(|c| c.id) != Some(channel) {
        return Err("not_in_voice");
    }
    let reg = sh.lock();
    reg.sessions.get(&guild).and_then(|s| reg.conns.get(&s.owner)).map(|m| m.tx.clone()).ok_or("owner_away")
}

/// Un ami demande à voir les playlists ou la file de l'hôte.
async fn browse(sh: &Shared, cx: &Ctx, msg: &Value) {
    if msg["kind"] == "art" {
        let Some(art) = msg["art"].as_str().filter(|a| valid_art_id(a)) else { return err(&cx.tx, "bad_message") };
        return match host_of_friend(sh, cx).await {
            Ok(o) => send(&o, &json!({"t": "browse", "from": {"id": cx.id.to_string()}, "kind": "art", "art": art})),
            Err(code) => err(&cx.tx, code),
        };
    }
    let Some(kind) = msg["kind"].as_str().filter(|k| matches!(*k, "lists" | "tracks" | "queue")) else { return err(&cx.tx, "bad_message") };
    let n = |k: &str| msg[k].as_u64().unwrap_or(0).min(100_000);
    match host_of_friend(sh, cx).await {
        Ok(o) => send(&o, &json!({"t": "browse", "from": {"id": cx.id.to_string()}, "kind": kind, "list": n("list"), "offset": n("offset")})),
        Err(code) => err(&cx.tx, code),
    }
}

/// Réponse de l'hôte : nettoyée, puis remise au seul ami autorisé qui l'attend.
fn library_page(sh: &Shared, cx: &Ctx, msg: &Value) {
    let Some(to) = parse_id(&msg["to"]) else { return err(&cx.tx, "bad_message") };
    let n = |v: &Value| v.as_u64().unwrap_or(0).min(100_000);
    let kind = msg["kind"].as_str().filter(|k| matches!(*k, "lists" | "tracks" | "queue")).unwrap_or("");
    let items: Vec<Value> = msg["items"]
        .as_array()
        .map(|a| a.iter().take(BROWSE_PAGE).map(|x| json!({"n": clean_text(x["n"].as_str().unwrap_or(""), 70), "s": clean_text(x["s"].as_str().unwrap_or(""), 40), "i": n(&x["i"]), "c": x["c"].as_str().filter(|c| valid_art_id(c)).unwrap_or("")})).collect())
        .unwrap_or_default();
    if let Some(t) = friend_of_host(sh, cx, to) {
        send(&t, &json!({"t": "library", "kind": kind, "list": n(&msg["list"]), "offset": n(&msg["offset"]), "total": n(&msg["total"]), "items": items}));
    }
}

/// La connexion de `to`, s'il est un ami autorisé qui suit la session de cet hôte.
fn friend_of_host(sh: &Shared, cx: &Ctx, to: u64) -> Option<Tx> {
    let reg = sh.lock();
    let s = reg.sessions.values().find(|s| s.owner == cx.id)?;
    if !s.joined.contains(&to) || !s.allowed.contains_key(&to) {
        return None;
    }
    reg.conns.get(&to).map(|m| m.tx.clone())
}

/// Vignette d'une pochette envoyée par l'hôte à un ami : identifiant et données (base64) vérifiés.
fn art_page(sh: &Shared, cx: &Ctx, msg: &Value) {
    let (Some(to), Some(art), Some(data)) = (
        parse_id(&msg["to"]),
        msg["art"].as_str().filter(|a| valid_art_id(a)),
        msg["d"].as_str().filter(|d| d.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))),
    ) else {
        return err(&cx.tx, "bad_message");
    };
    if let Some(t) = friend_of_host(sh, cx, to) {
        send(&t, &json!({"t": "art", "art": art, "d": data}));
    }
}

fn total_bytes(reg: &Registry) -> usize {
    reg.sessions.values().map(Session::bytes).sum()
}

fn announce(sh: &Shared, cx: &Ctx, msg: &Value, up: &mut Option<Incoming>) {
    let tx = &cx.tx;
    let stream = msg["stream"].as_bool().unwrap_or(false);
    let size = msg["size"].as_u64().and_then(|s| usize::try_from(s).ok());
    let Some(id) = msg["id"].as_u64().and_then(|i| u32::try_from(i).ok()).filter(|_| stream || size.is_some()) else { return err(tx, "bad_message") };
    let size = if stream { None } else { size };
    if size.is_some_and(|s| s == 0 || s > MAX_TRACK) {
        return err(tx, "too_big");
    }
    *up = None;
    let mut reg = sh.lock();
    let Some(guild) = owned(&reg, cx.id) else { return err(tx, "no_session") };
    let total = total_bytes(&reg);
    let Some(s) = reg.sessions.get_mut(&guild) else { return err(tx, "no_session") };
    let replaced = s.tracks.get(&id).map_or(0, |t| t.len());
    if s.tracks.len() - usize::from(s.tracks.contains_key(&id)) >= MAX_TRACKS || total - replaced + size.unwrap_or(0) > sh.cfg.max_total_bytes {
        return err(tx, if s.tracks.len() >= MAX_TRACKS { "too_many" } else { "server_full" });
    }
    let track = Arc::new(Track::default());
    if stream {
        s.tracks.insert(id, track.clone()); // jouable avant la fin de l'envoi
    }
    *up = Some(Incoming { guild, id, size, track, discard: false });
}

fn chunk(sh: &Shared, cx: &Ctx, data: &[u8], up: &mut Option<Incoming>) {
    let tx = &cx.tx;
    let Some(inc) = up.as_mut() else { return err(tx, "bad_message") };
    if inc.discard {
        return;
    }
    let got = inc.track.len();
    if data.is_empty() || data.len() > MAX_CHUNK || got + data.len() > inc.size.unwrap_or(MAX_TRACK) || (got == 0 && !data.starts_with(b"OggS")) {
        return refuse(sh, cx, up, "bad_upload");
    }
    let mut reg = sh.lock();
    let total = total_bytes(&reg);
    if !reg.sessions.get(&inc.guild).is_some_and(|s| s.owner == cx.id) {
        drop(reg);
        *up = None;
        return err(tx, "no_session");
    }
    // une piste envoyée au fil de l'eau occupe déjà la mémoire ; sinon elle est comptée à l'arrivée du dernier morceau
    if inc.size.is_none() && total + data.len() > sh.cfg.max_total_bytes {
        drop(reg);
        return refuse(sh, cx, up, "server_full");
    }
    inc.track.push(data);
    if inc.size != Some(inc.track.len()) {
        return;
    }
    let Some(inc) = up.take() else { return };
    inc.track.close();
    let Some(s) = reg.sessions.get_mut(&inc.guild) else { return err(tx, "no_session") };
    let replaced = s.tracks.get(&inc.id).map_or(0, |t| t.len());
    if total - replaced + inc.track.len() > sh.cfg.max_total_bytes {
        return err(tx, "server_full");
    }
    s.tracks.insert(inc.id, inc.track.clone());
    s.last_active = Instant::now();
    send(tx, &json!({"t": "stored", "id": inc.id}));
}

/// Abandonne l'envoi en cours et retire ce qui en a été reçu.
fn refuse(sh: &Shared, cx: &Ctx, up: &mut Option<Incoming>, code: &str) {
    if let Some(inc) = up.take().filter(|i| i.size.is_none())
        && let Some(s) = sh.lock().sessions.get_mut(&inc.guild)
    {
        s.tracks.remove(&inc.id);
    }
    err(&cx.tx, code);
}

/// Fin d'un envoi au fil de l'eau.
fn track_end(sh: &Shared, cx: &Ctx, msg: &Value, up: &mut Option<Incoming>) {
    let tx = &cx.tx;
    let id = msg["id"].as_u64().and_then(|i| u32::try_from(i).ok());
    if !up.as_ref().is_some_and(|i| i.size.is_none() && Some(i.id) == id) {
        return err(tx, "bad_upload");
    }
    if up.as_ref().is_some_and(|i| i.track.is_empty()) {
        return refuse(sh, cx, up, "bad_upload");
    }
    let Some(inc) = up.take() else { return };
    inc.track.close();
    let mut reg = sh.lock();
    let Some(s) = reg.sessions.get_mut(&inc.guild).filter(|s| s.owner == cx.id) else { return err(tx, "no_session") };
    s.last_active = Instant::now();
    send(tx, &json!({"t": "stored", "id": inc.id}));
}

/// Sanitise l'état publié par l'hôte avant de le relayer aux amis : rien d'autre que ces champs, bornés et typés.
fn clean_state(m: &Value) -> Value {
    let n = |k: &str| m[k].as_u64().map(|v| v.min(100_000));
    let repeat = m["repeat"].as_str().filter(|r| ["off", "all", "one"].contains(r)).unwrap_or("off");
    json!({
        "t": "state", "title": clean_text(m["title"].as_str().unwrap_or(""), 120), "artist": clean_text(m["artist"].as_str().unwrap_or(""), 120),
        "number": n("number"), "total": n("total"), "playing": m["playing"].as_bool().unwrap_or(false),
        "shuffle": m["shuffle"].as_bool().unwrap_or(false), "repeat": repeat,
        "volume": m["volume"].as_f64().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0)),
    })
}

/// Commandes de l'hôte.
async fn owner_cmd(sh: &Shared, cx: &Ctx, t: &str, msg: &Value) {
    let tx = &cx.tx;
    let guild = {
        let reg = sh.lock();
        match owned(&reg, cx.id) {
            Some(g) => g,
            None => return err(tx, "no_session"),
        }
    };
    match t {
        "play" => {
            let Some(id) = msg["id"].as_u64().and_then(|i| u32::try_from(i).ok()) else { return err(tx, "bad_message") };
            let go = {
                let mut reg = sh.lock();
                let Some(s) = reg.sessions.get_mut(&guild) else { return err(tx, "no_session") };
                let Some(data) = s.tracks.get(&id).cloned() else { return err(tx, "no_track") };
                s.generation += 1;
                s.current = Some(id);
                s.paused = false;
                s.last_active = Instant::now();
                (data, s.volume, s.generation)
            };
            if let Err(why) = sh.discord.play(guild, go.0, go.1, go.2).await {
                if let Some(s) = sh.lock().sessions.get_mut(&guild) {
                    s.current = None;
                }
                err_msg(tx, "play_failed", &why);
            } else {
                // l'application cale sa position (paroles) sur le départ réel de la lecture
                send(tx, &json!({"t": "started", "id": id}));
            }
        }
        "pause" | "resume" => {
            let paused = t == "pause";
            if let Some(s) = sh.lock().sessions.get_mut(&guild) {
                s.paused = paused;
                s.last_active = Instant::now();
            }
            sh.discord.pause(guild, paused).await;
        }
        "volume" => {
            let Some(v) = msg["v"].as_f64().filter(|v| v.is_finite()) else { return err(tx, "bad_message") };
            let v = v.clamp(0.0, 1.0) as f32;
            if let Some(s) = sh.lock().sessions.get_mut(&guild) {
                s.volume = v;
            }
            sh.discord.set_volume(guild, v).await;
        }
        "stop" => {
            if let Some(s) = sh.lock().sessions.get_mut(&guild) {
                s.current = None;
                s.last_active = Instant::now();
            }
            sh.discord.stop(guild).await;
        }
        "drop" => {
            let Some(id) = msg["id"].as_u64().and_then(|i| u32::try_from(i).ok()) else { return err(tx, "bad_message") };
            if let Some(s) = sh.lock().sessions.get_mut(&guild) {
                s.tracks.remove(&id);
            }
        }
        "status" => {
            let Some(text) = msg["text"].as_str() else { return err(tx, "bad_message") };
            let text = clean_text(text, 500);
            let channel = {
                let mut reg = sh.lock();
                let Some(s) = reg.sessions.get_mut(&guild) else { return };
                // l'application espace déjà les envois ; le serveur ne fait pas confiance pour autant (effacer reste toujours permis)
                let too_soon = !text.is_empty() && s.status_at.is_some_and(|t| t.elapsed() < sh.cfg.status_gap);
                if text == s.status || too_soon {
                    return;
                }
                s.status = text.clone();
                s.status_at = Some(Instant::now());
                s.channel
            };
            if sh.discord.status(channel, text).await.is_err() {
                err(tx, "status_denied");
            }
        }
        "leave" => end_session(sh, guild, "left").await,
        "state" => {
            let st = clean_state(msg);
            let targets: Vec<Tx> = {
                let mut reg = sh.lock();
                let Some(s) = reg.sessions.get_mut(&guild) else { return };
                s.last_state = Some(st.clone());
                let joined: Vec<u64> = s.joined.iter().copied().collect();
                joined.iter().filter_map(|u| reg.conns.get(u).map(|m| m.tx.clone())).collect()
            };
            for t in targets {
                send(&t, &st);
            }
        }
        "members" => {
            let (channel, allowed) = {
                let reg = sh.lock();
                let Some(s) = reg.sessions.get(&guild) else { return };
                (s.channel, s.allowed.keys().copied().collect::<BTreeSet<_>>())
            };
            send(tx, &members_json(sh, guild, channel, cx.id, &allowed).await);
        }
        "transfer" => {
            let Some(target) = parse_id(&msg["user"]) else { return err(tx, "bad_message") };
            if let Err(code) = transfer_host(sh, guild, cx.id, target).await {
                err(tx, code);
            }
        }
        "allow" | "deny" => {
            let Some(target) = parse_id(&msg["user"]) else { return err(tx, "bad_message") };
            if let Err(code) = set_allowed(sh, guild, cx.id, target, t == "allow").await {
                err(tx, code);
            }
        }
        _ => err(tx, "bad_message"),
    }
}

/// Donne ou retire à `target` le droit de commander la session ; l'hôte et la personne sont prévenus. Rend son nom.
async fn set_allowed(sh: &Shared, guild: u64, owner: u64, target: u64, allow: bool) -> Result<String, &'static str> {
    if target == owner {
        return Err("bad_message");
    }
    let Some(channel) = sh.lock().sessions.get(&guild).map(|s| s.channel) else { return Err("no_session") };
    let name = if allow {
        // on n'autorise que quelqu'un qui est dans le salon en ce moment ; son nom vient de Discord, pas du client
        match sh.discord.voice_members(guild, channel).await.into_iter().find(|p| p.id == target) {
            Some(p) => Some(clean_text(&p.name, 40)),
            None => return Err("not_in_voice"),
        }
    } else {
        None
    };
    let (shown, owner_reply, target_tx, was_joined) = {
        let mut reg = sh.lock();
        let Some(s) = reg.sessions.get_mut(&guild) else { return Err("no_session") };
        let mut was_joined = false;
        let shown = match name {
            Some(n) => {
                if !s.allowed.contains_key(&target) && s.allowed.len() >= sh.cfg.max_allowed {
                    return Err("too_many");
                }
                s.allowed.insert(target, n.clone());
                n
            }
            None => {
                was_joined = s.joined.remove(&target);
                s.allowed.remove(&target).unwrap_or_default()
            }
        };
        let reply = session_json(s, owner);
        (shown, reg.conns.get(&owner).map(|m| (m.tx.clone(), reply)), reg.conns.get(&target).map(|m| m.tx.clone()), was_joined)
    };
    if let Some((tx, reply)) = owner_reply {
        send(&tx, &reply);
    }
    if let Some(tt) = target_tx {
        send(&tt, &json!({"t": "allowance", "guild": guild.to_string(), "allowed": allow}));
        if was_joined {
            send(&tt, &json!({"t": "closed", "guild": guild.to_string(), "reason": "denied"}));
        }
    }
    Ok(shown)
}

/// Passe la main : `target` (dans le salon, avec son application connectée) devient l'hôte, et la musique vient désormais de ses
/// fichiers. L'ancien hôte reste autorisé à commander. Rend le nom du nouvel hôte.
async fn transfer_host(sh: &Shared, guild: u64, owner: u64, target: u64) -> Result<String, &'static str> {
    if target == owner {
        return Err("bad_message");
    }
    let Some(channel) = sh.lock().sessions.get(&guild).map(|s| s.channel) else { return Err("no_session") };
    let Some(person) = sh.discord.voice_members(guild, channel).await.into_iter().find(|p| p.id == target) else { return Err("not_in_voice") };
    let name = clean_text(&person.name, 40);
    let (messages, written) = {
        let mut reg = sh.lock();
        let Some(new_tx) = reg.conns.get(&target).map(|m| m.tx.clone()) else { return Err("no_app") };
        if owned(&reg, target).is_some() {
            return Err("busy");
        }
        let old_tx = reg.conns.get(&owner).map(|m| m.tx.clone());
        let friends: Vec<(u64, Tx)> = reg.sessions.get(&guild).map_or_else(Vec::new, |s| s.joined.iter().filter(|u| **u != target).filter_map(|u| reg.conns.get(u).map(|m| (*u, m.tx.clone()))).collect());
        let Some(s) = reg.sessions.get_mut(&guild).filter(|s| s.owner == owner) else { return Err("no_session") };
        let written = (!s.status.is_empty()).then_some(s.channel);
        let old_name = std::mem::replace(&mut s.owner_name, name.clone());
        s.owner = target;
        s.owner_gone = None;
        s.allowed.remove(&target);
        s.joined.remove(&target);
        s.allowed.insert(owner, old_name);
        if old_tx.is_some() {
            s.joined.insert(owner);
        }
        // les pistes de l'ancien hôte partent avec lui
        s.tracks.clear();
        s.current = None;
        s.generation += 1;
        s.paused = false;
        s.last_state = None;
        s.status.clear();
        s.status_at = None;
        s.last_active = Instant::now();
        let mut messages = Vec::new();
        if let Some(t) = old_tx {
            // « closed » d'abord : même une application plus ancienne abandonne alors sa lecture
            messages.push((t.clone(), json!({"t": "closed", "guild": guild.to_string(), "reason": "transferred"})));
            messages.push((t, session_json(s, owner)));
        }
        messages.push((new_tx, session_json(s, target)));
        messages.extend(friends.into_iter().filter(|(u, _)| *u != owner).map(|(u, t)| (t, session_json(s, u))));
        (messages, written)
    };
    sh.discord.stop(guild).await;
    if let Some(channel) = written {
        let _ = sh.discord.status(channel, String::new()).await;
    }
    for (tx, m) in messages {
        send(&tx, &m);
    }
    Ok(name)
}

/// Texte d'une réponse Discord dans la langue de la personne.
fn say_in(english: bool, fr: &str, en: &str) -> String {
    if english { en.into() } else { fr.into() }
}

fn help_text(english: bool) -> String {
    let mut out = say_in(english, "**Commandes de Music Compagnon**", "**Music Compagnon commands**");
    for c in &COMMANDS {
        out.push_str(&if english { format!("\n`/{}` — {}", c.name, c.help_en) } else { format!("\n`/{}` — {}", c.fr, c.help_fr) });
    }
    out.push_str(&say_in(
        english,
        "\n\nLa musique vient de l'application Music Compagnon de l'hôte : elle doit rester ouverte.",
        "\n\nThe music comes from the host's Music Compagnon app: it has to stay open.",
    ));
    out
}

/// Réponse à une commande Discord. Les commandes de lecture passent à l'application de l'hôte, qui les exécute et répond.
async fn answer(sh: &Shared, c: &Command) -> Reply {
    let en = c.english;
    let private = |fr: &str, e: &str| Reply { text: say_in(en, fr, e), private: true, ..Reply::default() };
    let public = |fr: &str, e: &str| Reply { text: say_in(en, fr, e), private: false, ..Reply::default() };
    let complete = c.kind == Kind::Complete;
    let Some(spec) = COMMANDS.iter().find(|s| s.name == c.name) else { return private("Commande inconnue.", "Unknown command.") };
    if spec.name == "help" {
        return Reply { text: help_text(en), private: true, ..Reply::default() };
    }
    // les propositions suivent la frappe : elles ne comptent pas comme des commandes
    if !complete {
        let mut reg = sh.lock();
        let now = Instant::now();
        if reg.last_cmd.get(&c.user).is_some_and(|t| now.saturating_duration_since(*t) < sh.cfg.ctl_interval) {
            return private("Doucement : attends un instant.", "Slow down: wait a moment.");
        }
        if reg.last_cmd.len() >= 10_000 {
            reg.last_cmd.clear();
        }
        reg.last_cmd.insert(c.user, now);
    }
    if spec.name == "join" {
        let Some(tx) = sh.lock().conns.get(&c.user).map(|m| m.tx.clone()) else {
            return private(
                "Ouvre Music Compagnon sur ton PC et connecte-toi avec Discord (page « Bot Discord ») : la musique vient de tes fichiers.",
                "Open Music Compagnon on your PC and sign in with Discord (\"Discord bot\" page): the music comes from your files.",
            );
        };
        let name = clean_text(&c.user_name, 40);
        return match open_session(sh, c.guild, c.user, &name, en).await {
            Ok(()) => {
                let session = sh.lock().sessions.get(&c.guild).map(|s| session_json(s, c.user));
                if let Some(s) = session {
                    send(&tx, &s);
                }
                public("🎶 J'arrive ! Choisis un titre avec `/jouer` ou une playlist avec `/playlist`.", "🎶 Here I am! Pick a track with `/play` or a playlist with `/playlist`.")
            }
            Err(("not_in_voice", _)) => private("Entre d'abord dans un salon vocal.", "Join a voice channel first."),
            Err(("busy", _)) => private("Le bot est déjà utilisé sur ce serveur (ou tu l'utilises ailleurs).", "The bot is already in use on this server (or you are using it elsewhere)."),
            Err(("server_full", _)) => private("Le serveur du bot est plein : réessaie plus tard.", "The bot server is full: try again later."),
            Err(_) => private("Je n'ai pas pu rejoindre ton salon (ai-je le droit de m'y connecter et de parler ?).", "I could not join your channel (may I connect and speak there?)."),
        };
    }
    let Some((owner, channel, allowed)) = sh.lock().sessions.get(&c.guild).map(|s| (s.owner, s.channel, s.allowed.contains_key(&c.user))) else {
        return private("Le bot n'est pas dans un salon. Utilise `/rejoindre`.", "The bot is not in a voice channel. Use `/join`.");
    };
    let is_owner = c.user == owner;
    // « ce qui joue » et « la suite » sont ouverts à tous ceux qui écoutent
    let listening = matches!(spec.name, "nowplaying" | "queue");
    let host_only = matches!(spec.name, "leave" | "allow" | "deny" | "transfer");
    if !is_owner {
        if host_only {
            return private("Seul l'hôte peut faire ça.", "Only the host can do that.");
        }
        if sh.discord.voice_of(c.guild, c.user).await.map(|v| v.id) != Some(channel) {
            return private("Rejoins le salon vocal du bot.", "Join the bot's voice channel.");
        }
        if !allowed && !listening {
            return private("L'hôte doit d'abord t'autoriser avec `/autoriser`.", "The host has to allow you first with `/allow`.");
        }
    }
    match spec.name {
        "leave" => {
            end_session(sh, c.guild, "left").await;
            public("👋 À bientôt !", "👋 See you!")
        }
        "allow" | "deny" => {
            let Some(target) = c.arg.as_ref().and_then(|a| parse_id(&json!(a))) else { return private("Choisis une personne.", "Pick someone.") };
            let allow = spec.name == "allow";
            match set_allowed(sh, c.guild, owner, target, allow).await {
                Ok(name) if allow => {
                    let n = plain(&name);
                    public(&format!("✅ **{n}** peut commander la musique."), &format!("✅ **{n}** can control the music."))
                }
                Ok(_) => public("Droit retiré.", "Right removed."),
                Err("not_in_voice") => private("Cette personne doit être dans le salon vocal.", "That person has to be in the voice channel."),
                Err("too_many") => private("Trop de personnes autorisées.", "Too many people allowed."),
                Err(_) => private("Impossible (l'hôte a déjà tous les droits).", "Not possible (the host already has every right)."),
            }
        }
        "transfer" => {
            let Some(target) = c.arg.as_ref().and_then(|a| parse_id(&json!(a))) else { return private("Choisis une personne.", "Pick someone.") };
            match transfer_host(sh, c.guild, owner, target).await {
                Ok(name) => {
                    let n = plain(&name);
                    public(&format!("👑 **{n}** est maintenant l'hôte : la musique vient de ses fichiers (`/jouer`, `/playlist`)."), &format!("👑 **{n}** is now the host: the music comes from their files (`/play`, `/playlist`)."))
                }
                Err("not_in_voice") => private("Cette personne doit être dans le salon vocal.", "That person has to be in the voice channel."),
                Err("no_app") => private("Cette personne doit d'abord ouvrir Music Compagnon et se connecter avec Discord.", "That person has to open Music Compagnon and sign in with Discord first."),
                Err("busy") => private("Cette personne utilise déjà le bot sur un autre serveur.", "That person is already using the bot on another server."),
                Err(_) => private("Impossible (tu es déjà l'hôte).", "Not possible (you are already the host)."),
            }
        }
        _ => {
            let (reply, rx) = oneshot::channel();
            let (rid, host) = {
                let mut reg = sh.lock();
                let Some(host) = reg.conns.get(&owner).map(|m| m.tx.clone()) else {
                    return private("L'application de l'hôte n'est pas connectée.", "The host's app is not connected.");
                };
                reg.next_rid += 1;
                let rid = reg.next_rid;
                reg.replies.insert(rid, (owner, reply));
                (rid, host)
            };
            let (action, wait) = if complete { ("complete", Duration::from_secs(2).min(sh.cfg.cmd_timeout)) } else { (spec.name, sh.cfg.cmd_timeout) };
            send(&host, &json!({"t": "cmd", "rid": rid, "a": action, "for": spec.name, "arg": c.arg.as_ref().map(|a| clean_text(a, 200))}));
            let got = tokio::time::timeout(wait, rx).await;
            sh.lock().replies.remove(&rid);
            match got {
                Ok(Ok(r)) => r,
                _ => private("L'application de l'hôte ne répond pas (est-elle à jour ?).", "The host's app is not answering (is it up to date?)."),
            }
        }
    }
}

/// Réponse de l'application de l'hôte à une commande.
fn app_reply(sh: &Shared, cx: &Ctx, msg: &Value) {
    let Some(rid) = msg["rid"].as_u64() else { return err(&cx.tx, "bad_message") };
    let mut reg = sh.lock();
    if reg.replies.get(&rid).is_some_and(|(owner, _)| *owner == cx.id)
        && let Some((_, tx)) = reg.replies.remove(&rid)
    {
        // les retours à la ligne sont gardés (listes) ; les mentions ne sont jamais interprétées par le bot
        let text: String = msg["text"].as_str().unwrap_or("").chars().filter(|c| *c == '\n' || !c.is_control()).take(MAX_REPLY).collect();
        let choices = msg["choices"]
            .as_array()
            .map(|a| a.iter().take(MAX_CHOICES).map(|p| (clean_text(p[0].as_str().unwrap_or(""), 100), clean_text(p[1].as_str().unwrap_or(""), 100))).filter(|(n, v)| !n.is_empty() && !v.is_empty()).collect())
            .unwrap_or_default();
        let page = |k: &str| msg[k].as_str().map(|v| clean_text(v, 90)).filter(|v| !v.is_empty());
        let (prev, next) = (page("prev"), page("next"));
        let pages = (prev.is_some() || next.is_some()).then_some((prev, next));
        let _ = tx.send(Reply { text, private: msg["private"].as_bool().unwrap_or(false), choices, pages });
    }
}

async fn members_json(sh: &Shared, guild: u64, channel: u64, owner: u64, allowed: &BTreeSet<u64>) -> Value {
    let list: Vec<Value> = sh
        .discord
        .voice_members(guild, channel)
        .await
        .into_iter()
        .filter(|p| p.id != owner)
        .take(50)
        .map(|p| json!({"id": p.id.to_string(), "name": clean_text(&p.name, 40), "allowed": allowed.contains(&p.id)}))
        .collect();
    json!({"t": "members", "guild": guild.to_string(), "list": list})
}

/// Actualisation à la main : avec son jeton, l'utilisateur fait relire la liste de ses serveurs (rejoints depuis la connexion).
/// Seule la liste change, et seulement si le jeton est bien le sien ; il n'est pas conservé.
async fn reread_guilds(sh: &Shared, cx: &mut Ctx, msg: &Value) {
    let Some(token) = msg["token"].as_str().filter(|t| valid_oauth_token(t)) else { return };
    if cx.last_identify.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
        return;
    }
    cx.last_identify = Some(Instant::now());
    if let Ok(Ok(who)) = tokio::time::timeout(sh.cfg.id_timeout, sh.identity.identify(token)).await
        && who.id == cx.id
    {
        cx.guilds = who.guilds;
    }
}

async fn handle(sh: &Arc<Shared>, cx: &mut Ctx, msg: &Value, up: &mut Option<Incoming>) {
    match msg["t"].as_str() {
        Some("ping") => send(&cx.tx, &json!({"t": "pong"})),
        Some("refresh") => {
            reread_guilds(sh, cx, msg).await;
            let g = guilds_json(sh, cx).await;
            send(&cx.tx, &g);
        }
        Some("start") => start(sh, cx, msg).await,
        Some("join") => join(sh, cx, msg).await,
        Some("part") => {
            for s in sh.lock().sessions.values_mut() {
                s.joined.remove(&cx.id);
            }
        }
        Some("ctl") => ctl(sh, cx, msg).await,
        Some("browse") => browse(sh, cx, msg).await,
        Some("library") => library_page(sh, cx, msg),
        Some("art") => art_page(sh, cx, msg),
        Some("drop") if up.as_ref().is_some_and(|i| msg["id"].as_u64() == Some(u64::from(i.id))) => {
            if let Some(i) = up.as_mut() {
                i.track.close();
                i.discard = true;
            }
            owner_cmd(sh, cx, "drop", msg).await;
        }
        Some("track") => announce(sh, cx, msg, up),
        Some("track_end") => track_end(sh, cx, msg, up),
        Some("reply") => app_reply(sh, cx, msg),
        Some(t @ ("play" | "pause" | "resume" | "volume" | "stop" | "drop" | "leave" | "state" | "status" | "members" | "allow" | "deny" | "transfer")) => owner_cmd(sh, cx, t, msg).await,
        _ => err(&cx.tx, "bad_message"),
    }
}

/// Fin d'une connexion : l'hôte garde sa session pendant le délai de grâce, un ami est simplement retiré.
fn disconnected(sh: &Shared, cx: &Ctx) {
    let mut reg = sh.lock();
    if reg.conns.get(&cx.id).is_some_and(|m| m.conn == cx.conn) {
        reg.conns.remove(&cx.id);
        let now = Instant::now();
        for s in reg.sessions.values_mut() {
            s.joined.remove(&cx.id);
            if s.owner == cx.id {
                s.owner_gone = Some(now);
            }
        }
    }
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

/// Réponse HTTP minimale pour les sondes de santé de l'hébergeur (`GET /health`) ; `true` si la requête était de ce type.
async fn health(stream: &mut TcpStream) -> bool {
    let mut buf = [0u8; 64];
    let Ok(n) = stream.peek(&mut buf).await else { return false };
    if !buf[..n].starts_with(b"GET /health") {
        return false;
    }
    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok").await;
    let _ = stream.shutdown().await;
    let mut sink = [0u8; 1024];
    let _ = tokio::time::timeout(Duration::from_millis(300), stream.read(&mut sink)).await;
    true
}

fn note_bad_hello(sh: &Shared, ip: IpAddr) {
    let mut reg = sh.lock();
    let now = Instant::now();
    let i = reg.ips.entry(ip).or_default();
    i.bad.retain(|t| now.saturating_duration_since(*t) < Duration::from_secs(60));
    i.bad.push_back(now);
    if i.bad.len() >= sh.cfg.max_bad_hellos {
        i.blocked_until = Some(now + sh.cfg.block_for);
        i.bad.clear();
    }
}

async fn connection(sh: Arc<Shared>, mut stream: TcpStream, peer: IpAddr) {
    match tokio::time::timeout(sh.cfg.hello_timeout, health(&mut stream)).await {
        Ok(true) | Err(_) => return,
        Ok(false) => {}
    }
    let mut real_ip = peer;
    let (trust, hops, fly) = (sh.cfg.trust_proxy, sh.cfg.proxy_hops.max(1), sh.cfg.fly);
    let cb = |req: &Request, resp: Response| {
        if trust {
            let h = |n: &str| req.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
            let ip = h("fly-client-ip").filter(|_| fly).or_else(|| h("x-forwarded-for").and_then(|v| client_from_xff(&v, hops)));
            if let Some(ip) = ip.and_then(|s| s.parse::<IpAddr>().ok()) {
                real_ip = ip;
            }
        }
        Ok(resp)
    };
    let cfg = WebSocketConfig::default().max_message_size(Some(MAX_CHUNK + 1024)).max_frame_size(Some(MAX_CHUNK + 1024));
    let Ok(Ok(ws)) = tokio::time::timeout(sh.cfg.hello_timeout, tokio_tungstenite::accept_hdr_async_with_config(stream, cb, Some(cfg))).await else { return };
    let ip = real_ip;
    {
        let mut reg = sh.lock();
        let i = reg.ips.entry(ip).or_default();
        if i.blocked_until.is_some_and(|t| t > Instant::now()) || i.conns >= sh.cfg.max_conns_per_ip {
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

    let mut cx: Option<Ctx> = None;
    let mut up: Option<Incoming> = None;
    let mut tokens = 4.0 * sh.cfg.msgs_per_sec;
    let mut last = Instant::now();
    let started = Instant::now();
    loop {
        let wait = if cx.is_some() { sh.cfg.conn_idle } else { sh.cfg.hello_timeout.saturating_sub(started.elapsed()) };
        let next = tokio::select! {
            n = tokio::time::timeout(wait, stream.next()) => n,
            _ = &mut writer => break,
        };
        let Ok(next) = next else { break };
        let Some(Ok(frame)) = next else { break };
        let now = Instant::now();
        tokens = (tokens + now.saturating_duration_since(last).as_secs_f64() * sh.cfg.msgs_per_sec).min(4.0 * sh.cfg.msgs_per_sec);
        last = now;
        let text = match frame {
            Message::Text(t) => t,
            Message::Binary(b) => {
                // trames de piste : réservées à un client identifié (les pistes sont de grosses trames : pas de seau à jetons, la taille totale est bornée)
                let Some(c) = cx.as_ref() else { break };
                chunk(&sh, c, &b, &mut up);
                continue;
            }
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => break,
        };
        if tokens < 1.0 {
            err(&tx, "rate_limited");
            if cx.is_none() {
                break;
            }
            continue;
        }
        let parsed = if text.len() > MAX_LIBRARY_TEXT { None } else { serde_json::from_str::<Value>(text.as_str()).ok() };
        // seule une page de playlists (envoyée par un hôte identifié) peut dépasser la taille ordinaire
        let parsed = parsed.filter(|m| text.len() <= MAX_TEXT || (cx.is_some() && m["t"] == "library"));
        // les réponses attendues par une commande Discord (une par lettre tapée) ne comptent pas dans la limite
        let expected = parsed.as_ref().is_some_and(|m| m["t"] == "reply" && cx.as_ref().is_some_and(|c| m["rid"].as_u64().is_some_and(|r| sh.lock().replies.get(&r).is_some_and(|(o, _)| *o == c.id))));
        if !expected {
            tokens -= 1.0;
        }
        let Some(msg) = parsed else {
            err(&tx, "bad_message");
            if cx.is_none() {
                break;
            }
            continue;
        };
        match cx.as_mut() {
            Some(c) => handle(&sh, c, &msg, &mut up).await,
            None => {
                let token = msg["token"].as_str().filter(|t| valid_oauth_token(t));
                let (true, Some(token)) = (msg["t"].as_str() == Some("hello"), token) else {
                    err(&tx, "bad_message");
                    break;
                };
                let who = match tokio::time::timeout(sh.cfg.id_timeout, sh.identity.identify(token)).await {
                    Ok(Ok(w)) => w,
                    Ok(Err(IdError::Invalid)) => {
                        note_bad_hello(&sh, ip);
                        err(&tx, "unauthorized");
                        break;
                    }
                    _ => {
                        err(&tx, "id_unavailable");
                        break;
                    }
                };
                let name = clean_text(&who.name, 40);
                let conn = {
                    let mut reg = sh.lock();
                    reg.next_conn += 1;
                    let conn = reg.next_conn;
                    // un seul appareil par compte : la connexion la plus récente remplace l'ancienne
                    if let Some(old) = reg.conns.insert(who.id, Me { conn, tx: tx.clone() }) {
                        err(&old.tx, "replaced");
                        close(&old.tx);
                    }
                    for s in reg.sessions.values_mut().filter(|s| s.owner == who.id) {
                        s.owner_gone = None; // l'hôte est revenu : sa session continue
                        s.owner_name = name.clone();
                    }
                    conn
                };
                let c = Ctx { id: who.id, name: name.clone(), conn, tx: tx.clone(), guilds: who.guilds, last_ctl: None, last_identify: None };
                send(&tx, &json!({"t": "ready", "features": ["status", "stream", "commands"], "user": {"id": c.id.to_string(), "name": name}, "limits": {"track_bytes": MAX_TRACK, "chunk_bytes": MAX_CHUNK, "tracks": MAX_TRACKS}}));
                let g = guilds_json(&sh, &c).await;
                send(&tx, &g);
                let mine = sh.lock().sessions.values().find(|s| s.owner == c.id).map(|s| session_json(s, c.id));
                if let Some(m) = mine {
                    send(&tx, &m);
                }
                cx = Some(c);
            }
        }
    }
    if let Some(c) = &cx {
        disconnected(&sh, c);
    }
    close(&tx);
    drop(tx);
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
    let _ = tokio::time::timeout(sh.cfg.hello_timeout.min(Duration::from_secs(1)), async { while let Some(Ok(_)) = stream.next().await {} }).await;
}

/// Ménage périodique : hôte parti, inactivité, salon vide, durée maximale.
async fn reap(sh: &Shared) {
    let now = Instant::now();
    let mut to_end: Vec<(u64, &'static str)> = Vec::new();
    let mut check_empty: Vec<(u64, u64)> = Vec::new();
    {
        let reg = sh.lock();
        for s in reg.sessions.values() {
            if s.owner_gone.is_some_and(|t| now.saturating_duration_since(t) >= sh.cfg.owner_grace) {
                to_end.push((s.guild, "owner_left"));
            } else if now.saturating_duration_since(s.created) >= sh.cfg.max_life {
                to_end.push((s.guild, "expired"));
            } else if (s.current.is_none() || s.paused) && now.saturating_duration_since(s.last_active) >= sh.cfg.idle_ttl {
                to_end.push((s.guild, "idle"));
            } else {
                check_empty.push((s.guild, s.channel));
            }
        }
    }
    for (guild, channel) in check_empty {
        let empty = sh.discord.voice_members(guild, channel).await.is_empty();
        let expired = {
            let mut reg = sh.lock();
            let Some(s) = reg.sessions.get_mut(&guild) else { continue };
            if empty {
                let since = *s.empty_since.get_or_insert(now);
                now.saturating_duration_since(since) >= sh.cfg.empty_ttl
            } else {
                s.empty_since = None;
                false
            }
        };
        if expired {
            to_end.push((guild, "empty"));
        }
    }
    for (guild, reason) in to_end {
        end_session(sh, guild, reason).await;
    }
}

async fn on_event(sh: &Shared, ev: DiscordEvent) {
    match ev {
        DiscordEvent::TrackEnded { guild, play_id } => {
            let target = {
                let mut reg = sh.lock();
                let Some(s) = reg.sessions.get_mut(&guild).filter(|s| s.generation == play_id) else { return };
                let id = s.current.take();
                s.last_active = Instant::now();
                id.and_then(|id| reg.conns.get(&reg.sessions[&guild].owner).map(|m| (id, m.tx.clone())))
            };
            if let Some((id, tx)) = target {
                send(&tx, &json!({"t": "ended", "id": id}));
            }
        }
        DiscordEvent::Dropped { guild } => end_session(sh, guild, "kicked").await,
        DiscordEvent::Voice { guild } => {
            let info = {
                let reg = sh.lock();
                reg.sessions.get(&guild).map(|s| (s.channel, s.owner, s.allowed.keys().copied().collect::<BTreeSet<_>>(), reg.conns.get(&s.owner).map(|m| m.tx.clone())))
            };
            if let Some((channel, owner, allowed, Some(tx))) = info {
                send(&tx, &members_json(sh, guild, channel, owner, &allowed).await);
            }
        }
    }
}

/// Lance le serveur sur `listener` jusqu'à ce que `stop` passe à `true` (les sessions sont alors fermées proprement).
pub async fn serve(listener: TcpListener, cfg: Config, discord: Arc<dyn Discord>, identity: Arc<dyn Identity>, mut stop: watch::Receiver<bool>) {
    let sh = Arc::new(Shared { cfg, reg: Mutex::new(Registry::default()), discord, identity });
    let slots = Arc::new(tokio::sync::Semaphore::new(sh.cfg.max_conns_total));
    let mut events = sh.discord.events();
    // chaque commande a sa tâche : attendre une application ne retarde ni les autres ni les événements
    let commands = sh.discord.commands().map(|mut rx| {
        let sh = sh.clone();
        tokio::spawn(async move {
            while let Some(c) = rx.recv().await {
                let sh = sh.clone();
                tokio::spawn(async move {
                    let r = answer(&sh, &c).await;
                    let _ = c.reply.send(r);
                });
            }
        })
    });
    let background = {
        let sh = sh.clone();
        tokio::spawn(async move {
            let mut iv = tokio::time::interval(sh.cfg.reap_every.max(Duration::from_millis(20)));
            loop {
                tokio::select! {
                    _ = iv.tick() => reap(&sh).await,
                    ev = events.recv() => match ev {
                        Ok(ev) => on_event(&sh, ev).await,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(_) => break,
                    },
                }
            }
        })
    };
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            acc = listener.accept() => {
                let Ok((stream, addr)) = acc else { continue };
                let Ok(slot) = slots.clone().try_acquire_owned() else { continue };
                let sh = sh.clone();
                tokio::spawn(async move {
                    connection(sh, stream, addr.ip()).await;
                    drop(slot);
                });
            }
        }
    }
    background.abort();
    if let Some(c) = commands {
        c.abort();
    }
    let guilds: Vec<u64> = sh.lock().sessions.keys().copied().collect();
    for g in guilds {
        end_session(&sh, g, "server_stopping").await;
    }
}

/// Entrée `X-Forwarded-For` du client, comptée depuis la fin (`hops` = 1 : la dernière). Trop peu d'entrées : la première.
fn client_from_xff(header: &str, hops: usize) -> Option<String> {
    let parts: Vec<&str> = header.split(',').map(str::trim).collect();
    let i = parts.len().saturating_sub(hops.max(1));
    parts.get(i).map(|s| s.to_string())
}
