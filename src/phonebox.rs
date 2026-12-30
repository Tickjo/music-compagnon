//! PhoneBox (<https://github.com/ersinkoc/phonebox>) : un vieux téléphone Android en écran posé sur le bureau.
//!
//! Les « plugins » de PhoneBox sont en lecture seule : ils ne peuvent rien commander. Son widget « Custom HTML », lui, peut
//! lancer des touches. On ajoute donc par son API locale **une page** contenant notre interface (`phonebox.html`) et les
//! quelques touches qu'elle utilise. Une touche relance ce programme avec `--do <action>`, qui transmet l'action à
//! l'application ouverte par le serveur local (le jeton reste dans la configuration, PhoneBox ne le connaît pas). Ce que
//! l'interface affiche (morceau, pochette, paroles, interrupteurs, playlists) est envoyé à `/api/push`.
//!
//! Les autres pages et touches ne sont pas modifiées, et PhoneBox conserve les clés et mots de passe qu'il n'envoie pas.

use crate::manager::Manager;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::Duration;

/// Port par défaut de l'agent PhoneBox sur ce PC.
pub const DEFAULT_URL: &str = "http://127.0.0.1:8765";
pub const DOWNLOAD_URL: &str = "https://github.com/ersinkoc/phonebox#windows-installer";
const PAGE_ID: &str = "music-compagnon";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Added,
    /// Rien à changer : tout y est déjà.
    AlreadyThere,
    /// Rien ne répond : PhoneBox n'est pas installé ou pas lancé.
    NotRunning,
    /// Autre programme sur ce port, ou réponse inattendue : rien n'a été écrit.
    Failed(String),
}

/// Ce qu'il faut savoir de l'application pour installer l'interface.
#[derive(Clone, PartialEq)]
pub struct Keys {
    /// Chemin de ce programme, lancé par chaque touche.
    pub exe: String,
    /// La page de l'interface, traduite.
    pub html: String,
}

/// L'interface du téléphone, avec ses libellés dans la langue choisie.
pub fn page_html() -> String {
    use crate::i18n::tr;
    let actions = crate::hotkeys::actions();
    let short = |id: &str| {
        let label = actions.iter().find(|a| a.id == id).map(|a| tr(&a.label)).unwrap_or_default();
        let label = label.strip_prefix("Overlay : ").or_else(|| label.strip_prefix("Overlay: ")).unwrap_or(&label);
        let mut c = label.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
    };
    let switch = |a: &crate::hotkeys::ActionDef| {
        let key = a.id.strip_prefix("feature_").map(String::from).or_else(|| a.id.strip_prefix("option_").map(|o| format!("opt_{o}")));
        json!({ "id": a.id, "label": short(&a.id), "key": key.unwrap_or_else(|| a.id.clone()) })
    };
    let group = |prefix: &str| actions.iter().filter(|a| a.id.starts_with(prefix)).map(switch).collect::<Vec<_>>();
    let pair = |label: String, less: &str, more: &str, less_text: &str, more_text: &str| json!({ "label": label, "less": less, "more": more, "lessText": less_text, "moreText": more_text });
    let buttons = [("overlay_move", tr("Déplacer l'overlay")), ("open_playlists", tr("Playlists sur le PC"))].map(|(id, label)| json!({ "id": id, "label": label }));
    // ce que l'overlay montre : des pastilles au nom court ; le reste : des interrupteurs
    let shown = [("cover", tr("Pochette")), ("title", tr("Titre")), ("artist", tr("Artiste")), ("album", tr("Album")), ("progress", tr("Progression")), ("buttons", tr("Boutons")), ("service", tr("Service")), ("lyrics", tr("Paroles"))]
        .map(|(k, label)| json!({ "id": format!("option_show_{k}"), "key": format!("opt_show_{k}"), "label": label }));
    let config = json!({
        // le numéro d'une action dans cette liste est ce que la touche « mc-action » reçoit
        "actions": actions.iter().map(|a| a.id.clone()).collect::<Vec<_>>(),
        "features": group("feature_"),
        "platforms": group("platform_"),
        "shown": shown,
        "options": actions.iter().filter(|a| a.id.starts_with("option_") && !a.id.starts_with("option_show_")).map(switch).collect::<Vec<_>>(),
        "pairs": [
            pair(tr("Taille"), "overlay_scale_down", "overlay_scale_up", "−", "+"),
            pair(tr("Opacité"), "overlay_opacity_down", "overlay_opacity_up", "−", "+"),
            pair(tr("Style"), "overlay_style_prev", "overlay_style_next", "‹", "›"),
        ],
        "buttons": buttons,
        "text": { "play": tr("Lecture"), "services": tr("Services"), "platforms": tr("Plateformes"), "nothing": tr("Rien en lecture"), "noLists": tr("Aucune playlist pour l'instant."), "on": tr("Activé"), "off": tr("Désactivé"), "broadcast": tr("Diffusion"), "look": tr("Apparence"), "shown": tr("Affiché sur l'overlay"), "behaviour": tr("Comportement"), "queue": tr("À suivre"), "noQueue": tr("Pas de liste de lecture avec cette plateforme."), "emptyQueue": tr("Rien à suivre"), "all": tr("Tout lire"), "loading": tr("Chargement…"), "tracks": tr("titres"), "emptyList": tr("Cette playlist est vide"), "shuffle": tr("Aléatoire") },
    });
    include_str!("phonebox.html").replace("/*CONFIG*/null", &config.to_string().replace("</", "<\\/"))
}

/// D'où vient une playlist proposée au téléphone.
#[derive(Clone, Debug, PartialEq)]
enum Source {
    /// Dossier de la bibliothèque ; `None` = les fichiers isolés.
    Local(Option<usize>),
    Deezer(String),
    Spotify(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Playlist {
    source: Source,
    name: String,
    count: u64,
    /// Adresse web de sa pochette (vide pour un dossier du PC : on prend celle de ses titres).
    cover: String,
}

/// Ce qui a été envoyé au téléphone, pour comprendre les numéros qu'il renvoie même si la bibliothèque a changé depuis.
#[derive(Default)]
pub struct Remote {
    lists: Vec<Playlist>,
    /// La playlist ouverte en grand, et les identifiants de ses titres (Deezer, Spotify).
    open: Option<Playlist>,
    open_ids: Vec<String>,
    /// Identifiants des titres de la liste de lecture affichée (Deezer).
    queue_ids: Vec<String>,
}

fn remote(mgr: &Manager) -> std::sync::MutexGuard<'_, Remote> {
    mgr.phone.lock().unwrap_or_else(|e| e.into_inner())
}

fn text_of(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// Toutes les playlists : dossiers du PC, puis celles de Deezer et de l'appli Spotify quand elles sont accessibles
/// (les pages web de Spotify et YouTube n'en donnent pas).
fn playlists(mgr: &Manager) -> Vec<Playlist> {
    let mut v: Vec<_> = mgr.library.playlists().into_iter().enumerate().filter(|(_, p)| !p.missing).map(|(i, p)| Playlist { source: Source::Local(Some(i)), name: p.name, count: p.tracks as u64, cover: String::new() }).collect();
    if mgr.library.single_files() > 0 {
        v.push(Playlist { source: Source::Local(None), name: crate::i18n::tr("Fichiers isolés"), count: mgr.library.single_files() as u64, cover: String::new() });
    }
    if crate::config::Choice::Deezer.is_on(&mgr.settings())
        && let Some(list) = mgr.hub.gui_playlists().as_ref().and_then(Value::as_array)
    {
        v.extend(list.iter().map(|p| Playlist { source: Source::Deezer(text_of(p, "id")), name: text_of(p, "title"), count: p.get("count").and_then(Value::as_u64).unwrap_or(0), cover: text_of(p, "cover") }));
    }
    if mgr.spotify_playlists_available()
        && let Some(Ok(list)) = mgr.spotify.playlists()
    {
        v.extend(list.into_iter().map(|p| Playlist { source: Source::Spotify(p.id), name: p.name, count: p.tracks.into(), cover: p.image.unwrap_or_default() }));
    }
    v.truncate(200);
    v
}

fn source_name(s: &Source) -> String {
    match s {
        Source::Local(_) => crate::i18n::tr("Sur le PC"),
        Source::Deezer(_) => "Deezer".into(),
        Source::Spotify(_) => "Spotify".into(),
    }
}

/// Des lignes (titre, artiste, pochette) raccourcies sous la limite de PhoneBox (64 Ko par valeur). Les titres passent
/// d'abord : les pochettes ne sont ajoutées qu'avec la place qui reste.
fn rows(items: impl Iterator<Item = (String, String, String)>) -> Vec<Value> {
    const LIMIT: usize = 55_000;
    let mut size = 0;
    let mut covers = Vec::new();
    let mut list: Vec<Value> = items
        .map(|(t, a, c)| (json!([t.chars().take(70).collect::<String>(), a.chars().take(50).collect::<String>()]), c))
        .map_while(|(v, c)| {
            size += v.to_string().len() + 1;
            (size < LIMIT).then(|| {
                covers.push(c);
                v
            })
        })
        .collect();
    for (row, cover) in list.iter_mut().zip(covers) {
        size += cover.len() + 3;
        if size >= LIMIT {
            break;
        }
        if !cover.is_empty()
            && let Some(row) = row.as_array_mut()
        {
            row.push(json!(cover));
        }
    }
    list
}

/// Les vignettes sont réparties dans plusieurs valeurs : une seule ne doit pas dépasser la limite de PhoneBox.
const THUMB_KEYS: [&str; 8] = ["mc_thumbs0", "mc_thumbs1", "mc_thumbs2", "mc_thumbs3", "mc_thumbs4", "mc_thumbs5", "mc_thumbs6", "mc_thumbs7"];
const THUMB_PART: usize = 55_000;

/// Petites pochettes des fichiers du PC (les autres sont des adresses web, envoyées telles quelles). Une ligne désigne la
/// sienne par « t:clé » ; chaque valeur ne change que si on y ajoute une image, pour ne pas tout renvoyer à chaque titre.
#[derive(Default)]
pub struct Thumbs {
    known: HashMap<PathBuf, (String, String)>,
    parts: [BTreeMap<String, String>; THUMB_KEYS.len()],
    wanted: Vec<(String, String)>,
}

fn small_jpeg(path: &Path) -> Option<(String, String)> {
    use base64::Engine as _;
    use sha2::Digest as _;
    let img = image::load_from_memory(&crate::coverstore::cached(path)?).ok()?.thumbnail(72, 72).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 70).encode_image(&img).ok()?;
    let key: String = sha2::Sha256::digest(&out).iter().take(8).map(|b| format!("{b:02x}")).collect();
    Some((key, format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(out))))
}

impl Thumbs {
    /// Référence de la pochette d'un fichier (vide tant qu'elle n'est pas préparée, ou s'il n'en a pas).
    fn of(&mut self, path: &Path) -> String {
        if !self.known.contains_key(path) {
            let Some(found) = small_jpeg(path) else { return String::new() };
            if self.known.len() >= 2000 {
                self.known.clear();
            }
            self.known.insert(path.to_path_buf(), found);
        }
        let (key, uri) = self.known[path].clone();
        let reference = format!("t:{key}");
        self.wanted.push((key, uri));
        reference
    }

    /// Range les vignettes demandées depuis le dernier appel (les premières demandées passent d'abord) et rend les valeurs à envoyer.
    fn take_parts(&mut self) -> Vec<(&'static str, Value)> {
        let wanted = std::mem::take(&mut self.wanted);
        let needed: HashSet<&String> = wanted.iter().map(|(k, _)| k).collect();
        let size = |p: &BTreeMap<String, String>| p.iter().map(|(k, v)| k.len() + v.len() + 6).sum::<usize>();
        for (key, uri) in &wanted {
            if self.parts.iter().any(|p| p.contains_key(key)) {
                continue;
            }
            let room = |p: &BTreeMap<String, String>| size(p) + key.len() + uri.len() + 6 < THUMB_PART;
            let at = self.parts.iter().position(room).or_else(|| {
                // plein : on libère la première valeur où des images ne servent plus
                let at = self.parts.iter().position(|p| p.keys().any(|k| !needed.contains(k)))?;
                self.parts[at].retain(|k, _| needed.contains(k));
                room(&self.parts[at]).then_some(at)
            });
            if let Some(at) = at {
                self.parts[at].insert(key.clone(), uri.clone());
            }
        }
        THUMB_KEYS.iter().zip(&self.parts).map(|(k, p)| (*k, json!(p))).collect()
    }
}

/// La liste de lecture de la source en cours (`None` : cette plateforme n'en donne pas) et si l'on peut y sauter.
fn queue(mgr: &Manager, state: &Value, thumbs: &mut Thumbs) -> (Option<Vec<Value>>, bool) {
    use crate::config::Platform;
    let mut ids = Vec::new();
    let title = text_of(state, "title");
    let shown = if title.is_empty() {
        (Some(Vec::new()), false)
    } else {
        match Platform::of_state(state) {
            Platform::Local => {
                let view = mgr.local.view();
                let items = view.upcoming.into_iter().zip(view.upcoming_paths).map(|((t, a), p)| (t, a, thumbs.of(&p)));
                (Some(rows(items)), true)
            }
            Platform::Deezer => {
                let items = mgr.hub.gui_tracks("0").and_then(|v| v.as_array().cloned()).unwrap_or_default();
                // à partir du titre qui suit celui en cours
                let from = items.iter().position(|t| text_of(t, "title") == title).map_or(0, |i| i + 1);
                let next: Vec<&Value> = items.iter().skip(from).take(60).collect();
                ids = next.iter().map(|t| text_of(t, "id")).collect();
                (Some(rows(next.iter().map(|t| (text_of(t, "title"), text_of(t, "artist"), text_of(t, "cover"))))), true)
            }
            Platform::Spotify if mgr.spotify_playlists_available() => {
                mgr.spotify_load_queue(false);
                let items = match mgr.spotify.queue() {
                    Some(crate::spotify_api::TrackList::Ready(v)) => v,
                    _ => Vec::new(),
                };
                // Spotify ne permet pas de sauter dans sa file d'attente
                (Some(rows(items.into_iter().take(60).map(|t| (t.title, t.artist, t.image.unwrap_or_default())))), false)
            }
            _ => (None, false),
        }
    };
    remote(mgr).queue_ids = ids;
    shown
}

/// La playlist ouverte en grand sur le téléphone.
fn opened(mgr: &Manager, thumbs: &mut Thumbs) -> Value {
    let Some(list) = remote(mgr).open.clone() else { return Value::Null };
    let n = remote(mgr).lists.iter().position(|p| p.source == list.source);
    let mut ids = Vec::new();
    let mut error = String::new();
    let tracks: Option<Vec<(String, String, String)>> = match &list.source {
        Source::Local(i) => {
            let i = i.unwrap_or_else(|| mgr.library.files_index());
            let tracks = mgr.library.tracks(i);
            // au-delà de quelques centaines, la place manque de toute façon pour d'autres images
            Some(tracks.iter().enumerate().map(|(n, p)| {
                let e = crate::audiolib::entry_from_path(p);
                (e.title, e.artist, if n < 300 { thumbs.of(p) } else { String::new() })
            }).collect())
        }
        Source::Deezer(id) => mgr.hub.gui_tracks(id).and_then(|v| v.as_array().cloned()).map(|v| {
            ids = v.iter().map(|t| text_of(t, "id")).collect();
            v.iter().map(|t| (text_of(t, "title"), text_of(t, "artist"), text_of(t, "cover"))).collect()
        }),
        Source::Spotify(id) => match mgr.spotify.tracks(id) {
            Some(crate::spotify_api::TrackList::Ready(v)) => {
                ids = v.iter().map(|t| t.id.clone()).collect();
                Some(v.into_iter().map(|t| (t.title, t.artist, t.image.unwrap_or_default())).collect())
            }
            Some(crate::spotify_api::TrackList::Failed(e)) => {
                error = crate::i18n::tr(&e);
                None
            }
            _ => None,
        },
    };
    remote(mgr).open_ids = ids;
    json!({ "n": n, "loading": tracks.is_none() && error.is_empty(), "error": error, "tracks": tracks.map(|t| rows(t.into_iter())).unwrap_or_default() })
}

fn keys_of() -> Keys {
    Keys { exe: std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(), html: page_html() }
}

/// Exécute une action reçue du téléphone : celles des raccourcis, plus celles qui portent un nombre.
pub fn perform(mgr: &Arc<Manager>, id: &str) -> Result<(), String> {
    if id == "shuffle" {
        return mgr.toggle_shuffle().map_err(String::from);
    }
    let Some((verb, n)) = id.split_once(':') else { return crate::hotkeys::perform(mgr, id) };
    let n = n.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0).ok_or("nombre attendu")?;
    match verb {
        "action" => {
            let a = crate::hotkeys::actions().into_iter().nth(n as usize).ok_or("action inconnue")?;
            crate::hotkeys::perform(mgr, &a.id)
        }
        "volume" => crate::hotkeys::set_volume(mgr, n / 100.0),
        "seek" => {
            let dur = mgr.hub.last_state().and_then(|s| s.get("duration").and_then(Value::as_f64)).filter(|d| *d > 0.0).ok_or("durée inconnue")?;
            mgr.hub.command_from_gui(json!({ "action": "seek", "seconds": (dur * n / 1000.0).min((dur - 1.0).max(0.0)) })).map_err(|e| e.to_string())
        }
        "playlist" => {
            let list = remote(mgr).lists.get(n as usize).cloned().ok_or("playlist introuvable")?;
            play(mgr, &list, None)
        }
        "open" => {
            let list = remote(mgr).lists.get(n as usize).cloned().ok_or("playlist introuvable")?;
            match &list.source {
                Source::Deezer(id) => mgr.hub.gui_request(json!({ "action": "getTracks", "playlistId": id })).map(drop)?,
                Source::Spotify(id) => mgr.spotify_load_tracks(id, false),
                Source::Local(_) => {}
            }
            remote(mgr).open = Some(list);
            Ok(())
        }
        "track" => {
            let list = remote(mgr).open.clone().ok_or("aucune playlist ouverte")?;
            play(mgr, &list, Some(n as usize))
        }
        "jump" => {
            let n = n as usize;
            let state = mgr.hub.last_state().unwrap_or(Value::Null);
            match crate::config::Platform::of_state(&state) {
                crate::config::Platform::Local => mgr.local.jump(n + 1),
                crate::config::Platform::Deezer => {
                    let id = remote(mgr).queue_ids.get(n).cloned().ok_or("titre introuvable")?;
                    mgr.hub.gui_request(json!({ "action": "playPlaylist", "playlistId": "0", "trackId": id }))?;
                }
                _ => return Err("liste de lecture non modifiable".into()),
            }
            Ok(())
        }
        _ => Err("action inconnue".into()),
    }
}

/// Lance une playlist, depuis le début ou à partir du titre `from`.
fn play(mgr: &Arc<Manager>, list: &Playlist, from: Option<usize>) -> Result<(), String> {
    let track = || from.map(|i| remote(mgr).open_ids.get(i).cloned().ok_or("titre introuvable")).transpose();
    match &list.source {
        Source::Local(index) => {
            if !crate::config::Choice::Local.is_on(&mgr.settings()) {
                mgr.set_choice(crate::config::Choice::Local, true);
            }
            match index {
                Some(i) => mgr.local.play_playlist(*i, from.unwrap_or(0)),
                None => mgr.local.play_files(from.unwrap_or(0)),
            }
        }
        Source::Deezer(id) => {
            let mut msg = json!({ "action": "playPlaylist", "playlistId": id });
            if let Some(track) = track()? {
                msg["trackId"] = json!(track);
            }
            mgr.hub.gui_request(msg)?;
        }
        Source::Spotify(id) => mgr.spotify_play_playlist(id, track()?.as_deref(), false),
    }
    Ok(())
}

/// Ce qui suit `--do` sur la ligne de commande : « play_pause », ou « volume 30 » (rendu en « volume:30 »).
/// PhoneBox n'accepte un nombre que comme argument à part, d'où les deux mots.
pub fn action_of(mut args: impl Iterator<Item = String>) -> Option<String> {
    let verb = args.next()?;
    Some(match args.next() {
        Some(n) => format!("{verb}:{n}"),
        None => verb,
    })
}

/// Les touches dont l'interface se sert : (identifiant, argument de `--do`, libellé, plus grand nombre accepté).
const KEYS: [(&str, &str, &str, Option<u32>); 11] = [
    ("mc-play", "play_pause", "Lecture / pause", None),
    ("mc-prev", "prev", "Titre précédent", None),
    ("mc-shuffle", "shuffle", "Aléatoire", None),
    ("mc-next", "next", "Titre suivant", None),
    ("mc-action", "action {value}", "Réglage", Some(99)),
    ("mc-volume", "volume {value}", "Volume", Some(100)),
    ("mc-seek", "seek {value}", "Position", Some(1000)),
    ("mc-playlist", "playlist {value}", "Playlist", Some(999)),
    ("mc-open", "open {value}", "Ouvrir une playlist", Some(999)),
    ("mc-track", "track {value}", "Titre d'une playlist", Some(9999)),
    ("mc-jump", "jump {value}", "Liste de lecture", Some(999)),
];

/// Pages de la version d'essai précédente (des grilles de touches), à retirer.
const OLD_PAGES: [&str; 3] = ["mc-reglages", "mc-overlay", "mc-playlists"];

/// Met les réglages de PhoneBox à jour et dit s'ils ont changé. `add` : l'utilisateur le demande, on installe.
/// Sinon (au démarrage) on ne fait qu'entretenir ce qui est déjà là.
pub fn update(settings: &mut Value, keys: &Keys, add: bool) -> Result<bool, String> {
    let before = settings.clone();
    let root = settings.as_object_mut().ok_or("réglages illisibles")?;
    if !root.get("pages").and_then(Value::as_array).is_some_and(|p| !p.is_empty()) {
        return Err("réglages sans pages".into());
    }
    let list = root.entry("shortcuts").or_insert_with(|| json!([]));
    let list = list.as_array_mut().ok_or("touches illisibles")?;
    let ours = |s: &Value| s["id"].as_str().is_some_and(|i| i.starts_with("mc-")) && s["args"].as_str().is_some_and(|a| a.starts_with("--do "));
    if !add && !list.iter().any(ours) {
        *settings = before;
        return Ok(false);
    }
    list.retain(|s| !(ours(s) && !KEYS.iter().any(|k| s["id"] == k.0)));
    for (id, action, label, max) in KEYS {
        let at = match list.iter().position(|s| s["id"] == id) {
            // une touche de l'utilisateur porte ce nom : on n'y touche pas
            Some(i) if !ours(&list[i]) => continue,
            Some(i) => i,
            None => {
                list.push(json!({ "id": id, "label": format!("Music Compagnon : {}", crate::i18n::tr(label)), "icon": "🎵", "color": "#2563eb" }));
                list.len() - 1
            }
        };
        let s = &mut list[at];
        s["cmd"] = json!(keys.exe);
        s["args"] = json!(format!("--do {action}"));
        if let Some(max) = max {
            s["value"] = json!({ "min": 0, "max": max, "step": 1 });
        }
    }

    let pages = root.get_mut("pages").and_then(Value::as_array_mut).ok_or("réglages sans pages")?;
    let all_ours = |p: &Value| p["widgets"].as_array().is_some_and(|w| w.iter().all(|w| w["id"].as_str().is_some_and(|i| i.starts_with("mc-"))));
    pages.retain(|p| !(OLD_PAGES.iter().any(|id| p["id"] == *id) && all_ours(p)));
    let app = json!([{ "id": "mc-app", "type": "html", "x": 0, "y": 0, "w": 12, "h": 6, "options": { "html": keys.html, "transparent": true } }]);
    match pages.iter_mut().find(|p| p["id"] == PAGE_ID) {
        Some(p) => {
            if let Some(w) = p["widgets"].as_array_mut().and_then(|w| w.iter_mut().find(|w| w["id"] == "mc-app")) {
                w["options"]["html"] = json!(keys.html);
            } else if all_ours(p) {
                p["widgets"] = app;
            }
        }
        None if add => pages.push(json!({ "id": PAGE_ID, "title": "Music Compagnon", "icon": "🎵", "enabled": true, "widgets": app })),
        None => {}
    }
    Ok(*settings != before)
}

/// Ce que l'interface du téléphone affiche : une valeur par sujet, renvoyée seulement quand elle change.
fn display(mgr: &Manager, covers: &mut (String, Value), thumbs: &mut Thumbs) -> Vec<(&'static str, Value)> {
    let state = mgr.hub.last_state().unwrap_or(Value::Null);
    let text = |k: &str| state.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let age = state.get("ts").and_then(Value::as_f64).map_or(0, |ts| {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
        (now - ts).clamp(0.0, 3_600_000.0) as u128
    });
    let playing = state.get("playing").and_then(Value::as_bool).unwrap_or(false);
    let now = json!({
        "title": text("title"), "artist": text("artist"), "playing": playing,
        "position": crate::state::live_position(&state, age).floor(),
        "duration": state.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
        "rate": state.get("rate").and_then(Value::as_f64).unwrap_or(1.0),
        "volume": state.get("volume").and_then(Value::as_f64).unwrap_or(0.0),
        "shuffle": mgr.shuffle_of(&state).map(|on| on == Some(true)),
    });
    let source = Some(text("cover")).filter(|c| !c.is_empty()).unwrap_or_else(|| text("coverWeb"));
    if covers.0 != source {
        *covers = (source.clone(), json!(phone_cover(&source)));
    }
    let lines = mgr.hub.lyrics().map(|(_, l)| l.iter().take(400).map(|(t, s)| json!([t, s.chars().take(100).collect::<String>()])).collect::<Vec<_>>()).unwrap_or_default();
    let toggles: serde_json::Map<String, Value> = mgr.features_snapshot().into_iter().filter(|(_, v)| v.is_boolean()).collect();
    let all = playlists(mgr);
    // la liste de lecture et la playlist ouverte d'abord : leurs pochettes passent avant celles des cartes
    let (next, jump) = queue(mgr, &state, thumbs);
    let open = opened(mgr, thumbs);
    let lists: Vec<Value> = all
        .iter()
        .map(|p| {
            let cover = match p.source {
                Source::Local(i) => {
                    let i = i.unwrap_or_else(|| mgr.library.files_index());
                    mgr.library.tracks(i).iter().take(5).map(|t| thumbs.of(t)).find(|c| !c.is_empty()).unwrap_or_default()
                }
                _ => p.cover.clone(),
            };
            json!([p.name.chars().take(70).collect::<String>(), source_name(&p.source), p.count, cover])
        })
        .collect();
    remote(mgr).lists = all;
    let mut shown = thumbs.take_parts();
    shown.extend([
        ("mc_now", now),
        ("mc_cover", covers.1.clone()),
        ("mc_lyrics", json!(lines)),
        ("mc_toggles", Value::Object(toggles)),
        ("mc_lists", json!(lists)),
        ("mc_queue", json!({ "items": next, "jump": jump })),
        ("mc_open", open),
    ]);
    shown
}

/// Adresse de la pochette pour le téléphone : une adresse web telle quelle, une image du PC réduite et intégrée
/// (PhoneBox refuse plus de 64 Ko par valeur).
fn phone_cover(source: &str) -> String {
    use base64::Engine as _;
    if source.starts_with("https://") {
        return source.to_string();
    }
    let small = || {
        let bytes = crate::cover::local_bytes(source)?;
        let img = image::load_from_memory(&bytes).ok()?.thumbnail(300, 300).to_rgb8();
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 75).encode_image(&img).ok()?;
        Some(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
    };
    small().filter(|s| s.len() < 60_000).unwrap_or_default()
}

fn http() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(8)).build()
}

/// Met à jour les touches et les pages chez l'agent à l'adresse `base` (voir `update`).
/// Réessaie une fois si les réglages ont changé entre-temps.
pub async fn connect(base: &str, keys: &Keys, add: bool) -> Outcome {
    let client = match http() {
        Ok(c) => c,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    // Vérifier qu'on parle bien à PhoneBox avant de lui écrire quoi que ce soit.
    let info = match client.get(format!("{base}/api/info")).send().await {
        Ok(r) => r,
        Err(e) if e.is_connect() => return Outcome::NotRunning,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    let info: Value = serde_json::from_slice(&info.bytes().await.unwrap_or_default()).unwrap_or_default();
    if info.get("version").is_none() || info.get("configPath").is_none() {
        return Outcome::Failed("ce n'est pas PhoneBox qui répond sur ce port".into());
    }
    match write_page(&client, base, keys, add).await {
        Ok(Some(o)) => o,
        Ok(None) => write_page(&client, base, keys, add).await.ok().flatten().unwrap_or_else(|| Outcome::Failed("les réglages changent en même temps, réessaie".into())),
        Err(e) => Outcome::Failed(e),
    }
}

/// `Ok(None)` : conflit de version, à recommencer.
async fn write_page(client: &reqwest::Client, base: &str, keys: &Keys, add: bool) -> Result<Option<Outcome>, String> {
    let url = format!("{base}/api/settings");
    let r = client.get(&url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let version = r.headers().get("x-config-version").and_then(|v| v.to_str().ok()).map(str::to_string).ok_or("version des réglages absente")?;
    let mut settings: Value = serde_json::from_slice(&r.bytes().await.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if !update(&mut settings, keys, add)? {
        return Ok(Some(Outcome::AlreadyThere));
    }
    let r = client
        .put(&url)
        .header("content-type", "application/json")
        .header("x-config-version", version)
        .body(settings.to_string())
        .send()
        .await
        .map_err(|e| e.to_string())?;
    match r.status().as_u16() {
        200 => Ok(Some(Outcome::Added)),
        409 => Ok(None),
        code => {
            let body: Value = serde_json::from_slice(&r.bytes().await.unwrap_or_default()).unwrap_or_default();
            Err(body.get("error").and_then(Value::as_str).map_or_else(|| format!("erreur {code}"), str::to_string))
        }
    }
}

/// Demande de l'utilisateur, depuis l'interface : installe l'interface sur le téléphone.
pub async fn add_keys() -> Outcome {
    connect(DEFAULT_URL, &keys_of(), true).await
}

/// Tant que PhoneBox est activé : garde l'interface du téléphone à jour (version, langue) et lui envoie ce qu'elle affiche
/// (tout est renvoyé de temps en temps, PhoneBox l'oubliant à son redémarrage).
pub fn spawn(mgr: Weak<Manager>, base: &'static str) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let Ok(client) = http() else { return };
        let mut sent: std::collections::HashMap<&str, Value> = Default::default();
        let mut covers = (String::new(), json!(""));
        let mut synced: Option<Keys> = None;
        let mut playing = String::new();
        let mut asked: Option<u64> = None;
        let mut thumbs = Thumbs::default();
        let mut shuffled = Value::Null;
        for tick in 0u64.. {
            let Some(m) = mgr.upgrade() else { return };
            // demander à Deezer et Spotify ce que le téléphone affiche (playlists, liste de lecture au changement de titre)
            let title = m.hub.last_state().map(|s| text_of(&s, "title")).unwrap_or_default();
            if crate::config::Choice::Deezer.is_on(&m.settings()) {
                // tant que le navigateur n'est pas là la demande échoue : on la retente aussitôt ; partie, on lui laisse 30 s
                if m.hub.gui_playlists().is_none() && asked.is_none_or(|at| tick >= at + 30) && m.hub.gui_request(json!({ "action": "getPlaylists" })).is_ok() {
                    asked = Some(tick);
                }
                let shuffle = m.hub.last_state().map(|s| s["shuffle"].clone()).unwrap_or_default();
                if title != playing || shuffle != shuffled || tick % 30 == 0 {
                    let _ = m.hub.gui_request(json!({ "action": "getTracks", "playlistId": "0" }));
                }
            }
            playing = title;
            shuffled = m.hub.last_state().map(|s| s["shuffle"].clone()).unwrap_or_default();
            if tick % 30 == 0 && m.spotify_playlists_available() {
                m.spotify_load_playlists(false);
            }
            let shown = display(&m, &mut covers, &mut thumbs);
            drop(m);
            // toutes les 30 s : tout renvoyer, et réessayer si PhoneBox n'était pas lancé
            if tick % 30 == 0 {
                // les vignettes sont lourdes et PhoneBox les garde : on ne les renvoie que si elles changent
                sent.retain(|key, _| THUMB_KEYS.contains(key));
                let keys = keys_of();
                if synced.as_ref() != Some(&keys) && matches!(connect(base, &keys, false).await, Outcome::Added | Outcome::AlreadyThere) {
                    synced = Some(keys);
                }
            }
            for (key, value) in shown {
                if sent.get(key) == Some(&value) {
                    continue;
                }
                let r = client.post(format!("{base}/api/push/{key}")).header("content-type", "application/json").body(value.to_string()).send().await;
                if r.is_err() {
                    break;
                }
                sent.insert(key, value);
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    })
}

/// `--do <action>` : transmet l'action à l'application déjà ouverte.
pub async fn send_action(port: u16, token: &str, action: &str) -> Result<(), String> {
    use tokio_tungstenite::tungstenite::Message;
    let go = async {
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}")).await.map_err(|_| "Music Compagnon n'est pas ouvert".to_string())?;
        for m in [json!({ "type": "hello", "role": "control", "token": token }), json!({ "type": "action", "id": action })] {
            ws.send(Message::text(m.to_string())).await.map_err(|e| e.to_string())?;
        }
        while let Some(Ok(m)) = ws.next().await {
            if let Ok(v) = serde_json::from_str::<Value>(m.to_text().unwrap_or_default())
                && v["type"] == "result"
            {
                let _ = ws.close(None).await;
                return if v["ok"] == true { Ok(()) } else { Err(v["error"].as_str().unwrap_or("refusé").to_string()) };
            }
        }
        Err("refusé".to_string())
    };
    tokio::time::timeout(Duration::from_secs(5), go).await.map_err(|_| "pas de réponse".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Keys {
        Keys { exe: r"C:\Apps\mc.exe".into(), html: "<div>v1</div>".into() }
    }

    fn by_id<'a>(s: &'a Value, list: &str, id: &str) -> Option<&'a Value> {
        s[list].as_array().unwrap().iter().find(|v| v["id"] == id)
    }

    #[test]
    fn one_page_and_its_keys_are_installed_without_touching_the_rest() {
        let before = json!({"weather": {"city": "Lyon"}, "pages": [{"id": "home", "widgets": [{"id": "m", "type": "media"}]}], "shortcuts": [{"id": "calc", "cmd": "calc.exe"}]});
        let mut s = before.clone();
        assert_eq!(update(&mut s, &keys(), false), Ok(false), "rien n'est ajouté sans demande");
        assert_eq!(update(&mut s, &keys(), true), Ok(true));
        assert_eq!(s["weather"], before["weather"]);
        assert_eq!(s["pages"][0], before["pages"][0], "la lecture en cours de PhoneBox reste la sienne");
        assert_eq!(s["shortcuts"][0], before["shortcuts"][0]);
        assert_eq!(s["pages"].as_array().unwrap().len(), 2);
        assert_eq!(s["shortcuts"].as_array().unwrap().len(), 1 + KEYS.len());
        assert_eq!(by_id(&s, "shortcuts", "mc-volume").unwrap()["value"]["max"], 100);
        let once = s.clone();
        assert_eq!(update(&mut s, &keys(), true), Ok(false));
        assert_eq!(s, once);
        assert!(update(&mut json!({}), &keys(), true).is_err(), "réglages inattendus : on n'écrit rien");
    }

    #[test]
    fn the_previous_grids_are_replaced_and_a_new_version_updates_the_page() {
        let mut s = json!({
            "pages": [{"id": "home"}, {"id": PAGE_ID, "widgets": [{"id": "mc-media"}, {"id": "mc-lyrics"}]}, {"id": "mc-overlay", "widgets": [{"id": "mc-overlay-keys"}]}],
            "shortcuts": [{"id": "mc-mute", "args": "--do mute"}, {"id": "mc-next", "args": "--do next", "label": "Zappe"}],
        });
        assert_eq!(update(&mut s, &keys(), false), Ok(true));
        assert!(by_id(&s, "pages", "mc-overlay").is_none() && by_id(&s, "shortcuts", "mc-mute").is_none());
        assert_eq!(by_id(&s, "pages", PAGE_ID).unwrap()["widgets"][0]["id"], "mc-app");
        assert_eq!(by_id(&s, "shortcuts", "mc-next").unwrap()["label"], "Zappe", "le nom choisi reste");
        let new = Keys { exe: r"D:\mc.exe".into(), html: "<div>v2</div>".into() };
        assert_eq!(update(&mut s, &new, false), Ok(true));
        assert_eq!(by_id(&s, "pages", PAGE_ID).unwrap()["widgets"][0]["options"]["html"], "<div>v2</div>");
        assert_eq!(by_id(&s, "shortcuts", "mc-play").unwrap()["cmd"], r"D:\mc.exe");
    }

    #[test]
    fn phonebox_accepts_every_number_key() {
        for (id, args, _, max) in KEYS {
            // règle de PhoneBox (ShortcutValues.Embedded) : `{value}` doit être un argument à lui tout seul
            assert_eq!(args.split(' ').any(|w| w == "{value}"), max.is_some(), "{id}");
            assert!(args.split(' ').all(|w| w == "{value}" || !w.contains("{value}")), "{id}");
        }
        let sent = |line: &str| action_of(line.split(' ').map(String::from));
        assert_eq!(sent("volume 30").as_deref(), Some("volume:30"));
        assert_eq!(sent("play_pause").as_deref(), Some("play_pause"));
    }

    #[test]
    fn a_huge_playlist_still_fits_in_one_phonebox_value() {
        let sent = rows((0..5000).map(|i| (format!("{i} {}", "é".repeat(200)), "artiste".repeat(30), "https://x/".repeat(9))));
        assert!(!sent.is_empty() && json!({ "n": 0, "tracks": sent }).to_string().len() < 64 * 1024);
        // les pochettes ne prennent jamais la place d'un titre
        let bare = rows((0..5000).map(|i| (i.to_string(), "a".into(), String::new()))).len();
        assert_eq!(rows((0..5000).map(|i| (i.to_string(), "a".into(), "c".repeat(80)))).len(), bare);
    }

    #[test]
    fn thumbnails_are_split_into_values_that_phonebox_accepts() {
        let mut thumbs = Thumbs::default();
        for n in 0..100 {
            thumbs.known.insert(PathBuf::from(n.to_string()), (format!("k{n}"), "x".repeat(3000)));
        }
        let refs: Vec<String> = (0..100).map(|n| thumbs.of(Path::new(&n.to_string()))).collect();
        assert_eq!(refs[7], "t:k7");
        let parts = thumbs.take_parts();
        assert!(parts.iter().all(|(_, v)| v.to_string().len() < 64 * 1024));
        assert_eq!(parts.iter().map(|(_, v)| v.as_object().unwrap().len()).sum::<usize>(), 100);
        // le même affichage ne change aucune valeur : rien à renvoyer
        (0..100).for_each(|n| { thumbs.of(Path::new(&n.to_string())); });
        assert_eq!(thumbs.take_parts(), parts);
    }

    #[tokio::test]
    async fn the_shuffle_key_reaches_the_browser() {
        let dir = std::env::temp_dir().join(format!("pb-sh-{}", crate::config::random_token(6)));
        let mgr = Manager::new(tokio::runtime::Handle::current(), dir, crate::config::BridgeConfig { port: 0, token: "t".into() }, Default::default());
        mgr.hub.set_flags(crate::state::Flags::ALL_ON);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        mgr.hub.register(crate::state::Role::Extension, tx).unwrap();
        mgr.hub.from_extension(json!({"type": "state", "state": {"title": "t", "artist": "a", "playing": true, "shuffle": false}}));
        perform(&mgr, "shuffle").unwrap();
        let sent = std::iter::from_fn(|| rx.try_recv().ok()).any(|m| matches!(m, crate::state::Out::Text(t) if t.contains("\"action\":\"shuffle\"") && t.contains("\"on\":true")));
        assert!(sent);
    }

    #[test]
    fn the_interface_names_every_action() {
        let html = page_html();
        assert!(!html.contains("/*CONFIG*/"));
        for a in crate::hotkeys::actions() {
            assert!(html.contains(&format!("\"{}\"", a.id)), "{}", a.id);
        }
        assert!(crate::hotkeys::actions().len() <= 100, "la touche mc-action accepte 0 à 99");
    }

    /// Faux agent : répond dans l'ordre et garde les requêtes reçues.
    async fn fake(replies: Vec<(&'static str, &'static str, &'static str)>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            for (status, header, body) in replies {
                let (mut s, _) = l.accept().await.unwrap();
                let mut req = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = s.read(&mut buf).await.unwrap();
                    req.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&req).to_lowercase();
                    let done = text.split_once("\r\n\r\n").is_some_and(|(head, got)| {
                        let want = head.lines().find_map(|l| l.strip_prefix("content-length: ")).map_or(0, |v| v.parse::<usize>().unwrap());
                        got.len() >= want
                    });
                    if done || n == 0 {
                        break;
                    }
                }
                log.lock().unwrap().push(String::from_utf8_lossy(&req).into_owned());
                let reply = format!("HTTP/1.1 {status}\r\n{header}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                s.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        (url, seen)
    }

    const INFO: (&str, &str, &str) = ("200 OK", "X-A: 1", r#"{"version":"0.13.6","configPath":"c"}"#);

    #[tokio::test]
    async fn the_page_is_sent_back_with_the_version_and_a_conflict_is_retried() {
        let settings = r#"{"pages":[{"id":"home"}]}"#;
        let (url, seen) = fake(vec![
            INFO,
            ("200 OK", "X-Config-Version: 4", settings),
            ("409 Conflict", "X-A: 1", "{}"),
            ("200 OK", "X-Config-Version: 5", settings),
            ("200 OK", "X-A: 1", "{}"),
        ])
        .await;
        assert_eq!(connect(&url, &keys(), true).await, Outcome::Added);
        let seen = seen.lock().unwrap();
        let put = seen[4].to_lowercase();
        assert!(put.starts_with("put /api/settings") && put.contains("x-config-version: 5") && put.contains("music-compagnon"), "{put}");
    }

    #[tokio::test]
    async fn another_program_on_the_port_is_never_written_to() {
        let (url, seen) = fake(vec![("200 OK", "X-A: 1", "<html>")]).await;
        assert!(matches!(connect(&url, &keys(), true).await, Outcome::Failed(_)));
        assert_eq!(seen.lock().unwrap().len(), 1);
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert_eq!(connect(&format!("http://{free}"), &keys(), true).await, Outcome::NotRunning);
    }
}
