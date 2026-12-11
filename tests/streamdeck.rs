//! Test de bout en bout du plugin Stream Deck : VRAI bridge Rust + VRAI plugin Node (streamdeck/…/bin/plugin.js)
//! + faux logiciel Stream Deck (streamdeck/tests/fake-streamdeck.js) + fausse extension Brave.
//!
//! Ignoré (avec message) si Node.js n'est pas installé. Ne remplace PAS un essai sur un vrai Stream Deck.

use futures_util::{SinkExt, StreamExt};
use music_compagnon::{bridge, state::Hub};
use serde_json::{Value, json};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

async fn next_json<S>(ws: &mut S) -> Value
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match timeout(Duration::from_secs(8), ws.next()).await.expect("timeout ws").expect("fermé").unwrap() {
            Message::Text(t) => return serde_json::from_str(&t).unwrap(),
            _ => continue,
        }
    }
}

#[tokio::test]
async fn real_plugin_against_real_bridge() {
    if std::process::Command::new("node").arg("-v").output().is_err() {
        eprintln!("node absent : test Stream Deck ignoré");
        return;
    }
    let hub = Arc::new(Hub::new());
    let ops = Arc::new(std::sync::Mutex::new(Vec::<Value>::new())); // réglages riches reçus par le « gestionnaire »
    fn feats(overlay: bool) -> serde_json::Map<String, Value> {
        serde_json::from_value(json!({
            "overlay": overlay, "discord": true,
            "platform_deezer": true, "platform_spotify": false, "platform_youtube": false, "platform_twitch": false,
            "opt_animations": true, "opt_show_cover": false, "opt_drag_anywhere": false,
            "scale": 1.2, "opacity": 0.5, "style": "classic", "style_label": "Classique", "moving": false
        }))
        .unwrap()
    }
    // Interrupteurs simulés (le vrai gestionnaire est testé dans tests/manager.rs).
    let overlay = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let (hub2, overlay2) = (hub.clone(), overlay.clone());
        hub.set_feature_handler(Arc::new(move |id, v| {
            if id == "discord" {
                return Err("boom".into());
            }
            let on = v.unwrap_or(!overlay2.load(std::sync::atomic::Ordering::SeqCst));
            overlay2.store(on, std::sync::atomic::Ordering::SeqCst);
            hub2.set_features(feats(on));
            Ok(())
        }));
        hub.set_features(feats(false));
        let ops2 = ops.clone();
        hub.set_deck_handler(Arc::new(move |m| {
            ops2.lock().unwrap().push(m.clone());
            if m["op"] == "ui" && m["action"] == "move" {
                return Err("drag_anywhere_on".into());
            }
            Ok(())
        }));
    }
    let l = bridge::bind(0).await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(bridge::serve(hub.clone(), l, TOKEN.into()));

    let home = std::env::temp_dir().join(format!("mc-sd-test-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("bridge.json"), json!({"port": port, "token": TOKEN}).to_string()).unwrap();

    // fausse extension Brave
    let req = format!("ws://127.0.0.1:{port}").into_client_request().unwrap();
    let (mut ext, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    ext.send(Message::text(json!({"type":"hello","role":"extension","token":TOKEN}).to_string())).await.unwrap();
    next_json(&mut ext).await; // platform

    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/streamdeck/tests/fake-streamdeck.js");
    let mut child = Command::new("node")
        .arg(script)
        .env("MUSIC_OVERLAY_HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();

    async fn until<F: Fn(&Value) -> bool>(lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>, f: F) -> Value {
        timeout(Duration::from_secs(30), async {
            loop {
                let l = lines.next_line().await.unwrap().expect("plugin terminé");
                if let Ok(v) = serde_json::from_str::<Value>(&l) { if std::env::var("SD_DEBUG").is_ok() { eprintln!("EV {} {} {}", v["ev"], v["kind"], v["svg"].as_str().map(|s| s.contains("Mon Titre")).unwrap_or(false)); }
                    if f(&v) {
                        return v;
                    }
                }
            }
        })
        .await
        .expect("événement attendu non reçu")
    }

    until(&mut lines, |v| v["ev"] == "registered").await;

    // Le plugin s'est authentifié auprès du bridge : on lui envoie un état, la touche « en cours » doit l'afficher.
    let st = json!({"provider":"deezer","title":"Mon Titre","artist":"Mon Artiste","playing":true,"volume":0.5,"canVolume":true});
    // (le plugin peut mettre un instant à se connecter : on renvoie l'état jusqu'à ce qu'il apparaisse)
    let mut shown = None;
    for _ in 0..20 {
        ext.send(Message::text(json!({"type":"state","state":st}).to_string())).await.unwrap();
        if let Ok(v) = timeout(Duration::from_millis(500), until(&mut lines, |v| v["ev"] == "setImage" && v["kind"] == "nowplaying" && v["svg"].as_str().is_some_and(|s| s.contains("Mon Titre")))).await {
            shown = Some(v);
            break;
        }
    }
    assert!(shown.is_some(), "la touche « en cours » n'a jamais affiché le titre");
    // pause visible sur la touche lecture/pause
    // (l'image de la touche lecture/pause est dessinée juste avant : on renvoie l'état pour la revoir)
    ext.send(Message::text(json!({"type":"state","state":st}).to_string())).await.unwrap();
    until(&mut lines, |v| v["ev"] == "setImage" && v["kind"] == "playpause" && v["svg"].as_str().is_some_and(|s| s.contains("rx=\"3\""))).await;

    // interrupteurs : touche OFF au départ, un appui l'active (réponse du pont) et la touche passe à ON
    until(&mut lines, |v| v["ev"] == "setImage" && v["kind"] == "feat-overlay" && v["svg"].as_str().is_some_and(|s| s.contains(">OFF<"))).await;
    stdin.write_all(b"press feat-overlay\n").await.unwrap();
    until(&mut lines, |v| v["ev"] == "setImage" && v["kind"] == "feat-overlay" && v["svg"].as_str().is_some_and(|s| s.contains(">ON<"))).await;
    assert!(overlay.load(std::sync::atomic::Ordering::SeqCst));
    // un refus de l'application → alerte sur la touche
    stdin.write_all(b"press feat-discord\n").await.unwrap();
    until(&mut lines, |v| v["ev"] == "showAlert" && v["kind"] == "feat-discord").await;

    // appuis → commandes reçues par l'extension
    stdin.write_all(b"press next\n").await.unwrap();
    let c = next_cmd(&mut ext).await;
    assert_eq!(c["action"], "next");
    ext.send(Message::text(json!({"type":"result","id":c["id"],"ok":true}).to_string())).await.unwrap();

    stdin.write_all(b"press volup\n").await.unwrap();
    let c = next_cmd(&mut ext).await;
    assert_eq!((c["action"].as_str(), c["value"].as_f64()), (Some("volume"), Some(0.6)));
    ext.send(Message::text(json!({"type":"result","id":c["id"],"ok":true}).to_string())).await.unwrap();

    stdin.write_all(b"press voldown\npress voldown\n").await.unwrap();
    let c1 = next_cmd(&mut ext).await;
    let c2 = next_cmd(&mut ext).await;
    assert_eq!(c1["value"].as_f64(), Some(0.5));
    assert_eq!(c2["value"].as_f64(), Some(0.4));
    for c in [&c1, &c2] {
        ext.send(Message::text(json!({"type":"result","id":c["id"],"ok":true}).to_string())).await.unwrap();
    }

    // échec côté extension → alerte sur la touche
    stdin.write_all(b"press previous\n").await.unwrap();
    let c = next_cmd(&mut ext).await;
    assert_eq!(c["action"], "prev");
    ext.send(Message::text(json!({"type":"result","id":c["id"],"ok":false,"error":"x"}).to_string())).await.unwrap();
    until(&mut lines, |v| v["ev"] == "showAlert" && v["kind"] == "previous").await;

    // ---- touches à options (inspecteur de propriétés) ----
    ext.send(Message::text(json!({"type":"state","state":st}).to_string())).await.unwrap(); // toutes les touches se redessinent
    // plateforme : par défaut Deezer (ON) ; après choix de YouTube dans l'inspecteur : OFF, et l'appui vise YouTube
    until(&mut lines, |v| v["ev"] == "setImage" && v["kind"] == "platform" && v["svg"].as_str().is_some_and(|s| s.contains("Deezer") && s.contains(">ON<"))).await;
    stdin.write_all(b"settings platform {\"platform\":\"youtube\"}\n").await.unwrap();
    until(&mut lines, |v| v["ev"] == "setImage" && v["kind"] == "platform" && v["svg"].as_str().is_some_and(|s| s.contains("YouTube") && s.contains(">OFF<"))).await;
    stdin.write_all(b"press platform\n").await.unwrap();
    // option d'overlay : « Pochette » (OFF)
    stdin.write_all(b"settings overlayopt {\"option\":\"show_cover\"}\n").await.unwrap();
    until(&mut lines, |v| v["ev"] == "setImage" && v["kind"] == "overlayopt" && v["svg"].as_str().is_some_and(|s| s.contains("Pochette") && s.contains(">OFF<"))).await;
    stdin.write_all(b"press overlayopt\n").await.unwrap();
    // taille / opacité : valeur affichée, sens et pas choisis
    ext.send(Message::text(json!({"type":"state","state":st}).to_string())).await.unwrap();
    until(&mut lines, |v| v["ev"] == "setImage" && v["kind"] == "overlaysize" && v["svg"].as_str().is_some_and(|s| s.contains("120 %"))).await;
    until(&mut lines, |v| v["ev"] == "setImage" && v["kind"] == "overlayopacity" && v["svg"].as_str().is_some_and(|s| s.contains("50 %"))).await;
    stdin.write_all(b"press overlaysize\n").await.unwrap(); // défaut : agrandir de 10 %
    stdin.write_all(b"settings overlaysize {\"dir\":\"down\",\"step\":25}\n").await.unwrap();
    stdin.write_all(b"press overlaysize\n").await.unwrap();
    stdin.write_all(b"settings overlayopacity {\"dir\":\"down\",\"step\":\"abc\"}\n").await.unwrap(); // pas invalide → 10 %
    stdin.write_all(b"press overlayopacity\n").await.unwrap();
    // style : affiche le style courant ; « précédent » choisi
    until(&mut lines, |v| v["ev"] == "setImage" && v["kind"] == "overlaystyle" && v["svg"].as_str().is_some_and(|s| s.contains("Classique"))).await;
    stdin.write_all(b"press overlaystyle\nsettings overlaystyle {\"dir\":\"prev\"}\npress overlaystyle\n").await.unwrap();
    // playlists ; déplacer (refusé par l'application → alerte sur la touche)
    stdin.write_all(b"press playlists\npress overlaymove\n").await.unwrap();
    until(&mut lines, |v| v["ev"] == "showAlert" && v["kind"] == "overlaymove").await;
    // volume : pas réglé à 5 %
    stdin.write_all(b"settings volup {\"step\":5}\npress volup\n").await.unwrap();
    let c = next_cmd(&mut ext).await;
    assert_eq!((c["action"].as_str(), c["value"].as_f64()), (Some("volume"), Some(0.55)));
    ext.send(Message::text(json!({"type":"result","id":c["id"],"ok":true}).to_string())).await.unwrap();
    stdin.write_all(b"settings voldown {\"step\":100}\npress voldown\n").await.unwrap(); // pas hors limites → 10 %
    let c = next_cmd(&mut ext).await;
    assert_eq!(c["value"].as_f64(), Some(0.45));
    ext.send(Message::text(json!({"type":"result","id":c["id"],"ok":true}).to_string())).await.unwrap();

    let got = ops.lock().unwrap().clone();
    let strip = |v: &Value| {
        let mut v = v.clone();
        v.as_object_mut().unwrap().remove("type");
        v.as_object_mut().unwrap().remove("id");
        v
    };
    let got: Vec<Value> = got.iter().map(strip).collect();
    let want = vec![
        json!({"op":"platform","platform":"youtube"}),
        json!({"op":"option","option":"show_cover"}),
        json!({"op":"adjust","key":"scale","delta":0.1}),
        json!({"op":"adjust","key":"scale","delta":-0.25}),
        json!({"op":"adjust","key":"opacity","delta":-0.1}),
        json!({"op":"style","dir":1}),
        json!({"op":"style","dir":-1}),
        json!({"op":"ui","action":"playlists"}),
        json!({"op":"ui","action":"move"}),
    ];
    assert_eq!(got, want);

    // plus d'extension → touches « hors ligne » et alerte à l'appui
    drop(ext);
    until(&mut lines, |v| v["ev"] == "setImage" && v["kind"] == "next" && v["svg"].as_str().is_some_and(|s| s.contains("Brave ?"))).await;
    stdin.write_all(b"press toggle_unused\npress playpause\n").await.unwrap();
    until(&mut lines, |v| v["ev"] == "showAlert" && v["kind"] == "playpause").await;

    let _ = stdin.write_all(b"quit\n").await;
    let _ = std::fs::remove_dir_all(&home);
}

async fn next_cmd<S>(ext: &mut S) -> Value
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let v = next_json(ext).await;
        if v["type"] == "cmd" {
            assert!(v["id"].as_str().unwrap().starts_with("sd-"));
            return v;
        }
    }
}
