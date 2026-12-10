//! Lignes du statut Discord personnalisables : l'utilisateur écrit un modèle par ligne avec des variables
//! `{title}` `{artist}` `{album}` `{service}` `{lyric}`. Mêmes règles que l'application Android (`Template.kt`),
//! à ceci près que l'info-bulle de la pochette vaut `{service}` par défaut ici (le comportement historique du PC).

use serde::{Deserialize, Serialize};

pub const DEFAULT_DETAILS: &str = "{title}";
pub const DEFAULT_STATE: &str = "{artist}";
/// Info-bulle de la pochette : le nom du service, comme avant la personnalisation.
pub const DEFAULT_TOOLTIP: &str = "{service}";
/// Longueur maximale d'un modèle (en caractères).
pub const MAX_LEN: usize = 200;
/// Variables proposées à l'utilisateur.
pub const TOKENS: [&str; 5] = ["title", "artist", "album", "service", "lyric"];

/// Modèles des trois textes du statut : ligne 1 (`details`), ligne 2 (`state`) et info-bulle de la pochette.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LineTemplates {
    pub details: String,
    pub state: String,
    pub tooltip: String,
    /// Avec les paroles : afficher aussi la ligne suivante (« ligne ⏵ suivante »). Discord limite les mises à jour à ~5 par 20 s :
    /// chaque envoi couvre ainsi deux lignes et le statut reste juste entre deux envois.
    pub lyric_ahead: bool,
}

impl Default for LineTemplates {
    fn default() -> Self {
        Self { details: DEFAULT_DETAILS.into(), state: DEFAULT_STATE.into(), tooltip: DEFAULT_TOOLTIP.into(), lyric_ahead: true }
    }
}

/// Valeurs substituées aux variables.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Values<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub service: &'a str,
    pub lyric: &'a str,
}

impl LineTemplates {
    pub fn sanitized(mut self) -> Self {
        for t in [&mut self.details, &mut self.state, &mut self.tooltip] {
            *t = t.chars().filter(|c| !c.is_control()).take(MAX_LEN).collect();
        }
        self
    }

    /// Une des lignes affiche-t-elle les paroles en direct ?
    pub fn uses_lyric(&self) -> bool {
        [&self.details, &self.state, &self.tooltip].iter().any(|t| has_lyric(t))
    }

    /// Les trois textes finaux. Une ligne qui resterait vide retombe sur le comportement d'origine : jamais de ligne vide.
    pub fn render(&self, v: &Values) -> (String, String, String) {
        let details = render(&self.details, v);
        let state = render(&self.state, v);
        let tooltip = render(&self.tooltip, v);
        let or = |s: String, fb: &str| if s.is_empty() { fb.to_string() } else { s };
        (
            or(details, v.title),
            or(state, if v.artist.trim().is_empty() { v.service } else { v.artist }),
            or(tooltip, if v.service.trim().is_empty() { "Musique" } else { v.service }),
        )
    }
}

fn value<'a>(name: &str, v: &Values<'a>) -> Option<&'a str> {
    match name.to_ascii_lowercase().as_str() {
        "title" => Some(v.title),
        "artist" => Some(v.artist),
        "album" => Some(v.album),
        "service" => Some(v.service),
        "lyric" => Some(v.lyric),
        _ => None,
    }
}

pub fn has_lyric(t: &str) -> bool {
    let mut rest = t;
    while let Some(i) = rest.find('{') {
        let after = &rest[i + 1..];
        match after.find('}') {
            Some(j) => {
                if after[..j].eq_ignore_ascii_case("lyric") {
                    return true;
                }
                rest = &after[j + 1..];
            }
            None => return false,
        }
    }
    false
}

fn is_separator(c: char) -> bool {
    c.is_whitespace() || "-–—·|•:/,".contains(c)
}

/// Remplace les variables connues (les inconnues restent telles quelles). Sans parole disponible, les séparateurs orphelins en
/// bord de ligne (« — », « · »…) sont retirés pour ne pas laisser « Titre — ».
pub fn render(template: &str, v: &Values) -> String {
    let t: String = template.chars().take(MAX_LEN).collect();
    let mut out = String::new();
    let mut rest = t.as_str();
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('}').and_then(|j| value(&after[..j], v).map(|val| (j, val))) {
            Some((j, val)) => {
                out.push_str(val.trim());
                rest = &after[j + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    if has_lyric(&t) && v.lyric.trim().is_empty() {
        out = out.trim_matches(is_separator).to_string();
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vals<'a>(lyric: &'a str) -> Values<'a> {
        Values { title: "Song", artist: "Art", album: "", service: "Deezer", lyric }
    }

    #[test]
    fn tokens_are_replaced_and_unknown_kept() {
        assert_eq!(render("{title} — {artist}", &vals("")), "Song — Art");
        assert_eq!(render("{TITLE}", &vals("")), "Song");
        assert_eq!(render("{inconnu} {title}", &vals("")), "{inconnu} Song");
        assert_eq!(render("accolade { seule", &vals("")), "accolade { seule");
        assert_eq!(render("{album}", &vals("")), "");
    }

    #[test]
    fn orphan_separators_are_dropped_without_lyric() {
        assert_eq!(render("{title} — {lyric}", &vals("")), "Song");
        assert_eq!(render("♪ {lyric}", &vals("")), "♪");
        assert_eq!(render("{title} — {lyric}", &vals("la la")), "Song — la la");
        assert_eq!(render("{lyric} | {artist}", &vals("")), "Art");
    }

    #[test]
    fn lines_never_stay_empty() {
        let t = LineTemplates { details: "{album}".into(), state: "{lyric}".into(), tooltip: "{lyric}".into(), lyric_ahead: true };
        let (d, s, tip) = t.render(&vals(""));
        assert_eq!((d.as_str(), s.as_str(), tip.as_str()), ("Song", "Art", "Deezer"));
        let none = Values { service: "", ..vals("") };
        assert_eq!(t.render(&none).2, "Musique");
        let (d, s, _) = LineTemplates::default().render(&vals(""));
        assert_eq!((d.as_str(), s.as_str()), ("Song", "Art"), "valeurs par défaut = comportement d'origine");
        let t2 = LineTemplates { details: "{title}".into(), state: "{lyric}".into(), tooltip: "{album}".into(), lyric_ahead: true };
        assert_eq!(t2.render(&vals("hello there")).1, "hello there");
    }

    #[test]
    fn lyric_detection_and_sanitizing() {
        assert!(LineTemplates { state: "♪ {Lyric}".into(), ..Default::default() }.uses_lyric());
        assert!(!LineTemplates::default().uses_lyric());
        let long = "x".repeat(500);
        let s = LineTemplates { details: long, state: "a\nb".into(), tooltip: "t".into(), lyric_ahead: true }.sanitized();
        assert_eq!(s.details.chars().count(), MAX_LEN);
        assert_eq!(s.state, "ab");
        let old: LineTemplates = serde_json::from_str(r#"{"state":"{lyric}"}"#).unwrap();
        assert_eq!((old.details.as_str(), old.tooltip.as_str()), (DEFAULT_DETAILS, DEFAULT_TOOLTIP));
    }
}
