//! Protocole et règles de validation de « Écouter avec des amis », partagés par le serveur relais et l'application : les deux côtés
//! appliquent exactement les mêmes limites (le serveur ne fait jamais confiance au client, il revérifie tout).

use serde_json::{Value, json};


/// Alphabet des codes d'invitation : 31 signes, sans 0/O/1/I/L (lisibles à voix haute).
const CODE_CHARS: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
/// Longueur d'un code : 8 signes parmi 31 ≈ 39,6 bits d'aléa (tirés du générateur du système).
pub const CODE_LEN: usize = 8;
/// Taille maximale d'un message (octets) : tout le reste est refusé avant même d'être lu.
pub const MAX_MESSAGE: usize = 4096;
pub const MAX_NAME_CHARS: usize = 24;
pub const MIN_NAME_CHARS: usize = 2;
pub const PLATFORMS: [&str; 4] = ["deezer", "spotify", "youtube", "twitch"];

/// Signes autorisés dans un code (31).
pub fn code_chars() -> &'static [u8] {
    CODE_CHARS
}

/// Remet un code saisi à la main sous sa forme canonique (majuscules, sans espaces ni tirets) ; `None` s'il est invalide.
pub fn normalize_code(input: &str) -> Option<String> {
    if input.len() > 32 {
        return None;
    }
    let c: String = input.chars().filter(|c| !c.is_whitespace() && *c != '-').flat_map(char::to_uppercase).collect();
    (c.len() == CODE_LEN && c.bytes().all(|b| CODE_CHARS.contains(&b))).then_some(c)
}

/// « ABCD-EFGH » pour l'affichage.
pub fn format_code(code: &str) -> String {
    if code.len() == CODE_LEN { format!("{}-{}", &code[..4], &code[4..]) } else { code.to_string() }
}

/// Pseudonyme nettoyé : espaces réduits, 2 à 24 signes, lettres / chiffres / espace / `_ - . '` uniquement (pas de balisage, pas de
/// signes de contrôle ou invisibles) ; `None` sinon.
pub fn clean_name(input: &str) -> Option<String> {
    let name = input.split_whitespace().collect::<Vec<_>>().join(" ");
    let n = name.chars().count();
    let ok = (MIN_NAME_CHARS..=MAX_NAME_CHARS).contains(&n)
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '\''))
        && name.chars().any(|c| c.is_alphanumeric());
    ok.then_some(name)
}

/// Texte libre venant d'un lecteur (titre, artiste) : signes de contrôle retirés, longueur bornée.
pub fn clean_text(input: &str, max_chars: usize) -> String {
    input.chars().filter(|c| !c.is_control()).take(max_chars).collect::<String>().trim().to_string()
}

/// Jeton secret d'un client (identité stable entre deux connexions) : 22 à 64 signes `A-Za-z0-9_-`.
pub fn valid_token(t: &str) -> bool {
    (22..=64).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn valid_platform(p: &str) -> bool {
    PLATFORMS.contains(&p)
}

/// Identifiant de titre bien formé pour cette plateforme : Deezer = chiffres, Spotify = 22 signes alphanumériques,
/// YouTube = 11 signes `A-Za-z0-9_-`. Autre chose (ou autre plateforme) : refusé, car cet identifiant sert ensuite à lancer un titre.
pub fn valid_track_id(provider: &str, id: &str) -> bool {
    let all = |f: fn(&u8) -> bool| id.bytes().all(|b| f(&b));
    match provider {
        "deezer" => (1..=15).contains(&id.len()) && all(u8::is_ascii_digit),
        "spotify" => id.len() == 22 && all(u8::is_ascii_alphanumeric),
        "youtube" => id.len() == 11 && all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-'),
        _ => false,
    }
}

/// Titre en cours, tel que partagé (tous les champs sont bornés).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Track {
    pub title: String,
    pub artist: String,
    /// Identifiant du titre sur la plateforme (voir [`valid_track_id`]), vide si inconnu.
    pub id: String,
    pub provider: String,
    pub duration: f64,
}

impl Track {
    /// Lit et nettoie un titre venu du réseau ; `None` si ce n'est pas un objet ou s'il n'a pas de titre.
    pub fn from_json(v: &Value) -> Option<Track> {
        let o = v.as_object()?;
        let s = |k: &str, n: usize| o.get(k).and_then(Value::as_str).map(|x| clean_text(x, n)).unwrap_or_default();
        let provider = Some(s("provider", 12)).filter(|p| valid_platform(p)).unwrap_or_default();
        let t = Track {
            title: s("title", 120),
            artist: s("artist", 120),
            id: Some(s("id", 24)).filter(|id| valid_track_id(&provider, id)).unwrap_or_default(),
            provider,
            duration: o.get("duration").and_then(Value::as_f64).filter(|d| d.is_finite()).unwrap_or(0.0).clamp(0.0, 86_400.0),
        };
        (!t.title.is_empty()).then_some(t)
    }

    pub fn to_json(&self) -> Value {
        json!({ "title": self.title, "artist": self.artist, "id": self.id, "provider": self.provider, "duration": self.duration })
    }
}

/// Position en secondes, bornée et finie.
pub fn clean_pos(v: &Value) -> f64 {
    v.as_f64().filter(|p| p.is_finite()).unwrap_or(0.0).clamp(0.0, 86_400.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_normalized_and_strictly_validated() {
        assert_eq!(normalize_code("abcd-efgh").as_deref(), Some("ABCDEFGH"));
        assert_eq!(normalize_code(" ab cd - ef gh ").as_deref(), Some("ABCDEFGH"));
        for bad in ["", "ABCDEFG", "ABCDEFGHJ", "ABCD-EFG0", "ABCD-EFGO", "ABCD-EFG1", "ABCD-EFGI", "ABCD-EFGL", "ABCDÉFGH", "ABCD'EFG", &"A".repeat(500)] {
            assert_eq!(normalize_code(bad), None, "{bad:?}");
        }
        assert_eq!(format_code("ABCDEFGH"), "ABCD-EFGH");
        assert_eq!(code_chars().len(), 31);
    }

    #[test]
    fn names_are_cleaned_and_unsafe_ones_refused() {
        assert_eq!(clean_name("  Jean   Luc ").as_deref(), Some("Jean Luc"));
        assert_eq!(clean_name("Zoë_2-b.").as_deref(), Some("Zoë_2-b."));
        for bad in ["", "a", &"x".repeat(25), "<b>hi</b>", "a\u{0}b", "a\nb\u{202e}x", "…", "  .  ", "'; DROP TABLE", "a/b"] {
            assert_eq!(clean_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn tokens_platforms_and_tracks_are_validated() {
        assert!(valid_token(&"a".repeat(22)) && valid_token(&format!("{}-_", "Z9".repeat(11))));
        assert!(!valid_token("court") && !valid_token(&"a".repeat(65)) && !valid_token(&format!("{} ", "a".repeat(22))));
        assert!(valid_platform("deezer") && !valid_platform("napster"));
        let t = Track::from_json(&json!({"title": " Titre\u{7} ", "artist": "A", "id": "123", "provider": "deezer", "duration": 1e12})).unwrap();
        assert_eq!((t.title.as_str(), t.id.as_str(), t.duration), ("Titre", "123", 86_400.0));
        let id = |p: &str, i: &str| Track::from_json(&json!({"title": "T", "id": i, "provider": p})).unwrap().id;
        assert_eq!(id("deezer", "12a3"), "", "un identifiant mal formé est écarté, pas « réparé »");
        assert_eq!(id("youtube", "dQw4w9WgXcQ"), "dQw4w9WgXcQ");
        assert_eq!(id("youtube", "dQw4w9WgXc"), "");
        assert_eq!(id("spotify", "4uLU6hMCjMI75M1A2tKUQC"), "4uLU6hMCjMI75M1A2tKUQC");
        assert_eq!(id("spotify", "4uLU6hMCjMI75M1A2tKUQ!"), "");
        assert_eq!(id("youtube", "../../etc/pa"), "");
        assert_eq!(id("twitch", "12345"), "");
        assert!(Track::from_json(&json!({"artist": "x"})).is_none() && Track::from_json(&json!("x")).is_none());
        assert_eq!(Track::from_json(&json!({"title": "T", "provider": "evil"})).unwrap().provider, "");
        assert_eq!(clean_text(&"é".repeat(500), 120).chars().count(), 120);
        assert_eq!(clean_pos(&json!(f64::NAN)), 0.0);
        assert_eq!(clean_pos(&json!(-5.0)), 0.0);
    }
}
