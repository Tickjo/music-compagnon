//! Connexion de l'application au serveur du bot Discord : identification, réception des messages, reconnexion.

use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Error as WsError;

/// Messages texte envoyés d'affilée, puis par seconde : sous la limite du serveur.
const BURST: f64 = 40.0;
const PER_SECOND: f64 = 20.0;

/// Messages courts et bornés : on ne garde jamais plus que ce que l'interface affiche.
fn text(v: &Value, max: usize) -> String {
    mc_bot::proto::clean_text(v.as_str().unwrap_or(""), max)
}

fn person_list(v: &Value, with_allowed: bool) -> Vec<Person> {
    v.as_array()
        .map(|a| {
            a.iter()
                .take(60)
                .filter_map(|p| {
                    let id = p["id"].as_str().filter(|s| api::valid_snowflake(s))?.to_string();
                    Some(Person { id, name: text(&p["name"], 40), allowed: with_allowed && p["allowed"].as_bool().unwrap_or(false) })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn session_from(v: &Value) -> Option<SessionInfo> {
    let guild = v["guild"].as_str().filter(|s| api::valid_snowflake(s))?.to_string();
    Some(SessionInfo {
        guild,
        guild_name: text(&v["guild_name"], 100),
        channel_name: text(&v["channel"]["name"], 100),
        owner: text(&v["owner"]["name"], 40),
        mine: v["mine"].as_bool().unwrap_or(false),
        allowed: person_list(&v["allowed"], true).into_iter().map(|mut p| {
            p.allowed = true;
            p
        }).collect(),
    })
}

fn remote_from(v: &Value) -> RemoteState {
    RemoteState {
        title: text(&v["title"], 120),
        artist: text(&v["artist"], 120),
        number: v["number"].as_u64().unwrap_or(0),
        total: v["total"].as_u64().unwrap_or(0),
        playing: v["playing"].as_bool().unwrap_or(false),
        shuffle: v["shuffle"].as_bool().unwrap_or(false),
        repeat: match v["repeat"].as_str() {
            Some("all") => Repeat::All,
            Some("one") => Repeat::One,
            _ => Repeat::Off,
        },
        volume: v["volume"].as_f64().unwrap_or(0.5).clamp(0.0, 1.0) as f32,
    }
}

/// Traite un message du serveur.
fn on_message(i: &Arc<Inner>, v: &Value) {
    match v["t"].as_str() {
        Some("ready") => {
            let name = text(&v["user"]["name"], 40);
            lock(&i.view).account = AccountStatus::In(name);
            let status = v["features"].as_array().is_some_and(|f| f.iter().any(|x| x == "status"));
            i.server_status.store(status, Ordering::SeqCst);
            lock(&i.pacer).reset();
            // les pistes déjà reçues par le serveur ne sont pas perdues : l'état est republié
            i.publish_state();
            i.notify();
        }
        Some("guilds") => {
            let list = v["guilds"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .take(100)
                        .filter_map(|g| {
                            let id = g["id"].as_str().filter(|s| api::valid_snowflake(s))?.to_string();
                            let channel = g["channel"]["name"].as_str().map(|_| text(&g["channel"]["name"], 100));
                            let session = g["session"].as_object().map(|_| (text(&g["session"]["owner"], 40), g["session"]["mine"].as_bool().unwrap_or(false), g["session"]["allowed"].as_bool().unwrap_or(false)));
                            Some(GuildEntry { id, name: text(&g["name"], 100), channel, session })
                        })
                        .collect()
                })
                .unwrap_or_default();
            {
                let mut view = lock(&i.view);
                view.guilds = list;
                view.refreshing = false;
            }
            i.notify();
        }
        Some("session") => {
            let Some(s) = session_from(v) else { return };
            if lock(&i.view).session.is_none() {
                lock(&i.pacer).reset(); // nouveau salon : rien n'y est encore écrit
            }
            let mine = s.mine;
            // l'hôte a changé : ses playlists et sa file ne sont plus les mêmes
            if lock(&i.view).session.as_ref().is_some_and(|old| old.mine != mine || old.owner != s.owner) {
                i.forget_library();
                let mut view = lock(&i.view);
                view.remote = None;
                view.members.clear();
            }
            let current = v["current"].as_u64().and_then(|c| u32::try_from(c).ok());
            lock(&i.view).session = Some(s);
            i.notify();
            if mine {
                // le volume réglé ici est celui du bot dès la première piste (le serveur, lui, ouvre un salon à 50 %)
                let volume = lock(&i.settings).volume;
                i.send_quiet(json!({"t": "volume", "v": volume}));
                i.send_quiet(json!({"t": "members"}));
                // retour de connexion : si le titre que l'on croyait en lecture a fini pendant la coupure, on passe au suivant
                let (have, stale) = {
                    let e = lock(&i.eng);
                    (e.cur.is_some(), e.cur.as_ref().map(|c| c.id).filter(|id| Some(*id) != current))
                };
                if let Some(id) = stale {
                    i.on_ended(id);
                } else if !have && current.is_some() {
                    i.send_quiet(json!({"t": "stop"})); // le serveur joue encore une piste que cette appli ne suit plus
                } else {
                    i.publish_state();
                }
            }
        }
        Some("members") => {
            lock(&i.view).members = person_list(&v["list"], true);
            i.notify();
        }
        Some("stored") => {
            if let Some(id) = v["id"].as_u64().and_then(|n| u32::try_from(n).ok())
                && let Some(tx) = lock(&i.pending).remove(&id)
            {
                let _ = tx.send(Ok(()));
            }
        }
        Some("ended") => {
            if let Some(id) = v["id"].as_u64().and_then(|n| u32::try_from(n).ok()) {
                i.on_ended(id);
            }
        }
        Some("started") => {
            if let Some(id) = v["id"].as_u64().and_then(|n| u32::try_from(n).ok()) {
                i.on_started(id);
            }
        }
        Some("cmd") => {
            let Some(rid) = v["rid"].as_u64() else { return };
            let (action, arg) = (v["a"].as_str().unwrap_or(""), v["arg"].as_str());
            let reply = i.on_command(action, v["for"].as_str().unwrap_or(""), arg);
            i.send_quiet(reply.message(rid));
        }
        Some("ctl") => {
            let id = v["from"]["id"].as_str().unwrap_or("");
            i.on_remote_ctl(id, &text(&v["from"]["name"], 40), v);
        }
        Some("browse") => {
            let n = |k: &str| v[k].as_u64().and_then(|x| usize::try_from(x).ok()).unwrap_or(0);
            let from = v["from"]["id"].as_str().unwrap_or("");
            match v["kind"].as_str().unwrap_or("") {
                "art" => i.on_art_request(from, v["art"].as_str().unwrap_or("")),
                kind => i.on_browse(from, kind, n("list"), n("offset")),
            }
        }
        Some("library") => i.on_library(v),
        Some("art") => i.on_art(v),
        Some("state") => {
            lock(&i.view).remote = Some(remote_from(v));
            i.notify();
        }
        Some("allowance") => {
            i.send_quiet(json!({"t": "refresh"}));
            let on = v["allowed"].as_bool().unwrap_or(false);
            i.set_message(Some(if on { "L'hôte t'a autorisé à contrôler le bot : rejoins sa session".into() } else { "L'hôte ne t'autorise plus à contrôler le bot".into() }));
        }
        Some("closed") => {
            i.forget_library();
            let mine = lock(&i.view).session.as_ref().is_some_and(|s| s.mine);
            if mine {
                i.reset_engine();
            }
            {
                let mut view = lock(&i.view);
                view.session = None;
                view.members.clear();
                view.remote = None;
            }
            i.set_message(describe_closed(v["reason"].as_str().unwrap_or("")).map(|s| s.to_string()));
            i.send_quiet(json!({"t": "refresh"}));
        }
        Some("error") => {
            let code = v["code"].as_str().unwrap_or("");
            let message = describe_error(code, &text(&v["msg"], 160));
            // un envoi de piste refusé : on prévient la tâche qui attend
            if matches!(code, "too_big" | "too_many" | "bad_upload" | "server_full" | "no_session") {
                let first = lock(&i.pending).keys().min().copied();
                if let Some(tx) = first.and_then(|id| lock(&i.pending).remove(&id)) {
                    let _ = tx.send(Err(message.clone()));
                }
            }
            // une commande arrivée après la fin de la session (envoi en cours, état publié…) n'est pas une erreur à montrer
            // (bad_message : des morceaux d'une piste dont l'annonce a été refusée faute de session arrivent encore au serveur)
            let stale = matches!(code, "no_session" | "no_track" | "bad_upload" | "too_many" | "bad_message") && lock(&i.view).session.is_none();
            if !stale {
                i.set_message(Some(message));
            }
        }
        _ => {}
    }
}

/// Ce qu'une tentative de connexion a donné.
enum Outcome {
    /// Connecté puis coupé (après avoir été en ligne).
    Dropped,
    /// Le serveur est injoignable ou dort.
    Unreachable(bool),
    /// Refus définitif (compte refusé) : inutile de réessayer.
    Refused(String),
    /// Arrêt demandé.
    Stopped,
}

async fn attempt(i: &Arc<Inner>, generation: u64) -> Outcome {
    let (url, cid) = {
        let s = lock(&i.settings);
        (s.url.clone(), s.client_id.clone())
    };
    let token = match oauth::fresh_access(&i.ep, &cid, &i.store).await {
        Ok(t) => t,
        Err(e) => {
            if oauth::load(&i.store).is_none() {
                lock(&i.view).account = AccountStatus::Out;
            }
            return Outcome::Refused(e);
        }
    };
    if i.conn_gen.load(Ordering::SeqCst) != generation {
        return Outcome::Stopped;
    }
    let connected = tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(url.as_str())).await;
    let ws = match connected {
        Ok(Ok((ws, _))) => ws,
        Ok(Err(e)) => {
            // un hébergeur qui s'éveille répond 502/503 ou coupe la connexion : on attend. Une adresse où rien n'écoute échoue tout de suite.
            let waking = match &e {
                WsError::Http(r) => matches!(r.status().as_u16(), 502..=504),
                WsError::Io(io) => !matches!(io.kind(), std::io::ErrorKind::ConnectionRefused),
                WsError::ConnectionClosed | WsError::AlreadyClosed | WsError::Protocol(_) | WsError::Tls(_) => true,
                _ => false,
            };
            return Outcome::Unreachable(waking);
        }
        Err(_) => return Outcome::Unreachable(true),
    };
    let (mut sink, mut stream) = ws.split();
    let (tx, mut rx) = mpsc::channel::<Message>(512);
    let writer = tokio::spawn(async move {
        // le serveur refuse les rafales de messages texte : elles sont étalées ici, rien n'est perdu (un curseur de volume qu'on fait
        // glisser en envoie des dizaines, et un départ du salon ne doit pas être refusé à leur suite)
        let (mut allowance, mut last) = (BURST, Instant::now());
        while let Some(m) = rx.recv().await {
            if matches!(m, Message::Text(_)) {
                allowance = (allowance + last.elapsed().as_secs_f64() * PER_SECOND).min(BURST);
                last = Instant::now();
                if allowance < 1.0 {
                    tokio::time::sleep(Duration::from_secs_f64((1.0 - allowance) / PER_SECOND)).await;
                }
                allowance -= 1.0;
            }
            let close = matches!(m, Message::Close(_));
            if sink.send(m).await.is_err() || close {
                break;
            }
        }
        let _ = sink.close().await;
    });
    let _ = tx.send(Message::text(json!({"t": "hello", "v": 1, "token": token.expose()}).to_string())).await;
    drop(token);
    let mut online = false;
    let mut ping = tokio::time::interval(Duration::from_secs(20));
    ping.tick().await;
    // tant qu'aucune session n'est ouverte, la liste des serveurs se met à jour seule (salon vocal rejoint, bot qu'on vient d'inviter)
    let mut refresh = tokio::time::interval(Duration::from_secs(5));
    let outcome = loop {
        if i.conn_gen.load(Ordering::SeqCst) != generation {
            break Outcome::Stopped;
        }
        tokio::select! {
            frame = tokio::time::timeout(Duration::from_secs(if online { 70 } else { 25 }), stream.next()) => {
                let Ok(Some(Ok(frame))) = frame else { break if online { Outcome::Dropped } else { Outcome::Unreachable(true) } };
                let Message::Text(t) = frame else {
                    if matches!(frame, Message::Close(_)) { break if online { Outcome::Dropped } else { Outcome::Unreachable(false) }; }
                    continue;
                };
                let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                if !online {
                    match v["t"].as_str() {
                        Some("ready") => {
                            online = true;
                            *lock(&i.tx) = Some(tx.clone());
                            lock(&i.view).link = Link::Online;
                            i.notify();
                        }
                        Some("error") => {
                            let code = v["code"].as_str().unwrap_or("");
                            break match code {
                                "unauthorized" => Outcome::Refused("Discord a refusé ton compte : reconnecte-toi (ou vérifie l'identifiant d'application)".into()),
                                "id_unavailable" | "rate_limited" => Outcome::Unreachable(false),
                                other => Outcome::Refused(describe_error(other, "")),
                            };
                        }
                        _ => continue,
                    }
                }
                on_message(i, &v);
            }
            _ = refresh.tick() => {
                if online && lock(&i.view).session.is_none() { let _ = tx.try_send(Message::text(json!({"t": "refresh"}).to_string())); }
            }
            _ = ping.tick() => {
                if online { let _ = tx.try_send(Message::text(json!({"t": "ping"}).to_string())); }
            }
            _ = tokio::time::sleep(Duration::from_millis(500)) => {} // réveil régulier : un arrêt demandé est vu rapidement
        }
    };
    // la connexion se ferme : les envois en cours échouent, le canal est retiré
    if lock(&i.tx).as_ref().is_some_and(|t| t.same_channel(&tx)) {
        *lock(&i.tx) = None;
    }
    let pending: Vec<_> = lock(&i.pending).drain().collect();
    for (_, p) in pending {
        let _ = p.send(Err("connexion au serveur perdue".into()));
    }
    let _ = tx.try_send(Message::Close(None));
    drop(tx);
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
    outcome
}

/// Boucle de connexion : réessaie avec un délai croissant tant que le mode est actif et que le compte est connecté.
pub(super) async fn run(i: Arc<Inner>, generation: u64) {
    let mut delay = Duration::from_secs(1);
    let mut unreachable_since: Option<Instant> = None;
    loop {
        if i.conn_gen.load(Ordering::SeqCst) != generation {
            return;
        }
        match attempt(&i, generation).await {
            Outcome::Stopped => return,
            Outcome::Refused(why) => {
                if i.conn_gen.load(Ordering::SeqCst) == generation {
                    let mut v = lock(&i.view);
                    v.link = Link::Failed(why.clone());
                    if why.contains("reconnecte-toi") || why.contains("à renouveler") {
                        v.account = AccountStatus::Failed(why);
                    }
                    drop(v);
                    i.notify();
                }
                return;
            }
            Outcome::Dropped => {
                delay = Duration::from_secs(1);
                unreachable_since = None;
                lock(&i.view).link = Link::Connecting;
                i.notify();
            }
            Outcome::Unreachable(waking) => {
                let since = *unreachable_since.get_or_insert_with(Instant::now);
                let total = since.elapsed();
                let mut v = lock(&i.view);
                if waking && total < Duration::from_secs(150) {
                    v.link = Link::Waking;
                    delay = delay.max(Duration::from_secs(3)).min(Duration::from_secs(6));
                } else if total >= Duration::from_secs(150) || !waking {
                    v.link = Link::Failed("serveur du bot injoignable : vérifie l'adresse et ta connexion".into());
                }
                drop(v);
                i.notify();
            }
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(15));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bot retiré pendant l'envoi d'une piste : les erreurs que provoquent les morceaux restants arrivent APRÈS la fermeture et ne
    /// doivent pas remplacer l'explication.
    #[tokio::test]
    async fn leftovers_of_an_upload_do_not_hide_why_the_session_ended() {
        let dir = std::env::temp_dir().join(format!("mc-gbconn-{}", crate::config::random_token(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let bot = super::super::GlobalBot::new(tokio::runtime::Handle::current(), dir.clone(), crate::audiolib::Library::load(&dir));
        on_message(&bot.inner, &json!({"t": "closed", "guild": "1", "reason": "kicked"}));
        let why = bot.view().message.expect("explication");
        assert!(why.contains("retiré"), "{why}");
        for code in ["no_session", "bad_message", "bad_message", "bad_upload"] {
            on_message(&bot.inner, &json!({"t": "error", "code": code}));
        }
        assert_eq!(bot.view().message.as_deref(), Some(why.as_str()));
        let _ = std::fs::remove_dir_all(dir);
    }
}
