//! Raccourcis clavier GLOBAUX (fonctionnent même quand une autre application a le focus).
//!
//! - `Combo` : une combinaison (« Ctrl+Alt+P »), lue / écrite sous forme de texte (c'est ce qui est sauvegardé).
//! - `actions()` : toutes les actions assignables (lecture, volume, interrupteurs, options de l'overlay…). Aucune n'a de
//!   raccourci par défaut : l'utilisateur les attribue dans Paramètres.
//! - `HotkeyService` : enregistre les raccourcis auprès du système. Windows : `RegisterHotKey` dans un thread dédié avec
//!   sa boucle de messages. Ailleurs : simulation (tests) — aucune capture globale n'est faite.
//! - Un raccourci déjà pris par une autre application (ou en doublon) est signalé dans l'interface, sans bloquer les autres.

use crate::manager::Manager;
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

pub const MOD_ALT: u8 = 1;
pub const MOD_CTRL: u8 = 2;
pub const MOD_SHIFT: u8 = 4;
pub const MOD_WIN: u8 = 8;

/// Pas de recherche (avance / retour) en secondes.
pub const SEEK_STEP_S: f64 = 10.0;
/// Pas de taille et d'opacité de l'overlay.
pub const OVERLAY_STEP: f32 = 0.05;

/// Touches acceptées : (nom, code de touche virtuelle Windows). Les noms sont ceux d'egui (`Key::name`).
const KEYS: &[(&str, u32)] = &[
    ("A", 0x41), ("B", 0x42), ("C", 0x43), ("D", 0x44), ("E", 0x45), ("F", 0x46), ("G", 0x47), ("H", 0x48), ("I", 0x49),
    ("J", 0x4A), ("K", 0x4B), ("L", 0x4C), ("M", 0x4D), ("N", 0x4E), ("O", 0x4F), ("P", 0x50), ("Q", 0x51), ("R", 0x52),
    ("S", 0x53), ("T", 0x54), ("U", 0x55), ("V", 0x56), ("W", 0x57), ("X", 0x58), ("Y", 0x59), ("Z", 0x5A),
    ("0", 0x30), ("1", 0x31), ("2", 0x32), ("3", 0x33), ("4", 0x34), ("5", 0x35), ("6", 0x36), ("7", 0x37), ("8", 0x38), ("9", 0x39),
    ("F1", 0x70), ("F2", 0x71), ("F3", 0x72), ("F4", 0x73), ("F5", 0x74), ("F6", 0x75), ("F7", 0x76), ("F8", 0x77),
    ("F9", 0x78), ("F10", 0x79), ("F11", 0x7A), ("F12", 0x7B), ("F13", 0x7C), ("F14", 0x7D), ("F15", 0x7E), ("F16", 0x7F),
    ("F17", 0x80), ("F18", 0x81), ("F19", 0x82), ("F20", 0x83), ("F21", 0x84), ("F22", 0x85), ("F23", 0x86), ("F24", 0x87),
    ("Up", 0x26), ("Down", 0x28), ("Left", 0x25), ("Right", 0x27),
    ("Space", 0x20), ("Enter", 0x0D), ("Tab", 0x09), ("Backspace", 0x08),
    ("Home", 0x24), ("End", 0x23), ("PageUp", 0x21), ("PageDown", 0x22), ("Insert", 0x2D), ("Delete", 0x2E),
    ("Comma", 0xBC), ("Period", 0xBE), ("Minus", 0xBD), ("Equals", 0xBB), ("Semicolon", 0xBA), ("Slash", 0xBF),
    ("Backslash", 0xDC), ("OpenBracket", 0xDB), ("CloseBracket", 0xDD), ("Quote", 0xDE), ("Backtick", 0xC0),
];

/// Une combinaison de touches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Combo {
    pub mods: u8,
    key: &'static str,
}

impl Combo {
    /// Combinaison depuis un nom de touche (egui) et des modificateurs ; `None` si la touche n'est pas gérée ou si la
    /// combinaison est dangereuse (une lettre / un chiffre / une touche d'édition seule volerait la frappe partout).
    pub fn new(mods: u8, key: &str) -> Option<Combo> {
        let (k, _) = KEYS.iter().find(|(n, _)| n.eq_ignore_ascii_case(key))?;
        let is_fn = k.starts_with('F') && k.len() > 1 && k[1..].bytes().all(|b| b.is_ascii_digit());
        if mods & (MOD_ALT | MOD_CTRL | MOD_WIN) == 0 && !is_fn {
            return None; // sans Ctrl / Alt / Win (Maj seul ne suffit pas) : seules les touches F… sont permises
        }
        Some(Combo { mods, key: k })
    }

    /// Lit « Ctrl+Alt+P » (insensible à la casse, ordre libre, « Control » / « Windows » acceptés).
    pub fn parse(text: &str) -> Option<Combo> {
        let mut mods = 0u8;
        let mut key = None;
        for part in text.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => mods |= MOD_CTRL,
                "alt" => mods |= MOD_ALT,
                "shift" | "maj" => mods |= MOD_SHIFT,
                "win" | "windows" | "super" => mods |= MOD_WIN,
                "" => return None,
                _ => {
                    if key.is_some() {
                        return None;
                    }
                    key = Some(part);
                }
            }
        }
        Combo::new(mods, key?)
    }

    pub fn vk(&self) -> u32 {
        KEYS.iter().find(|(n, _)| *n == self.key).map(|(_, v)| *v).unwrap_or(0)
    }

    pub fn key_name(&self) -> &'static str {
        self.key
    }
}

impl std::fmt::Display for Combo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (m, n) in [(MOD_CTRL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Win")] {
            if self.mods & m != 0 {
                write!(f, "{n}+")?;
            }
        }
        write!(f, "{}", self.key)
    }
}

/// Action assignable à un raccourci.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionDef {
    pub id: String,
    pub label: String,
    pub group: &'static str,
}

pub const GROUP_MEDIA: &str = "Contrôle de la lecture";
pub const GROUP_SERVICES: &str = "Interrupteurs : fonctionnalités et plateformes (chaque appui active / désactive)";
pub const GROUP_OPTIONS: &str = "Interrupteurs : options de l'overlay (chaque appui active / désactive)";
pub const GROUP_OVERLAY: &str = "Réglages de l'overlay";
pub const GROUP_APP: &str = "Application";

/// Libellés des options à interrupteur de l'overlay (même ordre que `manager::overlay_options`).
pub fn option_label(key: &str) -> &'static str {
    match key {
        "animations" => "Animations",
        "only_when_playing" => "Afficher seulement pendant la lecture",
        "show_cover" => "Pochette",
        "show_title" => "Titre",
        "show_artist" => "Artiste",
        "show_album" => "Album",
        "show_progress" => "Barre de progression",
        "show_buttons" => "Boutons",
        "show_service" => "Nom de la plateforme",
        "show_lyrics" => "Paroles",
        "clickable" => "Overlay cliquable",
        "drag_anywhere" => "Déplacer en maintenant le clic gauche",
        _ => "",
    }
}

/// Toutes les actions, dans l'ordre d'affichage.
pub fn actions() -> Vec<ActionDef> {
    let mut v = Vec::new();
    let mut add = |id: &str, label: &str, group: &'static str| v.push(ActionDef { id: id.into(), label: label.into(), group });
    add("play_pause", "Lecture / pause", GROUP_MEDIA);
    add("next", "Titre suivant", GROUP_MEDIA);
    add("prev", "Titre précédent", GROUP_MEDIA);
    add("seek_forward", "Avancer de 10 secondes", GROUP_MEDIA);
    add("seek_back", "Reculer de 10 secondes", GROUP_MEDIA);
    add("volume_up", "Volume +", GROUP_MEDIA);
    add("volume_down", "Volume −", GROUP_MEDIA);
    add("mute", "Couper / rétablir le son", GROUP_MEDIA);
    for (id, label) in [
        ("discord", "Statut Discord"),
        ("overlay", "Overlay musical"),
        ("minecraft", "Mod Minecraft"),
        ("lyrics", "Paroles"),
        ("taskbar", "Barre des tâches"),
        ("stream", "Overlay stream (OBS)"),
    ] {
        add(&format!("feature_{id}"), label, GROUP_SERVICES);
    }
    for p in crate::config::Platform::ALL {
        add(&format!("platform_{}", p.id()), p.label(), GROUP_SERVICES);
    }
    for (k, _) in crate::manager::overlay_options(&crate::config::OverlayConfig::default()) {
        add(&format!("option_{k}"), option_label(k), GROUP_OPTIONS);
    }
    add("overlay_scale_up", "Overlay : plus grand", GROUP_OVERLAY);
    add("overlay_scale_down", "Overlay : plus petit", GROUP_OVERLAY);
    add("overlay_opacity_up", "Overlay : plus opaque", GROUP_OVERLAY);
    add("overlay_opacity_down", "Overlay : plus transparent", GROUP_OVERLAY);
    add("overlay_style_next", "Overlay : style suivant", GROUP_OVERLAY);
    add("overlay_style_prev", "Overlay : style précédent", GROUP_OVERLAY);
    add("overlay_move", "Overlay : déplacer (mode déplacement)", GROUP_OVERLAY);
    add("open_playlists", "Ouvrir le menu des playlists", GROUP_APP);
    v
}

pub fn is_action(id: &str) -> bool {
    actions().iter().any(|a| a.id == id)
}

/// Raccourcis valides (identifiant d'action connu, combinaison lisible), triés par identifiant.
pub fn parse_bindings(map: &BTreeMap<String, String>) -> Vec<(String, Combo)> {
    map.iter().filter_map(|(id, t)| is_action(id).then(|| Combo::parse(t).map(|c| (id.clone(), c))).flatten()).collect()
}

/// Nettoie la table sauvegardée : actions inconnues et combinaisons illisibles retirées, texte remis en forme canonique.
pub fn sanitize(map: &mut BTreeMap<String, String>) {
    let ok: BTreeMap<String, String> = parse_bindings(map).into_iter().map(|(id, c)| (id, c.to_string())).collect();
    *map = ok;
}

/// État d'un raccourci.
#[derive(Debug, Clone, PartialEq)]
pub enum HotkeyState {
    Active,
    /// Refusé (déjà utilisé par une autre application ou par une autre action de Music Compagnon).
    Failed(String),
}

type Callback = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Default)]
struct Inner {
    wanted: Vec<(String, Combo)>,
    paused: bool,
    status: HashMap<String, HotkeyState>,
    callback: Option<Callback>,
    /// Raccourcis actuellement enregistrés (Windows : acceptés par le système ; ailleurs : simulation).
    registered: Vec<(String, Combo)>,
    #[cfg(windows)]
    thread: Option<platform::Handle>,
}

#[derive(Default)]
pub struct HotkeyService {
    inner: Mutex<Inner>,
    /// Volume avant « couper le son » (pour le rétablir).
    muted_from: Mutex<Option<f64>>,
    /// Dernier volume demandé (et quand) : des appuis rapprochés s'additionnent au lieu de repartir tous du volume affiché,
    /// qui n'est rafraîchi qu'environ une fois par seconde.
    volume_target: Mutex<Option<(f64, std::time::Instant)>>,
}

impl HotkeyService {
    pub fn status(&self) -> HashMap<String, HotkeyState> {
        self.inner.lock().unwrap().status.clone()
    }

    pub fn set_callback(&self, cb: Callback) {
        self.inner.lock().unwrap().callback = Some(cb);
    }

    /// Nouvelle liste de raccourcis voulus (remplace la précédente).
    pub fn set_bindings(&self, wanted: Vec<(String, Combo)>) {
        let mut g = self.inner.lock().unwrap();
        if g.wanted == wanted {
            return;
        }
        g.wanted = wanted;
        Self::sync(&mut g);
    }

    /// Suspend tous les raccourcis (pendant la saisie d'un nouveau : sinon le système avalerait la touche appuyée).
    pub fn set_paused(&self, paused: bool) {
        let mut g = self.inner.lock().unwrap();
        if g.paused == paused {
            return;
        }
        g.paused = paused;
        Self::sync(&mut g);
    }

    /// Doublons internes : seule la première action (ordre alphabétique) garde la combinaison.
    fn dedupe(wanted: &[(String, Combo)]) -> (Vec<(String, Combo)>, HashMap<String, HotkeyState>) {
        let mut seen: HashMap<Combo, String> = HashMap::new();
        let mut ok = Vec::new();
        let mut status = HashMap::new();
        for (id, c) in wanted {
            if let Some(first) = seen.get(c) {
                let label = actions().into_iter().find(|a| a.id == *first).map(|a| a.label).unwrap_or_default();
                status.insert(id.clone(), HotkeyState::Failed(format!("déjà utilisé par « {label} »")));
            } else {
                seen.insert(*c, id.clone());
                ok.push((id.clone(), *c));
            }
        }
        (ok, status)
    }

    /// Simule l'appui d'une combinaison (tests) ; renvoie l'action déclenchée.
    pub fn simulate(&self, combo: Combo) -> Option<String> {
        let (id, cb) = {
            let g = self.inner.lock().unwrap();
            (g.registered.iter().find(|(_, c)| *c == combo).map(|(i, _)| i.clone())?, g.callback.clone())
        };
        if let Some(cb) = cb {
            cb(&id);
        }
        Some(id)
    }

    pub fn registered(&self) -> Vec<(String, Combo)> {
        self.inner.lock().unwrap().registered.clone()
    }

    pub fn muted_from(&self) -> &Mutex<Option<f64>> {
        &self.muted_from
    }

    /// Volume de départ d'un pas : la cible demandée il y a moins de `VOLUME_TARGET_TTL`, sinon le volume affiché.
    pub fn volume_base(&self, shown: f64) -> f64 {
        match *self.volume_target.lock().unwrap() {
            Some((v, t)) if t.elapsed() < VOLUME_TARGET_TTL => v,
            _ => shown,
        }
    }

    pub fn remember_volume(&self, v: f64) {
        *self.volume_target.lock().unwrap() = Some((v, std::time::Instant::now()));
    }
}

#[cfg(not(windows))]
impl HotkeyService {
    fn sync(g: &mut Inner) {
        let (ok, mut status) = Self::dedupe(&g.wanted);
        g.registered = if g.paused { Vec::new() } else { ok.clone() };
        for (id, _) in ok {
            status.insert(id, HotkeyState::Active);
        }
        g.status = status;
    }
}

#[cfg(windows)]
impl HotkeyService {
    fn sync(g: &mut Inner) {
        let (ok, mut status) = Self::dedupe(&g.wanted);
        let list = if g.paused { Vec::new() } else { ok };
        if g.thread.is_none() {
            g.thread = Some(platform::spawn());
        }
        let h = g.thread.as_ref().unwrap();
        let results = h.register(list.clone());
        let mut done = Vec::new();
        for ((id, c), res) in list.into_iter().zip(results) {
            status.insert(
                id.clone(),
                match res {
                    Ok(()) => {
                        done.push((id, c));
                        HotkeyState::Active
                    }
                    Err(e) => HotkeyState::Failed(e),
                },
            );
        }
        g.registered = done;
        if g.paused {
            // en pause : on garde l'état précédent affiché (les raccourcis reviennent juste après la saisie)
            return;
        }
        g.status = status;
    }
}

#[cfg(windows)]
mod platform {
    //! Thread dédié : `RegisterHotKey` sans fenêtre (les messages `WM_HOTKEY` arrivent dans la file du thread).
    use super::{Combo, MOD_ALT, MOD_CTRL, MOD_SHIFT, MOD_WIN};
    use std::sync::mpsc;

    type Bool = i32;
    #[repr(C)]
    struct Msg {
        hwnd: isize,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: [i32; 2],
    }
    unsafe extern "system" {
        fn RegisterHotKey(hwnd: isize, id: i32, modifiers: u32, vk: u32) -> Bool;
        fn UnregisterHotKey(hwnd: isize, id: i32) -> Bool;
        fn GetMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32) -> Bool;
        fn PostThreadMessageW(thread: u32, msg: u32, wparam: usize, lparam: isize) -> Bool;
        fn GetCurrentThreadId() -> u32;
        fn GetLastError() -> u32;
    }
    const WM_HOTKEY: u32 = 0x0312;
    const WM_APP: u32 = 0x8000;
    const MOD_NOREPEAT: u32 = 0x4000;
    const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;

    pub struct Handle {
        thread_id: u32,
        tx: mpsc::Sender<Cmd>,
    }

    enum Cmd {
        Register(Vec<(String, Combo)>, mpsc::Sender<Vec<Result<(), String>>>),
    }

    pub fn spawn() -> Handle {
        let (tx, rx) = mpsc::channel::<Cmd>();
        let (id_tx, id_rx) = mpsc::channel::<u32>();
        std::thread::Builder::new()
            .name("raccourcis".into())
            .spawn(move || run(rx, id_tx))
            .expect("thread des raccourcis");
        let thread_id = id_rx.recv().unwrap_or(0);
        Handle { thread_id, tx }
    }

    impl Handle {
        /// Remplace tous les raccourcis ; renvoie un résultat par entrée.
        pub fn register(&self, list: Vec<(String, Combo)>) -> Vec<Result<(), String>> {
            let n = list.len();
            let (rtx, rrx) = mpsc::channel();
            if self.tx.send(Cmd::Register(list, rtx)).is_err() {
                return vec![Err("service des raccourcis arrêté".into()); n];
            }
            unsafe { PostThreadMessageW(self.thread_id, WM_APP, 0, 0) };
            rrx.recv_timeout(std::time::Duration::from_secs(3)).unwrap_or_else(|_| vec![Err("pas de réponse du système".into()); n])
        }
    }

    fn run(rx: mpsc::Receiver<Cmd>, id_tx: mpsc::Sender<u32>) {
        let mut active: Vec<(i32, String)> = Vec::new();
        unsafe {
            // Crée la file de messages du thread avant de publier son identifiant.
            let mut msg: Msg = std::mem::zeroed();
            PostThreadMessageW(GetCurrentThreadId(), WM_APP + 1, 0, 0);
            let _ = id_tx.send(GetCurrentThreadId());
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                match msg.message {
                    WM_APP => {
                        while let Ok(Cmd::Register(list, reply)) = rx.try_recv() {
                            for (id, _) in active.drain(..) {
                                UnregisterHotKey(0, id);
                            }
                            let mut out = Vec::new();
                            for (i, (name, c)) in list.iter().enumerate() {
                                let id = i as i32 + 1;
                                let mut m = MOD_NOREPEAT;
                                if c.mods & MOD_ALT != 0 { m |= 1 }
                                if c.mods & MOD_CTRL != 0 { m |= 2 }
                                if c.mods & MOD_SHIFT != 0 { m |= 4 }
                                if c.mods & MOD_WIN != 0 { m |= 8 }
                                if RegisterHotKey(0, id, m, c.vk()) != 0 {
                                    active.push((id, name.clone()));
                                    out.push(Ok(()));
                                } else if GetLastError() == ERROR_HOTKEY_ALREADY_REGISTERED {
                                    out.push(Err("déjà utilisé par une autre application".into()));
                                } else {
                                    out.push(Err("refusé par Windows".into()));
                                }
                            }
                            let _ = reply.send(out);
                        }
                    }
                    WM_HOTKEY => {
                        let id = msg.wparam as i32;
                        let name = active.iter().find(|(i, _)| *i == id).map(|(_, n)| n.clone());
                        if let Some(n) = name {
                            if let Some(f) = FIRE.get() {
                                f(&n);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Fonction appelée à chaque appui : installée une seule fois par `install_fire`.
    static FIRE: std::sync::OnceLock<Box<dyn Fn(&str) + Send + Sync>> = std::sync::OnceLock::new();

    pub fn install_fire(f: Box<dyn Fn(&str) + Send + Sync>) {
        let _ = FIRE.set(f);
    }
}

impl HotkeyService {
    /// Installe l'action à lancer quand un raccourci est pressé.
    pub fn install(self: &Arc<Self>, mgr: std::sync::Weak<Manager>) {
        let cb: Callback = Arc::new(move |id: &str| {
            if let Some(m) = mgr.upgrade()
                && let Err(e) = perform(&m, id) {
                    tracing::debug!("raccourci « {id} » : {e}");
                }
        });
        self.set_callback(cb.clone());
        #[cfg(windows)]
        {
            // Le rappel est capturé directement : le thread des raccourcis ne prend jamais le verrou du service
            // (il est tenu pendant un enregistrement qui attend justement la réponse de ce thread).
            platform::install_fire(Box::new(move |id| cb(id)));
        }
    }
}

fn state_f64(mgr: &Manager, key: &str) -> Option<f64> {
    mgr.hub.last_state().and_then(|s| s.get(key).and_then(|v| v.as_f64()))
}

fn cmd(mgr: &Manager, v: serde_json::Value) -> Result<(), String> {
    mgr.hub.command_from_gui(v).map_err(|e| e.to_string())
}

/// Durée pendant laquelle un volume demandé reste la référence des pas suivants (le temps que l'état affiché le rattrape).
const VOLUME_TARGET_TTL: std::time::Duration = std::time::Duration::from_millis(2500);

fn set_volume(mgr: &Manager, v: f64) -> Result<(), String> {
    let v = (v.clamp(0.0, 1.0) * 100.0).round() / 100.0; // pas de 0,45000000000000007 dans la commande
    mgr.hotkeys.remember_volume(v);
    cmd(mgr, json!({ "action": "volume", "value": v }))?;
    mgr.hub.flash_volume(); // l'overlay montre le volume qui change
    Ok(())
}

/// Exécute une action de raccourci (même chemin que le Stream Deck et l'interface).
pub fn perform(mgr: &Arc<Manager>, id: &str) -> Result<(), String> {
    let step = mgr.settings().hotkey_volume_step.clamp(1, 25) as f64 / 100.0;
    match id {
        "play_pause" => mgr.hub.toggle_from_gui().map_err(|e| e.to_string()),
        "next" => cmd(mgr, json!({ "action": "next" })),
        "prev" => cmd(mgr, json!({ "action": "prev" })),
        "seek_forward" | "seek_back" => {
            let pos = state_f64(mgr, "position").ok_or("rien en lecture")?;
            let dur = state_f64(mgr, "duration").filter(|d| *d > 0.0).ok_or("durée inconnue")?;
            let to = if id == "seek_forward" { pos + SEEK_STEP_S } else { pos - SEEK_STEP_S };
            cmd(mgr, json!({ "action": "seek", "seconds": to.clamp(0.0, (dur - 1.0).max(0.0)) }))
        }
        "volume_up" | "volume_down" => {
            let cur = mgr.hotkeys.volume_base(state_f64(mgr, "volume").ok_or("volume inconnu")?);
            *mgr.hotkeys.muted_from().lock().unwrap() = None;
            set_volume(mgr, if id == "volume_up" { cur + step } else { cur - step })
        }
        "mute" => {
            let cur = state_f64(mgr, "volume").ok_or("volume inconnu")?;
            let mut m = mgr.hotkeys.muted_from().lock().unwrap();
            match m.take() {
                Some(prev) if cur <= 0.001 => set_volume(mgr, prev),
                _ => {
                    if cur > 0.001 {
                        *m = Some(cur);
                    }
                    set_volume(mgr, 0.0)
                }
            }
        }
        "overlay_scale_up" | "overlay_scale_down" | "overlay_opacity_up" | "overlay_opacity_down" => {
            let d = if id.ends_with("_up") { OVERLAY_STEP } else { -OVERLAY_STEP };
            let key = if id.contains("scale") { "scale" } else { "opacity" };
            mgr.deck_op(&json!({ "op": "adjust", "key": key, "delta": d }))
        }
        "overlay_style_next" => mgr.deck_op(&json!({ "op": "style", "dir": 1 })),
        "overlay_style_prev" => mgr.deck_op(&json!({ "op": "style", "dir": -1 })),
        "overlay_move" => mgr.deck_op(&json!({ "op": "ui", "action": "move" })),
        "open_playlists" => mgr.deck_op(&json!({ "op": "ui", "action": "playlists" })),
        _ => {
            if let Some(f) = id.strip_prefix("feature_") {
                return mgr.set_feature_by_id(f, None);
            }
            if let Some(p) = id.strip_prefix("platform_") {
                return mgr.deck_op(&json!({ "op": "platform", "platform": p }));
            }
            if let Some(o) = id.strip_prefix("option_") {
                return mgr.deck_op(&json!({ "op": "option", "option": o }));
            }
            Err("action inconnue".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_volume_steps_add_up_instead_of_restarting_from_the_shown_volume() {
        let hk = HotkeyService::default();
        assert_eq!(hk.volume_base(0.5), 0.5, "aucune cible : volume affiché");
        hk.remember_volume(0.6);
        assert_eq!(hk.volume_base(0.5), 0.6, "cible récente : on repart d'elle, pas du volume affiché en retard");
    }

    #[test]
    fn combo_parse_and_format_round_trip() {
        let c = Combo::parse("alt+ctrl+p").unwrap();
        assert_eq!(c.to_string(), "Ctrl+Alt+P", "forme canonique : Ctrl, Alt, Shift, Win");
        assert_eq!(c.vk(), 0x50);
        assert_eq!(Combo::parse("Ctrl + Shift + F5").unwrap().to_string(), "Ctrl+Shift+F5");
        assert_eq!(Combo::parse("Windows+Left").unwrap().mods, MOD_WIN);
        assert_eq!(Combo::parse("F9").unwrap().to_string(), "F9", "une touche F seule est permise");
        assert_eq!(Combo::parse(&c.to_string()), Some(c));
    }

    #[test]
    fn dangerous_or_invalid_combos_are_refused() {
        assert!(Combo::parse("P").is_none(), "une lettre seule volerait la frappe partout");
        assert!(Combo::parse("Shift+P").is_none(), "Maj seul ne suffit pas");
        assert!(Combo::parse("Ctrl+Alt").is_none(), "pas de touche");
        assert!(Combo::parse("Ctrl+A+B").is_none(), "deux touches");
        assert!(Combo::parse("Ctrl+Nope").is_none());
        assert!(Combo::parse("").is_none() && Combo::parse("Ctrl+").is_none());
    }

    #[test]
    fn every_action_is_unique_and_performable_names() {
        let a = actions();
        let ids: std::collections::HashSet<_> = a.iter().map(|x| x.id.clone()).collect();
        assert_eq!(ids.len(), a.len(), "identifiants uniques");
        assert!(a.len() >= 35, "tout est modifiable : {} actions", a.len());
        assert!(a.iter().all(|x| !x.label.is_empty()));
        assert!(is_action("option_show_cover") && is_action("platform_twitch") && !is_action("option_"));
    }

    #[test]
    fn sanitize_drops_unknown_and_unreadable() {
        let mut m = BTreeMap::new();
        m.insert("next".to_string(), "ctrl+alt+right".to_string());
        m.insert("prev".to_string(), "oops".to_string());
        m.insert("fantome".to_string(), "Ctrl+Alt+F".to_string());
        sanitize(&mut m);
        assert_eq!(m.len(), 1);
        assert_eq!(m["next"], "Ctrl+Alt+Right");
    }

    #[test]
    fn duplicates_are_reported_not_registered() {
        let svc = HotkeyService::default();
        let c = Combo::parse("Ctrl+Alt+P").unwrap();
        svc.set_bindings(vec![("next".into(), c), ("play_pause".into(), c), ("prev".into(), Combo::parse("Ctrl+Alt+O").unwrap())]);
        let st = svc.status();
        assert_eq!(st["next"], HotkeyState::Active);
        assert!(matches!(&st["play_pause"], HotkeyState::Failed(m) if m.contains("déjà utilisé")), "{st:?}");
        assert_eq!(st["prev"], HotkeyState::Active);
        assert_eq!(svc.registered().len(), 2);
    }

    #[test]
    fn pause_unregisters_everything_and_resume_restores() {
        let svc = HotkeyService::default();
        svc.set_bindings(vec![("next".into(), Combo::parse("Ctrl+Alt+N").unwrap())]);
        assert_eq!(svc.registered().len(), 1);
        svc.set_paused(true);
        assert!(svc.registered().is_empty(), "pendant la saisie, plus aucun raccourci enregistré");
        svc.set_paused(false);
        assert_eq!(svc.registered().len(), 1);
    }
}
