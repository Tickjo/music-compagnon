//! Intégration multimédia (barre des tâches / SMTC) : chaque test démarre le vrai gestionnaire avec un faux récepteur
//! système, de vrais WebSocket et un faux Discord, pour vérifier l'activation, l'arrêt réel, l'indépendance vis-à-vis
//! des autres services et la persistance.

use music_compagnon::config::{self, BridgeConfig, Settings};
use music_compagnon::discord::ipc::{IpcConn, fake::*};
use music_compagnon::discord::presence::Connector;
use music_compagnon::manager::{Feature, Manager};
use music_compagnon::media::{Action, MediaStatus, Sink, SinkFactory};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";
type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Default, Clone)]
struct Rec {
    actions: Arc<Mutex<Vec<Action>>>,
    created: Arc<AtomicUsize>,
    dropped: Arc<AtomicUsize>,
}
struct RecSink(Rec);
impl Sink for RecSink {
    fn apply(&mut self, a: &Action) {
        self.0.actions.lock().unwrap().push(a.clone());
    }
}
impl Drop for RecSink {
    fn drop(&mut self) {
        self.0.dropped.fetch_add(1, Ordering::SeqCst);
    }
}
fn rec_factory(r: Rec) -> SinkFactory {
    Arc::new(move |_hub| {
        r.created.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(RecSink(r.clone())) as Box<dyn Sink>)
    })
}

struct Env {
    mgr: Arc<Manager>,
    rec: Rec,
    discord: Received,
    connects: Arc<AtomicUsize>,
    dir: std::path::PathBuf,
}

async fn env(settings: Settings) -> Env {
    let dir = std::env::temp_dir().join(format!("dc-med-{}", config::random_token(6)));
    let discord = Received::default();
    let connects = Arc::new(AtomicUsize::new(0));
    let connector: Connector = {
        let (d, c) = (discord.clone(), connects.clone());
        Arc::new(move || {
            let (d, c) = (d.clone(), c.clone());
            Box::pin(async move {
                c.fetch_add(1, Ordering::SeqCst);
                IpcConn::handshake(spawn_fake(d), "1").await
            })
        })
    };
    let mgr = Manager::with_connector(tokio::runtime::Handle::current(), dir.clone(), BridgeConfig { port: 0, token: TOKEN.into() }, settings, connector);
    let rec = Rec::default();
    mgr.set_media_factory(rec_factory(rec.clone()));
    mgr.set_window_handle(1); // sous Windows, le multimédia attend une fenêtre ; la fabrique factice l'ignore
    mgr.set_lyrics_fetcher(std::sync::Arc::new(|_| Box::pin(async { Vec::new() }))); // jamais de vrai réseau dans les tests
    mgr.start();
    wait(|| mgr.bound_port().is_some()).await;
    Env { mgr, rec, discord, connects, dir }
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

/// Attend que les connexions Discord du démarrage soient faites (le compteur ne bouge plus) avant de prendre la référence :
/// sinon une connexion encore en route est comptée comme une « reconnexion » et le test échoue au hasard.
async fn settled(n: &AtomicUsize) -> usize {
    wait(|| n.load(Ordering::SeqCst) > 0).await;
    loop {
        let before = n.load(Ordering::SeqCst);
        sleep(Duration::from_millis(300)).await;
        if n.load(Ordering::SeqCst) == before {
            return before;
        }
    }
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

async fn send_state(w: &mut Ws, title: &str, playing: bool, pos: f64) {
    let st = json!({"title": title, "artist": "Artiste", "album": "Album", "cover": "https://cdn-images.dzcdn.net/x.jpg", "playing": playing, "position": pos, "duration": 200.0});
    w.send(Message::text(json!({"type":"state","state":st}).to_string())).await.unwrap();
}

async fn next_json(w: &mut Ws) -> Value {
    loop {
        if let Message::Text(t) = timeout(Duration::from_secs(3), w.next()).await.expect("timeout").expect("fermé").unwrap() { return serde_json::from_str(&t).unwrap() }
    }
}

fn actions(e: &Env) -> Vec<Action> {
    e.rec.actions.lock().unwrap().clone()
}
fn on() -> Settings {
    Settings { taskbar_enabled: true, ..Settings::default() }
}

#[tokio::test(flavor = "multi_thread")]
async fn off_by_default_nothing_is_started() {
    let e = env(Settings::default()).await;
    sleep(Duration::from_millis(300)).await;
    assert_eq!(e.rec.created.load(Ordering::SeqCst), 0, "aucune session système créée quand c'est désactivé");
    assert_eq!(e.mgr.media_status(), MediaStatus::Off);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn publishes_title_artist_state_and_stop() {
    let e = env(on()).await;
    wait(|| e.mgr.media_status() == MediaStatus::Active).await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    send_state(&mut ext, "Titre A", true, 5.0).await;
    wait(|| actions(&e).len() >= 2).await;
    let a = actions(&e);
    assert!(matches!(&a[0], Action::Stop), "au démarrage : session vidée");
    assert!(a.iter().any(|x| matches!(x, Action::SetMetadata { title, artist, album, .. } if title == "Titre A" && artist == "Artiste" && album.as_deref() == Some("Album"))));
    assert!(a.contains(&Action::SetPlayback { playing: true, position: 5.0 }));

    send_state(&mut ext, "Titre A", false, 6.0).await; // pause
    wait(|| actions(&e).contains(&Action::SetPlayback { playing: false, position: 6.0 })).await;
    send_state(&mut ext, "Titre B", true, 0.0).await; // changement de morceau
    wait(|| actions(&e).iter().any(|x| matches!(x, Action::SetMetadata { title, .. } if title == "Titre B"))).await;

    let before = actions(&e).len();
    ext.close(None).await.ok(); // Brave se ferme : plus de lecteur
    wait(|| actions(&e).len() > before && *actions(&e).last().unwrap() == Action::Stop).await;
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn toggle_off_really_stops_and_cleans_without_touching_others() {
    let e = env(on()).await;
    wait(|| e.mgr.media_status() == MediaStatus::Active).await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    let mut modc = connect(port, "mod").await;
    send_state(&mut ext, "Titre A", true, 5.0).await;
    wait(|| e.discord.0.lock().unwrap().iter().any(|c| c["args"]["activity"]["details"] == "Titre A")).await;
    wait(|| actions(&e).iter().any(|x| matches!(x, Action::SetMetadata { .. }))).await;
    let connects = e.connects.load(Ordering::SeqCst);

    e.mgr.set_feature(Feature::Taskbar, false);
    wait(|| e.rec.dropped.load(Ordering::SeqCst) == 1).await;
    assert_eq!(*actions(&e).last().unwrap(), Action::Stop, "informations nettoyées à la désactivation");
    // le statut passe à « Off » juste après la libération de la session (pas dans la même milliseconde)
    wait(|| e.mgr.media_status() == MediaStatus::Off).await;
    let n = actions(&e).len();
    send_state(&mut ext, "Titre C", true, 1.0).await;
    // Discord et le mod continuent ; la session système ne reçoit plus rien
    wait(|| e.discord.0.lock().unwrap().iter().any(|c| c["args"]["activity"]["details"] == "Titre C")).await;
    let mut seen_c = false;
    for _ in 0..10 {
        let m = next_json(&mut modc).await;
        if m["state"]["title"] == "Titre C" {
            seen_c = true;
            break;
        }
    }
    assert!(seen_c, "Minecraft reçoit toujours la musique");
    assert_eq!(actions(&e).len(), n, "plus aucune publication vers le système");
    assert_eq!(e.connects.load(Ordering::SeqCst), connects, "Discord n'a pas été reconnecté");
    assert!(e.mgr.hub.status().extensions == 1 && e.mgr.hub.status().mods == 1, "extension et mod toujours connectés");

    // Réactivation : l'état courant est republié tout de suite
    e.mgr.set_feature(Feature::Taskbar, true);
    wait(|| e.rec.created.load(Ordering::SeqCst) == 2).await;
    wait(|| actions(&e).iter().any(|x| matches!(x, Action::SetMetadata { title, .. } if title == "Titre C"))).await;
    // et c'est sauvegardé
    assert!(config::load_settings(&e.dir).unwrap().taskbar_enabled);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn other_services_off_do_not_stop_media_and_master_stop_does() {
    let e = env(on()).await;
    wait(|| e.mgr.media_status() == MediaStatus::Active).await;
    e.mgr.set_feature(Feature::Discord, false);
    e.mgr.set_feature(Feature::Minecraft, false);
    sleep(Duration::from_millis(300)).await;
    assert_eq!(e.rec.dropped.load(Ordering::SeqCst), 0, "couper Discord/Minecraft ne coupe pas la barre des tâches");
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    send_state(&mut ext, "Titre A", true, 5.0).await;
    wait(|| actions(&e).iter().any(|x| matches!(x, Action::SetMetadata { .. }))).await;

    e.mgr.set_running(false);
    wait(|| e.rec.dropped.load(Ordering::SeqCst) == 1).await;
    e.mgr.set_running(true);
    wait(|| e.rec.created.load(Ordering::SeqCst) == 2).await;
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn failing_system_backend_is_reported_not_fatal() {
    let e = env(Settings::default()).await;
    e.mgr.set_media_factory(Arc::new(|_| Err("pas de session".to_string())));
    e.mgr.set_feature(Feature::Taskbar, true);
    wait(|| matches!(e.mgr.media_status(), MediaStatus::Failed(_))).await;
    // le reste de l'application fonctionne
    let mut ext = connect(e.mgr.bound_port().unwrap(), "extension").await;
    send_state(&mut ext, "Titre A", true, 5.0).await;
    wait(|| e.discord.0.lock().unwrap().iter().any(|c| c["args"]["activity"]["details"] == "Titre A")).await;
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn overlay_settings_persist_without_disturbing_services() {
    let e = env(Settings::default()).await;
    let port = e.mgr.bound_port().unwrap();
    let connects = settled(&e.connects).await;
    e.mgr.set_feature(Feature::Overlay, true);
    e.mgr.update_overlay(|s| {
        s.overlay.scale = 1.4;
        s.overlay.opacity = 0.05; // hors plage : ramené à 0,2
        s.overlay.position = config::OverlayPosition::Custom;
        s.overlay.pos_x = 0.25;
        s.overlay.show_cover = false;
        s.theme_color = config::ColorPreset::Pink;
    });
    let s = config::load_settings(&e.dir).unwrap();
    assert!(s.overlay_enabled && !s.overlay.show_cover);
    assert_eq!((s.overlay.scale, s.overlay.opacity, s.overlay.position, s.overlay.pos_x), (1.4, 0.2, config::OverlayPosition::Custom, 0.25));
    assert_eq!(s.theme_color, config::ColorPreset::Pink, "le thème se sauvegarde aussi sans toucher aux services");
    sleep(Duration::from_millis(200)).await;
    assert_eq!(e.mgr.bound_port(), Some(port), "le serveur local n'a pas bougé");
    assert_eq!(e.connects.load(Ordering::SeqCst), connects, "Discord n'a pas été reconnecté");
    assert_eq!(e.rec.created.load(Ordering::SeqCst), 0, "l'overlay n'active pas la session système");
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn spotify_state_reaches_the_system_and_switching_clears_it() {
    use music_compagnon::config::Platform;
    let e = env(Settings { taskbar_enabled: true, platform: Platform::Spotify, deezer_enabled: false, ..Settings::default() }).await;
    wait(|| e.mgr.media_status() == MediaStatus::Active).await;
    let port = e.mgr.bound_port().unwrap();
    let mut ext = connect(port, "extension").await;
    let sp = |title: &str, playing: bool, pos: f64| json!({"type":"state","state":{"provider":"spotify","title":title,"artist":"Artiste","album":"Album","cover":"https://i.scdn.co/image/abc","playing":playing,"position":pos,"duration":200.0}});
    // un état Deezer est refusé en mode Spotify
    send_state(&mut ext, "Intrus Deezer", true, 1.0).await;
    sleep(Duration::from_millis(300)).await;
    assert!(!actions(&e).iter().any(|x| matches!(x, Action::SetMetadata { .. })));
    // Spotify : titre, artiste, pochette, lecture, pause
    ext.send(Message::text(sp("Titre Spotify", true, 5.0).to_string())).await.unwrap();
    wait(|| actions(&e).iter().any(|x| matches!(x, Action::SetMetadata { title, artist, cover, .. } if title == "Titre Spotify" && artist == "Artiste" && cover.as_deref() == Some("https://i.scdn.co/image/abc")))).await;
    assert!(actions(&e).contains(&Action::SetPlayback { playing: true, position: 5.0 }));
    ext.send(Message::text(sp("Titre Spotify", false, 6.0).to_string())).await.unwrap();
    wait(|| actions(&e).contains(&Action::SetPlayback { playing: false, position: 6.0 })).await;
    // bascule vers Deezer : la barre des tâches est vidée, plus rien de Spotify ne reste
    let before = actions(&e).len();
    e.mgr.set_platform(Platform::Deezer);
    wait(|| actions(&e).len() > before && *actions(&e).last().unwrap() == Action::Stop).await;
    let _ = std::fs::remove_dir_all(&e.dir);
}
