//! Ce que le bot Discord (`crate::globalbot`) utilise côté application : connexion du compte, file d'attente, secrets chiffrés,
//! statut du salon vocal. Le nom « voice » vient de l'ancien bot personnel (jeton à soi), retiré.
//!
//! Seuls des fichiers audio présents sur l'ordinateur de l'utilisateur sont joués : les conditions d'utilisation de Deezer, Spotify et
//! YouTube interdisent de rediffuser leur contenu par un bot.

pub mod api;
pub mod oauth;
pub mod queue;
pub mod secrets;
pub mod status;
#[cfg(test)]
pub(crate) mod testutil;

use std::path::Path;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum AccountStatus {
    #[default]
    Out,
    LoggingIn,
    In(String),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    pub state: PlayState,
    pub title: String,
    pub artist: String,
    pub duration: Option<f64>,
    pub position: f64,
    /// Numéro dans l'ordre de lecture et taille de la file.
    pub number: usize,
    pub total: usize,
}

pub use crate::audiolib::PlaylistInfo;

/// Nettoie ce que l'ancien bot personnel a laissé : ses dossiers de musique passent dans la bibliothèque commune (très anciennes
/// versions), puis le jeton du bot, la connexion du compte et les réglages sont effacés (le jeton ne sert plus à rien).
pub fn retire_personal_bot(dir: &Path, library: &crate::audiolib::Library) {
    let path = dir.join("voice.json");
    if let Ok(text) = std::fs::read_to_string(&path) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return };
        let list = |k: &str| v[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>();
        let (folders, files) = (list("folders"), list("files"));
        if !folders.is_empty() || !files.is_empty() {
            library.migrate_from(&folders, &files);
        }
        let _ = std::fs::remove_file(&path);
    }
    let store = secrets::SecretStore::new(dir);
    store.delete("bot-token");
    store.delete("oauth");
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_old_personal_bot_is_cleaned_up_without_losing_the_music() {
        let dir = std::env::temp_dir().join(format!("mc-retire-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let music = dir.join("musique");
        std::fs::create_dir_all(&music).unwrap();
        let global = dir.join("global");
        std::fs::create_dir_all(&global).unwrap();
        for d in [&dir, &global] {
            super::secrets::SecretStore::new(d).save("oauth", "x").unwrap();
        }
        super::secrets::SecretStore::new(&dir).save("bot-token", "x").unwrap();
        std::fs::write(dir.join("voice.json"), serde_json::json!({ "folders": [music] }).to_string()).unwrap();
        let lib = crate::audiolib::Library::load(&dir);
        super::retire_personal_bot(&dir, &lib);
        assert_eq!(lib.playlists().len(), 1);
        assert!(!dir.join("voice.json").exists() && !dir.join("voice-bot-token.sec").exists() && !dir.join("voice-oauth.sec").exists());
        assert!(global.join("voice-oauth.sec").exists(), "la connexion du bot global reste");
    }
}
