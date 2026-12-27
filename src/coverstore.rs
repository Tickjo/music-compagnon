//! Pochettes de la musique locale : préparées dès l'ajout d'un dossier et gardées sur le disque (`covers/`), pour s'afficher tout de
//! suite ensuite. Image intégrée au fichier d'abord ; à défaut, pochette cherchée en ligne (comme à la lecture : artiste et titre
//! seulement, iTunes puis Deezer), à un rythme modéré.

use crate::LockExt as _;
use crate::audiolib::{Library, read_tags};
use crate::local::CoverLookup;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Une recherche en ligne infructueuse n'est pas retentée avant ce délai.
const RETRY: Duration = Duration::from_secs(7 * 24 * 3600);
/// Écart entre deux recherches en ligne (les services publics limitent les demandes).
const PAUSE: Duration = Duration::from_secs(3);

/// Nom du fichier en cache : dépend du chemin, de la taille et de la date du fichier audio.
fn key(path: &Path) -> Option<String> {
    let m = std::fs::metadata(path).ok()?;
    let when = m.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let mut h = Sha256::new();
    h.update(path.to_string_lossy().as_bytes());
    h.update(m.len().to_le_bytes());
    h.update(when.to_le_bytes());
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Identifiant court de la pochette préparée d'un fichier, à donner à un ami (il ne révèle rien du chemin).
pub fn share_id(path: &Path) -> Option<String> {
    let k = key(path)?;
    crate::cover::cache_read(&k)?;
    Some(k[..16].to_string())
}

/// Vignette JPEG de la pochette d'un fichier, assez petite pour tenir dans un message du bot.
pub fn thumbnail(path: &Path) -> Option<Vec<u8>> {
    let img = image::load_from_memory(&cached(path)?).ok()?.thumbnail(40, 40).to_rgb8();
    [70, 40].into_iter().find_map(|quality| {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&img).ok()?;
        (out.len() <= 2600).then_some(out)
    })
}

/// Image en cache du fichier, si elle a déjà été préparée.
pub fn cached(path: &Path) -> Option<Vec<u8>> {
    crate::cover::cache_read(&key(path)?)
}

#[derive(Default)]
pub struct CoverStore {
    dir: PathBuf,
    urls: Mutex<HashMap<PathBuf, String>>,
    done: AtomicUsize,
    total: AtomicUsize,
}

impl CoverStore {
    pub fn new(data: &Path) -> Arc<CoverStore> {
        let dir = data.join("covers");
        crate::cover::set_cache_dir(&dir);
        Arc::new(CoverStore { dir, ..CoverStore::default() })
    }

    /// Adresse interne de la pochette d'un fichier (pour l'affichage).
    pub fn url(&self, path: &Path) -> Option<String> {
        self.urls.relock().get(path).cloned()
    }

    /// (préparées, à préparer) tant qu'un chargement est en cours.
    pub fn progress(&self) -> Option<(usize, usize)> {
        let (done, total) = (self.done.load(Ordering::SeqCst), self.total.load(Ordering::SeqCst));
        (done < total).then_some((done, total))
    }

    /// Surveille la bibliothèque et prépare les pochettes de tout ce qui y est ajouté.
    pub fn watch(self: &Arc<Self>, rt: &tokio::runtime::Handle, library: Arc<Library>, lookup: CoverLookup) {
        let me = Arc::downgrade(self);
        rt.spawn(async move {
            let mut seen = Vec::new();
            loop {
                let Some(me) = me.upgrade() else { return };
                let tracks = all_tracks(&library);
                if tracks != seen {
                    seen = tracks.clone();
                    me.prepare(&tracks, &library, &lookup, PAUSE).await;
                }
                drop(me);
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });
    }

    fn file(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.jpg"))
    }

    fn ready(&self, path: &Path, key: &str) {
        self.urls.relock().insert(path.to_path_buf(), crate::cover::cache_url(key));
    }

    fn save(&self, key: &str, cover: &crate::cover::Cover) -> bool {
        let Some(rgba) = image::RgbaImage::from_raw(cover.width as u32, cover.height as u32, cover.rgba.clone()) else { return false };
        let rgb = image::DynamicImage::ImageRgba8(rgba).to_rgb8();
        let mut out = std::io::Cursor::new(Vec::new());
        if rgb.write_to(&mut out, image::ImageFormat::Jpeg).is_err() {
            return false;
        }
        let _ = std::fs::create_dir_all(&self.dir);
        // écrit à côté puis renommé : jamais d'image à moitié écrite
        let tmp = self.dir.join(format!("{key}.tmp"));
        std::fs::write(&tmp, out.into_inner()).and_then(|()| std::fs::rename(&tmp, self.file(key))).is_ok()
    }

    async fn prepare(self: &Arc<Self>, tracks: &[PathBuf], library: &Arc<Library>, lookup: &CoverLookup, pause: Duration) {
        // déjà en cache : repris sans rien afficher
        let todo: Vec<(PathBuf, String)> = {
            let (me, tracks) = (self.clone(), tracks.to_vec());
            tokio::task::spawn_blocking(move || {
                let mut todo = Vec::new();
                for p in tracks {
                    let Some(k) = key(&p) else { continue };
                    if me.file(&k).is_file() {
                        me.ready(&p, &k);
                    } else if !std::fs::metadata(me.dir.join(format!("{k}.none"))).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < RETRY)) {
                        todo.push((p, k));
                    }
                }
                todo
            })
            .await
            .unwrap_or_default()
        };
        self.done.store(0, Ordering::SeqCst);
        self.total.store(todo.len(), Ordering::SeqCst);
        // 1. les images intégrées, rapides
        let mut missing = Vec::new();
        for (path, k) in todo {
            let (me, p, k2) = (self.clone(), path.clone(), k.clone());
            let found = tokio::task::spawn_blocking(move || {
                let tags = read_tags(&p);
                let saved = tags.cover.as_deref().and_then(|b| crate::cover::decode(b).ok()).is_some_and(|c| me.save(&k2, &c));
                if saved {
                    me.ready(&p, &k2);
                    None
                } else {
                    Some((tags.artist, tags.title, tags.album))
                }
            })
            .await
            .unwrap_or_default();
            match found {
                Some(t) => missing.push((path, k, t)),
                None => {
                    self.done.fetch_add(1, Ordering::SeqCst);
                }
            }
        }
        // 2. les autres, en ligne : une seule recherche par album
        let mut albums: HashMap<(String, String), Option<String>> = HashMap::new();
        for (path, k, (artist, title, album)) in missing {
            if all_tracks(library) != tracks {
                break; // la bibliothèque a changé : on repart de la nouvelle liste
            }
            let group = (!album.is_empty()).then(|| (artist.clone(), album));
            if let Some(known) = group.as_ref().and_then(|g| albums.get(g)) {
                if let Some(src) = known
                    && std::fs::copy(self.file(src), self.file(&k)).is_ok()
                {
                    self.ready(&path, &k);
                }
            } else {
                let mut found = false;
                if !title.is_empty()
                    && let Some(url) = lookup(artist, title).await
                    && let Ok(cover) = crate::cover::fetch(&url).await
                {
                    found = self.save(&k, &cover);
                }
                if found {
                    self.ready(&path, &k);
                } else {
                    let _ = std::fs::create_dir_all(&self.dir);
                    let _ = std::fs::write(self.dir.join(format!("{k}.none")), b"");
                }
                if let Some(g) = group {
                    albums.insert(g, found.then_some(k));
                }
                tokio::time::sleep(pause).await;
            }
            self.done.fetch_add(1, Ordering::SeqCst);
        }
        self.total.store(0, Ordering::SeqCst);
    }
}

fn all_tracks(library: &Library) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    (0..=library.files_index()).flat_map(|i| library.tracks(i)).filter(|p| seen.insert(p.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audiolib::tests::{tmp_dir, write_wav};

    /// Chaque titre importé a son résultat en cache (image ou « introuvable »), la recherche en ligne n'est pas refaite et une image
    /// déjà préparée est reprise telle quelle.
    #[tokio::test]
    async fn covers_are_prepared_once_and_kept_on_disk() {
        let data = tmp_dir("coverstore");
        let music = data.join("musique");
        std::fs::create_dir_all(&music).unwrap();
        write_wav(&music.join("a.wav"), 1, Some(("Titre", "Artiste")));
        write_wav(&music.join("b.wav"), 1, None);
        let lib = Library::load(&data);
        lib.add_path(music.to_str().unwrap()).unwrap();
        let store = CoverStore::new(&data);
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let lookup: CoverLookup = Arc::new(move |_, _| {
            count.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { None })
        });
        let tracks = all_tracks(&lib);
        store.prepare(&tracks, &lib, &lookup, Duration::ZERO).await;
        assert_eq!((asked.load(Ordering::SeqCst), store.progress()), (2, None));
        store.prepare(&tracks, &lib, &lookup, Duration::ZERO).await;
        assert_eq!(asked.load(Ordering::SeqCst), 2, "pas de nouvelle recherche");
        // une image présente en cache est proposée à l'affichage et au lecteur
        let k = key(&tracks[0]).unwrap();
        let cover = crate::cover::Cover { width: 2, height: 2, rgba: vec![200; 16] };
        assert!(store.save(&k, &cover));
        store.prepare(&tracks, &lib, &lookup, Duration::ZERO).await;
        assert_eq!(store.url(&tracks[0]), Some(crate::cover::cache_url(&k)));
        assert!(cached(&tracks[0]).is_some() && cached(&tracks[1]).is_none());
        let _ = std::fs::remove_dir_all(data);
    }
}
