//! « Votre avis », « Signaler un bug », « Suggestions » : le message part directement sur un salon Discord de l'auteur,
//! via un webhook. L'adresse du webhook est intégrée à l'exécutable au moment de la compilation (secret GitHub
//! `MC_FEEDBACK_WEBHOOK`) : sans elle (compilation locale), l'envoi est simplement indisponible.
//!
//! Garde-fous : aucune mention (`@everyone`…) ne peut partir, longueur limitée, un envoi toutes les 30 s au maximum,
//! et seuls des liens webhook Discord sont acceptés. Rien d'autre que le message, un pseudo facultatif, la version et le
//! système n'est envoyé ; le journal n'est joint que si l'utilisateur le coche (chemin personnel masqué).

use serde_json::{Value, json};
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

/// Longueur maximale du message (en caractères).
pub const MAX_MESSAGE: usize = 1500;
/// Délai minimal entre deux envois.
pub const MIN_GAP_MS: i64 = 30_000;
const MAX_LOG: usize = 900;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Opinion,
    Bug,
    Suggestion,
    /// Rapport de plantage envoyé depuis la bannière (pas un bouton du formulaire).
    Crash,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Opinion, Kind::Bug, Kind::Suggestion];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Opinion => "Votre avis",
            Kind::Bug => "Signaler un bug",
            Kind::Suggestion => "Suggestion",
            Kind::Crash => "Rapport de plantage",
        }
    }

    fn emoji(self) -> &'static str {
        match self {
            Kind::Opinion => "💬",
            Kind::Bug => "🐛",
            Kind::Suggestion => "💡",
            Kind::Crash => "💥",
        }
    }

    fn color(self) -> u32 {
        match self {
            Kind::Opinion => 0x5865F2,
            Kind::Bug => 0xED4245,
            Kind::Suggestion => 0xFEE75C,
            Kind::Crash => 0x992D22,
        }
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            Kind::Opinion => "Ce que tu penses de Music Compagnon…",
            Kind::Bug => "Que s'est-il passé ? Que faisais-tu ? Qu'attendais-tu ?",
            Kind::Suggestion => "Quelle fonctionnalité aimerais-tu avoir ?",
            Kind::Crash => "",
        }
    }
}

/// Adresse du webhook intégrée à cette compilation, si elle est valide.
pub fn webhook_url() -> Option<&'static str> {
    option_env!("MC_FEEDBACK_WEBHOOK").map(str::trim).filter(|u| valid_webhook(u))
}

/// Seuls les webhooks Discord sont acceptés (HTTPS, hôte exact).
pub fn valid_webhook(u: &str) -> bool {
    ["https://discord.com/api/webhooks/", "https://discordapp.com/api/webhooks/", "https://canary.discord.com/api/webhooks/", "https://ptb.discord.com/api/webhooks/"]
        .iter()
        .any(|p| u.strip_prefix(p).is_some_and(|rest| rest.len() > 5 && rest.chars().all(|c| c.is_ascii_alphanumeric() || "/_-".contains(c))))
}

/// Retire les caractères de contrôle (sauf retour à la ligne) et borne la longueur.
pub fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n').take(max).collect::<String>().trim().to_string()
}

/// Corps de la requête Discord. `log` : dernières lignes du journal (déjà anonymisées), facultatives.
pub fn payload(kind: Kind, message: &str, contact: &str, version: &str, log: Option<&str>) -> Value {
    let mut fields = vec![
        json!({"name": "Version", "value": clean(version, 40), "inline": true}),
        json!({"name": "Système", "value": format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH), "inline": true}),
    ];
    let contact = clean(contact, 60).replace('\n', " ");
    if !contact.is_empty() {
        fields.push(json!({"name": "Pseudo Discord", "value": contact, "inline": true}));
    }
    if let Some(l) = log.map(|l| clean(l, 4000)).filter(|l| !l.is_empty()) {
        let tail: String = {
            let chars: Vec<char> = l.chars().collect();
            chars[chars.len().saturating_sub(MAX_LOG)..].iter().collect()
        };
        fields.push(json!({"name": "Journal (fin)", "value": format!("```\n{}\n```", tail.replace("```", "'''"))}));
    }
    json!({
        "username": "Music Compagnon",
        // Aucune mention possible, quoi que contienne le message.
        "allowed_mentions": {"parse": []},
        "embeds": [{
            "title": format!("{} {}", kind.emoji(), kind.label()),
            "description": clean(message, MAX_MESSAGE),
            "color": kind.color(),
            "fields": fields,
        }],
    })
}

/// Anti-spam côté application : un envoi toutes les `MIN_GAP_MS`.
pub struct Limiter(AtomicI64);

impl Limiter {
    pub const fn new() -> Self {
        Limiter(AtomicI64::new(crate::NEVER_MS))
    }

    /// `Ok` et réserve le créneau, ou `Err(secondes à attendre)`.
    pub fn take(&self, now: i64) -> Result<(), u64> {
        let last = self.0.load(Ordering::Relaxed);
        if now - last < MIN_GAP_MS {
            return Err(((MIN_GAP_MS - (now - last)) / 1000 + 1) as u64);
        }
        self.0.store(now, Ordering::Relaxed);
        Ok(())
    }

    /// Rend le créneau (envoi échoué : l'utilisateur peut réessayer tout de suite).
    pub fn release(&self) {
        self.0.store(crate::NEVER_MS, Ordering::Relaxed);
    }
}

impl Default for Limiter {
    fn default() -> Self {
        Self::new()
    }
}

pub static LIMITER: Limiter = Limiter::new();

/// Envoie le message. Les erreurs sont des phrases destinées à l'utilisateur.
pub async fn send(url: &str, body: &Value) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("Music-Compagnon/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "Envoi impossible sur cet ordinateur.".to_string())?;
    let r = client.post(url).header("content-type", "application/json").body(body.to_string()).send().await.map_err(|_| "Discord est injoignable : vérifie ta connexion.".to_string())?;
    match r.status().as_u16() {
        200..=299 => Ok(()),
        429 => Err("Discord demande d'attendre un peu : réessaie dans une minute.".into()),
        404 | 401 => Err("Ce canal de retours n'existe plus : mets l'application à jour.".into()),
        c => Err(format!("Discord a refusé le message (code {c}).")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_discord_webhooks_are_accepted() {
        assert!(valid_webhook("https://discord.com/api/webhooks/123456789/abcDEF-_ghi"));
        assert!(valid_webhook("https://discordapp.com/api/webhooks/1/abcdef"));
        assert!(!valid_webhook("http://discord.com/api/webhooks/123456789/abc"), "HTTPS obligatoire");
        assert!(!valid_webhook("https://evil.example/api/webhooks/123456789/abc"));
        assert!(!valid_webhook("https://discord.com.evil.example/api/webhooks/123456789/abc"));
        assert!(!valid_webhook("https://discord.com/api/webhooks/"));
        assert!(!valid_webhook("https://discord.com/api/webhooks/123/abc?x=1 http://autre"));
        assert!(!valid_webhook(""));
    }

    #[test]
    fn payload_never_mentions_and_is_bounded() {
        let long = format!("@everyone {}", "a".repeat(5000));
        let p = payload(Kind::Bug, &long, "  pseudo\n#1234  ", "1.6.0", Some("ligne 1\n```evil```\nligne 2"));
        assert_eq!(p["allowed_mentions"]["parse"], json!([]));
        let e = &p["embeds"][0];
        assert_eq!(e["description"].as_str().unwrap().chars().count(), MAX_MESSAGE);
        assert_eq!(e["title"], "🐛 Signaler un bug");
        let fields = e["fields"].as_array().unwrap();
        assert_eq!(fields[0]["value"], "1.6.0");
        assert_eq!(fields[2]["value"], "pseudo #1234");
        let log = fields[3]["value"].as_str().unwrap();
        assert!(log.starts_with("```\n") && log.ends_with("\n```") && !log[4..log.len() - 4].contains("```"), "le journal ne peut pas casser son bloc de code");
        // sans journal ni pseudo : seulement version et système
        let q = payload(Kind::Opinion, "super", "", "1.6.0", None);
        assert_eq!(q["embeds"][0]["fields"].as_array().unwrap().len(), 2);
        assert_eq!(q["embeds"][0]["title"], "💬 Votre avis");
    }

    #[test]
    fn log_tail_is_the_end_of_the_log() {
        let log = format!("{}FIN", "x".repeat(3000));
        let p = payload(Kind::Bug, "m", "", "v", Some(&log));
        let v = p["embeds"][0]["fields"][2]["value"].as_str().unwrap();
        assert!(v.contains("FIN") && v.chars().count() < 1000);
    }

    #[test]
    fn limiter_spaces_sends_and_can_be_released() {
        let l = Limiter::new();
        assert!(l.take(1_000_000).is_ok());
        assert_eq!(l.take(1_010_000), Err(21));
        assert!(l.take(1_030_001).is_ok());
        l.release();
        assert!(l.take(1_030_002).is_ok(), "un envoi échoué libère le créneau");
    }

    #[tokio::test]
    async fn send_posts_json_and_maps_statuses() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for (status, expect_ok) in [(204u16, true), (429, false), (404, false), (500, false)] {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = l.local_addr().unwrap().port();
            let srv = tokio::spawn(async move {
                let (mut s, _) = l.accept().await.unwrap();
                let mut buf = vec![0u8; 8192];
                let n = s.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                s.write_all(format!("HTTP/1.1 {status} X\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").as_bytes()).await.unwrap();
                req
            });
            let body = payload(Kind::Opinion, "salut", "", "1.0.0", None);
            let r = send(&format!("http://127.0.0.1:{port}/api/webhooks/1/x"), &body).await;
            let req = srv.await.unwrap();
            assert!(req.starts_with("POST /api/webhooks/1/x"), "{req}");
            assert!(req.contains("\"allowed_mentions\""), "le corps JSON part bien");
            assert_eq!(r.is_ok(), expect_ok, "statut {status} : {r:?}");
        }
    }
}
