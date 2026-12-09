//! Langues de l'interface : français (par défaut) et anglais. Les textes du programme sont écrits en français ; `tr` les traduit
//! à l'affichage quand la langue est l'anglais (dictionnaire dans `i18n/en.rs`). Un texte absent du dictionnaire reste en français :
//! jamais de texte vide ni de plantage. Les textes qui contiennent des valeurs (« Version installée : 1.9.0 ») sont reconnus par leur
//! modèle (« Version installée : {} ») et la traduction reçoit les mêmes valeurs.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

mod en;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Fr,
    En,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::Fr, Lang::En];

    pub fn label(self) -> &'static str {
        match self {
            Lang::Fr => "Français",
            Lang::En => "English",
        }
    }

    /// Code utilisé par l'installateur (valeur de registre `Language`) : « french » / « english ».
    pub fn from_installer(code: &str) -> Option<Lang> {
        match code.trim().to_ascii_lowercase().as_str() {
            "french" | "fr" => Some(Lang::Fr),
            "english" | "en" => Some(Lang::En),
            _ => None,
        }
    }
}

/// Langue au démarrage : celle choisie, sinon celle de l'installateur, sinon celle du système (anglais si la locale commence par « en »), sinon français.
pub fn initial(chosen: Option<Lang>, installer: Option<&str>, system: Option<&str>) -> Lang {
    chosen
        .or_else(|| installer.and_then(Lang::from_installer))
        .or_else(|| system.map(|l| if l.to_ascii_lowercase().starts_with("en") { Lang::En } else { Lang::Fr }))
        .unwrap_or(Lang::Fr)
}

/// Locale du système (variables d'environnement ; sous Windows, la langue d'affichage est lue par l'installateur).
pub fn system_locale() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(l: Lang) {
    CURRENT.store(l as u8, Ordering::Relaxed);
}

pub fn get() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::Fr }
}

struct Dict {
    exact: HashMap<&'static str, &'static str>,
    /// Modèles à valeurs : (morceaux fixes du français, anglais).
    patterns: Vec<(Vec<&'static str>, &'static str)>,
}

fn dict() -> &'static Dict {
    static D: OnceLock<Dict> = OnceLock::new();
    D.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut patterns = Vec::new();
        for (fr, en) in en::EN {
            if fr.contains("{}") {
                patterns.push((fr.split("{}").collect::<Vec<_>>(), *en));
            } else {
                exact.insert(*fr, *en);
            }
        }
        // les modèles les plus précis (le plus de texte fixe) d'abord
        patterns.sort_by_key(|(p, _)| std::cmp::Reverse(p.iter().map(|s| s.len()).sum::<usize>()));
        Dict { exact, patterns }
    })
}

/// Découpe `s` selon les morceaux fixes d'un modèle ; None si `s` n'a pas cette forme.
fn capture(s: &str, parts: &[&str]) -> Option<Vec<String>> {
    let first = parts.first()?;
    let mut rest = s.strip_prefix(first)?;
    let mut vals = Vec::new();
    for (i, p) in parts.iter().enumerate().skip(1) {
        let last = i == parts.len() - 1;
        if last {
            if !p.is_empty() {
                let end = rest.strip_suffix(p)?;
                vals.push(end.to_string());
                rest = "";
            } else {
                vals.push(rest.to_string());
                rest = "";
            }
        } else {
            let at = rest.find(p)?;
            vals.push(rest[..at].to_string());
            rest = &rest[at + p.len()..];
        }
    }
    rest.is_empty().then_some(vals)
}

/// Remplit un modèle anglais : `{}` = valeur suivante, `{2}` = deuxième valeur.
fn fill(template: &str, vals: &[String]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let (mut next, mut chars) = (0usize, template.chars().peekable());
    while let Some(c) = chars.next() {
        if c != '{' {
            out.push(c);
            continue;
        }
        let mut num = String::new();
        while let Some(&d) = chars.peek() {
            if d == '}' {
                break;
            }
            num.push(d);
            chars.next();
        }
        chars.next(); // }
        let idx = num.parse::<usize>().ok().map_or_else(|| { next += 1; next - 1 }, |n| n.saturating_sub(1));
        out.push_str(vals.get(idx).map_or("", String::as_str));
    }
    out
}

/// Version pour les textes fixes (`&'static str`) : renvoie le texte anglais du dictionnaire ou le texte français lui-même.
pub fn ts(s: &'static str) -> &'static str {
    if get() == Lang::Fr {
        return s;
    }
    dict().exact.get(s).copied().unwrap_or(s)
}

/// Traduit un texte écrit en français selon la langue choisie (renvoie le texte tel quel en français ou s'il n'est pas dans le dictionnaire).
pub fn tr(s: &str) -> String {
    if get() == Lang::Fr {
        return s.to_string();
    }
    translate_en(s)
}

fn translate_en(s: &str) -> String {
    let d = dict();
    if let Some(e) = d.exact.get(s) {
        return (*e).to_string();
    }
    for (parts, en) in &d.patterns {
        if let Some(vals) = capture(s, parts) {
            return fill(en, &vals);
        }
    }
    // texte sur plusieurs lignes : chaque ligne est traduite séparément
    if s.contains('\n') {
        return s.split('\n').map(translate_en).collect::<Vec<_>>().join("\n");
    }
    s.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_pattern_translations_and_fallback() {
        assert_eq!(translate_en("Paramètres"), "Settings");
        assert_eq!(translate_en("Version installée : 1.9.0"), "Installed version: 1.9.0");
        assert_eq!(translate_en("Texte qui n'existe pas dans le dictionnaire"), "Texte qui n'existe pas dans le dictionnaire");
    }

    #[test]
    fn capture_and_fill_handle_several_values_and_order() {
        let v = capture("a 12 b 34 c", &["a ", " b ", " c"]).unwrap();
        assert_eq!(v, vec!["12", "34"]);
        assert_eq!(fill("{2} then {1}", &v), "34 then 12");
        assert_eq!(fill("{} and {}", &v), "12 and 34");
        assert!(capture("x 12", &["a ", ""]).is_none());
    }

    #[test]
    fn dictionary_has_no_duplicate_keys_and_matching_placeholders() {
        let mut seen = std::collections::HashSet::new();
        for (fr, en) in en::EN {
            assert!(seen.insert(*fr), "clé en double : {fr}");
            let numbered = (1..=9).filter(|i| en.contains(&format!("{{{i}}}"))).count();
            assert_eq!(fr.matches("{}").count(), en.matches("{}").count().max(numbered), "nombre de valeurs différent : {fr}");
        }
    }

    #[test]
    fn initial_language_priority() {
        assert_eq!(initial(Some(Lang::Fr), Some("english"), Some("en_US")), Lang::Fr);
        assert_eq!(initial(None, Some("english"), Some("fr_FR")), Lang::En);
        assert_eq!(initial(None, None, Some("en_GB.UTF-8")), Lang::En);
        assert_eq!(initial(None, None, Some("de_DE")), Lang::Fr);
        assert_eq!(initial(None, None, None), Lang::Fr);
    }

    /// Chaque texte passé à `tr("…")` / `ts("…")` dans le code doit avoir sa traduction (sinon l'anglais afficherait du français).
    #[test]
    fn every_wrapped_text_has_an_english_translation() {
        fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    files(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut all = Vec::new();
        files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        let known: std::collections::HashSet<&str> = en::EN.iter().map(|(fr, _)| *fr).collect();
        let mut missing = Vec::new();
        for f in all.iter().filter(|f| !f.ends_with("i18n.rs") && !f.ends_with("en.rs")) {
            let text = std::fs::read_to_string(f).unwrap();
            for marker in ["i18n::tr(\"", "i18n::ts(\"", "i18n::tr(&format!(\""] {
                for part in text.split(marker).skip(1) {
                    let end = part.char_indices().find(|&(i, c)| c == '"' && !part[..i].ends_with('\\')).map_or(0, |(i, _)| i);
                    let key = part[..end].replace("\\\\", "\\").split('{').enumerate().map(|(i, seg)| if i == 0 { seg.to_string() } else { format!("{{}}{}", seg.split_once('}').map_or("", |x| x.1)) }).collect::<String>();
                    if !known.contains(key.as_str()) {
                        missing.push(format!("{}: {key}", f.display()));
                    }
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "textes sans traduction anglaise :\n{}", missing.join("\n"));
    }

    #[test]
    fn installer_codes() {
        assert_eq!(Lang::from_installer("english"), Some(Lang::En));
        assert_eq!(Lang::from_installer("French"), Some(Lang::Fr));
        assert_eq!(Lang::from_installer("klingon"), None);
    }
}
