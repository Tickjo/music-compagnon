//! Téléphone → PC : l'application Android envoie ce qui joue sur le téléphone, et le PC l'affiche comme n'importe quelle source
//! (Discord, overlay, barre des tâches, stream…). Sens unique : le PC ne commande pas le téléphone.
//!
//! Sécurité : désactivé par défaut. Une fois activé, le port écoute sur le réseau local ; seules les requêtes venant d'une
//! adresse privée (réseau domestique) ET portant le jeton d'appairage sont acceptées. Le trafic reste en HTTP sur le réseau
//! local (comme l'impression ou le partage de fichiers) : à n'activer que sur un réseau de confiance.

use crate::config::Platform;
use crate::state::Hub;
use serde_json::{Value, json};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const DEFAULT_PORT: u16 = 47656;
const MAX_BODY: usize = 16 * 1024;
const MAX_HEAD: usize = 8 * 1024;
const MAX_CONNECTIONS: usize = 16;
/// Sans nouvelles du téléphone pendant ce délai : sa musique disparaît du PC (téléphone éteint, réseau perdu…).
const SILENCE: Duration = Duration::from_secs(30);

pub fn new_token() -> String {
    crate::config::random_token(16)
}

pub fn valid_token(t: &str) -> bool {
    t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Adresse du PC sur le réseau local (celle à saisir dans l'application du téléphone), si elle se devine.
pub fn lan_address() -> Option<Ipv4Addr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?; // aucune donnée envoyée : sert à choisir l'interface de sortie
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// Adresse de réseau local ? (privée, lien local ou boucle) : un accès venu d'Internet est refusé même si le port est ouvert.
pub fn private_peer(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return private_peer(IpAddr::V4(v4));
            }
            v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

fn text(v: &Value, k: &str, max: usize) -> Option<String> {
    let t = v.get(k)?.as_str()?.trim();
    (!t.is_empty()).then(|| t.chars().filter(|c| !c.is_control()).take(max).collect())
}

fn seconds(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 86_400.0)).unwrap_or(0.0)
}

/// Valide ce que le téléphone envoie. `Ok((plateforme, None))` = plus de musique ; refus avec la raison.
pub fn parse_state(body: &Value) -> Result<(Platform, Option<Value>), &'static str> {
    let provider = body.get("provider").and_then(Value::as_str).and_then(Platform::from_id).ok_or("plateforme inconnue")?;
    let Some(title) = text(body, "title", 200) else { return Ok((provider, None)) };
    let cover = text(body, "cover", 512).filter(|c| crate::cover::allowed(c));
    let duration = seconds(body, "duration");
    let mut position = seconds(body, "position");
    if duration > 0.0 {
        position = position.min(duration);
    }
    Ok((
        provider,
        Some(json!({
            "provider": provider.id(),
            "title": title,
            "artist": text(body, "artist", 200),
            "album": text(body, "album", 200),
            "cover": cover,
            "playing": body.get("playing").and_then(Value::as_bool).unwrap_or(false),
            "position": position,
            "duration": duration,
            "canVolume": false,
            "canSeek": false,
        })),
    ))
}

pub async fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(("0.0.0.0", port)).await
}

struct Shared {
    hub: Arc<Hub>,
    token: String,
    last: Mutex<Option<(Platform, Instant)>>,
}

pub async fn serve(hub: Arc<Hub>, listener: TcpListener, token: String) {
    serve_with_silence(hub, listener, token, SILENCE).await
}

async fn serve_with_silence(hub: Arc<Hub>, listener: TcpListener, token: String, silence: Duration) {
    let shared = Arc::new(Shared { hub, token, last: Mutex::new(None) });
    // Téléphone muet : on retire sa musique du PC.
    let w = shared.clone();
    let watchdog = tokio::spawn(async move {
        loop {
            tokio::time::sleep((silence / 4).max(Duration::from_millis(50))).await;
            let expired = {
                let mut g = w.last.lock().unwrap_or_else(|e| e.into_inner());
                match *g {
                    Some((p, at)) if at.elapsed() > silence => {
                        *g = None;
                        Some(p)
                    }
                    _ => None,
                }
            };
            if let Some(p) = expired {
                w.hub.from_phone(p, None);
            }
        }
    });
    let slots = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
    let result = async {
        loop {
            let Ok((sock, peer)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let Ok(permit) = slots.clone().try_acquire_owned() else { continue };
            let sh = shared.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let _ = tokio::time::timeout(Duration::from_secs(10), handle(sock, peer.ip(), &sh)).await;
            });
        }
    };
    struct Stop(tokio::task::JoinHandle<()>);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.abort(); // le serveur s'arrête (tâche abandonnée) : le chien de garde aussi, et la musique du téléphone est retirée
        }
    }
    let _stop = Stop(watchdog);
    let () = result.await;
}

async fn handle(mut sock: TcpStream, peer: IpAddr, sh: &Shared) -> std::io::Result<()> {
    if !private_peer(peer) {
        return respond(&mut sock, 403, "{\"error\":\"réseau non autorisé\"}").await;
    }
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    let head_end = loop {
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p;
        }
        let n = sock.read(&mut chunk).await?;
        if n == 0 || buf.len() + n > MAX_HEAD + MAX_BODY {
            return respond(&mut sock, 400, "{\"error\":\"requête invalide\"}").await;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > MAX_HEAD && !buf.windows(4).any(|w| w == b"\r\n\r\n") {
            return respond(&mut sock, 400, "{\"error\":\"requête invalide\"}").await;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or("").split('?').next().unwrap_or(""));
    let header = |name: &str| lines.clone().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()));
    let authorized = header("authorization").and_then(|v| v.strip_prefix("Bearer ").map(str::to_string)).is_some_and(|t| crate::config::safe_eq(&t, &sh.token));
    if !authorized {
        tokio::time::sleep(Duration::from_millis(300)).await; // freine les essais répétés
        return respond(&mut sock, 401, "{\"error\":\"jeton invalide\"}").await;
    }
    match (method, path) {
        ("GET", "/phone/ping") => respond(&mut sock, 200, &json!({ "ok": true, "app": "Music Compagnon" }).to_string()).await,
        ("POST", "/phone/state") => {
            let len: usize = header("content-length").and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
            if len > MAX_BODY {
                return respond(&mut sock, 413, "{\"error\":\"trop volumineux\"}").await;
            }
            let mut body = buf[head_end + 4..].to_vec();
            while body.len() < len {
                let n = sock.read(&mut chunk).await?;
                if n == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..n]);
                if body.len() > MAX_BODY {
                    return respond(&mut sock, 413, "{\"error\":\"trop volumineux\"}").await;
                }
            }
            body.truncate(len);
            let Ok(v) = serde_json::from_slice::<Value>(&body) else { return respond(&mut sock, 400, "{\"error\":\"JSON invalide\"}").await };
            match parse_state(&v) {
                Ok((p, st)) => {
                    *sh.last.lock().unwrap_or_else(|e| e.into_inner()) = st.is_some().then(|| (p, Instant::now()));
                    sh.hub.from_phone(p, st);
                    respond(&mut sock, 204, "").await
                }
                Err(e) => respond(&mut sock, 400, &json!({ "error": e }).to_string()).await,
            }
        }
        (_, "/phone/ping" | "/phone/state") => respond(&mut sock, 405, "{\"error\":\"méthode non autorisée\"}").await,
        _ => respond(&mut sock, 404, "{\"error\":\"introuvable\"}").await,
    }
}

async fn respond(sock: &mut TcpStream, code: u16, body: &str) -> std::io::Result<()> {
    let status = match code {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Payload Too Large",
    };
    let head = format!("HTTP/1.1 {code} {status}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(body.as_bytes()).await?;
    sock.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Flags;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    async fn start(silence: Duration) -> (u16, Arc<Hub>) {
        let hub = Arc::new(Hub::new());
        hub.set_flags(Flags::ALL_ON);
        hub.set_active(&[Platform::Deezer, Platform::Spotify], Platform::Spotify);
        let l = bind(0).await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(serve_with_silence(hub.clone(), l, TOKEN.into(), silence));
        (port, hub)
    }

    async fn req(port: u16, method: &str, path: &str, token: Option<&str>, body: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let auth = token.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
        s.write_all(format!("{method} {path} HTTP/1.1\r\nHost: x\r\n{auth}Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out).await;
        out
    }

    fn st(title: &str) -> String {
        json!({"provider":"spotify","title":title,"artist":"A","album":"Al","cover":"https://i.scdn.co/image/x","playing":true,"position":12.0,"duration":200.0}).to_string()
    }

    #[tokio::test]
    async fn authorised_phone_state_reaches_the_hub() {
        let (port, hub) = start(Duration::from_secs(30)).await;
        assert!(req(port, "GET", "/phone/ping", Some(TOKEN), "").await.starts_with("HTTP/1.1 200"));
        let r = req(port, "POST", "/phone/state", Some(TOKEN), &st("Depuis le téléphone")).await;
        assert!(r.starts_with("HTTP/1.1 204"), "{r}");
        let s = hub.view().state.unwrap();
        assert_eq!((s["title"].as_str(), s["artist"].as_str(), s["provider"].as_str(), s["playing"].as_bool()), (Some("Depuis le téléphone"), Some("A"), Some("spotify"), Some(true)));
        assert_eq!(s["cover"], "https://i.scdn.co/image/x");
        // titre vide : la musique disparaît
        let r = req(port, "POST", "/phone/state", Some(TOKEN), &json!({"provider":"spotify","title":""}).to_string()).await;
        assert!(r.starts_with("HTTP/1.1 204"));
        assert!(hub.view().state.is_none());
    }

    #[tokio::test]
    async fn wrong_or_missing_token_and_bad_requests_are_refused() {
        let (port, hub) = start(Duration::from_secs(30)).await;
        for t in [None, Some("mauvais"), Some("0123456789abcdef0123456789abcdee")] {
            assert!(req(port, "POST", "/phone/state", t, &st("Intrus")).await.starts_with("HTTP/1.1 401"), "{t:?}");
        }
        assert!(hub.view().state.is_none(), "rien d'accepté sans jeton");
        assert!(req(port, "GET", "/phone/ping", None, "").await.starts_with("HTTP/1.1 401"));
        assert!(req(port, "POST", "/phone/state", Some(TOKEN), "pas du json").await.starts_with("HTTP/1.1 400"));
        assert!(req(port, "POST", "/phone/state", Some(TOKEN), &json!({"provider":"inconnue","title":"x"}).to_string()).await.starts_with("HTTP/1.1 400"));
        assert!(req(port, "GET", "/phone/state", Some(TOKEN), "").await.starts_with("HTTP/1.1 405"));
        assert!(req(port, "GET", "/autre", Some(TOKEN), "").await.starts_with("HTTP/1.1 404"));
        let big = json!({"provider":"spotify","title":"x".repeat(20_000)}).to_string();
        assert!(req(port, "POST", "/phone/state", Some(TOKEN), &big).await.starts_with("HTTP/1.1 413"));
        assert!(hub.view().state.is_none());
    }

    #[tokio::test]
    async fn a_silent_phone_disappears_from_the_pc() {
        let (port, hub) = start(Duration::from_millis(400)).await;
        assert!(req(port, "POST", "/phone/state", Some(TOKEN), &st("Éphémère")).await.starts_with("HTTP/1.1 204"));
        assert!(hub.view().state.is_some());
        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(hub.view().state.is_none(), "plus de nouvelles : retiré");
    }

    #[tokio::test]
    async fn phone_does_not_replace_an_official_spotify_nor_a_disabled_platform() {
        let (port, hub) = start(Duration::from_secs(30)).await;
        hub.set_spotify_api(true, Some(Arc::new(|_, _| {})));
        let _ = req(port, "POST", "/phone/state", Some(TOKEN), &st("Téléphone")).await;
        assert!(hub.view().state.is_none(), "Spotify officiel fait foi");
        // plateforme désactivée dans l'application : ignorée
        let r = req(port, "POST", "/phone/state", Some(TOKEN), &json!({"provider":"youtube","title":"Vidéo","playing":true}).to_string()).await;
        assert!(r.starts_with("HTTP/1.1 204"));
        assert!(hub.view().state.is_none());
        // Deezer actif : accepté
        let _ = req(port, "POST", "/phone/state", Some(TOKEN), &json!({"provider":"deezer","title":"Morceau Deezer","playing":true}).to_string()).await;
        assert_eq!(hub.view().state.unwrap()["title"], "Morceau Deezer");
    }

    #[test]
    fn only_local_network_peers_are_accepted() {
        for ok in ["127.0.0.1", "192.168.1.20", "10.0.0.5", "172.16.3.4", "169.254.1.1", "::1", "fd12::1", "fe80::1", "::ffff:192.168.0.9"] {
            assert!(private_peer(ok.parse().unwrap()), "{ok}");
        }
        for no in ["8.8.8.8", "1.1.1.1", "172.32.0.1", "2001:4860:4860::8888", "::ffff:8.8.8.8"] {
            assert!(!private_peer(no.parse().unwrap()), "{no}");
        }
    }

    #[test]
    fn payload_written_by_the_android_app_is_accepted() {
        // Texte exact produit par android/.../CoreTest.kt (payloadMatchesWhatThePcExpects) : les deux côtés restent d'accord.
        let kotlin = r#"{"provider":"spotify","title":"Titre","artist":"Artiste","album":"Album","cover":"https://i.scdn.co/image/x","playing":true,"position":12.5,"duration":200.0}"#;
        let (p, st) = parse_state(&serde_json::from_str(kotlin).unwrap()).unwrap();
        let st = st.unwrap();
        assert_eq!((p, st["title"].as_str(), st["position"].as_f64(), st["cover"].as_str()), (Platform::Spotify, Some("Titre"), Some(12.5), Some("https://i.scdn.co/image/x")));
        let cleared = r#"{"provider":"deezer","title":""}"#;
        assert_eq!(parse_state(&serde_json::from_str(cleared).unwrap()).unwrap(), (Platform::Deezer, None));
    }

    #[test]
    fn state_validation_sanitises_everything() {
        let (p, s) = parse_state(&json!({"provider":"deezer","title":"  T\u{7} ","artist":"A","cover":"https://evil.example/x.png","position":9999.0,"duration":100.0,"playing":true})).unwrap();
        assert_eq!(p, Platform::Deezer);
        let s = s.unwrap();
        assert_eq!(s["title"], "T", "caractères de contrôle retirés");
        assert_eq!(s["cover"], Value::Null, "domaine de pochette non autorisé");
        assert_eq!(s["position"], 100.0, "borné à la durée");
        assert_eq!(s["canVolume"], false);
        let long = parse_state(&json!({"provider":"deezer","title":"é".repeat(500)})).unwrap().1.unwrap();
        assert_eq!(long["title"].as_str().unwrap().chars().count(), 200);
        assert!(parse_state(&json!({"title":"x"})).is_err());
        assert_eq!(parse_state(&json!({"provider":"spotify"})).unwrap().1, None);
        assert!(valid_token(&new_token()) && !valid_token("court"));
    }
}
