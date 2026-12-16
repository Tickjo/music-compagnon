//! Connexion du compte Discord de l'utilisateur (OAuth2, flux « code d'autorisation » avec PKCE S256, sans secret client).
//!
//! Rien de secret n'est embarqué dans l'application : chacun utilise SA propre application Discord (identifiant public) en mode
//! « client public ». Les scopes demandés se limitent à `identify` (qui est connecté) et `guilds` (la liste de ses serveurs) :
//! aucune permission d'agir au nom de l'utilisateur. Les jetons sont chiffrés (voir `secrets`) et révocables.

use super::api::Endpoints;
use super::secrets::{Secret, SecretStore};
use crate::spotify_api::{Tokens, form, now_secs, redirect_uri};
use serde_json::Value;
use std::time::Duration;

pub const SCOPES: &str = "identify guilds";
const SECRET_NAME: &str = "oauth";

pub fn authorize_url(ep: &Endpoints, client_id: &str, challenge: &str, state: &str) -> String {
    format!(
        "{}?{}",
        ep.authorize,
        form(&[
            ("client_id", client_id),
            ("response_type", "code"),
            ("redirect_uri", &redirect_uri()),
            ("scope", SCOPES),
            ("state", state),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
        ])
    )
}

fn parse_tokens(body: &str, old_refresh: Option<&str>) -> Result<Tokens, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| "réponse illisible de Discord".to_string())?;
    if let Some(e) = v.get("error").and_then(Value::as_str) {
        return Err(match e {
            "invalid_grant" => "connexion expirée ou déjà utilisée : recommence".into(),
            "invalid_client" => "identifiant d'application refusé : vérifie le « Client ID » et que « Public Client » est activé".into(),
            "invalid_request" => "requête refusée : « Public Client » doit être activé dans l'application Discord".into(),
            other => format!("Discord a répondu : {}", other.chars().take(40).collect::<String>()),
        });
    }
    let access = v.get("access_token").and_then(Value::as_str).ok_or("pas de jeton dans la réponse")?.to_string();
    let refresh = v.get("refresh_token").and_then(Value::as_str).or(old_refresh).ok_or("pas de jeton de renouvellement")?.to_string();
    let ttl = v.get("expires_in").and_then(Value::as_u64).unwrap_or(3600).min(31 * 86_400);
    Ok(Tokens { access, refresh, expires_at: now_secs() + ttl })
}

async fn post_form(ep: &Endpoints, path: &str, body: String) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("MusicCompagnon/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .post(format!("{}{}", ep.api, path))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|_| "Discord injoignable : vérifie ta connexion".to_string())?;
    let bytes = resp.bytes().await.map_err(|_| "Discord injoignable".to_string())?;
    if bytes.len() > 1 << 20 {
        return Err("réponse trop grande".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub async fn exchange_code(ep: &Endpoints, client_id: &str, code: &str, verifier: &str) -> Result<Tokens, String> {
    let body = form(&[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", &redirect_uri()), ("client_id", client_id), ("code_verifier", verifier)]);
    parse_tokens(&post_form(ep, "/oauth2/token", body).await?, None)
}

pub async fn refresh_tokens(ep: &Endpoints, client_id: &str, t: &Tokens) -> Result<Tokens, String> {
    let body = form(&[("grant_type", "refresh_token"), ("refresh_token", &t.refresh), ("client_id", client_id)]);
    parse_tokens(&post_form(ep, "/oauth2/token", body).await?, Some(&t.refresh))
}

/// Révoque le jeton chez Discord (au mieux : l'oubli local se fait de toute façon).
pub async fn revoke(ep: &Endpoints, client_id: &str, t: &Tokens) {
    let body = form(&[("client_id", client_id), ("token", &t.refresh), ("token_type_hint", "refresh_token")]);
    let _ = post_form(ep, "/oauth2/token/revoke", body).await;
}

pub fn load(store: &SecretStore) -> Option<Tokens> {
    serde_json::from_str(store.load(SECRET_NAME)?.expose()).ok()
}

pub fn save(store: &SecretStore, t: &Tokens) -> std::io::Result<()> {
    store.save(SECRET_NAME, &serde_json::to_string(t).unwrap_or_default())
}

pub fn forget(store: &SecretStore) {
    store.delete(SECRET_NAME);
}

/// Jeton d'accès valable : renouvelé s'il expire dans moins d'une minute. Si Discord refuse le renouvellement, la connexion est oubliée.
pub async fn fresh_access(ep: &Endpoints, client_id: &str, store: &SecretStore) -> Result<Secret, String> {
    let t = load(store).ok_or("compte Discord non connecté")?;
    if t.expires_at > now_secs() + 60 {
        return Ok(Secret::new(t.access));
    }
    match refresh_tokens(ep, client_id, &t).await {
        Ok(n) => {
            let _ = save(store, &n);
            Ok(Secret::new(n.access))
        }
        Err(e) => {
            if e.contains("expirée") || e.contains("refusé") {
                forget(store);
            }
            Err(format!("connexion à Discord à renouveler : {e}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::testutil::{Route, mock};

    fn ep(base: &str) -> Endpoints {
        Endpoints { api: base.into(), authorize: "https://discord.com/oauth2/authorize".into() }
    }

    #[test]
    fn authorize_url_uses_pkce_the_least_scopes_and_a_loopback_redirect() {
        let u = authorize_url(&Endpoints::default(), "123456789012345678", "CHAL", "STATE");
        for part in ["client_id=123456789012345678", "response_type=code", "scope=identify%20guilds", "code_challenge=CHAL", "code_challenge_method=S256", "state=STATE", "redirect_uri=http%3A%2F%2F127.0.0.1%3A47655%2Fcallback"] {
            assert!(u.contains(part), "{part} manque dans {u}");
        }
        assert!(!u.contains("bot"), "aucune permission de bot dans la connexion du compte");
        assert!(!u.contains("secret"));
    }

    #[tokio::test]
    async fn the_code_exchange_sends_the_verifier_and_never_a_secret() {
        let m = mock(vec![Route::post("/oauth2/token", 200, r#"{"access_token":"AT","refresh_token":"RT","expires_in":604800,"token_type":"Bearer"}"#)]).await;
        let t = exchange_code(&ep(&m.base), "123456789012345678", "CODE", "VERIFIER").await.unwrap();
        assert_eq!((t.access.as_str(), t.refresh.as_str()), ("AT", "RT"));
        assert!(t.expires_at > now_secs() + 600_000);
        let body = &m.bodies()[0];
        for part in ["grant_type=authorization_code", "code=CODE", "code_verifier=VERIFIER", "client_id=123456789012345678"] {
            assert!(body.contains(part), "{part} manque dans {body}");
        }
        assert!(!body.contains("client_secret"));
    }

    #[tokio::test]
    async fn token_errors_are_explained_without_leaking_anything() {
        let m = mock(vec![
            Route::post("/oauth2/token", 400, r#"{"error":"invalid_grant","error_description":"Invalid code"}"#),
        ])
        .await;
        let e = exchange_code(&ep(&m.base), "123456789012345678", "C", "V").await.unwrap_err();
        assert!(e.contains("expirée"), "{e}");
        let m = mock(vec![Route::post("/oauth2/token", 401, r#"{"error":"invalid_client"}"#)]).await;
        assert!(exchange_code(&ep(&m.base), "1", "C", "V").await.unwrap_err().contains("Public Client"));
        let m = mock(vec![Route::post("/oauth2/token", 200, "pas du json")]).await;
        assert!(exchange_code(&ep(&m.base), "1", "C", "V").await.is_err());
        // serveur injoignable
        assert!(exchange_code(&ep("http://127.0.0.1:1"), "1", "C", "V").await.unwrap_err().contains("injoignable"));
    }

    #[tokio::test]
    async fn refresh_keeps_the_old_refresh_token_when_none_is_returned_and_revoke_posts() {
        let m = mock(vec![
            Route::post("/oauth2/token", 200, r#"{"access_token":"AT2","expires_in":100}"#),
            Route::post("/oauth2/token/revoke", 200, "{}"),
        ])
        .await;
        let old = Tokens { access: "AT".into(), refresh: "RT".into(), expires_at: 0 };
        let n = refresh_tokens(&ep(&m.base), "123456789012345678", &old).await.unwrap();
        assert_eq!((n.access.as_str(), n.refresh.as_str()), ("AT2", "RT"));
        revoke(&ep(&m.base), "123456789012345678", &n).await;
        let bodies = m.bodies();
        assert!(bodies[0].contains("grant_type=refresh_token") && bodies[0].contains("refresh_token=RT"));
        assert!(bodies[1].contains("token=RT") && bodies[1].contains("token_type_hint=refresh_token"));
    }

    #[tokio::test]
    async fn a_valid_token_is_used_as_is_an_expiring_one_is_refreshed_and_a_dead_one_is_forgotten() {
        let dir = std::env::temp_dir().join(format!("mc-oauth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = SecretStore::new(&dir);
        assert!(fresh_access(&ep("http://127.0.0.1:1"), "1", &store).await.unwrap_err().contains("non connecté"));
        // valable : aucun appel réseau
        save(&store, &Tokens { access: "OK".into(), refresh: "R".into(), expires_at: now_secs() + 3600 }).unwrap();
        assert_eq!(fresh_access(&ep("http://127.0.0.1:1"), "1", &store).await.unwrap().expose(), "OK");
        // presque expiré : renouvelé et réenregistré
        save(&store, &Tokens { access: "OLD".into(), refresh: "R".into(), expires_at: now_secs() + 10 }).unwrap();
        let m = mock(vec![Route::post("/oauth2/token", 200, r#"{"access_token":"NEW","refresh_token":"R2","expires_in":3600}"#)]).await;
        assert_eq!(fresh_access(&ep(&m.base), "1", &store).await.unwrap().expose(), "NEW");
        assert_eq!(load(&store).unwrap().refresh, "R2");
        // refusé par Discord : on oublie la connexion
        save(&store, &Tokens { access: "OLD".into(), refresh: "R".into(), expires_at: 0 }).unwrap();
        let m = mock(vec![Route::post("/oauth2/token", 400, r#"{"error":"invalid_grant"}"#)]).await;
        assert!(fresh_access(&ep(&m.base), "1", &store).await.is_err());
        assert!(load(&store).is_none(), "jeton mort : oublié");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
