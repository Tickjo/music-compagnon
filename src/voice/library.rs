//! Bibliothèque du bot : dossiers et fichiers audio choisis par l'utilisateur. Un dossier = une playlist.
//!
//! Seuls des fichiers locaux d'un format audio reconnu sont acceptés : jamais d'adresse web, jamais un service de streaming.

use super::queue::Entry;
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

/// Titre, artiste et durée lus dans le fichier (balises) ; à défaut, le nom du fichier. Ne plante jamais : un fichier illisible
/// donne simplement l'entrée de base.
pub fn read_meta(p: &Path) -> Entry {
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::{MetadataOptions, StandardTagKey};
    use symphonia::core::probe::Hint;
    let mut e = entry_from_path(p);
    let Ok(file) = std::fs::File::open(p) else { return e };
    let mut hint = Hint::new();
    if let Some(ext) = p.extension().and_then(|x| x.to_str()) {
        hint.with_extension(ext);
    }
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let Ok(mut probed) = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()) else { return e };
    let mut apply = |rev: &symphonia::core::meta::MetadataRevision| {
        for t in rev.tags() {
            let v = t.value.to_string();
            let v = v.trim_matches(|c: char| c.is_whitespace() || c == '\0');
            if v.is_empty() {
                continue;
            }
            match t.std_key {
                Some(StandardTagKey::TrackTitle) => e.title = v.chars().take(200).collect(),
                Some(StandardTagKey::Artist) => e.artist = v.chars().take(200).collect(),
                _ => {}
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
    if let Some(t) = probed.format.default_track()
        && let (Some(n), Some(rate)) = (t.codec_params.n_frames, t.codec_params.sample_rate)
            && rate > 0 {
                e.duration = Some(n as f64 / rate as f64);
            }
    e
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
}
