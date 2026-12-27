//! Mises à jour : l'éditeur publie une annonce signée (`update.json`) + le nouvel exécutable ; chaque installation la lit
//! (au démarrage puis toutes les 6 h), affiche « Mise à jour disponible » et, sur clic, télécharge, vérifie et remplace l'exécutable.
//!
//! Sécurité : l'annonce est signée (Ed25519) avec une clé que SEUL l'éditeur possède ; la clé publique correspondante est
//! compilée dans le programme (`assets/update_public_key.txt`). Le fichier téléchargé doit aussi avoir l'empreinte SHA-256 annoncée.
//! Sans cela, quiconque prendrait la main sur l'hébergement pourrait installer n'importe quoi chez tout le monde.
//! Tant que l'adresse (`assets/update_url.txt`) ou la clé publique est vide, les mises à jour sont désactivées (aucune requête réseau).
//!
//! Remplacement : un exécutable en cours d'exécution ne peut pas être écrasé mais peut être renommé : l'ancien devient
//! `<nom>.old` (supprimé au lancement suivant), le nouveau prend sa place, puis le programme se relance.

use crate::LockExt as _;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Version du programme en cours (celle de `Cargo.toml`).
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const URL_FILE: &str = include_str!("../assets/update_url.txt");
const KEY_FILE: &str = include_str!("../assets/update_public_key.txt");
/// Taille maximale acceptée pour un exécutable téléchargé.
const MAX_DOWNLOAD: usize = 200 * 1024 * 1024;
/// Intervalle entre deux vérifications automatiques.
const CHECK_EVERY: Duration = Duration::from_secs(3600);
/// Délais entre deux essais quand la vérification échoue (réseau pas encore prêt au démarrage de Windows, etc.).
const RETRY: [u64; 5] = [30, 60, 120, 300, 900];
/// Préfixe du fichier de mise à jour préparé dans le dossier temporaire.
const STAGE_PREFIX: &str = "music-compagnon-update-";

/// Annonce publiée par l'éditeur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    /// Adresse de téléchargement du nouvel exécutable (https).
    pub url: String,
    /// Empreinte SHA-256 (hexadécimal) de l'exécutable.
    pub sha256: String,
    #[serde(default)]
    pub notes: String,
    /// Signature Ed25519 (hexadécimal) de `signed_message`.
    pub signature: String,
}

/// Texte exact qui est signé : version, adresse et empreinte (les notes ne comptent pas : elles ne déclenchent rien).
pub fn signed_message(version: &str, url: &str, sha256: &str) -> Vec<u8> {
    format!("music-compagnon-update\n{version}\n{url}\n{sha256}").into_bytes()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// `1.2.3`, `v1.2` ou `1.2.3-beta` → (1, 2, 3). Les suffixes sont ignorés.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let core = s.trim().trim_start_matches(['v', 'V']).split(['-', '+', ' ']).next()?;
    let mut it = core.split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next().map_or(Some(0), |p| p.parse().ok())?;
    let patch = it.next().map_or(Some(0), |p| p.parse().ok())?;
    Some((major, minor, patch))
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    matches!((parse_version(remote), parse_version(local)), (Some(r), Some(l)) if r > l)
}

/// Au-delà de ce nombre de versions de retard, l'application le signale par une fenêtre au démarrage.
pub const TOO_FAR_BEHIND: usize = 10;

/// Liste des versions publiées (API GitHub), déduite de l'adresse de l'annonce ; `None` si elle n'est pas sur GitHub.
fn releases_url(manifest_url: &str) -> Option<String> {
    let mut parts = manifest_url.strip_prefix("https://github.com/")?.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    Some(format!("https://api.github.com/repos/{owner}/{repo}/releases?per_page=50"))
}

/// Nombre de versions publiées (hors brouillons et préversions) plus récentes que `current`.
fn count_newer(releases: &serde_json::Value, current: &str) -> usize {
    releases.as_array().map_or(0, |a| {
        a.iter().filter(|r| r["draft"] != true && r["prerelease"] != true && r["tag_name"].as_str().is_some_and(|t| is_newer(t, current))).count()
    })
}

/// Vérifie la signature de l'annonce avec la clé publique de l'éditeur.
pub fn verify_manifest(m: &Manifest, key: &[u8; 32]) -> Result<(), String> {
    let key = VerifyingKey::from_bytes(key).map_err(|_| "clé publique invalide".to_string())?;
    let sig: [u8; 64] = unhex(&m.signature).and_then(|b| b.try_into().ok()).ok_or("signature illisible")?;
    key.verify_strict(&signed_message(&m.version, &m.url, &m.sha256), &Signature::from_bytes(&sig))
        .map_err(|_| "signature de l'annonce invalide : mise à jour refusée".to_string())
}

/// L'adresse de téléchargement doit être en https (http seulement vers la machine locale, pour les tests).
pub fn url_allowed(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else { return false };
    match u.scheme() {
        "https" => u.host_str().is_some(),
        "http" => matches!(u.host_str(), Some("127.0.0.1" | "localhost")),
        _ => false,
    }
}

/// Vérifie l'empreinte du fichier téléchargé.
pub fn verify_payload(m: &Manifest, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 1024 {
        return Err("fichier téléchargé trop petit".into());
    }
    if !sha256_hex(bytes).eq_ignore_ascii_case(m.sha256.trim()) {
        return Err("empreinte SHA-256 différente de l'annonce : mise à jour refusée".into());
    }
    Ok(())
}

fn sibling(exe: &Path, ext: &str) -> PathBuf {
    let mut name = exe.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(ext);
    exe.with_file_name(name)
}

/// Prépare la nouvelle version dans `dir` (dossier de l'application : un exécutable lancé depuis %TEMP% est plus mal vu des
/// antivirus). Rien n'est touché à côté de l'ancien exécutable.
pub fn stage(bytes: &[u8], version: &str, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("dossier de mise à jour impossible ({}) : {e}", dir.display()))?;
    let path = dir.join(format!("{STAGE_PREFIX}{version}.exe"));
    std::fs::write(&path, bytes).map_err(|e| format!("écriture impossible ({}) : {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
    }
    Ok(path)
}

/// Écrit `staged` PAR-DESSUS `target`, dans le même fichier (jamais de renommage ni de suppression) : l'icône du
/// programme garde sa place sur le Bureau. Attend que l'ancienne instance soit fermée (`wait`) ; en cas d'échec en cours
/// d'écriture, l'ancien contenu est remis.
pub fn apply_in_place(staged: &Path, target: &Path, wait: Duration) -> Result<(), String> {
    use std::io::Write;
    let new = std::fs::read(staged).map_err(|e| format!("version préparée illisible : {e}"))?;
    let start = std::time::Instant::now();
    loop {
        // tant que l'ancienne instance tourne, Windows refuse l'ouverture en écriture
        match std::fs::OpenOptions::new().write(true).open(target) {
            Ok(_) => break,
            Err(e) if start.elapsed() >= wait => return Err(format!("{} reste verrouillé : {e}", target.display())),
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    }
    let old = std::fs::read(target).map_err(|e| format!("ancienne version illisible : {e}"))?;
    let write = |bytes: &[u8]| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).truncate(true).open(target)?;
        f.write_all(bytes)?;
        f.sync_all()
    };
    if let Err(e) = write(&new) {
        let _ = write(&old); // retour arrière
        return Err(format!("écriture de la nouvelle version impossible : {e}"));
    }
    Ok(())
}

/// Mode « applicateur » (`--apply-update <exécutable>`), lancé depuis la copie préparée : remplace l'exécutable une fois
/// l'ancienne instance fermée, puis relance le programme. Renvoie le code de sortie.
pub fn run_helper(target: &Path, log: impl Fn(&str)) -> i32 {
    let Ok(staged) = std::env::current_exe() else { return 1 };
    // garde-fous : la cible doit être un fichier existant, et jamais cette copie préparée elle-même
    if !target.is_file() || target == staged {
        log(&format!("mise à jour : cible invalide ({})", target.display()));
        return 2;
    }
    log(&format!("mise à jour : remplacement de {}", target.display()));
    let res = apply_in_place(&staged, target, Duration::from_secs(60));
    match &res {
        Ok(()) => log("mise à jour : nouvelle version écrite"),
        Err(e) => log(&format!("mise à jour : échec ({e}) ; l'ancienne version est relancée")),
    }
    let _ = std::process::Command::new(target).arg("--after-update").spawn();
    if res.is_ok() { 0 } else { 1 }
}

/// Supprime les restes d'une mise à jour (copies préparées, anciens `.old`/`.new` des versions précédentes).
pub fn cleanup_old(exe: &Path) {
    let _ = std::fs::remove_file(sibling(exe, ".old"));
    let _ = std::fs::remove_file(sibling(exe, ".new"));
    let me = std::env::current_exe().ok();
    // dossier actuel + dossier temporaire (copies laissées par une version précédente)
    for dir in [crate::config::config_dir().join("update"), std::env::temp_dir()] {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with(STAGE_PREFIX) && name.ends_with(".exe") && Some(&p) != me.as_ref() {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    /// Pas encore vérifié (ou vérification désactivée).
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Manifest),
    Downloading,
    /// Nouvelle version installée : relancer pour l'utiliser.
    Installed(String),
    Error(String),
}

pub struct Updater {
    url: String,
    key: Option<[u8; 32]>,
    exe: Option<PathBuf>,
    version: String,
    status: Mutex<Status>,
    /// Version préparée : chemin + empreinte attendue (revérifiée juste avant de la lancer).
    staged: Mutex<Option<(PathBuf, String)>>,
    stage_dir: PathBuf,
    http: reqwest::Client,
}

impl Updater {
    /// Configuration intégrée au programme (adresse + clé publique) ; vide = mises à jour désactivées.
    pub fn new() -> Arc<Self> {
        let key = unhex(KEY_FILE).and_then(|b| b.try_into().ok());
        let mut up = Self::build(URL_FILE.trim().to_string(), key, std::env::current_exe().ok(), CURRENT_VERSION.to_string());
        up.stage_dir = crate::config::config_dir().join("update");
        Arc::new(up)
    }

    /// Comme `new`, avec des valeurs au choix (tests) ; la version préparée va dans le dossier temporaire.
    pub fn with(url: String, key: Option<[u8; 32]>, exe: Option<PathBuf>, version: String) -> Arc<Self> {
        Arc::new(Self::build(url, key, exe, version))
    }

    fn build(url: String, key: Option<[u8; 32]>, exe: Option<PathBuf>, version: String) -> Self {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(120)).user_agent(format!("MusicCompagnon/{version}")).connect_timeout(Duration::from_secs(15)).build().expect("client http");
        Self { url, key, exe, version, status: Mutex::new(Status::Idle), staged: Mutex::new(None), stage_dir: std::env::temp_dir(), http }
    }

    /// Adresse et clé renseignées ?
    pub fn configured(&self) -> bool {
        !self.url.is_empty() && self.key.is_some() && url_allowed(&self.url)
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn status(&self) -> Status {
        self.status.relock().clone()
    }

    fn set(&self, s: Status) {
        *self.status.relock() = s;
    }

    /// Lit l'annonce ; met à jour l'état (`Available` si une version plus récente est publiée).
    pub async fn check(&self) -> Status {
        if !self.configured() {
            return self.status();
        }
        self.set(Status::Checking);
        let result = self.fetch_manifest().await;
        let st = match result {
            Ok(m) if is_newer(&m.version, &self.version) => Status::Available(m),
            Ok(_) => Status::UpToDate,
            Err(e) => Status::Error(e),
        };
        self.set(st.clone());
        st
    }

    async fn fetch_manifest(&self) -> Result<Manifest, String> {
        let resp = self.http.get(&self.url).send().await.map_err(|e| format!("annonce injoignable : {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("annonce injoignable : HTTP {}", resp.status()));
        }
        let text = resp.text().await.map_err(|e| format!("annonce illisible : {e}"))?;
        if text.len() > 64 * 1024 {
            return Err("annonce trop volumineuse".into());
        }
        let m: Manifest = serde_json::from_str(&text).map_err(|e| format!("annonce invalide : {e}"))?;
        verify_manifest(&m, &self.key.ok_or("clé publique absente")?)?;
        if !url_allowed(&m.url) {
            return Err("adresse de téléchargement non sécurisée (https obligatoire)".into());
        }
        Ok(m)
    }

    /// Combien de versions ont été publiées depuis celle-ci ; `None` si la liste est injoignable. Sert seulement à prévenir :
    /// l'installation passe toujours par l'annonce signée.
    pub async fn releases_behind(&self) -> Option<usize> {
        let resp = self.http.get(releases_url(&self.url)?).header("Accept", "application/vnd.github+json").send().await.ok()?;
        if !resp.status().is_success() || resp.content_length().is_some_and(|n| n > 4 * 1024 * 1024) {
            return None;
        }
        let bytes = resp.bytes().await.ok()?;
        let list: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        Some(count_newer(&list, &self.version))
    }

    /// Télécharge et vérifie la version annoncée, puis la prépare. Réussi → l'appelant appelle `relaunch`, qui la met en place.
    pub async fn install(&self, m: &Manifest) -> Result<PathBuf, String> {
        let exe = self.exe.clone().ok_or("chemin de l'exécutable inconnu")?;
        // l'annonce est revérifiée : l'état en mémoire n'est pas une preuve
        verify_manifest(m, &self.key.ok_or("clé publique absente")?)?;
        if !is_newer(&m.version, &self.version) {
            return Err("cette version n'est pas plus récente que la version installée".into());
        }
        if !url_allowed(&m.url) {
            return Err("adresse de téléchargement non sécurisée (https obligatoire)".into());
        }
        self.set(Status::Downloading);
        let res = async {
            let resp = self.http.get(&m.url).send().await.map_err(|e| format!("téléchargement impossible : {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("téléchargement impossible : HTTP {}", resp.status()));
            }
            if resp.content_length().is_some_and(|n| n as usize > MAX_DOWNLOAD) {
                return Err("fichier trop volumineux".into());
            }
            let bytes = resp.bytes().await.map_err(|e| format!("téléchargement interrompu : {e}"))?;
            if bytes.len() > MAX_DOWNLOAD {
                return Err("fichier trop volumineux".into());
            }
            verify_payload(m, &bytes)?;
            stage(&bytes, &m.version, &self.stage_dir)
        }
        .await;
        match &res {
            Ok(p) => {
                *self.staged.relock() = Some((p.clone(), m.sha256.trim().to_ascii_lowercase()));
                self.set(Status::Installed(m.version.clone()));
            }
            Err(e) => self.set(Status::Error(e.clone())),
        }
        res.map(|_| exe)
    }

    /// Lance la version préparée en mode applicateur : elle attend la fin de cette instance, remplace l'exécutable sur
    /// place, puis relance le programme. L'appelant ferme ensuite l'application.
    pub fn relaunch(&self) -> Result<(), String> {
        let exe = self.exe.as_ref().ok_or("chemin de l'exécutable inconnu")?;
        let (staged, sha) = self.staged.relock().clone().ok_or("aucune mise à jour préparée")?;
        // le dossier temporaire est modifiable par d'autres programmes : on revérifie l'empreinte juste avant de lancer
        let bytes = std::fs::read(&staged).map_err(|e| format!("version préparée illisible : {e}"))?;
        if !sha256_hex(&bytes).eq_ignore_ascii_case(&sha) {
            let _ = std::fs::remove_file(&staged);
            return Err("la version préparée a été modifiée : mise à jour annulée".into());
        }
        drop(bytes);
        std::process::Command::new(&staged).arg("--apply-update").arg(exe).spawn().map(|_| ()).map_err(|e| format!("relance impossible : {e}"))
    }

    /// Vérification peu après le démarrage puis toutes les heures tant que `enabled()` est vrai ; en cas d'échec
    /// (réseau pas prêt), nouveaux essais rapprochés. Chaque résultat est confié à `log`.
    pub fn start_background(self: &Arc<Self>, rt: &tokio::runtime::Handle, enabled: impl Fn() -> bool + Send + Sync + 'static, log: impl Fn(&str) + Send + Sync + 'static, on_available: impl Fn(&str) + Send + Sync + 'static) {
        if !self.configured() {
            log("mises à jour désactivées (adresse ou clé publique non renseignée)");
            return;
        }
        let me = self.clone();
        rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let mut fails = 0usize;
            let mut announced: Option<String> = None; // une seule annonce par version
            loop {
                let mut wait = CHECK_EVERY;
                if enabled() && !matches!(me.status(), Status::Installed(_) | Status::Downloading) {
                    match me.check().await {
                        Status::Available(m) => {
                            fails = 0;
                            log(&format!("mise à jour disponible : {} (actuelle : {})", m.version, me.version));
                            if announced.as_deref() != Some(m.version.as_str()) {
                                announced = Some(m.version.clone());
                                on_available(&m.version);
                            }
                        }
                        Status::Error(e) => {
                            wait = Duration::from_secs(RETRY[fails.min(RETRY.len() - 1)]);
                            fails += 1;
                            log(&format!("recherche de mise à jour échouée ({e}) ; nouvel essai dans {} s", wait.as_secs()));
                        }
                        _ => {
                            fails = 0;
                            log("recherche de mise à jour : version à jour");
                        }
                    }
                }
                tokio::time::sleep(wait).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn keys() -> (SigningKey, [u8; 32]) {
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let pk = sk.verifying_key().to_bytes();
        (sk, pk)
    }

    fn manifest(sk: &SigningKey, payload: &[u8], version: &str, url: &str) -> Manifest {
        let sha = sha256_hex(payload);
        let sig = sk.sign(&signed_message(version, url, &sha));
        Manifest { version: version.into(), url: url.into(), sha256: sha, notes: "n".into(), signature: hex(&sig.to_bytes()) }
    }

    #[test]
    fn releases_behind_counts_only_published_newer_versions() {
        let list = serde_json::json!([
            {"tag_name": "v1.18.3"}, {"tag_name": "v1.18.2", "prerelease": true}, {"tag_name": "v1.19.0", "draft": true},
            {"tag_name": "v1.18.1"}, {"tag_name": "v1.18.0"}, {"tag_name": "v1.9.0"}, {"tag_name": "nimporte"}
        ]);
        assert_eq!(count_newer(&list, "1.18.0"), 2);
        assert_eq!(count_newer(&serde_json::json!({"message": "rate limit"}), "1.0.0"), 0);
        assert_eq!(releases_url(URL_FILE.trim()).as_deref(), Some("https://api.github.com/repos/Tickjo/music-compagnon/releases?per_page=50"));
    }

    #[test]
    fn versions_compare_numerically() {
        assert_eq!(parse_version("1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("v1.2 BETA"), Some((1, 2, 0)));
        assert_eq!(parse_version("2.0.0-beta.1"), Some((2, 0, 0)));
        assert_eq!(parse_version("abc"), None);
        assert!(is_newer("1.10.0", "1.9.9"), "10 > 9 (pas une comparaison de texte)");
        assert!(is_newer("2.0", "1.99.99"));
        assert!(!is_newer("1.2.0", "1.2.0"));
        assert!(!is_newer("1.1.0", "1.2.0"));
        assert!(!is_newer("n'importe quoi", "1.0.0"));
    }

    #[test]
    fn hex_round_trips_and_sha256_is_the_standard_one() {
        assert_eq!(unhex(&hex(&[0, 1, 254, 255])), Some(vec![0, 1, 254, 255]));
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex("zz"), None);
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn only_the_publisher_key_signs_valid_manifests() {
        let (sk, pk) = keys();
        let payload = vec![1u8; 4096];
        let m = manifest(&sk, &payload, "1.3.0", "https://example.org/mc.exe");
        assert!(verify_manifest(&m, &pk).is_ok());
        // une autre clé ne convient pas
        let other = SigningKey::from_bytes(&[9u8; 32]).verifying_key().to_bytes();
        assert!(verify_manifest(&m, &other).is_err());
        // changer l'adresse, la version ou l'empreinte invalide la signature
        for tampered in [
            Manifest { url: "https://evil.example/mc.exe".into(), ..m.clone() },
            Manifest { version: "9.9.9".into(), ..m.clone() },
            Manifest { sha256: sha256_hex(b"autre"), ..m.clone() },
            Manifest { signature: "00".repeat(64), ..m.clone() },
            Manifest { signature: "zz".into(), ..m.clone() },
        ] {
            assert!(verify_manifest(&tampered, &pk).is_err(), "{tampered:?}");
        }
        // les notes ne sont pas signées : les modifier ne change rien à la validité
        assert!(verify_manifest(&Manifest { notes: "autre".into(), ..m }, &pk).is_ok());
    }

    #[test]
    fn payload_must_match_the_announced_hash() {
        let (sk, _) = keys();
        let payload = vec![5u8; 4096];
        let m = manifest(&sk, &payload, "1.3.0", "https://example.org/mc.exe");
        assert!(verify_payload(&m, &payload).is_ok());
        let mut bad = payload.clone();
        bad[100] ^= 1;
        assert!(verify_payload(&m, &bad).is_err());
        assert!(verify_payload(&m, b"petit").is_err());
    }

    #[test]
    fn helper_refuses_a_missing_target_and_itself() {
        let missing = std::env::temp_dir().join("mc-absent-target.exe");
        assert_eq!(run_helper(&missing, |_| {}), 2);
        let me = std::env::current_exe().unwrap();
        assert_eq!(run_helper(&me, |_| {}), 2, "ne s'écrase jamais lui-même");
    }

    #[test]
    fn download_urls_are_strictly_checked() {
        assert!(url_allowed("https://github.com/x/y/releases/download/v1/a.exe"));
        assert!(url_allowed("http://127.0.0.1:8080/a.exe"));
        assert!(url_allowed("http://localhost/a.exe"));
        assert!(!url_allowed("http://127.0.0.1.evil.example/a.exe"), "faux hôte local");
        assert!(!url_allowed("http://localhost.evil.example/a.exe"));
        assert!(!url_allowed("http://github.com/a.exe"));
        assert!(!url_allowed("ftp://github.com/a.exe"));
        assert!(!url_allowed("file:///c:/a.exe"));
        assert!(!url_allowed("n'importe quoi"));
    }

    #[test]
    fn apply_in_place_overwrites_the_same_file_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("mc-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("music-compagnon.exe");
        std::fs::write(&exe, b"ancienne").unwrap();
        let staged = dir.join("prepare.exe");
        std::fs::write(&staged, b"nouvelle version, plus longue").unwrap();
        #[cfg(unix)]
        let id_before = { use std::os::unix::fs::MetadataExt; std::fs::metadata(&exe).unwrap().ino() };
        apply_in_place(&staged, &exe, Duration::from_secs(1)).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"nouvelle version, plus longue");
        // plus court que l'ancien : le fichier est bien tronqué
        std::fs::write(&staged, b"court").unwrap();
        apply_in_place(&staged, &exe, Duration::from_secs(1)).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"court");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(std::fs::metadata(&exe).unwrap().ino(), id_before, "même fichier : pas de suppression ni de renommage");
        }
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert!(!names.iter().any(|n| n.ends_with(".old") || n.ends_with(".new")), "rien d'autre à côté de l'exécutable : {names:?}");
        // exécutable introuvable : erreur, aucun fichier créé
        let missing = dir.join("absent.exe");
        assert!(apply_in_place(&staged, &missing, Duration::from_millis(300)).is_err());
        assert!(!missing.exists());
        // version préparée absente : erreur, l'exécutable reste intact
        assert!(apply_in_place(&dir.join("rien.exe"), &exe, Duration::from_millis(300)).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"court");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Serveur HTTP minimal local (port choisi par le système) : `/update.json` = l'annonce, `/mc.exe` = le « programme ».
    /// `make_json(url)` construit l'annonce une fois l'adresse connue.
    async fn serve(payload: Vec<u8>, make_json: impl Fn(&str) -> String) -> u16 {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let manifest_json = make_json(&format!("http://127.0.0.1:{port}/mc.exe"));
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else { break };
                let (m, p) = (manifest_json.clone(), payload.clone());
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let body = if req.starts_with("GET /update.json") { m.into_bytes() } else if req.starts_with("GET /mc.exe") { p } else { Vec::new() };
                    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = s.write_all(head.as_bytes()).await;
                    let _ = s.write_all(&body).await;
                });
            }
        });
        port
    }

    #[tokio::test]
    async fn end_to_end_check_download_and_install() {
        let (sk, pk) = keys();
        let payload = vec![42u8; 5000];
        let port = serve(payload.clone(), |url| serde_json::to_string(&manifest(&sk, &payload, "1.3.0", url)).unwrap()).await;
        let dir = std::env::temp_dir().join(format!("mc-upd-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("mc.exe");
        std::fs::write(&exe, b"v1.2").unwrap();
        let up = Updater::with(format!("http://127.0.0.1:{port}/update.json"), Some(pk), Some(exe.clone()), "1.2.0".into());
        assert!(up.configured());
        let st = up.check().await;
        let Status::Available(m) = st else { panic!("attendu : mise à jour disponible, obtenu {st:?}") };
        assert_eq!(m.version, "1.3.0");
        up.install(&m).await.unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"v1.2", "l'exécutable n'est pas touché avant le redémarrage");
        let (staged, _) = up.staged.relock().clone().expect("version préparée");
        assert_eq!(std::fs::read(&staged).unwrap(), payload);
        assert!(matches!(up.status(), Status::Installed(v) if v == "1.3.0"));
        apply_in_place(&staged, &exe, Duration::from_secs(1)).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), payload);
        let _ = std::fs::remove_file(&staged);
        // fichier altéré côté serveur : refusé, l'exécutable reste intact
        std::fs::write(&exe, b"v1.2").unwrap();
        let tampered = vec![43u8; 5000];
        let port = serve(tampered, |url| serde_json::to_string(&manifest(&sk, &payload, "1.4.0", url)).unwrap()).await;
        let up = Updater::with(format!("http://127.0.0.1:{port}/update.json"), Some(pk), Some(exe.clone()), "1.2.0".into());
        let Status::Available(m) = up.check().await else { panic!("annonce valide attendue") };
        assert!(up.install(&m).await.unwrap_err().contains("empreinte"));
        assert_eq!(std::fs::read(&exe).unwrap(), b"v1.2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn same_version_and_bad_signature_install_nothing() {
        let (sk, pk) = keys();
        let payload = vec![1u8; 4096];
        let port = serve(payload.clone(), |url| serde_json::to_string(&manifest(&sk, &payload, "1.2.0", url)).unwrap()).await;
        let up = Updater::with(format!("http://127.0.0.1:{port}/update.json"), Some(pk), None, "1.2.0".into());
        assert_eq!(up.check().await, Status::UpToDate);
        // annonce signée par quelqu'un d'autre
        let evil = SigningKey::from_bytes(&[3u8; 32]);
        let port = serve(payload.clone(), |url| serde_json::to_string(&manifest(&evil, &payload, "9.0.0", url)).unwrap()).await;
        let up = Updater::with(format!("http://127.0.0.1:{port}/update.json"), Some(pk), None, "1.2.0".into());
        assert!(matches!(up.check().await, Status::Error(e) if e.contains("signature")));
    }

    #[test]
    fn unconfigured_updater_stays_silent() {
        let up = Updater::with(String::new(), None, None, "1.0.0".into());
        assert!(!up.configured());
        assert!(!Updater::with("http://exemple.org/update.json".into(), Some([0; 32]), None, "1.0.0".into()).configured(), "https obligatoire");
    }
}
