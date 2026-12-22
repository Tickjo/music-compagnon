//! Régulateur de volume des fichiers locaux : chaque morceau est mesuré (intensité sonore intégrée, norme EBU R128) puis joué avec
//! un gain qui le ramène vers un niveau commun, comme le font les plateformes de streaming. Un morceau mastérisé très fort est
//! donc baissé, un morceau discret est remonté, sans jamais dépasser la pleine échelle (le gain est borné par le pic du fichier).
//! Les résultats sont mémorisés (`loudness.json`) : un fichier n'est analysé qu'une fois, tant qu'il ne change pas.

use crate::LockExt;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Niveau visé (LUFS) : celui de la plupart des plateformes de streaming.
pub const TARGET_LUFS: f64 = -14.0;
/// Bornes du gain, pour qu'un enregistrement très faible ou très fort ne devienne pas absurde.
pub const MAX_CUT_DB: f64 = -12.0;
pub const MAX_BOOST_DB: f64 = 9.0;
/// Marge sous la pleine échelle quand on remonte un morceau.
const PEAK_MARGIN_DB: f64 = 0.5;
/// Au-delà, on ne mesure que le début du fichier (un mix de plusieurs heures ne doit pas bloquer l'analyse).
const MAX_ANALYSED_SECONDS: f64 = 20.0 * 60.0;
const MAX_ENTRIES: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measure {
    /// Intensité sonore intégrée (LUFS) ; infinie si le fichier est silencieux.
    pub lufs: f64,
    /// Pic d'échantillon, en amplitude linéaire (1.0 = pleine échelle).
    pub peak: f64,
}

/// Gain (dB) qui amène le morceau au niveau visé.
pub fn gain_db(m: Measure) -> f64 {
    if !m.lufs.is_finite() {
        return 0.0; // silence : rien à régler
    }
    let mut g = (TARGET_LUFS - m.lufs).clamp(MAX_CUT_DB, MAX_BOOST_DB);
    if g > 0.0 && m.peak.is_finite() && m.peak > 0.0 {
        let headroom = -20.0 * m.peak.log10() - PEAK_MARGIN_DB;
        g = g.min(headroom.max(0.0));
    }
    g
}

pub fn db_to_linear(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}

/// Mesure un fichier en le décodant en entier (ou ses 20 premières minutes).
pub fn analyze(path: &Path) -> Result<Measure, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = std::fs::File::open(path).map_err(|e| format!("fichier illisible : {e}"))?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|x| x.to_str()) {
        hint.with_extension(ext);
    }
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let probed = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()).map_err(|e| format!("format non pris en charge : {e}"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("aucune piste audio")?;
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|e| format!("codec non pris en charge : {e}"))?;

    let mut meter: Option<ebur128::EbuR128> = None;
    let mut buf: Option<SampleBuffer<f32>> = None;
    let mut frames = 0u64;
    let mut peak = 0.0f64;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(Error::ResetRequired) => break,
            Err(e) => return Err(format!("lecture impossible : {e}")),
        };
        if packet.track_id() != id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(Error::DecodeError(_)) => continue, // une trame abîmée : on continue
            Err(e) => return Err(format!("décodage impossible : {e}")),
        };
        let spec = *decoded.spec();
        let channels = spec.channels.count() as u32;
        if channels == 0 || spec.rate == 0 {
            return Err("flux audio invalide".into());
        }
        if meter.is_none() {
            meter = Some(ebur128::EbuR128::new(channels, spec.rate, ebur128::Mode::I | ebur128::Mode::SAMPLE_PEAK).map_err(|e| format!("mesure impossible : {e}"))?);
        }
        if buf.as_ref().is_none_or(|b| b.capacity() < decoded.capacity() * channels as usize) {
            buf = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        }
        let (Some(m), Some(b)) = (meter.as_mut(), buf.as_mut()) else { continue };
        b.copy_interleaved_ref(decoded);
        let samples = b.samples();
        for s in samples {
            peak = peak.max(f64::from(s.abs()));
        }
        m.add_frames_f32(samples).map_err(|e| format!("mesure impossible : {e}"))?;
        frames += (samples.len() / channels as usize) as u64;
        if frames as f64 / f64::from(spec.rate) > MAX_ANALYSED_SECONDS {
            break;
        }
    }
    let m = meter.ok_or("aucun son dans ce fichier")?;
    let lufs = m.loudness_global().map_err(|e| format!("mesure impossible : {e}"))?;
    Ok(Measure { lufs: if lufs.is_finite() { lufs } else { f64::NEG_INFINITY }, peak })
}

// ---------- mémoire des mesures ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    size: u64,
    /// Date de modification (secondes) : un fichier retouché est mesuré de nouveau.
    mtime: u64,
    gain_db: f64,
}

fn stamp(path: &Path) -> Option<(u64, u64)> {
    let md = std::fs::metadata(path).ok()?;
    let mtime = md.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some((md.len(), mtime))
}

/// Mesures déjà faites + analyses en cours. Partagé entre le lecteur et ses fils d'analyse.
pub struct Loudness {
    file: PathBuf,
    cache: Mutex<HashMap<String, Entry>>,
    inflight: Mutex<HashSet<PathBuf>>,
}

impl Loudness {
    pub fn new(dir: &Path) -> Arc<Self> {
        let file = dir.join("loudness.json");
        let cache = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<HashMap<String, Entry>>(&t).ok()).unwrap_or_default();
        Arc::new(Self { file, cache: Mutex::new(cache), inflight: Mutex::new(HashSet::new()) })
    }

    /// Gain (dB) déjà connu pour ce fichier tel qu'il est maintenant.
    pub fn cached(&self, path: &Path) -> Option<f64> {
        let (size, mtime) = stamp(path)?;
        self.cache.relock().get(path.to_string_lossy().as_ref()).filter(|e| e.size == size && e.mtime == mtime).map(|e| e.gain_db)
    }

    fn store(&self, path: &Path, gain_db: f64) {
        let Some((size, mtime)) = stamp(path) else { return };
        // le verrou est gardé pendant l'écriture : une mesure visible est déjà sur le disque, et deux analyses n'écrivent pas en même temps
        let mut c = self.cache.relock();
        if c.len() >= MAX_ENTRIES {
            c.clear();
        }
        c.insert(path.to_string_lossy().into_owned(), Entry { size, mtime, gain_db });
        let _ = crate::config::write_private(&self.file, &serde_json::to_string(&*c).unwrap_or_default());
    }

    /// Lance l'analyse en arrière-plan si elle n'est pas déjà faite ni en cours (par exemple pour le titre suivant).
    pub fn prefetch(self: &Arc<Self>, path: &Path) {
        if self.cached(path).is_some() || !self.inflight.relock().insert(path.to_path_buf()) {
            return;
        }
        let me = self.clone();
        let p = path.to_path_buf();
        let spawned = std::thread::Builder::new().name("mc-loudness".into()).spawn({
            let p = p.clone();
            let me = me.clone();
            move || {
                // un fichier qui ne se mesure pas est mémorisé sans gain : on ne réessaie pas à chaque lecture
                let g = analyze(&p).map(gain_db).unwrap_or(0.0);
                me.store(&p, g);
                me.inflight.relock().remove(&p);
            }
        });
        if spawned.is_err() {
            me.inflight.relock().remove(&p);
        }
    }

    /// Gain du fichier : tout de suite s'il est connu, sinon lance l'analyse et attend au plus `wait`. `None` = pas encore prêt.
    pub fn gain_within(self: &Arc<Self>, path: &Path, wait: Duration) -> Option<f64> {
        if let Some(g) = self.cached(path) {
            return Some(g);
        }
        self.prefetch(path);
        let end = Instant::now() + wait;
        while Instant::now() < end {
            std::thread::sleep(Duration::from_millis(15));
            if let Some(g) = self.cached(path) {
                return Some(g);
            }
        }
        self.cached(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(lufs: f64, peak: f64) -> Measure {
        Measure { lufs, peak }
    }

    #[test]
    fn loud_tracks_are_lowered_and_quiet_ones_raised() {
        assert!((gain_db(m(-8.0, 1.0)) - -6.0).abs() < 1e-9);
        assert!((gain_db(m(-20.0, 0.3)) - 6.0).abs() < 1e-9);
        assert_eq!(gain_db(m(-14.0, 0.8)), 0.0);
    }

    #[test]
    fn the_gain_is_bounded_and_never_clips() {
        assert_eq!(gain_db(m(5.0, 1.0)), MAX_CUT_DB);
        assert_eq!(gain_db(m(-60.0, 0.01)), MAX_BOOST_DB);
        // un pic à −1 dBFS ne laisse presque pas de marge pour remonter : −1 − 0,5 = 0 → pas de gain positif au-delà
        let g = gain_db(m(-24.0, 10f64.powf(-1.0 / 20.0)));
        assert!(g > 0.0 && g <= 0.5 + 1e-9, "{g}");
        // un pic déjà à la pleine échelle : aucune remontée
        assert_eq!(gain_db(m(-24.0, 1.0)), 0.0);
        // le silence n'est pas réglé
        assert_eq!(gain_db(m(f64::NEG_INFINITY, 0.0)), 0.0);
    }

    #[test]
    fn linear_gain_matches_decibels() {
        assert!((db_to_linear(0.0) - 1.0).abs() < 1e-6);
        assert!((db_to_linear(-6.0206) - 0.5).abs() < 1e-3);
    }

    /// WAV mono 16 bits : sinus d'amplitude donnée.
    fn sine_wav(path: &Path, amp: f64, secs: f64) {
        let rate = 44_100u32;
        let n = (secs * f64::from(rate)) as usize;
        let mut data = Vec::with_capacity(n * 2);
        for i in 0..n {
            let v = (amp * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / f64::from(rate)).sin() * 32767.0) as i16;
            data.extend_from_slice(&v.to_le_bytes());
        }
        let mut f = Vec::new();
        f.extend_from_slice(b"RIFF");
        f.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        f.extend_from_slice(b"WAVEfmt ");
        f.extend_from_slice(&16u32.to_le_bytes());
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&rate.to_le_bytes());
        f.extend_from_slice(&(rate * 2).to_le_bytes());
        f.extend_from_slice(&2u16.to_le_bytes());
        f.extend_from_slice(&16u16.to_le_bytes());
        f.extend_from_slice(b"data");
        f.extend_from_slice(&(data.len() as u32).to_le_bytes());
        f.extend_from_slice(&data);
        std::fs::write(path, f).unwrap();
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mc-loud-{name}-{}", crate::config::random_token(6)));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_loud_file_is_measured_louder_than_a_quiet_one_and_gets_a_lower_gain() {
        let d = dir("measure");
        let (loud, quiet) = (d.join("loud.wav"), d.join("quiet.wav"));
        sine_wav(&loud, 0.9, 3.0);
        sine_wav(&quiet, 0.05, 3.0);
        let (ml, mq) = (analyze(&loud).unwrap(), analyze(&quiet).unwrap());
        // 0,9 / 0,05 = 18 ≈ 25 dB d'écart
        assert!((ml.lufs - mq.lufs - 25.1).abs() < 1.5, "{ml:?} {mq:?}");
        assert!((ml.peak - 0.9).abs() < 0.02 && (mq.peak - 0.05).abs() < 0.01, "{ml:?} {mq:?}");
        assert!(gain_db(ml) < 0.0 && gain_db(mq) > 0.0);
        // une fois normalisés, les deux morceaux sont à moins de 1 dB l'un de l'autre quand les bornes le permettent
        let (a, b) = (ml.lufs + gain_db(ml), mq.lufs + gain_db(mq));
        assert!((a - b).abs() < 12.0, "{a} {b}");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn garbage_and_missing_files_are_refused() {
        let d = dir("bad");
        let bad = d.join("bad.mp3");
        std::fs::write(&bad, b"not audio at all").unwrap();
        assert!(analyze(&bad).is_err());
        assert!(analyze(&d.join("missing.wav")).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn measures_are_cached_on_disk_and_dropped_when_the_file_changes() {
        let d = dir("cache");
        let f = d.join("a.wav");
        sine_wav(&f, 0.8, 2.0);
        let l = Loudness::new(&d);
        assert!(l.cached(&f).is_none());
        let g = l.gain_within(&f, Duration::from_secs(20)).expect("mesure terminée");
        assert!(g < 0.0, "{g}");
        // un second lecteur (autre démarrage de l'appli) retrouve la mesure sans réanalyser
        let l2 = Loudness::new(&d);
        assert_eq!(l2.cached(&f), Some(g));
        // le fichier change (taille différente) : la mesure n'est plus valable
        sine_wav(&f, 0.8, 3.0);
        assert!(l2.cached(&f).is_none());
        // un fichier illisible est mémorisé sans gain : pas de nouvelle analyse à chaque lecture
        let bad = d.join("b.mp3");
        std::fs::write(&bad, b"xx").unwrap();
        assert_eq!(l.gain_within(&bad, Duration::from_secs(20)), Some(0.0));
        let _ = std::fs::remove_dir_all(d);
    }
}
