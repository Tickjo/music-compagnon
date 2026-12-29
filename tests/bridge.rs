//! Tests d'intégration du bridge : vrais WebSockets sur 127.0.0.1, faux mod + fausse extension.
//! Mêmes scénarios que l'ancien `bridge/test.js` (jeton, origine, liste blanche, relais, état mémorisé, déconnexion).

use music_compagnon::{bridge, state::Hub};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";
type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn start() -> (Arc<Hub>, u16) {
    let hub = Arc::new(Hub::new());
    let l = bridge::bind(0).await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(bridge::serve(hub.clone(), l, TOKEN.into()));
    (hub, port)
}

async fn connect(port: u16, origin: Option<&str>) -> Result<Ws, tokio_tungstenite::tungstenite::Error> {
    let mut req = format!("ws://127.0.0.1:{port}").into_client_request().unwrap();
    if let Some(o) = origin {
        req.headers_mut().insert("origin", o.parse().unwrap());
    }
    tokio_tungstenite::connect_async(req).await.map(|(w, _)| w)
}

async fn hello(ws: &mut Ws, role: &str, token: &str) {
    ws.send(Message::text(json!({"type":"hello","role":role,"token":token}).to_string())).await.unwrap();
}

async fn next_json(ws: &mut Ws) -> Value {
    loop {
        match timeout(Duration::from_secs(3), ws.next()).await.expect("timeout").expect("fermé").unwrap() {
            Message::Text(t) => return serde_json::from_str(&t).unwrap(),
            _ => continue,
        }
    }
}

async fn next_close_code(ws: &mut Ws) -> Option<u16> {
    next_close_code_within(ws, 3).await
}

async fn next_close_code_within(ws: &mut Ws, secs: u64) -> Option<u16> {
    loop {
        match timeout(Duration::from_secs(secs), ws.next()).await.expect("timeout") {
            Some(Ok(Message::Close(Some(f)))) => return Some(f.code.into()),
            Some(Ok(Message::Close(None))) | None | Some(Err(_)) => return None,
            _ => continue,
        }
    }
}

async fn ext(port: u16) -> Ws {
    let mut w = connect(port, Some("chrome-extension://abcdefghijklmnop")).await.unwrap();
    hello(&mut w, "extension", TOKEN).await;
    w
}

async fn modclient(port: u16) -> Ws {
    let mut w = connect(port, None).await.unwrap();
    hello(&mut w, "mod", TOKEN).await;
    w
}

#[tokio::test]
async fn wrong_token_is_closed_4403() {
    let (_h, port) = start().await;
    let mut w = connect(port, None).await.unwrap();
    hello(&mut w, "mod", "mauvais").await;
    assert_eq!(next_close_code(&mut w).await, Some(4403));
}

#[tokio::test]
async fn first_message_must_be_hello() {
    let (_h, port) = start().await;
    let mut w = connect(port, None).await.unwrap();
    w.send(Message::text(json!({"type":"cmd","action":"play"}).to_string())).await.unwrap();
    assert_eq!(next_close_code(&mut w).await, Some(4403));
}

#[tokio::test]
async fn web_origin_is_rejected_at_handshake() {
    let (_h, port) = start().await;
    assert!(connect(port, Some("https://evil.example")).await.is_err());
    assert!(connect(port, Some("chrome-extension://abc")).await.is_ok());
}

#[tokio::test]
async fn hello_timeout_closes_4401() {
    let (_h, port) = start().await;
    let mut w = connect(port, None).await.unwrap();
    // aucun hello : fermeture après ~5 s
    assert_eq!(next_close_code_within(&mut w, 8).await, Some(4401));
}

#[tokio::test]
async fn invalid_and_offline_commands() {
    let (_h, port) = start().await;
    let mut m = modclient(port).await;
    assert_eq!(next_json(&mut m).await, json!({"type":"status","extension":false}));
    assert_eq!(next_json(&mut m).await, json!({"type":"platform","platform":"deezer"}));

    m.send(Message::text(json!({"type":"cmd","id":"1","action":"rm -rf"}).to_string())).await.unwrap();
    let r = next_json(&mut m).await;
    assert_eq!((r["type"].as_str(), r["id"].as_str(), r["ok"].as_bool(), r["error"].as_str()),
               (Some("result"), Some("1"), Some(false), Some("invalid_command")));

    m.send(Message::text(json!({"type":"cmd","id":"2","action":"play"}).to_string())).await.unwrap();
    let r = next_json(&mut m).await;
    assert_eq!((r["id"].as_str(), r["error"].as_str()), (Some("2"), Some("extension_offline")));
}

#[tokio::test]
async fn full_relay_scenario() {
    let (hub, port) = start().await;
    let mut m = modclient(port).await;
    assert_eq!(next_json(&mut m).await["extension"], false);
    assert_eq!(next_json(&mut m).await, json!({"type":"platform","platform":"deezer"}));

    // l'extension arrive : le mod est prévenu
    let mut e = ext(port).await;
    assert_eq!(next_json(&mut e).await, json!({"type":"platform","platform":"deezer"})); // l'extension apprend la plateforme
    assert_eq!(next_json(&mut e).await, json!({"type":"platforms","platforms":["deezer"]})); // … et la liste des plateformes actives
    assert_eq!(next_json(&mut m).await, json!({"type":"status","extension":true}));

    // commande mod → extension
    m.send(Message::text(json!({"type":"cmd","id":"7","action":"volume","value":0.4}).to_string())).await.unwrap();
    let c = next_json(&mut e).await;
    assert_eq!((c["action"].as_str(), c["value"].as_f64(), c["id"].as_str()), (Some("volume"), Some(0.4), Some("7")));

    // résultat extension → mod
    e.send(Message::text(json!({"type":"result","id":"7","ok":true}).to_string())).await.unwrap();
    let r = next_json(&mut m).await;
    assert_eq!((r["type"].as_str(), r["ok"].as_bool()), (Some("result"), Some(true)));

    // état extension → mod, et mémorisé pour un mod qui arrive plus tard
    let state = json!({"title":"Titre","artist":"Art","playing":true,"position":12.0,"duration":200.0});
    e.send(Message::text(json!({"type":"state","state":state}).to_string())).await.unwrap();
    assert_eq!(next_json(&mut m).await["state"]["title"], "Titre");
    let mut late = modclient(port).await;
    assert_eq!(next_json(&mut late).await["extension"], true);
    assert_eq!(next_json(&mut late).await["type"], "platform");
    assert_eq!(next_json(&mut late).await["state"]["title"], "Titre");
    assert_eq!(hub.last_state().unwrap()["artist"], "Art");

    // playlists relayées
    e.send(Message::text(json!({"type":"playlists","playlists":[{"id":"1","title":"P"}]}).to_string())).await.unwrap();
    assert_eq!(next_json(&mut m).await["playlists"][0]["title"], "P");

    // l'extension part : état vidé + statut
    drop(e);
    let a = next_json(&mut m).await;
    let b = next_json(&mut m).await;
    let kinds: Vec<(&str, bool)> = [&a, &b].iter().map(|v| (v["type"].as_str().unwrap(), v["extension"] == true)).collect();
    assert!(kinds.contains(&("state", false)) && kinds.contains(&("status", false)), "{a} {b}");
    assert!(hub.last_state().is_none());
}

#[tokio::test]
async fn extension_garbage_is_ignored_and_server_survives() {
    let (_h, port) = start().await;
    let mut m = modclient(port).await;
    next_json(&mut m).await;
    next_json(&mut m).await; // platform
    let mut e = ext(port).await;
    next_json(&mut m).await;
    e.send(Message::text("pas du json")).await.unwrap();
    e.send(Message::text(json!({"type":"evil","x":1}).to_string())).await.unwrap();
    e.send(Message::text(json!([1, 2]).to_string())).await.unwrap();
    e.send(Message::text(json!({"type":"state","state":{"title":"OK"}}).to_string())).await.unwrap();
    assert_eq!(next_json(&mut m).await["state"]["title"], "OK");
}

async fn deck(port: u16) -> Ws {
    let mut w = connect(port, None).await.unwrap();
    hello(&mut w, "streamdeck", TOKEN).await;
    w
}

#[tokio::test]
async fn streamdeck_gets_state_sends_simple_commands_only() {
    let (_hub, port) = start().await;
    let mut d = deck(port).await;
    assert_eq!(next_json(&mut d).await, json!({"type":"status","extension":false}));
    assert_eq!(next_json(&mut d).await, json!({"type":"platform","platform":"deezer"}));
    assert_eq!(next_json(&mut d).await, json!({"type":"state","state":null}));
    assert_eq!(next_json(&mut d).await, json!({"type":"features","features":{}}));

    // sans extension : refus propre
    d.send(Message::text(json!({"type":"cmd","id":"a","action":"toggle"}).to_string())).await.unwrap();
    let r = next_json(&mut d).await;
    assert_eq!((r["id"].as_str(), r["error"].as_str()), (Some("a"), Some("extension_offline")));

    let mut m = modclient(port).await;
    next_json(&mut m).await; next_json(&mut m).await;
    let mut e = ext(port).await;
    next_json(&mut e).await; // platform
    next_json(&mut e).await; // platforms
    assert_eq!(next_json(&mut d).await, json!({"type":"status","extension":true}));

    // commande simple : relayée à l'extension avec identifiant préfixé
    d.send(Message::text(json!({"type":"cmd","id":"b","action":"next"}).to_string())).await.unwrap();
    let c = next_json(&mut e).await;
    assert_eq!((c["action"].as_str(), c["id"].as_str()), (Some("next"), Some("sd-b")));

    // playlists / lancement d'un titre : refusés, rien n'arrive à l'extension
    for cmd in [json!({"action":"getPlaylists"}), json!({"action":"playTrack","trackId":"1"}), json!({"action":"playPlaylist","playlistId":"1"}), json!({"action":"rm"})] {
        let mut c = cmd.clone();
        c["type"] = json!("cmd");
        c["id"] = json!("x");
        d.send(Message::text(c.to_string())).await.unwrap();
        assert_eq!(next_json(&mut d).await["error"], "invalid_command");
    }

    // le résultat revient au Stream Deck (id d'origine) et pas au mod
    e.send(Message::text(json!({"type":"result","id":"sd-b","ok":true}).to_string())).await.unwrap();
    assert_eq!(next_json(&mut d).await, json!({"type":"result","id":"b","ok":true}));

    // l'état est transmis au Stream Deck
    let st = json!({"provider":"deezer","title":"T","artist":"A","playing":true,"volume":0.4});
    e.send(Message::text(json!({"type":"state","state":st}).to_string())).await.unwrap();
    assert_eq!(next_json(&mut d).await["state"]["title"], "T");
    // le mod reçoit l'état, jamais le résultat "sd-"
    loop {
        let got = next_json(&mut m).await;
        assert_ne!(got["type"], "result", "le résultat Stream Deck ne doit pas atteindre le mod");
        if got["type"] == "state" {
            break;
        }
    }
}

#[tokio::test]
async fn streamdeck_wrong_token_is_closed() {
    let (_h, port) = start().await;
    let mut w = connect(port, None).await.unwrap();
    hello(&mut w, "streamdeck", "faux").await;
    assert_eq!(next_close_code(&mut w).await, Some(4403));
}

#[tokio::test]
async fn a_phone_key_reaches_the_running_app_even_with_services_off() {
    let hub = Arc::new(Hub::new());
    hub.set_flags(music_compagnon::state::Flags::OFF);
    hub.set_action_handler(Arc::new(|id| if id == "next" { Ok(()) } else { Err("action inconnue".into()) }));
    let l = bridge::bind(0).await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(bridge::serve(hub, l, TOKEN.into()));
    assert_eq!(music_compagnon::phonebox::send_action(port, TOKEN, "next").await, Ok(()));
    assert_eq!(music_compagnon::phonebox::send_action(port, TOKEN, "x").await, Err("action inconnue".into()));
    assert!(music_compagnon::phonebox::send_action(port, "mauvais", "next").await.is_err(), "jeton obligatoire");
}
