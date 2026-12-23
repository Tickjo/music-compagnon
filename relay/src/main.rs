//! Lance le relais : `mc-relay` (variables : PORT, RELAY_TRUST_PROXY=1 + RELAY_PROXY_HOPS derrière un proxy, RELAY_MAX_SESSIONS).

use tokio::{net::TcpListener, sync::watch};

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8787);
    let mut cfg = mc_relay::Config { trust_proxy: std::env::var("RELAY_TRUST_PROXY").is_ok_and(|v| v == "1"), proxy_hops: std::env::var("RELAY_PROXY_HOPS").ok().and_then(|v| v.parse().ok()).unwrap_or(1), ..Default::default() };
    cfg.fly = std::env::var_os("FLY_APP_NAME").is_some(); // variable posée par Fly.io lui-même
    if let Some(n) = std::env::var("RELAY_MAX_SESSIONS").ok().and_then(|v| v.parse().ok()) {
        cfg.max_sessions = n;
    }
    let listener = match TcpListener::bind(("0.0.0.0", port)).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("mc-relay : impossible d'écouter sur le port {port} : {e}");
            std::process::exit(1);
        }
    };
    eprintln!("mc-relay : écoute sur le port {port} (proxy de confiance : {})", cfg.trust_proxy);
    let (stop_tx, stop_rx) = watch::channel(false);
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        let _ = stop_tx.send(true);
    });
    mc_relay::serve(listener, cfg, stop_rx).await;
}
