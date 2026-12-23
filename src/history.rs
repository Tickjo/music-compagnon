//! Historique d'écoute local : un morceau est compté après 30 s d'écoute. Tout reste sur l'ordinateur (`history.jsonl`).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Secondes d'écoute avant qu'un morceau soit compté.
pub const COUNT_AFTER_S: f64 = 30.0;
/// Entrées conservées au maximum (les plus anciennes sont supprimées au-delà).
pub const MAX_ENTRIES: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Secondes depuis 1970 (UTC) au moment où le morceau a été compté.
    pub ts: u64,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    /// Durée du morceau en secondes (0 si inconnue).
    #[serde(default)]
    pub dur: u32,
    /// Plateforme d'écoute (Deezer, Spotify, YouTube, Twitch) ; vide pour les anciens enregistrements.
    #[serde(default)]
    pub service: String,
}

/// Suit la lecture : appelé à intervalle régulier avec le morceau courant, rend une entrée quand le seuil d'écoute est atteint.
#[derive(Default)]
pub struct Tracker {
    key: Option<String>,
    listened: f64,
    counted: bool,
    last: f64,
}

impl Tracker {
    /// `now` : horloge en secondes ; `cur` : (titre, artiste, album, durée, en lecture).
    pub fn observe(&mut self, now: f64, unix: u64, service: &str, cur: Option<(&str, &str, &str, f64, bool)>) -> Option<Entry> {
        let dt = (now - self.last).clamp(0.0, 3.0);
        self.last = now;
        let Some((title, artist, album, dur, playing)) = cur.filter(|(t, ..)| !t.trim().is_empty()) else {
            self.key = None;
            return None;
        };
        let key = format!("{}\u{1f}{}", title.to_lowercase(), artist.to_lowercase());
        if self.key.as_deref() != Some(key.as_str()) {
            self.key = Some(key);
            self.listened = 0.0;
            self.counted = false;
        }
        if playing {
            self.listened += dt;
        }
        if !self.counted && self.listened >= COUNT_AFTER_S.min(if dur > 0.0 { dur / 2.0 } else { COUNT_AFTER_S }).max(5.0) {
            self.counted = true;
            return Some(Entry { ts: unix, title: title.into(), artist: artist.into(), album: album.into(), dur: dur.max(0.0) as u32, service: service.into() });
        }
        None
    }
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join("history.jsonl")
}

pub fn append(dir: &Path, e: &Entry) {
    if let Ok(line) = serde_json::to_string(e)
        && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path(dir))
    {
        let _ = writeln!(f, "{line}");
    }
}

pub fn load(dir: &Path) -> Vec<Entry> {
    let text = std::fs::read_to_string(path(dir)).unwrap_or_default();
    let mut v: Vec<Entry> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    if v.len() > MAX_ENTRIES {
        v.drain(..v.len() - MAX_ENTRIES);
        let body: String = v.iter().filter_map(|e| serde_json::to_string(e).ok()).map(|l| l + "\n").collect();
        let _ = crate::config::write_private(&path(dir), &body);
    }
    v
}

pub fn clear(dir: &Path) {
    let _ = std::fs::remove_file(path(dir));
}

#[derive(Debug, Default, PartialEq)]
pub struct Stats {
    pub plays: usize,
    /// Temps d'écoute approximatif (somme des durées des morceaux comptés), en secondes.
    pub seconds: u64,
    pub top_tracks: Vec<(String, String, usize)>,
    pub top_artists: Vec<(String, usize)>,
}

/// Plateformes présentes dans l'historique, avec le nombre d'écoutes (la plus écoutée d'abord) ; les anciens enregistrements sans plateforme sont comptés à part (nom vide).
pub fn services(entries: &[Entry]) -> Vec<(String, usize)> {
    let mut m: HashMap<&str, usize> = HashMap::new();
    for e in entries {
        *m.entry(e.service.as_str()).or_default() += 1;
    }
    let mut v: Vec<(String, usize)> = m.into_iter().map(|(k, n)| (k.to_string(), n)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

pub fn stats(entries: &[Entry], top: usize) -> Stats {
    let mut tracks: HashMap<(String, String), usize> = HashMap::new();
    let mut artists: HashMap<String, usize> = HashMap::new();
    for e in entries {
        *tracks.entry((e.title.clone(), e.artist.clone())).or_default() += 1;
        if !e.artist.is_empty() {
            *artists.entry(e.artist.clone()).or_default() += 1;
        }
    }
    let mut t: Vec<_> = tracks.into_iter().map(|((a, b), n)| (a, b, n)).collect();
    t.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    let mut a: Vec<_> = artists.into_iter().collect();
    a.sort_by(|x, y| y.1.cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
    Stats { plays: entries.len(), seconds: entries.iter().map(|e| e.dur as u64).sum(), top_tracks: t.into_iter().take(top).collect(), top_artists: a.into_iter().take(top).collect() }
}

fn csv_field(s: &str) -> String {
    // un champ commençant par = + - @ serait lu comme une formule par un tableur : on le neutralise
    let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_string() };
    format!("\"{}\"", s.replace('"', "\"\""))
}

pub fn to_csv(entries: &[Entry]) -> String {
    let mut out = String::from("date_unix,titre,artiste,album,duree_s,plateforme\n");
    for e in entries {
        out.push_str(&format!("{},{},{},{},{},{}\n", e.ts, csv_field(&e.title), csv_field(&e.artist), csv_field(&e.album), e.dur, csv_field(&e.service)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_counts_once_after_30_seconds_of_playback() {
        let mut t = Tracker::default();
        let mut got = vec![];
        for s in 0..100 {
            if let Some(e) = t.observe(s as f64, 1000 + s, "Deezer", Some(("Titre", "Artiste", "Album", 200.0, true))) {
                got.push((s, e));
            }
        }
        assert_eq!(got.len(), 1, "un seul comptage");
        assert!((30..=32).contains(&got[0].0), "au bout de ~30 s : {}", got[0].0);
        // changement de morceau : nouveau comptage possible
        let mut n = 0;
        for s in 100..140 {
            n += t.observe(s as f64, 2000, "Deezer", Some(("Autre", "Artiste", "", 200.0, true))).is_some() as i32;
        }
        assert_eq!(n, 1);
    }

    #[test]
    fn pause_does_not_count_and_short_tracks_use_half_duration() {
        let mut t = Tracker::default();
        for s in 0..120 {
            assert!(t.observe(s as f64, 0, "Deezer", Some(("T", "A", "", 200.0, false))).is_none(), "en pause : rien");
        }
        let mut t = Tracker::default();
        let hit = (0..30).find(|s| t.observe(*s as f64, 0, "Deezer", Some(("Court", "A", "", 20.0, true))).is_some());
        assert!(matches!(hit, Some(10..=12)), "morceau de 20 s : compté à la moitié, {hit:?}");
    }

    #[test]
    fn stats_rank_tracks_and_artists_and_csv_is_safe() {
        let e = |t: &str, a: &str, d: u32| Entry { ts: 1, title: t.into(), artist: a.into(), album: String::new(), dur: d, service: String::new() };
        let list = vec![e("A", "X", 100), e("B", "X", 200), e("A", "X", 100), e("=cmd", "Y", 50)];
        let s = stats(&list, 2);
        assert_eq!((s.plays, s.seconds), (4, 450));
        assert_eq!(s.top_tracks[0], ("A".into(), "X".into(), 2));
        assert_eq!(s.top_artists[0], ("X".into(), 3));
        let csv = to_csv(&list);
        assert!(csv.contains("\"'=cmd\"") && csv.lines().count() == 5);
        let mut mixed = list.clone();
        mixed[0].service = "Spotify".into();
        mixed[1].service = "Spotify".into();
        assert_eq!(services(&mixed), vec![(String::new(), 2), ("Spotify".to_string(), 2)]);
    }

    #[test]
    fn file_roundtrip_and_clear() {
        let dir = std::env::temp_dir().join(format!("mc-hist-{}", crate::config::random_token(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let e = Entry { ts: 5, title: "T".into(), artist: "A".into(), album: "B".into(), dur: 9, service: "Deezer".into() };
        append(&dir, &e);
        append(&dir, &e);
        assert_eq!(load(&dir), vec![e.clone(), e]);
        clear(&dir);
        assert!(load(&dir).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
