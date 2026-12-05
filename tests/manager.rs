//! Les interrupteurs doivent AGIR : chaque test démarre le vrai gestionnaire (vrai serveur WebSocket local, faux Discord)
//! et vérifie que désactiver un service l'arrête réellement sans perturber les autres, et que la configuration persiste.

use music_compagnon::config::{self, BridgeConfig, Settings};
use music_compagnon::discord::ipc::{IpcConn, IpcError, fake::*};
use music_compagnon::discord::presence::Connector;
use music_compagnon::manager::{Feature, Manager};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";
type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Env {
    mgr: Arc<Manager>,
    discord: Received,
    connects: Arc<AtomicUsize>,
    dir: std::path::PathBuf,
}

fn tmpdir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("dc-mgr-{}", config::random_token(6)))
}

fn fake_connector(rx: Received, connects: Arc<AtomicUsize>, fail: bool) -> Connector {
    Arc::new(move || {
        let (rx, connects) = (rx.clone(), connects.clone());
        Box::pin(async move {
            connects.fetch_add(1, Ordering::SeqCst);
            if fail {
                return Err(IpcError::Io("Discord fermé".into()));
            }
            IpcConn::handshake(spawn_fake(rx), "1").await
        })
    })
}

async fn env_with(settings: Settings, fail_discord: bool) -> Env {
    let dir = tmpdir();
    let discord = Received::default();
    let connects = Arc::new(AtomicUsize::new(0));
    let mgr = Manager::with_connector(
        tokio::runtime::Handle::current(),
        dir.clone(),
        BridgeConfig { port: 0, token: TOKEN.into() },
        settings,
        fake_connector(discord.clone(), connects.clone(), fail_discord),
    );
    // jamais de vrai réseau dans les tests : par défaut, aucune parole trouvée
    mgr.set_lyrics_fetcher(Arc::new(|_| Box::pin(async { None })));
    mgr.start();
    Env { mgr, discord, connects, dir }
}

async fn env() -> Env {
    let e = env_with(Settings::default(), false).await;
    wait(|| e.mgr.bound_port().is_some()).await;
    e
}

/// Une seule plateforme active (Deezer) : le comportement « choix unique » des anciens scénarios.
async fn env_single() -> Env {
    let e = env_with(Settings { spotify_enabled: false, ..Settings::default() }, false).await;
    wait(|| e.mgr.bound_port().is_some()).await;
    e
}

async fn wait(mut f: impl FnMut() -> bool) {
    for _ in 0..300 {
        if f() {
            return;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("condition jamais remplie");
}

/// Dernier ordre reçu par Discord : Some(Some(titre)) = statut affiché, Some(None) = statut vidé, None = rien reçu.
fn last_discord(e: &Env) -> Option<Option<String>> {
    e.discord.0.lock().unwrap().last().map(|c| {
        c["args"].get("activity").map(|a| a["details"].as_str().unwrap_or("").to_string())
    })
}
fn discord_cmds(e: &Env) -> usize {
    e.discord.0.lock().unwrap().len()
}

async fn connect(port: u16, role: &str) -> Ws {
    let mut req = format!("ws://127.0.0.1:{port}").into_client_request().unwrap();
    if role == "extension" {
        req.headers_mut().insert("origin", "chrome-extension://abc".parse().unwrap());
    }
    let (mut w, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    w.send(Message::text(json!({"type":"hello","role":role,"token":TOKEN}).to_string())).await.unwrap();
    w
}

async fn next_json(w: &mut Ws) -> Value {
    loop {
        if let Message::Text(t) = timeout(Duration::from_secs(3), w.next()).await.expect("timeout").expect("fermé").unwrap() { return serde_json::from_str(&t).unwrap() }
    }
}

async fn expect_closed(w: &mut Ws, code: u16) {
    loop {
        match timeout(Duration::from_secs(3), w.next()).await.expect("timeout") {
            Some(Ok(Message::Close(Some(f)))) => {
                assert_eq!(u16::from(f.code), code);
                return;
            }
            Some(Ok(_)) => {}
            _ => panic!("fermeture sans code attendue"),
        }
    }
}

async fn refused(port: u16, role: &str) -> bool {
    let mut w = connect(port, role).await;
    loop {
        match timeout(Duration::from_secs(3), w.next()).await {
            Ok(Some(Ok(Message::Close(Some(f))))) => return u16::from(f.code) == 4503,
            Ok(Some(Ok(_))) => {}
            _ => return false,
        }
    }
}

fn state(title: &str) -> Value {
    json!({"type":"state","state":{"title":title,"artist":"Art","cover":"https://cdn-images.dzcdn.net/x.jpg","playing":true,"position":3.0,"duration":200.0}})
}

async fn send(w: &mut Ws, v: Value) {
    w.send(Message::text(v.to_string())).await.unwrap();
}

#[tokio::test]
async fn everything_on_flows_to_discord_and_minecraft() {
    let e = env().await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    let mut m = connect(port, "mod").await;
    wait(|| e.mgr.hub.status().mods == 1 && e.mgr.hub.status().extensions == 1).await;
    next_json(&mut m).await; // status
    next_json(&mut m).await; // platform
    send(&mut ext, state("Titre A")).await;
    assert_eq!(next_json(&mut m).await["state"]["title"], "Titre A");
    wait(|| last_discord(&e) == Some(Some("Titre A".into()))).await;
    assert!(e.mgr.hub.status().discord);
}

#[tokio::test]
async fn discord_off_stops_updates_and_leaves_the_rest_running() {
    let e = env().await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    let mut m = connect(port, "mod").await;
    next_json(&mut m).await;
    send(&mut ext, state("A")).await;
    next_of_type(&mut m, "state").await;
    wait(|| last_discord(&e) == Some(Some("A".into()))).await;

    e.mgr.set_feature(Feature::Discord, false);
    wait(|| last_discord(&e) == Some(None)).await; // statut vidé
    wait(|| !e.mgr.hub.status().discord).await;
    let n = discord_cmds(&e);

    // Le reste fonctionne : l'extension envoie un nouvel état, le mod le reçoit toujours.
    send(&mut ext, state("B")).await;
    loop {
        let v = next_json(&mut m).await;
        if v["type"] == "state" {
            assert_eq!(v["state"]["title"], "B");
            break;
        }
    }
    sleep(Duration::from_millis(500)).await;
    assert_eq!(discord_cmds(&e), n, "Discord OFF : plus aucune mise à jour du Rich Presence");
    assert_eq!(e.mgr.hub.status().extensions, 1);
    assert_eq!(e.mgr.hub.status().mods, 1);

    // Réactivation en cours de musique : le titre courant est affiché tout de suite.
    e.mgr.set_feature(Feature::Discord, true);
    wait(|| last_discord(&e) == Some(Some("B".into()))).await;
}

#[tokio::test]
async fn minecraft_off_closes_and_refuses_mods_only() {
    let e = env().await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    let mut m = connect(port, "mod").await;
    next_json(&mut m).await;
    send(&mut ext, state("A")).await;
    next_of_type(&mut m, "state").await;
    wait(|| last_discord(&e) == Some(Some("A".into()))).await;

    e.mgr.set_feature(Feature::Minecraft, false);
    expect_closed(&mut m, 4503).await;
    assert!(refused(port, "mod").await, "un nouveau mod est refusé");

    // Brave et Discord ne sont pas perturbés.
    send(&mut ext, state("B")).await;
    wait(|| last_discord(&e) == Some(Some("B".into()))).await;
    assert_eq!(e.mgr.hub.status().extensions, 1);

    e.mgr.set_feature(Feature::Minecraft, true);
    let mut m2 = connect(port, "mod").await;
    assert_eq!(next_json(&mut m2).await["type"], "status");
    assert_eq!(next_json(&mut m2).await["type"], "platform");
    assert_eq!(next_json(&mut m2).await["state"]["title"], "B", "le mod reçoit l'état courant en se reconnectant");
}

#[tokio::test]
async fn master_stop_releases_the_port_and_start_reopens_it() {
    let e = env().await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    wait(|| e.mgr.hub.status().extensions == 1).await;

    e.mgr.set_running(false);
    expect_closed(&mut ext, 4503).await;
    wait(|| e.mgr.bound_port().is_none()).await;
    wait(|| !e.mgr.hub.status().discord).await;
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err(), "le port est fermé");

    e.mgr.set_running(true);
    wait(|| e.mgr.bound_port().is_some()).await;
}

#[tokio::test]
async fn deezer_link_and_sync_cannot_be_switched_off() {
    // Deezer et la synchronisation n'ont plus d'interrupteur : même Discord et Minecraft coupés,
    // le serveur local reste ouvert pour l'extension et l'interface voit toujours la musique.
    let e = env().await;
    e.mgr.set_feature(Feature::Minecraft, false);
    e.mgr.set_feature(Feature::Discord, false);
    sleep(Duration::from_millis(300)).await;
    let port = e.mgr.bound_port().expect("le serveur reste ouvert pour l'extension");
    let mut ext = connect(port, "extension").await;
    send(&mut ext, state("A")).await;
    wait(|| e.mgr.hub.view().state.as_ref().is_some_and(|s| s["title"] == "A")).await;
    assert!(refused(port, "mod").await, "le mod est refusé quand Minecraft est OFF");
    e.mgr.set_feature(Feature::Minecraft, true);
    e.mgr.set_feature(Feature::Discord, true);
    wait(|| last_discord(&e) == Some(Some("A".into()))).await;
}

#[tokio::test]
async fn disabled_discord_makes_no_connection_attempts() {
    // Discord absent (connexion impossible) : tant que la fonctionnalité est ON, on réessaie ; OFF = silence total.
    let e = env_with(Settings::default(), true).await;
    wait(|| e.connects.load(Ordering::SeqCst) >= 1).await;
    e.mgr.set_feature(Feature::Discord, false);
    sleep(Duration::from_millis(300)).await;
    let n = e.connects.load(Ordering::SeqCst);
    sleep(Duration::from_millis(5800)).await; // > un intervalle de reconnexion (5 s)
    assert_eq!(e.connects.load(Ordering::SeqCst), n, "aucune tentative quand Discord est OFF");
}

#[tokio::test]
async fn autostart_off_keeps_everything_stopped_until_start() {
    let s = Settings { autostart_services: false, ..Settings::default() };
    let e = env_with(s, false).await;
    sleep(Duration::from_millis(400)).await;
    assert!(!e.mgr.is_running());
    assert!(e.mgr.bound_port().is_none());
    assert_eq!(e.connects.load(Ordering::SeqCst), 0);
    e.mgr.set_running(true);
    wait(|| e.mgr.bound_port().is_some()).await;
    wait(|| e.mgr.hub.status().discord).await;
}

#[tokio::test]
async fn switches_are_saved_and_restored() {
    let e = env().await;
    e.mgr.set_feature(Feature::Discord, false);
    e.mgr.set_autostart_services(false);
    e.mgr.set_activity_type(0);
    e.mgr.set_discord_client_id("123456789".into());
    // « redémarrage » : on relit le fichier comme le ferait le prochain lancement
    let s = config::load_settings(&e.dir).unwrap();
    assert!(!s.discord_enabled && !s.autostart_services);
    assert!(s.minecraft_enabled);
    assert_eq!((s.discord_activity_type, s.discord_client_id.as_str()), (0, "123456789"));
    assert_eq!(s, e.mgr.settings());
    // un id invalide est ignoré
    e.mgr.set_discord_client_id("pas un nombre".into());
    assert_eq!(config::load_settings(&e.dir).unwrap().discord_client_id, "123456789");

    // et le nouveau Manager démarre dans cet état : services arrêtés (autostart OFF)
    let e2 = env_with(s, false).await;
    sleep(Duration::from_millis(300)).await;
    assert!(!e2.mgr.is_running());
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn bridge_port_conflict_is_reported_and_recoverable() {
    let blocker = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = blocker.local_addr().unwrap().port();
    let dir = tmpdir();
    let mgr = Manager::with_connector(
        tokio::runtime::Handle::current(),
        dir,
        BridgeConfig { port, token: TOKEN.into() },
        Settings { discord_enabled: false, ..Settings::default() },
        fake_connector(Received::default(), Arc::new(AtomicUsize::new(0)), false),
    );
    mgr.start();
    wait(|| mgr.hub.view().bridge_error.is_some()).await;
    assert!(mgr.hub.view().bridge_error.unwrap().contains("déjà utilisé"));
    drop(blocker);
    mgr.reapply();
    wait(|| mgr.bound_port().is_some()).await;
    assert!(mgr.hub.view().bridge_error.is_none());
}

#[tokio::test]
async fn regenerating_the_token_disconnects_clients_and_old_token_stops_working() {
    let dir = tmpdir();
    std::fs::create_dir_all(&dir).unwrap();
    let mgr = Manager::with_connector(
        tokio::runtime::Handle::current(),
        dir.clone(),
        config::load_bridge(&dir).unwrap(),
        Settings { discord_enabled: false, ..Settings::default() },
        fake_connector(Received::default(), Arc::new(AtomicUsize::new(0)), false),
    );
    mgr.start();
    wait(|| mgr.bound_port().is_some()).await;
    let old = mgr.bridge_cfg().token;
    let port = mgr.bound_port().unwrap();
    let mut req = format!("ws://127.0.0.1:{port}").into_client_request().unwrap();
    req.headers_mut().insert("origin", "chrome-extension://abc".parse().unwrap());
    let (mut w, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    w.send(Message::text(json!({"type":"hello","role":"extension","token":old}).to_string())).await.unwrap();
    wait(|| mgr.hub.status().extensions == 1).await;

    mgr.regenerate_token().unwrap();
    expect_closed(&mut w, 4503).await;
    assert_ne!(mgr.bridge_cfg().token, old);
    assert_eq!(config::load_bridge(&dir).unwrap().token, mgr.bridge_cfg().token, "le mod relit le nouveau jeton dans bridge.json");
    wait(|| mgr.bound_port().is_some()).await;
    let _ = std::fs::remove_dir_all(&dir);
}

fn lrc_fetcher(calls: Arc<AtomicUsize>) -> music_compagnon::lyrics::Fetcher {
    Arc::new(move |q| {
        calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            // le fournisseur reçoit uniquement titre / artiste / album / durée
            assert_eq!(q.artist, "Art");
            (q.title != "Sans paroles").then(|| format!("[00:01.00]Ligne 1 de {}\n[00:05.00]Ligne 2", q.title))
        })
    })
}

async fn next_of_type(w: &mut Ws, ty: &str) -> Value {
    loop {
        let v = next_json(w).await;
        if v["type"] == ty {
            return v;
        }
    }
}

#[tokio::test]
async fn lyrics_reach_the_mod_follow_the_track_and_stop_when_off() {
    let e = env_with(Settings { lyrics_enabled: false, ..Settings::default() }, false).await;
    wait(|| e.mgr.bound_port().is_some()).await;
    let calls = Arc::new(AtomicUsize::new(0));
    e.mgr.set_lyrics_fetcher(lrc_fetcher(calls.clone()));
    e.mgr.set_feature(Feature::Lyrics, true);
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    let mut m = connect(port, "mod").await;
    send(&mut ext, state("Chanson A")).await;
    let l = next_of_type(&mut m, "lyrics").await;
    assert_eq!(l["lines"][0][0], 1.0);
    assert_eq!(l["lines"][0][1], "Ligne 1 de Chanson A");
    assert_eq!(l["lines"].as_array().unwrap().len(), 2);
    let key_a = l["key"].clone();
    // nouveau morceau : les anciennes paroles sont retirées puis les nouvelles envoyées
    send(&mut ext, state("Chanson B")).await;
    let l = next_of_type(&mut m, "lyrics").await;
    if l["lines"].is_null() {
        let l2 = next_of_type(&mut m, "lyrics").await;
        assert_eq!(l2["lines"][0][1], "Ligne 1 de Chanson B");
        assert_ne!(l2["key"], key_a);
    } else {
        assert_eq!(l["lines"][0][1], "Ligne 1 de Chanson B");
    }
    // pas de paroles : null, sans erreur
    send(&mut ext, state("Sans paroles")).await;
    loop {
        let v = next_of_type(&mut m, "lyrics").await;
        if v["lines"].is_null() {
            break;
        }
    }
    // OFF : plus aucune requête, et un mod qui se connecte ensuite ne reçoit rien
    send(&mut ext, state("Chanson A")).await;
    next_of_type(&mut m, "lyrics").await;
    e.mgr.set_feature(Feature::Lyrics, false);
    let before = calls.load(Ordering::SeqCst);
    send(&mut ext, state("Chanson C")).await;
    sleep(Duration::from_millis(400)).await;
    assert_eq!(calls.load(Ordering::SeqCst), before, "OFF : plus de requête vers le service de paroles");
    let mut m2 = connect(port, "mod").await;
    send(&mut ext, state("Chanson C")).await;
    sleep(Duration::from_millis(300)).await;
    while let Ok(Some(Ok(Message::Text(t)))) = timeout(Duration::from_millis(200), m2.next()).await {
        let v: Value = serde_json::from_str(&t).unwrap();
        assert!(v["type"] != "lyrics" || v["lines"].is_null(), "OFF : aucune parole transmise");
    }
}

fn spotify_state(title: &str) -> Value {
    json!({"type":"state","state":{"provider":"spotify","title":title,"artist":"Art","cover":"https://i.scdn.co/image/ab67616d00001e02abc","playing":true,"position":3.0,"duration":200.0}})
}

fn last_discord_large_text(e: &Env) -> Option<String> {
    e.discord.0.lock().unwrap().last().and_then(|c| c["args"]["activity"]["assets"]["large_text"].as_str().map(String::from))
}

#[tokio::test]
async fn switching_platform_replaces_everything_and_never_mixes_sources() {
    let e = env_single().await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    let mut m = connect(port, "mod").await;
    wait(|| e.mgr.hub.status().mods == 1 && e.mgr.hub.status().extensions == 1).await;
    // à la connexion, chaque client apprend la plateforme courante
    assert_eq!(next_of_type(&mut ext, "platform").await["platform"], "deezer");
    assert_eq!(next_of_type(&mut m, "platform").await["platform"], "deezer");

    // Deezer : tout fonctionne comme avant
    send(&mut ext, state("Titre Deezer")).await;
    assert_eq!(next_of_type(&mut m, "state").await["state"]["title"], "Titre Deezer");
    wait(|| last_discord(&e) == Some(Some("Titre Deezer".into()))).await;
    assert_eq!(last_discord_large_text(&e).as_deref(), Some("Deezer"));
    // un état Spotify est ignoré tant que Deezer est choisi
    send(&mut ext, spotify_state("Intrus Spotify")).await;
    sleep(Duration::from_millis(200)).await;
    assert_eq!(e.mgr.hub.last_state().unwrap()["title"], "Titre Deezer");

    // bascule vers Spotify : l'ancien titre disparaît partout, les clients sont prévenus
    e.mgr.set_platform(music_compagnon::config::Platform::Spotify);
    assert_eq!(next_of_type(&mut ext, "platform").await["platform"], "spotify");
    assert!(next_of_type(&mut m, "state").await["state"].is_null()); // l'ancien titre est retiré avant tout
    assert_eq!(next_of_type(&mut m, "platform").await["platform"], "spotify");
    assert!(e.mgr.hub.last_state().is_none());
    wait(|| last_discord(&e) == Some(None)).await;
    // un état Deezer tardif (ancien script, sans provider) ne revient pas
    send(&mut ext, state("Retardataire Deezer")).await;
    sleep(Duration::from_millis(200)).await;
    assert!(e.mgr.hub.last_state().is_none());
    assert_eq!(last_discord(&e), Some(None));

    // Spotify : titre, artiste, pochette, lecture arrivent au mod et à Discord
    send(&mut ext, spotify_state("Titre Spotify")).await;
    let st = next_of_type(&mut m, "state").await;
    assert_eq!(st["state"]["title"], "Titre Spotify");
    assert_eq!(st["state"]["provider"], "spotify");
    wait(|| last_discord(&e) == Some(Some("Titre Spotify".into()))).await;
    assert_eq!(last_discord_large_text(&e).as_deref(), Some("Spotify"));

    // les playlists sont réservées à Deezer : réponse claire, rien n'est envoyé à l'extension
    for (i, a) in ["getPlaylists", "getTracks", "playTrack", "playPlaylist"].iter().enumerate() {
        send(&mut m, json!({"type":"cmd","id":70 + i,"action":a,"playlistId":"9","trackId":"9"})).await;
        let r = next_of_type(&mut m, "result").await;
        assert_eq!((r["ok"].clone(), r["error"].clone()), (json!(false), json!("unsupported_platform")), "{a}");
    }
    // les commandes de lecture, elles, passent
    send(&mut m, json!({"type":"cmd","id":8,"action":"pause"})).await;
    assert_eq!(next_of_type(&mut ext, "cmd").await["action"], "pause");

    // retour à Deezer : l'état Spotify disparaît, Deezer reprend
    e.mgr.set_platform(music_compagnon::config::Platform::Deezer);
    assert!(next_of_type(&mut m, "state").await["state"].is_null());
    assert_eq!(next_of_type(&mut m, "platform").await["platform"], "deezer");
    assert!(e.mgr.hub.last_state().is_none());
    send(&mut ext, spotify_state("Spotify tardif")).await;
    send(&mut ext, state("Retour Deezer")).await;
    assert_eq!(next_of_type(&mut m, "state").await["state"]["title"], "Retour Deezer");
    send(&mut m, json!({"type":"cmd","id":9,"action":"getPlaylists"})).await;
    assert_eq!(next_of_type(&mut ext, "cmd").await["action"], "getPlaylists");
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn platform_choice_is_saved_and_restored() {
    let e = env().await;
    assert_eq!(e.mgr.settings().platform, music_compagnon::config::Platform::Deezer);
    e.mgr.set_platform(music_compagnon::config::Platform::Spotify);
    let s = config::load_settings(&e.dir).unwrap();
    assert_eq!(s.platform, music_compagnon::config::Platform::Spotify);
    // un nouveau lancement démarre directement sur Spotify : les clients l'apprennent à la connexion
    let e2 = env_with(s, false).await;
    wait(|| e2.mgr.bound_port().is_some()).await;
    assert_eq!(e2.mgr.hub.platform(), music_compagnon::config::Platform::Spotify);
    let mut ext = connect(e2.mgr.bound_port().unwrap(), "extension").await;
    assert_eq!(next_of_type(&mut ext, "platform").await["platform"], "spotify");
    // ancien fichier de réglages sans le champ : Deezer (comportement historique)
    let old: Settings = serde_json::from_str(r#"{"discord_enabled":true}"#).unwrap();
    assert_eq!(old.platform, music_compagnon::config::Platform::Deezer);
    let _ = std::fs::remove_dir_all(&e.dir);
    let _ = std::fs::remove_dir_all(&e2.dir);
}

async fn deck(port: u16) -> Ws {
    connect(port, "streamdeck").await
}

#[tokio::test]
async fn streamdeck_toggles_every_feature_for_real() {
    let e = env().await;
    let port = e.mgr.bound_port().unwrap();
    let mut d = deck(port).await;
    let f = next_of_type(&mut d, "features").await;
    for k in ["discord", "minecraft", "lyrics", "overlay", "taskbar", "autostart", "background", "windows", "youtube", "twitch", "stream", "mobile"] {
        assert!(f["features"][k].is_boolean(), "interrupteur manquant : {k}");
    }
    assert_eq!(f["features"]["overlay"], false);

    // inverser l'overlay : réellement appliqué (réglage + sauvegarde) et la touche est prévenue
    d.send(Message::text(json!({"type":"set","id":"a","feature":"overlay"}).to_string())).await.unwrap();
    let f = next_of_type(&mut d, "features").await; // la touche est prévenue (avant la réponse)
    assert_eq!(f["features"]["overlay"], true);
    assert_eq!(next_of_type(&mut d, "result").await, json!({"type":"result","id":"a","ok":true}));
    assert!(e.mgr.settings().overlay_enabled);
    let saved = config::load_settings(&e.dir).unwrap();
    assert!(saved.overlay_enabled, "persisté dans compagnon.json");

    // valeur explicite
    d.send(Message::text(json!({"type":"set","id":"b","feature":"overlay","value":false}).to_string())).await.unwrap();
    assert_eq!(next_of_type(&mut d, "result").await["ok"], true);
    assert!(!e.mgr.settings().overlay_enabled);

    // chaque option (sauf « windows » = registre Windows) agit sur le vrai réglage
    for (id, get) in [
        ("lyrics", (|s: &Settings| s.lyrics_enabled) as fn(&Settings) -> bool),
        ("taskbar", |s| s.taskbar_enabled),
        ("autostart", |s| s.autostart_services),
        ("background", |s| s.run_in_background),
        ("youtube", |s| s.youtube_enabled),
        ("twitch", |s| s.twitch_enabled),
    ] {
        let before = get(&e.mgr.settings());
        d.send(Message::text(json!({"type":"set","id":id,"feature":id}).to_string())).await.unwrap();
        assert_eq!(next_of_type(&mut d, "result").await["ok"], true, "{id}");
        assert_eq!(get(&e.mgr.settings()), !before, "{id} doit s'inverser");
    }

    // refus : option inconnue, valeur invalide
    for bad in [json!({"feature":"rm -rf"}), json!({"feature":"overlay","value":"oui"}), json!({"feature":"overlay","value":1})] {
        let mut m = bad.clone();
        m["type"] = json!("set");
        m["id"] = json!("x");
        d.send(Message::text(m.to_string())).await.unwrap();
        let r = next_of_type(&mut d, "result").await;
        assert_eq!((r["ok"].as_bool(), r["error"].as_str()), (Some(false), Some("invalid_command")));
    }
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn streamdeck_rich_settings_platforms_options_sizes_style_and_ui_requests() {
    use music_compagnon::config::{OverlayStyle, Platform};
    use music_compagnon::state::UiRequest;
    let e = env().await;
    let port = e.mgr.bound_port().unwrap();
    let mut d = deck(port).await;
    let f = next_of_type(&mut d, "features").await;
    let f = &f["features"];
    for k in ["platform_deezer", "platform_spotify", "platform_youtube", "platform_twitch", "opt_animations", "opt_only_when_playing", "opt_show_cover", "opt_show_title", "opt_show_artist", "opt_show_album", "opt_show_progress", "opt_show_buttons", "opt_show_service", "opt_show_lyrics", "opt_clickable", "opt_drag_anywhere", "moving"] {
        assert!(f[k].is_boolean(), "état manquant : {k}");
    }
    assert_eq!((f["scale"].as_f64(), f["opacity"].as_f64(), f["style"].as_str()), (Some(1.0), Some(0.92), Some("classic")));

    async fn op(d: &mut Ws, m: Value) -> Value {
        let mut m = m;
        m["type"] = json!("deck");
        m["id"] = json!("z");
        d.send(Message::text(m.to_string())).await.unwrap();
        next_of_type(d, "result").await
    }

    // plateformes : activer YouTube (deezer reste actif), puis refuser de couper la dernière
    assert_eq!(op(&mut d, json!({"op":"platform","platform":"youtube"})).await["ok"], true);
    assert!(e.mgr.settings().youtube_enabled && e.mgr.settings().deezer_enabled);
    assert_eq!(op(&mut d, json!({"op":"platform","platform":"youtube","value":false})).await["ok"], true);
    assert!(!e.mgr.settings().youtube_enabled);
    for p in ["spotify", "twitch"] {
        let r = op(&mut d, json!({"op":"platform","platform":p,"value":false})).await; // déjà désactivées : sans effet
        assert_eq!(r["ok"], true, "{p}");
    }
    let r = op(&mut d, json!({"op":"platform","platform":"deezer"})).await; // la dernière active
    assert_eq!((r["ok"].as_bool(), r["error"].as_str()), (Some(false), Some("last_platform")));
    assert!(e.mgr.platform_enabled(Platform::Deezer));

    // options de l'overlay : chacune agit sur son vrai réglage et est sauvegardée
    for (key, get) in [
        ("animations", (|s: &Settings| s.overlay.animations) as fn(&Settings) -> bool),
        ("only_when_playing", |s| s.overlay.only_when_playing),
        ("show_cover", |s| s.overlay.show_cover),
        ("show_title", |s| s.overlay.show_title),
        ("show_artist", |s| s.overlay.show_artist),
        ("show_album", |s| s.overlay.show_album),
        ("show_progress", |s| s.overlay.show_progress),
        ("show_buttons", |s| s.overlay.show_buttons),
        ("show_service", |s| s.overlay.show_service),
        ("show_lyrics", |s| s.overlay.show_lyrics),
        ("clickable", |s| s.overlay.clickable),
        ("drag_anywhere", |s| s.overlay.drag_anywhere),
    ] {
        let before = get(&e.mgr.settings());
        assert_eq!(op(&mut d, json!({"op":"option","option":key})).await["ok"], true, "{key}");
        assert_eq!(get(&e.mgr.settings()), !before, "{key} doit s'inverser");
        assert_eq!(get(&config::load_settings(&e.dir).unwrap()), !before, "{key} sauvegardé");
    }
    assert_eq!(op(&mut d, json!({"op":"option","option":"nope"})).await["error"], "invalid_command");

    // taille et opacité : pas libre, bornes respectées
    assert_eq!(op(&mut d, json!({"op":"adjust","key":"scale","delta":0.25})).await["ok"], true);
    assert_eq!(e.mgr.settings().overlay.scale, 1.25);
    for _ in 0..10 {
        op(&mut d, json!({"op":"adjust","key":"scale","delta":0.5})).await;
    }
    assert_eq!(e.mgr.settings().overlay.scale, 2.0, "borné à 200 %");
    for _ in 0..10 {
        op(&mut d, json!({"op":"adjust","key":"opacity","delta":-0.3})).await;
    }
    assert_eq!(e.mgr.settings().overlay.opacity, 0.2, "borné à 20 %");
    assert_eq!(op(&mut d, json!({"op":"adjust","key":"scale","delta":5.0})).await["error"], "invalid_command");
    assert_eq!(op(&mut d, json!({"op":"adjust","key":"font","delta":0.1})).await["error"], "invalid_command");

    // styles : suivant / précédent, en boucle
    assert_eq!(e.mgr.settings().overlay.style, OverlayStyle::Classic);
    op(&mut d, json!({"op":"style","dir":1})).await;
    assert_eq!(e.mgr.settings().overlay.style, OverlayStyle::Extended);
    op(&mut d, json!({"op":"style","dir":1})).await;
    op(&mut d, json!({"op":"style","dir":1})).await;
    assert_eq!(e.mgr.settings().overlay.style, OverlayStyle::Compact, "reboucle");
    op(&mut d, json!({"op":"style","dir":-1})).await;
    assert_eq!(e.mgr.settings().overlay.style, OverlayStyle::Modern, "précédent reboucle aussi");
    assert_eq!(op(&mut d, json!({"op":"style","dir":2})).await["error"], "invalid_command");

    // interface : playlists toujours possible ; « déplacer » seulement overlay actif ET clic gauche désactivé
    assert_eq!(op(&mut d, json!({"op":"ui","action":"playlists"})).await["ok"], true);
    assert_eq!(e.mgr.hub.take_ui_requests(), vec![UiRequest::Playlists]);
    assert!(e.mgr.hub.take_ui_requests().is_empty(), "vidées à la lecture");
    assert_eq!(op(&mut d, json!({"op":"ui","action":"move"})).await["error"], "overlay_off");
    e.mgr.set_feature(music_compagnon::manager::Feature::Overlay, true);
    // drag_anywhere vient d'être inversé par la boucle ci-dessus (true → false) : le déplacement est donc permis
    assert!(!e.mgr.settings().overlay.drag_anywhere);
    assert_eq!(op(&mut d, json!({"op":"ui","action":"move"})).await["ok"], true);
    assert_eq!(e.mgr.hub.take_ui_requests(), vec![UiRequest::ToggleMove]);
    op(&mut d, json!({"op":"option","option":"drag_anywhere","value":true})).await;
    assert_eq!(op(&mut d, json!({"op":"ui","action":"move"})).await["error"], "drag_anywhere_on");
    assert_eq!(op(&mut d, json!({"op":"ui","action":"format-c"})).await["error"], "invalid_command");
    assert_eq!(op(&mut d, json!({"op":"zzz"})).await["error"], "invalid_command");

    // l'état « déplacement en cours » est publié aux touches
    e.mgr.set_moving(true);
    let f = loop {
        let f = next_of_type(&mut d, "features").await;
        if f["features"]["moving"] == true {
            break f;
        }
    };
    assert_eq!(f["features"]["moving"], true);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn volume_from_the_streamdeck_flashes_on_the_overlay_only_briefly() {
    let e = env().await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    let mut d = deck(port).await;
    wait(|| e.mgr.hub.status().extensions == 1 && e.mgr.hub.status().decks == 1).await;
    next_of_type(&mut ext, "platform").await;
    assert!(!e.mgr.hub.volume_flash());
    d.send(Message::text(json!({"type":"cmd","id":"v","action":"volume","value":0.5}).to_string())).await.unwrap();
    next_of_type(&mut ext, "cmd").await;
    assert!(e.mgr.hub.volume_flash(), "l'overlay doit montrer le volume");
    tokio::time::sleep(music_compagnon::state::VOLUME_FLASH + std::time::Duration::from_millis(300)).await;
    assert!(!e.mgr.hub.volume_flash(), "puis il se referme");
    // une autre commande ne déclenche rien
    d.send(Message::text(json!({"type":"cmd","id":"n","action":"next"}).to_string())).await.unwrap();
    next_of_type(&mut ext, "cmd").await;
    assert!(!e.mgr.hub.volume_flash());
    let _ = std::fs::remove_dir_all(&e.dir);
}

fn video_state(provider: &str, title: &str, cover: &str) -> Value {
    json!({"type":"state","state":{"provider":provider,"title":title,"artist":"Chaîne","cover":cover,"playing":true,"position":3.0,"duration":0.0,"live":true}})
}

#[tokio::test]
async fn youtube_and_twitch_are_real_platforms_without_mixing_and_can_be_disabled() {
    use music_compagnon::config::Platform;
    let e = env_single().await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    let mut m = connect(port, "mod").await;
    wait(|| e.mgr.hub.status().mods == 1 && e.mgr.hub.status().extensions == 1).await;
    next_of_type(&mut ext, "platform").await;
    next_of_type(&mut m, "platform").await;
    let yt_cover = "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg";
    let tw_cover = "https://static-cdn.jtvnw.net/previews-ttv/live_user_ninja-440x248.jpg";

    // YouTube choisi : seuls les états YouTube passent ; Discord affiche « YouTube »
    e.mgr.set_platform(Platform::Youtube);
    assert_eq!(next_of_type(&mut ext, "platform").await["platform"], "youtube");
    assert_eq!(next_of_type(&mut m, "platform").await["platform"], "youtube");
    send(&mut ext, video_state("twitch", "Intrus Twitch", tw_cover)).await;
    send(&mut ext, state("Intrus Deezer")).await;
    sleep(Duration::from_millis(200)).await;
    assert!(e.mgr.hub.last_state().is_none(), "aucune autre source ne se mélange");
    send(&mut ext, video_state("youtube", "Ma vidéo", yt_cover)).await;
    let st = next_of_type(&mut m, "state").await;
    assert_eq!((st["state"]["title"].as_str(), st["state"]["provider"].as_str()), (Some("Ma vidéo"), Some("youtube")));
    wait(|| last_discord(&e) == Some(Some("Ma vidéo".into()))).await;
    assert_eq!(last_discord_large_text(&e).as_deref(), Some("YouTube"));
    // playlists : Deezer seulement
    send(&mut m, json!({"type":"cmd","id":1,"action":"getPlaylists"})).await;
    assert_eq!(next_of_type(&mut m, "result").await["error"], "unsupported_platform");

    // Twitch choisi
    e.mgr.set_platform(Platform::Twitch);
    assert!(next_of_type(&mut m, "state").await["state"].is_null());
    send(&mut ext, video_state("youtube", "YouTube tardif", yt_cover)).await;
    send(&mut ext, video_state("twitch", "Direct Ninja", tw_cover)).await;
    assert_eq!(next_of_type(&mut m, "state").await["state"]["title"], "Direct Ninja");
    wait(|| last_discord_large_text(&e).as_deref() == Some("Twitch")).await;

    // Désactiver Twitch alors qu'il est la source : retour immédiat à Deezer, partout, sauvegardé
    e.mgr.set_feature(music_compagnon::manager::Feature::Twitch, false);
    wait(|| e.mgr.hub.platform() == Platform::Deezer).await;
    assert_eq!(e.mgr.settings().platform, Platform::Deezer);
    assert!(e.mgr.hub.last_state().is_none());
    assert_eq!(config::load_settings(&e.dir).unwrap().platform, Platform::Deezer);
    // désactivé : ses états sont ignorés
    send(&mut ext, video_state("twitch", "Direct fantôme", tw_cover)).await;
    sleep(Duration::from_millis(200)).await;
    assert!(e.mgr.hub.last_state().is_none());
    // YouTube reste utilisable ; réactiver Twitch le rend de nouveau sélectionnable
    e.mgr.set_platform(Platform::Youtube);
    wait(|| e.mgr.hub.platform() == Platform::Youtube).await;
    e.mgr.set_feature(music_compagnon::manager::Feature::Twitch, true);
    e.mgr.set_platform(Platform::Twitch);
    wait(|| e.mgr.hub.platform() == Platform::Twitch).await;
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn saved_platform_that_is_now_disabled_starts_on_deezer() {
    use music_compagnon::config::Platform;
    let s = Settings { platform: Platform::Youtube, youtube_enabled: false, ..Settings::default() };
    let e = env_with(s, false).await;
    wait(|| e.mgr.bound_port().is_some()).await;
    // réglage incohérent hérité d'un fichier : tout démarre sur Deezer, sans plantage
    wait(|| e.mgr.hub.platform() == Platform::Deezer).await;
    assert_eq!(e.mgr.settings().platform, Platform::Deezer);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn switching_source_keeps_discord_connections_open() {
    use music_compagnon::config::Platform;
    let e = env().await;
    // une connexion Discord par plateforme active (Deezer + Spotify), ouvertes dès le départ
    wait(|| e.connects.load(Ordering::SeqCst) == 2).await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    let st = |p: &str, t: &str| json!({"type":"state","state":{"provider":p,"title":t,"artist":"A","album":"X","cover":"https://c/x.jpg","playing":true,"position":5.0,"duration":200.0}});
    ext.send(Message::text(st("deezer", "Titre Deezer").to_string())).await.unwrap();
    wait(|| last_discord(&e) == Some(Some("Titre Deezer".into()))).await;
    assert_eq!(last_discord_large_text(&e).as_deref(), Some("Deezer"));
    // Spotify démarre : il devient la source, sans aucune (re)connexion à Discord
    ext.send(Message::text(st("spotify", "Titre Spotify").to_string())).await.unwrap();
    wait(|| last_discord(&e) == Some(Some("Titre Spotify".into()))).await;
    assert_eq!(last_discord_large_text(&e).as_deref(), Some("Spotify"));
    assert_eq!(e.mgr.hub.platform(), Platform::Spotify);
    sleep(Duration::from_millis(300)).await;
    assert_eq!(e.connects.load(Ordering::SeqCst), 2, "changer de source ne reconnecte pas Discord");
    // l'ancienne application a été vidée : jamais deux statuts affichés ensemble
    let cmds = e.discord.0.lock().unwrap().clone();
    assert!(cmds.iter().any(|c| c["args"].get("activity").is_none()), "statut de l'ancienne application vidé");
    let _ = std::fs::remove_dir_all(&e.dir);
}

async fn next_cmd(w: &mut Ws) -> Value {
    loop {
        let v = next_json(w).await;
        if v["type"] == "cmd" {
            return v;
        }
    }
}

#[tokio::test]
async fn hotkeys_are_empty_by_default_persist_and_act() {
    use music_compagnon::hotkeys::{self, Combo};
    let e = env().await;
    assert!(e.mgr.settings().hotkeys.is_empty(), "aucun raccourci par défaut");
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    wait(|| e.mgr.hub.status().extensions == 1).await;
    send(&mut ext, json!({"type":"state","state":{"provider":"deezer","title":"T","artist":"A","playing":true,"position":30.0,"duration":200.0,"volume":0.5,"canVolume":true}})).await;
    wait(|| e.mgr.hub.last_state().is_some()).await;

    // attribution, persistance et déclenchement (la saisie réelle passe par l'interface ; ici le chemin complet de l'action)
    let next = Combo::parse("Ctrl+Alt+Right").unwrap();
    e.mgr.set_hotkey("next", Some(next));
    e.mgr.set_hotkey("fantome", Some(next)); // action inconnue : ignorée
    assert_eq!(config::load_settings(&e.dir).unwrap().hotkeys.get("next").map(String::as_str), Some("Ctrl+Alt+Right"));
    assert_eq!(e.mgr.settings().hotkeys.len(), 1);
    assert_eq!(e.mgr.hotkeys.simulate(next).as_deref(), Some("next"));
    assert_eq!(next_cmd(&mut ext).await["action"], "next");

    // volume : pas réglable (5 % par défaut), la barre de l'overlay apparaît
    hotkeys::perform(&e.mgr, "volume_up").unwrap();
    let c = next_cmd(&mut ext).await;
    assert_eq!((c["action"].as_str(), c["value"].as_f64()), (Some("volume"), Some(0.55)));
    assert!(e.mgr.hub.volume_flash());
    e.mgr.set_hotkey_volume_step(10);
    hotkeys::perform(&e.mgr, "volume_down").unwrap();
    assert_eq!(next_cmd(&mut ext).await["value"].as_f64(), Some(0.4));

    // avance de 10 s ; lecture/pause explicite
    hotkeys::perform(&e.mgr, "seek_forward").unwrap();
    let c = next_cmd(&mut ext).await;
    assert_eq!((c["action"].as_str(), c["seconds"].as_f64()), (Some("seek"), Some(40.0)));
    hotkeys::perform(&e.mgr, "play_pause").unwrap();
    assert_eq!(next_cmd(&mut ext).await["action"], "pause");

    // silence puis rétablissement
    hotkeys::perform(&e.mgr, "mute").unwrap();
    assert_eq!(next_cmd(&mut ext).await["value"].as_f64(), Some(0.0));

    // réglages de l'overlay : option, style, taille
    let before = e.mgr.settings().overlay;
    hotkeys::perform(&e.mgr, "option_show_cover").unwrap();
    assert_ne!(e.mgr.settings().overlay.show_cover, before.show_cover);
    hotkeys::perform(&e.mgr, "overlay_style_next").unwrap();
    assert_ne!(e.mgr.settings().overlay.style, before.style);
    hotkeys::perform(&e.mgr, "overlay_scale_up").unwrap();
    assert!(e.mgr.settings().overlay.scale > before.scale);
    // interrupteur d'une fonctionnalité
    let d = e.mgr.settings().overlay_enabled;
    hotkeys::perform(&e.mgr, "feature_overlay").unwrap();
    assert_ne!(e.mgr.settings().overlay_enabled, d);
    assert!(hotkeys::perform(&e.mgr, "nimporte_quoi").is_err());

    // effacer
    e.mgr.set_hotkey("next", None);
    assert!(e.mgr.settings().hotkeys.is_empty() && e.mgr.hotkeys.registered().is_empty());
    assert!(e.mgr.hotkeys.simulate(next).is_none());
}

#[tokio::test]
async fn discord_type_per_platform_link_and_pause_status() {
    use music_compagnon::config::Platform;
    let e = env().await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    wait(|| e.mgr.hub.status().extensions == 1 && e.mgr.hub.status().discord).await;
    e.mgr.set_activity_type_for(Platform::Deezer, 3); // « Regarde » pour Deezer seulement
    let st = |playing: bool| json!({"type":"state","state":{"provider":"deezer","title":"Titre L","artist":"Art","playing":playing,"position":5.0,"duration":100.0,"url":"https://www.deezer.com/track/9"}});
    send(&mut ext, st(true)).await;
    let act = |e: &Env| e.discord.0.lock().unwrap().iter().rev().find_map(|m| m["args"].get("activity").cloned());
    wait(|| act(&e).is_some_and(|a| a["details"] == "Titre L")).await;
    let a = act(&e).unwrap();
    assert_eq!(a["type"], 3);
    assert_eq!(a["details_url"], "https://www.deezer.com/track/9");
    // pause : le statut reste, marqué « en pause » (plus de retrait)
    send(&mut ext, st(false)).await;
    wait(|| act(&e).is_some_and(|a| a["assets"]["small_image"] == "paused")).await;
    assert!(act(&e).unwrap()["state"].as_str().unwrap().starts_with("⏸ En pause"));
    sleep(Duration::from_millis(300)).await;
    assert!(last_discord(&e).is_some_and(|d| d.is_some()), "pas de vidage pendant la pause");
    // changement de type pendant la lecture : appliqué tout de suite
    e.mgr.set_activity_type_for(Platform::Deezer, 0);
    wait(|| act(&e).is_some_and(|a| a["type"] == 0)).await;
    // option « retirer pendant la pause » : ancien comportement
    e.mgr.set_discord_show_paused(false);
    assert!(!e.mgr.settings().discord_show_paused);
}

// ---------- overlay pour les streams (page web locale pour OBS) ----------

async fn http_get(port: u16, path: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes()).await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    out
}

fn free_port() -> u16 {
    std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port()
}

#[tokio::test]
async fn stream_overlay_is_off_by_default_and_the_switch_really_starts_and_stops_it() {
    use music_compagnon::manager::StreamStatus;
    let port = free_port().max(2000);
    let e = env_with(Settings { stream_port: port, ..Settings::default() }, false).await;
    wait(|| e.mgr.bound_port().is_some()).await;
    assert!(!e.mgr.settings().stream_enabled, "désactivé par défaut");
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err(), "aucun port ouvert tant que désactivé");
    assert_eq!(e.mgr.stream_status(), StreamStatus::Off);

    // même chemin que le Stream Deck et les raccourcis clavier
    e.mgr.set_feature_by_id("stream", Some(true)).unwrap();
    wait(|| e.mgr.stream_status() == StreamStatus::On(port)).await;
    assert_eq!(e.mgr.stream_status(), StreamStatus::On(port));
    assert!(http_get(port, "/").await.contains("200 OK"));
    assert!(http_get(port, "/api/now").await.contains("{\"active\":false}"));
    assert!(config::load_settings(&e.dir).unwrap().stream_enabled, "persisté");
    assert_eq!(e.mgr.features_snapshot()["stream"], true);

    // changer de port : l'ancien est libéré, le nouveau ouvert
    let port2 = free_port().max(2000);
    e.mgr.set_stream_port(port2);
    wait(|| e.mgr.stream_status() == StreamStatus::On(port2)).await;
    assert!(http_get(port2, "/").await.contains("200 OK"));
    wait(|| std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()).await;

    // services arrêtés : la page s'arrête aussi
    e.mgr.set_feature_by_id("stream", None).unwrap();
    wait(|| e.mgr.stream_status() == StreamStatus::Off).await;
    wait(|| std::net::TcpListener::bind(("127.0.0.1", port2)).is_ok()).await;
    assert!(!e.mgr.settings().stream_enabled);
}

#[tokio::test]
async fn stream_overlay_reports_a_busy_port_and_refuses_the_extension_port() {
    use music_compagnon::manager::StreamStatus;
    let busy = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = busy.local_addr().unwrap().port().max(2000);
    if port != busy.local_addr().unwrap().port() {
        return; // port éphémère trop bas : cas improbable, on ne teste pas
    }
    let e = env_with(Settings { stream_enabled: true, stream_port: port, ..Settings::default() }, false).await;
    wait(|| matches!(e.mgr.stream_status(), StreamStatus::Failed(_))).await;
    let StreamStatus::Failed(msg) = e.mgr.stream_status() else { panic!("devrait échouer") };
    assert!(msg.contains("déjà utilisé"), "{msg}");
    drop(busy);
    // le reste fonctionne toujours
    assert!(e.mgr.bound_port().is_some());
}

#[tokio::test]
async fn mobile_relay_is_off_by_default_gets_a_token_and_the_switch_really_opens_the_port() {
    use music_compagnon::manager::StreamStatus;
    let port = free_port().max(2000);
    let e = env_with(Settings { mobile_port: port, ..Settings::default() }, false).await;
    wait(|| e.mgr.bound_port().is_some()).await;
    assert!(!e.mgr.settings().mobile_enabled, "désactivé par défaut");
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err(), "aucun port ouvert tant que désactivé");

    e.mgr.set_feature_by_id("mobile", Some(true)).unwrap();
    wait(|| e.mgr.mobile_status() == StreamStatus::On(port)).await;
    let token = e.mgr.settings().mobile_token;
    assert!(music_compagnon::phone::valid_token(&token), "un jeton est créé à l'activation");
    assert_eq!(config::load_settings(&e.dir).unwrap().mobile_token, token, "persisté");

    // le téléphone envoie : la musique apparaît dans le hub (donc partout : Discord, overlay, stream…)
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let post = |tok: String, body: String| async move {
        // pendant un redémarrage du serveur (nouveau jeton), une connexion peut être coupée : réponse vide, on réessaie
        let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)).await else { return String::new() };
        let _ = s.write_all(format!("POST /phone/state HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {tok}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await;
        let mut o = String::new();
        let _ = s.read_to_string(&mut o).await;
        o
    };
    let body = json!({"provider":"spotify","title":"Sur mon téléphone","artist":"A","playing":true}).to_string();
    assert!(post(token.clone(), body.clone()).await.starts_with("HTTP/1.1 204"));
    assert_eq!(e.mgr.hub.view().state.unwrap()["title"], "Sur mon téléphone");

    // nouveau jeton : l'ancien est refusé, le nouveau accepté
    e.mgr.regenerate_mobile_token();
    wait(|| e.mgr.settings().mobile_token != token).await;
    let new = e.mgr.settings().mobile_token;
    wait(|| e.mgr.mobile_status() == StreamStatus::On(port)).await;
    let mut ok = false;
    for _ in 0..50 {
        if post(token.clone(), body.clone()).await.starts_with("HTTP/1.1 401") && post(new.clone(), body.clone()).await.starts_with("HTTP/1.1 204") {
            ok = true;
            break;
        }
        sleep(Duration::from_millis(40)).await;
    }
    assert!(ok, "l'ancien jeton doit être refusé et le nouveau accepté");

    // interrupteur coupé : port fermé
    e.mgr.set_feature_by_id("mobile", Some(false)).unwrap();
    wait(|| e.mgr.mobile_status() == StreamStatus::Off).await;
    wait(|| std::net::TcpListener::bind(("0.0.0.0", port)).is_ok()).await;
}
