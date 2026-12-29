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
    let buttons = ["overlay_move", "open_playlists"].map(|id| json!({ "id": id, "label": short(id) }));
    let config = json!({
        // le numéro d'une action dans cette liste est ce que la touche « mc-action » reçoit
        "actions": actions.iter().map(|a| a.id.clone()).collect::<Vec<_>>(),
        "features": group("feature_"),
        "platforms": group("platform_"),
        "options": group("option_"),
        "pairs": [
            pair(tr("Taille"), "overlay_scale_down", "overlay_scale_up", "−", "+"),
            pair(tr("Opacité"), "overlay_opacity_down", "overlay_opacity_up", "−", "+"),
            pair(tr("Style"), "overlay_style_prev", "overlay_style_next", "‹", "›"),
        ],
        "buttons": buttons,
        "text": { "play": tr("Lecture"), "services": tr("Services"), "platforms": tr("Plateformes"), "nothing": tr("Rien en lecture"), "noLists": tr("Aucune musique locale pour l'instant.") },
    });
    include_str!("phonebox.html").replace("/*CONFIG*/null", &config.to_string().replace("</", "<\\/"))
}

/// Les playlists locales proposées en ce moment : (dossier, nom affiché) ; dossier `None` = les fichiers isolés.
fn playlists(mgr: &Manager) -> Vec<(Option<usize>, String)> {
    let mut v: Vec<_> = mgr.library.playlists().into_iter().enumerate().filter(|(_, p)| !p.missing).map(|(i, p)| (Some(i), p.name)).collect();
    if mgr.library.single_files() > 0 {
        v.push((None, crate::i18n::tr("Fichiers isolés")));
    }
    v
}

fn keys_of() -> Keys {
    Keys { exe: std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(), html: page_html() }
}

/// Exécute une action reçue du téléphone : celles des raccourcis, plus celles qui portent un nombre.
pub fn perform(mgr: &Arc<Manager>, id: &str) -> Result<(), String> {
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
            let (index, _) = playlists(mgr).into_iter().nth(n as usize).ok_or("playlist introuvable")?;
            if !crate::config::Choice::Local.is_on(&mgr.settings()) {
                mgr.set_choice(crate::config::Choice::Local, true);
            }
            match index {
                Some(i) => mgr.local.play_playlist(i, 0),
                None => mgr.local.play_files(0),
            }
            Ok(())
        }
        _ => Err("action inconnue".into()),
    }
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
const KEYS: [(&str, &str, &str, Option<u32>); 7] = [
    ("mc-play", "play_pause", "Lecture / pause", None),
    ("mc-prev", "prev", "Titre précédent", None),
    ("mc-next", "next", "Titre suivant", None),
    ("mc-action", "action {value}", "Réglage", Some(99)),
    ("mc-volume", "volume {value}", "Volume", Some(100)),
    ("mc-seek", "seek {value}", "Position", Some(1000)),
    ("mc-playlist", "playlist {value}", "Playlist", Some(999)),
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
fn display(mgr: &Manager, covers: &mut (String, Value)) -> Vec<(&'static str, Value)> {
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
    });
    let source = Some(text("cover")).filter(|c| !c.is_empty()).unwrap_or_else(|| text("coverWeb"));
    if covers.0 != source {
        *covers = (source.clone(), json!(phone_cover(&source)));
    }
    let lines = mgr.hub.lyrics().map(|(_, l)| l.iter().take(400).map(|(t, s)| json!([t, s.chars().take(100).collect::<String>()])).collect::<Vec<_>>()).unwrap_or_default();
    let toggles: serde_json::Map<String, Value> = mgr.features_snapshot().into_iter().filter(|(_, v)| v.is_boolean()).collect();
    vec![
        ("mc_now", now),
        ("mc_cover", covers.1.clone()),
        ("mc_lyrics", json!(lines)),
        ("mc_toggles", Value::Object(toggles)),
        ("mc_lists", json!(playlists(mgr).into_iter().map(|p| p.1).collect::<Vec<_>>())),
    ]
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
        for tick in 0u64.. {
            let Some(m) = mgr.upgrade() else { return };
            let shown = display(&m, &mut covers);
            drop(m);
            // toutes les 30 s : tout renvoyer, et réessayer si PhoneBox n'était pas lancé
            if tick % 30 == 0 {
                sent.clear();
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
