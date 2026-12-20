//! Protocole et règles de validation du bot global, partagés par le serveur et l'application : les deux côtés appliquent les mêmes
//! limites (le serveur ne fait jamais confiance au client et revérifie tout).
//!
//! Messages texte JSON `{"t": …}` ; les pistes audio voyagent en trames binaires (Ogg/Opus) annoncées par un message `track`.

use serde_json::Value;

/// Taille maximale d'un message texte (octets).
pub const MAX_TEXT: usize = 4096;
/// Taille maximale d'une trame binaire de piste.
pub const MAX_CHUNK: usize = 64 * 1024;
/// Taille maximale d'une piste (Ogg/Opus à 128 kbit/s ≈ 1 Mo par minute : 24 Mo ≈ 3 h).
pub const MAX_TRACK: usize = 24 * 1024 * 1024;
/// Pistes gardées en mémoire par session (la courante et la suivante, préparée à l'avance).
pub const MAX_TRACKS: usize = 3;
/// Actions de contrôle qu'un ami autorisé peut demander (exécutées par l'application de l'hôte).
pub const CTL_ACTIONS: [&str; 9] = ["pause", "resume", "toggle", "next", "prev", "shuffle", "repeat", "stop", "volume"];

/// Identifiant Discord (« snowflake ») : chiffres seulement, non nul, tient dans 64 bits.
pub fn parse_id(v: &Value) -> Option<u64> {
    let s = v.as_str()?;
    if s.is_empty() || s.len() > 20 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u64>().ok().filter(|n| *n != 0)
}

/// Jeton d'accès OAuth2 de Discord : signes imprimables sans espace, longueur raisonnable.
pub fn valid_oauth_token(t: &str) -> bool {
    (8..=256).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_graphic())
}

/// Texte libre (titre, nom) : signes de contrôle retirés, longueur bornée.
pub fn clean_text(input: &str, max_chars: usize) -> String {
    input.chars().filter(|c| !c.is_control()).take(max_chars).collect::<String>().trim().to_string()
}

/// Nom inséré dans un message Discord : sans balisage, mention, lien ni retour à la ligne.
pub fn plain(input: &str) -> String {
    let s: String = input.chars().filter(|c| !c.is_control() && !matches!(c, '*' | '_' | '~' | '`' | '|' | '>' | '<' | '@' | '#' | '[' | ']' | '(' | ')' | '\\' | ':' | '/')).take(40).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() { "?".into() } else { s }
}

/// Message d'arrivée du bot dans le salon vocal.
pub fn join_notice(english: bool, channel: &str, user: &str) -> String {
    let (c, u) = (plain(channel), plain(user));
    if english {
        format!("Music Compagnon joined the voice channel **{c}** and was invited by **{u}**")
    } else {
        format!("Music Compagnon a rejoint le vocal **{c}** et a été invité par **{u}**")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ids_are_strict() {
        assert_eq!(parse_id(&json!("123")), Some(123));
        for bad in [json!(""), json!("0"), json!("12a"), json!(12), json!("-1"), json!("99999999999999999999999"), json!("18446744073709551616")] {
            assert_eq!(parse_id(&bad), None, "{bad}");
        }
    }

    #[test]
    fn names_in_messages_cannot_mention_or_format() {
        let n = join_notice(false, "@everyone **g**\n[x](http://a)", "<@123> `x`");
        assert!(!n.contains('@') && !n.contains("://") && !n.contains('<') && !n.contains('`') && !n.contains('\n'), "{n}");
        assert!(n.starts_with("Music Compagnon a rejoint le vocal **"));
        assert!(join_notice(true, "Général", "Tickjo").contains("invited by **Tickjo**"));
        assert_eq!(plain("***"), "?");
    }

    #[test]
    fn tokens_are_printable_ascii() {
        assert!(valid_oauth_token("abcDEF123456"));
        assert!(!valid_oauth_token("short"));
        assert!(!valid_oauth_token("with space 123456"));
        assert!(!valid_oauth_token(&"a".repeat(300)));
    }
}
