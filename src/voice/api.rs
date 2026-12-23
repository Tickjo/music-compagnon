//! Client REST de Discord pour le bot vocal : compte de l'utilisateur (OAuth2, jeton « Bearer »), serveurs où se trouve le bot
//! (jeton « Bot »), salons vocaux et permissions réelles du bot dans chacun.
//!
//! Aucune adresse n'est construite à partir d'une saisie sans validation (identifiants = chiffres uniquement), les réponses sont
//! limitées en taille, et un jeton n'apparaît jamais dans un message d'erreur.

use super::secrets::Secret;
use serde_json::Value;
use std::time::Duration;

pub const API_BASE: &str = "https://discord.com/api/v10";
pub const AUTHORIZE_URL: &str = "https://discord.com/oauth2/authorize";

/// Permissions Discord utiles (bits).
pub const ADMINISTRATOR: u64 = 1 << 3;
pub const VIEW_CHANNEL: u64 = 1 << 10;
pub const SEND_MESSAGES: u64 = 1 << 11;
pub const CONNECT: u64 = 1 << 20;
pub const SPEAK: u64 = 1 << 21;
/// Écrire le statut d'un salon vocal (les paroles).
pub const SET_VOICE_CHANNEL_STATUS: u64 = 1 << 48;
/// Permissions demandées à l'invitation du bot : voir, se connecter, parler, et écrire (une seule phrase, à son arrivée dans le salon vocal).
pub const BOT_INVITE_PERMISSIONS: u64 = VIEW_CHANNEL | SEND_MESSAGES | CONNECT | SPEAK | SET_VOICE_CHANNEL_STATUS;

/// Type de salon « vocal » (les salons de conférence demandent une autorisation de parler : non gérés).
const GUILD_VOICE: u64 = 2;

#[derive(Clone)]
pub struct Endpoints {
    pub api: String,
    pub authorize: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self { api: API_BASE.into(), authorize: AUTHORIZE_URL.into() }
    }
}

/// Un identifiant Discord (« snowflake ») : 15 à 20 chiffres.
pub fn valid_snowflake(s: &str) -> bool {
    (15..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

/// Forme d'un jeton de bot (`identifiant.horodatage.signature`) : refuse d'emblée ce qui n'y ressemble pas.
pub fn plausible_bot_token(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 3
        && parts[0].len() >= 15
        && parts[1].len() >= 5
        && parts[2].len() >= 20
        && s.len() <= 120
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Adresse d'invitation du bot dans un serveur (le propriétaire du serveur la confirme sur discord.com).
pub fn invite_url(ep: &Endpoints, client_id: &str) -> String {
    format!(
        "{}?{}",
        ep.authorize,
        crate::spotify_api::form(&[("client_id", client_id), ("scope", "bot"), ("permissions", &BOT_INVITE_PERMISSIONS.to_string())])
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// Jeton refusé ou expiré.
    Unauthorized,
    Forbidden,
    NotFound,
    RateLimited,
    Server(u16),
    Network(String),
    Bad(String),
}

impl ApiError {
    /// Message pour l'utilisateur (sans jeton ni détail interne).
    pub fn friendly(&self) -> String {
        match self {
            ApiError::Unauthorized => "Discord a refusé le jeton : reconnecte-toi ou recolle le jeton du bot".into(),
            ApiError::Forbidden => "Discord refuse l'accès (le bot n'a pas les permissions nécessaires)".into(),
            ApiError::NotFound => "introuvable sur Discord (serveur ou salon supprimé, bot retiré ?)".into(),
            ApiError::RateLimited => "Discord limite les requêtes : réessaie dans quelques secondes".into(),
            ApiError::Server(c) => format!("Discord a un problème (code {c}) : réessaie plus tard"),
            ApiError::Network(_) => "Discord est injoignable : vérifie ta connexion".into(),
            ApiError::Bad(m) => m.clone(),
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.friendly())
    }
}

#[derive(Clone)]
pub enum Auth {
    /// Jeton OAuth2 de l'utilisateur.
    Bearer(Secret),
    /// Jeton du bot.
    Bot(Secret),
}

impl Auth {
    fn header(&self) -> String {
        match self {
            Auth::Bearer(t) => format!("Bearer {}", t.expose()),
            Auth::Bot(t) => format!("Bot {}", t.expose()),
        }
    }
}

const MAX_BODY: usize = 4 * 1024 * 1024;

fn client() -> Result<reqwest::Client, ApiError> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("DiscordBot (https://github.com/Tickjo/music-compagnon, ", env!("CARGO_PKG_VERSION"), ")"))
        .build()
        .map_err(|e| ApiError::Network(e.to_string()))
}

/// `GET {api}{path}` → JSON. Une seule nouvelle tentative si Discord répond « trop de requêtes » (429) avec un délai court.
pub async fn get(ep: &Endpoints, auth: &Auth, path: &str) -> Result<Value, ApiError> {
    request(ep, auth, path, None, false).await
}

/// `POST {api}{path}` avec un corps JSON → JSON (mêmes règles que `get`).
pub async fn post(ep: &Endpoints, auth: &Auth, path: &str, body: &Value) -> Result<Value, ApiError> {
    request(ep, auth, path, Some(body), false).await
}

/// `PUT {api}{path}` : Discord répond souvent sans contenu (204).
pub async fn put(ep: &Endpoints, auth: &Auth, path: &str, body: &Value) -> Result<(), ApiError> {
    request(ep, auth, path, Some(body), true).await.map(|_| ())
}

async fn request(ep: &Endpoints, auth: &Auth, path: &str, body: Option<&Value>, put: bool) -> Result<Value, ApiError> {
    let c = client()?;
    for attempt in 0..2 {
        let url = format!("{}{}", ep.api, path);
        let req = match body {
            Some(b) => if put { c.put(url) } else { c.post(url) }.header("Content-Type", "application/json").body(b.to_string()),
            None => c.get(url),
        };
        let resp = req
            .header("Authorization", auth.header())
            .send()
            .await
            .map_err(|e| ApiError::Network(e.without_url().to_string()))?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|e| ApiError::Network(e.without_url().to_string()))?;
        if bytes.len() > MAX_BODY {
            return Err(ApiError::Bad("réponse trop grande de Discord".into()));
        }
        match status {
            200..=299 if put => return Ok(Value::Null),
            200..=299 => return serde_json::from_slice(&bytes).map_err(|_| ApiError::Bad("réponse illisible de Discord".into())),
            401 => return Err(ApiError::Unauthorized),
            403 => return Err(ApiError::Forbidden),
            404 => return Err(ApiError::NotFound),
            429 => {
                let wait = serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| v.get("retry_after").and_then(Value::as_f64)).unwrap_or(1.0);
                if attempt == 0 && wait <= 5.0 {
                    tokio::time::sleep(Duration::from_secs_f64(wait.max(0.05))).await;
                    continue;
                }
                return Err(ApiError::RateLimited);
            }
            s if s >= 500 => return Err(ApiError::Server(s)),
            s => return Err(ApiError::Bad(format!("Discord a répondu {s}"))),
        }
    }
    Err(ApiError::RateLimited)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guild {
    pub id: String,
    pub name: String,
}

fn parse_guilds(v: &Value) -> Vec<Guild> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|g| {
                    let id = g.get("id")?.as_str()?;
                    valid_snowflake(id).then(|| Guild { id: id.to_string(), name: g.get("name").and_then(Value::as_str).unwrap_or("?").chars().take(100).collect() })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Tous les serveurs d'un compte (utilisateur ou bot), page par page (200 maximum par page, 50 pages).
async fn all_guilds(ep: &Endpoints, auth: &Auth) -> Result<Vec<Guild>, ApiError> {
    let mut out: Vec<Guild> = Vec::new();
    let mut after = String::new();
    for _ in 0..50 {
        let path = if after.is_empty() { "/users/@me/guilds?limit=200".to_string() } else { format!("/users/@me/guilds?limit=200&after={after}") };
        let page = parse_guilds(&get(ep, auth, &path).await?);
        let n = page.len();
        if let Some(last) = page.last() {
            after = last.id.clone();
        }
        out.extend(page);
        if n < 200 {
            break;
        }
    }
    Ok(out)
}

/// Nom d'un salon (le bot doit pouvoir le voir).
pub async fn channel_name(ep: &Endpoints, bot: &Auth, channel_id: &str) -> Result<String, ApiError> {
    if !valid_snowflake(channel_id) {
        return Err(ApiError::Bad("identifiant de salon invalide".into()));
    }
    let v = get(ep, bot, &format!("/channels/{channel_id}")).await?;
    Ok(v.get("name").and_then(Value::as_str).unwrap_or("").chars().take(100).collect())
}

/// Écrit un message dans un salon (le chat du salon vocal). Aucune mention n'est jamais interprétée : ni @everyone, ni rôle, ni membre.
pub async fn post_message(ep: &Endpoints, bot: &Auth, channel_id: &str, content: &str) -> Result<(), ApiError> {
    if !valid_snowflake(channel_id) {
        return Err(ApiError::Bad("identifiant de salon invalide".into()));
    }
    let body = serde_json::json!({ "content": content, "allowed_mentions": { "parse": [] } });
    post(ep, bot, &format!("/channels/{channel_id}/messages"), &body).await.map(|_| ())
}

/// Nettoie un nom venant de Discord avant de le mettre dans une phrase : pas de retour à la ligne, pas de mise en forme Markdown ni
/// de lien, et une longueur bornée.
fn plain_name(s: &str) -> String {
    let flat: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut out = String::new();
    for c in flat.trim().chars().take(60) {
        if matches!(c, '\\' | '*' | '_' | '~' | '`' | '|' | '>' | '<' | '[' | ']' | '(' | ')' | '@' | '#' | ':') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Phrase envoyée dans le chat du salon vocal quand le bot le rejoint (noms en gras, jamais de mention).
pub fn join_notice(channel: &str, inviter: Option<&str>) -> String {
    let channel = plain_name(channel);
    let channel = if channel.is_empty() { crate::i18n::tr("ce salon") } else { channel };
    let head = format!("{} **{}**", crate::i18n::tr("Music Compagnon a rejoint le vocal"), channel);
    match inviter.map(plain_name).filter(|n| !n.is_empty()) {
        Some(who) => format!("{head} {} **{who}**", crate::i18n::tr("et a été invité par")),
        None => head,
    }
}

/// Qui est connecté avec ce jeton : (identifiant, nom).
pub async fn current_user(ep: &Endpoints, auth: &Auth) -> Result<(String, String), ApiError> {
    let v = get(ep, auth, "/users/@me").await?;
    let id = v.get("id").and_then(Value::as_str).filter(|i| valid_snowflake(i)).ok_or_else(|| ApiError::Bad("réponse inattendue de Discord".into()))?;
    let name = v.get("global_name").and_then(Value::as_str).or_else(|| v.get("username").and_then(Value::as_str)).unwrap_or("?");
    Ok((id.to_string(), name.chars().take(64).collect()))
}

pub async fn user_guilds(ep: &Endpoints, user: &Auth) -> Result<Vec<Guild>, ApiError> {
    all_guilds(ep, user).await
}

pub async fn bot_guilds(ep: &Endpoints, bot: &Auth) -> Result<Vec<Guild>, ApiError> {
    all_guilds(ep, bot).await
}

/// Serveurs où l'utilisateur ET le bot sont présents (l'utilisateur ne voit jamais un serveur dont il n'est pas membre).
pub fn mutual(user: &[Guild], bot: &[Guild]) -> Vec<Guild> {
    let mut v: Vec<Guild> = user.iter().filter(|g| bot.iter().any(|b| b.id == g.id)).cloned().collect();
    v.sort_by_key(|g| g.name.to_lowercase());
    v
}

// ---------- salons et permissions ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overwrite {
    pub id: String,
    /// 0 : rôle, 1 : membre.
    pub kind: u8,
    pub allow: u64,
    pub deny: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Role {
    pub id: String,
    pub permissions: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceChannel {
    pub id: String,
    pub name: String,
    pub position: i64,
    /// Le bot peut-il le voir, s'y connecter et y parler ?
    pub usable: bool,
    /// Si non : ce qui manque (déjà traduisible par `i18n`).
    pub missing: Option<&'static str>,
}

fn perm_u64(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::String(s)) => s.parse().unwrap_or(0),
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        _ => 0,
    }
}

/// Permissions effectives d'un membre dans un salon (algorithme de la documentation Discord).
pub fn permissions_in(guild_id: &str, member_id: &str, member_roles: &[String], roles: &[Role], overwrites: &[Overwrite]) -> u64 {
    let mut perms = roles.iter().find(|r| r.id == guild_id).map_or(0, |r| r.permissions);
    for r in roles.iter().filter(|r| member_roles.contains(&r.id)) {
        perms |= r.permissions;
    }
    if perms & ADMINISTRATOR != 0 {
        return u64::MAX;
    }
    if let Some(o) = overwrites.iter().find(|o| o.kind == 0 && o.id == guild_id) {
        perms = (perms & !o.deny) | o.allow;
    }
    let (mut allow, mut deny) = (0u64, 0u64);
    for o in overwrites.iter().filter(|o| o.kind == 0 && o.id != guild_id && member_roles.contains(&o.id)) {
        allow |= o.allow;
        deny |= o.deny;
    }
    perms = (perms & !deny) | allow;
    if let Some(o) = overwrites.iter().find(|o| o.kind == 1 && o.id == member_id) {
        perms = (perms & !o.deny) | o.allow;
    }
    perms
}

fn missing_text(perms: u64) -> Option<&'static str> {
    if perms & VIEW_CHANNEL == 0 {
        Some("le bot ne peut pas voir ce salon")
    } else if perms & CONNECT == 0 {
        Some("le bot ne peut pas s'y connecter")
    } else if perms & SPEAK == 0 {
        Some("le bot ne peut pas y parler")
    } else {
        None
    }
}

fn parse_overwrites(c: &Value) -> Vec<Overwrite> {
    c.get("permission_overwrites")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|o| {
                    let id = o.get("id")?.as_str()?.to_string();
                    let kind = o.get("type").and_then(Value::as_u64).unwrap_or(0) as u8;
                    Some(Overwrite { id, kind, allow: perm_u64(o.get("allow")), deny: perm_u64(o.get("deny")) })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Les salons vocaux d'un serveur, avec ce que le bot peut y faire. `bot_id` : identifiant du bot.
pub async fn voice_channels(ep: &Endpoints, bot: &Auth, guild_id: &str, bot_id: &str) -> Result<Vec<VoiceChannel>, ApiError> {
    if !valid_snowflake(guild_id) || !valid_snowflake(bot_id) {
        return Err(ApiError::Bad("identifiant invalide".into()));
    }
    let channels = get(ep, bot, &format!("/guilds/{guild_id}/channels")).await?;
    let roles_v = get(ep, bot, &format!("/guilds/{guild_id}/roles")).await?;
    let member = get(ep, bot, &format!("/guilds/{guild_id}/members/{bot_id}")).await?;
    let roles: Vec<Role> = roles_v
        .as_array()
        .map(|a| a.iter().filter_map(|r| Some(Role { id: r.get("id")?.as_str()?.to_string(), permissions: perm_u64(r.get("permissions")) })).collect())
        .unwrap_or_default();
    let member_roles: Vec<String> = member.get("roles").and_then(Value::as_array).map(|a| a.iter().filter_map(|r| r.as_str().map(String::from)).collect()).unwrap_or_default();
    let mut out: Vec<VoiceChannel> = channels
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|c| c.get("type").and_then(Value::as_u64) == Some(GUILD_VOICE))
                .filter_map(|c| {
                    let id = c.get("id")?.as_str().filter(|i| valid_snowflake(i))?.to_string();
                    let perms = permissions_in(guild_id, bot_id, &member_roles, &roles, &parse_overwrites(c));
                    let missing = missing_text(perms);
                    Some(VoiceChannel {
                        id,
                        name: c.get("name").and_then(Value::as_str).unwrap_or("?").chars().take(100).collect(),
                        position: c.get("position").and_then(Value::as_i64).unwrap_or(0),
                        usable: missing.is_none(),
                        missing,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|c| c.position);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::testutil::{Route, mock};

    fn auth_bot() -> Auth {
        Auth::Bot(Secret::new("tok"))
    }

    /// Faux jeton assemblé à l'exécution : un jeton complet écrit en toutes lettres déclencherait la protection des secrets de GitHub.
    fn fake_token() -> String {
        ["MTIzNDU2Nzg5MDEyMzQ1Njc4", "GaBcDe", "abcdefghijklmnopqrstuvwxyz1"].join(".")
    }

    #[test]
    fn snowflakes_and_bot_tokens_are_validated() {
        assert!(valid_snowflake("123456789012345678"));
        assert!(!valid_snowflake("1234"));
        assert!(!valid_snowflake("12345678901234567a"));
        assert!(!valid_snowflake("../../etc/passwd"));
        assert!(plausible_bot_token(&fake_token()));
        assert!(!plausible_bot_token("pas un jeton"));
        assert!(!plausible_bot_token("a.b.c"));
        assert!(!plausible_bot_token(&format!("{} extra", fake_token())));
    }

    #[test]
    fn the_invite_asks_for_the_four_needed_permissions_only() {
        let u = invite_url(&Endpoints::default(), "123456789012345678");
        assert!(u.starts_with("https://discord.com/oauth2/authorize?"));
        assert!(u.contains("client_id=123456789012345678"));
        assert!(u.contains("scope=bot"));
        assert!(u.contains("permissions=281474979859456"), "{u}");
        assert_eq!(BOT_INVITE_PERMISSIONS, 281_474_979_859_456);
    }

    #[test]
    fn mutual_guilds_keep_only_what_both_share_sorted() {
        let g = |id: &str, n: &str| Guild { id: id.into(), name: n.into() };
        let user = [g("1", "zeta"), g("2", "Alpha"), g("3", "solo")];
        let bot = [g("2", "Alpha"), g("1", "zeta"), g("9", "autre")];
        let m = mutual(&user, &bot);
        assert_eq!(m.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["2", "1"]);
    }

    fn role(id: &str, p: u64) -> Role {
        Role { id: id.into(), permissions: p }
    }

    #[test]
    fn permissions_follow_discords_algorithm() {
        let g = "100000000000000000";
        let dj = "200000000000000000";
        let bot = "300000000000000000";
        let roles = [role(g, VIEW_CHANNEL | CONNECT | SPEAK), role(dj, 0)];
        let mine = vec![dj.to_string()];
        // @everyone suffit
        assert_eq!(missing_text(permissions_in(g, bot, &mine, &roles, &[])), None);
        // salon privé : @everyone ne peut pas se connecter ; le rôle DJ le peut
        let ow = [Overwrite { id: g.into(), kind: 0, allow: 0, deny: CONNECT }, Overwrite { id: dj.into(), kind: 0, allow: CONNECT, deny: 0 }];
        assert_eq!(missing_text(permissions_in(g, bot, &mine, &roles, &ow)), None);
        // sans le rôle : refusé
        assert_eq!(missing_text(permissions_in(g, bot, &[], &roles, &ow)), Some("le bot ne peut pas s'y connecter"));
        // une règle propre au bot l'emporte sur tout
        let ow = [Overwrite { id: g.into(), kind: 0, allow: 0, deny: SPEAK }, Overwrite { id: bot.into(), kind: 1, allow: SPEAK, deny: 0 }];
        assert_eq!(missing_text(permissions_in(g, bot, &[], &roles, &ow)), None);
        // salon invisible
        let ow = [Overwrite { id: g.into(), kind: 0, allow: 0, deny: VIEW_CHANNEL }];
        assert_eq!(missing_text(permissions_in(g, bot, &[], &roles, &ow)), Some("le bot ne peut pas voir ce salon"));
        // administrateur : tout est permis, même avec une règle contraire
        let roles = [role(g, 0), role(dj, ADMINISTRATOR)];
        let ow = [Overwrite { id: g.into(), kind: 0, allow: 0, deny: CONNECT | VIEW_CHANNEL | SPEAK }];
        assert_eq!(missing_text(permissions_in(g, bot, &mine, &roles, &ow)), None);
        // un rôle que le bot n'a pas est sans effet
        let ow = [Overwrite { id: dj.into(), kind: 0, allow: 0, deny: SPEAK }];
        assert_eq!(missing_text(permissions_in(g, bot, &[], &[role(g, VIEW_CHANNEL | CONNECT | SPEAK), role(dj, 0)], &ow)), None);
    }

    #[tokio::test]
    async fn lists_the_servers_of_an_account_across_pages_with_the_right_header() {
        let mut page1 = String::from("[");
        for i in 0..200 {
            page1.push_str(&format!("{{\"id\":\"{}\",\"name\":\"s{i}\"}}{}", 100_000_000_000_000_000u64 + i, if i < 199 { "," } else { "" }));
        }
        page1.push(']');
        let page2 = r#"[{"id":"900000000000000000","name":"derniere"},{"id":"bad","name":"ignoree"}]"#.to_string();
        let m = mock(vec![
            Route::get("/users/@me/guilds?limit=200&after=100000000000000199", 200, &page2),
            Route::get("/users/@me/guilds?limit=200", 200, &page1),
        ])
        .await;
        let ep = Endpoints { api: m.base.clone(), authorize: AUTHORIZE_URL.into() };
        let guilds = bot_guilds(&ep, &auth_bot()).await.unwrap();
        assert_eq!(guilds.len(), 201, "200 + 1 valide (l'identifiant « bad » est ignoré)");
        assert_eq!(guilds.last().unwrap().name, "derniere");
        assert!(m.requests().iter().all(|(_, h)| h == "Bot tok"), "{:?}", m.requests());
    }

    #[tokio::test]
    async fn voice_channels_report_what_the_bot_can_do_in_each() {
        let g = "100000000000000000";
        let bot = "300000000000000000";
        let channels = format!(
            r#"[{{"id":"400000000000000001","type":2,"name":"Général","position":1,"permission_overwrites":[]}},
               {{"id":"400000000000000002","type":2,"name":"Privé","position":0,"permission_overwrites":[{{"id":"{g}","type":0,"allow":"0","deny":"1048576"}}]}},
               {{"id":"400000000000000003","type":0,"name":"texte","position":2,"permission_overwrites":[]}},
               {{"id":"400000000000000004","type":13,"name":"conférence","position":3,"permission_overwrites":[]}}]"#
        );
        let roles = format!(r#"[{{"id":"{g}","permissions":"3146752"}}]"#);
        let m = mock(vec![
            Route::get(&format!("/guilds/{g}/channels"), 200, &channels),
            Route::get(&format!("/guilds/{g}/roles"), 200, &roles),
            Route::get(&format!("/guilds/{g}/members/{bot}"), 200, r#"{"roles":[]}"#),
        ])
        .await;
        let ep = Endpoints { api: m.base.clone(), authorize: AUTHORIZE_URL.into() };
        let list = voice_channels(&ep, &auth_bot(), g, bot).await.unwrap();
        assert_eq!(list.len(), 2, "seuls les salons vocaux (pas le texte, pas la conférence)");
        assert_eq!(list[0].name, "Privé");
        assert!(!list[0].usable);
        assert_eq!(list[0].missing, Some("le bot ne peut pas s'y connecter"));
        assert_eq!(list[1].name, "Général");
        assert!(list[1].usable);
        assert!(voice_channels(&ep, &auth_bot(), "../x", bot).await.is_err());
    }

    #[tokio::test]
    async fn http_errors_become_friendly_messages_without_the_token() {
        let m = mock(vec![
            Route::get("/users/@me", 401, "{}"),
            Route::get("/guilds/100000000000000000/channels", 403, "{}"),
            Route::get("/a", 404, "{}"),
            Route::get("/b", 503, "x"),
            Route::get("/c", 200, "pas du json"),
            Route::get("/d", 429, r#"{"retry_after":60}"#),
        ])
        .await;
        let ep = Endpoints { api: m.base.clone(), authorize: AUTHORIZE_URL.into() };
        let a = Auth::Bot(Secret::new("SECRETSECRET"));
        assert_eq!(get(&ep, &a, "/users/@me").await, Err(ApiError::Unauthorized));
        assert_eq!(get(&ep, &a, "/guilds/100000000000000000/channels").await, Err(ApiError::Forbidden));
        assert_eq!(get(&ep, &a, "/a").await, Err(ApiError::NotFound));
        assert_eq!(get(&ep, &a, "/b").await, Err(ApiError::Server(503)));
        assert!(matches!(get(&ep, &a, "/c").await, Err(ApiError::Bad(_))));
        assert_eq!(get(&ep, &a, "/d").await, Err(ApiError::RateLimited), "attente trop longue : on n'attend pas");
        for e in [ApiError::Unauthorized, ApiError::Forbidden, ApiError::NotFound, ApiError::Server(500), ApiError::RateLimited] {
            assert!(!e.friendly().contains("SECRET"));
        }
    }

    #[tokio::test]
    async fn a_short_rate_limit_is_retried_once() {
        let m = mock(vec![Route::sequence("/users/@me", vec![(429, r#"{"retry_after":0.05}"#.into()), (200, r#"{"id":"123456789012345678","username":"bot"}"#.into())])]).await;
        let ep = Endpoints { api: m.base.clone(), authorize: AUTHORIZE_URL.into() };
        let (id, name) = current_user(&ep, &auth_bot()).await.unwrap();
        assert_eq!((id.as_str(), name.as_str()), ("123456789012345678", "bot"));
        assert_eq!(m.requests().len(), 2);
    }

    #[test]
    fn the_arrival_sentence_names_the_channel_and_the_inviter_and_disarms_everything_else() {
        assert_eq!(
            join_notice("Salon musique", Some("Tickjo")),
            "Music Compagnon a rejoint le vocal **Salon musique** et a été invité par **Tickjo**"
        );
        assert_eq!(join_notice("Salon", None), "Music Compagnon a rejoint le vocal **Salon**", "sans compte connu : pas de « invité par »");
        // un pseudo malveillant ne fait ni mention, ni lien, ni mise en forme, ni retour à la ligne
        let n = join_notice("g\nénéral", Some("**@everyone** [clic](http://x) <@123> `a`\nligne"));
        assert!(!n.contains('\n'), "{n}");
        for c in ['@', '[', '<', '`'] {
            for (i, ch) in n.char_indices() {
                if ch == c {
                    assert_eq!(&n[..i].chars().last(), &Some('\\'), "« {c} » non échappé dans {n}");
                }
            }
        }
        assert!(join_notice(&"x".repeat(500), Some(&"y".repeat(500))).len() < 400, "noms bornés");
    }

    #[tokio::test]
    async fn the_message_is_posted_without_any_mention_and_with_the_bot_token() {
        let m = mock(vec![Route::get("/channels/222222222222222222", 200, r#"{"id":"222222222222222222","name":"Salon musique"}"#), Route::post("/channels/222222222222222222/messages", 200, "{}")]).await;
        let ep = Endpoints { api: m.base.clone(), authorize: String::new() };
        let bot = Auth::Bot(Secret::new("tok".to_string()));
        assert_eq!(channel_name(&ep, &bot, "222222222222222222").await.unwrap(), "Salon musique");
        post_message(&ep, &bot, "222222222222222222", "salut").await.unwrap();
        let reqs = m.requests();
        assert!(reqs.iter().any(|(r, auth)| r == "POST /channels/222222222222222222/messages" && auth == "Bot tok"), "{reqs:?}");
        let body: Value = serde_json::from_str(m.bodies().last().unwrap()).unwrap();
        assert_eq!(body["content"], "salut");
        assert_eq!(body["allowed_mentions"]["parse"], serde_json::json!([]), "aucune mention interprétée");
        // identifiants invalides : rien n'est envoyé
        assert!(post_message(&ep, &bot, "../../users/@me", "x").await.is_err());
        assert!(channel_name(&ep, &bot, "abc").await.is_err());
        assert_eq!(m.requests().len(), reqs.len());
    }

    #[tokio::test]
    async fn a_refused_message_is_reported_as_forbidden() {
        let m = mock(vec![Route::post("/channels/222222222222222222/messages", 403, "{}")]).await;
        let ep = Endpoints { api: m.base.clone(), authorize: String::new() };
        let r = post_message(&ep, &Auth::Bot(Secret::new("tok".to_string())), "222222222222222222", "x").await;
        assert!(matches!(r, Err(ApiError::Forbidden)));
    }
}
