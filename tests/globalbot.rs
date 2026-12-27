//! Bot global de bout en bout : de vraies instances du client contre le vrai serveur `mc-bot`, avec une fausse implémentation de
//! Discord (salons vocaux, lecture) et de vrais fichiers audio encodés en Ogg/Opus.

use mc_bot::fake::{FakeDiscord, FakeIdentity};
use mc_bot::{Config, serve};
use music_compagnon::audiolib::Library;
use music_compagnon::globalbot::{GlobalBot, Link};
use music_compagnon::spotify_api::Tokens;
use music_compagnon::voice::queue::Repeat;
use music_compagnon::voice::secrets::SecretStore;
use music_compagnon::voice::{AccountStatus, PlayState, oauth};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::watch;

// de vrais identifiants Discord ont 17 à 19 chiffres : le client refuse les autres
const GUILD: u64 = 810_000_000_000_000_010;
const CHAN: u64 = 810_000_000_000_000_100;
const HOST: u64 = 910_000_000_000_000_001;
const FRIEND: u64 = 910_000_000_000_000_002;
const STRANGER: u64 = 910_000_000_000_000_003;

struct Rig {
    url: String,
    discord: Arc<FakeDiscord>,
    ident: Arc<FakeIdentity>,
    _stop: watch::Sender<bool>,
}

async fn rig(f: impl FnOnce(&mut Config)) -> Rig {
    let discord = Arc::new(FakeDiscord::default());
    discord.add_guild(GUILD, "Serveur test");
    discord.add_channel(CHAN, "Général");
    let ident = Arc::new(FakeIdentity::default());
    let mut cfg = Config { reap_every: Duration::from_millis(100), ctl_interval: Duration::from_millis(50), ..Config::default() };
    f(&mut cfg);
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://127.0.0.1:{}", l.local_addr().unwrap().port());
    let (stop, rx) = watch::channel(false);
    tokio::spawn(serve(l, cfg, discord.clone(), ident.clone(), rx));
    Rig { url, discord, ident, _stop: stop }
}

/// Les tests tournent en parallèle dans le même processus : chaque dossier doit être unique (sinon l'un efface les jetons d'un autre).
fn unique() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mc-gb-{}-{}-{name}", std::process::id(), unique()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// WAV mono 8 kHz de `secs` secondes (une note, pour avoir un vrai signal à encoder).
fn write_wav(path: &Path, secs: u32) {
    let rate = 8000u32;
    let mut data = Vec::new();
    for i in 0..rate * secs {
        let v = ((i as f32 / rate as f32 * 440.0 * std::f32::consts::TAU).sin() * 9000.0) as i16;
        data.extend_from_slice(&v.to_le_bytes());
    }
    let mut f = Vec::new();
    f.extend_from_slice(b"RIFF");
    f.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    f.extend_from_slice(b"WAVEfmt ");
    for b in [16u32.to_le_bytes().as_slice(), &1u16.to_le_bytes(), &1u16.to_le_bytes(), &rate.to_le_bytes(), &(rate * 2).to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes()] {
        f.extend_from_slice(b);
    }
    f.extend_from_slice(b"data");
    f.extend_from_slice(&(data.len() as u32).to_le_bytes());
    f.extend_from_slice(&data);
    std::fs::write(path, f).unwrap();
}

/// Un utilisateur : son appli (déjà connectée à Discord), sa bibliothèque et son salon vocal.
struct User {
    bot: GlobalBot,
    lib: Arc<Library>,
    /// Dossier de données de cet utilisateur.
    dir: PathBuf,
}

fn user(rig: &Rig, name: &str, id: u64, in_voice: bool) -> User {
    let token = format!("token-{name}-{id}");
    rig.ident.add(&token, id, name, &[GUILD]);
    if in_voice {
        rig.discord.set_voice(GUILD, id, name, Some(CHAN));
    }
    let dir = tmp(name);
    let store_dir = dir.join("global");
    std::fs::create_dir_all(&store_dir).unwrap();
    oauth::save(&SecretStore::new(&store_dir), &Tokens { access: token, refresh: "refresh".into(), expires_at: u64::MAX / 2 }).unwrap();
    let music = dir.join("musique");
    std::fs::create_dir_all(&music).unwrap();
    let lib = Library::load(&dir);
    let bot = GlobalBot::new(tokio::runtime::Handle::current(), dir.clone(), lib.clone());
    bot.set_server(&rig.url, "1583210249689501901").unwrap();
    User { bot, lib, dir }
}

impl User {
    fn add_album(&self, titles: &[&str], secs: u32) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mc-gb-album-{}-{}-{}", std::process::id(), unique(), titles.join("")));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for t in titles {
            write_wav(&dir.join(format!("{t}.wav")), secs);
        }
        self.lib.add_path(dir.to_str().unwrap()).unwrap();
        dir
    }

    async fn online(&self) {
        self.bot.start();
        let what = format!("connexion au serveur (état : {:?})", self.bot.view().link);
        wait(&what, || self.bot.view().link == Link::Online).await;
    }
}

/// Met une pochette (image ID3 « APIC ») devant le fichier, comme dans un fichier de musique ordinaire.
fn add_picture(path: &std::path::Path) {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(64, 64, image::Rgb([200, 30, 90])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let body = [b"\0image/png\0\x03\0".as_slice(), png.get_ref()].concat();
    let frame = [b"APIC".as_slice(), &(body.len() as u32).to_be_bytes(), &[0, 0], &body].concat();
    let n = frame.len();
    let size = [(n >> 21) as u8 & 0x7f, (n >> 14) as u8 & 0x7f, (n >> 7) as u8 & 0x7f, n as u8 & 0x7f];
    let audio = std::fs::read(path).unwrap();
    std::fs::write(path, [b"ID3\x03\0\0".as_slice(), &size, &frame, &audio].concat()).unwrap();
}

async fn wait(what: &str, mut cond: impl FnMut() -> bool) {
    for _ in 0..1200 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("délai dépassé : {what}");
}

#[tokio::test]
async fn the_host_plays_a_playlist_track_after_track() {
    let r = rig(|_| {}).await;
    let host = user(&r, "Tickjo", HOST, true);
    host.add_album(&["a", "b", "c"], 3);
    host.online().await;
    assert_eq!(host.bot.view().account, AccountStatus::In("Tickjo".into()));
    let g = host.bot.view().guilds;
    assert_eq!((g[0].name.as_str(), g[0].channel.as_deref()), ("Serveur test", Some("Général")));
    // jouer sans session : refusé avec une explication
    host.bot.play_playlist(0, 0);
    assert!(host.bot.view().message.unwrap().contains("Lance d'abord le bot"));
    host.bot.start_session(&GUILD.to_string());
    wait("session ouverte", || host.bot.view().session.is_some_and(|s| s.mine)).await;
    assert_eq!(r.discord.joined(GUILD), Some(CHAN));
    assert!(r.discord.said()[0].1.contains("invité par **Tickjo**") || r.discord.said()[0].1.contains("invited by **Tickjo**"));

    host.bot.play_playlist(0, 0);
    wait("première piste jouée", || r.discord.playing(GUILD).is_some()).await;
    let (data, _, paused) = r.discord.playing(GUILD).unwrap();
    assert!(data.starts_with(b"OggS") && !paused);
    let v = host.bot.view();
    assert_eq!((v.now.state, v.now.title.as_str(), v.now.number, v.now.total), (PlayState::Playing, "a", 1, 3));
    assert!(v.now.duration.is_some_and(|d| (d - 3.0).abs() < 0.2));
    // pause, reprise, volume : transmis au serveur
    host.bot.pause();
    wait("pause", || r.discord.playing(GUILD).is_some_and(|p| p.2)).await;
    assert_eq!(host.bot.view().now.state, PlayState::Paused);
    host.bot.resume();
    wait("reprise", || r.discord.playing(GUILD).is_some_and(|p| !p.2)).await;
    host.bot.set_volume(0.25);
    wait("volume", || r.discord.volume(GUILD) == Some(0.25)).await;
    // fin du titre : le suivant (déjà préparé) démarre tout seul
    r.discord.finish_track(GUILD);
    wait("titre suivant", || host.bot.view().now.title == "b" && r.discord.playing(GUILD).is_some()).await;
    // « suivant » / « précédent » à la main
    host.bot.next();
    wait("suivant", || host.bot.view().now.title == "c").await;
    host.bot.previous();
    wait("précédent", || host.bot.view().now.title == "b").await;
    // répétition du titre : à la fin, le même titre repart sans nouvel envoi
    host.bot.cycle_repeat();
    host.bot.cycle_repeat();
    assert_eq!(host.bot.view().repeat, Repeat::One);
    wait("lecture en cours", || r.discord.playing(GUILD).is_some()).await;
    r.discord.finish_track(GUILD);
    wait("même titre rejoué", || r.discord.playing(GUILD).is_some()).await;
    assert_eq!(host.bot.view().now.title, "b");
    // fin de la file : tout s'arrête proprement
    host.bot.cycle_repeat();
    assert_eq!(host.bot.view().repeat, Repeat::Off);
    host.bot.next(); // « c », dernier titre
    wait("dernier titre", || host.bot.view().now.title == "c").await;
    wait("piste en lecture", || r.discord.playing(GUILD).is_some()).await;
    r.discord.finish_track(GUILD);
    wait("file terminée", || host.bot.view().now.state == PlayState::Stopped).await;
    // quitter le salon
    host.bot.leave();
    wait("bot parti", || r.discord.joined(GUILD).is_none() && host.bot.view().session.is_none()).await;
}

#[tokio::test]
async fn an_authorized_friend_sees_and_controls_the_playback() {
    let r = rig(|_| {}).await;
    let host = user(&r, "Tickjo", HOST, true);
    let friend = user(&r, "Ami", FRIEND, true);
    let stranger = user(&r, "Intrus", STRANGER, true);
    host.add_album(&["x", "y", "z"], 3);
    for u in [&host, &friend, &stranger] {
        u.online().await;
    }
    host.bot.start_session(&GUILD.to_string());
    wait("session", || host.bot.view().session.is_some()).await;
    host.bot.play_playlist(0, 0);
    wait("lecture", || r.discord.playing(GUILD).is_some()).await;
    // l'hôte voit qui est dans le salon et autorise l'ami
    wait("liste du salon", || host.bot.view().members.len() == 2).await;
    host.bot.allow(&FRIEND.to_string());
    wait("ami autorisé", || host.bot.view().session.is_some_and(|s| s.allowed.len() == 1)).await;
    // l'ami rejoint la session : il voit ce qui joue
    wait("invitation reçue", || friend.bot.view().message.is_some_and(|m| m.contains("autorisé"))).await;
    wait("session visible", || friend.bot.view().guilds.first().is_some_and(|g| g.session.as_ref().is_some_and(|s| s.2))).await;
    friend.bot.join_session(&GUILD.to_string());
    wait("état de l'hôte", || friend.bot.view().remote.is_some_and(|r| r.title == "x" && r.playing)).await;
    // l'ami met en pause, puis passe au titre suivant : l'hôte exécute
    friend.bot.remote("pause", None);
    wait("pause de l'ami", || r.discord.playing(GUILD).is_some_and(|p| p.2)).await;
    assert!(host.bot.view().message.unwrap().contains("Ami a mis en pause"));
    wait("état mis à jour", || friend.bot.view().remote.is_some_and(|r| !r.playing)).await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    friend.bot.remote("next", None);
    wait("titre suivant", || host.bot.view().now.title == "y").await;
    wait("l'ami voit le nouveau titre", || friend.bot.view().remote.is_some_and(|r| r.title == "y")).await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    friend.bot.remote("volume", Some(0.9));
    wait("volume de l'ami", || r.discord.volume(GUILD).is_some_and(|v| (v - 0.9).abs() < 1e-6)).await;
    // un inconnu n'a aucun pouvoir
    stranger.bot.join_session(&GUILD.to_string());
    wait("refus", || stranger.bot.view().message.is_some_and(|m| m.contains("pas autorisé"))).await;
    stranger.bot.remote("stop", None);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(host.bot.view().now.title, "y");
    // retiré par l'hôte : plus de contrôle
    host.bot.deny(&FRIEND.to_string());
    wait("autorisation retirée", || friend.bot.view().session.is_none()).await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    friend.bot.remote("stop", None);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(host.bot.view().now.title, "y");
}

#[tokio::test]
async fn an_authorized_friend_browses_the_hosts_playlists_and_queue() {
    use music_compagnon::globalbot::Browse;
    let r = rig(|_| {}).await;
    let host = user(&r, "Tickjo", HOST, true);
    let friend = user(&r, "Ami", FRIEND, true);
    let album = host.add_album(&["a", "b", "c"], 3);
    add_picture(&album.join("b.wav"));
    // les pochettes de l'hôte sont préparées sur son disque dès l'ajout du dossier
    let covers = music_compagnon::coverstore::CoverStore::new(&album.join("donnees"));
    covers.watch(&tokio::runtime::Handle::current(), host.lib.clone(), std::sync::Arc::new(|_, _| Box::pin(async { None })));
    wait("pochette préparée", || covers.url(&album.join("b.wav")).is_some()).await;
    host.online().await;
    friend.online().await;
    host.bot.start_session(&GUILD.to_string());
    wait("session ouverte", || host.bot.view().session.is_some_and(|s| s.mine)).await;
    host.bot.allow(&FRIEND.to_string());
    wait("autorisation", || friend.bot.view().guilds.first().is_some_and(|g| g.session.as_ref().is_some_and(|s| s.2))).await;
    friend.bot.join_session(&GUILD.to_string());
    wait("session suivie", || friend.bot.view().session.is_some()).await;

    wait("playlists de l'hôte", || friend.bot.browse(Browse::Lists, 0).is_some_and(|p| p.total == 1 && p.items[0].sub == "3")).await;
    wait("titres", || friend.bot.browse(Browse::Tracks(0), 0).is_some_and(|p| p.items.iter().map(|x| x.name.as_str()).eq(["a", "b", "c"]))).await;
    // lancer une playlist alors que rien ne joue, à partir du deuxième titre
    friend.bot.remote_play(0, 1, false);
    wait("lecture lancée par l'ami", || host.bot.view().now.title == "b").await;
    wait("file vue par l'ami", || friend.bot.browse(Browse::Queue, 0).is_some_and(|p| p.items.iter().map(|x| x.name.as_str()).eq(["b", "c"]))).await;
    assert_eq!(host.bot.queue().len(), 2);
    // l'ami reçoit la vignette du titre qui en a une, et seulement celle-là
    let rows = friend.bot.browse(Browse::Queue, 0).unwrap().items;
    assert!(!rows[0].cover.is_empty() && rows[1].cover.is_empty(), "{rows:?}");
    let mut url = None;
    wait("pochette chez l'ami", || {
        url = friend.bot.friend_cover(&rows[0].cover);
        url.is_some()
    })
    .await;
    let cover = music_compagnon::cover::fetch(&url.unwrap()).await.unwrap();
    assert!(cover.rgba[0] > 150 && cover.rgba[1] < 90, "la pochette rose de l'hôte : {:?}", &cover.rgba[..4]);
    tokio::time::sleep(Duration::from_millis(100)).await;
    friend.bot.remote_jump(1);
    wait("saut dans la file", || host.bot.view().now.title == "c").await;
}

#[tokio::test]
async fn the_host_role_can_be_handed_over() {
    let r = rig(|_| {}).await;
    let host = user(&r, "Tickjo", HOST, true);
    let friend = user(&r, "Ami", FRIEND, true);
    host.add_album(&["a", "b"], 3);
    friend.add_album(&["z"], 3);
    host.online().await;
    host.bot.start_session(&GUILD.to_string());
    wait("session", || host.bot.view().session.is_some()).await;
    host.bot.play_playlist(0, 0);
    wait("lecture", || r.discord.playing(GUILD).is_some()).await;
    // à quelqu'un qui n'a pas l'application ouverte : rien ne change
    r.discord.set_voice(GUILD, 910_000_000_000_000_009, "SansAppli", Some(CHAN));
    host.bot.transfer_host("910000000000000009");
    wait("refus", || host.bot.view().message.is_some_and(|m| m.contains("ouvrir Music Compagnon"))).await;
    assert!(host.bot.view().session.is_some_and(|s| s.mine));
    friend.online().await;
    host.bot.transfer_host(&FRIEND.to_string());
    wait("nouvel hôte", || friend.bot.view().session.is_some_and(|s| s.mine && s.allowed.iter().any(|p| p.id == HOST.to_string()))).await;
    wait("ancien hôte devenu ami", || host.bot.view().session.is_some_and(|s| !s.mine && s.owner == "Ami")).await;
    assert_eq!(host.bot.view().now.state, PlayState::Stopped);
    wait("musique de l'ancien hôte arrêtée", || r.discord.playing(GUILD).is_none()).await;
    assert_eq!(r.discord.joined(GUILD), Some(CHAN), "le bot reste dans le salon");
    friend.bot.play_playlist(0, 0);
    wait("fichiers du nouvel hôte", || friend.bot.view().now.title == "z" && r.discord.playing(GUILD).is_some()).await;
    // l'ancien hôte commande toujours
    wait("file vue par l'ancien hôte", || host.bot.browse(music_compagnon::globalbot::Browse::Queue, 0).is_some_and(|p| p.items.first().is_some_and(|x| x.name == "z"))).await;
}

#[tokio::test]
async fn the_host_keeps_the_session_through_a_reconnection() {
    let r = rig(|c| c.owner_grace = Duration::from_secs(5)).await;
    let host = user(&r, "Tickjo", HOST, true);
    host.online().await;
    host.bot.start_session(&GUILD.to_string());
    wait("session", || host.bot.view().session.is_some()).await;
    // coupure puis retour dans le délai de grâce : la session est retrouvée, le bot n'a pas bougé
    host.bot.set_server(&format!("{}/retour", r.url), "1583210249689501901").unwrap(); // nouvelle adresse : reconnexion
    assert_ne!(host.bot.view().link, Link::Online);
    assert_eq!(r.discord.joined(GUILD), Some(CHAN));
    wait("session retrouvée", || host.bot.view().session.is_some_and(|s| s.mine)).await;
    assert_eq!(r.discord.joined(GUILD), Some(CHAN));
}

#[tokio::test]
async fn joining_a_voice_channel_shows_up_without_clicking_refresh() {
    let r = rig(|_| {}).await;
    let u = user(&r, "Tickjo", HOST, false);
    u.online().await;
    r.discord.set_voice(GUILD, HOST, "Tickjo", Some(CHAN));
    wait("salon affiché", || u.bot.view().guilds.iter().any(|g| g.channel.is_some())).await;
}

#[tokio::test]
async fn being_kicked_stops_everything_and_says_why() {
    let r = rig(|_| {}).await;
    let host = user(&r, "Tickjo", HOST, true);
    host.add_album(&["a", "b"], 3);
    host.online().await;
    host.bot.start_session(&GUILD.to_string());
    wait("session", || host.bot.view().session.is_some()).await;
    host.bot.play_playlist(0, 0);
    wait("lecture", || r.discord.playing(GUILD).is_some()).await;
    r.discord.kick(GUILD);
    wait("session fermée", || host.bot.view().session.is_none()).await;
    wait("message", || host.bot.view().message.is_some_and(|m| m.contains("retiré"))).await;
    assert_eq!(host.bot.view().now.state, PlayState::Stopped);
}

#[tokio::test]
async fn a_refused_account_and_a_dead_server_are_reported_without_looping() {
    let r = rig(|_| {}).await;
    // compte inconnu de Discord
    let u = user(&r, "Fantome", 910_000_000_000_000_007, false);
        let bad = tmp("bad-account");
    let sd = bad.join("global");
    std::fs::create_dir_all(&sd).unwrap();
    oauth::save(&SecretStore::new(&sd), &Tokens { access: "token-refuse-00000000000".into(), refresh: "r".into(), expires_at: u64::MAX / 2 }).unwrap();
    let lib = Library::load(&bad);
    let b = GlobalBot::new(tokio::runtime::Handle::current(), bad, lib);
    b.set_server(&r.url, "1583210249689501901").unwrap();
    b.start();
    wait("refus", || matches!(b.view().link, Link::Failed(_))).await;
    assert!(matches!(b.view().account, AccountStatus::Failed(m) if m.contains("reconnecte-toi")));
    // adresse où rien n'écoute
    u.bot.set_server("ws://127.0.0.1:1", "1583210249689501901").unwrap();
    u.bot.start();
    wait("serveur injoignable", || matches!(u.bot.view().link, Link::Failed(_))).await;
    // adresses refusées d'emblée
    assert!(u.bot.set_server("http://exemple.fr", "1583210249689501901").is_err());
    assert!(u.bot.set_server("ws://exemple.fr", "1583210249689501901").is_err(), "pas de jeton en clair sur Internet");
    assert!(u.bot.set_server("wss://exemple.fr", "pas-un-id").is_err());
    assert!(u.bot.set_server("wss://exemple.fr", "1583210249689501901").is_ok());
}

#[tokio::test]
async fn the_volume_chosen_beforehand_applies_to_the_first_track() {
    let r = rig(|_| {}).await;
    let host = user(&r, "Tickjo", HOST, true);
    host.add_album(&["a"], 3);
    host.online().await;
    host.bot.set_volume(0.15); // réglé alors que le bot n'est dans aucun salon
    host.bot.start_session(&GUILD.to_string());
    wait("session", || host.bot.view().session.is_some()).await;
    host.bot.play_playlist(0, 0);
    wait("lecture", || r.discord.playing(GUILD).is_some()).await;
    assert!((r.discord.playing(GUILD).unwrap().1 - 0.15).abs() < 1e-6, "volume de départ : {}", r.discord.playing(GUILD).unwrap().1);
}

#[tokio::test]
async fn refreshing_shows_a_server_joined_after_the_connection() {
    let r = rig(|_| {}).await;
    let host = user(&r, "Tickjo", HOST, true);
    host.online().await;
    wait("premier serveur", || host.bot.view().guilds.len() == 1).await;
    let other = GUILD + 1;
    r.discord.add_guild(other, "Nouveau serveur");
    r.ident.add(&format!("token-Tickjo-{HOST}"), HOST, "Tickjo", &[GUILD, other]);
    host.bot.refresh();
    wait("nouveau serveur", || host.bot.view().guilds.iter().any(|g| g.name == "Nouveau serveur")).await;
}

#[tokio::test]
async fn nothing_secret_is_written_to_the_settings_file() {
    let r = rig(|_| {}).await;
    let u = user(&r, "Tickjo", HOST, true);
    u.online().await;
    u.bot.set_volume(0.3);
    let settings = std::fs::read_to_string(u.dir.join("global.json")).unwrap();
    assert!(!settings.contains("token") && !settings.contains("refresh"), "{settings}");
    assert!(settings.contains("0.3"));
}


#[tokio::test]
async fn the_lyrics_of_the_current_track_become_the_voice_channel_status() {
    let r = rig(|_| {}).await;
    let host = user(&r, "Tickjo", HOST, true);
    host.add_album(&["a"], 20);
    host.bot.set_lyrics_fetcher(Arc::new(|_| Box::pin(async { vec!["[00:00.50]Première ligne".to_string()] })));
    host.bot.start(); // lance la tâche qui suit les paroles
    host.online().await;
    host.bot.start_session(&GUILD.to_string());
    wait("session", || host.bot.view().session.is_some()).await;
    host.bot.play_playlist(0, 0);
    wait("statut avec les paroles", || r.discord.statuses().iter().any(|(c, t)| *c == CHAN && t == "♫ Première ligne")).await;
    host.bot.set_status(music_compagnon::globalbot::StatusMode::Off);
    wait("statut effacé", || r.discord.statuses().last().is_some_and(|(_, t)| t.is_empty())).await;
}

/// Tape une commande Discord et rend la réponse affichée.
async fn command(rig: &Rig, name: &str, arg: Option<&str>) -> String {
    tokio::time::sleep(Duration::from_millis(70)).await;
    rig.discord.command(GUILD, HOST, "Hote", name, arg).await.expect("réponse").text
}

#[tokio::test]
async fn discord_commands_drive_the_hosts_playback() {
    let rig = rig(|_| {}).await;
    let host = user(&rig, "Hote", HOST, true);
    host.add_album(&["alpha", "beta", "gamma"], 2);
    host.online().await;
    assert!(command(&rig, "join", None).await.contains("J'arrive"));
    wait("session", || host.bot.view().session.is_some()).await;
    assert!(command(&rig, "playlists", None).await.contains("(3)"));
    assert!(command(&rig, "play", Some("BET")).await.contains("beta"));
    wait("beta en lecture", || host.bot.view().now.title == "beta" && rig.discord.playing(GUILD).is_some()).await;
    command(&rig, "pause", None).await;
    wait("pause", || rig.discord.playing(GUILD).is_some_and(|p| p.2)).await;
    command(&rig, "resume", None).await;
    wait("reprise", || rig.discord.playing(GUILD).is_some_and(|p| !p.2)).await;
    assert!(command(&rig, "queue", None).await.contains("1. gamma"));
    assert!(command(&rig, "next", None).await.contains("gamma"));
    wait("gamma", || host.bot.view().now.title == "gamma").await;
    assert!(command(&rig, "previous", None).await.contains("beta"));
    wait("beta", || host.bot.view().now.title == "beta").await;
    assert!(command(&rig, "volume", Some("20")).await.contains("20"));
    wait("volume", || rig.discord.volume(GUILD) == Some(0.2)).await;
    command(&rig, "repeat", Some("all")).await;
    assert_eq!(host.bot.view().repeat, Repeat::All);
    command(&rig, "shuffle", None).await;
    assert!(host.bot.view().shuffle);
    assert!(command(&rig, "nowplaying", None).await.contains("beta"));
    command(&rig, "stop", None).await;
    wait("arrêt", || rig.discord.playing(GUILD).is_none()).await;
    assert!(command(&rig, "play", Some("introuvable")).await.contains("Aucun fichier"));
    command(&rig, "leave", None).await;
    wait("départ", || host.bot.view().session.is_none() && rig.discord.joined(GUILD).is_none()).await;
}

/// Un long titre démarre avant la fin de son envoi, puis arrive en entier ; la durée affichée est la bonne.
#[tokio::test]
async fn a_long_track_is_played_while_it_is_still_being_sent() {
    let rig = rig(|_| {}).await;
    let host = user(&rig, "Hote", HOST, true);
    host.add_album(&["long"], 90);
    host.online().await;
    host.bot.start_session(&GUILD.to_string());
    wait("session", || host.bot.view().session.is_some()).await;
    host.bot.play_playlist(0, 0);
    wait("lecture", || rig.discord.playing(GUILD).is_some()).await;
    // 90 s à 128 kbit/s ≈ 1,4 Mo
    wait("piste entière", || rig.discord.playing(GUILD).is_some_and(|p| p.0.len() > 1_000_000)).await;
    wait("durée", || host.bot.view().now.duration.is_some_and(|d| (d - 90.0).abs() < 1.0)).await;
    assert_eq!(host.bot.view().message, None);
}

#[tokio::test]
async fn suggestions_pages_and_status_choice_from_discord() {
    use mc_bot::discord::Kind;
    let rig = rig(|_| {}).await;
    let host = user(&rig, "Hote", HOST, true);
    let titles: Vec<String> = (0..25).map(|i| format!("piste {i:02}")).collect();
    host.add_album(&titles.iter().map(String::as_str).collect::<Vec<_>>(), 1);
    host.add_album(&["Artiste - Chanson"], 30);
    host.online().await;
    command(&rig, "join", None).await;
    wait("session", || host.bot.view().session.is_some()).await;
    let ask = |kind, name: &'static str, arg: &str| {
        let rx = rig.discord.interaction(kind, GUILD, HOST, "Hote", name, Some(arg));
        async move { rx.await.expect("réponse") }
    };
    // rien en file : tous les titres sont proposés, au plus 25, filtrés par la frappe
    assert_eq!(ask(Kind::Complete, "play", "").await.choices.len(), 25);
    assert_eq!(ask(Kind::Complete, "play", "chan").await.choices[0].1, "Artiste - Chanson");
    let lists = ask(Kind::Complete, "playlist", "").await.choices;
    assert_eq!(lists.len(), 2);
    // pages d'une playlist
    let long = lists.iter().find(|l| l.0.contains("piste")).expect("la grande playlist").1.clone();
    let first = ask(Kind::Run, "playlist-view", &long).await;
    assert!(first.private && first.text.contains("1/2") && first.text.contains("20. piste 19") && !first.text.contains("piste 20"), "{}", first.text);
    let (prev, next) = first.pages.expect("boutons");
    assert_eq!(prev, None);
    tokio::time::sleep(Duration::from_millis(70)).await;
    let second = ask(Kind::Button, "playlist-view", &next.expect("page suivante")).await;
    assert!(second.text.contains("2/2") && second.text.contains("25. piste 24"), "{}", second.text);
    // la playlist en cours est celle qui est proposée
    command(&rig, "playlist", Some(&long)).await;
    wait("lecture", || host.bot.view().now.title == "piste 00").await;
    assert!(ask(Kind::Complete, "play", "").await.choices.iter().all(|c| c.0.starts_with("piste")));
    assert!(command(&rig, "play", Some("piste 07")).await.contains("piste 07"));
    wait("titre choisi", || host.bot.view().now.title == "piste 07").await;
    // statut : titre et artiste, lus dans le nom « Artiste - Chanson »
    command(&rig, "status", Some("title")).await;
    command(&rig, "play", Some("Artiste - Chanson")).await;
    wait("statut", || rig.discord.statuses().iter().any(|s| s.1 == "♫ Chanson · Artiste")).await;
}

/// Sans autorisation, les noms de la bibliothèque de l'hôte ne sont pas proposés.
#[tokio::test]
async fn suggestions_stay_private_to_people_allowed() {
    let rig = rig(|_| {}).await;
    let host = user(&rig, "Hote", HOST, true);
    host.add_album(&["secret"], 1);
    host.online().await;
    command(&rig, "join", None).await;
    wait("session", || host.bot.view().session.is_some()).await;
    rig.discord.set_voice(GUILD, STRANGER, "Intrus", Some(CHAN));
    let r = rig.discord.interaction(mc_bot::discord::Kind::Complete, GUILD, STRANGER, "Intrus", "play", Some("")).await.unwrap();
    assert!(r.choices.is_empty());
}

/// Beaucoup de commandes à la suite (« suivant » répété, réglages) : aucune n'est perdue, le départ du bot non plus.
#[tokio::test]
async fn a_burst_of_commands_does_not_lose_the_goodbye() {
    let r = rig(|_| {}).await;
    let host = user(&r, "Tickjo", HOST, true);
    host.add_album(&["a", "b"], 1);
    host.online().await;
    host.bot.start_session(&GUILD.to_string());
    wait("session", || host.bot.view().session.is_some()).await;
    for i in 0..60 {
        host.bot.set_volume(if i % 2 == 0 { 0.4 } else { 0.5 });
    }
    host.bot.leave();
    wait("bot parti", || r.discord.joined(GUILD).is_none() && host.bot.view().session.is_none()).await;
    assert_eq!(host.bot.view().message, None);
}
