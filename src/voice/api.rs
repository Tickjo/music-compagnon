//! Adresses de Discord et invitation du bot. L'application n'appelle l'API de Discord que pour la connexion du compte (`oauth`) :
//! tout le reste est fait par le serveur du bot.

pub const API_BASE: &str = "https://discord.com/api/v10";
pub const AUTHORIZE_URL: &str = "https://discord.com/oauth2/authorize";

const VIEW_CHANNEL: u64 = 1 << 10;
const SEND_MESSAGES: u64 = 1 << 11;
const CONNECT: u64 = 1 << 20;
const SPEAK: u64 = 1 << 21;
/// Écrire le statut d'un salon vocal (les paroles).
const SET_VOICE_CHANNEL_STATUS: u64 = 1 << 48;
/// Permissions demandées à l'invitation du bot : voir, se connecter, parler, et écrire (une seule phrase, à son arrivée dans le salon vocal).
pub const BOT_INVITE_PERMISSIONS: u64 = VIEW_CHANNEL | SEND_MESSAGES | CONNECT | SPEAK | SET_VOICE_CHANNEL_STATUS;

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

/// Adresse d'invitation du bot dans un serveur (le propriétaire du serveur la confirme sur discord.com).
pub fn invite_url(ep: &Endpoints, client_id: &str) -> String {
    format!(
        "{}?{}",
        ep.authorize,
        crate::spotify_api::form(&[("client_id", client_id), ("scope", "bot applications.commands"), ("permissions", &BOT_INVITE_PERMISSIONS.to_string())])
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snowflakes_are_validated() {
        assert!(valid_snowflake("123456789012345678"));
        assert!(!valid_snowflake("1234"));
        assert!(!valid_snowflake("12345678901234567a"));
        assert!(!valid_snowflake("../../etc/passwd"));
    }

    #[test]
    fn the_invite_asks_for_the_needed_permissions_only() {
        let u = invite_url(&Endpoints::default(), "123456789012345678");
        assert!(u.starts_with("https://discord.com/oauth2/authorize?"));
        assert!(u.contains("client_id=123456789012345678"));
        assert!(u.contains("scope=bot%20applications.commands") || u.contains("scope=bot+applications.commands"), "{u}");
        assert!(u.contains("permissions=281474979859456"), "{u}");
    }
}
