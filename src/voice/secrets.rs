//! Stockage des secrets du bot vocal (jeton du bot, jetons OAuth2) : jamais dans `compagnon.json`, jamais dans le journal.
//!
//! Sous Windows, chaque secret est chiffré avec DPAPI (clé liée au compte Windows de l'utilisateur : le fichier copié sur un autre
//! compte ou un autre PC est illisible). Ailleurs (développement, tests), il est écrit tel quel dans un fichier lisible par le
//! seul propriétaire (0600). Dans les deux cas, le fichier est privé et l'écriture est atomique.

use base64::Engine;
use std::io;
use std::path::{Path, PathBuf};

/// Un secret en mémoire : `Debug` n'en montre rien.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: impl Into<String>) -> Self {
        Secret(s.into())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[cfg(windows)]
mod os {
    use std::io;
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData};
    use windows::core::w;

    pub const TAG: &str = "dpapi1";
    /// Entropie propre à l'application : un autre programme du même compte ne peut pas déchiffrer sans la connaître.
    const ENTROPY: &[u8] = b"MusicCompagnon.voice.v1";

    fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 }
    }

    fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY : DPAPI a alloué `cbData` octets à `pbData` ; on les copie puis on libère le tampon (LocalFree) comme le demande la doc.
        unsafe {
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
            v
        }
    }

    pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY : les tampons d'entrée restent valides pendant l'appel ; `out` est rempli par DPAPI.
        unsafe { CryptProtectData(&input, w!("Music Compagnon"), Some(&entropy), None, None, 0, &mut out) }.map_err(|e| io::Error::other(e.to_string()))?;
        Ok(take(out))
    }

    pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY : idem ; `ppszdatadescr` n'est pas demandé.
        unsafe { CryptUnprotectData(&input, None, Some(&entropy), None, None, 0, &mut out) }.map_err(|e| io::Error::other(e.to_string()))?;
        Ok(take(out))
    }
}

#[cfg(not(windows))]
mod os {
    use std::io;
    pub const TAG: &str = "plain1";
    pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
        Ok(data.to_vec())
    }
    pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
        Ok(data.to_vec())
    }
}

pub struct SecretStore {
    dir: PathBuf,
}

impl SecretStore {
    pub fn new(dir: &Path) -> Self {
        Self { dir: dir.to_path_buf() }
    }

    fn path(&self, name: &str) -> io::Result<PathBuf> {
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
            return Err(io::Error::other("nom de secret invalide"));
        }
        Ok(self.dir.join(format!("voice-{name}.sec")))
    }

    pub fn save(&self, name: &str, value: &str) -> io::Result<()> {
        let blob = os::protect(value.as_bytes())?;
        let text = format!("{}:{}", os::TAG, base64::engine::general_purpose::STANDARD.encode(blob));
        crate::config::write_private(&self.path(name)?, &text)
    }

    pub fn load(&self, name: &str) -> Option<Secret> {
        let text = std::fs::read_to_string(self.path(name).ok()?).ok()?;
        let (tag, data) = text.trim().split_once(':')?;
        if tag != os::TAG {
            return None; // copié depuis un autre système : illisible, on repart de zéro
        }
        let blob = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
        String::from_utf8(os::unprotect(&blob).ok()?).ok().map(Secret)
    }

    pub fn delete(&self, name: &str) {
        if let Ok(p) = self.path(name) {
            let _ = std::fs::remove_file(p);
        }
    }

    pub fn exists(&self, name: &str) -> bool {
        self.path(name).is_ok_and(|p| p.exists())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mc-sec-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_secret_round_trips_and_can_be_deleted() {
        let d = tmp("rt");
        let s = SecretStore::new(&d);
        assert!(s.load("bot-token").is_none());
        s.save("bot-token", "MTIz.abc.def").unwrap();
        assert_eq!(s.load("bot-token").unwrap().expose(), "MTIz.abc.def");
        assert!(s.exists("bot-token"));
        s.delete("bot-token");
        assert!(s.load("bot-token").is_none());
        assert!(!s.exists("bot-token"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_file_never_contains_the_secret_in_the_clear_on_windows_and_is_private_elsewhere() {
        let d = tmp("file");
        let s = SecretStore::new(&d);
        s.save("oauth", "super-secret-value").unwrap();
        let raw = std::fs::read_to_string(d.join("voice-oauth.sec")).unwrap();
        assert!(raw.starts_with(os::TAG));
        // base64 : jamais le texte brut
        assert!(!raw.contains("super-secret-value"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(d.join("voice-oauth.sec")).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn bad_names_foreign_or_corrupt_files_are_refused() {
        let d = tmp("bad");
        let s = SecretStore::new(&d);
        assert!(s.save("../evil", "x").is_err());
        assert!(s.save("", "x").is_err());
        assert!(s.save("Upper", "x").is_err());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("voice-a.sec"), "autre:AAAA").unwrap(); // étiquette d'un autre système
        assert!(s.load("a").is_none());
        std::fs::write(d.join("voice-b.sec"), format!("{}:%%%pas-du-base64", os::TAG)).unwrap();
        assert!(s.load("b").is_none());
        std::fs::write(d.join("voice-c.sec"), "").unwrap();
        assert!(s.load("c").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn debug_never_prints_the_secret() {
        assert_eq!(format!("{:?}", Secret::new("abc")), "Secret(***)");
    }
}
