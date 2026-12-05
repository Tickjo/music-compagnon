//! Journal de démarrage (`startup.log` dans le dossier de configuration) : une ligne par étape du lancement, pour comprendre
//! après coup pourquoi l'application ne s'est pas ouverte au démarrage de Windows. Limité à ~64 Ko.

use std::io::Write;
use std::path::Path;

const MAX_BYTES: u64 = 64 * 1024;

/// Date et heure UTC « AAAA-MM-JJ HH:MM:SS » à partir d'un nombre de secondes Unix.
pub fn utc(secs: u64) -> String {
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // jours depuis 1970 → date civile (algorithme de Howard Hinnant)
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Ajoute une ligne au journal (les erreurs d'écriture sont ignorées : ce journal ne doit jamais gêner le démarrage).
pub fn note(dir: &Path, msg: &str) {
    let path = dir.join("startup.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES)
        && let Ok(text) = std::fs::read_to_string(&path) {
            // on garde la seconde moitié, en coupant sur une frontière de caractère (le texte contient des accents)
            let cut = text.char_indices().map(|(i, _)| i).find(|&i| i >= text.len() / 2).unwrap_or(text.len());
            let _ = std::fs::write(&path, text[cut..].split_once('\n').map_or("", |(_, rest)| rest));
        }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} UTC  {msg}", utc(now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_seconds_become_calendar_dates() {
        assert_eq!(utc(0), "1970-01-01 00:00:00");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00:00");
        assert_eq!(utc(1_796_148_341), "2026-12-01 18:05:41");
    }

    #[test]
    fn log_appends_lines_and_stays_small() {
        let dir = std::env::temp_dir().join(format!("mc-startlog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        note(&dir, "un");
        note(&dir, "deux");
        let text = std::fs::read_to_string(dir.join("startup.log")).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.lines().next().unwrap().ends_with("UTC  un"));
        for i in 0..2000 {
            note(&dir, &format!("ligne de remplissage numéro {i} pour dépasser la limite de taille du journal"));
        }
        assert!(std::fs::metadata(dir.join("startup.log")).unwrap().len() < 2 * MAX_BYTES);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trimming_never_cuts_inside_an_accented_character() {
        let dir = std::env::temp_dir().join(format!("mc-startlog-utf8-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // chaque ligne est faite de caractères de 2 et 3 octets : le milieu du fichier tombe très souvent dans l'un d'eux
        for i in 0..1500 {
            note(&dir, &format!("éàèù€ œ ñ {i} éàèù€ œ ñ éàèù€ œ ñ éàèù€ œ ñ"));
        }
        let text = std::fs::read_to_string(dir.join("startup.log")).unwrap();
        assert!(text.lines().count() > 10);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
