//! Overlay pour les streams : une petite page web locale (titre, pochette, paroles) à ajouter comme « Source navigateur » dans OBS.
//!
//! Sécurité : le serveur n'écoute que sur 127.0.0.1, ne répond qu'aux requêtes dont l'en-tête `Host` est local (contre le
//! « DNS rebinding »), n'envoie aucun en-tête CORS (un autre site ne peut donc pas lire la musique en cours) et ne sert que
//! deux adresses en lecture seule. Aucune commande n'est exposée ; l'apparence (réglée dans l'appli) est seulement lue par la page.

use crate::LockExt as _;
use crate::config::StreamStyle;
use crate::state::{Hub, View};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const DEFAULT_PORT: u16 = 47654;
const PAGE: &str = include_str!("stream_page.html");
const MAX_REQUEST: usize = 8 * 1024;
const MAX_CONNECTIONS: usize = 16;

/// Adresse de la source navigateur à copier dans OBS.
pub fn url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/")
}

/// Couleur d'accent de la pochette courante, calculée une fois par pochette (la page peut ainsi s'accorder à la pochette).
#[derive(Default)]
pub struct Accent {
    cache: Mutex<(Option<String>, Option<[u8; 3]>)>,
}

impl Accent {
    /// Accent de la pochette `url` s'il est connu ; lance son calcul sinon.
    fn get(self: &Arc<Self>, url: Option<&str>) -> Option<[u8; 3]> {
        let url = url?;
        {
            let mut g = self.cache.relock();
            if g.0.as_deref() == Some(url) {
                return g.1;
            }
            *g = (Some(url.to_string()), None);
        }
        let (me, u) = (self.clone(), url.to_string());
        tokio::spawn(async move {
            if let Ok(c) = crate::cover::fetch(&u).await {
                let a = crate::cover::accent(&c.rgba, c.width, c.height);
                let mut g = me.cache.relock();
                if g.0.as_deref() == Some(u.as_str()) {
                    g.1 = Some(a);
                }
            }
        });
        None
    }
}

/// Ce que la page affiche : tiré de la vue du hub (même source que tous les autres overlays).
pub fn snapshot(v: &View, accent: Option<[u8; 3]>) -> Value {
    let Some(n) = crate::gui::overlay::now_playing(v) else {
        return json!({ "active": false });
    };
    let cover = n.cover.as_deref().filter(|c| crate::cover::allowed(c));
    json!({
        "active": true,
        "title": n.title,
        "artist": n.artist,
        "album": n.album,
        "cover": cover,
        "playing": n.playing,
        "position": n.position,
        "duration": n.duration,
        "rate": n.rate,
        "lyric": n.lyric,
        "service": n.service,
        "accent": accent.filter(|_| cover.is_some()),
    })
}

pub async fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(("127.0.0.1", port)).await
}

/// Apparence courante de la page, partagée avec l'application (qui la met à jour à chaque changement de réglage).
pub type SharedStyle = Arc<Mutex<StreamStyle>>;

/// Ce que la page applique : réglages de l'appli (`color` en `#rrggbb` ou absent).
pub fn style_json(st: &StreamStyle) -> Value {
    json!({
        "cover": st.cover, "lyrics": st.lyrics, "bar": st.bar, "accent": st.accent,
        "color": (!st.color.is_empty()).then(|| format!("#{}", st.color)),
        "size": (f64::from(st.size) * 100.0).round() / 100.0, "bg": (f64::from(st.bg) * 100.0).round() / 100.0, "align": if st.align_right { "right" } else { "left" }, "always": st.always,
    })
}

pub async fn serve(hub: Arc<Hub>, listener: TcpListener, style: SharedStyle) {
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let accent = Arc::new(Accent::default());
    let slots = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok((sock, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let Ok(permit) = slots.clone().try_acquire_owned() else { continue }; // trop de connexions : on laisse tomber
        let (hub, accent, style) = (hub.clone(), accent.clone(), style.clone());
        tokio::spawn(async move {
            let _permit = permit;
            let _ = tokio::time::timeout(Duration::from_secs(10), handle(sock, port, &hub, &accent, &style)).await;
        });
    }
}

async fn handle(mut sock: TcpStream, port: u16, hub: &Hub, accent: &Arc<Accent>, style: &SharedStyle) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(512);
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = sock.read(&mut chunk).await?;
        if n == 0 || buf.len() + n > MAX_REQUEST {
            return respond(&mut sock, 400, "text/plain; charset=utf-8", "Requête invalide").await;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let reply = route(&String::from_utf8_lossy(&buf), port, hub, accent, &style.relock().clone());
    respond(&mut sock, reply.0, reply.1, &reply.2).await
}

/// Réponse (code, type, corps) à une requête HTTP lue.
fn route(request: &str, port: u16, hub: &Hub, accent: &Arc<Accent>, style: &StreamStyle) -> (u16, &'static str, String) {
    let mut lines = request.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let host = lines.find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("host")).map(|(_, v)| v.trim().to_string()));
    if !host_ok(host.as_deref(), port) {
        return (403, "text/plain; charset=utf-8", "Accès refusé".into());
    }
    if method != "GET" {
        return (405, "text/plain; charset=utf-8", "Méthode non autorisée".into());
    }
    match target.split(['?', '#']).next().unwrap_or("") {
        "/" | "/index.html" => (200, "text/html; charset=utf-8", PAGE.to_string()),
        "/api/now" => {
            let v = hub.view();
            let cover = crate::gui::overlay::now_playing(&v).and_then(|n| n.cover);
            let a = accent.get(cover.as_deref().filter(|c| crate::cover::allowed(c)));
            let mut body = snapshot(&v, a);
            body["style"] = style_json(style);
            (200, "application/json; charset=utf-8", body.to_string())
        }
        _ => (404, "text/plain; charset=utf-8", "Introuvable".into()),
    }
}

/// Seules les adresses locales avec LE bon port sont acceptées (un site qui pointerait son nom vers 127.0.0.1 est refusé).
fn host_ok(host: Option<&str>, port: u16) -> bool {
    let Some(h) = host else { return false };
    [format!("127.0.0.1:{port}"), format!("localhost:{port}"), format!("[::1]:{port}")].iter().any(|ok| h.eq_ignore_ascii_case(ok))
}

async fn respond(sock: &mut TcpStream, code: u16, ctype: &str, body: &str) -> std::io::Result<()> {
    let status = match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Method Not Allowed",
    };
    let head = format!(
        "HTTP/1.1 {code} {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src https: data:; connect-src 'self'\r\nConnection: close\r\n\r\n",
        body.len()
    );
    sock.write_all(head.as_bytes()).await?;
    sock.write_all(body.as_bytes()).await?;
    sock.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn get(port: u16, path: &str, host: &str, method: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes()).await.unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.unwrap();
        String::from_utf8_lossy(&out).into_owned()
    }

    async fn start() -> (u16, Arc<Hub>) {
        let hub = Arc::new(Hub::new());
        let l = bind(0).await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(serve(hub.clone(), l, Default::default()));
        (port, hub)
    }

    #[tokio::test]
    async fn serves_the_page_and_the_state() {
        let (port, hub) = start().await;
        let host = format!("127.0.0.1:{port}");
        let page = get(port, "/?cover=0", &host, "GET").await;
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(page.contains("text/html") && page.contains("/api/now"));
        assert!(!page.to_lowercase().contains("access-control-allow-origin"), "pas de CORS");
        assert!(page.contains("no-store") && page.contains("Content-Security-Policy"));

        let idle = get(port, "/api/now", &host, "GET").await;
        assert!(idle.contains("200") && idle.contains("\"active\":false") && idle.contains("\"style\""), "{idle}");

        hub.set_flags(crate::state::Flags::ALL_ON);
        hub.set_active(&[crate::config::Platform::Spotify], crate::config::Platform::Spotify);
        hub.from_extension(json!({"type":"state","state":{"provider":"spotify","title":"Titre","artist":"Artiste","cover":"https://i.scdn.co/image/x","playing":true,"position":5.0,"duration":100.0}}));
        let on = get(port, "/api/now", &host, "GET").await;
        let body: Value = serde_json::from_str(on.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!((body["active"].as_bool(), body["title"].as_str(), body["artist"].as_str(), body["service"].as_str()), (Some(true), Some("Titre"), Some("Artiste"), Some("Spotify")));
        assert_eq!(body["cover"], "https://i.scdn.co/image/x");
    }

    #[tokio::test]
    async fn refuses_foreign_hosts_methods_and_unknown_paths() {
        let (port, _hub) = start().await;
        let ok = format!("127.0.0.1:{port}");
        assert!(get(port, "/api/now", "evil.example", "GET").await.starts_with("HTTP/1.1 403"), "DNS rebinding");
        assert!(get(port, "/api/now", &format!("evil.example:{port}"), "GET").await.starts_with("HTTP/1.1 403"));
        assert!(get(port, "/api/now", "127.0.0.1:1", "GET").await.starts_with("HTTP/1.1 403"), "mauvais port");
        assert!(get(port, "/api/now", &format!("localhost:{port}"), "GET").await.starts_with("HTTP/1.1 200"));
        assert!(get(port, "/api/now", &ok, "POST").await.starts_with("HTTP/1.1 405"));
        assert!(get(port, "/secret", &ok, "GET").await.starts_with("HTTP/1.1 404"));
        assert!(get(port, "/../../etc/passwd", &ok, "GET").await.starts_with("HTTP/1.1 404"));
        // requête sans Host
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(b"GET /api/now HTTP/1.0\r\n\r\n").await.unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        assert!(out.starts_with("HTTP/1.1 403"), "{out}");
    }

    #[tokio::test]
    async fn oversized_or_slow_requests_do_not_hang_the_server() {
        let (port, _hub) = start().await;
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(&vec![b'a'; 20_000]).await.ok();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out).await;
        assert!(out.is_empty() || out.starts_with("HTTP/1.1 400"));
        // le serveur répond toujours
        assert!(get(port, "/api/now", &format!("127.0.0.1:{port}"), "GET").await.starts_with("HTTP/1.1 200"));
    }

    #[test]
    fn snapshot_hides_untrusted_cover_hosts_and_idle_state() {
        let mut v = View {
            flags: crate::state::Flags::ALL_ON,
            status: Default::default(),
            state: Some(json!({"title":"T","cover":"https://evil.example/x.png","playing":false})),
            state_age_ms: 0,
            lyrics: None,
            platform: crate::config::Platform::Deezer,
            active: vec![crate::config::Platform::Deezer],
            spotify_app: false,
            bridge_error: None,
        };
        let s = snapshot(&v, Some([1, 2, 3]));
        assert_eq!(s["cover"], Value::Null, "domaine non autorisé jamais transmis");
        assert_eq!(s["accent"], Value::Null, "pas de pochette : pas d'accent");
        v.state = None;
        assert_eq!(snapshot(&v, None), json!({"active": false}));
    }

    #[test]
    fn host_check() {
        assert!(host_ok(Some("127.0.0.1:47654"), 47654));
        assert!(host_ok(Some("LOCALHOST:47654"), 47654));
        assert!(!host_ok(Some("127.0.0.1"), 47654));
        assert!(!host_ok(Some("127.0.0.1:47654.evil.com"), 47654));
        assert!(!host_ok(None, 47654));
    }

    #[tokio::test]
    async fn the_page_style_comes_from_the_app_settings_and_is_sanitized() {
        let hub = Arc::new(Hub::new());
        let l = bind(0).await.unwrap();
        let port = l.local_addr().unwrap().port();
        let style: SharedStyle = Default::default();
        tokio::spawn(serve(hub.clone(), l, style.clone()));
        let host = format!("127.0.0.1:{port}");
        let body = |r: String| -> Value { serde_json::from_str(r.split("\r\n\r\n").nth(1).unwrap()).unwrap() };
        let j = body(get(port, "/api/now", &host, "GET").await);
        assert_eq!((j["style"]["cover"].as_bool(), j["style"]["size"].as_f64(), j["style"]["align"].as_str(), j["style"]["color"].is_null()), (Some(true), Some(1.0), Some("left"), true));
        *style.relock() = StreamStyle { cover: false, color: "#FF8800".into(), size: 99.0, bg: f32::NAN, align_right: true, always: true, ..StreamStyle::default() }.sanitized();
        let j = body(get(port, "/api/now", &host, "GET").await);
        assert_eq!((j["style"]["cover"].as_bool(), j["style"]["color"].as_str(), j["style"]["size"].as_f64(), j["style"]["align"].as_str(), j["style"]["always"].as_bool()), (Some(false), Some("#ff8800"), Some(4.0), Some("right"), Some(true)));
        assert_eq!(j["style"]["bg"].as_f64(), Some(0.55), "valeur invalide : défaut");
        let bad = StreamStyle { color: "zz\"><script>".into(), ..StreamStyle::default() }.sanitized();
        assert_eq!(bad.color, "", "une couleur qui n'est pas rrggbb est écartée (elle finit dans du CSS)");
    }
}
