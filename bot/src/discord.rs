//! Ce que le serveur attend de Discord (voix, salons, identité). Deux implémentations : la vraie (`real`, serenity + songbird,
//! compilée avec la fonctionnalité `discord`) et une fausse (`fake`) qui sert aux tests de bout en bout sans réseau.

use async_trait::async_trait;
use bytes::Bytes;
use tokio::sync::broadcast;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuildInfo {
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chan {
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: u64,
    pub name: String,
}

/// Ce que Discord signale au serveur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscordEvent {
    /// Le titre lancé avec la génération `play_id` est terminé (ou en erreur).
    TrackEnded { guild: u64, play_id: u64 },
    /// Le bot n'est plus dans le salon (expulsé, salon supprimé, serveur quitté, voix perdue pour de bon).
    Dropped { guild: u64 },
    /// Quelqu'un est arrivé dans un salon vocal, en est parti ou a changé de salon.
    Voice { guild: u64 },
}

#[async_trait]
pub trait Discord: Send + Sync + 'static {
    /// Serveurs où le bot est présent.
    async fn guilds(&self) -> Vec<GuildInfo>;
    /// Salon vocal où se trouve `user` dans `guild` (`None` : dans aucun).
    async fn voice_of(&self, guild: u64, user: u64) -> Option<Chan>;
    /// Personnes (hors bot) présentes dans un salon vocal.
    async fn voice_members(&self, guild: u64, channel: u64) -> Vec<Person>;
    /// Rejoint un salon vocal. `Err` = raison lisible par l'utilisateur.
    async fn join(&self, guild: u64, channel: u64) -> Result<(), String>;
    /// Joue une piste Ogg/Opus entière (remplace la piste en cours). `play_id` identifie cette lecture dans `TrackEnded`.
    async fn play(&self, guild: u64, data: Bytes, volume: f32, play_id: u64) -> Result<(), String>;
    async fn pause(&self, guild: u64, paused: bool);
    /// Volume du curseur (0 à 1) ; la courbe de gain est l'affaire de l'implémentation.
    async fn set_volume(&self, guild: u64, volume: f32);
    /// Arrête la piste en cours (le bot reste dans le salon).
    async fn stop(&self, guild: u64);
    /// Quitte le salon.
    async fn leave(&self, guild: u64);
    /// Écrit dans le salon (sans aucune mention interprétée).
    async fn say(&self, channel: u64, text: String);
    /// Écrit (texte vide : efface) le statut d'un salon vocal.
    async fn status(&self, channel: u64, text: String) -> Result<(), ()>;
    fn events(&self) -> broadcast::Receiver<DiscordEvent>;
}

/// Identité vérifiée d'un utilisateur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Who {
    pub id: u64,
    pub name: String,
    /// Identifiants des serveurs où il se trouve.
    pub guilds: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdError {
    /// Jeton refusé par Discord.
    Invalid,
    /// Discord injoignable ou limite atteinte : réessayer plus tard.
    Unavailable,
}

#[async_trait]
pub trait Identity: Send + Sync + 'static {
    /// Vérifie un jeton d'accès OAuth2 (scopes `identify` et `guilds`) auprès de Discord. Le jeton n'est jamais conservé.
    async fn identify(&self, token: &str) -> Result<Who, IdError>;
}
