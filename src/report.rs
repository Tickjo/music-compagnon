//! Rapport de diagnostic : un seul fichier texte (version, système, réglages, état, journal, journal de démarrage) à envoyer
//! pour comprendre un problème. Ne contient jamais le jeton ni d'autre secret, et masque le nom de l'utilisateur Windows.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// Tout ce qui entre dans le rapport (rassemblé par l'interface, assemblé ici : le texte est testable sans fenêtre).
pub struct Inputs<'a> {
    pub version: &'a str,
    pub settings_json: &'a str,
    /// Lignes « clé : valeur » décrivant l'état (connexions, source, mise à jour…).
    pub status: Vec<String>,
    pub app_log: &'a [String],
    pub startup_log: &'a str,
    /// Dossier personnel de l'utilisateur, remplacé par `%USERPROFILE%` dans tout le rapport.
    pub home: Option<&'a str>,
}

fn is_secret_key(k: &str) -> bool {
    let k = k.to_ascii_lowercase();
    ["token", "secret", "password", "mot_de_passe", "refresh", "access", "authorization", "client_secret"].iter().any(|w| k.contains(w))
}

/// Remplace la valeur de toute clé secrète (à n'importe quelle profondeur) par « (masqué) ».
pub fn redact(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for (k, val) in m.iter_mut() {
                if is_secret_key(k) {
                    *val = Value::String("(masqué)".into());
                } else {
                    redact(val);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(redact),
        _ => {}
    }
}

/// Masque le dossier personnel (et donc le nom d'utilisateur) dans un texte.
pub fn anonymize(text: &str, home: Option<&str>) -> String {
    match home.filter(|h| h.len() > 3) {
        Some(h) => {
            let alt = h.replace('\\', "/");
            text.replace(h, "%USERPROFILE%").replace(&alt, "%USERPROFILE%")
        }
        None => text.to_string(),
    }
}

pub fn build(i: &Inputs) -> String {
    let settings = match serde_json::from_str::<Value>(i.settings_json) {
        Ok(mut v) => {
            redact(&mut v);
            serde_json::to_string_pretty(&v).unwrap_or_default()
        }
        Err(_) => "(réglages illisibles)".to_string(),
    };
    let mut out = String::new();
    out.push_str("=== Rapport Music Compagnon ===\n");
    out.push_str(&format!("Version : {}\n", i.version));
    out.push_str(&format!("Système : {} ({})\n", std::env::consts::OS, std::env::consts::ARCH));
    out.push_str(&format!("Généré le : {} UTC\n", crate::startlog::utc(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()))));
    out.push_str("\n--- État ---\n");
    for l in &i.status {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str("\n--- Réglages (secrets masqués) ---\n");
    out.push_str(&settings);
    out.push_str("\n\n--- Journal de l'application ---\n");
    if i.app_log.is_empty() {
        out.push_str("(vide)\n");
    }
    for l in i.app_log {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str("\n--- Journal de démarrage (startup.log) ---\n");
    out.push_str(if i.startup_log.trim().is_empty() { "(vide)" } else { i.startup_log.trim_end() });
    out.push('\n');
    anonymize(&out, i.home)
}

/// Dossier où déposer le rapport : le Bureau s'il existe (facile à retrouver), sinon le dossier de configuration.
pub fn target_dir(home: Option<&str>, config_dir: &Path) -> PathBuf {
    home.map(|h| Path::new(h).join("Desktop")).filter(|d| d.is_dir()).unwrap_or_else(|| config_dir.to_path_buf())
}

/// Écrit le rapport et renvoie son chemin.
pub fn write(dir: &Path, text: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stamp = crate::startlog::utc(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())).replace([' ', ':'], "-");
    let path = dir.join(format!("rapport-music-compagnon-{stamp}.txt"));
    std::fs::write(&path, text)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_masked_at_any_depth() {
        let mut v: Value = serde_json::from_str(r#"{"a":1,"token":"abc","x":{"Spotify_Refresh_Token":"r","ok":true},"l":[{"password":"p"}]}"#).unwrap();
        redact(&mut v);
        let s = v.to_string();
        assert!(!s.contains("abc") && !s.contains("\"r\"") && !s.contains("\"p\""), "{s}");
        assert!(s.contains("\"ok\":true") && s.contains("\"a\":1"));
    }

    #[test]
    fn report_contains_everything_and_hides_user_name() {
        let log = vec![r"INFO démarré depuis C:\Users\Jean\app".to_string()];
        let text = build(&Inputs {
            version: "9.9.9",
            settings_json: r#"{"discord_enabled":true,"token":"SECRET123"}"#,
            status: vec!["Extension : 1".into()],
            app_log: &log,
            startup_log: "2026-12-01 démarrage",
            home: Some(r"C:\Users\Jean"),
        });
        assert!(text.contains("Version : 9.9.9") && text.contains("Extension : 1") && text.contains("démarrage"));
        assert!(text.contains("discord_enabled"));
        assert!(!text.contains("SECRET123"), "jeton masqué");
        assert!(!text.contains("Jean"), "nom d'utilisateur masqué : {text}");
        assert!(text.contains("%USERPROFILE%"));
    }

    #[test]
    fn empty_parts_and_broken_settings_do_not_panic() {
        let text = build(&Inputs { version: "1", settings_json: "{pas du json", status: vec![], app_log: &[], startup_log: "", home: None });
        assert!(text.contains("(réglages illisibles)") && text.matches("(vide)").count() == 2);
    }

    #[test]
    fn report_is_written_to_a_timestamped_file() {
        let d = std::env::temp_dir().join(format!("mc-report-{}", std::process::id()));
        let p = write(&d, "contenu").unwrap();
        assert!(p.file_name().unwrap().to_string_lossy().starts_with("rapport-music-compagnon-"));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "contenu");
        assert_eq!(target_dir(None, &d), d);
        let _ = std::fs::remove_dir_all(&d);
    }
}
