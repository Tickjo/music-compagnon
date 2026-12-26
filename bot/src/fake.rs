//! Fausse implémentation de Discord pour les tests (serveur ici, bout en bout dans l'application) : tout est en mémoire.

use crate::discord::*;
use crate::track::Track;
use async_trait::async_trait;
use bytes::Bytes;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::{broadcast, mpsc, oneshot};

#[derive(Default)]
struct State {
    guilds: Vec<GuildInfo>,
    channels: HashMap<u64, String>,
    voice: HashMap<(u64, u64), u64>,
    names: HashMap<u64, String>,
    joined: HashMap<u64, u64>,
    playing: HashMap<u64, (Arc<Track>, f32, bool, u64)>,
    said: Vec<(u64, String)>,
    statuses: Vec<(u64, String)>,
    fail_join: Option<String>,
    volumes: HashMap<u64, f32>,
}

pub struct FakeDiscord {
    st: Mutex<State>,
    ev: broadcast::Sender<DiscordEvent>,
    cmd_tx: mpsc::Sender<Command>,
    cmd_rx: Mutex<Option<mpsc::Receiver<Command>>>,
}

impl Default for FakeDiscord {
    fn default() -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel(16);
        FakeDiscord { st: Mutex::new(State::default()), ev: broadcast::channel(64).0, cmd_tx, cmd_rx: Mutex::new(Some(cmd_rx)) }
    }
}

impl FakeDiscord {
    fn st(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Quelqu'un tape une commande ; la réponse arrive sur le canal rendu.
    pub fn command(&self, guild: u64, user: u64, user_name: &str, name: &str, arg: Option<&str>) -> oneshot::Receiver<Reply> {
        self.interaction(Kind::Run, guild, user, user_name, name, arg)
    }

    /// Comme `command`, pour les propositions de saisie et les boutons.
    pub fn interaction(&self, kind: Kind, guild: u64, user: u64, user_name: &str, name: &str, arg: Option<&str>) -> oneshot::Receiver<Reply> {
        let (reply, rx) = oneshot::channel();
        let _ = self.cmd_tx.try_send(Command { guild, user, user_name: user_name.into(), name: name.into(), arg: arg.map(Into::into), english: false, kind, reply });
        rx
    }

    pub fn add_guild(&self, id: u64, name: &str) {
        self.st().guilds.push(GuildInfo { id, name: name.into() });
    }

    pub fn add_channel(&self, id: u64, name: &str) {
        self.st().channels.insert(id, name.into());
    }

    /// Place (ou retire) un utilisateur dans un salon vocal.
    pub fn set_voice(&self, guild: u64, user: u64, name: &str, channel: Option<u64>) {
        {
            let mut s = self.st();
            s.names.insert(user, name.into());
            match channel {
                Some(c) => s.voice.insert((guild, user), c),
                None => s.voice.remove(&(guild, user)),
            };
        }
        let _ = self.ev.send(DiscordEvent::Voice { guild });
    }

    pub fn fail_next_join(&self, why: &str) {
        self.st().fail_join = Some(why.into());
    }

    /// Le titre en cours se termine de lui-même.
    pub fn finish_track(&self, guild: u64) {
        let play_id = self.st().playing.remove(&guild).map(|p| p.3);
        if let Some(play_id) = play_id {
            let _ = self.ev.send(DiscordEvent::TrackEnded { guild, play_id });
        }
    }

    /// Le bot est expulsé du salon.
    pub fn kick(&self, guild: u64) {
        self.st().joined.remove(&guild);
        self.st().playing.remove(&guild);
        let _ = self.ev.send(DiscordEvent::Dropped { guild });
    }

    pub fn joined(&self, guild: u64) -> Option<u64> {
        self.st().joined.get(&guild).copied()
    }

    /// Piste en cours : (octets, volume, en pause).
    pub fn playing(&self, guild: u64) -> Option<(Bytes, f32, bool)> {
        self.st().playing.get(&guild).map(|p| (p.0.received(), p.1, p.2))
    }

    pub fn volume(&self, guild: u64) -> Option<f32> {
        self.st().volumes.get(&guild).copied()
    }

    pub fn statuses(&self) -> Vec<(u64, String)> {
        self.st().statuses.clone()
    }

    pub fn said(&self) -> Vec<(u64, String)> {
        self.st().said.clone()
    }
}

#[async_trait]
impl Discord for FakeDiscord {
    async fn guilds(&self) -> Vec<GuildInfo> {
        self.st().guilds.clone()
    }

    async fn voice_of(&self, guild: u64, user: u64) -> Option<Chan> {
        let s = self.st();
        let id = *s.voice.get(&(guild, user))?;
        Some(Chan { id, name: s.channels.get(&id).cloned().unwrap_or_else(|| "salon".into()) })
    }

    async fn voice_members(&self, guild: u64, channel: u64) -> Vec<Person> {
        let s = self.st();
        let mut v: Vec<Person> = s
            .voice
            .iter()
            .filter(|((g, _), c)| *g == guild && **c == channel)
            .map(|((_, u), _)| Person { id: *u, name: s.names.get(u).cloned().unwrap_or_default() })
            .collect();
        v.sort_by_key(|p| p.id);
        v
    }

    async fn join(&self, guild: u64, channel: u64) -> Result<(), String> {
        let mut s = self.st();
        if let Some(why) = s.fail_join.take() {
            return Err(why);
        }
        s.joined.insert(guild, channel);
        Ok(())
    }

    async fn play(&self, guild: u64, track: Arc<Track>, volume: f32, play_id: u64) -> Result<(), String> {
        let mut s = self.st();
        if !s.joined.contains_key(&guild) {
            return Err("pas dans un salon".into());
        }
        s.playing.insert(guild, (track, volume, false, play_id));
        Ok(())
    }

    async fn pause(&self, guild: u64, paused: bool) {
        if let Some(p) = self.st().playing.get_mut(&guild) {
            p.2 = paused;
        }
    }

    async fn set_volume(&self, guild: u64, volume: f32) {
        let mut s = self.st();
        s.volumes.insert(guild, volume);
        if let Some(p) = s.playing.get_mut(&guild) {
            p.1 = volume;
        }
    }

    async fn stop(&self, guild: u64) {
        self.st().playing.remove(&guild);
    }

    async fn leave(&self, guild: u64) {
        let mut s = self.st();
        s.joined.remove(&guild);
        s.playing.remove(&guild);
    }

    async fn say(&self, channel: u64, text: String) {
        self.st().said.push((channel, text));
    }

    async fn status(&self, channel: u64, text: String) -> Result<(), ()> {
        self.st().statuses.push((channel, text));
        Ok(())
    }

    fn events(&self) -> broadcast::Receiver<DiscordEvent> {
        self.ev.subscribe()
    }

    fn commands(&self) -> Option<mpsc::Receiver<Command>> {
        self.cmd_rx.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

/// Fausse vérification d'identité : table jeton → (identifiant, nom, serveurs).
#[derive(Default)]
pub struct FakeIdentity {
    users: Mutex<HashMap<String, Who>>,
    unavailable: Mutex<bool>,
}

impl FakeIdentity {
    pub fn add(&self, token: &str, id: u64, name: &str, guilds: &[u64]) {
        self.users.lock().unwrap_or_else(|e| e.into_inner()).insert(token.into(), Who { id, name: name.into(), guilds: guilds.to_vec() });
    }

    pub fn set_unavailable(&self, on: bool) {
        *self.unavailable.lock().unwrap_or_else(|e| e.into_inner()) = on;
    }
}

#[async_trait]
impl Identity for FakeIdentity {
    async fn identify(&self, token: &str) -> Result<Who, IdError> {
        if *self.unavailable.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(IdError::Unavailable);
        }
        self.users.lock().unwrap_or_else(|e| e.into_inner()).get(token).cloned().ok_or(IdError::Invalid)
    }
}
