//! Gestionnaire de services : démarre / arrête RÉELLEMENT chaque fonctionnalité selon les interrupteurs.
//!
//! - Deezer (communication avec l'extension) : les connexions d'extension sont refusées / fermées si OFF.
//! - Minecraft : les connexions du mod sont refusées / fermées si OFF.
//! - Le serveur local (port du bridge) n'est ouvert que si Deezer OU Minecraft est actif.
//! - Discord : la tâche Rich Presence n'existe que si Discord est actif (OFF = statut vidé, plus aucune tentative de connexion).
//! - Synchronisation : le flux Deezer → Discord n'existe que si elle est active ; le hub ne transmet plus l'état au mod si OFF.
//!
//! Chaque changement est sauvegardé immédiatement (compagnon.json / bridge.json).

use crate::LockExt as _;
use crate::config::{self, BridgeConfig, Settings};
use crate::discord::{self, presence};
use crate::state::{Event, Flags, Hub};
use crate::media::{self, MediaHandle, MediaStatus, SinkFactory};
use crate::{autostart, bridge, feed};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::runtime::Handle;
use tokio::task::{AbortHandle, JoinHandle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    Discord,
    Minecraft,
    /// Overlay musical Windows (fenêtre indépendante, gérée par l'interface).
    Overlay,
    /// Intégration multimédia native (SMTC) + titre de fenêtre.
    Taskbar,
    /// Plateforme YouTube (sélecteur, relais de l'extension).
    Youtube,
    /// Plateforme Twitch.
    Twitch,
    /// Overlay pour les streams (page web locale pour OBS).
    Stream,
}

/// État du serveur de l'overlay stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamStatus {
    Off,
    On(u16),
    Failed(String),
}

struct BridgeRun {
    key: (u16, String),
    task: JoinHandle<()>,
}

struct PresenterRun {
    presenter: discord::Presenter,
}

#[derive(Default)]
struct Services {
    bridge: Option<BridgeRun>,
    presenter: Option<PresenterRun>,
    pool: discord::PresenterPool,
    feed: Option<AbortHandle>,
    lyrics: Option<AbortHandle>,
    /// Entretien des touches et des états sur PhoneBox.
    phonebox: Option<JoinHandle<()>>,
    /// (poignée de fenêtre utilisée, session multimédia)
    media: Option<(Option<usize>, MediaHandle)>,
    /// (port demandé, tâche du serveur de l'overlay stream)
    stream: Option<(u16, JoinHandle<()>)>,
}

/// Le titre suivant de la liste de lecture.
#[derive(Debug, Clone, PartialEq)]
pub struct UpNext {
    pub title: String,
    pub artist: String,
    pub cover: Option<String>,
}

/// L'élément qui suit le titre `current` dans la liste de Deezer.
fn following<'a>(tracks: &'a [serde_json::Value], current: &str) -> Option<&'a serde_json::Value> {
    let at = tracks.iter().position(|t| t.get("title").and_then(serde_json::Value::as_str) == Some(current))?;
    tracks.get(at + 1)
}

pub struct Manager {
    rt: Handle,
    pub updater: Arc<crate::update::Updater>,
    dir: PathBuf,
    pub hub: Arc<Hub>,
    /// Ce que le téléphone (PhoneBox) a sous les yeux : ses touches renvoient des numéros qui s'y rapportent.
    pub phone: Mutex<crate::phonebox::Remote>,
    settings: Mutex<Settings>,
    bridge_cfg: Mutex<BridgeConfig>,
    running: AtomicBool,
    bound_port: Mutex<Option<u16>>,
    svc: tokio::sync::Mutex<Services>,
    /// Faux Discord pour les tests ; `None` en production (vrai Discord via IPC).
    connector: Option<presence::Connector>,
    /// Poignée (HWND) de la fenêtre principale, fournie par l'interface ; requise par SMTC sous Windows.
    hwnd: Mutex<Option<usize>>,
    /// Remplace la vraie session système dans les tests.
    media_override: Mutex<Option<SinkFactory>>,
    lyrics_fetcher: Mutex<Option<crate::lyrics::Fetcher>>,
    /// Versions de paroles par morceau et choix mémorisé de l'utilisateur.
    pub lyrics_store: Arc<crate::lyrics::Store>,
    /// Capture audio du visualiseur (active seulement si l'overlay ou la barre des tâches l'affiche).
    pub visualizer: crate::visualizer::Capture,
    media_status: Arc<Mutex<MediaStatus>>,
    show_paused: Arc<std::sync::atomic::AtomicBool>,
    pub hotkeys: Arc<crate::hotkeys::HotkeyService>,
    extra_moving: AtomicBool,
    stream_status: Mutex<StreamStatus>,
    /// Apparence de la page de l'overlay stream, lue par son serveur (mise à jour à chaque changement de réglage).
    stream_style: crate::stream::SharedStyle,
    /// Spotify officiel (compte relié, lecture par l'API).
    pub spotify: Arc<crate::spotify_api::Link>,
    /// « Écouter avec des amis » (client du serveur relais).
    pub party: Arc<crate::party::Party>,
    /// Bot Discord (fichiers audio locaux de l'utilisateur uniquement).
    /// Bot Discord global (un seul bot hébergé pour tout le monde).
    pub global: crate::globalbot::GlobalBot,
    /// Bibliothèque de fichiers audio partagée (bot Discord et plateforme « Fichier local »).
    pub library: Arc<crate::audiolib::Library>,
    /// Pochettes de la musique locale, préparées et gardées sur le disque.
    pub covers: Arc<crate::coverstore::CoverStore>,
    /// Lecteur intégré de la plateforme « Fichier local ».
    pub local: Arc<crate::local::Local>,
}

impl Manager {
    pub fn new(rt: Handle, dir: PathBuf, bridge_cfg: BridgeConfig, settings: Settings) -> Arc<Self> {
        Self::build(rt, dir, bridge_cfg, settings, None)
    }

    pub fn with_connector(
        rt: Handle,
        dir: PathBuf,
        bridge_cfg: BridgeConfig,
        settings: Settings,
        connector: presence::Connector,
    ) -> Arc<Self> {
        Self::build(rt, dir, bridge_cfg, settings, Some(connector))
    }

    /// Prépare les pochettes de la musique locale, maintenant et à chaque ajout.
    pub fn start_cover_cache(&self) {
        self.covers.watch(&self.rt, self.library.clone(), crate::local::online_cover_lookup());
    }

    fn build(
        rt: Handle,
        dir: PathBuf,
        bridge_cfg: BridgeConfig,
        settings: Settings,
        connector: Option<presence::Connector>,
    ) -> Arc<Self> {
        let hub = Arc::new(Hub::new());
        let spotify = crate::spotify_api::Link::new(hub.clone(), dir.clone(), crate::spotify_api::Endpoints::default());
        let lyrics_store = crate::lyrics::Store::new(&hub, &dir);
        let party = crate::party::Party::new(hub.clone(), rt.clone(), dir.clone());
        let library = crate::audiolib::Library::load(&dir);
        let covers = crate::coverstore::CoverStore::new(&dir);
        let local = crate::local::Local::new(hub.clone(), lyrics_store.clone(), library.clone(), dir.clone(), rt.clone());
        crate::voice::retire_personal_bot(&dir, &library);
        std::thread::spawn({
            let library = library.clone();
            move || library.rescan()
        });
        let global = crate::globalbot::GlobalBot::new(rt.clone(), dir.clone(), library.clone());
        global.set_lyrics_fetcher(crate::lyrics::lrclib_fetcher());
        let me = Arc::new(Self {
            phone: Default::default(),
            rt,
            updater: crate::update::Updater::new(),
            dir,
            hub,
            running: AtomicBool::new(settings.autostart_services),
            settings: Mutex::new(settings.sanitized()),
            bridge_cfg: Mutex::new(bridge_cfg),
            bound_port: Mutex::new(None),
            svc: tokio::sync::Mutex::new(Services::default()),
            connector,
            hwnd: Mutex::new(None),
            media_override: Mutex::new(None),
            lyrics_fetcher: Mutex::new(None),
            lyrics_store,
            visualizer: crate::visualizer::Capture::new(),
            media_status: Arc::new(Mutex::new(MediaStatus::Off)),
            show_paused: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            hotkeys: Arc::new(crate::hotkeys::HotkeyService::default()),
            extra_moving: AtomicBool::new(false),
            stream_status: Mutex::new(StreamStatus::Off),
            stream_style: Default::default(),
            spotify,
            party,
            global,
            library,
            covers,
            local,
        });
        me.global.start();
        // Historique d'écoute : suit la lecture toutes les secondes (même fenêtre cachée) tant que l'option est active.
        let weak = Arc::downgrade(&me);
        me.rt.spawn(async move {
            let mut tracker = crate::history::Tracker::default();
            let start = std::time::Instant::now();
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                let Some(m) = weak.upgrade() else { return };
                if !m.settings().history_enabled {
                    tracker = Default::default();
                    continue;
                }
                let v = m.hub.view();
                let get = |k: &str| v.state.as_ref().and_then(|s| s.get(k)).and_then(|x| x.as_str()).unwrap_or("").to_string();
                let (t, a, al) = (get("title"), get("artist"), get("album"));
                let dur = v.state.as_ref().and_then(|s| s.get("duration")).and_then(|x| x.as_f64()).unwrap_or(0.0);
                let playing = v.state.as_ref().and_then(|s| s.get("playing")).and_then(|x| x.as_bool()).unwrap_or(false);
                let cur = v.state.as_ref().map(|_| (t.as_str(), a.as_str(), al.as_str(), dur, playing));
                let service = v.state.as_ref().map_or("", |s| crate::config::Platform::of_state(s).label());
                let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                if let Some(e) = tracker.observe(start.elapsed().as_secs_f64(), unix, service, cur) {
                    crate::history::append(&m.dir, &e);
                }
            }
        });
        let weak = Arc::downgrade(&me);
        me.spotify.set_on_change(Arc::new(move || {
            if let Some(m) = weak.upgrade() {
                m.reapply();
            }
        }));
        // Stream Deck : les interrupteurs demandés par le plugin passent par le même chemin que l'interface graphique.
        let weak = Arc::downgrade(&me);
        me.hub.set_feature_handler(Arc::new(move |id, v| match weak.upgrade() {
            Some(m) => m.set_feature_by_id(id, v),
            None => Err("unavailable".into()),
        }));
        let weak = Arc::downgrade(&me);
        me.hub.set_deck_handler(Arc::new(move |msg| match weak.upgrade() {
            Some(m) => m.deck_op(msg),
            None => Err("unavailable".into()),
        }));
        me.hub.set_features(me.features_snapshot());
        // La source peut changer d'elle-même (plusieurs plateformes actives, la dernière lancée l'emporte) : Discord doit alors
        // passer sur l'application Discord de la nouvelle plateforme. La réconciliation ne fait rien si rien n'a changé.
        let weak = Arc::downgrade(&me);
        let mut events = me.hub.subscribe();
        me.rt.spawn(async move {
            loop {
                match events.recv().await {
                    Ok(Event::Source(_)) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => match weak.upgrade() {
                        Some(m) => m.reapply(),
                        None => break,
                    },
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        me
    }

    /// État de tous les interrupteurs de « Fonctionnalités » (clés = `state::FEATURE_IDS`).
    pub fn features_snapshot(&self) -> serde_json::Map<String, serde_json::Value> {
        let s = self.settings();
        let mut m = serde_json::Map::new();
        for (k, v) in [
            ("discord", s.discord_enabled),
            ("minecraft", s.minecraft_enabled),
            ("overlay", s.overlay_enabled),
            ("taskbar", s.taskbar_enabled),
            ("autostart", s.autostart_services),
            ("background", s.run_in_background),
            ("windows", s.launch_with_windows),
            ("youtube", s.youtube_enabled),
            ("twitch", s.twitch_enabled),
            ("local", s.local_enabled),
            ("stream", s.stream_enabled),
        ] {
            m.insert(k.to_string(), serde_json::Value::Bool(v));
        }
        // Plateformes, options et réglages de l'overlay : l'état affiché par les touches du Stream Deck.
        for c in crate::config::Choice::ALL {
            m.insert(format!("platform_{}", c.id()), serde_json::Value::Bool(c.is_on(&s)));
        }
        for (k, v) in overlay_options(&s.overlay) {
            m.insert(format!("opt_{k}"), serde_json::Value::Bool(v));
        }
        let round2 = |x: f32| serde_json::json!((f64::from(x) * 100.0).round() / 100.0);
        m.insert("scale".into(), round2(s.overlay.scale));
        m.insert("opacity".into(), round2(s.overlay.opacity));
        m.insert("style".into(), serde_json::json!(s.overlay.style.id()));
        m.insert("style_label".into(), serde_json::json!(s.overlay.style.label()));
        m.insert("moving".into(), serde_json::Value::Bool(self.extra_moving.load(Ordering::SeqCst)));
        m
    }

    /// Le mode « Déplacer l'overlay » est actif (publié par l'interface pour l'état de la touche du Stream Deck).
    pub fn set_moving(&self, on: bool) {
        if self.extra_moving.swap(on, Ordering::SeqCst) != on {
            self.hub.set_features(self.features_snapshot());
        }
    }

    /// Réglage riche demandé par le Stream Deck (`{"op": "platform" | "option" | "adjust" | "style" | "ui", …}`).
    pub fn deck_op(self: &Arc<Self>, msg: &serde_json::Value) -> Result<(), String> {
        use serde_json::Value;
        let bad = || "invalid_command".to_string();
        let str_of = |k: &str| msg.get(k).and_then(Value::as_str).unwrap_or("");
        let value = match msg.get("value") {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(bad()),
        }?;
        match str_of("op") {
            "platform" => {
                let c = crate::config::Choice::from_id(str_of("platform")).ok_or_else(bad)?;
                let on = value.unwrap_or(!c.is_on(&self.settings()));
                if self.set_choice(c, on) { Ok(()) } else { Err("last_platform".into()) }
            }
            "option" => {
                let key = str_of("option").to_string();
                let cur = overlay_options(&self.settings().overlay).into_iter().find(|(k, _)| *k == key).map(|(_, v)| v).ok_or_else(bad)?;
                let on = value.unwrap_or(!cur);
                self.update_overlay(|s| set_overlay_option(&mut s.overlay, &key, on));
                Ok(())
            }
            "adjust" => {
                let delta = msg.get("delta").and_then(Value::as_f64).filter(|d| d.is_finite() && d.abs() <= 1.0).ok_or_else(bad)? as f32;
                let key = str_of("key");
                if key != "scale" && key != "opacity" {
                    return Err(bad());
                }
                self.update_overlay(|s| {
                    let v = if key == "scale" { &mut s.overlay.scale } else { &mut s.overlay.opacity };
                    *v = ((*v + delta) * 100.0).round() / 100.0;
                });
                Ok(())
            }
            "style" => {
                let dir = msg.get("dir").and_then(Value::as_i64).filter(|d| *d == 1 || *d == -1).ok_or_else(bad)?;
                self.update_overlay(|s| {
                    let all = crate::config::OverlayStyle::ALL;
                    let i = all.iter().position(|x| *x == s.overlay.style).unwrap_or(0) as i64;
                    s.overlay.style = all[(i + dir).rem_euclid(all.len() as i64) as usize];
                });
                Ok(())
            }
            "ui" => {
                use crate::state::UiRequest;
                let st = self.settings();
                match str_of("action") {
                    "playlists" => self.hub.push_ui_request(UiRequest::Playlists),
                    "move" => {
                        if !st.overlay_enabled {
                            return Err("overlay_off".into());
                        }
                        if st.overlay.drag_anywhere {
                            return Err("drag_anywhere_on".into());
                        }
                        self.hub.push_ui_request(UiRequest::ToggleMove);
                    }
                    _ => return Err(bad()),
                }
                Ok(())
            }
            _ => Err(bad()),
        }
    }

    /// Applique un interrupteur par son identifiant (`None` = inverser). Utilisé par le Stream Deck.
    pub fn set_feature_by_id(self: &Arc<Self>, id: &str, value: Option<bool>) -> Result<(), String> {
        let cur = self.features_snapshot().get(id).and_then(|v| v.as_bool()).ok_or_else(|| "invalid_command".to_string())?;
        let on = value.unwrap_or(!cur);
        match id {
            "discord" => self.set_feature(Feature::Discord, on),
            "minecraft" => self.set_feature(Feature::Minecraft, on),
            "overlay" => self.set_feature(Feature::Overlay, on),
            "taskbar" => self.set_feature(Feature::Taskbar, on),
            "autostart" => self.set_autostart_services(on),
            "background" => self.update_overlay(|s| s.run_in_background = on),
            "windows" => self.set_launch_with_windows(on)?,
            "youtube" => self.set_feature(Feature::Youtube, on),
            "twitch" => self.set_feature(Feature::Twitch, on),
            "stream" => self.set_feature(Feature::Stream, on),
            _ => return Err("invalid_command".into()),
        }
        Ok(())
    }

    // ---------- lecture ----------
    pub fn settings(&self) -> Settings {
        self.settings.relock().clone()
    }
    pub fn bridge_cfg(&self) -> BridgeConfig {
        self.bridge_cfg.relock().clone()
    }
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
    /// Port réellement ouvert (None si le serveur local est fermé).
    pub fn bound_port(&self) -> Option<u16> {
        *self.bound_port.relock()
    }
    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }
    pub fn media_status(&self) -> MediaStatus {
        self.media_status.relock().clone()
    }

    // ---------- actions (appelées par l'interface ; sauvegarde automatique) ----------
    fn save(&self) {
        let s = self.settings();
        if let Err(e) = config::save_settings(&self.dir, &s) {
            tracing::warn!("sauvegarde des paramètres impossible : {e}");
        }
        self.hub.set_features(self.features_snapshot()); // Stream Deck : état des touches à jour
    }

    fn update<F: FnOnce(&mut Settings)>(self: &Arc<Self>, f: F) {
        {
            let mut g = self.settings.relock();
            f(&mut g);
            // Au moins une plateforme active, plateforme préférée toujours active, identifiants Discord valides.
            *g = g.clone().sanitized();
        }
        self.save();
        self.sync_hotkeys();
        self.reapply();
    }

    pub fn start(self: &Arc<Self>) {
        self.hotkeys.install(Arc::downgrade(self));
        self.sync_hotkeys();
        self.reapply();
    }

    /// Enregistre auprès du système les raccourcis clavier des réglages.
    fn sync_hotkeys(&self) {
        self.hotkeys.set_bindings(crate::hotkeys::parse_bindings(&self.settings().hotkeys));
    }

    /// Raccourci d'une action (`None` ou vide = aucun). Une combinaison illisible est refusée.
    pub fn set_hotkey(self: &Arc<Self>, action: &str, combo: Option<crate::hotkeys::Combo>) {
        if !crate::hotkeys::is_action(action) {
            return;
        }
        self.update(|s| match combo {
            Some(c) => {
                s.hotkeys.insert(action.to_string(), c.to_string());
            }
            None => {
                s.hotkeys.remove(action);
            }
        });
    }

    pub fn set_hotkey_volume_step(self: &Arc<Self>, pct: u8) {
        self.update(|s| s.hotkey_volume_step = pct);
    }

    /// Relance la réconciliation (aussi utilisé par « Réessayer » après une erreur de port).
    pub fn reapply(self: &Arc<Self>) {
        let me = self.clone();
        self.rt.spawn(async move { me.apply().await });
    }

    pub fn set_running(self: &Arc<Self>, on: bool) {
        self.running.store(on, Ordering::SeqCst);
        self.reapply();
    }

    /// Une seule plateforme : elle devient la seule active (comportement historique « choix de la plateforme »).
    pub fn set_platform(self: &Arc<Self>, p: crate::config::Platform) {
        self.update(|s| {
            s.deezer_enabled = p == crate::config::Platform::Deezer;
            s.spotify_enabled = p == crate::config::Platform::Spotify;
            s.youtube_enabled = p == crate::config::Platform::Youtube;
            s.twitch_enabled = p == crate::config::Platform::Twitch;
            s.local_enabled = p == crate::config::Platform::Local;
            s.platform = p;
        });
    }

    /// Active / désactive une plateforme (plusieurs peuvent l'être en même temps). Refusé (`false`) si c'était la dernière active.
    /// Appliqué tout de suite : source recalculée, extension / mod / Discord prévenus, sauvegardé.
    pub fn set_platform_enabled(self: &Arc<Self>, p: crate::config::Platform, on: bool) -> bool {
        let cur = self.settings();
        if !on && cur.platform_allowed(p) && cur.active_platforms().len() <= 1 {
            return false;
        }
        use crate::config::Platform;
        self.update(|s| {
            match p {
                Platform::Deezer => s.deezer_enabled = on,
                Platform::Spotify => s.spotify_enabled = on,
                Platform::Youtube => s.youtube_enabled = on,
                Platform::Twitch => s.twitch_enabled = on,
                Platform::Local => s.local_enabled = on,
            }
            if on && !s.platform_allowed(s.platform) {
                s.platform = p;
            }
        });
        true
    }

    /// Coche / décoche un choix de « Plateformes musicales ». Cocher une version de Spotify remplace l'autre. Refusé (`false`) si
    /// c'était la dernière plateforme active.
    pub fn set_choice(self: &Arc<Self>, c: crate::config::Choice, on: bool) -> bool {
        use crate::config::{Choice, Platform};
        if matches!(c, Choice::SpotifyWeb | Choice::SpotifyApp) {
            let now = c.is_on(&self.settings());
            if on {
                self.update(|s| s.spotify_official = c == Choice::SpotifyApp);
                return self.set_platform_enabled(Platform::Spotify, true);
            }
            if !now {
                return true; // déjà décoché : l'autre version n'est pas touchée
            }
            if !self.set_platform_enabled(Platform::Spotify, false) {
                return false;
            }
            self.update(|s| s.spotify_official = false);
            return true;
        }
        self.set_platform_enabled(c.platform(), on)
    }

    /// Une plateforme est-elle activée dans « Fonctionnalités » / le tableau de bord ?
    pub fn platform_enabled(&self, p: crate::config::Platform) -> bool {
        self.settings().platform_allowed(p)
    }

    pub fn set_feature(self: &Arc<Self>, f: Feature, on: bool) {
        self.update(|s| match f {
            Feature::Discord => s.discord_enabled = on,
            Feature::Minecraft => s.minecraft_enabled = on,
            Feature::Overlay => s.overlay_enabled = on,
            Feature::Taskbar => s.taskbar_enabled = on,
            Feature::Youtube => s.youtube_enabled = on,
            Feature::Twitch => s.twitch_enabled = on,
            Feature::Stream => s.stream_enabled = on,
        });
    }

    /// Réglages d'apparence de l'overlay : sauvegardés tout de suite, sans toucher aux autres services.
    pub fn update_overlay<F: FnOnce(&mut Settings)>(&self, f: F) {
        let before = self.settings();
        let mut after = before.clone();
        f(&mut after);
        let after = after.sanitized();
        if after != before {
            *self.stream_style.relock() = after.stream_style.clone();
            *self.settings.relock() = after;
            self.save();
        }
    }

    /// Fournie par l'interface au démarrage (nécessaire à SMTC sous Windows) : relance la réconciliation.
    pub fn window_handle(&self) -> Option<usize> {
        *self.hwnd.relock()
    }

    pub fn set_window_handle(self: &Arc<Self>, hwnd: usize) {
        *self.hwnd.relock() = Some(hwnd);
        self.reapply();
    }

    /// Tests : remplace le service de paroles par un faux.
    pub fn set_lyrics_fetcher(&self, f: crate::lyrics::Fetcher) {
        *self.lyrics_fetcher.relock() = Some(f);
    }

    /// Tests : remplace la session système par un faux récepteur.
    pub fn set_media_factory(&self, f: SinkFactory) {
        *self.media_override.relock() = Some(f);
    }

    pub fn set_autostart_services(self: &Arc<Self>, on: bool) {
        self.update(|s| s.autostart_services = on);
    }

    /// Télécharge, vérifie et installe la mise à jour annoncée (en arrière-plan ; l'état est dans `updater.status()`).
    pub fn install_update(self: &Arc<Self>, m: crate::update::Manifest) {
        let me = self.clone();
        self.rt.spawn(async move {
            if let Err(e) = me.updater.install(&m).await {
                tracing::warn!("mise à jour : {e}");
            }
        });
    }

    /// Recherche l'annonce puis installe la version publiée (bouton de la fenêtre « version trop ancienne »).
    pub fn update_now(self: &Arc<Self>) {
        let me = self.clone();
        self.rt.spawn(async move {
            if let crate::update::Status::Available(m) = me.updater.check().await
                && let Err(e) = me.updater.install(&m).await
            {
                tracing::warn!("mise à jour : {e}");
            }
        });
    }

    /// Recherche immédiate d'une mise à jour.
    pub fn check_update_now(self: &Arc<Self>) {
        let me = self.clone();
        self.rt.spawn(async move {
            me.updater.check().await;
        });
    }

    /// L'onglet Spotify du menu Playlists est-il proposé ? Compte relié par l'API officielle et abonnement qui n'est pas connu comme gratuit.
    pub fn spotify_playlists_available(&self) -> bool {
        let s = self.settings();
        s.spotify_official && crate::spotify_api::valid_client_id(&s.spotify_client_id) && self.spotify.has_account() && self.spotify.premium() != Some(false)
    }

    /// Charge les playlists du compte Spotify (en arrière-plan ; `force` pour recharger).
    pub fn spotify_load_playlists(&self, force: bool) {
        self.spotify.load_playlists(&self.rt, force);
    }

    pub fn spotify_load_tracks(&self, id: &str, force: bool) {
        self.spotify.load_tracks(&self.rt, id, force);
    }

    pub fn spotify_load_queue(&self, force: bool) {
        self.spotify.load_queue(&self.rt, force);
    }

    /// Lance une playlist Spotify (à partir d'un titre, ou en aléatoire).
    /// Mode aléatoire de la source en cours : `None` si la plateforme n'en a pas, sinon son état (`None` : inconnu).
    pub fn shuffle_of(&self, state: &serde_json::Value) -> Option<Option<bool>> {
        match crate::config::Platform::of_state(state) {
            crate::config::Platform::Local => Some(Some(self.local.view().settings.shuffle)),
            crate::config::Platform::Deezer | crate::config::Platform::Spotify => Some(state.get("shuffle").and_then(serde_json::Value::as_bool)),
            _ => None,
        }
    }

    /// Active ou coupe le mode aléatoire de la plateforme en cours.
    pub fn toggle_shuffle(&self) -> Result<(), &'static str> {
        let state = self.hub.last_state().unwrap_or(serde_json::Value::Null);
        match (crate::config::Platform::of_state(&state), self.shuffle_of(&state)) {
            (crate::config::Platform::Local, Some(on)) => {
                self.local.set_shuffle(!on.unwrap_or(false));
                Ok(())
            }
            (_, Some(on)) => {
                let mut cmd = serde_json::json!({ "action": "shuffle" });
                if let Some(on) = on {
                    cmd["on"] = serde_json::json!(!on);
                }
                self.hub.command_from_gui(cmd)
            }
            (_, None) => Err(crate::i18n::ts("Pas de mode aléatoire sur cette plateforme")),
        }
    }

    /// Le titre qui suit celui en cours, quand la plateforme donne sa liste de lecture (fichiers locaux, Deezer, Spotify
    /// avec le compte relié). La demande de la liste elle-même est à la charge de l'appelant.
    pub fn up_next(&self, state: &serde_json::Value) -> Option<UpNext> {
        use crate::config::Platform;
        let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let title = text(state, "title");
        match Platform::of_state(state) {
            Platform::Local => {
                let view = self.local.view();
                let (title, artist) = view.upcoming.first()?.clone();
                let cover = view.upcoming_paths.first().and_then(|p| self.covers.url(p));
                Some(UpNext { title, artist, cover })
            }
            Platform::Deezer => {
                let next = following(self.hub.gui_tracks("0")?.as_array()?, &title)?.clone();
                Some(UpNext { title: text(&next, "title"), artist: text(&next, "artist"), cover: Some(text(&next, "cover")).filter(|c| !c.is_empty()) })
            }
            Platform::Spotify if self.spotify_playlists_available() => match self.spotify.queue()? {
                crate::spotify_api::TrackList::Ready(v) => v.into_iter().find(|t| t.title != title).map(|t| UpNext { title: t.title, artist: t.artist, cover: t.image }),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn spotify_play_playlist(&self, playlist: &str, track: Option<&str>, shuffle: bool) {
        self.spotify.play_playlist(&self.rt, playlist, track, shuffle);
    }

    pub fn set_spotify_official(self: &Arc<Self>, on: bool) {
        self.update(|s| s.spotify_official = on);
    }

    pub fn set_spotify_client_id(self: &Arc<Self>, id: &str) {
        let id = id.trim().to_string();
        self.update(|s| s.spotify_client_id = id);
    }

    /// Ouvre la page de connexion Spotify dans le navigateur ; le retour est traité en arrière-plan.
    pub fn spotify_connect(self: &Arc<Self>) {
        let id = self.settings().spotify_client_id;
        self.spotify.connect_in_background(&self.rt, id);
    }

    /// Oublie le compte Spotify (jetons effacés) et revient à la page web pour Spotify.
    pub fn spotify_disconnect(self: &Arc<Self>) {
        self.spotify.disconnect();
        self.reapply();
    }

    pub fn set_phonebox(self: &Arc<Self>, on: bool) {
        self.update(|s| s.phonebox_enabled = on);
    }

    pub fn set_stream_port(self: &Arc<Self>, port: u16) {
        self.update(|s| s.stream_port = port);
    }

    /// État du serveur de l'overlay stream (pour l'affichage).
    pub fn stream_status(&self) -> StreamStatus {
        self.stream_status.relock().clone()
    }

    pub fn set_notify_updates(self: &Arc<Self>, on: bool) {
        self.update(|s| s.notify_updates = on);
    }

    pub fn set_extension_dir(self: &Arc<Self>, dir: Option<String>) {
        self.update(|s| s.extension_dir = dir);
    }

    pub fn set_check_updates(self: &Arc<Self>, on: bool) {
        self.update(|s| s.check_updates = on);
    }

    pub fn set_launch_with_windows(self: &Arc<Self>, on: bool) -> Result<(), String> {
        autostart::set(on)?;
        self.update(|s| s.launch_with_windows = on);
        Ok(())
    }

    pub fn set_discord_client_id(self: &Arc<Self>, id: String) {
        let id = id.trim().to_string();
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return;
        }
        self.update(|s| s.discord_client_id = id);
    }

    /// Identifiant Discord propre à une plateforme (vide = utiliser l'identifiant principal). Sans effet pour Deezer.
    pub fn set_discord_client_id_for(self: &Arc<Self>, p: crate::config::Platform, id: String) {
        use crate::config::Platform;
        let id = id.trim().to_string();
        if !id.bytes().all(|b| b.is_ascii_digit()) {
            return;
        }
        self.update(|s| match p {
            Platform::Deezer => {}
            Platform::Spotify => s.discord_client_id_spotify = id,
            Platform::Youtube => s.discord_client_id_youtube = id,
            Platform::Twitch => s.discord_client_id_twitch = id,
            Platform::Local => s.discord_client_id_local = id,
        });
    }

    pub fn set_activity_type(self: &Arc<Self>, t: u8) {
        self.update(|s| {
            s.discord_activity_type = t;
            s.discord_activity_types.clear(); // le choix global redevient valable pour toutes les plateformes
        });
    }

    /// Type d'activité Discord d'UNE plateforme (0 Joue à, 2 Écoute, 3 Regarde).
    pub fn set_activity_type_for(self: &Arc<Self>, p: crate::config::Platform, t: u8) {
        if matches!(t, 0 | 2 | 3) {
            self.update(|s| {
                s.discord_activity_types.insert(p.id().to_string(), t);
            });
        }
    }

    /// Textes des lignes du statut Discord ; appliqués tout de suite au statut affiché.
    pub fn set_discord_lines(self: &Arc<Self>, lines: crate::discord::LineTemplates) {
        self.update(|s| s.discord_lines = lines.sanitized());
    }

    pub fn set_discord_show_paused(self: &Arc<Self>, on: bool) {
        self.update(|s| s.discord_show_paused = on);
    }

    pub fn set_bridge_port(self: &Arc<Self>, port: u16) -> Result<(), String> {
        if port < 1024 {
            return Err("le port doit être ≥ 1024".into());
        }
        let cfg = {
            let mut b = self.bridge_cfg.relock();
            b.port = port;
            b.clone()
        };
        config::save_bridge(&self.dir, &cfg).map_err(|e| e.to_string())?;
        self.reapply();
        Ok(())
    }

    /// Nouveau jeton : les clients connectés sont déconnectés ; le mod le relit seul, l'extension doit le recoller.
    pub fn regenerate_token(self: &Arc<Self>) -> Result<(), String> {
        let cfg = {
            let mut b = self.bridge_cfg.relock();
            b.token = config::random_token(24);
            b.clone()
        };
        config::save_bridge(&self.dir, &cfg).map_err(|e| e.to_string())?;
        self.reapply();
        Ok(())
    }

    /// Arrêt propre : coupe tout (statut Discord vidé, connexions fermées, port libéré).
    pub async fn shutdown(self: &Arc<Self>) {
        self.running.store(false, Ordering::SeqCst);
        self.local.shutdown();
        self.global.shutdown().await;
        self.clone().apply().await;
        tokio::time::sleep(std::time::Duration::from_millis(400)).await; // laisse partir l'effacement Discord
    }

    // ---------- réconciliation : l'état réel des tâches suit les interrupteurs ----------
    async fn apply(self: Arc<Self>) {
        let mut svc = self.svc.lock().await;
        let s = self.settings();
        let flags = Flags {
            running: self.is_running(),
            deezer: true,
            minecraft: s.minecraft_enabled,
            discord: s.discord_enabled,
            sync: true,
        };
        self.visualizer.set_active(s.visualizer_wanted());
        self.hub.set_flags(flags);
        self.hub.set_active(&s.active_platforms(), s.platform);

        // Serveur local du bridge : seulement si Deezer ou Minecraft est actif.
        let bc = self.bridge_cfg();
        let key = (bc.port, bc.token.clone());
        let want_bridge = flags.deezer_on() || flags.minecraft_on();
        if let Some(b) = &svc.bridge
            && (!want_bridge || b.key != key) {
                let key_changed = b.key != key;
                let b = svc.bridge.take().unwrap();
                b.task.abort();
                let _ = b.task.await; // attend la libération réelle du port
                *self.bound_port.relock() = None;
                if key_changed {
                    self.hub.disconnect_all();
                }
            }
        if want_bridge && svc.bridge.is_none() {
            match bridge::bind(bc.port).await {
                Ok(l) => {
                    let port = l.local_addr().map(|a| a.port()).unwrap_or(bc.port);
                    *self.bound_port.relock() = Some(port);
                    self.hub.set_bridge_error(None);
                    tracing::info!("serveur local démarré : ws://127.0.0.1:{port} (local uniquement)");
                    let task = tokio::spawn(bridge::serve(self.hub.clone(), l, bc.token.clone()));
                    svc.bridge = Some(BridgeRun { key, task });
                }
                Err(e) => {
                    let msg = if e.kind() == std::io::ErrorKind::AddrInUse {
                        format!("le port {} est déjà utilisé (autre instance, ou ancien bridge Node encore lancé ?)", bc.port)
                    } else {
                        format!("impossible d'ouvrir le port {} : {e}", bc.port)
                    };
                    tracing::error!("{msg}");
                    self.hub.set_bridge_error(Some(msg));
                }
            }
        } else if !want_bridge {
            self.hub.set_bridge_error(None);
        }

        // Discord : une connexion par application Discord utile (une par plateforme active), toutes ouvertes en même temps.
        // Changer de source ne coupe donc plus rien (Discord mettait plusieurs secondes à accepter une nouvelle connexion) :
        // seule la connexion qui porte le statut change. Elles n'existent que si la fonctionnalité est active.
        let want_discord = flags.discord_on();
        let atype = s.discord_activity_type; // repli ; le type de chaque plateforme est fixé par le groupe (set_types)
        let ids: Vec<(String, String)> =
            self.hub.view().active.iter().map(|p| (p.label().to_string(), s.discord_id_for(*p).to_string())).collect();
        if svc.presenter.as_ref().is_some() && !want_discord {
            if let Some(f) = svc.feed.take() {
                f.abort();
            }
            svc.presenter = None;
            svc.pool.sync(Vec::new(), |_| unreachable!()); // ferme toutes les connexions (statut vidé)
            tracing::info!("Discord arrêté");
        }
        if want_discord {
            if svc.presenter.is_none() {
                svc.presenter = Some(PresenterRun { presenter: discord::Presenter::pooled(svc.pool.clone()) });
                tracing::info!("Discord démarré");
            }
            let hub = self.hub.clone();
            let connector = self.connector.clone();
            svc.pool.set_types(crate::config::Platform::ALL.iter().map(|p| (p.label().to_string(), s.activity_type_for(*p))).collect());
            svc.pool.set_lines(s.discord_lines.clone());
            self.show_paused.store(s.discord_show_paused, std::sync::atomic::Ordering::Relaxed);
            svc.pool.sync(ids, |id| match &connector {
                Some(c) => presence::spawn(hub.clone(), c.clone(), atype),
                None => discord::start(hub.clone(), id.to_string(), atype),
            });
        }

        // Lecteur intégré : branché sur le hub seulement quand la plateforme « Fichier local » est activée.
        self.local.enable(flags.running && s.local_enabled);

        // Spotify officiel : actif seulement si l'option est cochée ET qu'un compte est relié ; sinon la page web reste la source.
        let want_api = flags.running && s.spotify_official && self.spotify.has_account() && crate::spotify_api::valid_client_id(&s.spotify_client_id);
        if want_api {
            if !self.spotify.running_for(&s.spotify_client_id) {
                self.spotify.start(&s.spotify_client_id);
            }
            let (link, rt) = (self.spotify.clone(), self.rt.clone());
            self.hub.set_spotify_api(true, Some(Arc::new(move |id, cmd| link.command(&rt, id, cmd))));
        } else {
            self.hub.set_spotify_api(false, None);
            if self.spotify.running() {
                self.spotify.stop();
            }
        }

        // Overlay pour les streams : le serveur local n'existe que si la fonctionnalité est active.
        *self.stream_style.relock() = s.stream_style.clone();
        let want_stream = flags.running && s.stream_enabled;
        if svc.stream.as_ref().is_some_and(|(p, _)| !want_stream || *p != s.stream_port) {
            let (_, t) = svc.stream.take().unwrap();
            t.abort();
            let _ = t.await; // attend la libération réelle du port
            *self.stream_status.relock() = StreamStatus::Off;
            tracing::info!("overlay stream arrêté");
        }
        if want_stream && svc.stream.is_none() {
            if s.stream_port == bc.port {
                let msg = format!("le port {} est déjà celui du serveur de l'extension : choisis-en un autre", s.stream_port);
                tracing::error!("overlay stream : {msg}");
                *self.stream_status.relock() = StreamStatus::Failed(msg);
            } else {
                match crate::stream::bind(s.stream_port).await {
                    Ok(l) => {
                        let port = l.local_addr().map(|a| a.port()).unwrap_or(s.stream_port);
                        tracing::info!("overlay stream : {} (local uniquement)", crate::stream::url(port));
                        svc.stream = Some((s.stream_port, tokio::spawn(crate::stream::serve(self.hub.clone(), l, self.stream_style.clone()))));
                        *self.stream_status.relock() = StreamStatus::On(port);
                    }
                    Err(e) => {
                        let msg = if e.kind() == std::io::ErrorKind::AddrInUse {
                            format!("le port {} est déjà utilisé par une autre application", s.stream_port)
                        } else {
                            format!("impossible d'ouvrir le port {} : {e}", s.stream_port)
                        };
                        tracing::error!("overlay stream : {msg}");
                        *self.stream_status.relock() = StreamStatus::Failed(msg);
                    }
                }
            }
        }
        if !want_stream && !matches!(*self.stream_status.relock(), StreamStatus::Off) {
            *self.stream_status.relock() = StreamStatus::Off;
        }

        // Intégration multimédia du système : le thread/la session n'existent que si la fonctionnalité est active.
        let hwnd = *self.hwnd.relock();
        let want_media = flags.running && s.taskbar_enabled && (!cfg!(windows) || hwnd.is_some());
        if svc.media.as_ref().is_some_and(|(k, _)| !want_media || *k != hwnd) {
            let (_, h) = svc.media.take().unwrap();
            let _ = tokio::task::spawn_blocking(move || h.stop()).await;
            *self.media_status.relock() = MediaStatus::Off;
        }
        if want_media && svc.media.is_none() {
            let factory = self.media_override.relock().clone().unwrap_or_else(|| media::system_factory(hwnd));
            svc.media = Some((hwnd, media::spawn(self.hub.clone(), factory, self.media_status.clone())));
        }

        // Paroles : toujours actives tant que les services tournent (plus d'interrupteur).
        let want_lyrics = flags.running;
        if !want_lyrics {
            if let Some(h) = svc.lyrics.take() {
                h.abort();
                self.hub.set_lyrics(None);
                tracing::info!("paroles arrêtées");
            }
        } else if svc.lyrics.is_none() {
            let f = self.lyrics_fetcher.relock().clone().unwrap_or_else(crate::lyrics::lrclib_fetcher);
            svc.lyrics = Some(crate::lyrics::spawn(&self.hub, f, self.lyrics_store.clone()));
            tracing::info!("paroles activées");
        }

        let want_phonebox = flags.running && s.phonebox_enabled;
        if !want_phonebox {
            if let Some(h) = svc.phonebox.take() {
                h.abort();
            }
        } else if svc.phonebox.is_none() {
            svc.phonebox = Some(crate::phonebox::spawn(Arc::downgrade(&self), crate::phonebox::DEFAULT_URL));
        }

        // Synchronisation Deezer → Discord.
        let want_feed = svc.presenter.is_some() && flags.sync_on();
        if !want_feed {
            if let Some(f) = svc.feed.take() {
                f.abort();
                if let Some(p) = &svc.presenter {
                    p.presenter.clear(); // plus de transmission : on ne laisse pas un ancien statut affiché
                }
                tracing::info!("synchronisation Discord arrêtée");
            }
        } else if svc.feed.is_none() {
            let p = svc.presenter.as_ref().unwrap().presenter.clone();
            svc.feed = Some(feed::spawn(&self.hub, p, self.show_paused.clone()));
            tracing::info!("synchronisation Discord démarrée");
        }
    }
}


/// Options à interrupteur de l'overlay (identifiant, valeur) : toutes celles qu'on peut activer / désactiver.
pub fn overlay_options(o: &crate::config::OverlayConfig) -> [(&'static str, bool); 12] {
    [
        ("animations", o.animations),
        ("only_when_playing", o.only_when_playing),
        ("show_cover", o.show_cover),
        ("show_title", o.show_title),
        ("show_artist", o.show_artist),
        ("show_album", o.show_album),
        ("show_progress", o.show_progress),
        ("show_buttons", o.show_buttons),
        ("show_service", o.show_service),
        ("show_lyrics", o.show_lyrics),
        ("clickable", o.clickable),
        ("drag_anywhere", o.drag_anywhere),
    ]
}

fn set_overlay_option(o: &mut crate::config::OverlayConfig, key: &str, on: bool) {
    match key {
        "animations" => o.animations = on,
        "only_when_playing" => o.only_when_playing = on,
        "show_cover" => o.show_cover = on,
        "show_title" => o.show_title = on,
        "show_artist" => o.show_artist = on,
        "show_album" => o.show_album = on,
        "show_progress" => o.show_progress = on,
        "show_buttons" => o.show_buttons = on,
        "show_service" => o.show_service = on,
        "show_lyrics" => o.show_lyrics = on,
        "clickable" => o.clickable = on,
        "drag_anywhere" => o.drag_anywhere = on,
        _ => {}
    }
}

#[cfg(test)]
mod up_next_tests {
    #[test]
    fn the_next_track_is_the_one_after_the_current_title() {
        let list = [serde_json::json!({"title": "A"}), serde_json::json!({"title": "B"})];
        assert_eq!(super::following(&list, "A"), Some(&list[1]));
        assert_eq!(super::following(&list, "B"), None, "dernier titre : rien à suivre");
        assert_eq!(super::following(&list, "Z"), None, "titre absent de la liste : on n'invente rien");
    }
}
