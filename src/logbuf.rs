//! Journal en mémoire (affiché dans l'onglet « Journal » de l'interface : plus besoin de terminal).
//! Ne contient jamais de jeton : aucun code de l'application n'en journalise.

use crate::LockExt as _;
use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Arc, Mutex};
use tracing_subscriber::fmt::MakeWriter;

const MAX_LINES: usize = 500;

#[derive(Clone, Default)]
pub struct LogBuf(Arc<Mutex<VecDeque<String>>>);

impl LogBuf {
    pub fn lines(&self) -> Vec<String> {
        self.0.relock().iter().cloned().collect()
    }
    fn push(&self, l: String) {
        let mut g = self.0.relock();
        if g.len() >= MAX_LINES {
            g.pop_front();
        }
        g.push_back(l);
    }
}

/// Traduit le message d'une ligne du journal (`horodatage  NIVEAU cible: message`) selon la langue de l'application.
/// Les lignes restent stockées en français : le changement de langue s'applique donc aussi aux lignes déjà écrites.
pub fn localize(line: &str) -> String {
    if crate::i18n::get() == crate::i18n::Lang::Fr {
        return line.to_string();
    }
    match line.split_once(": ") {
        Some((head, msg)) if head.contains("::") || head.split_whitespace().count() >= 2 => format!("{head}: {}", crate::i18n::tr(msg)),
        _ => crate::i18n::tr(line),
    }
}

pub struct LogWriter(LogBuf);

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        for l in String::from_utf8_lossy(buf).lines() {
            if !l.trim().is_empty() {
                self.0.push(l.to_string());
            }
        }
        let _ = std::io::stderr().write_all(localize(&String::from_utf8_lossy(buf)).as_bytes()); // sans console (Windows), l'erreur est ignorée
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for LogBuf {
    type Writer = LogWriter;
    fn make_writer(&'a self) -> LogWriter {
        LogWriter(self.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_lines_follow_the_language() {
        let l = "2026-12-15T10:00:00.123456Z  INFO music_compagnon::manager: Discord démarré";
        crate::i18n::set(crate::i18n::Lang::En);
        assert_eq!(localize(l), "2026-12-15T10:00:00.123456Z  INFO music_compagnon::manager: Discord started");
        let l = "2026-12-15T10:00:00Z  INFO music_compagnon::discord::presence: 🎵 statut mis à jour : Feel It — Tickjo [Deezer]";
        assert!(localize(l).ends_with("status updated: Feel It — Tickjo [Deezer]"), "{}", localize(l));
        assert_eq!(localize("x  WARN a::b: message inconnu"), "x  WARN a::b: message inconnu");
        crate::i18n::set(crate::i18n::Lang::Fr);
        assert_eq!(localize("x  INFO a::b: Discord démarré"), "x  INFO a::b: Discord démarré");
    }
}
