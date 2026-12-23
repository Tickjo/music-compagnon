//! Programme du bot global : `DISCORD_BOT_TOKEN` (secret, jamais affiché) et `PORT` ; voir `bot/DEPLOY.md`.

use mc_bot::{Config, real, serve};
use std::sync::Arc;
use tokio::sync::watch;

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| matches!(v.trim(), "1" | "true" | "yes"))
}

#[tokio::main]
async fn main() {
    let Ok(token) = std::env::var("DISCORD_BOT_TOKEN") else {
        eprintln!("DISCORD_BOT_TOKEN n'est pas défini (jeton du bot : Portail développeur Discord → Bot).");
        std::process::exit(1);
    };
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8788);
    let mut cfg = Config::default();
    cfg.trust_proxy = env_flag("BOT_TRUST_PROXY");
    cfg.fly = std::env::var_os("FLY_APP_NAME").is_some(); // variable posée par Fly.io lui-même
    if let Some(h) = std::env::var("BOT_PROXY_HOPS").ok().and_then(|v| v.parse().ok()) {
        cfg.proxy_hops = h;
    }
    if let Some(mb) = std::env::var("BOT_MAX_MEMORY_MB").ok().and_then(|v| v.parse::<usize>().ok()) {
        cfg.max_total_bytes = mb.clamp(8, 4096) * 1024 * 1024;
    }
    // le port est ouvert tout de suite : l'hébergeur voit le service démarrer pendant que la passerelle Discord se connecte
    let listener = match tokio::net::TcpListener::bind(("0.0.0.0", port)).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("impossible d'ouvrir le port {port} : {e}");
            std::process::exit(1);
        }
    };
    let (discord, identity) = match real::connect(token).await {
        Ok(x) => x,
        Err(e) => {
            eprintln!("connexion à Discord impossible : {e}");
            std::process::exit(1);
        }
    };
    eprintln!("bot connecté à Discord, écoute sur le port {port}");
    let (stop_tx, stop_rx) = watch::channel(false);
    tokio::spawn(async move {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            if let Ok(mut term) = signal(SignalKind::terminate()) {
                tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
            }
        }
        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
        }
        let _ = stop_tx.send(true);
    });
    serve(listener, cfg, discord.clone() as Arc<dyn mc_bot::discord::Discord>, identity, stop_rx).await;
    discord.shutdown().await;
}
