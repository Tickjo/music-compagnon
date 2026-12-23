//! Faux serveur HTTP local pour les tests (jamais compilé dans le programme distribué).

use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub struct Route {
    method: &'static str,
    target: String,
    responses: Vec<(u16, String)>,
}

impl Route {
    pub fn get(target: &str, status: u16, body: &str) -> Route {
        Route { method: "GET", target: target.into(), responses: vec![(status, body.into())] }
    }
    pub fn post(target: &str, status: u16, body: &str) -> Route {
        Route { method: "POST", target: target.into(), responses: vec![(status, body.into())] }
    }
    pub fn put(target: &str, status: u16, body: &str) -> Route {
        Route { method: "PUT", target: target.into(), responses: vec![(status, body.into())] }
    }
    /// Réponses successives (la dernière se répète).
    pub fn sequence(target: &str, responses: Vec<(u16, String)>) -> Route {
        Route { method: "GET", target: target.into(), responses }
    }
}

#[derive(Default)]
struct Log {
    /// (méthode + cible, en-tête Authorization)
    requests: Vec<(String, String)>,
    bodies: Vec<String>,
}

pub struct Mock {
    pub base: String,
    log: Arc<Mutex<Log>>,
}

impl Mock {
    pub fn requests(&self) -> Vec<(String, String)> {
        self.log.lock().unwrap().requests.clone()
    }
    pub fn bodies(&self) -> Vec<String> {
        self.log.lock().unwrap().bodies.clone()
    }
}

pub async fn mock(routes: Vec<Route>) -> Mock {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let log = Arc::new(Mutex::new(Log::default()));
    let routes = Arc::new(Mutex::new(routes.into_iter().map(|r| (r, 0usize)).collect::<Vec<_>>()));
    let l2 = log.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else { return };
            let (log, routes) = (l2.clone(), routes.clone());
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let (head_end, body_len) = loop {
                    let n = s.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..p]).to_lowercase();
                        let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                        break (p + 4, len);
                    }
                };
                while buf.len() < head_end + body_len {
                    let n = s.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let body = String::from_utf8_lossy(&buf[head_end..]).to_string();
                let mut first = head.lines().next().unwrap_or("").split(' ');
                let (method, target) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("").to_string());
                let auth = head.lines().find_map(|l| l.strip_prefix("authorization: ").or_else(|| l.strip_prefix("Authorization: "))).unwrap_or("").to_string();
                {
                    let mut g = log.lock().unwrap();
                    g.requests.push((format!("{method} {target}"), auth.clone()));
                    g.bodies.push(body);
                }
                let (status, text) = {
                    let mut r = routes.lock().unwrap();
                    match r.iter_mut().find(|(r, _)| r.method == method && r.target == target) {
                        Some((r, i)) => {
                            let k = (*i).min(r.responses.len() - 1);
                            *i += 1;
                            r.responses[k].clone()
                        }
                        None => (404, "{}".to_string()),
                    }
                };
                let resp = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
                let _ = s.write_all(resp.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    Mock { base, log }
}
