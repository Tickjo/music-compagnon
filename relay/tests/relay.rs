//! Essais du relais contre un vrai serveur (socket réelle sur 127.0.0.1) : sessions, codes, reconnexions, expiration, abus.

use futures_util::{SinkExt, StreamExt};
use mc_relay::{Config, serve};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{net::TcpListener, sync::watch, time::timeout};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

struct Server {
    port: u16,
    _stop: watch::Sender<bool>,
}

async fn start(cfg: Config) -> Server {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = watch::channel(false);
    tokio::spawn(serve(l, cfg, rx));
    Server { port, _stop: tx }
}

fn fast() -> Config {
    Config { grace: Duration::from_millis(400), hello_timeout: Duration::from_millis(600), conn_idle: Duration::from_secs(5), ..Config::default() }
}

struct Client {
    ws: WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
    seen: Vec<String>,
}

fn token(n: u32) -> String {
    format!("tok{n:0>30}")
}

impl Client {
    async fn connect(s: &Server) -> Client {
        let (ws, _) = connect_async(format!("ws://127.0.0.1:{}", s.port)).await.unwrap();
        Client { ws, seen: vec![] }
    }
    async fn send(&mut self, v: Value) {
        self.ws.send(Message::text(v.to_string())).await.unwrap();
    }
    /// Prochain message JSON (None si la connexion est fermée ou rien ne vient dans `ms`).
    async fn recv_ms(&mut self, ms: u64) -> Option<Value> {
        loop {
            match timeout(Duration::from_millis(ms), self.ws.next()).await {
                Ok(Some(Ok(Message::Text(t)))) => {
                    self.seen.push(t.to_string());
                    return Some(serde_json::from_str(t.as_str()).unwrap());
                }
                Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
                _ => return None,
            }
        }
    }
    async fn recv(&mut self) -> Value {
        self.recv_ms(3000).await.expect("message attendu")
    }
    /// Lit jusqu'au premier message de type `t`.
    async fn until(&mut self, t: &str) -> Value {
        for _ in 0..30 {
            let v = self.recv().await;
            if v["t"] == t {
                return v;
            }
        }
        panic!("pas de message {t}");
    }
    async fn closed(&mut self) -> bool {
        timeout(Duration::from_secs(3), async {
            loop {
                match self.ws.next().await {
                    None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return true,
                    _ => {}
                }
            }
        })
        .await
        .unwrap_or(false)
    }
    async fn create(s: &Server, n: u32, name: &str) -> (Client, Value) {
        let mut c = Client::connect(s).await;
        c.send(json!({"t":"create","token":token(n),"name":name,"platform":"deezer"})).await;
        let w = c.recv().await;
        assert_eq!(w["t"], "welcome", "{w}");
        (c, w)
    }
    async fn join(s: &Server, n: u32, name: &str, code: &str) -> (Client, Value) {
        let mut c = Client::connect(s).await;
        c.send(json!({"t":"join","token":token(n),"name":name,"platform":"spotify","code":code})).await;
        let w = c.recv().await;
        (c, w)
    }
}

fn names(v: &Value) -> Vec<String> {
    v["members"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn create_join_and_realtime_member_list() {
    let s = start(fast()).await;
    let (mut host, w) = Client::create(&s, 1, "Alice").await;
    let code = w["code"].as_str().unwrap().to_string();
    assert_eq!(code.len(), 8);
    assert_eq!((w["you"].as_u64(), w["host"].as_u64()), (Some(1), Some(1)));
    assert_eq!(w["max_members"], 8);
    assert!(w["expires_in_s"].as_u64().unwrap() > 7000);

    let (mut bob, wb) = Client::join(&s, 2, "Bob", &format!("{}-{}", code[..4].to_lowercase(), &code[4..])).await; // saisie « abcd-efgh »
    assert_eq!(wb["t"], "welcome", "{wb}");
    assert_eq!(names(&wb), ["Alice", "Bob"]);
    let (mut cy, wc) = Client::join(&s, 3, "Cy", &code).await;
    assert_eq!(names(&wc), ["Alice", "Bob", "Cy"]);
    // l'hôte et Bob voient arriver Cy en temps réel
    assert!(names(&host.until("members").await).len() >= 2);
    let m = loop {
        let m = bob.until("members").await;
        if names(&m).len() == 3 {
            break m;
        }
    };
    assert_eq!(m["members"][1]["platform"], "spotify");
    assert_eq!(m["members"][2]["online"], true);

    // l'hôte synchronise : tous les autres reçoivent, pas lui
    host.send(json!({"t":"sync","track":{"title":"Titre","artist":"Art","id":"123","provider":"deezer","duration":200.0},"playing":true,"pos":42.5})).await;
    for c in [&mut bob, &mut cy] {
        let v = c.until("sync").await;
        assert_eq!((v["track"]["title"].as_str(), v["track"]["id"].as_str(), v["playing"].as_bool(), v["pos"].as_f64()), (Some("Titre"), Some("123"), Some(true), Some(42.5)));
        assert_eq!(v["from"], 1);
    }
    // un participant qui arrive plus tard reçoit la dernière synchro avec son ancienneté
    tokio::time::sleep(Duration::from_millis(120)).await;
    let (_dan, wd) = Client::join(&s, 4, "Dan", &code).await;
    assert_eq!(wd["sync"]["track"]["title"], "Titre");
    assert!(wd["sync"]["age_ms"].as_u64().unwrap() >= 100);
    // présence : « ce que j'écoute » circule vers les autres
    bob.send(json!({"t":"now","track":{"title":"Autre","artist":"X","provider":"spotify"},"playing":true})).await;
    let n = host.until("now").await;
    assert_eq!((n["id"].as_u64(), n["now"]["track"]["title"].as_str()), (Some(2), Some("Autre")));
    // ping / pong
    bob.send(json!({"t":"ping"})).await;
    assert_eq!(bob.until("pong").await["t"], "pong");
}

#[tokio::test]
async fn only_the_host_can_sync_or_kick() {
    let s = start(fast()).await;
    let (mut host, w) = Client::create(&s, 1, "Alice").await;
    let code = w["code"].as_str().unwrap().to_string();
    let (mut bob, _) = Client::join(&s, 2, "Bob", &code).await;
    bob.send(json!({"t":"sync","track":{"title":"Pirate"},"playing":true,"pos":1})).await;
    assert_eq!(bob.until("error").await["code"], "not_host");
    bob.send(json!({"t":"kick","id":1})).await;
    assert_eq!(bob.until("error").await["code"], "not_host");
    assert!(host.recv_ms(300).await.is_none_or(|v| v["t"] == "members"), "l'hôte ne reçoit pas la fausse synchro");
    // l'hôte exclut Bob (et pas lui-même)
    host.send(json!({"t":"kick","id":1})).await;
    assert_eq!(host.until("error").await["code"], "bad_message");
    host.send(json!({"t":"kick","id":2})).await;
    assert_eq!(bob.until("closed").await["reason"], "kicked");
    assert!(bob.closed().await);
    let m = loop {
        let m = host.until("members").await;
        if names(&m).len() == 1 {
            break m;
        }
    };
    assert_eq!(names(&m), ["Alice"]);
    // exclu : il peut revenir avec le code (pas de liste noire, c'est un salon d'amis) mais pas se glisser en hôte
    let (_bob2, wb) = Client::join(&s, 2, "Bob", &code).await;
    assert_eq!((wb["t"].as_str(), wb["host"].as_u64()), (Some("welcome"), Some(1)));
}

#[tokio::test]
async fn invalid_expired_full_and_duplicate_name_are_refused_cleanly() {
    let s = start(Config { max_members: 2, idle_ttl: Duration::from_millis(500), ..fast() }).await;
    let (_host, w) = Client::create(&s, 1, "Alice").await;
    let code = w["code"].as_str().unwrap().to_string();
    for bad in ["ZZZZZZZZ", "abc", "", "ABCD-EFG0", "'; DROP", &"A".repeat(300)] {
        let (mut c, r) = Client::join(&s, 9, "Eve", bad).await;
        assert_eq!((r["t"].as_str(), r["code"].as_str()), (Some("error"), Some("invalid_code")), "{bad:?}");
        assert!(c.closed().await);
    }
    // pseudo déjà pris (casse ignorée) : refusé, la place n'est pas consommée
    let (mut c, r) = Client::join(&s, 2, "aLiCe", &code).await;
    assert_eq!(r["code"], "name_taken");
    assert!(c.closed().await);
    let (_bob, rb) = Client::join(&s, 3, "Bob", &code).await;
    assert_eq!(rb["t"], "welcome");
    // session pleine
    let (_, r) = Client::join(&s, 4, "Cy", &code).await;
    assert_eq!(r["code"], "full");
    // expirée par inactivité (aucune activité pendant idle_ttl) puis code connu comme « expiré »
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let (_, r) = Client::join(&s, 5, "Dan", &code).await;
    assert_eq!(r["code"], "expired", "{r}");
}

#[tokio::test]
async fn disconnect_keeps_the_seat_for_the_grace_period_and_reconnect_resumes() {
    let s = start(fast()).await;
    let (host, w) = Client::create(&s, 1, "Alice").await;
    let code = w["code"].as_str().unwrap().to_string();
    let (mut bob, _) = Client::join(&s, 2, "Bob", &code).await;
    drop(host); // coupure brutale
    let m = loop {
        let m = bob.until("members").await;
        if m["members"][0]["online"] == false {
            break m;
        }
    };
    assert_eq!(names(&m), ["Alice", "Bob"], "la place est gardée");
    // retour avant la fin de la grâce : même identité, même rôle d'hôte
    let (_back, wb) = Client::join(&s, 1, "Alice", &code).await;
    assert_eq!((wb["t"].as_str(), wb["you"].as_u64(), wb["host"].as_u64()), (Some("welcome"), Some(1), Some(1)), "{wb}");
    assert_eq!(names(&wb), ["Alice", "Bob"]);
    // Bob part pour de bon (coupure) et ne revient pas : après la grâce il est retiré
    drop(bob);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let (_c, wc) = Client::join(&s, 3, "Cy", &code).await;
    assert_eq!(names(&wc), ["Alice", "Cy"], "Bob a été retiré après la grâce");
}

#[tokio::test]
async fn same_token_twice_replaces_the_old_connection_and_host_migrates() {
    let s = start(fast()).await;
    let (mut host1, w) = Client::create(&s, 1, "Alice").await;
    let code = w["code"].as_str().unwrap().to_string();
    let (mut bob, _) = Client::join(&s, 2, "Bob", &code).await;
    // second appareil de Bob avec le même jeton : l'ancien est remplacé, un seul Bob dans la liste
    let (mut bob2, wb) = Client::join(&s, 2, "Bob", &code).await;
    assert_eq!(names(&wb), ["Alice", "Bob"], "pas de doublon");
    assert_eq!(bob.until("error").await["code"], "replaced");
    assert!(bob.closed().await, "l'ancienne connexion est fermée");
    // l'hôte quitte volontairement : Bob (connexion la plus récente) devient hôte
    host1.send(json!({"t":"leave"})).await;
    assert!(host1.closed().await);
    let m = loop {
        let m = bob2.until("members").await;
        if names(&m) == ["Bob"] {
            break m;
        }
    };
    assert_eq!(m["host"], 2);
    // l'ancienne connexion de Bob, fermée en retard, ne l'a pas fait passer hors ligne
    assert_eq!(m["members"][0]["online"], true);
    // dernier participant qui quitte : la session disparaît tout de suite (code ensuite inconnu)
    bob2.send(json!({"t":"leave"})).await;
    assert!(bob2.closed().await);
    let (_, r) = Client::join(&s, 7, "Zed", &code).await;
    assert_eq!(r["code"], "invalid_code");
}

#[tokio::test]
async fn malformed_oversized_binary_and_silent_connections_are_dropped() {
    let s = start(fast()).await;
    // JSON invalide avant d'entrer
    let mut c = Client::connect(&s).await;
    c.ws.send(Message::text("pas du json")).await.unwrap();
    assert_eq!(c.recv().await["code"], "bad_message");
    assert!(c.closed().await);
    // message trop gros
    let mut c = Client::connect(&s).await;
    c.ws.send(Message::text(json!({"t":"create","name":"x".repeat(10_000)}).to_string())).await.unwrap();
    assert!(c.closed().await);
    // binaire
    let mut c = Client::connect(&s).await;
    c.ws.send(Message::binary(vec![1, 2, 3])).await.unwrap();
    assert!(c.closed().await);
    // rien d'utile dans le délai de bienvenue
    let mut c = Client::connect(&s).await;
    assert!(c.closed().await);
    // types fantaisistes, champs manquants, noms et plateformes piégés
    for msg in [
        json!({"t":"create"}),
        json!({"t":"create","token":"court","name":"Alice","platform":"deezer"}),
        json!({"t":"create","token":token(1),"name":"<script>alert(1)</script>","platform":"deezer"}),
        json!({"t":"create","token":token(1),"name":"Alice","platform":"../../etc"}),
        json!({"t":"create","token":42,"name":["a"],"platform":{"x":1}}),
        json!({"t":"admin"}),
        json!([1, 2]),
    ] {
        let mut c = Client::connect(&s).await;
        c.send(msg.clone()).await;
        assert_eq!(c.recv().await["t"], "error", "{msg}");
        assert!(c.closed().await, "{msg}");
    }
    // entré, un message absurde est refusé sans fermer ni planter la session
    let (mut host, _) = Client::create(&s, 1, "Alice").await;
    for msg in [json!({"t":"sync"}), json!({"t":"sync","track":"x"}), json!({"t":"nope"}), json!({"t":"kick","id":"1"})] {
        host.send(msg).await;
        assert_eq!(host.until("error").await["t"], "error");
    }
    host.send(json!({"t":"ping"})).await;
    assert_eq!(host.until("pong").await["t"], "pong");
}

#[tokio::test]
async fn brute_forcing_codes_gets_the_ip_blocked() {
    let s = start(Config { max_bad_codes: 4, block_for: Duration::from_secs(30), ..fast() }).await;
    let (_host, w) = Client::create(&s, 1, "Alice").await;
    let code = w["code"].as_str().unwrap().to_string();
    for i in 0..4 {
        let (_, r) = Client::join(&s, 10 + i, "Eve", "ZZZZZZZZ").await;
        assert_eq!(r["code"], "invalid_code");
    }
    // bloquée : même le BON code est refusé à cette IP, et créer aussi
    let (_, r) = Client::join(&s, 20, "Eve", &code).await;
    assert_eq!(r["code"], "rate_limited", "{r}");
    let mut c = Client::connect(&s).await;
    c.send(json!({"t":"create","token":token(21),"name":"Eve","platform":"deezer"})).await;
    assert_eq!(c.recv().await["code"], "rate_limited");
}

#[tokio::test]
async fn blocking_is_per_ip_when_behind_a_trusted_proxy() {
    let s = start(Config { max_bad_codes: 2, trust_proxy: true, ..fast() }).await;
    let (_host, w) = Client::create(&s, 1, "Alice").await;
    let code = w["code"].as_str().unwrap().to_string();
    async fn as_ip(s: &Server, ip: &str, n: u32, code: &str) -> Value {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        let mut req = format!("ws://127.0.0.1:{}", s.port).into_client_request().unwrap();
        req.headers_mut().insert("x-forwarded-for", format!("1.2.3.4, {ip}").parse().unwrap());
        let (ws, _) = connect_async(req).await.unwrap();
        let mut c = Client { ws, seen: vec![] };
        c.send(json!({"t":"join","token":token(n),"name":"Zed","platform":"deezer","code":code})).await;
        c.recv().await
    }
    assert_eq!(as_ip(&s, "9.9.9.9", 30, "ZZZZZZZZ").await["code"], "invalid_code");
    assert_eq!(as_ip(&s, "9.9.9.9", 31, "ZZZZZZZZ").await["code"], "invalid_code");
    assert_eq!(as_ip(&s, "9.9.9.9", 32, &code).await["code"], "rate_limited", "9.9.9.9 est bloquée");
    assert_eq!(as_ip(&s, "8.8.8.8", 33, &code).await["t"], "welcome", "une autre IP n'est pas touchée");
}

#[tokio::test]
async fn a_forged_fly_header_does_not_change_the_ip_outside_fly() {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let s = start(Config { max_bad_codes: 2, trust_proxy: true, ..fast() }).await;
    let mut codes = Vec::new();
    for n in 0..3u32 {
        let mut req = format!("ws://127.0.0.1:{}", s.port).into_client_request().unwrap();
        req.headers_mut().insert("fly-client-ip", format!("10.0.0.{n}").parse().unwrap());
        req.headers_mut().insert("x-forwarded-for", "9.9.9.9".parse().unwrap());
        let (ws, _) = connect_async(req).await.unwrap();
        let mut c = Client { ws, seen: vec![] };
        c.send(json!({"t":"join","token":token(40 + n),"name":"Zed","platform":"deezer","code":"ZZZZZZZZ"})).await;
        codes.push(c.recv().await["code"].clone());
    }
    assert_eq!(codes, ["invalid_code", "invalid_code", "rate_limited"], "changer l'en-tête ne débloque pas");
}

#[tokio::test]
async fn session_creation_message_flood_and_connection_count_are_limited() {
    let s = start(Config { max_creates_per_min: 2, max_conns_per_ip: 5, ..fast() }).await;
    let _a = Client::create(&s, 1, "A1").await;
    let _b = Client::create(&s, 2, "B2").await;
    let mut c = Client::connect(&s).await;
    c.send(json!({"t":"create","token":token(3),"name":"C3","platform":"deezer"})).await;
    assert_eq!(c.recv().await["code"], "rate_limited");
    // inondation de messages d'un participant : refusés (rate_limited) sans tuer la session
    let (mut host, _) = Client::create(&Server { port: start(fast()).await.port, _stop: watch::channel(false).0 }, 9, "Zed9").await;
    for _ in 0..60 {
        host.send(json!({"t":"ping"})).await;
    }
    let mut limited = false;
    for _ in 0..70 {
        match host.recv_ms(300).await {
            Some(v) if v["code"] == "rate_limited" => limited = true,
            Some(_) => {}
            None => break,
        }
    }
    assert!(limited, "l'inondation est freinée");
    // trop de connexions ouvertes depuis la même IP : les suivantes sont coupées
    let mut open = vec![];
    for _ in 0..8 {
        open.push(Client::connect(&s).await);
    }
    let mut dropped = 0;
    for c in open.iter_mut() {
        if timeout(Duration::from_millis(300), c.ws.next()).await.is_ok() {
            dropped += 1;
        }
    }
    assert!(dropped >= 2, "connexions au-delà de la limite fermées ({dropped})");
}

#[tokio::test]
async fn tokens_never_leave_the_server_and_health_probe_answers() {
    let s = start(fast()).await;
    let (mut host, w) = Client::create(&s, 1, "Alice").await;
    let code = w["code"].as_str().unwrap().to_string();
    let (mut bob, _) = Client::join(&s, 2, "Bob", &code).await;
    host.send(json!({"t":"sync","track":{"title":"T","provider":"deezer"},"playing":true,"pos":1})).await;
    bob.until("sync").await;
    host.send(json!({"t":"ping"})).await;
    host.until("pong").await;
    for (c, n) in [(&host, 1), (&bob, 2)] {
        for line in &c.seen {
            assert!(!line.contains(&token(n)) && !line.contains(&token(3 - n)), "jeton exposé : {line}");
            assert!(!line.contains("127.0.0.1"), "adresse IP exposée : {line}");
        }
    }
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut t = tokio::net::TcpStream::connect(("127.0.0.1", s.port)).await.unwrap();
    t.write_all(b"GET /health HTTP/1.1\r\nHost: x\r\n\r\n").await.unwrap();
    let mut out = String::new();
    t.read_to_string(&mut out).await.unwrap();
    assert!(out.starts_with("HTTP/1.1 200") && out.ends_with("ok"), "{out}");
}

#[tokio::test]
async fn silent_raw_sockets_are_dropped_and_total_connections_are_capped() {
    use tokio::io::AsyncReadExt;
    let s = start(Config { hello_timeout: Duration::from_millis(400), max_conns_total: 6, ..fast() }).await;
    // une prise TCP qui n'envoie rien (ni poignée de main ni requête) est fermée par le serveur
    let mut t = tokio::net::TcpStream::connect(("127.0.0.1", s.port)).await.unwrap();
    let mut buf = [0u8; 8];
    let r = timeout(Duration::from_secs(3), t.read(&mut buf)).await.expect("le serveur doit couper");
    assert!(matches!(r, Ok(0) | Err(_)));
    // plafond global : au-delà de 6 connexions ouvertes en même temps, les suivantes sont refusées tout de suite
    let mut open = vec![];
    for _ in 0..6 {
        open.push(tokio::net::TcpStream::connect(("127.0.0.1", s.port)).await.unwrap());
    }
    let mut extra = tokio::net::TcpStream::connect(("127.0.0.1", s.port)).await.unwrap();
    let r = timeout(Duration::from_millis(300), extra.read(&mut buf)).await.expect("refus immédiat");
    assert!(matches!(r, Ok(0) | Err(_)));
    // et après le délai les places se libèrent : un vrai client passe
    tokio::time::sleep(Duration::from_millis(900)).await;
    let (_c, w) = Client::create(&s, 1, "Alice").await;
    assert_eq!(w["t"], "welcome");
}

/// Le client envoie déjà d'autres messages quand le serveur refuse son « hello » : il doit quand même recevoir l'erreur
/// (fermer une socket qui a des données non lues provoque une réinitialisation qui l'efface).
#[tokio::test]
async fn a_refusal_is_delivered_even_if_the_client_keeps_sending() {
    let s = start(fast()).await;
    let mut host = Client::connect(&s).await;
    host.send(json!({"t": "create", "token": "a".repeat(32), "name": "Alice", "platform": "deezer"})).await;
    let code = host.until("welcome").await["code"].as_str().unwrap().to_string();
    for round in 0..5 {
        let mut c = Client::connect(&s).await;
        c.send(json!({"t": "join", "code": code, "token": format!("{round:x}").repeat(32)[..32].to_string(), "name": "alice", "platform": "deezer"})).await;
        for _ in 0..30 {
            c.send(json!({"t": "ping"})).await;
        }
        assert_eq!(c.until("error").await["code"], "name_taken", "tour {round}");
    }
}

/// Mode « tous contrôlent » : n'importe quel participant publie la synchro, tout le monde la reçoit dans le même ordre (l'auteur
/// aussi), un nouvel arrivant reçoit la dernière, et seul l'hôte change de mode.
#[tokio::test]
async fn in_all_mode_everyone_can_sync_and_only_the_host_changes_the_mode() {
    let s = start(fast()).await;
    let mut host = Client::connect(&s).await;
    host.send(json!({"t":"create","token":token(1),"name":"Alice","platform":"deezer","mode":"all"})).await;
    let w = host.recv().await;
    assert_eq!((w["t"].as_str(), w["mode"].as_str()), (Some("welcome"), Some("all")), "{w}");
    let code = w["code"].as_str().unwrap().to_string();
    let (mut bob, w) = Client::join(&s, 2, "Bob", &code).await;
    assert_eq!(w["mode"], "all");

    let track = json!({"title":"T","artist":"A","provider":"deezer"});
    bob.send(json!({"t":"sync","track":track,"playing":true,"pos":12})).await;
    let (to_host, echo) = (host.until("sync").await, bob.until("sync").await);
    assert_eq!((to_host["from"].as_u64(), to_host["pos"].as_f64()), (Some(2), Some(12.0)));
    assert_eq!(echo["from"].as_u64(), Some(2), "l'auteur reçoit aussi sa synchro");

    let (_, w) = Client::join(&s, 3, "Cy", &code).await;
    assert_eq!((w["sync"]["from"].as_u64(), w["sync"]["playing"].as_bool()), (Some(2), Some(true)), "le nouvel arrivant reçoit la dernière synchro, de son auteur");

    bob.send(json!({"t":"mode","mode":"host"})).await;
    assert_eq!(bob.until("error").await["code"], "not_host");
    host.send(json!({"t":"mode","mode":"banane"})).await;
    assert_eq!(host.until("error").await["code"], "bad_message");
    host.send(json!({"t":"mode","mode":"host"})).await;
    assert_eq!(host.until("mode").await["mode"], "host");
    assert_eq!(bob.until("mode").await["mode"], "host");
    bob.send(json!({"t":"sync","track":track,"playing":false,"pos":1})).await;
    assert_eq!(bob.until("error").await["code"], "not_host", "retour au mode hôte : seul l'hôte publie");
}

#[tokio::test]
async fn a_member_can_change_platform_in_session_and_everyone_sees_it() {
    let s = start(fast()).await;
    let mut host = Client::connect(&s).await;
    host.send(json!({"t":"create","token":token(1),"name":"Alice","platform":"deezer"})).await;
    let code = host.recv().await["code"].as_str().unwrap().to_string();
    let (mut bob, _) = Client::join(&s, 2, "Bob", &code).await;
    host.until("members").await;

    bob.send(json!({"t":"platform","platform":"youtube"})).await;
    let m = host.until("members").await;
    let bob_entry = m["members"].as_array().unwrap().iter().find(|x| x["name"] == "Bob").unwrap().clone();
    assert_eq!(bob_entry["platform"], "youtube", "{m}");

    bob.send(json!({"t":"platform","platform":"<script>"})).await;
    assert_eq!(bob.until("error").await["code"], "bad_platform");
}

#[tokio::test]
async fn only_the_host_can_hand_over_to_a_present_member() {
    let s = start(fast()).await;
    let mut host = Client::connect(&s).await;
    host.send(json!({"t":"create","token":token(1),"name":"Alice","platform":"deezer"})).await;
    let code = host.recv().await["code"].as_str().unwrap().to_string();
    let (mut bob, w) = Client::join(&s, 2, "Bob", &code).await;
    let bob_id = w["you"].as_u64().unwrap();
    host.until("members").await;

    bob.send(json!({"t":"transfer","id":bob_id})).await;
    assert_eq!(bob.until("error").await["code"], "not_host", "un participant ne peut pas se nommer hôte");
    host.send(json!({"t":"transfer","id":1})).await; // soi-même
    assert_eq!(host.until("error").await["code"], "bad_message");
    host.send(json!({"t":"transfer","id":99})).await; // inconnu
    assert_eq!(host.until("error").await["code"], "bad_message");

    host.send(json!({"t":"transfer","id":bob_id})).await;
    let m = bob.until("members").await;
    assert_eq!(m["host"].as_u64(), Some(bob_id), "{m}");
    // l'ancien hôte n'a plus aucun pouvoir
    host.send(json!({"t":"kick","id":bob_id})).await;
    assert_eq!(host.until("error").await["code"], "not_host");
}
