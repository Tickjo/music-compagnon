//! Notification Windows (toast) : prévient d'une mise à jour même quand la fenêtre est masquée dans la zone de notification.
//! Sur les autres systèmes, rien n'est affiché (l'application ne cible que Windows).

/// Identifiant de l'application pour Windows (nom affiché sur la notification).
pub const APP_ID: &str = "MusicCompagnon.App";

/// Texte de la notification annonçant une mise à jour.
pub fn update_text(version: &str) -> (String, String) {
    ("Mise à jour disponible".to_string(), crate::i18n::tr(&format!("Music Compagnon {version} est prêt à être installé. Ouvre l'application pour l'installer.")))
}

/// Affiche une notification (sans bloquer : elle est envoyée depuis un fil dédié). Les échecs sont seulement journalisés.
pub fn show(title: &str, body: &str) {
    #[cfg(windows)]
    {
        let (title, body) = (title.to_string(), body.to_string());
        std::thread::spawn(move || {
            if let Err(e) = win::toast(&title, &body) {
                tracing::warn!("notification Windows impossible : {e}");
            }
        });
    }
    #[cfg(not(windows))]
    {
        tracing::debug!("notification (non affichée hors Windows) : {title} — {body}");
    }
}

#[cfg(windows)]
mod win {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    use windows::core::PCWSTR;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Déclare l'application auprès de Windows (nom affiché sur la notification) ; sans cela, certaines versions de Windows
    /// n'affichent pas la notification d'un programme non installé.
    fn register_app_id() -> Result<(), String> {
        let key = wide(&format!(r"Software\Classes\AppUserModelId\{}", super::APP_ID));
        let (name, data) = (wide("DisplayName"), wide("Music Compagnon"));
        let err = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), REG_SZ.0, Some(data.as_ptr().cast()), (data.len() * 2) as u32)
        };
        if err.0 == 0 { Ok(()) } else { Err(crate::i18n::tr(&format!("enregistrement de l'application refusé (code {})", err.0))) }
    }

    pub fn toast(title: &str, body: &str) -> Result<(), String> {
        // fil dédié : COM est initialisé ici (déjà initialisé autrement = sans importance)
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let _ = register_app_id();
        tauri_winrt_notification::Toast::new(super::APP_ID).title(title).text1(body).show().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn update_text_mentions_the_version() {
        let (t, b) = super::update_text("1.4.0");
        assert!(t.contains("Mise à jour") && b.contains("1.4.0"));
    }
}
