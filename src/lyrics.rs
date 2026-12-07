//! Paroles synchronisées.
//!
//! Source : LRCLIB (lrclib.net, service public et gratuit, sans compte). Quand le titre change, l'application lui envoie
//! titre / artiste / album / durée du morceau (rien d'autre) et reçoit les paroles horodatées (format LRC) si elles existent.
//! Le résultat est mis dans le `Hub` : l'overlay Windows et le mod Minecraft affichent la ligne en cours, aucun des deux
//! n'a besoin d'internet. Sans paroles synchronisées (ou service injoignable) : rien n'est affiché, sans erreur.
//! Seules les paroles horodatées sont gérées : sans horodatage on ne peut pas savoir quelle ligne afficher.

use crate::LockExt as _;
use crate::state::{Event, Hub};
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::AbortHandle;

/// Lignes horodatées : (secondes, texte), triées. Un texte vide marque un passage instrumental.
pub type Lines = Vec<(f64, String)>;

#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: u32,
}

pub type Fetcher = Arc<dyn Fn(Query) -> Pin<Box<dyn Future<Output = Option<String>> + Send>> + Send + Sync>;

/// Clé d'un morceau (titre, artiste, album) : change quand le morceau change. La DURÉE n'en fait volontairement pas partie : le
/// lecteur la corrige en cours de morceau (estimation puis valeur réelle, changement de source de mesure, mise en mémoire
/// tampon…). Elle changeait donc la clé, les paroles disparaissaient, étaient redemandées (parfois avec une durée qui ne
/// correspondait plus, donc sans résultat) et restaient absentes ou en retard pour tout le reste du morceau.
/// Elle sert seulement à la première recherche (`Query`).
pub fn track_key(st: &Value) -> Option<(String, Query)> {
    let text = |k: &str| st.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("").to_string();
    let title = text("title");
    if title.is_empty() {
        return None;
    }
    let duration = st.get("duration").and_then(Value::as_f64).filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0).round() as u32;
    let q = Query { title, artist: text("artist"), album: text("album"), duration };
    Some((format!("{}\u{1}{}\u{1}{}", q.title, q.artist, q.album), q))
}

/// Analyse un texte LRC (`[mm:ss.xx]paroles`, plusieurs horodatages par ligne possibles). Les balises de métadonnées
/// (`[ar:…]`) et les lignes illisibles sont ignorées.
pub fn parse_lrc(src: &str) -> Lines {
    let mut out: Lines = Vec::new();
    for raw in src.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(r) = rest.strip_prefix('[') {
            let Some(end) = r.find(']') else { break };
            match parse_stamp(&r[..end]) {
                Some(t) => stamps.push(t),
                None => {
                    stamps.clear();
                    rest = "";
                    break;
                }
            }
            rest = r[end + 1..].trim_start();
        }
        let text = rest.trim();
        for t in stamps {
            out.push((t, text.to_string()));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn parse_stamp(s: &str) -> Option<f64> {
    let (m, sec) = s.split_once(':')?;
    let m: u32 = m.trim().parse().ok()?;
    let sec: f64 = sec.trim().replace(',', ".").parse().ok()?;
    (sec.is_finite() && (0.0..60.0).contains(&sec) && m < 1000).then_some(m as f64 * 60.0 + sec)
}

/// Indice de la ligne en cours à l'instant `pos` (None avant la première ligne).
pub fn current(lines: &[(f64, String)], pos: f64) -> Option<usize> {
    let n = lines.partition_point(|(t, _)| *t <= pos);
    n.checked_sub(1)
}

/// Ligne affichée à `pos` : (ligne en cours, ligne suivante), vides possibles.
pub fn lines_at(lines: &[(f64, String)], pos: f64) -> (String, String) {
    let i = current(lines, pos);
    let cur = i.map(|i| lines[i].1.clone()).unwrap_or_default();
    let next = lines.get(i.map_or(0, |i| i + 1)).map(|l| l.1.clone()).unwrap_or_default();
    (cur, next)
}

/// Vrai accès réseau : LRCLIB `/api/get` (correspondance exacte), puis recherche en secours.
pub fn lrclib_fetcher() -> Fetcher {
    Arc::new(|q: Query| {
        Box::pin(async move {
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(8))
                .user_agent(concat!("Music-Compagnon/", env!("CARGO_PKG_VERSION"), " (https://github.com)"))
                .build()
                .ok()?;
            let get = |url: &str, params: Vec<(&str, String)>| {
                let url = reqwest::Url::parse_with_params(url, &params);
                let req = url.ok().map(|u| client.get(u));
                async move {
                    let req = req?;
                    let r = req.send().await.ok()?;
                    if !r.status().is_success() {
                        return None;
                    }
                    let b = r.bytes().await.ok().filter(|b| b.len() < 2_000_000)?;
                    serde_json::from_slice::<Value>(&b).ok()
                }
            };
            let mut p = vec![("track_name", q.title.clone()), ("artist_name", q.artist.clone())];
            if !q.album.is_empty() {
                p.push(("album_name", q.album.clone()));
            }
            if q.duration > 0 {
                p.push(("duration", q.duration.to_string()));
            }
            let synced = |c: &Value| c.get("syncedLyrics").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(str::to_string);
            let meta = format!("{} {} {}", q.title, q.artist, q.album);
            let mut cands: Vec<String> = Vec::new();
            if let Some(v) = get("https://lrclib.net/api/get", p).await
                && let Some(s) = synced(&v) {
                    cands.push(s);
                }
            if pick_lyrics(cands.clone(), &meta).is_none()
                && let Some(v) = get("https://lrclib.net/api/search", vec![("track_name", q.title.clone()), ("artist_name", q.artist.clone())]).await
                && let Some(arr) = v.as_array() {
                    cands.extend(arr.iter().filter(|c| {
                        let d = c.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
                        q.duration == 0 || (d - q.duration as f64).abs() <= 3.0
                    }).filter_map(synced));
                }
            pick_lyrics(cands, &meta)
        })
    })
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum Script {
    Latin,
    Cjk,
    Hangul,
    Cyrillic,
    Greek,
    Arabic,
    Hebrew,
    Thai,
    Devanagari,
}

fn script_of(c: char) -> Option<Script> {
    if !c.is_alphabetic() {
        return None;
    }
    Some(match c as u32 {
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xFF66..=0xFF9F => Script::Cjk,
        0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F => Script::Hangul,
        0x400..=0x52F => Script::Cyrillic,
        0x370..=0x3FF => Script::Greek,
        0x600..=0x6FF | 0x750..=0x77F => Script::Arabic,
        0x590..=0x5FF => Script::Hebrew,
        0xE00..=0xE7F => Script::Thai,
        0x900..=0x97F => Script::Devanagari,
        _ => Script::Latin,
    })
}

/// Écriture dominante d'un texte (celle qui compte le plus de lettres).
fn dominant_script(text: &str) -> Option<Script> {
    let mut n = [0usize; 9];
    let idx = |s: Script| s as usize;
    for s in text.chars().filter_map(script_of) {
        n[idx(s)] += 1;
    }
    [Script::Latin, Script::Cjk, Script::Hangul, Script::Cyrillic, Script::Greek, Script::Arabic, Script::Hebrew, Script::Thai, Script::Devanagari]
        .into_iter()
        .max_by_key(|s| n[idx(*s)])
        .filter(|s| n[idx(*s)] > 0)
}

/// Choisit les paroles parmi les candidats de LRCLIB (dans l'ordre de préférence). LRCLIB contient aussi des TRADUCTIONS publiées
/// sous le même titre (ex. un morceau japonais « en russe ») : on écarte celles dont l'écriture dominante n'apparaît ni dans le
/// titre, ni dans l'artiste, ni dans l'album, sauf le latin, le japonais/chinois et le coréen (un artiste japonais a souvent un titre latin).
fn pick_lyrics(cands: Vec<String>, meta: &str) -> Option<String> {
    cands.into_iter().find(|c| match dominant_script(c) {
        None | Some(Script::Latin | Script::Cjk | Script::Hangul) => true,
        Some(s) => meta.chars().any(|ch| script_of(ch) == Some(s)),
    })
}

const CACHE_MAX: usize = 64;

/// Abandonne la recherche en cours quand on l'écarte (changement de morceau) ou que la tâche s'arrête (OFF).
struct Guard(tokio::task::JoinHandle<()>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Tâche : à chaque changement de morceau, cherche les paroles et les publie dans le `Hub`.
#[allow(unused_assignments, unused_variables)] // `pending` ne sert qu'à son Drop
pub fn spawn(hub: &Arc<Hub>, fetcher: Fetcher) -> AbortHandle {
    let hub = hub.clone();
    let mut rx = hub.subscribe();
    tokio::spawn(async move {
        let cache: Arc<Mutex<HashMap<String, Arc<Lines>>>> = Arc::default();
        let mut current_key: Option<String> = None;
        let mut pending: Option<Guard> = None;
        // état déjà présent au démarrage de la tâche
        let mut first = Some(hub.view().state);
        loop {
            let st = match first.take() {
                Some(s) => s,
                None => match rx.recv().await {
                    Ok(Event::State(s)) => s,
                    Ok(_) => continue,
                    Err(RecvError::Lagged(_)) => hub.view().state,
                    Err(RecvError::Closed) => break,
                },
            };
            let key = st.as_ref().and_then(track_key);
            if key.as_ref().map(|k| &k.0) == current_key.as_ref() {
                continue; // même morceau : lecture / pause / progression
            }
            pending = None; // la recherche du morceau précédent est abandonnée
            current_key = key.as_ref().map(|k| k.0.clone());
            hub.set_lyrics(None);
            let Some((k, q)) = key else { continue };
            let hit = cache.relock().get(&k).cloned();
            if let Some(l) = hit {
                hub.set_lyrics(Some((k, l)));
                continue;
            }
            let (hub2, fetcher2, cache2) = (hub.clone(), fetcher.clone(), cache.clone());
            // Interrompue au changement de morceau (voir plus haut) : un résultat tardif n'écrase jamais le suivant.
            pending = Some(Guard(tokio::spawn(async move {
                let lines = fetcher2(q).await.map(|s| parse_lrc(&s)).filter(|l| !l.is_empty()).map(Arc::new);
                if let Some(l) = lines {
                    let mut c = cache2.relock();
                    if c.len() >= CACHE_MAX {
                        c.clear();
                    }
                    c.insert(k.clone(), l.clone());
                    drop(c);
                    hub2.set_lyrics(Some((k, l)));
                }
            })));
        }
    })
    .abort_handle()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_parsing_handles_real_world_formats() {
        let l = parse_lrc("[ar:Artiste]\n[ti:Titre]\n[00:12.50] Première ligne \n[00:05.00]Intro\n[01:02,5][02:00.00]Refrain\n[00:30.00]\nn'importe quoi\n[xx:yy]cassé");
        assert_eq!(
            l,
            vec![
                (5.0, "Intro".to_string()),
                (12.5, "Première ligne".to_string()),
                (30.0, "".to_string()),
                (62.5, "Refrain".to_string()),
                (120.0, "Refrain".to_string()),
            ],
            "trié, métadonnées et lignes illisibles ignorées, plusieurs horodatages gérés"
        );
        assert!(parse_lrc("").is_empty() && parse_lrc("juste du texte").is_empty());
    }

    #[test]
    fn translated_lyrics_in_another_script_are_skipped() {
        let ru = "[00:01.00]В смутном, полутёмном виварии\n[00:05.00]Без конца я снова вижу сон".to_string();
        let ja = "[00:01.00]暗い部屋の中で\n[00:05.00]また夢を見る".to_string();
        let romaji = "[00:01.00]Kurai heya no naka de".to_string();
        assert_eq!(pick_lyrics(vec![ru.clone(), ja.clone()], "Vivarium Ado"), Some(ja.clone()), "le japonais original passe devant la traduction");
        assert_eq!(pick_lyrics(vec![ru.clone(), romaji.clone()], "Vivarium Ado"), Some(romaji));
        assert_eq!(pick_lyrics(vec![ru.clone(), ja.clone()], "ビバリウム Ado"), Some(ja));
        assert_eq!(pick_lyrics(vec![ru.clone()], "Vivarium Ado"), None, "traduction seule : pas de paroles plutôt que la mauvaise langue");
        assert_eq!(pick_lyrics(vec![ru.clone()], "Кино Группа крови"), Some(ru));
    }

    #[test]
    fn current_line_follows_the_position() {
        let l = parse_lrc("[00:05.00]A\n[00:10.00]B\n[00:20.00]C");
        assert_eq!(current(&l, 0.0), None, "avant la première ligne");
        assert_eq!(lines_at(&l, 2.0), ("".into(), "A".into()));
        assert_eq!(lines_at(&l, 5.0), ("A".into(), "B".into()));
        assert_eq!(lines_at(&l, 19.99), ("B".into(), "C".into()));
        assert_eq!(lines_at(&l, 999.0), ("C".into(), "".into()));
    }

    #[test]
    fn track_key_changes_with_the_track_only() {
        let a = serde_json::json!({"title":"T","artist":"A","album":"X","duration":200.4,"playing":true,"position":3});
        let b = serde_json::json!({"title":"T","artist":"A","album":"X","duration":200.4,"playing":false,"position":99});
        assert_eq!(track_key(&a).unwrap().0, track_key(&b).unwrap().0, "pause / position : même morceau");
        let c = serde_json::json!({"title":"T2","artist":"A","album":"X","duration":200.4});
        assert_ne!(track_key(&a).unwrap().0, track_key(&c).unwrap().0);
        // la durée est corrigée par le lecteur en cours de morceau : même morceau, mêmes paroles
        let d = serde_json::json!({"title":"T","artist":"A","album":"X","duration":203.9});
        assert_eq!(track_key(&a).unwrap().0, track_key(&d).unwrap().0, "la durée ne change pas la clé");
        assert_eq!(track_key(&serde_json::json!({"title":"T","artist":"A","album":"X","duration":0})).unwrap().0, track_key(&a).unwrap().0);
        assert_eq!(track_key(&a).unwrap().1.duration, 200);
        assert!(track_key(&serde_json::json!({"title":" "})).is_none());
    }
}
