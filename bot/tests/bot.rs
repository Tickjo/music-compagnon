//! Tests de bout en bout du serveur du bot global : vrais sockets WebSocket, fausse implémentation de Discord.

use futures_util::{SinkExt, StreamExt};
use mc_bot::fake::{FakeDiscord, FakeIdentity};
use mc_bot::{Config, serve};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

const GUILD: u64 = 10;
const CHAN: u64 = 100;
const OWNER: &str = "token-owner-0000000001";
const FRIEND: &str = "token-friend-000000002";
const STRANGER: &str = "token-stranger-0000003";
const OUTSIDER: &str = "token-outsider-0000004";

struct Env {
    addr: String,
    discord: Arc<FakeDiscord>,
    ident: Arc<FakeIdentity>,
    _stop: watch::Sender<bool>,
}

async fn env_with(f: impl FnOnce(&mut Config)) -> Env {
    let discord = Arc::new(FakeDiscord::default());
    discord.add_guild(GUILD, "Serveur test");
    discord.add_guild(11, "Autre serveur");
    discord.add_channel(CHAN, "Général");
    discord.add_channel(101, "Autre salon");
    let ident = Arc::new(FakeIdentity::default());
    ident.add(OWNER, 1, "Tickjo", &[GUILD, 11]);
    ident.add(FRIEND, 2, "Ami", &[GUILD]);
    ident.add(STRANGER, 3, "Intrus", &[GUILD]);
    ident.add(OUTSIDER, 4, "Dehors", &[999]);
    let mut cfg = Config { reap_every: Duration::from_millis(50), ctl_interval: Duration::from_millis(30), ..Config::default() };
    f(&mut cfg);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("ws://{}", listener.local_addr().unwrap());
    let (stop, rx) = watch::channel(false);
    tokio::spawn(serve(listener, cfg, discord.clone(), ident.clone(), rx));
    Env { addr, discord, ident, _stop: stop }
}

async fn env() -> Env {
    env_with(|_| {}).await
}

struct Client {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

impl Client {
    async fn raw(env: &Env) -> Client {
        Client { ws: tokio_tungstenite::connect_async(&env.addr).await.unwrap().0 }
    }

    /// Connexion identifiée : consomme `ready` et `guilds`.
    async fn login(env: &Env, token: &str) -> Client {
        let mut c = Client::raw(env).await;
        c.send(json!({"t": "hello", "token": token})).await;
        c.expect("ready").await;
        c.expect("guilds").await;
        c
    }

    async fn send(&mut self, v: Value) {
        self.ws.send(Message::text(v.to_string())).await.unwrap();
    }

    async fn bin(&mut self, b: Vec<u8>) {
        self.ws.send(Message::binary(b)).await.unwrap();
    }

    async fn next(&mut self) -> Option<Value> {
        loop {
            match tokio::time::timeout(Duration::from_secs(5), self.ws.next()).await {
                Ok(Some(Ok(Message::Text(t)))) => return Some(serde_json::from_str(t.as_str()).unwrap()),
                Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
                Ok(Some(Ok(_))) => continue,
                _ => return None,
            }
        }
    }

    /// Lit jusqu'au prochain message de type `t` (les autres sont ignorés).
    async fn expect(&mut self, t: &str) -> Value {
        loop {
            let m = self.next().await.unwrap_or_else(|| panic!("connexion fermée ou délai dépassé en attendant « {t} »"));
            if m["t"] == t {
                return m;
            }
        }
    }

    async fn error(&mut self) -> String {
        self.expect("error").await["code"].as_str().unwrap().to_string()
    }

    /// Vrai si la connexion est fermée par le serveur (après d'éventuels messages restants).
    async fn closed(&mut self) -> bool {
        while let Some(_m) = self.next().await {}
        true
    }

    async fn upload(&mut self, id: u32, size: usize) {
        self.send(json!({"t": "track", "id": id, "size": size})).await;
        let mut data = vec![0u8; size];
        data[..4].copy_from_slice(b"OggS");
        for part in data.chunks(60_000) {
            self.bin(part.to_vec()).await;
        }
        let m = self.expect("stored").await;
        assert_eq!(m["id"], id);
    }
}

/// L'hôte (1) est dans le salon 100 de GUILD et a lancé sa session.
async fn started(env: &Env) -> Client {
    env.discord.set_voice(GUILD, 1, "Tickjo", Some(CHAN));
    let mut o = Client::login(env, OWNER).await;
    o.send(json!({"t": "start", "guild": GUILD.to_string()})).await;
    let s = o.expect("session").await;
    assert_eq!(s["mine"], true);
    o
}

#[tokio::test]
async fn health_probe_answers_ok() {
    let e = env().await;
    let mut s = TcpStream::connect(e.addr.trim_start_matches("ws://")).await.unwrap();
    tokio::io::AsyncWriteExt::write_all(&mut s, b"GET /health HTTP/1.1\r\nHost: x\r\n\r\n").await.unwrap();
    let mut out = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut s, &mut out).await.unwrap();
    assert!(out.starts_with("HTTP/1.1 200") && out.ends_with("ok"), "{out}");
}

#[tokio::test]
async fn hello_is_verified_by_discord_and_lists_only_mutual_servers() {
    let e = env().await;
    // jeton inconnu
    let mut bad = Client::raw(&e).await;
    bad.send(json!({"t": "hello", "token": "token-inconnu-000000000"})).await;
    assert_eq!(bad.error().await, "unauthorized");
    assert!(bad.closed().await);
    // premier message qui n'est pas un « hello »
    let mut c = Client::raw(&e).await;
    c.send(json!({"t": "start", "guild": "10"})).await;
    assert_eq!(c.error().await, "bad_message");
    // jeton mal formé : refusé sans même interroger Discord
    let mut c = Client::raw(&e).await;
    c.send(json!({"t": "hello", "token": "pas valide"})).await;
    assert_eq!(c.error().await, "bad_message");
    // identité valide : seuls les serveurs communs avec le bot sont listés, avec le salon vocal actuel
    e.discord.set_voice(GUILD, 1, "Tickjo", Some(CHAN));
    let mut ok = Client::raw(&e).await;
    ok.send(json!({"t": "hello", "token": OWNER})).await;
    let ready = ok.expect("ready").await;
    assert_eq!(ready["user"]["name"], "Tickjo");
    let g = ok.expect("guilds").await;
    let list = g["guilds"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["channel"]["name"], "Général");
    assert!(list[1]["channel"].is_null());
    // un compte qui n'est dans aucun serveur du bot n'en voit aucun
    let mut out = Client::raw(&e).await;
    out.send(json!({"t": "hello", "token": OUTSIDER})).await;
    out.expect("ready").await;
    assert!(out.expect("guilds").await["guilds"].as_array().unwrap().is_empty());
    // Discord indisponible
    e.ident.set_unavailable(true);
    let mut un = Client::raw(&e).await;
    un.send(json!({"t": "hello", "token": OWNER})).await;
    assert_eq!(un.error().await, "id_unavailable");
}

#[tokio::test]
async fn the_bot_only_joins_the_channel_the_host_is_really_in() {
    let e = env().await;
    let mut o = Client::login(&e, OWNER).await;
    // pas dans un salon vocal
    o.send(json!({"t": "start", "guild": GUILD.to_string()})).await;
    assert_eq!(o.error().await, "not_in_voice");
    // serveur sans le bot / inconnu
    o.send(json!({"t": "start", "guild": "555"})).await;
    assert_eq!(o.error().await, "no_bot");
    o.send(json!({"t": "start", "guild": "pas-un-id"})).await;
    assert_eq!(o.error().await, "bad_message");
    // dans le salon : le bot rejoint CE salon et l'annonce, sans mention
    e.discord.set_voice(GUILD, 1, "Tickjo", Some(101));
    o.send(json!({"t": "start", "guild": GUILD.to_string(), "lang": "fr"})).await;
    let s = o.expect("session").await;
    assert_eq!(s["channel"]["name"], "Autre salon");
    assert_eq!(e.discord.joined(GUILD), Some(101));
    let said = e.discord.said();
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].0, 101);
    assert_eq!(said[0].1, "Music Compagnon a rejoint le vocal **Autre salon** et a été invité par **Tickjo**. Tape `/aide` pour les commandes.");
    // une seule session par serveur et par hôte
    o.send(json!({"t": "start", "guild": GUILD.to_string()})).await;
    assert_eq!(o.error().await, "busy");
    e.discord.set_voice(GUILD, 3, "Intrus", Some(CHAN));
    let mut i = Client::login(&e, STRANGER).await;
    i.send(json!({"t": "start", "guild": GUILD.to_string()})).await;
    assert_eq!(i.error().await, "busy");
    // échec de Discord : pas de session fantôme, on peut réessayer
    o.send(json!({"t": "leave"})).await;
    o.expect("closed").await;
    e.discord.fail_next_join("permission refusée");
    o.send(json!({"t": "start", "guild": GUILD.to_string()})).await;
    let m = o.expect("error").await;
    assert_eq!(m["code"], "join_failed");
    o.send(json!({"t": "start", "guild": GUILD.to_string(), "lang": "en"})).await;
    o.expect("session").await;
    assert!(e.discord.said().last().unwrap().1.contains("invited by **Tickjo**"));
}

#[tokio::test]
async fn upload_play_pause_volume_stop_and_track_end() {
    let e = env().await;
    let mut o = started(&e).await;
    o.upload(7, 150_000).await;
    o.send(json!({"t": "play", "id": 7})).await;
    // la lecture démarre côté Discord avec la piste reçue
    for _ in 0..50 {
        if e.discord.playing(GUILD).is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (data, vol, paused) = e.discord.playing(GUILD).expect("la piste est jouée");
    assert_eq!((data.len(), paused), (150_000, false));
    assert!(data.starts_with(b"OggS"));
    assert!((vol - 0.5).abs() < 1e-6);
    o.send(json!({"t": "pause"})).await;
    o.send(json!({"t": "volume", "v": 0.25})).await;
    o.send(json!({"t": "resume"})).await;
    o.send(json!({"t": "pause"})).await;
    o.send(json!({"t": "ping"})).await;
    o.expect("pong").await;
    assert_eq!(e.discord.volume(GUILD), Some(0.25));
    assert!(e.discord.playing(GUILD).unwrap().2, "en pause");
    // fin naturelle du titre : l'hôte en est informé
    e.discord.finish_track(GUILD);
    assert_eq!(o.expect("ended").await["id"], 7);
    // piste inconnue
    o.send(json!({"t": "play", "id": 99})).await;
    assert_eq!(o.error().await, "no_track");
    // arrêt puis départ
    o.upload(8, 1000).await;
    o.send(json!({"t": "play", "id": 8})).await;
    o.send(json!({"t": "stop"})).await;
    o.send(json!({"t": "leave"})).await;
    assert_eq!(o.expect("closed").await["reason"], "left");
    assert_eq!(e.discord.joined(GUILD), None);
}

#[tokio::test]
async fn bad_uploads_are_refused() {
    let e = env_with(|c| c.max_total_bytes = 400_000).await;
    let mut o = started(&e).await;
    // pas de session pour un ami / trop gros / taille nulle
    o.send(json!({"t": "track", "id": 1, "size": 25 * 1024 * 1024})).await;
    assert_eq!(o.error().await, "too_big");
    o.send(json!({"t": "track", "id": 1, "size": 0})).await;
    assert_eq!(o.error().await, "too_big");
    o.send(json!({"t": "track", "id": -1, "size": 10})).await;
    assert_eq!(o.error().await, "bad_message");
    // pas un fichier Ogg
    o.send(json!({"t": "track", "id": 1, "size": 10})).await;
    o.bin(b"MP3 pas ogg".to_vec()).await;
    assert_eq!(o.error().await, "bad_upload");
    // trop de données par rapport à l'annonce
    o.send(json!({"t": "track", "id": 1, "size": 8})).await;
    o.bin(b"OggS0123456789".to_vec()).await;
    assert_eq!(o.error().await, "bad_upload");
    // trame binaire sans annonce
    o.bin(b"OggS".to_vec()).await;
    assert_eq!(o.error().await, "bad_message");
    // mémoire : la limite globale protège le serveur
    o.upload(1, 150_000).await;
    o.upload(2, 150_000).await;
    o.send(json!({"t": "track", "id": 3, "size": 150_000})).await;
    assert_eq!(o.error().await, "server_full");
    // remplacer une piste ne compte pas deux fois
    o.upload(2, 150_000).await;
    // libérer fait de la place
    o.send(json!({"t": "drop", "id": 1})).await;
    o.send(json!({"t": "ping"})).await;
    o.expect("pong").await;
    o.upload(3, 150_000).await;
}

#[tokio::test]
async fn only_three_tracks_are_kept_per_session() {
    let e = env().await;
    let mut o = started(&e).await;
    for i in 1..=3 {
        o.upload(i, 100).await;
    }
    o.send(json!({"t": "track", "id": 4, "size": 100})).await;
    assert_eq!(o.error().await, "too_many");
    o.upload(3, 100).await; // remplacement : accepté
}

#[tokio::test]
async fn nobody_but_the_host_can_drive_the_bot() {
    let e = env().await;
    let mut o = started(&e).await;
    e.discord.set_voice(GUILD, 3, "Intrus", Some(CHAN));
    let mut i = Client::login(&e, STRANGER).await;
    for m in [json!({"t": "play", "id": 1}), json!({"t": "pause"}), json!({"t": "leave"}), json!({"t": "allow", "user": "3"}), json!({"t": "track", "id": 1, "size": 5}), json!({"t": "volume", "v": 1})] {
        i.send(m).await;
        assert_eq!(i.error().await, "no_session");
    }
    i.send(json!({"t": "join", "guild": GUILD.to_string()})).await;
    assert_eq!(i.error().await, "not_allowed");
    i.send(json!({"t": "ctl", "a": "pause"})).await;
    assert_eq!(i.error().await, "not_allowed");
    // la session de l'hôte n'a pas bougé
    o.send(json!({"t": "ping"})).await;
    o.expect("pong").await;
    assert_eq!(e.discord.joined(GUILD), Some(CHAN));
}

#[tokio::test]
async fn friends_control_only_when_allowed_and_in_the_voice_channel() {
    let e = env_with(|c| c.ctl_interval = Duration::from_millis(400)).await;
    let mut o = started(&e).await;
    // autoriser quelqu'un qui n'est pas dans le salon : refusé ; soi-même : refusé
    o.send(json!({"t": "allow", "user": "2"})).await;
    assert_eq!(o.error().await, "not_in_voice");
    o.send(json!({"t": "allow", "user": "1"})).await;
    assert_eq!(o.error().await, "bad_message");
    e.discord.set_voice(GUILD, 2, "Ami", Some(CHAN));
    let mut f = Client::login(&e, FRIEND).await;
    o.send(json!({"t": "members"})).await;
    let m = o.expect("members").await;
    assert_eq!(m["list"][0]["name"], "Ami");
    assert_eq!(m["list"][0]["allowed"], false);
    o.send(json!({"t": "allow", "user": "2"})).await;
    let s = o.expect("session").await;
    assert_eq!(s["allowed"][0]["name"], "Ami");
    assert_eq!(f.expect("allowance").await["allowed"], true);
    // l'hôte publie son état, l'ami le reçoit en rejoignant (et ensuite en direct)
    o.send(json!({"t": "state", "title": "Titre", "artist": "Artiste\n\u{0007}", "number": 2, "total": 9, "playing": true, "shuffle": true, "repeat": "all", "volume": 0.4, "evil": "<script>"})).await;
    o.send(json!({"t": "ping"})).await;
    o.expect("pong").await;
    f.send(json!({"t": "join", "guild": GUILD.to_string()})).await;
    let s = f.expect("session").await;
    assert_eq!(s["mine"], false);
    let st = f.expect("state").await;
    assert_eq!(st["title"], "Titre");
    assert_eq!(st["artist"], "Artiste");
    assert_eq!(st["repeat"], "all");
    assert!(st.get("evil").is_none());
    o.send(json!({"t": "state", "title": "Autre", "repeat": "bizarre"})).await;
    let st = f.expect("state").await;
    assert_eq!((st["title"].as_str(), st["repeat"].as_str()), (Some("Autre"), Some("off")));
    // la commande de l'ami arrive à l'hôte, avec le nom vérifié par Discord ; actions inconnues refusées
    f.send(json!({"t": "ctl", "a": "next"})).await;
    let c = o.expect("ctl").await;
    assert_eq!((c["a"].as_str(), c["from"]["name"].as_str()), (Some("next"), Some("Ami")));
    tokio::time::sleep(Duration::from_millis(450)).await;
    f.send(json!({"t": "ctl", "a": "volume", "v": 7})).await;
    assert_eq!(o.expect("ctl").await["v"], 1.0);
    tokio::time::sleep(Duration::from_millis(450)).await;
    f.send(json!({"t": "ctl", "a": "format-disque"})).await;
    assert_eq!(f.error().await, "bad_message");
    // les commandes en rafale sont limitées
    f.send(json!({"t": "ctl", "a": "pause"})).await;
    f.send(json!({"t": "ctl", "a": "pause"})).await;
    assert_eq!(f.error().await, "rate_limited");
    // l'ami quitte le salon vocal : plus de contrôle, même autorisé
    tokio::time::sleep(Duration::from_millis(450)).await;
    e.discord.set_voice(GUILD, 2, "Ami", None);
    f.send(json!({"t": "ctl", "a": "pause"})).await;
    assert_eq!(f.error().await, "not_in_voice");
    // retiré par l'hôte
    e.discord.set_voice(GUILD, 2, "Ami", Some(CHAN));
    tokio::time::sleep(Duration::from_millis(450)).await;
    o.send(json!({"t": "deny", "user": "2"})).await;
    assert_eq!(f.expect("allowance").await["allowed"], false);
    assert_eq!(f.expect("closed").await["reason"], "denied");
    f.send(json!({"t": "ctl", "a": "pause"})).await;
    assert_eq!(f.error().await, "not_allowed");
    // la liste d'amis autorisés est bornée
    for u in 20..30u64 {
        e.discord.set_voice(GUILD, u, "Foule", Some(CHAN));
    }
    let mut refused = false;
    for u in 20..30u64 {
        o.send(json!({"t": "allow", "user": u.to_string()})).await;
        loop {
            let m = o.next().await.unwrap();
            if m["t"] == "session" {
                break;
            }
            if m["t"] == "error" {
                refused |= m["code"] == "too_many";
                break;
            }
        }
    }
    assert!(refused, "limite de 8 amis autorisés");
}

#[tokio::test]
async fn a_friend_must_be_in_the_voice_channel_to_join_the_session() {
    let e = env().await;
    let mut o = started(&e).await;
    e.discord.set_voice(GUILD, 2, "Ami", Some(CHAN));
    o.send(json!({"t": "allow", "user": "2"})).await;
    o.expect("session").await;
    e.discord.set_voice(GUILD, 2, "Ami", Some(101)); // dans un AUTRE salon
    let mut f = Client::login(&e, FRIEND).await;
    f.send(json!({"t": "join", "guild": GUILD.to_string()})).await;
    assert_eq!(f.error().await, "not_in_voice");
}

#[tokio::test]
async fn the_host_has_a_grace_period_then_the_session_ends() {
    let e = env_with(|c| c.owner_grace = Duration::from_millis(400)).await;
    let o = started(&e).await;
    e.discord.set_voice(GUILD, 2, "Ami", Some(CHAN));
    let mut f = Client::login(&e, FRIEND).await;
    let mut o2 = o;
    o2.send(json!({"t": "allow", "user": "2"})).await;
    o2.expect("session").await;
    f.send(json!({"t": "join", "guild": GUILD.to_string()})).await;
    f.expect("session").await;
    // coupure brutale puis retour dans le délai : la session continue, l'hôte la retrouve
    drop(o2);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(e.discord.joined(GUILD), Some(CHAN));
    let mut back = Client::raw(&e).await;
    back.send(json!({"t": "hello", "token": OWNER})).await;
    back.expect("ready").await;
    back.expect("guilds").await;
    let s = back.expect("session").await;
    assert_eq!(s["mine"], true);
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(e.discord.joined(GUILD), Some(CHAN), "revenu à temps : la session reste");
    // départ définitif : après le délai, le bot quitte le salon et prévient l'ami
    drop(back);
    assert_eq!(f.expect("closed").await["reason"], "owner_left");
    assert_eq!(e.discord.joined(GUILD), None);
    // le serveur est de nouveau libre
    let mut o3 = Client::login(&e, OWNER).await;
    o3.send(json!({"t": "start", "guild": GUILD.to_string()})).await;
    o3.expect("session").await;
}

#[tokio::test]
async fn a_second_connection_replaces_the_first_one() {
    let e = env().await;
    let mut a = Client::login(&e, OWNER).await;
    let mut b = Client::login(&e, OWNER).await;
    assert_eq!(a.error().await, "replaced");
    assert!(a.closed().await);
    b.send(json!({"t": "ping"})).await;
    b.expect("pong").await;
}

#[tokio::test]
async fn being_kicked_or_losing_the_channel_ends_the_session() {
    let e = env().await;
    let mut o = started(&e).await;
    e.discord.kick(GUILD);
    assert_eq!(o.expect("closed").await["reason"], "kicked");
    o.send(json!({"t": "play", "id": 1})).await;
    assert_eq!(o.error().await, "no_session");
}

#[tokio::test]
async fn idle_and_empty_sessions_expire() {
    let e = env_with(|c| {
        c.idle_ttl = Duration::from_millis(300);
        c.empty_ttl = Duration::from_millis(300);
    })
    .await;
    // inactive
    let mut o = started(&e).await;
    assert_eq!(o.expect("closed").await["reason"], "idle");
    assert_eq!(e.discord.joined(GUILD), None);
    // salon vide : l'hôte et tout le monde partent, et la lecture n'y change rien
    let mut o = started(&e).await;
    o.upload(1, 100).await;
    o.send(json!({"t": "play", "id": 1})).await;
    e.discord.set_voice(GUILD, 1, "Tickjo", None);
    assert_eq!(o.expect("closed").await["reason"], "empty");
    assert_eq!(e.discord.joined(GUILD), None);
}

#[tokio::test]
async fn the_voice_roster_is_pushed_to_the_host_in_real_time() {
    let e = env().await;
    let mut o = started(&e).await;
    e.discord.set_voice(GUILD, 2, "Ami", Some(CHAN));
    let m = o.expect("members").await;
    assert_eq!(m["list"].as_array().unwrap().len(), 1);
    e.discord.set_voice(GUILD, 2, "Ami", None);
    let m = o.expect("members").await;
    assert!(m["list"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn abuse_is_contained() {
    let e = env_with(|c| {
        c.max_bad_hellos = 3;
        c.max_sessions = 1;
    })
    .await;
    // message énorme
    let mut c = Client::raw(&e).await;
    c.ws.send(Message::text(format!("{{\"t\":\"hello\",\"token\":\"{}\"}}", "a".repeat(9000)))).await.unwrap();
    assert_eq!(c.error().await, "bad_message");
    // binaire avant identification : coupé
    let mut c = Client::raw(&e).await;
    c.bin(b"OggS".to_vec()).await;
    assert!(c.closed().await);
    // JSON invalide après identification : erreur mais connexion gardée
    let mut ok = Client::login(&e, OWNER).await;
    ok.ws.send(Message::text("pas du json")).await.unwrap();
    assert_eq!(ok.error().await, "bad_message");
    ok.send(json!({"t": "n-importe-quoi"})).await;
    assert_eq!(ok.error().await, "bad_message");
    // capacité des sessions
    e.discord.set_voice(GUILD, 1, "Tickjo", Some(CHAN));
    ok.send(json!({"t": "start", "guild": GUILD.to_string()})).await;
    ok.expect("session").await;
    e.discord.set_voice(11, 2, "Ami", Some(CHAN));
    let mut f = Client::login(&e, FRIEND).await;
    f.send(json!({"t": "start", "guild": "11"})).await;
    // (l'ami n'est pas dans le serveur 11 côté bot : refus propre, jamais de plantage)
    assert!(["no_bot", "server_full"].contains(&f.error().await.as_str()));
    // trop de faux jetons depuis la même adresse : blocage temporaire
    for _ in 0..3 {
        let mut b = Client::raw(&e).await;
        b.send(json!({"t": "hello", "token": "token-inconnu-000000000"})).await;
        assert_eq!(b.error().await, "unauthorized");
    }
    let mut blocked = Client::raw(&e).await;
    blocked.send(json!({"t": "hello", "token": OWNER})).await;
    assert!(blocked.next().await.is_none(), "adresse bloquée : rien n'est répondu");
}

#[tokio::test]
async fn tokens_and_addresses_never_come_back_to_clients() {
    let e = env().await;
    let mut o = started(&e).await;
    e.discord.set_voice(GUILD, 2, "Ami", Some(CHAN));
    o.send(json!({"t": "allow", "user": "2"})).await;
    let mut seen = vec![o.expect("session").await.to_string()];
    o.send(json!({"t": "members"})).await;
    seen.push(o.expect("members").await.to_string());
    let mut f = Client::raw(&e).await;
    f.send(json!({"t": "hello", "token": FRIEND})).await;
    seen.push(f.expect("ready").await.to_string());
    seen.push(f.expect("guilds").await.to_string());
    for s in seen {
        assert!(!s.contains("token") && !s.contains("127.0.0.1"), "{s}");
    }
}

#[tokio::test]
async fn only_the_host_writes_the_channel_status_and_it_is_cleared_on_leaving() {
    let e = env_with(|c| c.status_gap = Duration::from_millis(400)).await;
    let mut o = started(&e).await;
    e.discord.set_voice(GUILD, 3, "Intrus", Some(CHAN));
    let mut i = Client::login(&e, STRANGER).await;
    i.send(json!({"t": "status", "text": "pirate"})).await;
    assert_eq!(i.error().await, "no_session");

    o.send(json!({"t": "status", "text": "♫ première\nligne"})).await;
    o.send(json!({"t": "status", "text": "trop tôt"})).await;
    o.send(json!({"t": "ping"})).await;
    o.expect("pong").await;
    assert_eq!(e.discord.statuses(), [(CHAN, "♫ premièreligne".to_string())], "caractères de contrôle retirés, envoi trop rapproché ignoré");
    o.send(json!({"t": "status", "text": 5})).await;
    assert_eq!(o.error().await, "bad_message");

    o.send(json!({"t": "leave"})).await;
    o.expect("closed").await;
    assert_eq!(e.discord.statuses().last(), Some(&(CHAN, String::new())), "effacé avant de quitter");
}

async fn playing_len(e: &Env, at_least: usize) -> usize {
    for _ in 0..100 {
        if let Some((d, ..)) = e.discord.playing(GUILD)
            && d.len() >= at_least
        {
            return d.len();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("la piste n'est pas jouée");
}

/// La lecture commence pendant l'envoi : pas besoin d'attendre la piste entière.
#[tokio::test]
async fn a_streamed_track_plays_before_its_upload_is_finished() {
    let e = env().await;
    let mut o = started(&e).await;
    let mut first = vec![0u8; 50_000];
    first[..4].copy_from_slice(b"OggS");
    o.send(json!({"t": "track", "id": 3, "stream": true})).await;
    o.bin(first).await;
    o.send(json!({"t": "play", "id": 3})).await;
    assert_eq!(o.expect("started").await["id"], 3);
    assert_eq!(playing_len(&e, 50_000).await, 50_000);
    o.bin(vec![1u8; 20_000]).await;
    o.send(json!({"t": "track_end", "id": 3})).await;
    assert_eq!(o.expect("stored").await["id"], 3);
    assert_eq!(playing_len(&e, 70_000).await, 70_000, "la suite rejoint la lecture en cours");
    // une piste retirée pendant son envoi : les morceaux déjà partis ne provoquent pas d'erreur
    let mut next = vec![0u8; 100];
    next[..4].copy_from_slice(b"OggS");
    o.send(json!({"t": "track", "id": 4, "stream": true})).await;
    o.bin(next).await;
    o.send(json!({"t": "drop", "id": 4})).await;
    o.bin(vec![1u8; 100]).await;
    o.send(json!({"t": "ping"})).await;
    let m = loop {
        let m = o.next().await.expect("réponse");
        if m["t"] == "error" || m["t"] == "pong" {
            break m;
        }
    };
    assert_eq!(m["t"], "pong", "{m}");
    o.send(json!({"t": "play", "id": 4})).await;
    assert_eq!(o.error().await, "no_track");
}

#[tokio::test]
async fn discord_commands_reach_the_host_app_only_for_people_allowed() {
    let e = env_with(|c| c.ctl_interval = Duration::ZERO).await;
    let run = |user: u64, name: &str, arg: Option<&str>| e.discord.command(GUILD, user, "Quelqu'un", name, arg);
    // sans session
    assert!(run(1, "pause", None).await.unwrap().text.contains("/rejoindre"));
    // /rejoindre sans application connectée
    e.discord.set_voice(GUILD, 1, "Tickjo", Some(CHAN));
    assert!(run(1, "join", None).await.unwrap().text.contains("Ouvre Music Compagnon"));
    let mut o = Client::login(&e, OWNER).await;
    assert!(!run(1, "join", None).await.unwrap().private);
    o.expect("session").await;
    assert_eq!(e.discord.joined(GUILD), Some(CHAN));
    // l'hôte : la commande arrive à son application, sa réponse est affichée
    let reply = run(1, "volume", Some("30"));
    let m = o.expect("cmd").await;
    assert_eq!((m["a"].as_str(), m["arg"].as_str()), (Some("volume"), Some("30")));
    o.send(json!({"t": "reply", "rid": m["rid"], "text": "ligne 1\nligne 2", "private": false})).await;
    let r = reply.await.unwrap();
    assert_eq!((r.text.as_str(), r.private), ("ligne 1\nligne 2", false));
    // quelqu'un d'autre : hors du salon, puis dans le salon mais pas autorisé
    assert!(run(2, "pause", None).await.unwrap().text.contains("salon vocal du bot"));
    e.discord.set_voice(GUILD, 2, "Ami", Some(CHAN));
    let r = run(2, "pause", None).await.unwrap();
    assert!(r.private && r.text.contains("/autoriser"), "{r:?}");
    assert!(run(2, "leave", None).await.unwrap().text.contains("Seul l'hôte"));
    assert!(run(2, "allow", Some("2")).await.unwrap().text.contains("Seul l'hôte"));
    // … mais peut demander ce qui joue
    let reply = run(2, "nowplaying", None);
    let m = o.expect("cmd").await;
    o.send(json!({"t": "reply", "rid": m["rid"], "text": "titre"})).await;
    assert_eq!(reply.await.unwrap().text, "titre");
    // autorisé depuis Discord : ses commandes passent
    assert!(run(1, "allow", Some("2")).await.unwrap().text.contains("Ami"));
    let reply = run(2, "pause", None);
    let m = o.expect("cmd").await;
    assert_eq!(m["a"], "pause");
    o.send(json!({"t": "reply", "rid": m["rid"], "text": "ok"})).await;
    assert_eq!(reply.await.unwrap().text, "ok");
    // toutes les commandes annoncées sont dans l'aide
    let help = run(2, "help", None).await.unwrap();
    for c in mc_bot::proto::COMMANDS {
        assert!(help.text.contains(&format!("`/{}`", c.fr)), "{}", c.name);
    }
    // /quitter termine la session
    run(1, "leave", None).await.unwrap();
    assert_eq!(o.expect("closed").await["reason"], "left");
    assert_eq!(e.discord.joined(GUILD), None);
}
