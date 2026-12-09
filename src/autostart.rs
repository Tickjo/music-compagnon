//! Lancement à l'ouverture de session Windows (clé de registre utilisateur `Run`, sans droits administrateur).

/// Au lancement : si « Lancer avec Windows » est actif, ré-inscrit l'emplacement ACTUEL de l'exécutable. Répare une entrée
/// devenue fausse (programme déplacé ou renommé, nouvelle version à un autre endroit) ou retirée (nettoyeur, antivirus).
pub fn refresh(enabled: bool) {
    if enabled
        && let Err(e) = set(true) {
            tracing::warn!("démarrage avec Windows : {e}");
        }
}

/// Commande inscrite au démarrage de Windows : `--minimized` lance l'application masquée dans la zone de notification.
pub fn run_value(exe: &std::path::Path) -> String {
    format!("\"{}\" --minimized", exe.display())
}

/// Écrit / supprime l'entrée par l'API du registre (plus de processus `reg.exe` lancé : ce type de lancement caché est une des
/// choses que les antivirus jugent suspectes autour d'une clé de démarrage).
#[cfg(windows)]
mod reg {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};
    use windows::core::PCWSTR;

    const SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const ERROR_FILE_NOT_FOUND: u32 = 2;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn set_value(name: &str, value: &str) -> Result<(), String> {
        let (key, name, data) = (wide(SUBKEY), wide(name), wide(value));
        let err = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), REG_SZ.0, Some(data.as_ptr().cast()), (data.len() * 2) as u32)
        };
        if err.0 == 0 { Ok(()) } else { Err(format!("écriture de la clé de démarrage refusée (code {})", err.0)) }
    }

    /// Vrai si l'entrée de démarrage existe (écrite par l'application ou par l'installateur).
    pub fn has_value(name: &str) -> bool {
        use windows::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};
        let (key, name) = (wide(SUBKEY), wide(name));
        unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_SZ, None, None, None).0 == 0 }
    }

    /// Une valeur absente n'est pas une erreur.
    pub fn delete_value(name: &str) -> Result<(), String> {
        let (key, name) = (wide(SUBKEY), wide(name));
        let err = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr())) };
        if err.0 == 0 || err.0 == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(format!("suppression de la clé de démarrage refusée (code {})", err.0)) }
    }
}

/// L'entrée de démarrage « MusicCompagnon » existe-t-elle ? L'installateur l'écrit quand on coche « Lancer avec Windows » : au
/// premier lancement l'application aligne alors son réglage dessus (sinon la case resterait décochée).
#[cfg(windows)]
pub fn is_registered() -> bool {
    reg::has_value("MusicCompagnon")
}

#[cfg(not(windows))]
pub fn is_registered() -> bool {
    false
}

#[cfg(windows)]
pub fn set(enabled: bool) -> Result<(), String> {
    const NAME: &str = "MusicCompagnon";
    // Ancienne entrée (avant le renommage en « Music Compagnon ») : toujours retirée, elle pointe vers l'ancien .exe.
    let _ = reg::delete_value("DeezerCompagnon");
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        reg::set_value(NAME, &run_value(&exe))
    } else {
        reg::delete_value(NAME)
    }
}

#[cfg(not(windows))]
pub fn set(_enabled: bool) -> Result<(), String> {
    Err("disponible uniquement sous Windows".into())
}

/// Langue écrite par l'installateur (valeur `Language` de `HKCU\\Software\\MusicCompagnon` : « french » ou « english »).
#[cfg(windows)]
pub fn installer_language() -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::PCWSTR;
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (key, name) = (wide(r"Software\MusicCompagnon"), wide("Language"));
    let mut buf = [0u16; 32];
    let mut len = std::mem::size_of_val(&buf) as u32;
    let err = unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len as *mut u32)) };
    if err.0 != 0 {
        return None;
    }
    let n = (len as usize / 2).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string())
}

#[cfg(not(windows))]
pub fn installer_language() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn startup_command_is_quoted_and_starts_minimized() {
        let v = super::run_value(std::path::Path::new(r"C:\Program Files\Music Compagnon\music-compagnon.exe"));
        assert_eq!(v, r#""C:\Program Files\Music Compagnon\music-compagnon.exe" --minimized"#);
    }
}
