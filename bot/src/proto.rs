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
pub const CTL_ACTIONS: [&str; 12] = ["pause", "resume", "toggle", "next", "prev", "shuffle", "repeat", "stop", "volume", "playlist", "shuffled", "jump"];
/// Lignes par page des playlists de l'hôte montrées à un ami.
pub const BROWSE_PAGE: usize = 30;
/// Taille maximale d'une telle page (seul message texte qui peut dépasser `MAX_TEXT`).
pub const MAX_LIBRARY_TEXT: usize = 16 * 1024;

/// Identifiant d'une pochette montrée à un ami : 16 chiffres hexadécimaux, jamais un chemin.
pub fn valid_art_id(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Propositions de saisie (limite de Discord : 25, de 100 caractères).
pub const MAX_CHOICES: usize = 25;
/// Longueur maximale d'une réponse à une commande Discord.
pub const MAX_REPLY: usize = 1800;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Opt {
    None,
    /// Texte obligatoire, avec propositions pendant la saisie.
    Text,
    /// Entier facultatif entre les deux bornes.
    Int(i64, i64),
    /// « off », « all » ou « one », facultatif.
    Repeat,
    /// « lyrics », « title » ou « off », facultatif.
    Status,
    /// Personne du serveur, obligatoire.
    User,
}

pub struct CommandSpec {
    pub name: &'static str,
    /// Nom affiché à quelqu'un dont le Discord est en français.
    pub fr: &'static str,
    pub help_en: &'static str,
    pub help_fr: &'static str,
    pub opt: Opt,
    /// Nom de l'option (anglais, français).
    pub opt_name: (&'static str, &'static str),
}

const fn cmd(name: &'static str, fr: &'static str, help_en: &'static str, help_fr: &'static str) -> CommandSpec {
    CommandSpec { name, fr, help_en, help_fr, opt: Opt::None, opt_name: ("", "") }
}

const fn cmd_with(name: &'static str, fr: &'static str, help_en: &'static str, help_fr: &'static str, opt: Opt, opt_name: (&'static str, &'static str)) -> CommandSpec {
    CommandSpec { name, fr, help_en, help_fr, opt, opt_name }
}

/// Toutes les commandes Discord du bot.
pub const COMMANDS: [CommandSpec; 23] = [
    cmd("help", "aide", "List the commands", "Liste des commandes"),
    cmd("join", "rejoindre", "Bring the bot into your voice channel", "Faire venir le bot dans ton salon vocal"),
    cmd("leave", "quitter", "Stop the music and make the bot leave", "Arrêter la musique et faire partir le bot"),
    cmd_with("play", "jouer", "Play a track from the host's files", "Jouer un titre des fichiers de l'hôte", Opt::Text, ("title", "titre")),
    cmd("playlists", "playlists", "List the host's playlists", "Liste des playlists de l'hôte"),
    cmd_with("playlist", "playlist", "Play a playlist", "Jouer une playlist", Opt::Text, ("name", "nom")),
    cmd_with("playlist-view", "playlist-voir", "See the tracks of a playlist", "Voir les titres d'une playlist", Opt::Text, ("name", "nom")),
    cmd("pause", "pause", "Pause", "Mettre en pause"),
    cmd("resume", "reprendre", "Resume playback", "Reprendre la lecture"),
    cmd("stop", "stop", "Stop the music (the bot stays)", "Arrêter la musique (le bot reste)"),
    cmd("next", "suivant", "Next track", "Titre suivant"),
    cmd("previous", "precedent", "Previous track", "Titre précédent"),
    cmd("restart", "recommencer", "Restart the current track", "Recommencer le titre en cours"),
    cmd_with("jump", "aller", "Jump to an upcoming track (see /queue)", "Sauter à un titre à venir (voir /file)", Opt::Int(1, 10_000), ("number", "numero")),
    cmd("queue", "file", "Upcoming tracks", "Les titres à venir"),
    cmd("nowplaying", "en-cours", "What is playing", "Ce qui joue en ce moment"),
    cmd_with("volume", "volume", "Show or set the volume", "Voir ou régler le volume", Opt::Int(0, 100), ("level", "niveau")),
    cmd("shuffle", "aleatoire", "Turn shuffle on or off", "Activer ou couper la lecture aléatoire"),
    cmd_with("repeat", "repetition", "Change the repeat mode", "Changer la répétition", Opt::Repeat, ("mode", "mode")),
    cmd_with("status", "statut", "What to show under the channel name", "Ce qui s'affiche sous le nom du salon", Opt::Status, ("mode", "mode")),
    cmd_with("allow", "autoriser", "Let someone use the commands (host only)", "Laisser quelqu'un utiliser les commandes (hôte)", Opt::User, ("user", "personne")),
    cmd_with("deny", "retirer", "Take that right back (host only)", "Retirer ce droit (hôte)", Opt::User, ("user", "personne")),
    cmd_with("transfer", "transferer", "Make someone else the host (host only)", "Passer l'hôte à quelqu'un d'autre (hôte)", Opt::User, ("user", "personne")),
];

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
        format!("Music Compagnon joined the voice channel **{c}** and was invited by **{u}**. Type `/help` for the commands.")
    } else {
        format!("Music Compagnon a rejoint le vocal **{c}** et a été invité par **{u}**. Tape `/aide` pour les commandes.")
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
        assert!(!n.contains('@') && !n.contains("://") && !n.contains('<') && n.matches('`').count() == 2 && !n.contains('\n'), "{n}"); // les deux seuls ` entourent /aide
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
