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

pub type Fetcher = Arc<dyn Fn(Query) -> Pin<Box<dyn Future<Output = Vec<String>> + Send>> + Send + Sync>;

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
    let mut offset = 0.0; // balise `[offset:+500]` (ms) : positif = les paroles s'affichent plus tôt
    for raw in src.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(r) = rest.strip_prefix('[') {
            let Some(end) = r.find(']') else { break };
            let tag = &r[..end];
            if let Some(ms) = tag.trim().to_ascii_lowercase().strip_prefix("offset:").and_then(|v| v.trim().parse::<f64>().ok()) {
                offset = ms / 1000.0;
                rest = r[end + 1..].trim_start();
                continue;
            }
            match parse_stamp(tag) {
                Some(t) => stamps.push(t),
                None => {
                    stamps.clear();
                    rest = "";
                    break;
                }
            }
            rest = r[end + 1..].trim_start();
        }
        let text = strip_word_tags(rest.trim());
        for t in stamps {
            out.push((t, text.clone()));
        }
    }
    if offset != 0.0 {
        for l in &mut out {
            l.0 = (l.0 - offset).max(0.0);
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Retire les horodatages « par mot » du LRC enrichi (`<00:12.30>mot`) : seuls les textes sont affichés.
fn strip_word_tags(text: &str) -> String {
    if !text.contains('<') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        let tail = &rest[i + 1..];
        match tail.find('>') {
            Some(j) if parse_stamp(&tail[..j]).is_some() => {
                out.push_str(&rest[..i]);
                rest = &tail[j + 1..];
            }
            _ => {
                out.push_str(&rest[..=i]);
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_stamp(s: &str) -> Option<f64> {
    let (m, sec) = s.split_once(':')?;
    let m: u32 = m.trim().parse().ok()?;
    // `mm:ss.xx`, `mm:ss,xx` et la variante `mm:ss:xx` (centièmes séparés par « : »).
    let sec = sec.trim().replace(',', ".");
    let sec: f64 = match sec.split_once(':') {
        Some((s, frac)) if frac.chars().all(|c| c.is_ascii_digit()) && !frac.is_empty() => format!("{s}.{frac}").parse().ok()?,
        _ => sec.parse().ok()?,
    };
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

/// Une ligne affichée : une ligne de paroles, ou une note ♫ (introduction, passage instrumental, trou entre deux lignes).
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub time: f64,
    pub text: String,
    pub note: bool,
}

/// Trou minimal (en secondes) entre la fin estimée d'une ligne et la suivante pour afficher une note.
const GAP_NOTE: f64 = 4.5;
/// Les paroles qui commencent après ce délai sont précédées d'une note.
const INTRO_NOTE: f64 = 3.0;

/// Durée estimée pendant laquelle une ligne est chantée : le format LRC ne donne que les débuts.
fn sung_for(text: &str) -> f64 {
    (text.chars().count() as f64 * 0.07 + 1.5).clamp(2.5, 7.0)
}

/// Paroles + notes : une note avant la première ligne si elle arrive tard, à la place des lignes vides (instrumental)
/// et dans les trous entre deux lignes éloignées.
pub fn with_notes(lines: &[(f64, String)]) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    let push_note = |out: &mut Vec<Item>, time: f64| {
        if !out.last().is_some_and(|l| l.note) {
            out.push(Item { time, text: String::new(), note: true });
        }
    };
    let Some(first) = lines.first() else { return out };
    if first.0 >= INTRO_NOTE {
        push_note(&mut out, 0.0);
    }
    for (i, (t, text)) in lines.iter().enumerate() {
        if text.trim().is_empty() {
            push_note(&mut out, *t);
            continue;
        }
        out.push(Item { time: *t, text: text.trim().to_string(), note: false });
        if let Some((next, next_text)) = lines.get(i + 1) {
            let end = t + sung_for(text);
            if !next_text.trim().is_empty() && next - end >= GAP_NOTE {
                push_note(&mut out, end);
            }
        }
    }
    out
}

/// Indice de l'élément en cours à `pos` ; avant le premier, on regarde déjà vers lui (indice 0).
pub fn current_item(items: &[Item], pos: f64) -> usize {
    items.partition_point(|i| i.time <= pos).saturating_sub(1)
}

/// Ce qu'affiche une ligne unique pendant un passage sans paroles.
pub const NOTE: &str = "♫";

/// La ligne à montrer à `pos` là où il n'y en a qu'une (overlay, tableau de bord) : la ligne chantée, `NOTE` pendant
/// l'introduction et les trous, rien avant une première ligne qui arrive tout de suite.
pub fn shown_at(lines: &[(f64, String)], pos: f64) -> String {
    let items = with_notes(lines);
    match items.get(current_item(&items, pos)) {
        Some(i) if i.time <= pos => if i.note { NOTE.into() } else { i.text.clone() },
        _ => String::new(),
    }
}

/// Mots qui signalent un ajout de vidéo entre parenthèses ou crochets, sans rapport avec le nom du morceau.
const VIDEO_WORDS: [&str; 8] = ["official", "officiel", "video", "vidéo", "audio", "lyric", "visualizer", "visualiser"];

/// Retire « (Official Video) », « [Clip officiel] »… ; les autres parenthèses (« (Remix) », « (feat. X) ») restent.
fn without_video_tags(title: &str) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(i) = rest.find(['(', '[', '【']) {
        let open = rest[i..].chars().next().unwrap_or('(');
        let close = match open { '(' => ')', '[' => ']', _ => '】' };
        let inner = &rest[i + open.len_utf8()..];
        let Some(j) = inner.find(close) else { break };
        let tag = inner[..j].to_lowercase();
        let end = i + open.len_utf8() + j + close.len_utf8();
        let noise = tag == "mv" || tag == "m/v" || VIDEO_WORDS.iter().any(|w| tag.contains(w));
        out.push_str(&rest[..if noise { i } else { end }]);
        rest = &rest[end..];
    }
    out.push_str(rest);
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.is_empty() { title.to_string() } else { out }
}

/// Les couples (titre, artiste) à essayer, dans l'ordre. YouTube donne le nom de la CHAÎNE comme artiste (« X - Topic »,
/// « XVEVO ») et le titre de la VIDÉO (« Artiste - Titre (Official Video) »), que LRCLIB ne connaît pas.
fn search_terms(title: &str, artist: &str) -> Vec<(String, String)> {
    let artist = artist.strip_suffix(" - Topic").or_else(|| artist.strip_suffix("VEVO")).unwrap_or(artist).trim();
    let title = without_video_tags(title);
    let mut out = vec![(title.clone(), artist.to_string())];
    if let Some((a, t)) = title.split_once(" - ").or_else(|| title.split_once(" – ")) {
        let (a, t) = (a.trim(), t.trim());
        if !a.is_empty() && !t.is_empty() {
            let pair = (t.to_string(), a.to_string());
            // « Artiste - Titre » avec le même artiste que la chaîne : c'est sûr, on commence par là.
            if a.eq_ignore_ascii_case(artist) { out.insert(0, pair) } else { out.push(pair) }
        }
    }
    out
}

/// Vrai accès réseau : LRCLIB `/api/get` (correspondance exacte), puis recherche en secours.
pub fn lrclib_fetcher() -> Fetcher {
    Arc::new(|q: Query| {
        Box::pin(async move {
          let r: Option<Vec<String>> = async move {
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
            let synced = |c: &Value| c.get("syncedLyrics").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(str::to_string);
            let meta = format!("{} {} {}", q.title, q.artist, q.album);
            let mut cands: Vec<String> = Vec::new();
            for (title, artist) in search_terms(&q.title, &q.artist) {
                let mut p = vec![("track_name", title.clone()), ("artist_name", artist.clone())];
                if !q.album.is_empty() {
                    p.push(("album_name", q.album.clone()));
                }
                if q.duration > 0 {
                    p.push(("duration", q.duration.to_string()));
                }
                if let Some(v) = get("https://lrclib.net/api/get", p).await
                    && let Some(s) = synced(&v) {
                        cands.push(s);
                    }
                if wants_more(&cands, &meta)
                    && let Some(v) = get("https://lrclib.net/api/search", vec![("track_name", title), ("artist_name", artist)]).await
                    && let Some(arr) = v.as_array() {
                        // les plus proches de la durée du morceau d'abord : ce sont les plus susceptibles d'être bien synchronisées
                        let gap = |c: &Value| if q.duration == 0 { 0.0 } else { (c.get("duration").and_then(Value::as_f64).unwrap_or(0.0) - q.duration as f64).abs() };
                        let mut close: Vec<&Value> = arr.iter().filter(|c| gap(c) <= 3.0).collect();
                        close.sort_by(|a, b| gap(a).total_cmp(&gap(b)));
                        cands.extend(close.into_iter().filter_map(synced));
                    }
                if !cands.is_empty() {
                    break;
                }
            }
            Some(ordered_lyrics(cands, &meta))
          }
          .await;
          r.unwrap_or_default()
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

/// Texte des paroles sans les balises `[mm:ss.xx]` / `[ar:…]` du format LRC.
fn lyric_text(lrc: &str) -> String {
    let mut out = String::with_capacity(lrc.len());
    let mut in_tag = false;
    for ch in lrc.chars() {
        match ch {
            '[' => in_tag = true,
            ']' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Un mot est du romaji s'il se découpe entièrement en syllabes japonaises (voyelle, consonne + voyelle, « n », consonne double).
fn is_romaji_word(w: &str) -> bool {
    const VOWELS: &str = "aiueoāīūēō";
    const ONSETS: [&str; 11] = ["sh", "ch", "ts", "ky", "gy", "ny", "hy", "by", "py", "my", "ry"];
    let c: Vec<char> = w.chars().collect();
    let is_v = |ch: char| VOWELS.contains(ch);
    let mut i = 0;
    while i < c.len() {
        if is_v(c[i]) {
            i += 1;
        } else if c[i] == 'n' && c.get(i + 1).is_none_or(|&x| !is_v(x) && x != 'y') {
            i += 1; // « n » syllabique
        } else {
            if c.get(i + 1) == Some(&c[i]) && c[i] != 'n' {
                i += 1; // consonne double (petit tsu)
            }
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            if ONSETS.contains(&two.as_str()) {
                i += 2;
            } else if "kgsztdnhbpmyrwjf".contains(c[i]) {
                i += 1;
            } else {
                return false;
            }
            if !c.get(i).is_some_and(|&x| is_v(x)) {
                return false;
            }
            i += 1;
        }
    }
    !c.is_empty()
}

/// Vrai si le texte est surtout du romaji (japonais écrit en lettres latines) : au moins 70 % de mots qui s'y découpent.
fn looks_like_romaji(lrc: &str) -> bool {
    let text = lyric_text(lrc).to_lowercase();
    let words: Vec<String> = text.split(|ch: char| !ch.is_alphabetic()).filter(|w| !w.is_empty()).map(str::to_string).collect();
    words.len() >= 8 && words.iter().filter(|w| is_romaji_word(w)).count() * 10 >= words.len() * 7
}

/// Vrai si l'écriture des paroles est acceptable pour ce morceau (voir `pick_lyrics`).
fn script_fits(lrc: &str, meta: &str) -> bool {
    match dominant_script(lrc) {
        None | Some(Script::Latin | Script::Cjk | Script::Hangul) => true,
        Some(s) => meta.chars().any(|ch| script_of(ch) == Some(s)),
    }
}

/// Faut-il chercher d'autres versions ? Oui tant qu'on n'a rien, ou seulement du japonais/coréen (un romaji peut exister à côté).
fn wants_more(cands: &[String], meta: &str) -> bool {
    match pick_lyrics(cands.to_vec(), meta) {
        None => true,
        Some(p) => matches!(dominant_script(&p), Some(Script::Cjk | Script::Hangul)),
    }
}

/// Classe les candidats de LRCLIB (sans doublon) par ordre de préférence. LRCLIB contient aussi des TRADUCTIONS publiées
/// sous le même titre (ex. un morceau japonais « en russe ») : on écarte celles dont l'écriture dominante n'apparaît ni dans le
/// titre, ni dans l'artiste, ni dans l'album, sauf le latin, le japonais/chinois et le coréen (un artiste japonais a souvent un titre latin).
/// Quand le morceau existe en japonais/coréen ET en romaji, le romaji passe en premier (lisible sans connaître l'écriture).
/// Les autres versions restent disponibles (bouton « Autre version »).
fn ordered_lyrics(cands: Vec<String>, meta: &str) -> Vec<String> {
    let mut ok: Vec<String> = Vec::new();
    for c in cands.into_iter().filter(|c| script_fits(c, meta)) {
        if !ok.contains(&c) {
            ok.push(c);
        }
    }
    let has_asian = ok.iter().any(|c| matches!(dominant_script(c), Some(Script::Cjk | Script::Hangul)));
    if has_asian
        && let Some(i) = ok.iter().position(|c| dominant_script(c) == Some(Script::Latin) && looks_like_romaji(c))
    {
        let r = ok.remove(i);
        ok.insert(0, r);
    }
    ok
}

/// Meilleure version (compatibilité des tests et de `wants_more`).
fn pick_lyrics(cands: Vec<String>, meta: &str) -> Option<String> {
    ordered_lyrics(cands, meta).into_iter().next()
}

/// Empreinte d'une version de paroles (FNV-1a) : identifie la version choisie sans stocker son texte.
pub fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// Versions de paroles trouvées pour chaque morceau + version choisie par l'utilisateur (mémorisée dans `lyrics_choice.json`).
pub struct Store {
    hub: Arc<Hub>,
    path: std::path::PathBuf,
    versions: Mutex<HashMap<String, Arc<Vec<Arc<Lines>>>>>,
    /// Texte brut de chaque version (même ordre) : sert à calculer l'empreinte.
    raw: Mutex<HashMap<String, Vec<u64>>>,
    choice: Mutex<HashMap<String, u64>>,
    /// Décalage (s) réglé à la main pour un morceau : positif = paroles plus tard (fichier `lyrics_offset.json`).
    offsets: Mutex<HashMap<String, f64>>,
    offsets_path: std::path::PathBuf,
}

const CHOICE_MAX: usize = 2000;

impl Store {
    pub fn new(hub: &Arc<Hub>, dir: &std::path::Path) -> Arc<Self> {
        let path = dir.join("lyrics_choice.json");
        let choice = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let offsets_path = dir.join("lyrics_offset.json");
        let offsets = std::fs::read_to_string(&offsets_path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Arc::new(Self { hub: hub.clone(), path, versions: Mutex::default(), raw: Mutex::default(), choice: Mutex::new(choice), offsets: Mutex::new(offsets), offsets_path })
    }

    fn save(&self) {
        let mut c = self.choice.relock();
        if c.len() > CHOICE_MAX {
            c.clear(); // jamais de fichier sans limite
        }
        if let Ok(t) = serde_json::to_string(&*c) {
            let _ = crate::config::write_private(&self.path, &t);
        }
    }

    /// Index de la version à afficher pour ce morceau (choix mémorisé, sinon la meilleure).
    fn selected(&self, key: &str) -> usize {
        let want = self.choice.relock().get(key).copied();
        let raw = self.raw.relock();
        want.and_then(|w| raw.get(key).and_then(|r| r.iter().position(|f| *f == w))).unwrap_or(0)
    }

    /// Enregistre les versions trouvées pour ce morceau et publie la bonne.
    pub fn offer(&self, key: &str, cands: Vec<String>) {
        let parsed: Vec<(u64, Arc<Lines>)> = cands.iter().map(|c| (fingerprint(c), parse_lrc(c))).filter(|(_, l)| !l.is_empty()).map(|(f, l)| (f, Arc::new(l))).collect();
        if parsed.is_empty() {
            return;
        }
        {
            let mut v = self.versions.relock();
            if v.len() >= CACHE_MAX {
                v.clear();
                self.raw.relock().clear();
            }
            v.insert(key.to_string(), Arc::new(parsed.iter().map(|(_, l)| l.clone()).collect()));
            self.raw.relock().insert(key.to_string(), parsed.iter().map(|(f, _)| *f).collect());
        }
        self.publish(key);
    }

    fn publish(&self, key: &str) {
        let v = self.versions.relock().get(key).cloned();
        if let Some(v) = v {
            let i = self.selected(key).min(v.len() - 1);
            let off = self.offset(key);
            let lines = if off == 0.0 { v[i].clone() } else { Arc::new(v[i].iter().map(|(t, l)| ((t + off).max(0.0), l.clone())).collect()) };
            self.hub.set_lyrics(Some((key.to_string(), lines)));
        }
    }

    /// Republie les paroles déjà en mémoire (retour sur un morceau déjà vu).
    pub fn offer_cached(&self, key: &str) {
        self.publish(key);
    }

    /// Versions déjà trouvées pour ce morceau (déjà en mémoire).
    pub fn cached(&self, key: &str) -> bool {
        self.versions.relock().contains_key(key)
    }

    /// (nombre de versions, numéro de la version affichée) du morceau, s'il y a des paroles.
    pub fn info(&self, key: &str) -> Option<(usize, usize)> {
        let n = self.versions.relock().get(key)?.len();
        Some((n, self.selected(key)))
    }

    /// Décalage réglé pour ce morceau, en secondes (positif = paroles plus tard).
    pub fn offset(&self, key: &str) -> f64 {
        self.offsets.relock().get(key).copied().unwrap_or(0.0)
    }

    /// Règle le décalage du morceau (borné à ±10 s, par pas de 0,05 s), le mémorise et republie les paroles.
    pub fn set_offset(&self, key: &str, secs: f64) {
        let v = ((secs.clamp(-10.0, 10.0)) * 20.0).round() / 20.0;
        {
            let mut o = self.offsets.relock();
            if v == 0.0 {
                o.remove(key);
            } else {
                if o.len() >= CHOICE_MAX {
                    o.clear();
                }
                o.insert(key.to_string(), v);
            }
            if let Ok(t) = serde_json::to_string(&*o) {
                let _ = crate::config::write_private(&self.offsets_path, &t);
            }
        }
        self.publish(key);
    }

    /// Description courte de chaque version, pour le menu de choix : écriture (romaji, japonais…), nombre de lignes, début du texte.
    pub fn previews(&self, key: &str) -> Vec<String> {
        let Some(v) = self.versions.relock().get(key).cloned() else { return Vec::new() };
        v.iter().enumerate().map(|(i, lines)| describe(i + 1, lines)).collect()
    }

    /// Choisit la version `idx` pour ce morceau (mémorisée) et la publie.
    pub fn select(&self, key: &str, idx: usize) {
        let f = self.raw.relock().get(key).and_then(|r| r.get(idx).copied());
        if let Some(f) = f {
            self.choice.relock().insert(key.to_string(), f);
            self.save();
            self.publish(key);
        }
    }

    /// Passe à la version suivante (en boucle), la mémorise pour ce morceau et la publie.
    pub fn cycle(&self, key: &str) {
        let Some((n, cur)) = self.info(key) else { return };
        if n < 2 {
            return;
        }
        let next = (cur + 1) % n;
        let f = self.raw.relock().get(key).and_then(|r| r.get(next).copied());
        if let Some(f) = f {
            self.choice.relock().insert(key.to_string(), f);
            self.save();
            self.publish(key);
        }
    }
}

/// « 2 · Romaji · 41 lignes · « Kimi no na wa… » » : de quoi reconnaître une version dans le menu.
fn describe(n: usize, lines: &Lines) -> String {
    let text: String = lines.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>().join("\n");
    let kind = match dominant_script(&text) {
        Some(Script::Latin) if looks_like_romaji(&text) => "Romaji",
        Some(Script::Latin) | None => "Latin",
        Some(Script::Cjk) => "日本語 / 中文",
        Some(Script::Hangul) => "한국어",
        Some(Script::Cyrillic) => "Кириллица",
        Some(Script::Greek) => "Ελληνικά",
        Some(Script::Arabic) => "العربية",
        Some(Script::Hebrew) => "עברית",
        Some(Script::Thai) => "ไทย",
        Some(Script::Devanagari) => "हिन्दी",
    };
    let first: String = lines.iter().map(|(_, l)| l.trim()).find(|l| !l.is_empty()).unwrap_or("").chars().take(34).collect();
    format!("{n} · {kind} · {} lignes · « {first} »", lines.len())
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
pub fn spawn(hub: &Arc<Hub>, fetcher: Fetcher, store: Arc<Store>) -> AbortHandle {
    let hub = hub.clone();
    let mut rx = hub.subscribe();
    tokio::spawn(async move {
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
            if store.cached(&k) {
                store.offer_cached(&k);
                continue;
            }
            let (fetcher2, store2) = (fetcher.clone(), store.clone());
            // Interrompue au changement de morceau (voir plus haut) : un résultat tardif n'écrase jamais le suivant.
            pending = Some(Guard(tokio::spawn(async move {
                let cands = fetcher2(q).await;
                store2.offer(&k, cands);
            })));
        }
    })
    .abort_handle()
}

#[cfg(test)]
mod tests {
    #[test]
    fn youtube_names_are_cleaned_before_searching() {
        let t = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(super::search_terms("Watch Your Own Monster", "Evil Neuro - Topic"), [t("Watch Your Own Monster", "Evil Neuro")]);
        assert_eq!(super::search_terms("Daft Punk - One More Time (Official Video)", "DaftPunkVEVO"), [t("Daft Punk - One More Time", "DaftPunk"), t("One More Time", "Daft Punk")]);
        assert_eq!(super::search_terms("Stromae - Santé [Clip officiel]", "Stromae")[0], t("Santé", "Stromae"));
        assert_eq!(super::search_terms("Song (Remix) (feat. X)", "A"), [t("Song (Remix) (feat. X)", "A")]);
    }

    #[test]
    fn the_single_line_views_show_a_note_during_the_intro_and_the_gaps() {
        let l = vec![(20.0, "un".to_string()), (23.0, "deux".to_string()), (60.0, "trois".to_string())];
        assert_eq!(shown_at(&l, 0.0), NOTE);
        assert_eq!(shown_at(&l, 21.0), "un");
        assert_eq!(shown_at(&l, 45.0), NOTE);
        assert_eq!(shown_at(&l, 61.0), "trois");
        assert_eq!(shown_at(&[(1.0, "un".to_string())], 0.2), "");
    }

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
    fn romaji_is_preferred_over_japanese_script() {
        let ja = "[00:01.00]暗い部屋の中で\n[00:05.00]また夢を見る".to_string();
        let romaji = "[00:01.00]Kurai heya no naka de\n[00:05.00]Mata yume wo miru\n[00:09.00]Kimi no koe ga kikoeru\n[00:12.00]Sayonara shite shimatta".to_string();
        let english = "[00:01.00]In a dark room\n[00:05.00]I dream again and see you\n[00:09.00]Your voice reaches me\n[00:12.00]Goodbye and good night".to_string();
        assert!(looks_like_romaji(&romaji) && !looks_like_romaji(&english) && !looks_like_romaji(&ja));
        assert_eq!(pick_lyrics(vec![ja.clone(), romaji.clone()], "Vivarium Ado"), Some(romaji.clone()), "romaji d'abord");
        assert_eq!(pick_lyrics(vec![ja.clone(), english.clone()], "Vivarium Ado"), Some(ja.clone()), "une traduction anglaise n'est pas du romaji");
        assert_eq!(pick_lyrics(vec![english.clone(), ja], "Vivarium Ado"), Some(english), "sans romaji : ordre de LRCLIB");
        assert!(!wants_more(std::slice::from_ref(&romaji), "x"));
        assert!(wants_more(&["[00:01.00]暗い部屋".to_string()], "x"), "japonais seul : on cherche un romaji");
    }

    #[test]
    fn chosen_version_is_remembered_per_track() {
        let dir = std::env::temp_dir().join(format!("mc-lyr-{}", crate::config::random_token(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let hub = Arc::new(Hub::new());
        let a = "[00:01.00]Kurai heya\n[00:05.00]Mata yume".to_string();
        let b = "[00:01.00]Dark room\n[00:05.00]Dream again".to_string();
        let store = Store::new(&hub, &dir);
        store.offer("t1", vec![a.clone(), b.clone()]);
        assert_eq!(store.info("t1"), Some((2, 0)));
        assert_eq!(hub.lyrics().unwrap().1[0].1, "Kurai heya");
        store.cycle("t1");
        assert_eq!(store.info("t1"), Some((2, 1)));
        assert_eq!(hub.lyrics().unwrap().1[0].1, "Dark room");
        let p = store.previews("t1");
        assert_eq!(p.len(), 2);
        assert!(p[0].starts_with("1 · ") && p[0].contains("Kurai heya") && p[1].contains("Dark room"), "{p:?}");
        store.select("t1", 0);
        assert_eq!(store.info("t1"), Some((2, 0)), "choix direct dans le menu");
        store.select("t1", 1);
        store.set_offset("t1", 0.5);
        assert_eq!(hub.lyrics().unwrap().1[0].0, 1.5, "décalage appliqué aux horodatages");
        store.set_offset("t1", -9.0);
        assert_eq!(hub.lyrics().unwrap().1[0].0, 0.0, "jamais d'horodatage négatif");
        store.set_offset("t1", 0.0);
        assert_eq!(hub.lyrics().unwrap().1[0].0, 1.0);
        store.set_offset("t1", 0.25);
        store.offer("t2", vec![a.clone()]);
        store.cycle("t2");
        assert_eq!(store.info("t2"), Some((1, 0)), "une seule version : rien à changer");
        // nouvelle session : le choix est relu depuis le fichier
        let again = Store::new(&Arc::new(Hub::new()), &dir);
        again.offer("t1", vec![a, b]);
        assert_eq!(again.info("t1"), Some((2, 1)), "choix mémorisé");
        assert_eq!(again.offset("t1"), 0.25, "décalage mémorisé");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn lrc_offset_colon_variant_and_word_tags_are_handled() {
        let l = parse_lrc("[offset:+500]\n[00:10.00]A\n[00:20:50]B\n[00:30.00]<00:30.00>Mot <00:30.40>deux");
        assert_eq!(l[0], (9.5, "A".to_string()), "offset positif : plus tôt");
        assert_eq!(l[1], (20.0, "B".to_string()), "mm:ss:cc (20,50 s) moins l'offset de 0,5 s");
        assert_eq!(l[2].1, "Mot deux", "balises par mot retirées");
        assert_eq!(parse_lrc("[offset:-250]\n[00:01.00]A")[0].0, 1.25);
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
