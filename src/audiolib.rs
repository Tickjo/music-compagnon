//! Bibliothèque audio (bot Discord et plateforme « Fichier local ») : dossiers et fichiers choisis par l'utilisateur. Un dossier = une playlist.
//!
//! Seuls des fichiers locaux d'un format audio reconnu sont acceptés : jamais d'adresse web, jamais un service de streaming.

use crate::voice::queue::Entry;
use std::path::{Path, PathBuf};

/// Formats lus (ceux que le décodeur embarqué sait décoder).
pub const EXTENSIONS: [&str; 9] = ["mp3", "flac", "ogg", "oga", "wav", "m4a", "aac", "mp4", "alac"];
/// Garde-fous : profondeur des sous-dossiers, nombre de fichiers par dossier, taille maximale d'un fichier.
const MAX_DEPTH: usize = 4;
pub const MAX_FILES: usize = 5000;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

pub fn has_audio_extension(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Un fichier acceptable : ordinaire (pas un lien, pas un périphérique), de taille raisonnable, d'un format audio connu.
pub fn is_playable_file(p: &Path) -> bool {
    has_audio_extension(p) && std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && m.len() > 0 && m.len() <= MAX_FILE_BYTES)
}

/// Texte saisi ou déposé → chemin : refuse les adresses web et les chemins relatifs.
pub fn parse_user_path(raw: &str) -> Result<PathBuf, &'static str> {
    let t = raw.trim().trim_matches('"').trim();
    if t.is_empty() {
        return Err("chemin vide");
    }
    let lower = t.to_ascii_lowercase();
    if lower.contains("://") || lower.starts_with("www.") {
        return Err("seuls les fichiers de ton ordinateur sont acceptés (pas d'adresse web)");
    }
    let p = PathBuf::from(t);
    if !p.is_absolute() {
        return Err("indique le chemin complet du dossier ou du fichier");
    }
    Ok(p)
}

/// Fichiers audio d'un dossier (récursif, trié, sans suivre les liens), jusqu'à `MAX_FILES`.
pub fn scan_folder(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut items: Vec<_> = rd.filter_map(Result::ok).collect();
        items.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
        for e in items {
            if out.len() >= MAX_FILES {
                return;
            }
            let p = e.path();
            let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
            if m.is_dir() {
                if depth < MAX_DEPTH {
                    walk(&p, depth + 1, out);
                }
            } else if is_playable_file(&p) {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, 0, &mut out);
    out
}

pub fn entry_from_path(p: &Path) -> Entry {
    Entry { path: p.to_path_buf(), title: p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "?".into()), artist: String::new(), duration: None }
}

/// Tout ce qu'on sait d'un fichier audio : balises, durée, pochette intégrée, paroles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Option<f64>,
    /// Image de la pochette intégrée (octets bruts : jpeg ou png).
    pub cover: Option<Vec<u8>>,
    /// Paroles au format LRC (horodatées) : fichier `.lrc` voisin, sinon paroles synchronisées intégrées.
    pub lrc: Option<String>,
}

const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;
const MAX_LYRICS_BYTES: usize = 256 * 1024;

/// Lit les balises d'un fichier. Ne plante jamais : un fichier illisible donne seulement le nom du fichier comme titre.
/// Sans balises, un nom de fichier « Artiste - Titre » donne l'artiste et le titre (utile pour chercher les paroles et la pochette),
/// et un numéro de piste devant le titre (« 03 - Titre ») est retiré.
pub fn read_tags(p: &Path) -> Tags {
    let mut t = read_raw_tags(p);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if t.artist.is_empty() && t.title == stem {
        guess_from_name(&mut t);
    }
    t
}

fn guess_from_name(t: &mut Tags) {
    let name = t.title.clone();
    let Some((left, right)) = name.split_once(" - ") else { return };
    let (left, right) = (left.trim(), right.trim());
    if left.is_empty() || right.is_empty() {
        return;
    }
    if left.chars().all(|c| c.is_ascii_digit() || c == '.') {
        t.title = right.to_string();
    } else {
        t.artist = left.chars().take(200).collect();
        t.title = right.chars().take(200).collect();
    }
}

fn read_raw_tags(p: &Path) -> Tags {
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::{MetadataOptions, StandardTagKey, StandardVisualKey};
    use symphonia::core::probe::Hint;
    let mut t = Tags { title: p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "?".into()), ..Tags::default() };
    t.lrc = sidecar_lrc(p);
    let Ok(file) = std::fs::File::open(p) else { return t };
    let mut hint = Hint::new();
    if let Some(ext) = p.extension().and_then(|x| x.to_str()) {
        hint.with_extension(ext);
    }
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let Ok(mut probed) = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()) else { return t };
    let mut embedded_lyrics: Option<String> = None;
    let mut cover_rank = 0u8;
    let mut apply = |rev: &symphonia::core::meta::MetadataRevision| {
        for tag in rev.tags() {
            let v = tag.value.to_string();
            let v = v.trim_matches(|c: char| c.is_whitespace() || c == '\0');
            if v.is_empty() {
                continue;
            }
            match tag.std_key {
                Some(StandardTagKey::TrackTitle) => t.title = v.chars().take(200).collect(),
                Some(StandardTagKey::Artist) => t.artist = v.chars().take(200).collect(),
                Some(StandardTagKey::Album) => t.album = v.chars().take(200).collect(),
                Some(StandardTagKey::Lyrics) if v.len() <= MAX_LYRICS_BYTES => embedded_lyrics = Some(v.to_string()),
                _ => {}
            }
        }
        for vis in rev.visuals() {
            // pochette de face de préférence ; à défaut la première image
            let rank = if vis.usage == Some(StandardVisualKey::FrontCover) { 2 } else { 1 };
            if rank > cover_rank && !vis.data.is_empty() && vis.data.len() <= MAX_COVER_BYTES {
                t.cover = Some(vis.data.to_vec());
                cover_rank = rank;
            }
        }
    };
    if let Some(m) = probed.metadata.get()
        && let Some(r) = m.current() {
            apply(r);
        }
    if let Some(r) = probed.format.metadata().current() {
        apply(r);
    }
    if let Some(track) = probed.format.default_track()
        && let (Some(n), Some(rate)) = (track.codec_params.n_frames, track.codec_params.sample_rate)
            && rate > 0 {
                t.duration = Some(n as f64 / rate as f64);
            }
    // Paroles intégrées : seulement si elles sont horodatées (sinon elles ne peuvent pas défiler en rythme).
    if t.lrc.is_none()
        && let Some(l) = embedded_lyrics
            && !crate::lyrics::parse_lrc(&l).is_empty() {
                t.lrc = Some(l);
            }
    t
}

/// Fichier `.lrc` du même nom, à côté du fichier audio (casse libre).
fn sidecar_lrc(p: &Path) -> Option<String> {
    let dir = p.parent()?;
    let stem = p.file_stem()?.to_string_lossy().to_lowercase();
    let found = std::fs::read_dir(dir).ok()?.filter_map(Result::ok).find(|e| {
        let n = e.path();
        n.extension().is_some_and(|x| x.eq_ignore_ascii_case("lrc")) && n.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == stem)
    })?;
    let md = std::fs::symlink_metadata(found.path()).ok()?;
    if !md.is_file() || md.len() as usize > MAX_LYRICS_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(found.path()).ok()?;
    (!crate::lyrics::parse_lrc(&text).is_empty()).then_some(text)
}

/// Titre, artiste et durée lus dans le fichier (balises) ; à défaut, le nom du fichier. Ne plante jamais.
pub fn read_meta(p: &Path) -> Entry {
    let t = read_tags(p);
    Entry { path: p.to_path_buf(), title: t.title, artist: t.artist, duration: t.duration }
}

/// Une playlist = un dossier de la bibliothèque.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistInfo {
    pub name: String,
    pub path: String,
    pub tracks: usize,
    /// Le dossier n'existe plus.
    pub missing: bool,
}

pub const MAX_FOLDERS: usize = 50;
pub const MAX_SINGLE_FILES: usize = 500;

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct LibraryFile {
    folders: Vec<String>,
    files: Vec<String>,
}

#[derive(Default)]
struct LibraryInner {
    folders: Vec<String>,
    files: Vec<String>,
    /// Pistes de chaque dossier (même ordre que `folders`), puis celles des fichiers isolés.
    scanned: Vec<Vec<PathBuf>>,
}

/// Les dossiers et fichiers audio de l'utilisateur, partagés par la plateforme « Fichier local » et le bot Discord : on les choisit
/// une seule fois, ils sont mémorisés pour les fois suivantes (`library.json`, aucun secret).
pub struct Library {
    file: PathBuf,
    inner: std::sync::Mutex<LibraryInner>,
}

impl Library {
    /// Charge la bibliothèque enregistrée (sans la parcourir : voir [`Library::rescan`]).
    pub fn load(dir: &Path) -> std::sync::Arc<Library> {
        let file = dir.join("library.json");
        let saved: LibraryFile = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let lib = Library { file, inner: std::sync::Mutex::new(LibraryInner { folders: saved.folders, files: saved.files, scanned: vec![] }) };
        lib.sanitize();
        std::sync::Arc::new(lib)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, LibraryInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn sanitize(&self) {
        let mut g = self.lock();
        let dedup = |v: &mut Vec<String>, max: usize| {
            let mut seen = std::collections::HashSet::new();
            v.retain(|p| !p.is_empty() && p.len() < 1024 && seen.insert(p.clone()));
            v.truncate(max);
        };
        dedup(&mut g.folders, MAX_FOLDERS);
        dedup(&mut g.files, MAX_SINGLE_FILES);
    }

    fn save(&self) {
        let g = self.lock();
        let data = LibraryFile { folders: g.folders.clone(), files: g.files.clone() };
        if let Err(e) = crate::config::write_private(&self.file, &serde_json::to_string_pretty(&data).unwrap_or_default()) {
            tracing::warn!("bibliothèque audio non enregistrée : {e}");
        }
    }

    /// Reprend les dossiers d'une ancienne version (réglages du bot Discord) sans doublon.
    pub fn migrate_from(&self, folders: &[String], files: &[String]) {
        if folders.is_empty() && files.is_empty() {
            return;
        }
        {
            let mut g = self.lock();
            for f in folders {
                if !g.folders.contains(f) {
                    g.folders.push(f.clone());
                }
            }
            for f in files {
                if !g.files.contains(f) {
                    g.files.push(f.clone());
                }
            }
        }
        self.sanitize();
        self.save();
        self.rescan();
    }

    /// Ajoute un dossier (playlist) ou un fichier saisi ou déposé. Refus clair sinon.
    pub fn add_path(&self, raw: &str) -> Result<(), String> {
        let p = parse_user_path(raw).map_err(String::from)?;
        let meta = std::fs::symlink_metadata(&p).map_err(|_| "ce chemin n'existe pas".to_string())?;
        let s = p.to_string_lossy().into_owned();
        if meta.is_dir() {
            if scan_folder(&p).is_empty() {
                return Err("aucun fichier audio (mp3, flac, ogg, wav, m4a, aac) dans ce dossier".into());
            }
            let mut g = self.lock();
            if g.folders.len() >= MAX_FOLDERS && !g.folders.contains(&s) {
                return Err("trop de dossiers : retire-en un d'abord".into());
            }
            if !g.folders.contains(&s) {
                g.folders.push(s);
            }
        } else if is_playable_file(&p) {
            let mut g = self.lock();
            if g.files.len() >= MAX_SINGLE_FILES && !g.files.contains(&s) {
                return Err("trop de fichiers isolés : retire-en un d'abord".into());
            }
            if !g.files.contains(&s) {
                g.files.push(s);
            }
        } else {
            return Err("ce n'est pas un fichier audio reconnu (mp3, flac, ogg, wav, m4a, aac)".into());
        }
        self.save();
        self.rescan();
        Ok(())
    }

    pub fn remove_folder(&self, index: usize) {
        {
            let mut g = self.lock();
            if index < g.folders.len() {
                g.folders.remove(index);
            }
        }
        self.save();
        self.rescan();
    }

    pub fn clear_files(&self) {
        self.lock().files.clear();
        self.save();
        self.rescan();
    }

    /// Reparcourt les dossiers (les nouveaux fichiers apparaissent, les supprimés disparaissent).
    pub fn rescan(&self) {
        let (folders, files) = {
            let g = self.lock();
            (g.folders.clone(), g.files.clone())
        };
        let mut lists: Vec<Vec<PathBuf>> = folders.iter().map(|f| scan_folder(Path::new(f))).collect();
        lists.push(files.iter().map(PathBuf::from).filter(|p| is_playable_file(p)).collect());
        let mut g = self.lock();
        // la bibliothèque a pu changer pendant le parcours : on ne garde le résultat que s'il correspond encore
        if g.folders == folders && g.files == files {
            g.scanned = lists;
        }
    }

    pub fn playlists(&self) -> Vec<PlaylistInfo> {
        let g = self.lock();
        g.folders
            .iter()
            .enumerate()
            .map(|(i, f)| PlaylistInfo {
                name: playlist_name(Path::new(f)),
                path: f.clone(),
                tracks: g.scanned.get(i).map_or(0, Vec::len),
                missing: !Path::new(f).is_dir(),
            })
            .collect()
    }

    pub fn single_files(&self) -> usize {
        self.lock().files.len()
    }

    /// Pistes de la playlist `index` ; `index == nombre de dossiers` désigne les fichiers isolés.
    pub fn tracks(&self, index: usize) -> Vec<PathBuf> {
        self.lock().scanned.get(index).cloned().unwrap_or_default()
    }

    /// Numéro de la « playlist » des fichiers isolés.
    pub fn files_index(&self) -> usize {
        self.lock().folders.len()
    }

    pub fn is_empty(&self) -> bool {
        let g = self.lock();
        g.folders.is_empty() && g.files.is_empty()
    }
}

/// Nom d'affichage d'une playlist (le dossier).
pub fn playlist_name(dir: &Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dir.display().to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Écrit un WAV valide (PCM 16 bits mono 8 kHz, silence) de `secs` secondes, avec balises INFO facultatives.
    pub fn write_wav(path: &Path, secs: u32, tags: Option<(&str, &str)>) {
        let rate = 8000u32;
        let data_len = rate * 2 * secs;
        let mut info = Vec::new();
        if let Some((title, artist)) = tags {
            let mut body = b"INFO".to_vec();
            for (id, v) in [(b"INAM", title), (b"IART", artist)] {
                let mut s = v.as_bytes().to_vec();
                s.push(0);
                if s.len() % 2 == 1 {
                    s.push(0);
                }
                body.extend_from_slice(id);
                body.extend_from_slice(&(s.len() as u32).to_le_bytes());
                body.extend_from_slice(&s);
            }
            info.extend_from_slice(b"LIST");
            info.extend_from_slice(&(body.len() as u32).to_le_bytes());
            info.extend_from_slice(&body);
        }
        let mut f = Vec::new();
        f.extend_from_slice(b"RIFF");
        f.extend_from_slice(&(4 + 24 + info.len() as u32 + 8 + data_len).to_le_bytes());
        f.extend_from_slice(b"WAVEfmt ");
        f.extend_from_slice(&16u32.to_le_bytes());
        f.extend_from_slice(&1u16.to_le_bytes()); // PCM
        f.extend_from_slice(&1u16.to_le_bytes()); // mono
        f.extend_from_slice(&rate.to_le_bytes());
        f.extend_from_slice(&(rate * 2).to_le_bytes());
        f.extend_from_slice(&2u16.to_le_bytes());
        f.extend_from_slice(&16u16.to_le_bytes());
        f.extend_from_slice(&info);
        f.extend_from_slice(b"data");
        f.extend_from_slice(&data_len.to_le_bytes());
        f.extend(std::iter::repeat_n(0u8, data_len as usize));
        std::fs::write(path, f).unwrap();
    }

    pub fn tmp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mc-lib-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn user_paths_refuse_web_addresses_and_relative_paths() {
        assert!(parse_user_path("https://www.youtube.com/watch?v=x").is_err());
        assert!(!parse_user_path("open.spotify.com/track/1").is_ok());
        assert!(parse_user_path("www.deezer.com/fr").is_err());
        assert!(parse_user_path("").is_err());
        assert!(parse_user_path("musique/dossier").is_err());
        // un chemin complet avec guillemets et espaces (collé depuis l'Explorateur) est accepté, sur chaque système
        let abs = std::env::temp_dir().join("Musique");
        assert_eq!(parse_user_path(&format!("  \"{}\"  ", abs.display())).unwrap(), abs);
    }

    #[test]
    fn only_real_audio_files_are_accepted() {
        let d = tmp_dir("accept");
        write_wav(&d.join("a.WAV"), 1, None);
        std::fs::write(d.join("note.txt"), "x").unwrap();
        std::fs::write(d.join("vide.mp3"), "").unwrap();
        assert!(is_playable_file(&d.join("a.WAV")), "extension en majuscules");
        assert!(!is_playable_file(&d.join("note.txt")));
        assert!(!is_playable_file(&d.join("vide.mp3")), "fichier vide");
        assert!(!is_playable_file(&d.join("absent.mp3")));
        assert!(!is_playable_file(&d), "un dossier n'est pas un fichier");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(d.join("a.WAV"), d.join("lien.wav")).unwrap();
            assert!(!is_playable_file(&d.join("lien.wav")), "les liens ne sont pas suivis");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn scanning_is_recursive_sorted_bounded_and_ignores_other_files() {
        let d = tmp_dir("scan");
        std::fs::create_dir_all(d.join("sous/dossier")).unwrap();
        write_wav(&d.join("b.wav"), 1, None);
        write_wav(&d.join("A.wav"), 1, None);
        write_wav(&d.join("sous/c.wav"), 1, None);
        write_wav(&d.join("sous/dossier/d.wav"), 1, None);
        std::fs::write(d.join("image.png"), "x").unwrap();
        let found: Vec<String> = scan_folder(&d).iter().map(|p| p.strip_prefix(&d).unwrap().to_string_lossy().replace('\\', "/")).collect();
        assert_eq!(found, ["A.wav", "b.wav", "sous/c.wav", "sous/dossier/d.wav"]);
        // profondeur limitée
        let mut deep = d.join("p");
        for i in 0..8 {
            deep = deep.join(format!("n{i}"));
        }
        std::fs::create_dir_all(&deep).unwrap();
        write_wav(&deep.join("trop-profond.wav"), 1, None);
        assert!(!scan_folder(&d).iter().any(|p| p.ends_with("trop-profond.wav")));
        assert!(scan_folder(&d.join("absent")).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn metadata_comes_from_the_tags_then_the_file_name() {
        let d = tmp_dir("meta");
        write_wav(&d.join("fichier.wav"), 3, Some(("Mon titre", "Mon artiste")));
        let e = read_meta(&d.join("fichier.wav"));
        assert_eq!((e.title.as_str(), e.artist.as_str()), ("Mon titre", "Mon artiste"));
        assert!((e.duration.unwrap() - 3.0).abs() < 0.01, "{:?}", e.duration);
        write_wav(&d.join("sans-balises.wav"), 1, None);
        let e = read_meta(&d.join("sans-balises.wav"));
        assert_eq!(e.title, "sans-balises");
        assert!(e.artist.is_empty());
        // illisible ou absent : l'entrée de base, jamais de plantage
        std::fs::write(d.join("faux.mp3"), vec![7u8; 5000]).unwrap();
        assert_eq!(read_meta(&d.join("faux.mp3")).title, "faux");
        assert_eq!(read_meta(&d.join("absent.mp3")).title, "absent");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn tags_and_a_sidecar_lrc_file_are_read_and_plain_text_is_ignored() {
        let d = tmp_dir("tags");
        let f = d.join("chanson.wav");
        write_wav(&f, 3, Some(("Titre", "Artiste")));
        let t = read_tags(&f);
        assert_eq!((t.title.as_str(), t.artist.as_str()), ("Titre", "Artiste"));
        assert!(t.duration.is_some_and(|x| (x - 3.0).abs() < 0.2));
        assert!(t.lrc.is_none() && t.cover.is_none());
        std::fs::write(d.join("chanson.lrc"), "texte sans horodatage\nautre ligne\n").unwrap();
        assert!(read_tags(&f).lrc.is_none(), "des paroles sans temps ne servent pas à la synchro");
        std::fs::write(d.join("chanson.lrc"), "[00:01.50]Bonjour\n[00:04.00]Salut\n").unwrap();
        assert!(read_tags(&f).lrc.is_some_and(|l| l.contains("Bonjour")));
        let none = read_tags(&d.join("absent.wav"));
        assert!(none.cover.is_none() && none.lrc.is_none() && none.duration.is_none(), "un fichier absent ne fait pas planter");
    }

    #[test]
    fn the_library_remembers_folders_files_and_migrates_old_bot_settings() {
        let d = tmp_dir("lib");
        let (m1, m2) = (d.join("rock"), d.join("jazz"));
        std::fs::create_dir_all(&m1).unwrap();
        std::fs::create_dir_all(&m2).unwrap();
        write_wav(&m1.join("a.wav"), 1, None);
        write_wav(&m1.join("b.wav"), 1, None);
        write_wav(&m2.join("c.wav"), 1, None);
        let single = d.join("seul.wav");
        write_wav(&single, 1, None);
        let lib = Library::load(&d);
        assert!(lib.is_empty());
        lib.add_path(m1.to_str().unwrap()).unwrap();
        lib.add_path(m2.to_str().unwrap()).unwrap();
        lib.add_path(single.to_str().unwrap()).unwrap();
        assert!(lib.add_path("/chemin/qui/n/existe/pas").is_err());
        lib.rescan();
        let p = lib.playlists();
        assert_eq!(p.iter().map(|x| (x.name.as_str(), x.tracks)).collect::<Vec<_>>(), vec![("rock", 2), ("jazz", 1)]);
        assert_eq!(lib.single_files(), 1);
        assert_eq!(lib.tracks(lib.files_index()).len(), 1);
        // mémorisé pour la prochaine fois
        let again = Library::load(&d);
        again.rescan();
        assert_eq!(again.playlists().len(), 2);
        assert_eq!(again.single_files(), 1);
        again.remove_folder(0);
        again.rescan();
        assert_eq!(again.playlists().iter().map(|x| x.name.clone()).collect::<Vec<_>>(), vec!["jazz".to_string()]);
        again.clear_files();
        assert_eq!(again.single_files(), 0);
        // anciens réglages du bot : repris une fois, sans doublon
        let d2 = tmp_dir("lib2");
        let old = Library::load(&d2);
        old.migrate_from(&[m1.to_string_lossy().into_owned(), m1.to_string_lossy().into_owned()], &[single.to_string_lossy().into_owned()]);
        old.rescan();
        assert_eq!((old.playlists().len(), old.single_files()), (1, 1));
    }

    #[test]
    fn artist_and_title_are_guessed_from_the_file_name_only_without_tags() {
        let d = tmp_dir("guess");
        let a = d.join("Queen - Bohemian Rhapsody.wav");
        write_wav(&a, 1, None);
        let t = read_tags(&a);
        assert_eq!((t.artist.as_str(), t.title.as_str()), ("Queen", "Bohemian Rhapsody"));
        let b = d.join("03 - Chanson.wav");
        write_wav(&b, 1, None);
        let t = read_tags(&b);
        assert_eq!((t.artist.as_str(), t.title.as_str()), ("", "Chanson"));
        let c = d.join("Nom - Fichier.wav");
        write_wav(&c, 1, Some(("Vrai titre", "Vrai artiste")));
        let t = read_tags(&c);
        assert_eq!((t.artist.as_str(), t.title.as_str()), ("Vrai artiste", "Vrai titre"), "les balises priment sur le nom du fichier");
        let e = d.join("sans tiret.wav");
        write_wav(&e, 1, None);
        assert_eq!(read_tags(&e).title, "sans tiret");
    }
}
