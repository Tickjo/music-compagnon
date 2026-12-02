//! Client minimal du protocole IPC de Discord (tube nommé sous Windows, socket Unix ailleurs).
//! Trame : opcode u32 LE + longueur u32 LE + JSON UTF-8. Même échange que la bibliothèque `discord-rpc`
//! utilisée par l'ancien serveur Node : handshake {v:1, client_id} → READY, puis commandes SET_ACTIVITY.

use serde_json::{Value, json};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::timeout;

pub trait Transport: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Transport for T {}
pub type BoxTransport = Box<dyn Transport>;

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;
const MAX_FRAME: usize = 1 << 20;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub enum IpcError {
    /// La connexion est perdue : il faut se reconnecter.
    Io(String),
    /// Discord a répondu par une erreur : la connexion reste utilisable.
    Remote(String),
}

impl std::fmt::Display for IpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IpcError::Io(s) => write!(f, "connexion Discord perdue : {s}"),
            IpcError::Remote(s) => write!(f, "Discord a refusé la commande : {s}"),
        }
    }
}

fn io<E: std::fmt::Display>(e: E) -> IpcError {
    IpcError::Io(e.to_string())
}

pub struct IpcConn<S> {
    stream: S,
    nonce: u64,
}

impl<S: AsyncRead + AsyncWrite + Unpin> IpcConn<S> {
    async fn write_frame(&mut self, op: u32, payload: &Value) -> Result<(), IpcError> {
        let body = payload.to_string().into_bytes();
        let mut buf = Vec::with_capacity(8 + body.len());
        buf.extend_from_slice(&op.to_le_bytes());
        buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
        buf.extend_from_slice(&body);
        self.stream.write_all(&buf).await.map_err(io)?;
        self.stream.flush().await.map_err(io)
    }

    async fn read_frame(&mut self) -> Result<(u32, Value), IpcError> {
        let mut head = [0u8; 8];
        self.stream.read_exact(&mut head).await.map_err(io)?;
        let op = u32::from_le_bytes(head[0..4].try_into().unwrap());
        let len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
        if len > MAX_FRAME {
            return Err(IpcError::Io("trame trop grande".into()));
        }
        let mut body = vec![0u8; len];
        self.stream.read_exact(&mut body).await.map_err(io)?;
        let v = serde_json::from_slice(&body).unwrap_or(Value::Null);
        Ok((op, v))
    }

    /// Handshake : attend l'évènement READY.
    pub async fn handshake(stream: S, client_id: &str) -> Result<Self, IpcError> {
        let mut c = IpcConn { stream, nonce: 0 };
        c.write_frame(OP_HANDSHAKE, &json!({ "v": 1, "client_id": client_id })).await?;
        let wait = async {
            loop {
                let (op, v) = c.read_frame().await?;
                match op {
                    OP_CLOSE => {
                        let msg = v.get("message").and_then(Value::as_str).unwrap_or("fermé par Discord");
                        return Err(IpcError::Io(msg.to_string()));
                    }
                    OP_PING => c.write_frame(OP_PONG, &v).await?,
                    _ => match v.get("evt").and_then(Value::as_str) {
                        Some("READY") => return Ok(()),
                        Some("ERROR") => {
                            let msg = v.pointer("/data/message").and_then(Value::as_str).unwrap_or("erreur");
                            return Err(IpcError::Io(msg.to_string()));
                        }
                        _ => {}
                    },
                }
            }
        };
        match timeout(Duration::from_secs(10), wait).await {
            Ok(r) => r.map(|()| c),
            Err(_) => Err(IpcError::Io("délai dépassé (READY)".into())),
        }
    }

    async fn request(&mut self, cmd: &str, args: Value) -> Result<Value, IpcError> {
        self.nonce += 1;
        let nonce = format!("dc-{}", self.nonce);
        self.write_frame(OP_FRAME, &json!({ "cmd": cmd, "args": args, "nonce": nonce })).await?;
        let wait = async {
            loop {
                let (op, v) = self.read_frame().await?;
                match op {
                    OP_CLOSE => return Err(IpcError::Io("fermé par Discord".into())),
                    OP_PING => self.write_frame(OP_PONG, &v).await?,
                    _ if v.get("nonce").and_then(Value::as_str) == Some(nonce.as_str()) => {
                        if v.get("evt").and_then(Value::as_str) == Some("ERROR") {
                            let msg = v.pointer("/data/message").and_then(Value::as_str).unwrap_or("erreur");
                            return Err(IpcError::Remote(msg.to_string()));
                        }
                        return Ok(v);
                    }
                    _ => {} // autre évènement : ignoré
                }
            }
        };
        match timeout(REQUEST_TIMEOUT, wait).await {
            Ok(r) => r,
            Err(_) => Err(IpcError::Io("délai dépassé".into())),
        }
    }

    /// SET_ACTIVITY ; `None` efface le statut.
    pub async fn set_activity(&mut self, activity: Option<Value>) -> Result<(), IpcError> {
        let mut args = json!({ "pid": std::process::id() });
        if let Some(a) = activity {
            args["activity"] = a;
        }
        self.request("SET_ACTIVITY", args).await.map(|_| ())
    }
}

/// Ouvre la connexion IPC vers le Discord de bureau (essaie discord-ipc-0 … 9).
pub async fn connect(client_id: &str) -> Result<IpcConn<BoxTransport>, IpcError> {
    let mut last = IpcError::Io("Discord introuvable (est-il ouvert ?)".into());
    for i in 0..10 {
        let Some(stream) = open_pipe(i).await else { continue };
        match IpcConn::handshake(stream, client_id).await {
            Ok(c) => return Ok(c),
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[cfg(windows)]
async fn open_pipe(i: u32) -> Option<BoxTransport> {
    use tokio::net::windows::named_pipe::ClientOptions;
    let name = format!(r"\\?\pipe\discord-ipc-{i}");
    for _ in 0..3 {
        match ClientOptions::new().open(&name) {
            Ok(p) => return Some(Box::new(p)),
            Err(e) if e.raw_os_error() == Some(231) => tokio::time::sleep(Duration::from_millis(100)).await, // PIPE_BUSY
            Err(_) => return None,
        }
    }
    None
}

#[cfg(unix)]
async fn open_pipe(i: u32) -> Option<BoxTransport> {
    let mut dirs: Vec<String> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .filter_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .collect();
    dirs.push("/tmp".into());
    for d in dirs {
        let path = format!("{}/discord-ipc-{i}", d.trim_end_matches('/'));
        if let Ok(s) = tokio::net::UnixStream::connect(&path).await {
            return Some(Box::new(s));
        }
    }
    None
}

#[doc(hidden)]
pub mod fake {
    //! Faux Discord pour les tests : répond READY puis acquitte chaque commande et mémorise les activités reçues.
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::duplex;

    #[derive(Default, Clone)]
    pub struct Received(pub Arc<Mutex<Vec<Value>>>);

    pub fn spawn_fake(received: Received) -> BoxTransport {
        let (client, mut server) = duplex(64 * 1024);
        tokio::spawn(async move {
            async fn read(s: &mut tokio::io::DuplexStream) -> Option<(u32, Value)> {
                let mut h = [0u8; 8];
                s.read_exact(&mut h).await.ok()?;
                let len = u32::from_le_bytes(h[4..8].try_into().unwrap()) as usize;
                let mut b = vec![0u8; len];
                s.read_exact(&mut b).await.ok()?;
                Some((u32::from_le_bytes(h[0..4].try_into().unwrap()), serde_json::from_slice(&b).ok()?))
            }
            async fn write(s: &mut tokio::io::DuplexStream, op: u32, v: Value) {
                let b = v.to_string().into_bytes();
                let mut buf = op.to_le_bytes().to_vec();
                buf.extend_from_slice(&(b.len() as u32).to_le_bytes());
                buf.extend_from_slice(&b);
                let _ = s.write_all(&buf).await;
            }
            let Some((0, _)) = read(&mut server).await else { return };
            write(&mut server, 1, json!({"cmd":"DISPATCH","evt":"READY","data":{}})).await;
            while let Some((_, v)) = read(&mut server).await {
                received.0.lock().unwrap().push(v.clone());
                write(&mut server, 1, json!({"cmd":"SET_ACTIVITY","evt":null,"nonce":v["nonce"],"data":{}})).await;
            }
        });
        Box::new(client)
    }
}

#[cfg(test)]
mod tests {
    use super::fake::*;
    use super::*;

    #[tokio::test]
    async fn handshake_and_set_activity() {
        let rx = Received::default();
        let mut c = IpcConn::handshake(spawn_fake(rx.clone()), "123").await.unwrap();
        c.set_activity(Some(json!({"details":"x"}))).await.unwrap();
        c.set_activity(None).await.unwrap();
        let got = rx.0.lock().unwrap().clone();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0]["cmd"], "SET_ACTIVITY");
        assert_eq!(got[0]["args"]["activity"]["details"], "x");
        assert!(got[1]["args"].get("activity").is_none(), "effacer = pas d'activité");
    }
}
