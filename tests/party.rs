//! « Écouter avec des amis » de bout en bout : deux (ou trois) vraies instances du client contre un vrai relais, avec de faux
//! navigateurs (extension) qui fournissent l'état de lecture et reçoivent les commandes.

use mc_relay::{Config, serve};
use music_compagnon::party::{Party, Status};
use music_compagnon::state::{Flags, Hub, Out, Role};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};

struct Relay {
    url: String,
    _stop: watch::Sender<bool>,
}

async fn relay(cfg: Config) -> Relay {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://127.0.0.1:{}", l.local_addr().unwrap().port());
    let (tx, rx) = watch::channel(false);
    tokio::spawn(serve(l, cfg, rx));
    Relay { url, _stop: tx }
}

fn cfg() -> Config {
    Config { grace: Duration::from_millis(600), ..Config::default() }
}

/// Un ami : son hub, son faux navigateur et son client.
struct Friend {
    hub: Arc<Hub>,
    party: Arc<Party>,
    cmds: mpsc::UnboundedReceiver<Out>,
    _dir: tempdir::Dir,
}

mod tempdir {
    pub struct Dir(pub std::path::PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn friend(url: &str, name: &str, platform: &str, seed: u32) -> Friend {
    let dir = std::env::temp_dir().join(format!("mc-party-it-{}-{seed}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let hub = Arc::new(Hub::new());
    hub.set_flags(Flags::ALL_ON);
    let (tx, cmds) = mpsc::unbounded_channel();
    hub.register(Role::Extension, tx).unwrap();
    let party = Party::new(hub.clone(), tokio::runtime::Handle::current(), dir.clone());
    party.set_relay(url).unwrap();
    if !name.is_empty() {
        party.set_name(name).unwrap();
    }
    party.set_platform(music_compagnon::config::Platform::from_id(platform).unwrap());
    Friend { hub, party, cmds, _dir: tempdir::Dir(dir) }
}

impl Friend {
    /// Un état YouTube (vidéo `id` à la position `pos`) : l'ami doit avoir choisi YouTube.
    fn play_youtube(&self, title: &str, id: &str, playing: bool, pos: f64) {
        self.hub.set_active(&[music_compagnon::config::Platform::Youtube], music_compagnon::config::Platform::Youtube);
        self.hub.from_extension(json!({"type":"state","state":{
            "provider":"youtube","title":title,"artist":"Chaîne","playing":playing,"position":pos,"duration":240.0,"volume":0.5,"canVolume":true,
            "url": format!("https://www.youtube.com/watch?v={id}")}}));
    }
    fn play(&self, title: &str, id: &str, playing: bool, pos: f64) {
        self.hub.from_extension(json!({"type":"state","state":{
            "provider":"deezer","title":title,"artist":"Art","playing":playing,"position":pos,"duration":240.0,"volume":0.5,"canVolume":true,
            "url": format!("https://www.deezer.com/track/{id}")}}));
    }
    /// Commandes reçues par le faux navigateur jusqu'à ce que `pred` en reconnaisse une (les autres, ex. « volume », sont ignorées).
    async fn cmd(&mut self, pred: impl Fn(&Value) -> bool) -> Value {
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                if let Some(Out::Text(t)) = self.cmds.recv().await
                    && let Ok(v) = serde_json::from_str::<Value>(&t)
                    && v["type"] == "cmd"
                    && pred(&v)
                {
                    return v;
                }
            }
        })
        .await
        .expect("commande attendue non reçue")
    }
}

async fn until(what: &str, f: impl Fn() -> bool) {
    until_for(10, what, f).await;
}

async fn until_for(secs: u64, what: &str, f: impl Fn() -> bool) {
    for _ in 0..secs * 20 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("délai dépassé : {what}");
}

#[tokio::test]
async fn host_and_friends_share_a_session_and_follow_in_real_time() {
    let r = relay(cfg()).await;
    let a = friend(&r.url, "Alice", "deezer", 1);
    let mut b = friend(&r.url, "Bob", "deezer", 2);
    let c = friend(&r.url, "Cy", "spotify", 3);

    a.play("Premier titre", "1111", true, 30.0);
    a.party.create();
    until("Alice connectée", || a.party.view().status == Status::Connected).await;
    let va = a.party.view();
    let code = va.code.clone().unwrap();
    assert!(va.is_host() && va.peers.len() == 1 && va.max_members == 8);

    b.party.join(&format!("{}-{}", code[..4].to_lowercase(), &code[4..]));
    c.party.join(&code);
    until("3 participants vus par tous", || [&a, &b, &c].iter().all(|f| f.party.view().peers.len() == 3)).await;
    let vb = b.party.view();
    assert!(!vb.is_host() && vb.status == Status::Connected);
    assert_eq!(vb.peers.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Alice", "Bob", "Cy"]);
    assert!(vb.peers.iter().find(|p| p.name == "Cy").unwrap().platform == "spotify");

    // Bob (Deezer, rien en cours) lance le titre de l'hôte ; il se cale ensuite sur sa position
    let play = b.cmd(|v| v["action"] == "playTrack").await;
    assert_eq!(play["trackId"], "1111");
    b.play("Premier titre", "1111", true, 0.0); // il a démarré au début
    let seek = b.cmd(|v| v["action"] == "seek").await;
    assert!(seek["seconds"].as_f64().unwrap() >= 29.0, "{seek}");

    // Cy est sur Spotify : l'appli ne peut pas lancer le titre, elle le lui indique
    until("Cy voit le titre à lancer", || c.party.view().manual.as_ref().is_some_and(|m| m.label == "Premier titre — Art" && m.url.as_deref().is_some_and(|u| u.starts_with("https://open.spotify.com/search/")))).await;

    // l'hôte met en pause : Bob reçoit l'ordre de pause ; reprise : ordre de lecture
    a.play("Premier titre", "1111", false, 40.0);
    b.cmd(|v| v["action"] == "pause").await;
    b.play("Premier titre", "1111", false, 40.0);
    a.play("Premier titre", "1111", true, 40.0);
    b.cmd(|v| v["action"] == "play").await;

    // présence : tout le monde voit ce que les autres écoutent
    until("présence de l'hôte vue par Bob", || b.party.view().peers.iter().any(|p| p.name == "Alice" && p.now.as_ref().is_some_and(|(t, _)| t.title == "Premier titre"))).await;

    // l'hôte change de titre : Bob le suit
    a.play("Deuxième titre", "2222", true, 0.0);
    assert_eq!(b.cmd(|v| v["action"] == "playTrack" && v["trackId"] == "2222").await["trackId"], "2222");

    // « suivre » désactivé : plus aucune commande envoyée à Bob
    b.party.set_follow(false);
    a.play("Troisième", "3333", true, 0.0);
    until("Alice publie", || b.party.view().remote.as_ref().is_some_and(|r| r.track.title == "Troisième")).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    while let Ok(m) = b.cmds.try_recv() {
        if let Out::Text(t) = m {
            assert!(!t.contains("3333"), "ne doit pas suivre : {t}");
        }
    }

    // départ volontaire de Cy : les autres le voient partir
    c.party.leave();
    until("Cy parti", || a.party.view().peers.len() == 2).await;
    assert_eq!(c.party.view().status, Status::Off);
}

/// Petit proxy TCP que l'on peut couper pour simuler une panne réseau.
struct Proxy {
    url: String,
    cut: watch::Sender<u32>,
}

async fn proxy(to: &str) -> Proxy {
    let target = to.trim_start_matches("ws://").to_string();
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://127.0.0.1:{}", l.local_addr().unwrap().port());
    let (cut, rx) = watch::channel(0u32);
    tokio::spawn(async move {
        let mut seen = rx;
        loop {
            let Ok((mut inbound, _)) = l.accept().await else { return };
            let target = target.clone();
            seen.borrow_and_update(); // les coupures passées ne concernent pas cette nouvelle connexion
            let mut rx = seen.clone();
            tokio::spawn(async move {
                let Ok(mut out) = TcpStream::connect(&target).await else { return };
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut inbound, &mut out) => {}
                    _ = rx.changed() => {}
                }
            });
        }
    });
    Proxy { url, cut }
}

#[tokio::test]
async fn network_outage_reconnects_and_keeps_the_seat_and_the_host_role() {
    let r = relay(Config { grace: Duration::from_secs(5), ..Config::default() }).await;
    let p = proxy(&r.url).await;
    let a = friend(&p.url, "Alice", "deezer", 11);
    let b = friend(&r.url, "Bob", "deezer", 12);
    a.play("T", "1", true, 5.0);
    a.party.create();
    until("Alice connectée", || a.party.view().status == Status::Connected).await;
    let code = a.party.view().code.unwrap();
    b.party.join(&code);
    until("2 participants", || b.party.view().peers.len() == 2).await;
    let you = a.party.view().you;

    p.cut.send_modify(|n| *n += 1); // coupure brutale côté Alice
    until("Alice voit la reconnexion", || matches!(a.party.view().status, Status::Reconnecting(_) | Status::Connected)).await;
    until("Bob voit Alice hors ligne puis revenue", || b.party.view().peers.iter().any(|p| p.name == "Alice" && !p.online)).await;
    until("Alice reconnectée", || a.party.view().status == Status::Connected && b.party.view().peers.iter().all(|p| p.online)).await;
    let va = a.party.view();
    assert_eq!((va.you, va.is_host(), va.peers.len()), (you, true, 2), "même place, toujours hôte, pas de doublon");
    assert_eq!(va.code.as_deref(), Some(code.as_str()));
    assert!(b.party.view().happenings.iter().any(|h| matches!(h, music_compagnon::party::Happening::BackOnline(n) if n == "Alice")));
}

#[tokio::test]
async fn bad_codes_names_and_missing_setup_report_clear_errors() {
    let r = relay(Config { max_members: 2, idle_ttl: Duration::from_millis(700), grace: Duration::from_millis(300), ..Config::default() }).await;
    // pas de pseudonyme : refusé avant tout réseau ; pas d'adresse : idem
    let nameless = friend(&r.url, "", "deezer", 21);
    assert!(nameless.party.needs_name());
    nameless.party.create();
    assert_eq!(nameless.party.view().status, Status::Failed("bad_name".into()));
    let norelay = friend(&r.url, "Zed", "deezer", 22);
    norelay.party.set_relay("").unwrap();
    norelay.party.create();
    assert_eq!(norelay.party.view().status, Status::Failed("no_relay".into()));
    assert!(norelay.party.set_relay("ws://exemple.fr").is_err() && norelay.party.set_name("<b>x</b>").is_err());
    // serveur injoignable
    let down = friend("ws://127.0.0.1:9", "Zed", "deezer", 23);
    down.party.create();
    until("injoignable", || down.party.view().status == Status::Failed("unreachable".into())).await;

    let a = friend(&r.url, "Alice", "deezer", 24);
    a.party.create();
    until("Alice connectée", || a.party.view().status == Status::Connected).await;
    let code = a.party.view().code.unwrap();
    for (bad, want) in [("ZZZZZZZZ", "invalid_code"), ("abc", "invalid_code")] {
        let x = friend(&r.url, "Eve", "deezer", 30);
        x.party.join(bad);
        until(bad, || x.party.view().status == Status::Failed(want.into())).await;
    }
    let dup = friend(&r.url, "alice", "deezer", 31);
    dup.party.join(&code);
    until("pseudo pris", || dup.party.view().status == Status::Failed("name_taken".into())).await;
    let b = friend(&r.url, "Bob", "deezer", 32);
    b.party.join(&code);
    until("Bob dedans", || b.party.view().status == Status::Connected).await;
    let full = friend(&r.url, "Cy", "deezer", 33);
    full.party.join(&code);
    until("pleine", || full.party.view().status == Status::Failed("full".into())).await;
    // la session expire après inactivité : les connectés sont prévenus, le code est ensuite « expiré »
    until("expiration signalée", || a.party.view().status == Status::Failed("expired".into())).await;
    let late = friend(&r.url, "Dan", "deezer", 34);
    late.party.join(&code);
    until("code expiré", || late.party.view().status == Status::Failed("expired".into())).await;
}

#[tokio::test]
async fn same_identity_on_a_second_instance_replaces_the_first_and_the_host_can_kick() {
    let r = relay(cfg()).await;
    let a = friend(&r.url, "Alice", "deezer", 41);
    let b = friend(&r.url, "Bob", "deezer", 42);
    a.party.create();
    until("Alice", || a.party.view().status == Status::Connected).await;
    let code = a.party.view().code.unwrap();
    b.party.join(&code);
    until("Bob", || b.party.view().status == Status::Connected && a.party.view().peers.len() == 2).await;
    // « second appareil » de Bob : même jeton (même dossier de configuration) → remplace la première connexion
    let b2 = Party::new(b.hub.clone(), tokio::runtime::Handle::current(), b._dir.0.clone());
    b2.join(&code);
    until("Bob 2 connecté", || b2.view().status == Status::Connected).await;
    until("Bob 1 remplacé", || b.party.view().status == Status::Failed("replaced".into())).await;
    assert_eq!(a.party.view().peers.len(), 2, "un seul Bob");
    // l'hôte exclut Bob
    let bob_id = a.party.view().peers.iter().find(|p| p.name == "Bob").unwrap().id;
    a.party.kick(bob_id);
    until("Bob exclu", || b2.view().status == Status::Failed("kicked".into())).await;
    until("Alice seule", || a.party.view().peers.len() == 1).await;
    // quitter prévient le relais ; la dernière personne partie ferme la session
    a.party.leave();
    let again = friend(&r.url, "Eve", "deezer", 43);
    again.party.join(&code);
    until("session disparue", || again.party.view().status == Status::Failed("invalid_code".into())).await;
}

/// Un hébergeur gratuit endormi répond « 503 » pendant qu'il se réveille : le client patiente au lieu d'abandonner.
#[tokio::test]
async fn a_sleeping_free_host_is_waited_for_instead_of_failing() {
    use tokio::io::AsyncWriteExt;
    let r = relay(cfg()).await;
    let target = r.url.trim_start_matches("ws://").to_string();
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://127.0.0.1:{}", l.local_addr().unwrap().port());
    tokio::spawn(async move {
        let mut n = 0;
        loop {
            let Ok((mut inbound, _)) = l.accept().await else { return };
            n += 1;
            if n <= 2 {
                let _ = inbound.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                continue;
            }
            let target = target.clone();
            tokio::spawn(async move {
                if let Ok(mut out) = TcpStream::connect(&target).await {
                    let _ = tokio::io::copy_bidirectional(&mut inbound, &mut out).await;
                }
            });
        }
    });
    let a = friend(&url, "Alice", "deezer", 51);
    a.party.create();
    until_for(40, "Alice connectée après le réveil", || a.party.view().status == Status::Connected).await;
    assert!(a.party.view().code.is_some());

    // Une adresse où personne n'écoute n'est pas un serveur qui dort : l'erreur est immédiate.
    let dead = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_url = format!("ws://127.0.0.1:{}", dead.local_addr().unwrap().port());
    drop(dead);
    let b = friend(&dead_url, "Bob", "deezer", 52);
    b.party.create();
    until("Bob voit l'erreur tout de suite", || matches!(b.party.view().status, Status::Failed(ref c) if c == "unreachable")).await;
}

/// YouTube ↔ YouTube : la vidéo de l'hôte est ouverte chez l'ami à la bonne seconde, puis il se cale. Un ami Spotify (sans compte
/// relié) reçoit seulement l'indication à lancer à la main, avec un lien de recherche.
#[tokio::test]
async fn youtube_friends_open_the_hosts_video_and_other_platforms_get_a_hint() {
    let r = relay(cfg()).await;
    let a = friend(&r.url, "Alice", "youtube", 61);
    let mut b = friend(&r.url, "Bob", "youtube", 62);
    let c = friend(&r.url, "Cy", "spotify", 63);
    a.play_youtube("Never Gonna", "dQw4w9WgXcQ", true, 30.0);
    b.hub.set_active(&[music_compagnon::config::Platform::Youtube], music_compagnon::config::Platform::Youtube);
    a.party.create();
    until("Alice connectée", || a.party.view().status == Status::Connected).await;
    let code = a.party.view().code.unwrap();
    b.party.join(&code);
    c.party.join(&code);
    until("3 participants", || [&a, &b, &c].iter().all(|f| f.party.view().peers.len() == 3)).await;

    let open = b.cmd(|v| v["action"] == "openTrack").await;
    assert_eq!((open["provider"].as_str(), open["trackId"].as_str()), (Some("youtube"), Some("dQw4w9WgXcQ")));
    assert!(open["seconds"].as_f64().unwrap() >= 29.0, "{open}");
    until("Cy voit la vidéo à lancer", || {
        c.party.view().manual.as_ref().is_some_and(|m| m.label == "Never Gonna — Chaîne" && m.url.as_deref().is_some_and(|u| u.starts_with("https://open.spotify.com/search/Never%20Gonna")))
    })
    .await;
    b.play_youtube("Never Gonna", "dQw4w9WgXcQ", true, 31.0);
    a.play_youtube("Never Gonna", "dQw4w9WgXcQ", false, 40.0);
    b.cmd(|v| v["action"] == "pause").await;
}

#[tokio::test]
async fn in_all_mode_a_friends_pause_reaches_everyone_without_echo_and_host_only_mode_blocks_it() {
    use music_compagnon::party::Mode;
    let r = relay(cfg()).await;
    let mut a = friend(&r.url, "Alice", "deezer", 71);
    let mut b = friend(&r.url, "Bob", "deezer", 72);
    a.play("Premier", "1111", true, 30.0);
    a.party.create_with(Mode::All);
    until("Alice connectée", || a.party.view().status == Status::Connected).await;
    assert_eq!(a.party.view().mode, Mode::All);
    b.party.join(&a.party.view().code.unwrap());
    until("2 participants", || a.party.view().peers.len() == 2 && b.party.view().status == Status::Connected).await;
    assert_eq!(b.party.view().mode, Mode::All, "l'ami connaît le mode dès son arrivée");

    // Bob se cale sur le titre de l'hôte
    b.cmd(|v| v["action"] == "playTrack").await;
    b.play("Premier", "1111", true, 0.0);
    b.cmd(|v| v["action"] == "seek").await;
    b.play("Premier", "1111", true, 31.0);
    // on laisse passer le délai pendant lequel ses propres changements (dus aux commandes reçues) ne sont pas republiés
    tokio::time::sleep(Duration::from_millis(4600)).await;
    while a.cmds.try_recv().is_ok() {}
    while b.cmds.try_recv().is_ok() {}

    // Bob (qui n'est PAS l'hôte) met en pause : Alice reçoit l'ordre
    b.play("Premier", "1111", false, 40.0);
    a.cmd(|v| v["action"] == "pause").await;
    a.play("Premier", "1111", false, 40.0); // Alice s'exécute
    // pas d'écho : Bob ne reçoit pas de nouvel ordre à cause de son propre geste
    tokio::time::sleep(Duration::from_millis(2500)).await;
    while let Ok(m) = b.cmds.try_recv() {
        if let Out::Text(t) = m {
            assert!(!t.contains("\"action\":\"play\"") && !t.contains("\"action\":\"pause\""), "écho : {t}");
        }
    }

    // l'hôte repasse en « hôte seul » : un geste de Bob ne touche plus Alice
    a.party.set_mode(Mode::Host);
    until("Bob voit le mode hôte seul", || b.party.view().mode == Mode::Host).await;
    while a.cmds.try_recv().is_ok() {}
    b.play("Premier", "1111", true, 41.0);
    tokio::time::sleep(Duration::from_millis(2500)).await;
    while let Ok(m) = a.cmds.try_recv() {
        if let Out::Text(t) = m {
            assert!(!t.contains("\"cmd\""), "l'hôte ne doit rien recevoir d'un ami en mode hôte seul : {t}");
        }
    }
}

#[tokio::test]
async fn changing_platform_in_a_session_keeps_the_seat_and_tells_the_others() {
    let r = relay(cfg()).await;
    let a = friend(&r.url, "Alice", "deezer", 81);
    let b = friend(&r.url, "Bob", "deezer", 82);
    a.party.create();
    until("Alice connectée", || a.party.view().status == Status::Connected).await;
    b.party.join(&a.party.view().code.unwrap());
    until("2 participants", || a.party.view().peers.len() == 2).await;
    let id = b.party.view().you;

    b.party.set_platform(music_compagnon::config::Platform::Spotify);
    until("Alice voit Bob sur Spotify", || a.party.view().peers.iter().any(|p| p.name == "Bob" && p.platform == "spotify")).await;
    let vb = b.party.view();
    assert!(vb.status == Status::Connected && vb.you == id && vb.identity.platform == "spotify", "même place, même session");
    assert_eq!(a.party.view().peers.len(), 2);
}

#[tokio::test]
async fn the_host_can_hand_over_and_the_new_host_drives_the_session() {
    let r = relay(cfg()).await;
    let mut a = friend(&r.url, "Alice", "deezer", 91);
    let b = friend(&r.url, "Bob", "deezer", 92);
    a.play("Titre A", "1111", true, 10.0);
    a.party.create();
    until("Alice connectée", || a.party.view().status == Status::Connected).await;
    b.party.join(&a.party.view().code.unwrap());
    until("2 participants", || a.party.view().peers.len() == 2).await;
    let bob = b.party.view().you;
    assert!(a.party.view().is_host() && !b.party.view().is_host());

    a.party.transfer_host(bob);
    until("Bob est hôte pour tout le monde", || b.party.view().is_host() && !a.party.view().is_host() && a.party.view().host == bob).await;

    // le nouvel hôte pilote : sa lecture devient celle de la session, Alice la suit
    b.play("Titre B", "2222", true, 0.0);
    a.cmd(|v| v["action"] == "playTrack" && v["trackId"] == "2222").await;
}

#[tokio::test]
async fn a_youtube_ad_never_resets_the_session_or_reopens_the_video() {
    let r = relay(cfg()).await;
    let a = friend(&r.url, "Alice", "youtube", 95);
    let mut b = friend(&r.url, "Bob", "youtube", 96);
    a.play_youtube("Clip", "dQw4w9WgXcQ", true, 100.0);
    b.play_youtube("Clip", "dQw4w9WgXcQ", true, 100.0);
    a.party.create();
    until("Alice connectée", || a.party.view().status == Status::Connected).await;
    b.party.join(&a.party.view().code.unwrap());
    until("2 participants", || b.party.view().remote.is_some()).await;
    while b.cmds.try_recv().is_ok() {}

    // l'hôte voit une publicité : position et durée à zéro, titre conservé
    a.hub.from_extension(json!({"type":"state","state":{
        "provider":"youtube","title":"Clip","artist":"Chaîne","playing":true,"position":0.0,"duration":0.0,"ad":true,
        "url":"https://www.youtube.com/watch?v=dQw4w9WgXcQ"}}));
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let pos = b.party.view().remote.unwrap().pos;
    assert!(pos >= 90.0, "la publicité de l'hôte ne doit pas ramener les amis à 0 (position reçue : {pos})");
    while let Ok(m) = b.cmds.try_recv() {
        if let Out::Text(t) = m {
            assert!(!t.contains("\"seek\"") && !t.contains("openTrack"), "rien à faire pendant la pub : {t}");
        }
    }
}
