//! Rapport de plantage : si l'application plante (panique), un fichier `crash.log` est écrit dans le dossier de configuration.
//! Au lancement suivant, l'interface propose d'envoyer ce rapport (anonymisé) à l'auteur ; rien ne part sans clic.

use std::path::{Path, PathBuf};

const FILE: &str = "crash.log";
/// Taille maximale conservée (un plantage en boucle ne doit pas remplir le disque).
const MAX_BYTES: usize = 16 * 1024;

pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// Texte d'un rapport : version, heure, fil d'exécution, message, position et pile d'appels.
pub fn format_report(version: &str, when: &str, thread: &str, message: &str, location: &str, backtrace: &str) -> String {
    let mut s = format!("Music Compagnon {version} — plantage du {when} UTC\nFil : {thread}\nMessage : {message}\nPosition : {location}\n\n{backtrace}");
    if s.len() > MAX_BYTES {
        let mut cut = MAX_BYTES;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
    }
    s
}

/// Installe le crochet de panique (conserve le comportement d'origine : message sur la sortie d'erreur).
pub fn install(dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(sans message)".into());
        let location = info.location().map_or("?".to_string(), |l| format!("{}:{}", l.file(), l.line()));
        let thread = std::thread::current().name().unwrap_or("sans nom").to_string();
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let report = format_report(crate::update::CURRENT_VERSION, &crate::startlog::utc(now), &thread, &message, &location, &bt);
        let _ = std::fs::write(path(&dir), report);
        previous(info);
    }));
}

/// Rapport laissé par un plantage précédent, s'il y en a un.
pub fn pending(dir: &Path) -> Option<String> {
    std::fs::read_to_string(path(dir)).ok().filter(|s| !s.trim().is_empty())
}

pub fn clear(dir: &Path) {
    let _ = std::fs::remove_file(path(dir));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_is_bounded_and_keeps_the_essentials_first() {
        let r = format_report("1.8.1", "2026-12-08 10:00:00", "main", "boom", "src/x.rs:1", &"é".repeat(40_000));
        assert!(r.len() <= MAX_BYTES && r.starts_with("Music Compagnon 1.8.1") && r.contains("Message : boom"));
    }

    #[test]
    fn panic_writes_a_report_that_can_be_read_then_cleared() {
        let dir = std::env::temp_dir().join(format!("mc-crash-{}", crate::config::random_token(6)));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(pending(&dir).is_none());
        std::fs::write(path(&dir), "rapport").unwrap();
        assert_eq!(pending(&dir).as_deref(), Some("rapport"));
        clear(&dir);
        assert!(pending(&dir).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
