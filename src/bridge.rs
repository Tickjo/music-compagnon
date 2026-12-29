//! Serveur WebSocket local : remplace `bridge/server.js` (Node) avec LE MÊME protocole, pour que l'extension
//! Brave et le mod Minecraft fonctionnent sans changement.
//!
//! Sécurité (identique à l'ancien bridge) : 127.0.0.1 uniquement, en-tête Origin refusé s'il n'est pas celui d'une
//! extension, jeton dans le premier message (temps constant, jamais journalisé), 4 Mo max, timeout du hello.

use crate::config::safe_eq;
use crate::state::{Hub, Out, Role};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::{interval, timeout};
use tokio_tungstenite::tungstenite::{
    Message,
    handshake::server::{ErrorResponse, Request, Response},
    protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode},
};

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const PING_EVERY: Duration = Duration::from_secs(20);
/// Sans aucune trame (même pas de pong) pendant ce délai, la connexion est considérée morte.
const IDLE_LIMIT: Duration = Duration::from_secs(70);
const MAX_PAYLOAD: usize = 4 * 1024 * 1024;

/// Le mod Java n'envoie pas d'Origin ; l'extension envoie `chrome-extension://…` ; un site web est refusé.
fn origin_allowed(origin: Option<&str>) -> bool {
    origin.is_none_or(|o| o.starts_with("chrome-extension://"))
}

pub async fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(("127.0.0.1", port)).await
}

pub async fn serve(hub: Arc<Hub>, listener: TcpListener, token: String) {
    let token = Arc::new(token);
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let (hub, token) = (hub.clone(), token.clone());
                tokio::spawn(async move { handle(hub, stream, token).await });
            }
            Err(e) => {
                tracing::warn!("accept: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

async fn handle(hub: Arc<Hub>, stream: TcpStream, token: Arc<String>) {
    let callback = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        let origin = req.headers().get("origin").and_then(|v| v.to_str().ok());
        if origin_allowed(origin) {
            Ok(resp)
        } else {
            tracing::warn!("connexion refusée (origine non autorisée)");
            let mut r = ErrorResponse::new(Some("forbidden origin".into()));
            *r.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::FORBIDDEN;
            Err(r)
        }
    };
    let cfg = WebSocketConfig::default().max_message_size(Some(MAX_PAYLOAD)).max_frame_size(Some(MAX_PAYLOAD));
    let Ok(ws) = tokio_tungstenite::accept_hdr_async_with_config(stream, callback, Some(cfg)).await else {
        return;
    };
    let (mut sink, mut source) = ws.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Out>();

    // Tâche d'écriture : messages sortants + pings périodiques.
    let writer = tokio::spawn(async move {
        let mut ping = interval(PING_EVERY);
        ping.tick().await;
        loop {
            tokio::select! {
                m = out_rx.recv() => match m {
                    Some(Out::Text(t)) => { if sink.send(Message::text(t)).await.is_err() { break; } }
                    Some(Out::Close(code, reason)) => {
                        let _ = sink.send(Message::Close(Some(CloseFrame { code: CloseCode::from(code), reason: reason.into() }))).await;
                        break;
                    }
                    None => break,
                },
                _ = ping.tick() => { if sink.send(Message::Ping(Vec::new().into())).await.is_err() { break; } }
            }
        }
        let _ = sink.close().await;
    });

    let mut role: Option<(Role, u64)> = None;
    let mut control = false;
    loop {
        let wait = if role.is_none() { HELLO_TIMEOUT } else { IDLE_LIMIT };
        let msg = match timeout(wait, source.next()).await {
            Err(_) => {
                if role.is_none() {
                    let _ = out_tx.send(Out::Close(4401, "hello timeout"));
                }
                break;
            }
            Ok(None) | Ok(Some(Err(_))) => break,
            Ok(Some(Ok(m))) => m,
        };
        let text = match msg {
            Message::Text(t) => t.to_string(),
            Message::Binary(b) => match String::from_utf8(b.to_vec()) {
                Ok(s) => s,
                Err(_) => continue,
            },
            Message::Close(_) => break,
            _ => continue,
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else { continue };
        if !value.is_object() {
            continue;
        }
        match role {
            None => {
                let ok_role = match value.get("role").and_then(Value::as_str) {
                    Some("mod") => Some(Role::Mod),
                    Some("extension") => Some(Role::Extension),
                    Some("streamdeck") => Some(Role::StreamDeck),
                    _ => None,
                };
                let ok_token = value.get("token").and_then(Value::as_str).is_some_and(|t| safe_eq(t, &token));
                let is_hello = value.get("type").and_then(Value::as_str) == Some("hello");
                // Touche PhoneBox (`--do`) : une action, une réponse, puis on ferme. Rien n'est enregistré.
                if is_hello && ok_token && value.get("role").and_then(Value::as_str) == Some("control") {
                    control = true;
                    continue;
                }
                if control && value.get("type").and_then(Value::as_str) == Some("action") {
                    let res = hub.run_action(value.get("id").and_then(Value::as_str).unwrap_or(""));
                    let m = match res {
                        Ok(()) => serde_json::json!({ "type": "result", "ok": true }),
                        Err(e) => serde_json::json!({ "type": "result", "ok": false, "error": e }),
                    };
                    let _ = out_tx.send(Out::Text(m.to_string()));
                    break;
                }
                match (is_hello && ok_token, ok_role) {
                    (true, Some(r)) => {
                        let Some(id) = hub.register(r, out_tx.clone()) else {
                            // Fonctionnalité désactivée dans l'interface : on refuse proprement (4503).
                            let _ = out_tx.send(Out::Close(4503, "disabled"));
                            break;
                        };
                        role = Some((r, id));
                        match r {
                            Role::Extension => hub.note_extension_version(id, value.get("version").and_then(Value::as_str)),
                            Role::StreamDeck => hub.note_deck_version(id, value.get("version").and_then(Value::as_str)),
                            Role::Mod => {}
                        }
                        tracing::info!("{} connecté", role_name(r));
                    }
                    _ => {
                        tracing::warn!("connexion refusée (hello invalide)");
                        let _ = out_tx.send(Out::Close(4403, "unauthorized"));
                        break;
                    }
                }
            }
            Some((Role::Extension, _)) => hub.from_extension(value),
            Some((Role::Mod, id)) => hub.from_mod(id, value),
            Some((Role::StreamDeck, id)) => hub.from_deck(id, value),
        }
    }
    if let Some((r, id)) = role {
        hub.unregister(r, id);
        tracing::info!("{} déconnecté", role_name(r));
    }
    drop(out_tx);
    // Laisse le temps d'envoyer une éventuelle trame de fermeture.
    let _ = timeout(Duration::from_secs(1), writer).await;
}

fn role_name(r: Role) -> &'static str {
    match r {
        Role::Mod => "mod",
        Role::Extension => "extension",
        Role::StreamDeck => "streamdeck",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_rules() {
        assert!(origin_allowed(None));
        assert!(origin_allowed(Some("chrome-extension://abcdef")));
        assert!(!origin_allowed(Some("https://evil.example")));
        assert!(!origin_allowed(Some("http://localhost:8080")));
    }
}
