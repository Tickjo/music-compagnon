//! Visualiseur audio : capture du son que joue l'ordinateur (boucle WASAPI sous Windows), analyse en bandes de fréquences, niveaux
//! lissés lus par l'overlay et le panneau de la barre des tâches. La capture ne tourne que si au moins un des deux l'affiche ;
//! rien n'est enregistré ni envoyé : seuls des niveaux (24 nombres) sont gardés en mémoire.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Nombre de barres.
pub const BANDS: usize = 24;
/// Taille de la fenêtre d'analyse (puissance de 2).
pub const WINDOW: usize = 1024;

static LEVELS: Mutex<[f32; BANDS]> = Mutex::new([0.0; BANDS]);

/// Niveaux actuels (0..1) de chaque barre, des graves aux aigus.
pub fn levels() -> [f32; BANDS] {
    LEVELS.lock().map(|g| *g).unwrap_or([0.0; BANDS])
}

fn publish(l: [f32; BANDS]) {
    if let Ok(mut g) = LEVELS.lock() {
        *g = l;
    }
}

/// FFT radix-2 en place (parties réelle et imaginaire).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let ncr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = ncr;
            }
        }
        len <<= 1;
    }
}

/// Niveaux bruts (0..1) de `BANDS` bandes espacées en échelle logarithmique entre 40 Hz et 12 kHz, pour une fenêtre de `WINDOW` échantillons mono.
pub fn analyze(samples: &[f32], rate: f32) -> [f32; BANDS] {
    let mut out = [0.0; BANDS];
    if samples.len() < WINDOW || rate <= 0.0 {
        return out;
    }
    let s = &samples[samples.len() - WINDOW..];
    let mut re: Vec<f32> = s.iter().enumerate().map(|(i, v)| v * (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (WINDOW - 1) as f32).cos())).collect();
    let mut im = vec![0.0; WINDOW];
    fft(&mut re, &mut im);
    let hz = |bin: usize| bin as f32 * rate / WINDOW as f32;
    let (lo, hi) = (40.0f32, (12_000.0f32).min(rate / 2.0 - 1.0));
    for (b, o) in out.iter_mut().enumerate() {
        let f0 = lo * (hi / lo).powf(b as f32 / BANDS as f32);
        let f1 = lo * (hi / lo).powf((b + 1) as f32 / BANDS as f32);
        let (i0, i1) = ((f0 * WINDOW as f32 / rate).floor() as usize, ((f1 * WINDOW as f32 / rate).ceil() as usize).max(1));
        let (i0, i1) = (i0.max(1), i1.min(WINDOW / 2).max(i0.max(1) + 1));
        let mut peak = 0.0f32;
        for i in i0..i1.min(WINDOW / 2) {
            let _ = hz(i);
            peak = peak.max((re[i] * re[i] + im[i] * im[i]).sqrt());
        }
        // amplitude normalisée par la fenêtre, puis échelle en décibels : -70 dB → 0, 0 dB → 1
        let amp = peak / (WINDOW as f32 / 4.0);
        let db = 20.0 * amp.max(1e-7).log10();
        *o = ((db + 70.0) / 70.0).clamp(0.0, 1.0);
    }
    out
}

/// Lissage temporel : montée rapide, descente lente (barres qui retombent doucement).
pub fn smooth(prev: &[f32; BANDS], raw: &[f32; BANDS]) -> [f32; BANDS] {
    let mut out = [0.0; BANDS];
    for i in 0..BANDS {
        out[i] = if raw[i] > prev[i] { prev[i] + (raw[i] - prev[i]) * 0.6 } else { prev[i] + (raw[i] - prev[i]) * 0.18 };
    }
    out
}

/// Commande de la capture : démarre/arrête le son analysé selon qu'un affichage en a besoin.
pub struct Capture {
    stop: Mutex<Option<Arc<AtomicBool>>>,
}

impl Default for Capture {
    fn default() -> Self {
        Self::new()
    }
}

impl Capture {
    pub fn new() -> Self {
        Self { stop: Mutex::new(None) }
    }

    pub fn is_active(&self) -> bool {
        self.stop.lock().is_ok_and(|g| g.is_some())
    }

    pub fn set_active(&self, on: bool) {
        let Ok(mut g) = self.stop.lock() else { return };
        match (on, g.is_some()) {
            (true, false) => {
                let flag = Arc::new(AtomicBool::new(false));
                *g = Some(flag.clone());
                std::thread::Builder::new().name("visualizer".into()).spawn(move || run(flag)).ok();
            }
            (false, true) => {
                if let Some(f) = g.take() {
                    f.store(true, Ordering::SeqCst);
                }
                publish([0.0; BANDS]);
            }
            _ => {}
        }
    }
}

/// Reçoit les échantillons mono, analyse dès qu'une fenêtre est pleine, publie les niveaux lissés.
struct Feeder {
    buf: Vec<f32>,
    rate: f32,
    level: [f32; BANDS],
}

impl Feeder {
    fn new(rate: f32) -> Self {
        Self { buf: Vec::with_capacity(WINDOW * 2), rate, level: [0.0; BANDS] }
    }

    fn push(&mut self, mono: impl Iterator<Item = f32>) {
        self.buf.extend(mono);
        // On analyse la fenêtre la plus récente par tranche de 512 échantillons (~40 images/s à 22 kHz, ~90 à 48 kHz : on ne dépasse pas ~60).
        let hop = (self.rate / 60.0) as usize;
        while self.buf.len() >= WINDOW + hop {
            self.buf.drain(..hop);
            self.level = smooth(&self.level, &analyze(&self.buf, self.rate));
            publish(self.level);
        }
        if self.buf.len() > WINDOW * 4 {
            let cut = self.buf.len() - WINDOW;
            self.buf.drain(..cut);
        }
    }
}

#[cfg(windows)]
fn run(stop: Arc<AtomicBool>) {
    use cpal::SampleFormat;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let Some(dev) = host.default_output_device() else {
        tracing::warn!("visualiseur : aucune sortie audio");
        return;
    };
    let Ok(cfg) = dev.default_output_config() else {
        tracing::warn!("visualiseur : format audio indisponible");
        return;
    };
    let (rate, ch) = (cfg.sample_rate().0 as f32, cfg.channels().max(1) as usize);
    let feeder = Arc::new(Mutex::new(Feeder::new(rate)));
    let err = |e| tracing::warn!("visualiseur : {e}");
    let f2 = feeder.clone();
    // Un périphérique de SORTIE ouvert en entrée = capture de ce qu'il joue (boucle WASAPI).
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => dev.build_input_stream(&cfg.clone().into(), move |d: &[f32], _| {
            if let Ok(mut f) = f2.lock() { f.push(d.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32)); }
        }, err, None),
        SampleFormat::I16 => dev.build_input_stream(&cfg.clone().into(), move |d: &[i16], _| {
            if let Ok(mut f) = f2.lock() { f.push(d.chunks(ch).map(|c| c.iter().map(|v| *v as f32 / 32768.0).sum::<f32>() / ch as f32)); }
        }, err, None),
        other => {
            tracing::warn!("visualiseur : format {other:?} non géré");
            return;
        }
    };
    let Ok(stream) = stream else {
        tracing::warn!("visualiseur : capture impossible");
        return;
    };
    if stream.play().is_err() {
        return;
    }
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    drop(stream);
}

/// Hors Windows il n'y a pas de capture ; `MUSIC_OVERLAY_FAKE_AUDIO=1` génère un signal de test (vérification visuelle).
#[cfg(not(windows))]
fn run(stop: Arc<AtomicBool>) {
    if std::env::var_os("MUSIC_OVERLAY_FAKE_AUDIO").is_none() {
        return;
    }
    let mut f = Feeder::new(48_000.0);
    let mut t = 0usize;
    while !stop.load(Ordering::SeqCst) {
        let chunk: Vec<f32> = (0..800)
            .map(|i| {
                let x = (t + i) as f32 / 48_000.0;
                let sweep = 150.0 + 3000.0 * (0.5 + 0.5 * (x * 0.8).sin());
                0.4 * (2.0 * std::f32::consts::PI * sweep * x).sin() + 0.25 * (2.0 * std::f32::consts::PI * 90.0 * x).sin() * (0.5 + 0.5 * (x * 5.0).sin())
            })
            .collect();
        t += 800;
        f.push(chunk.into_iter());
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| 0.5 * (2.0 * std::f32::consts::PI * freq * i as f32 / rate).sin()).collect()
    }

    #[test]
    fn a_pure_tone_lights_the_band_that_contains_it() {
        let rate = 48_000.0;
        let band_of = |f: f32| ((f / 40.0).ln() / (12_000.0f32 / 40.0).ln() * BANDS as f32).floor() as usize;
        for f in [250.0, 440.0, 2000.0, 8000.0] {
            let l = analyze(&sine(f, rate, WINDOW), rate);
            let top = l.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
            assert!(top.abs_diff(band_of(f)) <= 1, "{f} Hz : barre {top}, attendu ~{}", band_of(f));
            assert!(l[top] > 0.7, "une note franche doit monter haut : {}", l[top]);
        }
    }

    #[test]
    fn silence_is_flat_and_short_input_is_safe() {
        assert!(analyze(&vec![0.0; WINDOW], 48_000.0).iter().all(|v| *v == 0.0));
        assert!(analyze(&[0.1; 10], 48_000.0).iter().all(|v| *v == 0.0));
    }

    #[test]
    fn smoothing_rises_fast_and_falls_slowly() {
        let (mut up, mut down) = ([0.0; BANDS], [1.0; BANDS]);
        up = smooth(&up, &[1.0; BANDS]);
        down = smooth(&down, &[0.0; BANDS]);
        assert!(up[0] > 0.5 && down[0] > 0.8);
    }

    #[test]
    fn feeder_publishes_levels() {
        let mut f = Feeder::new(48_000.0);
        f.push(sine(440.0, 48_000.0, 48_000).into_iter());
        assert!(levels().iter().any(|v| *v > 0.5));
        publish([0.0; BANDS]);
    }
}
