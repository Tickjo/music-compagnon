//! Réglages du bot vocal, dans `voice.json` (à part de `compagnon.json`). Aucun secret ici : les jetons sont dans `secrets`.

use super::api::valid_snowflake;
use super::queue::Repeat;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceSettings {
    /// Le bot se connecte à Discord au démarrage de l'application.
    pub enabled: bool,
    /// Identifiant (public) de l'application Discord de l'utilisateur.
    pub client_id: String,
    pub guild_id: String,
    pub channel_id: String,
    /// Anciennes versions : dossiers et fichiers du bot (repris par la bibliothèque commune, voir `audiolib::Library`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// 0.0 – 1.0.
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Minutes sans lecture avant que le bot quitte le salon.
    pub idle_leave_minutes: u32,
    /// Écrire les paroles dans le statut du salon vocal.
    pub status_lyrics: bool,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self { enabled: false, client_id: String::new(), guild_id: String::new(), channel_id: String::new(), folders: vec![], files: vec![], volume: 0.5, shuffle: false, repeat: Repeat::Off, idle_leave_minutes: 10, status_lyrics: true }
    }
}

impl VoiceSettings {
    /// Rend les réglages sûrs, quoi que contienne le fichier.
    pub fn sanitized(mut self) -> Self {
        if !valid_snowflake(&self.client_id) {
            self.client_id.clear();
        }
        if !valid_snowflake(&self.guild_id) {
            self.guild_id.clear();
            self.channel_id.clear();
        }
        if !valid_snowflake(&self.channel_id) {
            self.channel_id.clear();
        }
        let dedup = |v: &mut Vec<String>, max: usize| {
            let mut seen = std::collections::HashSet::new();
            v.retain(|p| !p.is_empty() && p.len() < 1024 && seen.insert(p.clone()));
            v.truncate(max);
        };
        dedup(&mut self.folders, crate::audiolib::MAX_FOLDERS);
        dedup(&mut self.files, crate::audiolib::MAX_SINGLE_FILES);
        self.volume = if self.volume.is_finite() { self.volume.clamp(0.0, 1.0) } else { 0.5 };
        self.idle_leave_minutes = self.idle_leave_minutes.clamp(1, 120);
        self
    }
}

pub fn load(dir: &Path) -> VoiceSettings {
    std::fs::read_to_string(dir.join("voice.json")).ok().and_then(|t| serde_json::from_str::<VoiceSettings>(&t).ok()).unwrap_or_default().sanitized()
}

pub fn save(dir: &Path, s: &VoiceSettings) -> std::io::Result<()> {
    crate::config::write_private(&dir.join("voice.json"), &serde_json::to_string_pretty(s).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe_and_off() {
        let s = VoiceSettings::default();
        assert!(!s.enabled && s.client_id.is_empty() && s.volume == 0.5 && s.idle_leave_minutes == 10);
    }

    #[test]
    fn sanitizing_drops_anything_suspicious() {
        let s = VoiceSettings {
            client_id: "pas un id".into(),
            guild_id: "../../x".into(),
            channel_id: "123456789012345678".into(),
            folders: vec!["/a".into(), "/a".into(), "".into(), "/b".into()],
            volume: f32::NAN,
            idle_leave_minutes: 0,
            ..Default::default()
        }
        .sanitized();
        assert!(s.client_id.is_empty());
        assert!(s.guild_id.is_empty() && s.channel_id.is_empty(), "sans serveur valide, le salon n'a plus de sens");
        assert_eq!(s.folders, ["/a", "/b"]);
        assert_eq!(s.volume, 0.5);
        assert_eq!(s.idle_leave_minutes, 1);
        let s = VoiceSettings { volume: 9.0, idle_leave_minutes: 9999, folders: (0..80).map(|i| format!("/d{i}")).collect(), ..Default::default() }.sanitized();
        assert_eq!((s.volume, s.idle_leave_minutes, s.folders.len()), (1.0, 120, crate::audiolib::MAX_FOLDERS));
    }

    #[test]
    fn save_and_load_round_trip_and_a_broken_file_gives_defaults() {
        let d = std::env::temp_dir().join(format!("mc-vs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(load(&d), VoiceSettings::default());
        let s = VoiceSettings { enabled: true, client_id: "123456789012345678".into(), guild_id: "223456789012345678".into(), channel_id: "323456789012345678".into(), folders: vec!["/m".into()], volume: 0.8, shuffle: true, repeat: Repeat::All, ..Default::default() };
        save(&d, &s).unwrap();
        assert_eq!(load(&d), s);
        std::fs::write(d.join("voice.json"), "{ pas du json").unwrap();
        assert_eq!(load(&d), VoiceSettings::default());
        let raw = serde_json::to_string(&s).unwrap();
        assert!(!raw.to_lowercase().contains("token"), "aucun secret dans voice.json");
        let _ = std::fs::remove_dir_all(&d);
    }
}
