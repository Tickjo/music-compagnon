//! PhoneBox (<https://github.com/ersinkoc/phonebox>) : un vieux téléphone Android en écran posé sur le bureau.
//!
//! Les « plugins » de PhoneBox sont en lecture seule : ils ne peuvent rien commander. Pour piloter toute l'application,
//! comme le Stream Deck, on ajoute par son API locale des **touches** (« shortcuts ») et des pages. Une touche relance
//! ce programme avec `--do <action>`, qui transmet l'action à l'application ouverte par le serveur local (le jeton reste
//! dans la configuration, PhoneBox ne le connaît pas). L'état des interrupteurs est envoyé à `/api/push`.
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

/// Ce qu'il faut savoir de l'application pour fabriquer les touches.
pub struct Keys {
    /// Chemin de ce programme, lancé par chaque touche.
    pub exe: String,
    /// Playlists locales : (identifiant stable, nom affiché).
    pub playlists: Vec<(String, String)>,
}

/// Identifiant stable d'un dossier (FNV-1a) : survit aux changements d'ordre, sans guillemets à gérer sur la ligne de commande.
pub fn folder_id(path: &str) -> String {
    format!("{:016x}", path.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)))
}

/// Les playlists proposées en ce moment (dossiers, puis fichiers isolés).
fn playlists(mgr: &Manager) -> Vec<(String, String)> {
    let mut v: Vec<_> = mgr.library.playlists().into_iter().filter(|p| !p.missing).map(|p| (folder_id(&p.path), p.name)).collect();
    if mgr.library.single_files() > 0 {
        v.push(("files".into(), crate::i18n::tr("Fichiers isolés")));
    }
    v
}

fn keys_of(mgr: &Manager) -> Keys {
    Keys { exe: std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(), playlists: playlists(mgr) }
}

/// Exécute une action reçue d'une touche du téléphone.
pub fn perform(mgr: &Arc<Manager>, id: &str) -> Result<(), String> {
    let Some(list) = id.strip_prefix("playlist:") else { return crate::hotkeys::perform(mgr, id) };
    let index = if list == "files" { None } else { Some(mgr.library.playlists().iter().position(|p| folder_id(&p.path) == list).ok_or("playlist introuvable")?) };
    if !crate::config::Choice::Local.is_on(&mgr.settings()) {
        mgr.set_choice(crate::config::Choice::Local, true);
    }
    match index {
        Some(i) => mgr.local.play_playlist(i, 0),
        None => mgr.local.play_files(0),
    }
    Ok(())
}

/// Nom de l'interrupteur (voir `Manager::features_snapshot`) qui dit si l'action est « allumée ».
fn feature_key(action: &str) -> Option<String> {
    if let Some(f) = action.strip_prefix("feature_") {
        Some(f.into())
    } else if let Some(o) = action.strip_prefix("option_") {
        Some(format!("opt_{o}"))
    } else if action.starts_with("platform_") {
        Some(action.into())
    } else {
        (action == "overlay_move").then(|| "moving".into())
    }
}

fn look(action: &str) -> (&'static str, &'static str) {
    match action {
        "play_pause" => ("⏯️", "#2563eb"),
        "prev" => ("⏮️", "#2563eb"),
        "next" => ("⏭️", "#2563eb"),
        "seek_back" => ("⏪", "#475569"),
        "seek_forward" => ("⏩", "#475569"),
        "volume_down" => ("🔉", "#475569"),
        "volume_up" => ("🔊", "#475569"),
        "mute" => ("🔇", "#475569"),
        "feature_discord" => ("💬", "#5865f2"),
        "feature_overlay" => ("🖼️", "#0d9488"),
        "feature_minecraft" => ("⛏️", "#16a34a"),
        "feature_taskbar" => ("📊", "#0d9488"),
        "feature_stream" => ("📡", "#0d9488"),
        "overlay_scale_up" => ("➕", "#475569"),
        "overlay_scale_down" => ("➖", "#475569"),
        "overlay_opacity_up" => ("🔆", "#475569"),
        "overlay_opacity_down" => ("🔅", "#475569"),
        "overlay_style_next" => ("▶️", "#475569"),
        "overlay_style_prev" => ("◀️", "#475569"),
        "overlay_move" => ("✋", "#475569"),
        "open_playlists" => ("📂", "#475569"),
        a if a.starts_with("platform_") => ("🎧", "#7c3aed"),
        _ => ("👁️", "#0d9488"),
    }
}

const TRANSPORT: [&str; 8] = ["prev", "seek_back", "play_pause", "seek_forward", "next", "volume_down", "mute", "volume_up"];

fn key_id(action: &str) -> String {
    format!("mc-{}", action.replace('_', "-"))
}

/// Toutes les touches voulues : (identifiant, argument de `--do`, libellé).
fn wanted(keys: &Keys) -> Vec<(String, String, String)> {
    let mut v: Vec<_> = crate::hotkeys::actions()
        .into_iter()
        .map(|a| {
            let label = crate::i18n::tr(&a.label);
            let short = label.strip_prefix("Overlay : ").or_else(|| label.strip_prefix("Overlay: ")).unwrap_or(&label).to_string();
            let mut c = short.chars();
            let short = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
            (key_id(&a.id), a.id, short)
        })
        .collect();
    v.extend(keys.playlists.iter().map(|(id, name)| (format!("mc-list-{id}"), format!("playlist:{id}"), name.clone())));
    v
}

fn grid(id: &str, y: u32, w: u32, h: u32, columns: u32, ids: Vec<String>) -> Value {
    json!({ "id": id, "type": "shortcuts", "x": 0, "y": y, "w": w, "h": h, "options": { "columns": columns, "ids": ids } })
}

/// Met les réglages de PhoneBox à jour et dit s'ils ont changé. `add` : l'utilisateur le demande, on ajoute ce qui manque.
/// Sinon (au démarrage) on ne fait qu'entretenir ce qui est déjà là : chemin du programme et playlists.
pub fn update(settings: &mut Value, keys: &Keys, add: bool) -> Result<bool, String> {
    let before = settings.clone();
    let root = settings.as_object_mut().ok_or("réglages illisibles")?;
    if !root.get("pages").and_then(Value::as_array).is_some_and(|p| !p.is_empty()) {
        return Err("réglages sans pages".into());
    }
    let list = root.entry("shortcuts").or_insert_with(|| json!([]));
    let list = list.as_array_mut().ok_or("touches illisibles")?;
    let ours = |s: &Value| s["id"].as_str().is_some_and(|i| i.starts_with("mc-")) && s["args"].as_str().is_some_and(|a| a.starts_with("--do "));
    let installed = list.iter().any(ours);
    if !add && !installed {
        *settings = before;
        return Ok(false);
    }
    let wanted = wanted(keys);
    // playlists disparues de la bibliothèque
    list.retain(|s| !(ours(s) && s["id"].as_str().is_some_and(|i| i.starts_with("mc-list-") && !wanted.iter().any(|w| w.0 == i))));
    for (id, action, label) in &wanted {
        let at = list.iter().position(|s| s["id"].as_str() == Some(id));
        let at = match at {
            // une touche de l'utilisateur porte ce nom : on n'y touche pas
            Some(i) if !ours(&list[i]) => continue,
            Some(i) => i,
            None if add || action.starts_with("playlist:") => {
                let (icon, color) = if action.starts_with("playlist:") { ("🎵", "#db2777") } else { look(action) };
                list.push(json!({ "id": id, "label": label, "icon": icon, "color": color }));
                list.len() - 1
            }
            None => continue,
        };
        // nom, icône et couleur restent ceux que l'utilisateur a choisis
        let s = &mut list[at];
        s["cmd"] = json!(keys.exe);
        s["args"] = json!(format!("--do {action}"));
        if let Some(k) = feature_key(action) {
            s["toggle"] = json!(true);
            s["stateKey"] = json!(format!("mc_{k}"));
        }
    }

    let pages = root.get_mut("pages").and_then(Value::as_array_mut).ok_or("réglages sans pages")?;
    let ids = |f: &dyn Fn(&str) -> bool| wanted.iter().filter(|w| f(&w.1)).map(|w| w.0.clone()).collect::<Vec<_>>();
    let lists = ids(&|a| a.starts_with("playlist:"));
    let page = |id: &str, title: String, icon: &str, widgets: Value| json!({ "id": id, "title": title, "icon": icon, "enabled": true, "widgets": widgets });
    if add {
        let transport = grid("mc-keys", 4, 7, 2, 8, TRANSPORT.iter().map(|a| key_id(a)).collect());
        match pages.iter_mut().find(|p| p["id"] == PAGE_ID) {
            Some(p) => {
                // page de la première version (pochette et paroles seules, intactes) : on y ajoute la lecture
                if let Some(w) = p["widgets"].as_array_mut()
                    && w.len() == 2 && w[0]["id"] == "mc-media" && w[0]["h"] == 6 && w[1]["id"] == "mc-lyrics"
                {
                    w[0]["h"] = json!(4);
                    w.push(transport);
                }
            }
            None => pages.push(page(PAGE_ID, "Music Compagnon".into(), "🎵", json!([
                { "id": "mc-media", "type": "media", "x": 0, "y": 0, "w": 7, "h": 4, "options": { "source": "pc" } },
                { "id": "mc-lyrics", "type": "lyrics", "x": 7, "y": 0, "w": 5, "h": 6, "options": { "lookup": true } },
                transport,
            ]))),
        }
        let settings_keys = ids(&|a| a.starts_with("feature_") || a.starts_with("platform_"));
        let overlay_keys = ids(&|a| a.starts_with("option_") || a.starts_with("overlay_") || a == "open_playlists");
        for (id, title, icon, columns, keys) in [
            ("mc-reglages", crate::i18n::tr("MC Réglages"), "⚙️", 4, settings_keys),
            ("mc-overlay", "MC Overlay".to_string(), "🖼️", 5, overlay_keys),
        ] {
            if !pages.iter().any(|p| p["id"] == id) {
                pages.push(page(id, title, icon, json!([grid(&format!("{id}-keys"), 0, 12, 6, columns, keys)])));
            }
        }
        if !lists.is_empty() && !pages.iter().any(|p| p["id"] == "mc-playlists") {
            pages.push(page("mc-playlists", "MC Playlists".into(), "📂", json!([grid("mc-playlists-keys", 0, 12, 6, 4, lists.clone())])));
        }
    }
    // la grille des playlists suit la bibliothèque (une grille vide afficherait toutes les touches : on garde l'ancienne)
    if !lists.is_empty()
        && let Some(w) = pages.iter_mut().find(|p| p["id"] == "mc-playlists").and_then(|p| p["widgets"].as_array_mut())
        && let Some(w) = w.iter_mut().find(|w| w["id"] == "mc-playlists-keys")
    {
        w["options"]["ids"] = json!(lists);
    }
    Ok(*settings != before)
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

/// Demande de l'utilisateur, depuis l'interface : ajoute ce qui manque sur le téléphone.
pub async fn add_keys(mgr: &Manager) -> Outcome {
    connect(DEFAULT_URL, &keys_of(mgr), true).await
}

/// Tant que PhoneBox est activé : entretient les touches et envoie l'état des interrupteurs (et le renvoie de temps en
/// temps, PhoneBox l'oubliant à son redémarrage).
pub fn spawn(mgr: Weak<Manager>, base: &'static str) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let Ok(client) = http() else { return };
        let mut sent: serde_json::Map<String, Value> = Default::default();
        let mut synced: Option<Vec<(String, String)>> = None;
        for tick in 0u64.. {
            let Some(m) = mgr.upgrade() else { return };
            let now = m.features_snapshot();
            let keys = keys_of(&m);
            drop(m);
            // toutes les 30 s : tout renvoyer, et réessayer si PhoneBox n'était pas lancé
            if tick % 30 == 0 {
                sent.clear();
            }
            if synced.as_ref() != Some(&keys.playlists)
                && matches!(connect(base, &keys, false).await, Outcome::Added | Outcome::AlreadyThere)
            {
                synced = Some(keys.playlists.clone());
            }
            for (k, v) in now.iter().filter(|(_, v)| v.is_boolean()) {
                if sent.get(k) == Some(v) {
                    continue;
                }
                let r = client.post(format!("{base}/api/push/mc_{k}")).header("content-type", "application/json").body(v.to_string()).send().await;
                if r.is_err() {
                    break;
                }
                sent.insert(k.clone(), v.clone());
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
        Keys { exe: r"C:\Apps\mc.exe".into(), playlists: vec![("abc".into(), "Rock".into())] }
    }

    fn by_id<'a>(s: &'a Value, list: &str, id: &str) -> Option<&'a Value> {
        s[list].as_array().unwrap().iter().find(|v| v["id"] == id)
    }

    #[test]
    fn every_action_gets_a_key_and_nothing_of_the_user_changes() {
        let before = json!({"weather": {"city": "Lyon"}, "pages": [{"id": "home", "widgets": []}], "shortcuts": [{"id": "calc", "cmd": "calc.exe"}]});
        let mut s = before.clone();
        assert_eq!(update(&mut s, &keys(), false), Ok(false), "rien n'est ajouté sans demande");
        assert_eq!(update(&mut s, &keys(), true), Ok(true));
        assert_eq!(s["weather"], before["weather"]);
        assert_eq!(s["pages"][0], before["pages"][0]);
        assert_eq!(s["shortcuts"][0], before["shortcuts"][0]);
        // chaque action du Stream Deck et des raccourcis a sa touche, placée sur une page
        let placed: Vec<&str> = s["pages"].as_array().unwrap().iter().flat_map(|p| p["widgets"].as_array().unwrap()).filter_map(|w| w["options"]["ids"].as_array()).flatten().filter_map(Value::as_str).collect();
        for a in crate::hotkeys::actions() {
            let id = key_id(&a.id);
            assert_eq!(by_id(&s, "shortcuts", &id).unwrap()["args"], format!("--do {}", a.id));
            assert!(placed.contains(&id.as_str()), "{id} n'est sur aucune page");
        }
        assert_eq!(by_id(&s, "shortcuts", "mc-feature-overlay").unwrap()["stateKey"], "mc_overlay");
        assert_eq!(by_id(&s, "shortcuts", "mc-list-abc").unwrap()["label"], "Rock");
        let once = s.clone();
        assert_eq!(update(&mut s, &keys(), true), Ok(false));
        assert_eq!(s, once);
        assert!(update(&mut json!({}), &keys(), true).is_err(), "réglages inattendus : on n'écrit rien");
    }

    #[test]
    fn a_restart_follows_the_library_and_keeps_the_users_choices() {
        let mut s = json!({"pages": [{"id": "home"}]});
        update(&mut s, &keys(), true).unwrap();
        // l'utilisateur renomme une touche et en supprime une autre
        let list = s["shortcuts"].as_array_mut().unwrap();
        list.retain(|k| k["id"] != "mc-mute");
        list.iter_mut().find(|k| k["id"] == "mc-next").unwrap()["label"] = json!("Zappe");
        let new = Keys { exe: r"D:\mc.exe".into(), playlists: vec![("def".into(), "Jazz".into())] };
        assert_eq!(update(&mut s, &new, false), Ok(true));
        let next = by_id(&s, "shortcuts", "mc-next").unwrap();
        assert_eq!((next["label"].as_str(), next["cmd"].as_str()), (Some("Zappe"), Some(r"D:\mc.exe")));
        assert!(by_id(&s, "shortcuts", "mc-mute").is_none(), "supprimée par l'utilisateur : pas remise");
        assert!(by_id(&s, "shortcuts", "mc-list-abc").is_none());
        assert!(by_id(&s, "shortcuts", "mc-list-def").is_some());
        assert_eq!(by_id(&s, "pages", "mc-playlists").unwrap()["widgets"][0]["options"]["ids"], json!(["mc-list-def"]));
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
