//! L'extension Brave est embarquée dans l'exécutable : un ami n'a qu'un seul fichier à recevoir,
//! et le tuto peut la déposer dans un dossier stable (`~/.music-overlay/extension`).

use std::path::{Path, PathBuf};

const FILES: &[(&str, &str)] = &[
    ("manifest.json", include_str!("../extension/manifest.json")),
    ("background.js", include_str!("../extension/background.js")),
    ("popup.html", include_str!("../extension/popup.html")),
    ("popup.js", include_str!("../extension/popup.js")),
    ("content/relay.js", include_str!("../extension/content/relay.js")),
    ("page/gw.js", include_str!("../extension/page/gw.js")),
    ("page/hook.js", include_str!("../extension/page/hook.js")),
    ("page/spotify.js", include_str!("../extension/page/spotify.js")),
    ("page/video.js", include_str!("../extension/page/video.js")),
    ("page/youtube.js", include_str!("../extension/page/youtube.js")),
    ("page/twitch.js", include_str!("../extension/page/twitch.js")),
];

/// Le mod Minecraft « Music Overlay » (Fabric, 1.21.11) est embarqué lui aussi : le tuto le dépose dans le dossier « mods »
/// ou l'exporte à côté de l'extension (autres lanceurs : Prism, CurseForge…).
pub const MOD_JAR_NAME: &str = "music-overlay-1.2.1+mc1.21.11.jar";
const MOD_JAR: &[u8] = include_bytes!("../assets/minecraft/music-overlay-1.2.1+mc1.21.11.jar");

/// Fichier du mod Music Overlay (d'une version quelconque) : « music-overlay-….jar ».
fn is_mod_jar(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("music-overlay") && n.ends_with(".jar")
}

/// Copie le mod dans `mods` (le crée au besoin) ; remplace une version précédente du même mod (deux exemplaires feraient
/// refuser le démarrage de Fabric). Renvoie le chemin du .jar.
pub fn install_mod(mods: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(mods)?;
    for e in std::fs::read_dir(mods)?.flatten() {
        if e.file_name().to_str().is_some_and(is_mod_jar) && e.path().is_file() {
            std::fs::remove_file(e.path())?;
        }
    }
    let target = mods.join(MOD_JAR_NAME);
    std::fs::write(&target, MOD_JAR)?;
    Ok(target)
}

/// Le mod est déjà présent dans ce dossier « mods ».
pub fn mod_installed(mods: &Path) -> bool {
    std::fs::read_dir(mods).is_ok_and(|d| d.flatten().any(|e| e.file_name().to_str().is_some_and(is_mod_jar)))
}

/// Écrit le mod dans `<dir>/minecraft-mod/` (à côté de l'extension) et renvoie ce dossier.
pub fn export_mod(dir: &Path) -> std::io::Result<PathBuf> {
    let root = dir.join("minecraft-mod");
    std::fs::create_dir_all(&root)?;
    std::fs::write(root.join(MOD_JAR_NAME), MOD_JAR)?;
    Ok(root)
}

/// Version de l'extension livrée avec l'application (lue dans son `manifest.json`).
pub fn bundled_version() -> String {
    let manifest = FILES.iter().find(|(n, _)| *n == "manifest.json").map_or("{}", |(_, c)| c);
    serde_json::from_str::<serde_json::Value>(manifest).ok().and_then(|v| v.get("version").and_then(|x| x.as_str().map(str::to_string))).unwrap_or_default()
}

/// Version à partir de laquelle l'extension sait se recharger toute seule sur demande de l'application.
pub const RELOAD_SINCE: &str = "1.10.0";

/// Écrit (ou met à jour) les fichiers de l'extension dans `<dir>/extension` et renvoie ce dossier.
pub fn export(dir: &Path) -> std::io::Result<PathBuf> {
    let root = dir.join("extension");
    write_files(&root)?;
    Ok(root)
}

/// Réécrit les fichiers de l'extension dans `root` (mise à jour d'une extension déjà installée).
pub fn refresh(root: &Path) -> std::io::Result<()> {
    write_files(root)
}

fn write_files(root: &Path) -> std::io::Result<()> {
    for (rel, content) in FILES {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, content)?;
    }
    Ok(())
}

/// Nom du dossier de l'extension téléchargée.
pub const EXTENSION_FOLDER: &str = "music-compagnon-extension";

/// Dossier personnel de l'utilisateur.
fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

/// « Téléchargements » de l'utilisateur, sinon « Documents », s'ils existent dans `home`.
fn download_dir_in(home: &Path) -> Option<PathBuf> {
    ["Downloads", "Téléchargements", "Documents"].iter().map(|d| home.join(d)).find(|p| p.is_dir())
}

pub fn download_dir() -> Option<PathBuf> {
    download_dir_in(&home_dir()?)
}

/// Dossier de l'extension déjà installée : celui mémorisé, sinon l'emplacement habituel s'il contient déjà une extension.
pub fn installed_dir(saved: Option<&str>, app_dir: &Path) -> Option<PathBuf> {
    let has_manifest = |d: &Path| d.join("manifest.json").is_file();
    saved.map(PathBuf::from).filter(|d| has_manifest(d)).or_else(|| Some(planned_extension_dir(app_dir)).filter(|d| has_manifest(d)))
}

/// État de l'extension connectée par rapport à celle livrée avec l'application.
#[derive(Debug, PartialEq, Eq)]
pub enum ExtState {
    /// Rien de connecté, ou à jour (ou plus récente).
    Fine,
    /// Plus ancienne ; `auto` = elle sait se recharger toute seule.
    Outdated { from: String, auto: bool },
}

pub fn ext_state(connected: Option<&str>, bundled: &str) -> ExtState {
    match connected {
        Some(v) if !bundled.is_empty() && crate::update::is_newer(bundled, v) => {
            ExtState::Outdated { from: v.to_string(), auto: !crate::update::is_newer(RELOAD_SINCE, v) }
        }
        _ => ExtState::Fine,
    }
}

/// Où l'extension sera déposée : Téléchargements, sinon Documents, sinon le dossier de l'application.
pub fn planned_extension_dir(app_dir: &Path) -> PathBuf {
    match download_dir() {
        Some(d) => d.join(EXTENSION_FOLDER),
        None => app_dir.join("extension"),
    }
}

/// « Télécharger l'extension » : écrit les fichiers dans Téléchargements (sinon Documents, sinon le dossier de l'application).
pub fn export_for_user(app_dir: &Path) -> std::io::Result<PathBuf> {
    let target = planned_extension_dir(app_dir);
    match write_files(&target) {
        Ok(()) => Ok(target),
        Err(_) => export(app_dir), // dossier non inscriptible : on retombe sur le dossier de l'application
    }
}

/// « Télécharger le mod » : copie le .jar dans Téléchargements (sinon Documents, sinon le dossier de l'application) ; renvoie son chemin.
pub fn export_mod_for_user(app_dir: &Path) -> std::io::Result<PathBuf> {
    if let Some(d) = download_dir() {
        let jar = d.join(MOD_JAR_NAME);
        if std::fs::write(&jar, MOD_JAR).is_ok() {
            return Ok(jar);
        }
    }
    Ok(export_mod(app_dir)?.join(MOD_JAR_NAME))
}

/// Un navigateur Chromium installé sur ce PC.
#[derive(Debug, Clone, PartialEq)]
pub struct Browser {
    pub name: &'static str,
    pub exe: PathBuf,
    /// schéma de sa page des extensions : `brave://extensions`, `chrome://extensions`, `edge://extensions`
    pub scheme: &'static str,
}

impl Browser {
    pub fn extensions_url(&self) -> String {
        format!("{}://extensions", self.scheme)
    }
}

/// Emplacements habituels (nom, schéma, chemins) ; Brave en premier.
fn browser_candidates(#[allow(unused_variables)] search_path: &std::ffi::OsStr) -> Vec<(&'static str, &'static str, Vec<PathBuf>)> {
    #[cfg(windows)]
    {
        let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
        let roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].iter().filter_map(|k| env(k)).collect();
        let under = |rel: &str| roots.iter().map(|r| r.join(rel)).collect::<Vec<_>>();
        vec![
            ("Brave", "brave", under("BraveSoftware\\Brave-Browser\\Application\\brave.exe")),
            ("Chrome", "chrome", under("Google\\Chrome\\Application\\chrome.exe")),
            ("Edge", "edge", under("Microsoft\\Edge\\Application\\msedge.exe")),
            ("Opera", "opera", under("Programs\\Opera\\opera.exe").into_iter().chain(under("Opera\\opera.exe")).collect()),
        ]
        .into_iter()
        .map(|(n, sch, mut v)| {
            // chemin déclaré par le navigateur lui-même (installation ailleurs que dans les dossiers habituels)
            let exe = match n { "Brave" => "brave.exe", "Chrome" => "chrome.exe", "Edge" => "msedge.exe", _ => "opera.exe" };
            v.extend(registered_app_path(exe));
            (n, sch, v)
        })
        .collect()
    }
    #[cfg(not(windows))]
    {
        let on_path = |names: &[&str]| -> Vec<PathBuf> {
            std::env::split_paths(search_path).flat_map(|d| names.iter().map(move |n| d.join(n))).collect()
        };
        vec![
            ("Brave", "brave", on_path(&["brave-browser", "brave"])),
            ("Chrome", "chrome", on_path(&["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"])),
            ("Edge", "edge", on_path(&["microsoft-edge", "microsoft-edge-stable"])),
            ("Opera", "opera", on_path(&["opera"])),
        ]
    }
}

/// Chemin d'un programme déclaré dans « App Paths » (Windows).
#[cfg(windows)]
fn registered_app_path(exe: &str) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    for hive in ["HKCU", "HKLM"] {
        let key = format!("{hive}\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{exe}");
        let Ok(out) = std::process::Command::new("reg").args(["query", &key, "/ve"]).creation_flags(0x0800_0000).output() else { continue };
        let text = String::from_utf8_lossy(&out.stdout);
        if let Some(line) = text.lines().find(|l| l.contains("REG_SZ")) {
            let path = line.split("REG_SZ").nth(1).unwrap_or("").trim().trim_matches('"');
            let p = PathBuf::from(path);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Navigateurs Chromium détectés (Brave, Chrome, Edge, Opera), dans cet ordre.
pub fn detect_browsers() -> Vec<Browser> {
    detect_browsers_in(&std::env::var_os("PATH").unwrap_or_default())
}

fn detect_browsers_in(search_path: &std::ffi::OsStr) -> Vec<Browser> {
    browser_candidates(search_path)
        .into_iter()
        .filter_map(|(name, scheme, paths)| paths.into_iter().find(|p| p.is_file()).map(|exe| Browser { name, exe, scheme }))
        .collect()
}

/// Ouvre la page des extensions du navigateur. (Un navigateur n'accepte pas qu'un programme installe une extension à sa place : il faut
/// activer le mode développeur et choisir le dossier. Ce bouton amène l'utilisateur directement là.)
pub fn open_extensions_page(b: &Browser) -> std::io::Result<()> {
    std::process::Command::new(&b.exe).arg(b.extensions_url()).spawn().map(|_| ())
}

/// Ouvre un dossier dans l'explorateur du système.
pub fn open_folder(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    let prog = "explorer";
    #[cfg(target_os = "macos")]
    let prog = "open";
    #[cfg(not(any(windows, target_os = "macos")))]
    let prog = "xdg-open";
    std::process::Command::new(prog).arg(path).spawn().map(|_| ())
}

/// Dossier `mods` de Minecraft (Windows : %APPDATA%\.minecraft\mods), créé s'il n'existe pas.
pub fn minecraft_mods_dir() -> Option<PathBuf> {
    let mods = minecraft_mods_path()?;
    std::fs::create_dir_all(&mods).ok()?;
    Some(mods)
}

/// Même chemin, sans rien créer (pour afficher un statut sans effet de bord).
pub fn minecraft_mods_path() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from)?.join(".minecraft");
    #[cfg(target_os = "macos")]
    let base = dirs_home()?.join("Library/Application Support/minecraft");
    #[cfg(not(any(windows, target_os = "macos")))]
    let base = dirs_home()?.join(".minecraft");
    Some(base.join("mods"))
}

#[cfg(not(windows))]
fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(test)]
mod update_tests {
    use super::*;

    #[test]
    fn outdated_extension_is_detected() {
        let b = bundled_version();
        assert!(!b.is_empty(), "version intégrée lisible");
        assert_eq!(ext_state(None, &b), ExtState::Fine);
        assert_eq!(ext_state(Some(&b), &b), ExtState::Fine);
        assert_eq!(ext_state(Some("99.0.0"), &b), ExtState::Fine, "plus récente : on ne propose rien");
        assert_eq!(ext_state(Some("0.0.0"), "1.10.0"), ExtState::Outdated { from: "0.0.0".into(), auto: false });
        assert_eq!(ext_state(Some("1.9.0"), "1.11.0"), ExtState::Outdated { from: "1.9.0".into(), auto: false });
        assert_eq!(ext_state(Some("1.10.0"), "1.11.0"), ExtState::Outdated { from: "1.10.0".into(), auto: true });
    }

    #[test]
    fn refresh_overwrites_old_files() {
        let d = std::env::temp_dir().join(format!("mc-extref-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("manifest.json"), "{\"version\":\"0.1\"}").unwrap();
        assert_eq!(installed_dir(Some(d.to_str().unwrap()), &d), Some(d.clone()));
        refresh(&d).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("manifest.json")).unwrap(), FILES[0].1);
        assert!(d.join("page/hook.js").is_file());
        // un dossier mémorisé qui n'existe plus n'est jamais renvoyé (l'emplacement habituel, lui, dépend de la machine et d'autres tests)
        assert_ne!(installed_dir(Some("/n/existe/pas"), &d.join("autre")), Some(PathBuf::from("/n/existe/pas")));
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minecraft_mod_is_embedded_installable_and_replaces_older_versions() {
        // le jar embarqué est bien le mod Fabric 1.21.11 (zip valide avec fabric.mod.json)
        assert_eq!(&MOD_JAR[..2], b"PK");
        assert!(MOD_JAR.windows(15).any(|w| w == b"fabric.mod.json"));
        let d = std::env::temp_dir().join(format!("dc-mod-{}", std::process::id()));
        let mods = d.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("fabric-api-0.141.6+1.21.11.jar"), "x").unwrap();
        std::fs::write(mods.join("music-overlay-1.0.0.jar"), "ancien").unwrap();
        assert!(mod_installed(&mods), "une ancienne version compte comme présente");
        let jar = install_mod(&mods).unwrap();
        assert_eq!(std::fs::read(&jar).unwrap(), MOD_JAR);
        assert!(!mods.join("music-overlay-1.0.0.jar").exists(), "ancienne version retirée");
        assert!(mods.join("fabric-api-0.141.6+1.21.11.jar").exists(), "les autres mods ne sont pas touchés");
        install_mod(&mods).unwrap(); // idempotent
        assert_eq!(std::fs::read_dir(&mods).unwrap().count(), 2);
        // dossier « mods » inexistant : créé
        let fresh = d.join("autre").join("mods");
        assert!(!mod_installed(&fresh));
        install_mod(&fresh).unwrap();
        assert!(mod_installed(&fresh));
        // export à côté de l'extension
        let out = export_mod(&d).unwrap();
        assert_eq!(std::fs::read(out.join(MOD_JAR_NAME)).unwrap(), MOD_JAR);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn export_writes_a_loadable_extension() {
        let d = std::env::temp_dir().join(format!("dc-ext-{}", std::process::id()));
        let root = export(&d).unwrap();
        for (rel, _) in FILES {
            assert!(root.join(rel).is_file(), "{rel} manquant");
        }
        let m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(m["manifest_version"], 3);
        // Tous les scripts cités par le manifeste sont bien embarqués.
        for cs in m["content_scripts"].as_array().unwrap() {
            for js in cs["js"].as_array().unwrap() {
                assert!(root.join(js.as_str().unwrap()).is_file());
            }
        }
        assert!(root.join(m["background"]["service_worker"].as_str().unwrap()).is_file());
        export(&d).unwrap(); // idempotent
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn downloads_then_documents_then_app_folder() {
        let home = std::env::temp_dir().join(format!("mc-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(download_dir_in(&home), None, "aucun dossier utilisateur");
        std::fs::create_dir_all(home.join("Documents")).unwrap();
        assert_eq!(download_dir_in(&home), Some(home.join("Documents")), "Documents si pas de Téléchargements");
        std::fs::create_dir_all(home.join("Downloads")).unwrap();
        assert_eq!(download_dir_in(&home), Some(home.join("Downloads")), "Téléchargements d'abord");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn user_exports_land_in_a_stable_folder() {
        let app = std::env::temp_dir().join(format!("mc-app-{}", std::process::id()));
        let ext = export_for_user(&app).unwrap();
        assert!(ext.join("manifest.json").is_file(), "extension complète : {}", ext.display());
        assert_eq!(ext, planned_extension_dir(&app), "le chemin annoncé est celui utilisé");
        let jar = export_mod_for_user(&app).unwrap();
        assert!(jar.is_file() && jar.file_name().unwrap().to_str() == Some(MOD_JAR_NAME));
        let _ = std::fs::remove_dir_all(&app);
        if let Some(d) = download_dir() {
            let _ = std::fs::remove_dir_all(d.join(EXTENSION_FOLDER));
            let _ = std::fs::remove_file(d.join(MOD_JAR_NAME));
        }
    }

    #[test]
    fn browser_detection_finds_executables_on_path() {
        let dir = std::env::temp_dir().join(format!("mc-browser-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(not(windows))]
        {
            let exe = dir.join("brave-browser");
            std::fs::write(&exe, "#!/bin/sh\n").unwrap();
            let found = detect_browsers_in(dir.as_os_str());
            assert_eq!(found.len(), 1);
            assert_eq!((found[0].name, found[0].exe.clone()), ("Brave", exe));
            assert_eq!(found[0].extensions_url(), "brave://extensions");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

