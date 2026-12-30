//! La voie par laquelle l'interface du téléphone (PhoneBox) commande l'application, sans raccourci PhoneBox : une requête
//! HTTP sur le réseau local, `POST /do` avec « jeton\naction ». Le jeton change à chaque démarrage et n'est écrit que
//! dans la page envoyée à PhoneBox. Rien d'autre n'est servi, et seules les actions du téléphone sont acceptées.
//!
//! L'application Android de PhoneBox affiche la page dans un WebView, qui laisse une page appeler une adresse du réseau
//! local ; un navigateur d'ordinateur le refuse (« Local Network Access »).

use crate::manager::Manager;
use std::net::SocketAddr;
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const PORT: u16 = 47656;
/// Une commande tient en quelques dizaines d'octets ; les en-têtes d'un navigateur en quelques centaines.
const MAX_REQUEST: usize = 4096;

/// L'adresse de ce PC sur le réseau local : celle de la carte qui mène à Internet (rien n'est envoyé).
pub fn lan_address() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then(|| ip.to_string())
}

/// Écoute jusqu'à ce que la tâche soit arrêtée. `Err` : le port est pris.
pub async fn serve(mgr: Weak<Manager>, listener: TcpListener, token: String) {
    let slots = Arc::new(tokio::sync::Semaphore::new(16));
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        };
        let (Some(mgr), Ok(slot)) = (mgr.upgrade(), slots.clone().try_acquire_owned()) else { continue };
        let token = token.clone();
        tokio::spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(5), answer(mgr, stream, peer, &token)).await;
            drop(slot);
        });
    }
}

/// Seuls les appareils du réseau local (ou ce PC) sont écoutés.
fn local(peer: SocketAddr) -> bool {
    match peer.ip().to_canonical() {
        std::net::IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        std::net::IpAddr::V6(ip) => ip.is_loopback(),
    }
}

async fn answer(mgr: Arc<Manager>, mut stream: TcpStream, peer: SocketAddr, token: &str) {
    if !local(peer) {
        return;
    }
    let mut req = Vec::new();
    let mut buf = [0u8; 1024];
    let body = loop {
        let Ok(n) = stream.read(&mut buf).await else { return };
        if n == 0 || req.len() + n > MAX_REQUEST {
            return;
        }
        req.extend_from_slice(&buf[..n]);
        let Some(end) = req.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
        let head = String::from_utf8_lossy(&req[..end]).to_ascii_lowercase();
        let length = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
        if length > MAX_REQUEST {
            return;
        }
        if req.len() >= end + 4 + length {
            if !head.starts_with("post /do ") {
                return reply(&mut stream, "404 Not Found", "").await;
            }
            break String::from_utf8_lossy(&req[end + 4..end + 4 + length]).into_owned();
        }
    };
    let Some((_, action)) = body.split_once('\n').filter(|(t, _)| crate::config::safe_eq(t, token)) else {
        return reply(&mut stream, "403 Forbidden", "").await;
    };
    match crate::phonebox::perform(&mgr, action.trim()) {
        Ok(()) => reply(&mut stream, "200 OK", "").await,
        Err(e) => reply(&mut stream, "400 Bad Request", &crate::i18n::tr(&e)).await,
    }
}

async fn reply(stream: &mut TcpStream, status: &str, body: &str) {
    // la page du téléphone n'a pas d'origine (cadre isolé) : sans cet en-tête elle ne lirait pas la réponse
    let head = format!(
        "HTTP/1.1 {status}\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: text/plain; charset=utf-8\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(format!("{head}{body}").as_bytes()).await;
    let _ = stream.shutdown().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn send(at: SocketAddr, body: &str) -> String {
        let mut s = TcpStream::connect(at).await.unwrap();
        s.write_all(format!("POST /do HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        out
    }

    #[tokio::test]
    async fn the_phone_commands_the_app_without_any_phonebox_shortcut() {
        let dir = std::env::temp_dir().join(format!("pb-link-{}", crate::config::random_token(6)));
        let mgr = Manager::new(tokio::runtime::Handle::current(), dir, crate::config::BridgeConfig { port: 0, token: "t".into() }, Default::default());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(serve(Arc::downgrade(&mgr), listener, "secret".into()));
        let before = mgr.settings().discord_enabled;
        for bad in ["feature_discord", "wrong\nfeature_discord", "\nfeature_discord"] {
            assert!(send(at, bad).await.starts_with("HTTP/1.1 403"), "{bad}");
        }
        assert_eq!(mgr.settings().discord_enabled, before);
        assert!(send(at, "secret\nfeature_discord").await.starts_with("HTTP/1.1 200"));
        assert_ne!(mgr.settings().discord_enabled, before);
        assert!(send(at, "secret\nnimporte").await.starts_with("HTTP/1.1 400"));
    }

    #[test]
    fn only_the_local_network_is_answered() {
        for (ip, ok) in [("192.168.1.20", true), ("10.0.0.4", true), ("127.0.0.1", true), ("8.8.8.8", false), ("::ffff:192.168.1.2", true)] {
            assert_eq!(local(SocketAddr::new(ip.parse().unwrap(), 1)), ok, "{ip}");
        }
    }
}
