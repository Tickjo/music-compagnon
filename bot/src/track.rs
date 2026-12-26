//! Piste audio en mémoire, éventuellement encore en cours de réception : le bot peut commencer à la jouer dès les premières secondes
//! reçues, le reste arrive pendant l'écoute (l'envoi va bien plus vite que la lecture).

use bytes::Bytes;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// Attente maximale de la suite d'une piste en cours de réception : au-delà, elle est considérée comme coupée (la lecture s'arrête
/// au lieu de bloquer le bot).
const STALL: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Inner {
    data: Vec<u8>,
    closed: bool,
    /// Copie partagée, faite une fois la piste entière.
    whole: Option<Bytes>,
}

#[derive(Default)]
pub struct Track {
    inner: Mutex<Inner>,
    more: Condvar,
}

impl Track {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn len(&self) -> usize {
        let i = self.lock();
        i.whole.as_ref().map_or(i.data.len(), Bytes::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn push(&self, part: &[u8]) {
        let mut i = self.lock();
        if !i.closed {
            i.data.extend_from_slice(part);
        }
        self.more.notify_all();
    }

    /// Plus rien n'arrivera (piste complète, ou envoi abandonné).
    pub fn close(&self) {
        self.lock().closed = true;
        self.more.notify_all();
    }

    /// La piste entière, si la réception est terminée.
    pub fn whole(&self) -> Option<Bytes> {
        let mut i = self.lock();
        if !i.closed {
            return None;
        }
        if i.whole.is_none() {
            i.whole = Some(Bytes::from(std::mem::take(&mut i.data)));
        }
        i.whole.clone()
    }

    /// Ce qui est reçu à cet instant.
    pub fn received(&self) -> Bytes {
        let i = self.lock();
        i.whole.clone().unwrap_or_else(|| Bytes::copy_from_slice(&i.data))
    }

    /// Lecteur qui attend la suite tant que la piste n'est pas terminée.
    pub fn reader(self: &Arc<Self>) -> Reader {
        Reader { track: self.clone(), pos: 0 }
    }
}

pub struct Reader {
    track: Arc<Track>,
    pos: usize,
}

impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let mut i = self.track.lock();
        loop {
            let data: &[u8] = i.whole.as_deref().unwrap_or(&i.data);
            if self.pos < data.len() {
                let n = out.len().min(data.len() - self.pos);
                out[..n].copy_from_slice(&data[self.pos..self.pos + n]);
                self.pos += n;
                return Ok(n);
            }
            if i.closed {
                return Ok(0);
            }
            let (guard, wait) = self.track.more.wait_timeout(i, STALL).unwrap_or_else(|e| e.into_inner());
            i = guard;
            if wait.timed_out() && !i.closed && self.pos >= i.data.len() {
                i.closed = true;
            }
        }
    }
}

impl Seek for Reader {
    fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}
