//! PhoneBox (<https://github.com/ersinkoc/phonebox>) : un vieux téléphone Android en écran posé sur le bureau.
//!
//! PhoneBox sait déjà lire la musique de Windows (SMTC, voir `media.rs`) et afficher des paroles. L'intégration se
//! limite donc à ajouter **une page** dans ses réglages, par son API locale : on relit les réglages, on ajoute la page,
//! on les renvoie avec leur numéro de version. Les autres pages ne sont pas modifiées, et PhoneBox conserve lui-même
//! les clés et mots de passe qu'il n'envoie pas.

use serde_json::{Value, json};

/// Port par défaut de l'agent PhoneBox sur ce PC.
pub const DEFAULT_URL: &str = "http://127.0.0.1:8765";
pub const DOWNLOAD_URL: &str = "https://github.com/ersinkoc/phonebox#windows-installer";
const PAGE_ID: &str = "music-compagnon";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Added,
    AlreadyThere,
    /// Rien ne répond : PhoneBox n'est pas installé ou pas lancé.
    NotRunning,
    /// Autre programme sur ce port, ou réponse inattendue : rien n'a été écrit.
    Failed(String),
}

/// Ajoute la page aux réglages. `Ok(false)` : elle y est déjà (on ne touche pas à ce que l'utilisateur en a fait).
pub fn add_page(settings: &mut Value) -> Result<bool, String> {
    let pages = settings.get_mut("pages").and_then(Value::as_array_mut).filter(|p| !p.is_empty()).ok_or("réglages sans pages")?;
    if pages.iter().any(|p| p.get("id").and_then(Value::as_str) == Some(PAGE_ID)) {
        return Ok(false);
    }
    pages.push(json!({
        "id": PAGE_ID, "title": "Music Compagnon", "icon": "🎵", "enabled": true,
        "widgets": [
            { "id": "mc-media", "type": "media", "x": 0, "y": 0, "w": 7, "h": 6, "options": { "source": "pc" } },
            { "id": "mc-lyrics", "type": "lyrics", "x": 7, "y": 0, "w": 5, "h": 6, "options": { "lookup": true } },
        ],
    }));
    Ok(true)
}

/// Ajoute la page chez l'agent à l'adresse `base`. Réessaie une fois si les réglages ont changé entre-temps.
pub async fn connect(base: &str) -> Outcome {
    let client = match reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(std::time::Duration::from_secs(8)).build() {
        Ok(c) => c,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    // Vérifier qu'on parle bien à PhoneBox avant de lui écrire quoi que ce soit.
    let info = match client.get(format!("{base}/api/info")).send().await {
        Ok(r) => r,
        Err(e) if e.is_connect() => return Outcome::NotRunning,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    let info: Value = serde_json::from_slice(&info.bytes().await.unwrap_or_default()).unwrap_or_default();
    if info.get("version").is_none() || info.get("configPath").is_none() {
        return Outcome::Failed("ce n'est pas PhoneBox qui répond sur ce port".into());
    }
    match write_page(&client, base).await {
        Ok(Some(o)) => o,
        Ok(None) => write_page(&client, base).await.ok().flatten().unwrap_or_else(|| Outcome::Failed("les réglages changent en même temps, réessaie".into())),
        Err(e) => Outcome::Failed(e),
    }
}

/// `Ok(None)` : conflit de version, à recommencer.
async fn write_page(client: &reqwest::Client, base: &str) -> Result<Option<Outcome>, String> {
    let url = format!("{base}/api/settings");
    let r = client.get(&url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let version = r.headers().get("x-config-version").and_then(|v| v.to_str().ok()).map(str::to_string).ok_or("version des réglages absente")?;
    let mut settings: Value = serde_json::from_slice(&r.bytes().await.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if !add_page(&mut settings)? {
        return Ok(Some(Outcome::AlreadyThere));
    }
    let r = client
        .put(&url)
        .header("content-type", "application/json")
        .header("x-config-version", version)
        .body(settings.to_string())
        .send()
        .await
        .map_err(|e| e.to_string())?;
    match r.status().as_u16() {
        200 => Ok(Some(Outcome::Added)),
        409 => Ok(None),
        code => {
            let body: Value = serde_json::from_slice(&r.bytes().await.unwrap_or_default()).unwrap_or_default();
            Err(body.get("error").and_then(Value::as_str).map_or_else(|| format!("erreur {code}"), str::to_string))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_is_added_once_and_nothing_else_changes() {
        let before = json!({"weather": {"city": "Lyon"}, "pages": [{"id": "home", "widgets": []}]});
        let mut s = before.clone();
        assert_eq!(add_page(&mut s), Ok(true));
        assert_eq!(s["weather"], before["weather"]);
        assert_eq!(s["pages"][0], before["pages"][0]);
        assert_eq!(s["pages"][1]["id"], PAGE_ID);
        let once = s.clone();
        assert_eq!(add_page(&mut s), Ok(false));
        assert_eq!(s, once);
        assert!(add_page(&mut json!({})).is_err(), "réglages inattendus : on n'écrit rien");
    }

    /// Faux agent : répond dans l'ordre et garde les requêtes reçues.
    async fn fake(replies: Vec<(&'static str, &'static str, &'static str)>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            for (status, header, body) in replies {
                let (mut s, _) = l.accept().await.unwrap();
                let mut req = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = s.read(&mut buf).await.unwrap();
                    req.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&req).to_lowercase();
                    let done = text.split_once("\r\n\r\n").is_some_and(|(head, got)| {
                        let want = head.lines().find_map(|l| l.strip_prefix("content-length: ")).map_or(0, |v| v.parse::<usize>().unwrap());
                        got.len() >= want
                    });
                    if done || n == 0 {
                        break;
                    }
                }
                log.lock().unwrap().push(String::from_utf8_lossy(&req).into_owned());
                let reply = format!("HTTP/1.1 {status}\r\n{header}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                s.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        (url, seen)
    }

    const INFO: (&str, &str, &str) = ("200 OK", "X-A: 1", r#"{"version":"0.13.6","configPath":"c"}"#);

    #[tokio::test]
    async fn the_page_is_sent_back_with_the_version_and_a_conflict_is_retried() {
        let settings = r#"{"pages":[{"id":"home"}]}"#;
        let (url, seen) = fake(vec![
            INFO,
            ("200 OK", "X-Config-Version: 4", settings),
            ("409 Conflict", "X-A: 1", "{}"),
            ("200 OK", "X-Config-Version: 5", settings),
            ("200 OK", "X-A: 1", "{}"),
        ])
        .await;
        assert_eq!(connect(&url).await, Outcome::Added);
        let seen = seen.lock().unwrap();
        let put = seen[4].to_lowercase();
        assert!(put.starts_with("put /api/settings") && put.contains("x-config-version: 5") && put.contains("music-compagnon"), "{put}");
    }

    #[tokio::test]
    async fn another_program_on_the_port_is_never_written_to() {
        let (url, seen) = fake(vec![("200 OK", "X-A: 1", "<html>")]).await;
        assert!(matches!(connect(&url).await, Outcome::Failed(_)));
        assert_eq!(seen.lock().unwrap().len(), 1);
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert_eq!(connect(&format!("http://{free}")).await, Outcome::NotRunning);
    }
}
