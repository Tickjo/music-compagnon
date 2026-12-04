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

pub struct LogWriter(LogBuf);

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        for l in String::from_utf8_lossy(buf).lines() {
            if !l.trim().is_empty() {
                self.0.push(l.to_string());
            }
        }
        let _ = std::io::stderr().write_all(buf); // sans console (Windows), l'erreur est ignorée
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
