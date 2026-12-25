//! Connexion réelle à Discord : passerelle (serenity), voix chiffrée (songbird), vérification d'identité OAuth2 (REST).
//! Le jeton du bot ne sort jamais de ce module : il n'est ni journalisé ni renvoyé.

use crate::discord::*;
use async_trait::async_trait;
use bytes::Bytes;
use serenity::all::{Context, EventHandler, Guild, GatewayIntents, Http, Ready, UnavailableGuild, UserId, VoiceState};
use serenity::gateway::ShardManager;
use songbird::events::{Event, EventContext, EventHandler as VoiceEventHandler, TrackEvent};
use songbird::tracks::{PlayMode, TrackHandle};
use songbird::{CoreEvent, Songbird, SerenityInit};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{broadcast, oneshot};

const API: &str = "https://discord.com/api/v10";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Courbe de gain du curseur : même réglage doux que le bot personnel (le son des fichiers est bien plus fort que la voix).
fn gain(slider: f32) -> f32 {
    let s = slider.clamp(0.0, 1.0);
    0.3 * s * s
}

/// Ce que le bot sait de Discord, tenu à jour par la passerelle.
#[derive(Default)]
struct World {
    bot_id: u64,
    guilds: HashMap<u64, String>,
    channels: HashMap<u64, String>,
    voice: HashMap<(u64, u64), u64>,
    names: HashMap<u64, String>,
}

struct Handler {
    world: Arc<Mutex<World>>,
    ev: broadcast::Sender<DiscordEvent>,
    ready: Mutex<Option<oneshot::Sender<(u64, u64)>>>,
}

#[serenity::async_trait]
impl EventHandler for Handler {
    async fn ready(&self, _ctx: Context, ready: Ready) {
        lock(&self.world).bot_id = ready.user.id.get();
        if let Some(tx) = lock(&self.ready).take() {
            let _ = tx.send((ready.user.id.get(), ready.application.id.get()));
        }
    }

    async fn guild_create(&self, _ctx: Context, guild: Guild, _is_new: Option<bool>) {
        let gid = guild.id.get();
        let mut w = lock(&self.world);
        w.guilds.insert(gid, guild.name.clone());
        for (cid, ch) in &guild.channels {
            w.channels.insert(cid.get(), ch.name.clone());
        }
        w.voice.retain(|(g, _), _| *g != gid);
        for (uid, vs) in &guild.voice_states {
            if let Some(c) = vs.channel_id {
                w.voice.insert((gid, uid.get()), c.get());
                if let Some(m) = &vs.member {
                    w.names.insert(uid.get(), m.display_name().to_string());
                }
            }
        }
    }

    async fn guild_delete(&self, _ctx: Context, incomplete: UnavailableGuild, _full: Option<Guild>) {
        if incomplete.unavailable {
            return; // panne de Discord, pas un départ du serveur
        }
        let gid = incomplete.id.get();
        {
            let mut w = lock(&self.world);
            w.guilds.remove(&gid);
            w.voice.retain(|(g, _), _| *g != gid);
        }
        let _ = self.ev.send(DiscordEvent::Dropped { guild: gid });
    }

    async fn voice_state_update(&self, _ctx: Context, _old: Option<VoiceState>, new: VoiceState) {
        let Some(g) = new.guild_id else { return };
        let (gid, uid) = (g.get(), new.user_id.get());
        let bot = {
            let mut w = lock(&self.world);
            match new.channel_id {
                Some(c) => {
                    w.voice.insert((gid, uid), c.get());
                }
                None => {
                    w.voice.remove(&(gid, uid));
                }
            }
            if let Some(m) = &new.member {
                w.names.insert(uid, m.display_name().to_string());
            }
            w.bot_id
        };
        if uid == bot && new.channel_id.is_none() {
            let _ = self.ev.send(DiscordEvent::Dropped { guild: gid }); // expulsé, ou salon supprimé
        } else {
            let _ = self.ev.send(DiscordEvent::Voice { guild: gid });
        }
    }
}

/// Événements de la connexion vocale d'un serveur : perte définitive de la voix = le bot n'est plus là.
struct VoiceLink {
    guild: u64,
    up: Arc<Mutex<HashMap<u64, bool>>>,
    ev: broadcast::Sender<DiscordEvent>,
}

#[async_trait]
impl VoiceEventHandler for VoiceLink {
    async fn act(&self, ctx: &EventContext<'_>) -> Option<Event> {
        use songbird::events::context_data::DisconnectReason;
        use songbird::model::CloseCode;
        match ctx {
            EventContext::DriverConnect(_) | EventContext::DriverReconnect(_) => {
                lock(&self.up).insert(self.guild, true);
            }
            EventContext::DriverDisconnect(d) => match d.reason {
                None | Some(DisconnectReason::Requested) => {}
                Some(DisconnectReason::WsClosed(Some(CloseCode::Disconnected))) => {
                    let _ = self.ev.send(DiscordEvent::Dropped { guild: self.guild });
                }
                Some(_) => {
                    // coupure : songbird retente seul ; sans retour sous 25 s, on considère le bot perdu
                    lock(&self.up).insert(self.guild, false);
                    let (up, ev, guild) = (self.up.clone(), self.ev.clone(), self.guild);
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_secs(25)).await;
                        if lock(&up).get(&guild) == Some(&false) {
                            let _ = ev.send(DiscordEvent::Dropped { guild });
                        }
                    });
                }
            },
            _ => {}
        }
        None
    }
}

/// Fin ou erreur d'une piste.
struct TrackDone {
    guild: u64,
    play_id: u64,
    ev: broadcast::Sender<DiscordEvent>,
}

#[async_trait]
impl VoiceEventHandler for TrackDone {
    async fn act(&self, ctx: &EventContext<'_>) -> Option<Event> {
        if let EventContext::Track(t) = ctx {
            if let Some((state, _)) = t.first() {
                if matches!(state.playing, PlayMode::Errored(_)) {
                    eprintln!("piste illisible sur le serveur {} (fichier Ogg/Opus invalide ?)", self.guild);
                }
            }
        }
        let _ = self.ev.send(DiscordEvent::TrackEnded { guild: self.guild, play_id: self.play_id });
        None
    }
}

pub struct RealDiscord {
    world: Arc<Mutex<World>>,
    sb: Arc<Songbird>,
    shards: Arc<ShardManager>,
    http: Arc<Http>,
    web: reqwest::Client,
    token: String,
    ev: broadcast::Sender<DiscordEvent>,
    up: Arc<Mutex<HashMap<u64, bool>>>,
    tracks: Mutex<HashMap<u64, TrackHandle>>,
    linked: Mutex<std::collections::HashSet<u64>>,
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none()).build().unwrap_or_default()
}

/// Les dépendances activent deux fournisseurs TLS dans rustls, qui refuse alors d'en choisir un : la WebSocket vocale de songbird
/// s'arrêtait net (le bot entrait dans le salon puis repartait). On en désigne un pour tout le programme.
fn install_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default(); // Err : déjà fait
}

/// Démarre le bot et attend qu'il soit prêt (30 s au plus). Retourne la connexion à Discord et la vérification d'identité.
pub async fn connect(token: String) -> Result<(Arc<RealDiscord>, Arc<RealIdentity>), String> {
    install_tls_provider();
    let intents = GatewayIntents::GUILDS | GatewayIntents::GUILD_VOICE_STATES;
    let sb = Songbird::serenity_from_config(songbird::Config::default());
    let world = Arc::new(Mutex::new(World::default()));
    let (ev, _) = broadcast::channel(256);
    let up = Arc::new(Mutex::new(HashMap::new()));
    let (tx, rx) = oneshot::channel();
    let handler = Handler { world: world.clone(), ev: ev.clone(), ready: Mutex::new(Some(tx)) };
    let mut client = serenity::Client::builder(&token, intents)
        .event_handler(handler)
        .register_songbird_with(sb.clone())
        .await
        .map_err(|e| format!("client Discord : {e}"))?;
    let shards = client.shard_manager.clone();
    let http = client.http.clone();
    tokio::spawn(async move {
        if let Err(e) = client.start().await {
            eprintln!("la passerelle Discord s'est arrêtée : {e}");
            std::process::exit(2); // l'hébergeur relance le service
        }
    });
    let (_bot_id, app_id) = match tokio::time::timeout(Duration::from_secs(30), rx).await {
        Ok(Ok(ids)) => ids,
        _ => return Err("Discord n'a pas répondu à temps (jeton refusé ?)".into()),
    };
    let d = Arc::new(RealDiscord { world, sb, shards, http, web: http_client(), token, ev, up, tracks: Mutex::new(HashMap::new()), linked: Mutex::new(Default::default()) });
    Ok((d, Arc::new(RealIdentity { web: http_client(), app_id })))
}

impl RealDiscord {
    /// Ferme proprement la passerelle (les salons sont déjà quittés par le serveur à l'arrêt).
    pub async fn shutdown(&self) {
        self.shards.shutdown_all().await;
    }

    async fn name_of(&self, user: u64) -> String {
        if let Some(n) = lock(&self.world).names.get(&user).cloned() {
            return n;
        }
        let name = match self.http.get_user(UserId::new(user)).await {
            Ok(u) => u.global_name.clone().unwrap_or_else(|| u.name.clone()),
            Err(_) => String::new(),
        };
        lock(&self.world).names.insert(user, name.clone());
        name
    }
}

#[async_trait]
impl Discord for RealDiscord {
    async fn guilds(&self) -> Vec<GuildInfo> {
        let mut v: Vec<GuildInfo> = lock(&self.world).guilds.iter().map(|(id, name)| GuildInfo { id: *id, name: name.clone() }).collect();
        v.sort_by_key(|g| g.id);
        v
    }

    async fn voice_of(&self, guild: u64, user: u64) -> Option<Chan> {
        let w = lock(&self.world);
        let id = *w.voice.get(&(guild, user))?;
        Some(Chan { id, name: w.channels.get(&id).cloned().unwrap_or_else(|| "salon vocal".into()) })
    }

    async fn voice_members(&self, guild: u64, channel: u64) -> Vec<Person> {
        let ids: Vec<u64> = {
            let w = lock(&self.world);
            let mut v: Vec<u64> = w.voice.iter().filter(|((g, u), c)| *g == guild && **c == channel && *u != w.bot_id).map(|((_, u), _)| *u).collect();
            v.sort_unstable();
            v
        };
        let mut out = Vec::new();
        for id in ids.into_iter().take(50) {
            out.push(Person { id, name: self.name_of(id).await });
        }
        out
    }

    async fn join(&self, guild: u64, channel: u64) -> Result<(), String> {
        use serenity::all::{ChannelId, GuildId};
        let joined = tokio::time::timeout(Duration::from_secs(25), self.sb.join(GuildId::new(guild), ChannelId::new(channel))).await;
        let call = match joined {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => {
                eprintln!("connexion vocale impossible sur le serveur {guild} : {e}");
                if e.should_leave_server() {
                    let _ = self.sb.remove(GuildId::new(guild)).await;
                }
                return Err("le bot n'a pas pu rejoindre ce salon (a-t-il le droit de s'y connecter et de parler ?)".into());
            }
            Err(_) => {
                eprintln!("connexion vocale sans réponse après 25 s sur le serveur {guild}");
                let _ = self.sb.remove(GuildId::new(guild)).await;
                return Err("Discord n'a pas répondu à temps : réessaie".into());
            }
        };
        lock(&self.up).insert(guild, true);
        if lock(&self.linked).insert(guild) {
            let mut h = call.lock().await;
            let link = || VoiceLink { guild, up: self.up.clone(), ev: self.ev.clone() };
            h.add_global_event(Event::Core(CoreEvent::DriverConnect), link());
            h.add_global_event(Event::Core(CoreEvent::DriverReconnect), link());
            h.add_global_event(Event::Core(CoreEvent::DriverDisconnect), link());
        }
        Ok(())
    }

    async fn play(&self, guild: u64, data: Bytes, volume: f32, play_id: u64) -> Result<(), String> {
        use serenity::all::GuildId;
        let Some(call) = self.sb.get(GuildId::new(guild)) else { return Err("le bot n'est pas dans un salon".into()) };
        let handle = call.lock().await.play_only_input(songbird::input::Input::from(data));
        let _ = handle.set_volume(gain(volume));
        let done = || TrackDone { guild, play_id, ev: self.ev.clone() };
        let _ = handle.add_event(Event::Track(TrackEvent::End), done());
        let _ = handle.add_event(Event::Track(TrackEvent::Error), done());
        lock(&self.tracks).insert(guild, handle);
        Ok(())
    }

    async fn pause(&self, guild: u64, paused: bool) {
        if let Some(h) = lock(&self.tracks).get(&guild) {
            let _ = if paused { h.pause() } else { h.play() };
        }
    }

    async fn set_volume(&self, guild: u64, volume: f32) {
        if let Some(h) = lock(&self.tracks).get(&guild) {
            let _ = h.set_volume(gain(volume));
        }
    }

    async fn stop(&self, guild: u64) {
        if let Some(h) = lock(&self.tracks).remove(&guild) {
            let _ = h.stop();
        }
    }

    async fn leave(&self, guild: u64) {
        use serenity::all::GuildId;
        lock(&self.tracks).remove(&guild);
        lock(&self.linked).remove(&guild);
        lock(&self.up).remove(&guild);
        let _ = self.sb.remove(GuildId::new(guild)).await;
    }

    async fn say(&self, channel: u64, text: String) {
        // aucune mention n'est jamais interprétée (`parse: []`), même si un nom en contenait
        let body = serde_json::json!({"content": text.chars().take(1900).collect::<String>(), "allowed_mentions": {"parse": []}});
        let _ = self.web.post(format!("{API}/channels/{channel}/messages")).header("Authorization", format!("Bot {}", self.token)).header("Content-Type", "application/json").body(body.to_string()).send().await;
    }

    async fn status(&self, channel: u64, text: String) -> Result<(), ()> {
        let body = serde_json::json!({ "status": text });
        let sent = self.web.put(format!("{API}/channels/{channel}/voice-status")).header("Authorization", format!("Bot {}", self.token)).header("Content-Type", "application/json").body(body.to_string()).send().await;
        match sent {
            Ok(r) if r.status().is_success() => Ok(()),
            Ok(r) if r.status().as_u16() == 403 => Err(()),
            _ => Ok(()), // limite de débit ou panne passagère : la ligne suivante réessaiera
        }
    }

    fn events(&self) -> broadcast::Receiver<DiscordEvent> {
        self.ev.subscribe()
    }
}

/// Vérification d'identité : `GET /oauth2/@me` avec le jeton de l'utilisateur. Le jeton doit avoir été délivré pour CETTE application
/// (un jeton d'une autre application n'est pas accepté) et porter les droits `identify` et `guilds`.
pub struct RealIdentity {
    web: reqwest::Client,
    app_id: u64,
}

#[async_trait]
impl Identity for RealIdentity {
    async fn identify(&self, token: &str) -> Result<Who, IdError> {
        let get = |url: String| {
            let req = self.web.get(url).header("Authorization", format!("Bearer {token}"));
            async move {
                let r = req.send().await.map_err(|_| IdError::Unavailable)?;
                match r.status().as_u16() {
                    200 => r.text().await.map_err(|_| IdError::Unavailable),
                    401 | 403 => Err(IdError::Invalid),
                    _ => Err(IdError::Unavailable),
                }
            }
        };
        let me: serde_json::Value = serde_json::from_str(&get(format!("{API}/oauth2/@me")).await?).map_err(|_| IdError::Unavailable)?;
        let app_ok = me["application"]["id"].as_str().and_then(|s| s.parse::<u64>().ok()) == Some(self.app_id);
        let scopes: Vec<&str> = me["scopes"].as_array().map(|a| a.iter().filter_map(|s| s.as_str()).collect()).unwrap_or_default();
        if !app_ok || !scopes.contains(&"identify") || !scopes.contains(&"guilds") {
            return Err(IdError::Invalid);
        }
        let id = me["user"]["id"].as_str().and_then(|s| s.parse::<u64>().ok()).filter(|n| *n != 0).ok_or(IdError::Invalid)?;
        let name = me["user"]["global_name"].as_str().filter(|s| !s.is_empty()).or(me["user"]["username"].as_str()).unwrap_or("?").to_string();
        let mut guilds = Vec::new();
        let mut after = 0u64;
        for _ in 0..5 {
            let url = if after == 0 { format!("{API}/users/@me/guilds?limit=200") } else { format!("{API}/users/@me/guilds?limit=200&after={after}") };
            let page: serde_json::Value = serde_json::from_str(&get(url).await?).map_err(|_| IdError::Unavailable)?;
            let list = page.as_array().cloned().unwrap_or_default();
            for g in &list {
                if let Some(gid) = g["id"].as_str().and_then(|s| s.parse::<u64>().ok()) {
                    guilds.push(gid);
                    after = after.max(gid);
                }
            }
            if list.len() < 200 {
                break;
            }
        }
        Ok(Who { id, name, guilds })
    }
}

#[cfg(test)]
mod tests {
    /// La voix (songbird) ouvre sa WebSocket avec le fournisseur TLS « du processus » : sans lui, sa tâche s'arrête net et le bot
    /// quitte le salon au bout du délai.
    #[test]
    fn voice_tls_has_a_crypto_provider() {
        super::install_tls_provider();
        let _ = rustls::ClientConfig::builder().with_root_certificates(rustls::RootCertStore::empty()).with_no_client_auth();
    }
}
