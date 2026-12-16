//! Connexion du bot à Discord : passerelle (serenity) + voix chiffrée (songbird). Rien d'autre : aucune commande de salon textuel,
//! aucune lecture de messages (seuls les intents « serveurs » et « états vocaux », non privilégiés).

use super::secrets::Secret;
use serenity::all::{Context, EventHandler, GatewayIntents, Ready};
use serenity::async_trait;
use serenity::gateway::ShardManager;
use songbird::{Config, Songbird, SerenityInit};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// Un bot connecté.
pub struct Bot {
    pub sb: Arc<Songbird>,
    pub shards: Arc<ShardManager>,
    pub user_id: String,
    pub user_name: String,
}

/// Ce que la passerelle signale au programme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BotEvent {
    /// La passerelle s'est terminée : `fatal` = inutile de réessayer (jeton ou intents refusés).
    Stopped { message: String, fatal: bool },
}

struct Handler {
    ready: std::sync::Mutex<Option<oneshot::Sender<(String, String)>>>,
}

#[async_trait]
impl EventHandler for Handler {
    async fn ready(&self, _ctx: Context, ready: Ready) {
        if let Some(tx) = self.ready.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = tx.send((ready.user.id.to_string(), ready.user.name.clone()));
        }
    }
}

/// Message lisible pour une erreur de passerelle, et si elle est définitive.
pub fn describe_gateway_error(e: &serenity::Error) -> (String, bool) {
    use serenity::Error;
    use serenity::gateway::GatewayError;
    match e {
        Error::Gateway(GatewayError::InvalidAuthentication) => ("Discord a refusé le jeton du bot : recolle un jeton valide (Portail développeur → Bot → Reset Token)".into(), true),
        Error::Gateway(GatewayError::InvalidGatewayIntents | GatewayError::DisallowedGatewayIntents) => ("Discord refuse les droits demandés au bot (intents)".into(), true),
        Error::Http(_) => ("Discord est injoignable : vérifie ta connexion".into(), false),
        other => (format!("connexion à Discord interrompue : {}", other.to_string().chars().take(120).collect::<String>()), false),
    }
}

/// Démarre le bot et attend qu'il soit prêt (30 s au plus). Les arrêts ultérieurs sont signalés sur `events`.
pub async fn start_bot(token: &Secret, events: mpsc::UnboundedSender<BotEvent>) -> Result<Bot, (String, bool)> {
    let intents = GatewayIntents::GUILDS | GatewayIntents::GUILD_VOICE_STATES;
    let sb = Songbird::serenity_from_config(Config::default());
    let (tx, rx) = oneshot::channel();
    let handler = Handler { ready: std::sync::Mutex::new(Some(tx)) };
    let mut client = serenity::Client::builder(token.expose(), intents)
        .event_handler(handler)
        .register_songbird_with(sb.clone())
        .await
        .map_err(|e| describe_gateway_error(&e))?;
    let shards = client.shard_manager.clone();
    let ev = events.clone();
    let (done_tx, mut done_rx) = oneshot::channel::<(String, bool)>();
    tokio::spawn(async move {
        let res = client.start().await;
        let (message, fatal) = match res {
            Ok(()) => ("le bot s'est arrêté".to_string(), false),
            Err(e) => describe_gateway_error(&e),
        };
        let _ = done_tx.send((message.clone(), fatal));
        let _ = ev.send(BotEvent::Stopped { message, fatal });
    });
    tokio::select! {
        ready = rx => match ready {
            Ok((user_id, user_name)) => Ok(Bot { sb, shards, user_id, user_name }),
            Err(_) => Err(("le bot n'a pas pu démarrer".into(), false)),
        },
        stopped = &mut done_rx => Err(stopped.unwrap_or(("le bot s'est arrêté".into(), false))),
        _ = tokio::time::sleep(Duration::from_secs(30)) => {
            shards.shutdown_all().await;
            Err(("Discord ne répond pas : réessaie dans un instant".into(), false))
        }
    }
}

impl Bot {
    /// Quitte le salon éventuel puis ferme la passerelle.
    pub async fn shutdown(&self, guild: Option<serenity::all::GuildId>) {
        if let Some(g) = guild {
            let _ = self.sb.remove(g).await;
        }
        self.shards.shutdown_all().await;
    }
}
