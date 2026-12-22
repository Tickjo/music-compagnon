//! Spotify officiel : connexion PKCE, lecture et commandes contre un FAUX serveur Spotify local (jamais le vrai service).

use music_compagnon::config::Platform;
use music_compagnon::spotify_api::{Endpoints, Link, LinkStatus, REDIRECT_PORT, load_tokens};
use music_compagnon::state::{Flags, Hub};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const CID: &str = "0123456789abcdef0123456789abcdef";

#[derive(Default)]
struct Mock {
    /// « méthode chemin » de chaque requête reçue
    seen: Mutex<Vec<String>>,
    bodies: Mutex<Vec<String>>,
    /// code HTTP et corps à renvoyer aux commandes (PUT/POST)
    command_reply: Mutex<(u16, String)>,
    playing: Mutex<bool>,
    token_error: Mutex<bool>,
    /// type d'abonnement renvoyé par `/v1/me` (vide : champ absent, comme depuis 2026)
    product: Mutex<String>,
    /// réponse forcée pour la liste des playlists
    lists_reply: Mutex<Option<(u16, String)>>,
}

async fn start_mock() -> (Endpoints, Arc<Mock>) {
    let mock = Arc::new(Mock { command_reply: Mutex::new((204, String::new())), playing: Mutex::new(true), ..Default::default() });
    let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    let m = mock.clone();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let m = m.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let mut n = 0;
                loop {
                    let r = s.read(&mut buf[n..]).await.unwrap_or(0);
                    n += r;
                    let t = String::from_utf8_lossy(&buf[..n]).into_owned();
                    if r == 0 || t.split("\r\n\r\n").nth(1).is_some_and(|b| b.len() >= t.to_lowercase().split("content-length: ").nth(1).and_then(|x| x.split("\r\n").next()?.parse::<usize>().ok()).unwrap_or(0)) {
                        break;
                    }
                }
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let line = req.lines().next().unwrap_or("").to_string();
                let mut it = line.split(' ');
                let (method, path) = (it.next().unwrap_or("").to_string(), it.next().unwrap_or("").to_string());
                m.seen.lock().unwrap().push(format!("{method} {path}"));
                m.bodies.lock().unwrap().push(req.split("\r\n\r\n").nth(1).unwrap_or("").to_string());
                let (code, body) = if path == "/api/token" {
                    if *m.token_error.lock().unwrap() {
                        (400, json!({"error":"invalid_grant","error_description":"Refresh token revoked"}).to_string())
                    } else {
                        (200, json!({"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":3600}).to_string())
                    }
                } else if path == "/v1/me" {
                    let product = m.product.lock().unwrap().clone();
                    (200, if product.is_empty() { json!({"id":"moi"}) } else { json!({"id":"moi","product":product}) }.to_string())
                } else if path.starts_with("/v1/me/playlists") {
                    m.lists_reply.lock().unwrap().clone().unwrap_or((200, json!({"items":[
                        {"id":"PL1","name":"Ma playlist","items":{"total":2},"images":[{"url":"https://i.scdn.co/big"},{"url":"https://i.scdn.co/small"}]},
                        {"id":"PL2","name":"Ancien format","tracks":{"total":7},"images":[]},
                        {"id":"../evil","name":"Refusée","items":{"total":1}}]}).to_string()))
                } else if path == "/v1/me/player/queue" {
                    (200, json!({"currently_playing":{"type":"track","id":"4uLU6hMCjMI75M1A2tKUQC","name":"En cours"},"queue":[
                        {"type":"track","id":"7ouMYWpwJ422jRcDASZB7P","name":"Suivant","duration_ms":61000,"artists":[{"name":"C"}],"album":{"images":[]}},
                        {"type":"episode","id":"4uLU6hMCjMI75M1A2tKUQD","name":"Épisode"},
                        null]}).to_string())
                } else if path.starts_with("/v1/playlists/PL1/items") {
                    (200, json!({"items":[
                        {"item":{"type":"track","id":"4uLU6hMCjMI75M1A2tKUQC","name":"Un","duration_ms":201000,"artists":[{"name":"A"},{"name":"B"}],"album":{"images":[{"url":"https://i.scdn.co/c1"}]}}},
                        {"item":null},
                        {"item":{"type":"episode","id":"4uLU6hMCjMI75M1A2tKUQD","name":"Épisode"}},
                        {"track":{"type":"track","id":"7ouMYWpwJ422jRcDASZB7P","name":"Deux","duration_ms":100000,"artists":[{"name":"C"}],"album":{"images":[]}}}]}).to_string())
                } else if path.starts_with("/v1/me/player?") {
                    let playing = *m.playing.lock().unwrap();
                    (200, json!({"is_playing":playing,"progress_ms":30000,"device":{"volume_percent":55},"item":{"type":"track","name":"Titre officiel","duration_ms":180000,
                        "artists":[{"name":"Artiste"}],"album":{"name":"Album","images":[{"url":"https://i.scdn.co/image/abc","width":640}]}}}).to_string())
                } else {
                    m.command_reply.lock().unwrap().clone()
                };
                let head = format!("HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes()).await;
                let _ = s.write_all(body.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    (Endpoints { accounts: base.clone(), api: base }, mock)
}

fn tmpdir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("mc-spotify-{}", music_compagnon::config::random_token(6)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn hub_with_api(link: &Arc<Link>, hub: &Arc<Hub>) {
    hub.set_flags(Flags::ALL_ON);
    hub.set_active(&[Platform::Spotify], Platform::Spotify);
    let (l, rt) = (link.clone(), tokio::runtime::Handle::current());
    hub.set_spotify_api(true, Some(Arc::new(move |id, cmd| l.command(&rt, id, cmd))));
}

async fn wait(mut f: impl FnMut() -> bool) {
    for _ in 0..300 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("délai dépassé");
}

/// Joue le rôle du navigateur : appelle l'adresse de retour avec le bon `state` pris dans l'adresse de connexion.
async fn browser_returns(auth_url: String, code: &str, state_override: Option<&str>) {
    let query = auth_url.split_once('?').unwrap().1.to_string();
    let get = |k: &str| query.split('&').find_map(|kv| kv.strip_prefix(&format!("{k}="))).unwrap().to_string();
    let state = state_override.map(str::to_string).unwrap_or_else(|| get("state"));
    let code = code.to_string();
    tokio::spawn(async move {
        let mut s = TcpStream::connect(("127.0.0.1", REDIRECT_PORT)).await.unwrap();
        s.write_all(format!("GET /callback?code={code}&state={state} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes()).await.unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out).await;
    });
}

#[tokio::test]
async fn connect_play_command_and_disconnect_end_to_end() {
    let (ep, mock) = start_mock().await;
    let dir = tmpdir();
    let hub = Arc::new(Hub::new());
    let link = Link::new(hub.clone(), dir.clone(), ep);
    hub_with_api(&link, &hub);
    assert_eq!(link.status(), LinkStatus::Off);

    // -- 1. refus : mauvais « state » (réponse forgée) → aucun jeton
    let l2 = link.clone();
    let opener = |url: &str| {
        assert!(url.contains("code_challenge_method=S256") && url.contains(CID));
        tokio::spawn(browser_returns(url.to_string(), "CODE", Some("FORGE")));
        Ok(())
    };
    let err = l2.connect(CID, opener).await.unwrap_err();
    assert!(err.contains("état"), "{err}");
    assert!(load_tokens(&dir).is_none(), "rien d'enregistré après un échec");
    assert!(matches!(link.status(), LinkStatus::Failed(_)));
    assert!(hub.view().state.is_none());

    // -- 2. connexion réussie
    link.connect(CID, |url: &str| {
        tokio::spawn(browser_returns(url.to_string(), "CODE", None));
        Ok(())
    })
    .await
    .unwrap();
    let t = load_tokens(&dir).expect("jetons enregistrés");
    assert_eq!((t.access.as_str(), t.refresh.as_str()), ("ACCESS", "REFRESH"));
    let exchange_body = mock.bodies.lock().unwrap().iter().find(|b| b.contains("grant_type=authorization_code")).cloned().unwrap();
    assert!(exchange_body.contains("code=CODE") && exchange_body.contains("code_verifier=") && exchange_body.contains(&format!("client_id={CID}")), "{exchange_body}");
    assert!(!exchange_body.contains("client_secret"), "PKCE : aucun secret");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(dir.join("spotify-auth.json")).unwrap().permissions().mode() & 0o777, 0o600, "fichier privé");
    }

    // -- 3. la lecture arrive dans le hub, comme celle de n'importe quelle source
    wait(|| hub.view().state.is_some()).await;
    let v = hub.view();
    let s = v.state.unwrap();
    assert_eq!((s["title"].as_str(), s["artist"].as_str(), s["playing"].as_bool(), s["provider"].as_str()), (Some("Titre officiel"), Some("Artiste"), Some(true), Some("spotify")));
    assert_eq!(s["cover"], "https://i.scdn.co/image/abc");
    assert!(matches!(link.status(), LinkStatus::Linked(_)));

    // -- 4. les commandes (interface, Stream Deck, raccourcis, mod) passent par l'API
    hub.command_from_gui(json!({"action":"pause"})).unwrap();
    wait(|| mock.seen.lock().unwrap().iter().any(|r| r == "PUT /v1/me/player/pause")).await;
    hub.command_from_gui(json!({"action":"next"})).unwrap();
    wait(|| mock.seen.lock().unwrap().iter().any(|r| r == "POST /v1/me/player/next")).await;
    hub.command_from_gui(json!({"action":"volume","value":0.2})).unwrap();
    wait(|| mock.seen.lock().unwrap().iter().any(|r| r == "PUT /v1/me/player/volume?volume_percent=20")).await;
    // après une commande, la lecture est relue tout de suite (pas d'attente de 2 s)
    let polls = || mock.seen.lock().unwrap().iter().filter(|r| r.starts_with("GET /v1/me/player")).count();
    let before = polls();
    hub.command_from_gui(json!({"action":"play"})).unwrap();
    wait(|| polls() > before).await;

    // -- 5. refus de l'API (compte gratuit) : message clair rendu à l'interface
    *mock.command_reply.lock().unwrap() = (403, json!({"error":{"status":403,"reason":"PREMIUM_REQUIRED"}}).to_string());
    let id = hub.gui_request(json!({"action":"seek","seconds":10})).unwrap();
    wait(|| hub.gui_result(&id).is_some()).await;
    assert!(hub.gui_result(&id).unwrap().unwrap_err().contains("Premium"));

    // -- 6. les playlists restent propres à Deezer
    let id = hub.gui_request(json!({"action":"playPlaylist","playlistId":"123"}));
    assert!(id.is_err(), "playlist : routée vers Deezer, absent ici");

    // -- 7. déconnexion : jetons effacés, état retiré
    link.disconnect();
    assert!(load_tokens(&dir).is_none());
    assert_eq!(link.status(), LinkStatus::Off);
    assert!(hub.view().state.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn revoked_token_is_forgotten_and_reported() {
    let (ep, mock) = start_mock().await;
    let dir = tmpdir();
    let hub = Arc::new(Hub::new());
    let link = Link::new(hub.clone(), dir.clone(), ep);
    hub_with_api(&link, &hub);
    // un jeton déjà expiré, puis Spotify refuse le renouvellement (compte révoqué)
    music_compagnon::spotify_api::save_tokens(&dir, &music_compagnon::spotify_api::Tokens { access: "VIEUX".into(), refresh: "R".into(), expires_at: 1 }).unwrap();
    *mock.token_error.lock().unwrap() = true;
    link.start(CID);
    wait(|| matches!(link.status(), LinkStatus::Failed(_))).await;
    let LinkStatus::Failed(e) = link.status() else { unreachable!() };
    assert!(e.contains("reconnecte"), "{e}");
    assert!(load_tokens(&dir).is_none(), "jeton révoqué effacé");
    assert!(hub.view().state.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn official_mode_replaces_the_web_page_source_and_only_for_spotify() {
    let hub = Arc::new(Hub::new());
    hub.set_flags(Flags::ALL_ON);
    hub.set_active(&[Platform::Spotify, Platform::Deezer], Platform::Spotify);
    let web = |p: &str, t: &str| json!({"type":"state","state":{"provider":p,"title":t,"artist":"A","playing":true,"position":1.0,"duration":100.0}});
    hub.from_extension(web("spotify", "Page web"));
    assert_eq!(hub.view().state.unwrap()["title"], "Page web");

    hub.set_spotify_api(true, Some(Arc::new(|_, _| {})));
    assert!(hub.view().state.is_none(), "l'ancien état de la page est oublié");
    hub.from_extension(web("spotify", "Page web 2"));
    assert!(hub.view().state.is_none(), "la page web de Spotify est ignorée en mode officiel");
    hub.from_spotify_api(Some(json!({"title":"API","artist":"A","playing":true,"position":1.0,"duration":100.0})));
    assert_eq!(hub.view().state.unwrap()["title"], "API");
    // Deezer (page web) n'est pas touché
    hub.from_extension(web("deezer", "Deezer web"));
    assert!(hub.view().state.is_some());

    // désactivé : retour à la page web, et l'API n'écrit plus rien
    hub.set_spotify_api(false, None);
    hub.from_spotify_api(Some(json!({"title":"API fantôme","playing":true})));
    assert_ne!(hub.view().state.and_then(|s| s["title"].as_str().map(String::from)).as_deref(), Some("API fantôme"));
    hub.from_extension(web("spotify", "Page web 3"));
    assert!(hub.view().state.is_some());
}

#[tokio::test]
async fn api_state_is_ignored_when_spotify_platform_is_disabled_or_services_stopped() {
    let hub = Arc::new(Hub::new());
    hub.set_flags(Flags::ALL_ON);
    hub.set_active(&[Platform::Deezer], Platform::Deezer);
    hub.set_spotify_api(true, Some(Arc::new(|_, _| {})));
    hub.from_spotify_api(Some(json!({"title":"X","playing":true})));
    assert!(hub.view().state.is_none(), "plateforme Spotify désactivée : jamais affichée");
    hub.set_active(&[Platform::Spotify], Platform::Spotify);
    hub.set_flags(Flags::OFF);
    hub.from_spotify_api(Some(json!({"title":"X","playing":true})));
    assert!(hub.view().state.is_none(), "services arrêtés : rien");
    let _: Value = Value::Null;
}


fn saved_link(ep: Endpoints, hub: &Arc<Hub>) -> (Arc<Link>, std::path::PathBuf) {
    let dir = tmpdir();
    music_compagnon::spotify_api::save_tokens(&dir, &music_compagnon::spotify_api::Tokens { access: "ACCESS".into(), refresh: "R".into(), expires_at: u64::MAX / 2 }).unwrap();
    let link = Link::new(hub.clone(), dir.clone(), ep);
    hub_with_api(&link, hub);
    link.start(CID);
    (link, dir)
}

#[tokio::test]
async fn playlists_tracks_and_playback_of_a_premium_account() {
    let (ep, mock) = start_mock().await;
    *mock.product.lock().unwrap() = "premium".into();
    let hub = Arc::new(Hub::new());
    let (link, dir) = saved_link(ep, &hub);
    let rt = tokio::runtime::Handle::current();

    // abonnement lu dès la connexion
    wait(|| link.premium() == Some(true)).await;

    // liste des playlists : les deux formats de nombre de titres, l'identifiant dangereux est écarté, la plus petite image est gardée
    link.load_playlists(&rt, false);
    wait(|| link.playlists().is_some()).await;
    let lists = link.playlists().unwrap().unwrap();
    assert_eq!(lists.iter().map(|p| (p.id.as_str(), p.tracks)).collect::<Vec<_>>(), [("PL1", 2), ("PL2", 7)]);
    assert_eq!(lists[0].image.as_deref(), Some("https://i.scdn.co/small"));
    assert_eq!(lists[1].image, None);
    // déjà chargée : pas de nouvelle requête
    let asked = || mock.seen.lock().unwrap().iter().filter(|r| r.starts_with("GET /v1/me/playlists")).count();
    let n = asked();
    link.load_playlists(&rt, false);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(asked(), n);

    // titres : épisodes et titres retirés écartés, artistes réunis, les deux formats d'élément acceptés
    link.load_tracks(&rt, "PL1", false);
    wait(|| matches!(link.tracks("PL1"), Some(music_compagnon::spotify_api::TrackList::Ready(_)))).await;
    let Some(music_compagnon::spotify_api::TrackList::Ready(tr)) = link.tracks("PL1") else { unreachable!() };
    assert_eq!(tr.iter().map(|t| (t.title.as_str(), t.artist.as_str(), t.duration)).collect::<Vec<_>>(), [("Un", "A, B", 201.0), ("Deux", "C", 100.0)]);
    // un identifiant qui n'est pas sûr n'envoie aucune requête
    link.load_tracks(&rt, "../x", false);
    assert!(link.tracks("../x").is_none());
    assert!(!mock.seen.lock().unwrap().iter().any(|r| r.contains("..")));

    // file d'attente : les titres à venir (les épisodes sont écartés), redemandée seulement après quelques secondes
    link.load_queue(&rt, false);
    wait(|| matches!(link.queue(), Some(music_compagnon::spotify_api::TrackList::Ready(_)))).await;
    let Some(music_compagnon::spotify_api::TrackList::Ready(q)) = link.queue() else { unreachable!() };
    assert_eq!(q.iter().map(|t| (t.title.as_str(), t.artist.as_str(), t.duration)).collect::<Vec<_>>(), [("Suivant", "C", 61.0)]);
    let queue_asks = || mock.seen.lock().unwrap().iter().filter(|r| r.starts_with("GET /v1/me/player/queue")).count();
    let n = queue_asks();
    link.load_queue(&rt, false);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(queue_asks(), n);
    link.load_queue(&rt, true);
    wait(|| queue_asks() == n + 1).await;

    // lecture à partir d'un titre : aléatoire coupé, puis la playlist comme contexte
    link.play_playlist(&rt, "PL1", Some("7ouMYWpwJ422jRcDASZB7P"), false);
    wait(|| mock.seen.lock().unwrap().iter().any(|r| r == "PUT /v1/me/player/play")).await;
    {
        let seen = mock.seen.lock().unwrap();
        let shuffle = seen.iter().position(|r| r == "PUT /v1/me/player/shuffle?state=false").expect("aléatoire coupé");
        assert!(shuffle < seen.iter().position(|r| r == "PUT /v1/me/player/play").unwrap(), "l'état aléatoire est fixé avant de lancer");
        let bodies = mock.bodies.lock().unwrap();
        let play = bodies.iter().find(|b| b.contains("context_uri")).unwrap();
        assert!(play.contains("spotify:playlist:PL1") && play.contains("spotify:track:7ouMYWpwJ422jRcDASZB7P"), "{play}");
    }
    // « Aléatoire » : sans titre de départ
    link.play_playlist(&rt, "PL1", None, true);
    wait(|| mock.seen.lock().unwrap().iter().any(|r| r == "PUT /v1/me/player/shuffle?state=true")).await;
    wait(|| mock.bodies.lock().unwrap().iter().filter(|b| b.contains("context_uri")).count() == 2).await;
    assert!(!mock.bodies.lock().unwrap().last().unwrap().contains("offset"));
    // entrées invalides : rien d'envoyé, erreur affichée
    let before = mock.seen.lock().unwrap().len();
    link.play_playlist(&rt, "../x", None, false);
    link.play_playlist(&rt, "PL1", Some("pas-un-id"), false);
    assert!(link.play_error().is_some());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!mock.seen.lock().unwrap().iter().skip(before).any(|r| r.contains("context") || r.contains("shuffle")));
    assert_eq!(link.play_error().as_deref(), Some("Playlist ou titre invalide"));

    link.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_free_account_and_missing_permissions_are_reported() {
    let (ep, mock) = start_mock().await;
    let hub = Arc::new(Hub::new());
    let (link, dir) = saved_link(ep, &hub);
    let rt = tokio::runtime::Handle::current();
    // Spotify ne dit plus le type d'abonnement : inconnu, l'onglet reste proposé
    wait(|| hub.view().state.is_some()).await;
    assert_eq!(link.premium(), None);

    // ancien jeton sans l'autorisation de lire les playlists
    *mock.lists_reply.lock().unwrap() = Some((403, json!({"error":{"status":403,"message":"Insufficient client scope"}}).to_string()));
    link.load_playlists(&rt, false);
    wait(|| link.playlists().is_some()).await;
    assert!(link.playlists().unwrap().unwrap_err().contains("reconnecte"));
    // « Actualiser » réessaie (après reconnexion, par exemple)
    *mock.lists_reply.lock().unwrap() = None;
    link.load_playlists(&rt, true);
    wait(|| matches!(link.playlists(), Some(Ok(_)))).await;

    // lancer une lecture avec un compte gratuit : Spotify refuse, le compte est noté comme non Premium
    *mock.command_reply.lock().unwrap() = (403, json!({"error":{"status":403,"reason":"PREMIUM_REQUIRED"}}).to_string());
    link.play_playlist(&rt, "PL1", None, false);
    wait(|| link.premium() == Some(false)).await;
    assert!(link.play_error().unwrap().contains("Premium"));

    link.stop();
    let _ = std::fs::remove_dir_all(&dir);
}
