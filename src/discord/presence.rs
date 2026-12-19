//! Rich Presence : port fidèle de la file d'envoi de l'ancien `server.js`.
//!
//! Discord limite les mises à jour (~5 par 20 s) et retarde/ignore le surplus. On espace donc les envois d'au moins
//! MIN_GAP_MS et on n'envoie que le DERNIER état demandé (les intermédiaires sont écrasés). Un envoi retardé est
//! rattrapé (temps écoulé ajouté à la position). Après échec : 2 nouvelles tentatives. Nouveau par rapport à Node :
//! reconnexion automatique si Discord est fermé puis rouvert ; l'état courant est alors ré-appliqué.

use crate::LockExt as _;
use super::ipc::{BoxTransport, IpcConn, IpcError};
use super::template::{LineTemplates, Values};
use crate::now_ms;
use crate::NEVER_MS;
use crate::state::Hub;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};

pub const MIN_GAP_MS: i64 = 3500;
/// Avec les paroles en direct, Discord autorise 5 mises à jour par fenêtre de 20 s. Plutôt qu'une rafale suivie d'une longue attente
/// (le statut restait figé jusqu'à 20 s), on espace les envois régulièrement : 4,1 s, soit un peu moins de 5 par 20 s.
pub const LYRIC_MIN_GAP_MS: i64 = 4100;
const LYRIC_BURST: usize = 5;
const LYRIC_WINDOW_MS: i64 = 20_250;
/// Avance sur la parole affichée : le temps que Discord reçoive et affiche le statut.
pub const LYRIC_LEAD_S: f64 = 0.4;

/// Quand le prochain statut peut partir. `sends` : dates (ms) des derniers envois, du plus ancien au plus récent.
pub fn next_send_at(sends: &std::collections::VecDeque<i64>, last: i64, lyric_mode: bool) -> i64 {
    if !lyric_mode {
        return last + MIN_GAP_MS;
    }
    even_spacing(sends, last)
}

/// Quand un saut de position peut partir : tout de suite tant que la limite de Discord (5 par 20 s) n'est pas atteinte.
pub fn urgent_send_at(sends: &std::collections::VecDeque<i64>, last: i64) -> i64 {
    let mut t = last + URGENT_MIN_GAP_MS;
    if sends.len() >= LYRIC_BURST {
        t = t.max(sends[sends.len() - LYRIC_BURST] + LYRIC_WINDOW_MS);
    }
    t
}
/// Écart minimal entre deux envois quand l'un d'eux est un saut de position.
const URGENT_MIN_GAP_MS: i64 = 300;

fn even_spacing(sends: &std::collections::VecDeque<i64>, last: i64) -> i64 {
    let mut t = last + LYRIC_MIN_GAP_MS;
    if sends.len() >= LYRIC_BURST {
        t = t.max(sends[sends.len() - LYRIC_BURST] + LYRIC_WINDOW_MS);
    }
    t
}
const RECONNECT_EVERY: Duration = Duration::from_secs(5);

/// Paroles d'un morceau et position (en s) de la lecture au moment où l'état a été reçu.
#[derive(Debug, Clone, PartialEq)]
pub struct LyricsAt {
    pub lines: Arc<crate::lyrics::Lines>,
    pub pos: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PresenceData {
    pub track: String,
    pub artist: String,
    pub source: String,
    pub album: String,
    /// Paroles synchronisées du morceau : la ligne `{lyric}` est choisie AU MOMENT DE L'ENVOI (après l'attente imposée par
    /// Discord), sinon elle arriverait en retard.
    pub lyrics: Option<LyricsAt>,
    /// Modèles des lignes du statut (rempli par le groupe de connexions ; défaut = comportement d'origine).
    pub lines: LineTemplates,
    pub is_playing: bool,
    pub album_art: Option<String>,
    pub current_time: f64,
    pub total_duration: f64,
    /// Vitesse de lecture (1 = normale). La barre Discord avance en temps réel : à une autre vitesse elle se décale de la vraie
    /// position, qui est donc renvoyée régulièrement (voir `Feed`) plutôt que de comprimer la durée affichée.
    pub rate: f64,
    /// Saut de position (flèches ← →, clic sur la barre) : à envoyer sans attendre l'espacement habituel (dans la limite de Discord).
    pub urgent: bool,
    /// Lien du contenu (titre cliquable dans Discord) ; seuls les liens http(s) sont envoyés.
    pub url: Option<String>,
    /// Type d'activité de CETTE plateforme (rempli par le groupe de connexions) ; `None` = valeur par défaut de la connexion.
    pub activity_type: Option<u8>,
    /// Nom affiché après « Écoute » à la place du nom de l'application Discord (fichiers locaux : « une musique locale »).
    pub name: Option<String>,
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
enum Op {
    Set(PresenceData),
    Clear,
}

#[derive(Clone)]
pub struct Presenter {
    tx: mpsc::UnboundedSender<Op>,
    pool: Option<PresenterPool>,
    /// Tests : se comporte comme si un modèle affichait les paroles.
    #[cfg(test)]
    force_lyric: bool,
}

/// Plusieurs applications Discord (donc plusieurs noms affichés) restent connectées EN MÊME TEMPS, une par plateforme active :
/// changer de source ne ferme plus la connexion (Discord mettait plusieurs secondes à en accepter une nouvelle), on change
/// seulement celle qui porte le statut. Une seule porte un statut à la fois (l'ancienne est vidée).
#[derive(Default)]
struct PoolState {
    /// libellé de plateforme (« Spotify »…) → identifiant d'application Discord
    ids: std::collections::HashMap<String, String>,
    /// identifiant d'application → connexion
    conns: std::collections::HashMap<String, Presenter>,
    /// application qui porte le statut en ce moment
    holder: Option<String>,
    /// libellé de plateforme → type d'activité (0 Joue à, 2 Écoute, 3 Regarde)
    types: std::collections::HashMap<String, u8>,
    /// modèles des lignes du statut
    lines: LineTemplates,
    /// dernier statut demandé (renvoyé si le type d'une plateforme change pendant la lecture)
    last: Option<PresenceData>,
}

#[derive(Clone, Default)]
pub struct PresenterPool(Arc<std::sync::Mutex<PoolState>>);

impl PresenterPool {
    /// Met à jour l'association plateforme → application et la liste des connexions ; `make` crée celles qui manquent.
    /// Les connexions devenues inutiles sont fermées (leur statut est vidé).
    pub fn sync(&self, ids: Vec<(String, String)>, mut make: impl FnMut(&str) -> Presenter) {
        let mut g = self.0.relock();
        g.ids = ids.iter().cloned().collect();
        let wanted: std::collections::HashSet<&str> = ids.iter().map(|(_, id)| id.as_str()).collect();
        g.conns.retain(|id, _| wanted.contains(id.as_str()));
        for id in wanted {
            if !g.conns.contains_key(id) {
                let p = make(id);
                g.conns.insert(id.to_string(), p);
            }
        }
        if g.holder.as_ref().is_some_and(|h| !g.conns.contains_key(h)) {
            g.holder = None;
        }
    }

    /// Types d'activité par plateforme. Un changement est appliqué tout de suite au statut affiché.
    pub fn set_types(&self, types: std::collections::HashMap<String, u8>) {
        let resend = {
            let mut g = self.0.relock();
            if g.types == types {
                return;
            }
            g.types = types;
            g.last.clone().filter(|_| g.holder.is_some())
        };
        if let Some(d) = resend {
            self.set(d);
        }
    }

    /// Modèles des lignes du statut. Un changement est appliqué tout de suite au statut affiché.
    pub fn set_lines(&self, lines: LineTemplates) {
        let resend = {
            let mut g = self.0.relock();
            if g.lines == lines {
                return;
            }
            g.lines = lines;
            g.last.clone().filter(|_| g.holder.is_some())
        };
        if let Some(d) = resend {
            self.set(d);
        }
    }

    /// Une ligne affiche-t-elle les paroles en direct ? (le flux doit alors renvoyer le statut à chaque changement de ligne)
    pub fn uses_lyric(&self) -> bool {
        self.0.relock().lines.uses_lyric()
    }

    pub fn is_empty(&self) -> bool {
        self.0.relock().conns.is_empty()
    }

    fn set(&self, mut d: PresenceData) {
        let mut g = self.0.relock();
        d.activity_type = g.types.get(&d.source).copied().or(d.activity_type);
        d.lines = g.lines.clone();
        g.last = Some(d.clone());
        let Some(id) = g.ids.get(&d.source).or_else(|| g.conns.keys().next()).cloned() else { return };
        if let Some(prev) = g.holder.clone().filter(|h| *h != id)
            && let Some(p) = g.conns.get(&prev) {
                p.clear(); // l'ancienne application ne garde jamais un statut
            }
        if let Some(p) = g.conns.get(&id) {
            p.set(d);
            g.holder = Some(id);
        }
    }

    fn clear(&self) {
        let mut g = self.0.relock();
        g.last = None;
        for p in g.conns.values() {
            p.clear();
        }
        g.holder = None;
    }
}

impl Presenter {
    /// Présentateur qui répartit les statuts entre les connexions du groupe (voir `PresenterPool`).
    pub fn pooled(pool: PresenterPool) -> Presenter {
        let (tx, _rx) = mpsc::unbounded_channel();
        Presenter { tx, pool: Some(pool), #[cfg(test)] force_lyric: false }
    }
    /// Le flux doit-il renvoyer le statut à chaque changement de ligne de paroles ?
    pub fn uses_lyric(&self) -> bool {
        #[cfg(test)]
        if self.force_lyric {
            return true;
        }
        self.pool.as_ref().is_some_and(|p| p.uses_lyric())
    }
    pub fn set(&self, d: PresenceData) {
        match &self.pool {
            Some(p) => p.set(d),
            None => {
                let _ = self.tx.send(Op::Set(d));
            }
        }
    }
    pub fn clear(&self) {
        match &self.pool {
            Some(p) => p.clear(),
            None => {
                let _ = self.tx.send(Op::Clear);
            }
        }
    }
    /// Présentateur inerte : les opérations sont lues par le récepteur renvoyé (tests).
    #[cfg(test)]
    pub fn for_test_lyric() -> (Presenter, TestRx) {
        let (mut p, rx) = Self::for_test();
        p.force_lyric = true;
        (p, rx)
    }
    #[cfg(test)]
    pub fn for_test() -> (Presenter, TestRx) {
        let (tx, rx) = mpsc::unbounded_channel();
        (Presenter { tx, pool: None, force_lyric: false }, TestRx(rx))
    }
}

#[cfg(test)]
pub struct TestRx(mpsc::UnboundedReceiver<Op>);

#[cfg(test)]
impl TestRx {
    /// Renvoie Some(Some(data)) pour un Set, Some(None) pour un Clear, None s'il n'y a rien.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<Option<PresenceData>> {
        match self.0.try_recv() {
            Ok(Op::Set(d)) => Some(Some(d)),
            Ok(Op::Clear) => Some(None),
            Err(_) => None,
        }
    }
}

fn truncate128(s: &str) -> String {
    if s.chars().count() > 128 {
        let mut t: String = s.chars().take(125).collect();
        t.push('…');
        t
    } else {
        s.to_string()
    }
}

fn mmss(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Ligne affichée en pause : le chrono figé à l'endroit de la pause. Discord n'a pas de notion de « pause » : une barre de progression
/// avance toujours toute seule, donc on n'envoie pas d'horodatage et on écrit la position dans le texte.
fn paused_line(d: &PresenceData) -> String {
    if d.total_duration > 0.0 {
        format!("⏸ En pause {} / {} · {}", mmss(d.current_time), mmss(d.total_duration), d.artist)
    } else {
        format!("⏸ En pause · {}", d.artist)
    }
}

/// Construit l'activité Discord (équivalent de `doApply` de l'ancien serveur).
/// `elapsed_since_queued` : retard d'envoi à rattraper ; `wall_ms` : horloge murale (ms depuis 1970).
pub fn build_activity(d: &PresenceData, elapsed_since_queued: f64, wall_ms: i64, activity_type: u8) -> Value {
    let rate = if d.rate.is_finite() && d.rate > 0.0 { d.rate } else { 1.0 };
    let mut cur = d.current_time;
    if d.is_playing {
        cur += elapsed_since_queued * rate; // le retard d'envoi est en temps réel : la lecture a avancé de rate fois plus
    }
    let service = if d.source.is_empty() { "Musique" } else { d.source.as_str() };
    let lyric = d
        .lyrics
        .as_ref()
        .filter(|_| d.is_playing)
        .map(|l| {
            let (now, next) = crate::lyrics::lines_at(&l.lines, l.pos + elapsed_since_queued * rate + LYRIC_LEAD_S);
            if d.lines.lyric_ahead && !next.is_empty() && !now.is_empty() { format!("{now} ⏵ {next}") } else { now }
        })
        .unwrap_or_default();
    let (details, state, tooltip) = d.lines.render(&Values { title: &d.track, artist: &d.artist, album: &d.album, service, lyric: &lyric });
    let mut a = json!({
        "type": d.activity_type.unwrap_or(activity_type),
        "details": truncate128(&details),
        "state": if d.is_playing { truncate128(&state) } else { truncate128(&paused_line(d)) },
        "instance": false,
        "assets": {
            "large_image": d.album_art.clone().filter(|s| crate::cover::allowed(s)).unwrap_or_else(|| "music".into()),
            "large_text": truncate128(&tooltip),
            "small_image": if d.is_playing { "playing" } else { "paused" },
            "small_text": if d.is_playing { "▶ En lecture" } else { "⏸ En pause" },
        },
    });
    if let Some(n) = d.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        a["name"] = json!(truncate128(n));
    }
    if let Some(u) = d.url.as_deref().filter(|u| crate::cover::link_allowed(u)) {
        a["details_url"] = json!(u); // le titre devient un lien
        a["assets"]["large_url"] = json!(u); // la pochette aussi
    }
    if d.is_playing && d.total_duration > 0.0 {
        a["timestamps"] = json!({
            // Vraie position et vraie durée du média, même en x2 : Discord fait avancer la barre en temps réel, elle prend donc du retard
            // (ou de l'avance) sur la lecture entre deux envois ; `Feed` renvoie la position régulièrement pour la recaler.
            "start": wall_ms - (cur * 1000.0) as i64,
            "end": wall_ms + ((d.total_duration - cur) * 1000.0) as i64,
        });
    }
    a
}

pub type Connector =
    Arc<dyn Fn() -> BoxFuture<'static, Result<IpcConn<BoxTransport>, IpcError>> + Send + Sync>;

struct Pending {
    op: Op,
    at: i64,
    tries: u8,
}

pub fn spawn(hub: Arc<Hub>, connector: Connector, activity_type: u8) -> Presenter {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(run(hub, connector, activity_type, rx));
    Presenter { tx, pool: None, #[cfg(test)] force_lyric: false }
}

fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

async fn run(hub: Arc<Hub>, connector: Connector, activity_type: u8, mut rx: mpsc::UnboundedReceiver<Op>) {
    let mut conn: Option<IpcConn<BoxTransport>> = None;
    let mut current: Option<PresenceData> = None; // « currentData » de l'ancien serveur
    let mut pending: Option<Pending> = None;
    let mut last_op_ts = NEVER_MS;
    let mut sends: std::collections::VecDeque<i64> = std::collections::VecDeque::new();
    let mut next_connect = Instant::now();
    let far = Instant::now() + Duration::from_secs(86400 * 365);

    loop {
        // Un vidage part tout de suite (l'ancien statut ne doit pas rester affiché) ; seuls les Set sont espacés.
        let op_deadline = if pending.as_ref().is_some_and(|p| matches!(p.op, Op::Clear)) {
            Instant::now()
        } else if pending.is_some() {
            // Paroles en direct ou vitesse ≠ 1 (position renvoyée régulièrement) : envois espacés régulièrement sous la limite de Discord.
            let lyric_mode = matches!(&pending, Some(Pending { op: Op::Set(d), .. }) if d.lines.uses_lyric() || (d.rate - 1.0).abs() > f64::EPSILON);
            let urgent = matches!(&pending, Some(Pending { op: Op::Set(d), .. }) if d.urgent);
            let at = if urgent { urgent_send_at(&sends, last_op_ts) } else { next_send_at(&sends, last_op_ts, lyric_mode) };
            Instant::now() + Duration::from_millis((at - now_ms()).max(0) as u64)
        } else {
            far
        };
        let connect_deadline = if conn.is_none() { next_connect } else { far };

        tokio::select! {
            msg = rx.recv() => {
                let Some(op) = msg else { break };
                match &op {
                    Op::Set(d) => current = Some(d.clone()),
                    Op::Clear => current = None,
                }
                // Le dernier état demandé écrase l'éventuel état en attente.
                pending = Some(Pending { op, at: now_ms(), tries: 0 });
            }
            _ = sleep_until(op_deadline), if pending.is_some() => {
                let p = pending.take().unwrap();
                last_op_ts = now_ms();
                sends.push_back(last_op_ts);
                while sends.len() > 8 {
                    sends.pop_front();
                }
                let ok = match (&mut conn, &p.op) {
                    (None, _) => true, // pas connecté : l'état sera ré-appliqué à la connexion
                    (Some(c), Op::Clear) => match c.set_activity(None).await {
                        Ok(()) => { tracing::info!("🔇 statut vidé"); true }
                        Err(e) => handle_err(&hub, &mut conn, &mut next_connect, e),
                    },
                    (Some(c), Op::Set(d)) => {
                        let elapsed = (now_ms() - p.at) as f64 / 1000.0;
                        let act = build_activity(d, elapsed, wall_ms(), activity_type);
                        match c.set_activity(Some(act)).await {
                            Ok(()) => { tracing::info!("🎵 statut mis à jour : {} — {} [{}]", d.track, d.artist, d.source); true }
                            Err(e) => handle_err(&hub, &mut conn, &mut next_connect, e),
                        }
                    }
                };
                if !ok && pending.is_none() && p.tries < 2 {
                    pending = Some(Pending { op: p.op, at: p.at, tries: p.tries + 1 });
                }
            }
            _ = sleep_until(connect_deadline), if conn.is_none() => {
                match (connector)().await {
                    Ok(c) => {
                        tracing::info!("✅ connecté à Discord");
                        conn = Some(c);
                        hub.discord_link(true);
                        if let Some(d) = current.clone() {
                            pending = Some(Pending { op: Op::Set(d), at: now_ms(), tries: 0 });
                        }
                    }
                    Err(e) => {
                        tracing::debug!("Discord indisponible : {e}");
                        next_connect = Instant::now() + RECONNECT_EVERY;
                    }
                }
            }
        }
    }
    // Arrêt propre : on vide le statut.
    if let Some(c) = conn.as_mut() {
        let _ = c.set_activity(None).await;
        hub.discord_link(false);
    }
}

/// Retourne `ok` pour la logique de nouvelle tentative ; une perte de connexion déclenche la reconnexion.
fn handle_err(hub: &Hub, conn: &mut Option<IpcConn<BoxTransport>>, next_connect: &mut Instant, e: IpcError) -> bool {
    tracing::warn!("❌ {e}");
    if matches!(e, IpcError::Io(_)) {
        *conn = None;
        hub.discord_link(false);
        *next_connect = Instant::now() + Duration::from_secs(2);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::ipc::fake::*;

    fn data(track: &str, playing: bool, cur: f64, total: f64) -> PresenceData {
        PresenceData {
            track: track.into(),
            artist: "Artiste".into(),
            source: "Deezer".into(),
            album: "Album".into(),
            lyrics: None,
            lines: LineTemplates::default(),
            is_playing: playing,
            album_art: Some("https://cdn-images.dzcdn.net/c.jpg".into()),
            current_time: cur,
            total_duration: total,
            rate: 1.0,
            urgent: false,
            url: None,
            name: None,
            activity_type: None,
        }
    }

    #[test]
    fn a_custom_activity_name_is_sent_only_when_given() {
        let mut d = data("T", true, 5.0, 100.0);
        assert!(build_activity(&d, 0.0, 1_000_000, 2).get("name").is_none(), "par défaut : le nom de l'application Discord");
        d.name = Some("  une musique locale ".into());
        assert_eq!(build_activity(&d, 0.0, 1_000_000, 2)["name"], "une musique locale");
        d.name = Some("   ".into());
        assert!(build_activity(&d, 0.0, 1_000_000, 2).get("name").is_none());
    }

    #[test]
    fn activity_shape_matches_old_server() {
        let a = build_activity(&data("Titre", true, 30.0, 200.0), 2.0, 1_000_000, 2);
        assert_eq!(a["type"], 2);
        assert_eq!(a["details"], "Titre");
        assert_eq!(a["state"], "Artiste");
        assert_eq!(a["instance"], false);
        assert_eq!(a["assets"]["large_image"], "https://cdn-images.dzcdn.net/c.jpg");
        assert_eq!(a["assets"]["small_image"], "playing");
        // position 30 + 2 s de retard rattrapé
        assert_eq!(a["timestamps"]["start"], 1_000_000 - 32_000);
        assert_eq!(a["timestamps"]["end"], 1_000_000 + 168_000);
    }

    #[test]
    fn custom_lines_use_lyric_and_keep_pause_text() {
        let mut d = data("Titre", true, 30.0, 200.0);
        d.lyrics = Some(LyricsAt { lines: Arc::new(vec![(0.0, "Une ligne de paroles".into())]), pos: 30.0 });
        d.lines = LineTemplates { details: "{artist} — {title}".into(), state: "♪ {lyric}".into(), tooltip: "{album} · {service}".into(), lyric_ahead: false };
        let a = build_activity(&d, 0.0, 0, 2);
        assert_eq!(a["details"], "Artiste — Titre");
        assert_eq!(a["state"], "♪ Une ligne de paroles");
        assert_eq!(a["assets"]["large_text"], "Album · Deezer");
        // en pause, la ligne 2 reste le chrono figé (information qu'aucun modèle ne remplace)
        d.is_playing = false;
        assert_eq!(build_activity(&d, 0.0, 0, 2)["state"], "⏸ En pause 0:30 / 3:20 · Artiste");
        // sans paroles : séparateur orphelin retiré
        d.is_playing = true;
        d.lyrics = None;
        d.lines.state = "{artist} · {lyric}".into();
        assert_eq!(build_activity(&d, 0.0, 0, 2)["state"], "Artiste");
    }

    #[test]
    fn lyric_is_chosen_at_send_time_not_at_queue_time() {
        let mut d = data("Titre", true, 10.0, 200.0);
        d.lines = LineTemplates { state: "{lyric}".into(), lyric_ahead: false, ..Default::default() };
        d.lyrics = Some(LyricsAt { lines: Arc::new(vec![(5.0, "A".into()), (13.0, "B".into()), (20.0, "C".into())]), pos: 10.0 });
        assert_eq!(build_activity(&d, 0.0, 0, 2)["state"], "A");
        // l'envoi a attendu 3,2 s : la ligne B est en cours (10 + 3,2 + avance)
        assert_eq!(build_activity(&d, 3.2, 0, 2)["state"], "B");
        // à 2x, le même retard fait avancer la lecture deux fois plus : on est déjà sur C
        d.rate = 2.0;
        assert_eq!(build_activity(&d, 5.5, 0, 2)["state"], "C");
    }

    #[test]
    fn lyric_updates_are_spaced_evenly_within_discord_limit() {
        use std::collections::VecDeque;
        let mut s: VecDeque<i64> = VecDeque::new();
        assert_eq!(next_send_at(&s, 1000, false), 1000 + MIN_GAP_MS);
        assert_eq!(next_send_at(&s, 1000, true), 1000 + LYRIC_MIN_GAP_MS);
        // envois réguliers : jamais plus de 5 par fenêtre de 20 s, et jamais d'attente longue
        let mut t = 0;
        for _ in 0..40 {
            let next = next_send_at(&s, t, true);
            assert_eq!(next - t, LYRIC_MIN_GAP_MS, "pas d'arrêt prolongé");
            s.push_back(next);
            if s.len() > 8 {
                s.pop_front();
            }
            t = next;
            let in_window = s.iter().filter(|x| **x > t - 20_000).count();
            assert!(in_window <= 5, "{in_window} envois sur 20 s");
        }
        // rattrapage après une pause : une rafale de 5 retombe sur la fenêtre de 20 s
        let burst: VecDeque<i64> = [0, 1000, 2000, 3000, 4000].into_iter().collect();
        assert_eq!(next_send_at(&burst, 4000, true), 20_250);
    }

    #[test]
    fn next_lyric_line_is_shown_with_the_current_one_when_enabled() {
        let mut d = data("T", true, 10.0, 200.0);
        d.lines = LineTemplates { state: "{lyric}".into(), ..Default::default() };
        d.lyrics = Some(LyricsAt { lines: Arc::new(vec![(5.0, "A".into()), (13.0, "B".into())]), pos: 6.0 });
        assert_eq!(build_activity(&d, 0.0, 0, 2)["state"], "A ⏵ B");
        d.lines.lyric_ahead = false;
        assert_eq!(build_activity(&d, 0.0, 0, 2)["state"], "A");
    }

    #[test]
    fn double_speed_keeps_the_real_position_and_duration() {
        // 2x : la barre montre la vraie position (30 sur 200), pas une durée comprimée ; elle est recalée par les renvois réguliers.
        let mut d = data("Titre", true, 30.0, 200.0);
        d.rate = 2.0;
        let a = build_activity(&d, 0.0, 1_000_000, 2);
        assert_eq!(a["timestamps"]["start"], 1_000_000 - 30_000);
        assert_eq!(a["timestamps"]["end"], 1_000_000 + 170_000);
        // 2 s de retard d'envoi = 4 s de lecture : position 34
        let a = build_activity(&d, 2.0, 1_000_000, 2);
        assert_eq!(a["timestamps"]["start"], 1_000_000 - 34_000);
        // vitesse absurde ou absente : traitée comme 1
        d.rate = 0.0;
        assert_eq!(build_activity(&d, 0.0, 1_000_000, 2)["timestamps"]["start"], 1_000_000 - 30_000);
    }

    #[test]
    fn a_jump_is_sent_right_away_within_discords_limit() {
        let mut sends: std::collections::VecDeque<i64> = [1_000, 9_000, 20_000].into();
        assert_eq!(urgent_send_at(&sends, 20_000), 20_300, "presque tout de suite, au lieu des 3,5 s habituelles");
        assert_eq!(next_send_at(&sends, 20_000, false), 23_500);
        // 5 envois dans les 20 dernières secondes : on attend la fin de la fenêtre (jamais de rafale refusée par Discord)
        sends = [10_000, 12_000, 14_000, 16_000, 18_000].into();
        assert_eq!(urgent_send_at(&sends, 18_000), 10_000 + 20_250);
    }

    #[test]
    fn url_type_and_paused_text() {
        let mut d = data("Titre", true, 0.0, 100.0);
        d.url = Some("https://www.deezer.com/track/1".into());
        d.activity_type = Some(3);
        let a = build_activity(&d, 0.0, 0, 2);
        assert_eq!(a["type"], 3, "le type de la plateforme l'emporte");
        assert_eq!(a["details_url"], "https://www.deezer.com/track/1");
        assert_eq!(a["assets"]["large_url"], "https://www.deezer.com/track/1");
        d.url = Some("javascript:alert(1)".into());
        d.is_playing = false;
        let a = build_activity(&d, 0.0, 0, 2);
        assert!(a.get("details_url").is_none(), "seuls les liens http(s) partent");
        assert_eq!(a["state"], "⏸ En pause 0:00 / 1:40 · Artiste", "chrono figé dans le texte");
        assert!(a.get("timestamps").is_none());
    }

    #[test]
    fn long_text_truncated_and_defaults() {
        let mut d = data(&"é".repeat(200), false, 0.0, 0.0);
        d.album_art = None;
        d.source = String::new();
        let a = build_activity(&d, 0.0, 0, 2);
        assert_eq!(a["details"].as_str().unwrap().chars().count(), 126);
        assert_eq!(a["assets"]["large_image"], "music");
        assert_eq!(a["assets"]["large_text"], "Musique");
        assert_eq!(a["assets"]["small_image"], "paused");
        assert!(a.get("timestamps").is_none());
    }

    fn fake_connector(rx: Received) -> Connector {
        Arc::new(move || {
            let rx = rx.clone();
            Box::pin(async move { IpcConn::handshake(spawn_fake(rx), "1").await })
        })
    }

    async fn settle() {
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn only_last_state_is_sent_and_gap_is_respected() {
        let rx = Received::default();
        let p = spawn(Arc::new(Hub::new()), fake_connector(rx.clone()), 2);
        tokio::time::advance(Duration::from_millis(10)).await;
        settle().await;
        p.set(data("A", true, 0.0, 100.0));
        settle().await;
        tokio::time::advance(Duration::from_millis(1)).await;
        settle().await;
        assert_eq!(rx.0.relock().len(), 1, "premier envoi immédiat");
        // Trois changements rapides : un seul envoi, avec le DERNIER état, et pas avant 3,5 s.
        p.set(data("B", true, 0.0, 100.0));
        p.set(data("C", true, 0.0, 100.0));
        p.set(data("D", true, 0.0, 100.0));
        settle().await;
        tokio::time::advance(Duration::from_millis(3000)).await;
        settle().await;
        assert_eq!(rx.0.relock().len(), 1, "pas d'envoi avant 3,5 s");
        tokio::time::advance(Duration::from_millis(600)).await;
        settle().await;
        let got = rx.0.relock().clone();
        assert_eq!(got.len(), 2);
        assert_eq!(got[1]["args"]["activity"]["details"], "D");
    }

    #[tokio::test(start_paused = true)]
    async fn clear_and_reapply_after_reconnect() {
        let rx = Received::default();
        let hub = Arc::new(Hub::new());
        let p = spawn(hub.clone(), fake_connector(rx.clone()), 2);
        tokio::time::advance(Duration::from_millis(10)).await;
        settle().await;
        p.set(data("A", true, 0.0, 100.0));
        settle().await;
        tokio::time::advance(Duration::from_millis(4000)).await;
        settle().await;
        p.clear();
        settle().await;
        tokio::time::advance(Duration::from_millis(4000)).await;
        settle().await;
        let got = rx.0.relock().clone();
        assert_eq!(got.len(), 2);
        assert!(got[1]["args"].get("activity").is_none(), "le second envoi vide le statut");
        assert!(hub.status().discord);
    }
}
