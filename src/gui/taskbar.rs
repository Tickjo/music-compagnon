//! Widget de la barre des tâches Windows : une petite fenêtre transparente, sans bordure ni prise de focus, posée sur la
//! partie libre de la barre de chaque écran choisi (pochette, titre, artiste, commandes, progression, visualiseur), avec un
//! menu déroulant au clic et un volet « À suivre » à chaque nouveau titre. L'organisation s'inspire de FluentFlyout.
//!
//! - La fenêtre n'existe que si l'option est activée et que la barre est visible (masquée en plein écran / présentation,
//!   barre verticale ou masquée automatiquement).
//! - La barre des tâches est déclarée « propriétaire » de nos fenêtres : Windows les garde au-dessus d'elle.
//! - Ce fichier : placement (fonctions pures et testées) et vie des fenêtres ; `draw` : le widget et le volet ;
//!   `flyout` : le menu déroulant ; `win` et `icons` : les appels propres à Windows.

use super::covers::CoverSet;
use crate::config::{FlyoutPosition, Platform, TaskbarConfig, TaskbarSide, WheelVolume};
use crate::manager::Manager;
use crate::state::View;
use eframe::egui::{self, FontFamily, FontId, Pos2, Rect, Vec2, ViewportBuilder, ViewportId};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod draw;
mod flyout;
#[cfg(windows)]
mod icons;
#[cfg(windows)]
mod win;

/// Hauteur de référence du widget, en points (réduite proportionnellement si la barre est plus basse).
const H: f32 = 40.0;
const TITLE: &str = "Music Compagnon — Barre des tâches";
const FLYOUT_TITLE: &str = "Music Compagnon — Menu de la barre des tâches";
const CARD_TITLE: &str = "Music Compagnon — À suivre";
/// Espace entre le menu et le haut de la barre des tâches (pixels à 100 %).
const FLYOUT_GAP: i32 = 8;
/// Largeurs (points, à l'échelle 1) : widget complet, bande du visualiseur, un bouton, plus petit widget lisible.
const BASE_W: f32 = 290.0;
pub const VIZ_W: f32 = 56.0;
const BUTTON_W: f32 = 28.0;
const MIN_TEXT_W: f32 = 86.0;
/// Marge du menu quand il est placé dans un coin de l'écran (pixels à 100 %).
const SCREEN_MARGIN: i32 = 12;
/// Un cran de molette : 4 % de volume.
const WHEEL_STEP: f32 = 0.04;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PxRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PxRect {
    pub fn w(&self) -> i32 {
        self.right - self.left
    }
    pub fn h(&self) -> i32 {
        self.bottom - self.top
    }
}

/// Ce qu'on sait d'un écran et de sa barre des tâches (pixels physiques).
#[derive(Debug, Clone, PartialEq)]
pub struct Env {
    /// Nom Windows de l'écran (`\\.\DISPLAY1`).
    pub id: String,
    pub primary: bool,
    /// Définition de l'écran.
    pub size: (i32, i32),
    /// Zone de travail (écran sans la barre des tâches).
    pub work: PxRect,
    pub bar: PxRect,
    /// Bord droit utilisable (début de la zone de notification) ; `bar.right` si inconnu.
    pub anchor_right: i32,
    /// Échelle Windows de la barre (1.0 = 100 %).
    pub scale: f32,
    /// Plein écran, présentation, barre masquée : le widget ne s'affiche pas.
    pub hidden: bool,
    /// Thème Windows clair : texte sombre.
    pub light: bool,
    /// Étendue (gauche, droite) des icônes d'applications de la barre, si connue : le widget ne se pose jamais dessus.
    pub icons: Option<(i32, i32)>,
    /// Fenêtre de la barre des tâches.
    pub tray: isize,
}

impl Env {
    /// Nom affiché dans les réglages : « Écran 2 — 1920×1080 (principal) ».
    pub fn label(&self) -> String {
        let number: String = self.id.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
        let main = if self.primary { format!(" ({})", crate::i18n::ts("principal")) } else { String::new() };
        format!("{} {number} — {}×{}{main}", crate::i18n::ts("Écran"), self.size.0, self.size.1)
    }
}

/// Les écrans qui portent le widget : ceux choisis, sinon (rien de choisi, ou tous débranchés) l'écran principal.
pub fn select<'a>(envs: &'a [Env], wanted: &[String]) -> Vec<&'a Env> {
    let chosen: Vec<&Env> = envs.iter().filter(|e| wanted.contains(&e.id)).collect();
    if !chosen.is_empty() {
        return chosen;
    }
    envs.iter().find(|e| e.primary).or_else(|| envs.first()).into_iter().collect()
}

/// Rectangle de la fenêtre (pixels physiques) et facteur d'échelle du dessin. `None` si la barre est verticale ou trop basse.
#[cfg(test)]
pub fn place(bar: PxRect, anchor_right: i32, side: TaskbarSide, offset: u32, scale: f32, ppp: f32) -> Option<(PxRect, f32)> {
    place_w(bar, anchor_right, side, offset, scale, ppp, BASE_W)
}

/// Comme `place`, pour un widget de `w_units` points de large (échelle 1).
pub fn place_w(bar: PxRect, anchor_right: i32, side: TaskbarSide, offset: u32, scale: f32, ppp: f32, w_units: f32) -> Option<(PxRect, f32)> {
    if bar.w() < bar.h() || bar.h() < 20 || ppp <= 0.0 {
        return None;
    }
    let k = ((bar.h() as f32 - 4.0 * scale) / (H * ppp)).clamp(0.5, 1.0);
    let w = (w_units * k * ppp).round() as i32;
    let h = (H * k * ppp).round() as i32;
    let off = (offset as f32 * scale).round() as i32;
    let right_limit = anchor_right.clamp(bar.left, bar.right);
    let mut x = match side {
        TaskbarSide::Left => bar.left + off,
        TaskbarSide::Right => right_limit - w - off,
    };
    x = x.clamp(bar.left, (bar.right - w).max(bar.left));
    let y = bar.top + (bar.h() - h) / 2;
    Some((PxRect { left: x, top: y, right: x + w, bottom: y + h }, k))
}

/// Largeur voulue et largeur minimale du widget (points, échelle 1). `text_w` : largeur du plus long des deux textes.
pub fn widths(cfg: &TaskbarConfig, text_w: f32) -> (f32, f32) {
    let buttons = if cfg.controls { 3.0 * BUTTON_W } else { 0.0 };
    let min = MIN_TEXT_W + buttons;
    let base = if cfg.auto_size {
        // marge, pochette, écart, texte, écart, boutons, marge
        (4.0 + 32.0 + 8.0 + text_w.ceil() + 8.0 + buttons + 4.0).clamp(min, (cfg.max_width as f32).max(min))
    } else {
        BASE_W - (3.0 * BUTTON_W - buttons)
    };
    (if cfg.show_visualizer { base + VIZ_W } else { base }, min)
}

/// Écarte le widget des icônes d'applications. S'il les touche, il se RÉTRÉCIT pour tenir dans la place libre (jamais sous
/// `min_w` pixels) : à gauche des icônes si c'est possible (côté gauche), sinon à leur droite, avant la zone de notification
/// (`limit`). `None` : vraiment plus de place, le widget se masque.
pub fn fit_icons(px: PxRect, side: TaskbarSide, icons: Option<(i32, i32)>, limit: i32, gap: i32, min_w: i32) -> Option<PxRect> {
    let Some((l, r)) = icons else { return Some(px) };
    if px.right <= l - gap || px.left >= r + gap {
        return Some(px);
    }
    match side {
        TaskbarSide::Left => {
            let w = (l - gap) - px.left;
            if w >= min_w {
                return Some(PxRect { right: px.left + w, ..px });
            }
        }
        TaskbarSide::Right => {
            let w = px.right - (r + gap);
            if w >= min_w && px.left < r + gap {
                return Some(PxRect { left: r + gap, ..px });
            }
        }
    }
    // pas de place à côté de la position demandée : juste après les icônes
    let (left, right) = match side {
        TaskbarSide::Left => {
            let left = r + gap;
            (left, (left + px.w()).min(limit))
        }
        TaskbarSide::Right => {
            let right = px.right.min(limit);
            ((right - px.w()).max(r + gap), right)
        }
    };
    (right - left >= min_w).then_some(PxRect { left, right, ..px })
}

/// Emplacement final du widget : `place_w` puis `fit_icons`.
fn layout(env: &Env, cfg: &TaskbarConfig, ppp: f32, w_units: f32, min_units: f32) -> Option<(PxRect, f32)> {
    let (px, k) = place_w(env.bar, env.anchor_right, cfg.side, cfg.offset, env.scale, ppp, w_units)?;
    let gap = (6.0 * env.scale).round() as i32;
    let min_w = (min_units * k * ppp).round() as i32;
    let px = fit_icons(px, cfg.side, env.icons, env.anchor_right.clamp(env.bar.left, env.bar.right), gap, min_w)?;
    Some((px, k))
}

/// Position du menu (pixels) : centré sur le widget, juste au-dessus de la barre des tâches, sans sortir de la barre en largeur.
pub fn flyout_place(bar: PxRect, panel: PxRect, w: i32, h: i32, scale: f32) -> PxRect {
    let gap = (FLYOUT_GAP as f32 * scale).round() as i32;
    let cx = (panel.left + panel.right) / 2;
    let x = (cx - w / 2).clamp(bar.left + gap, (bar.right - w - gap).max(bar.left));
    let y = bar.top - gap - h;
    PxRect { left: x, top: y, right: x + w, bottom: y + h }
}

/// Position du menu selon le réglage : au-dessus du widget, ou dans un coin / au milieu d'un bord de la zone de travail.
pub fn menu_place(env: &Env, panel: PxRect, position: FlyoutPosition, w: i32, h: i32) -> PxRect {
    use FlyoutPosition as P;
    if position == P::Panel {
        return flyout_place(env.bar, panel, w, h, env.scale);
    }
    let m = (SCREEN_MARGIN as f32 * env.scale).round() as i32;
    let area = env.work;
    let x = match position {
        P::BottomLeft | P::TopLeft => area.left + m,
        P::BottomRight | P::TopRight => area.right - m - w,
        _ => (area.left + area.right - w) / 2,
    };
    let y = match position {
        P::TopLeft | P::TopCenter | P::TopRight => area.top + m,
        _ => area.bottom - m - h,
    };
    PxRect { left: x, top: y, right: x + w, bottom: y + h }
}

/// (opacité, avancement 0..1 de l'entrée) d'une fenêtre ouverte depuis `t` secondes pour `total` secondes (`None` :
/// jusqu'à nouvel ordre). Entrée en 0,2 s (ralentie à l'arrivée), sortie en fondu sur 0,2 s.
pub fn appear(t: f32, total: Option<f32>) -> (f32, f32) {
    let enter = (t / 0.2).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - enter).powi(3);
    let leave = total.map_or(1.0, |d| ((d - t) / 0.2).clamp(0.0, 1.0));
    (ease * leave, ease)
}

/// Pourquoi le widget n'est pas affiché (pastille des réglages).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hidden {
    No,
    Fullscreen,
    NoRoom,
    NoBar,
}

/// Une fenêtre à nous : sa dernière position appliquée.
type Applied = Option<(PxRect, Instant)>;

#[derive(Default)]
struct Panel {
    applied: Applied,
    card: Applied,
    /// Position du widget, pour placer menu et volet.
    px: Option<PxRect>,
    /// Largeur mesurée du plus long texte (points, échelle 1).
    text_w: f32,
}

struct Flyout {
    screen: String,
    opened: Instant,
    /// Dernière fois que la souris était dessus : le compte à rebours repart de là.
    touched: Instant,
    applied: Applied,
}

#[derive(Default)]
struct Wheel {
    /// Fraction de cran pas encore appliquée (pavés tactiles).
    rest: f32,
    /// Dernier volume demandé : l'état du lecteur met un moment à suivre.
    level: Option<(Instant, f32)>,
}

struct Shared {
    mgr: Arc<Manager>,
    covers: CoverSet,
    overlay: super::overlay::Overlay,
    family: Mutex<FontFamily>,
    envs: Mutex<Option<(Instant, Vec<Env>)>>,
    panels: Mutex<HashMap<String, Panel>>,
    shown: AtomicBool,
    hidden: AtomicU8,
    #[cfg_attr(not(windows), allow(dead_code))]
    waker_set: AtomicBool,
    /// Fenêtres de widget affichées (pour les redessiner sans en créer une vide).
    live: Mutex<Vec<ViewportId>>,
    flyout: Mutex<Option<Flyout>>,
    /// Volet « À suivre » : titre annoncé et début.
    announce: Mutex<(Option<String>, Option<Instant>)>,
    wheel: Mutex<Wheel>,
}

#[derive(Clone)]
pub struct Taskbar {
    sh: Arc<Shared>,
}

fn panel_id(env: &Env) -> ViewportId {
    ViewportId::from_hash_of(("music-compagnon-taskbar", &env.id, env.tray))
}

/// Titre unique par écran : c'est par lui qu'on retrouve la fenêtre.
fn window_title(base: &str, env: &Env) -> String {
    format!("{base} [{} {}]", env.id, env.tray)
}

fn builder(title: String) -> ViewportBuilder {
    ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(Vec2::splat(1.0))
        .with_position(Pos2::ZERO)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_window_level(egui::WindowLevel::AlwaysOnTop)
        .with_taskbar(false)
        .with_active(false)
}

/// Le widget a-t-il quelque chose à montrer ? Sans média, seulement si on n'a pas demandé à le masquer.
pub fn wanted(enabled: bool, running: bool, has_media: bool, cfg: &TaskbarConfig) -> bool {
    enabled && running && (has_media || !cfg.hide_without_media)
}

impl Taskbar {
    pub fn new(mgr: Arc<Manager>, covers: CoverSet, overlay: super::overlay::Overlay) -> Self {
        Self {
            sh: Arc::new(Shared {
                mgr,
                covers,
                overlay,
                family: Mutex::new(FontFamily::Proportional),
                envs: Mutex::new(None),
                panels: Mutex::default(),
                shown: AtomicBool::new(false),
                hidden: AtomicU8::new(0),
                waker_set: AtomicBool::new(false),
                live: Mutex::default(),
                flyout: Mutex::new(None),
                announce: Mutex::new((None, None)),
                wheel: Mutex::default(),
            }),
        }
    }

    /// Le widget est affiché en ce moment (pour la pastille des réglages).
    pub fn is_shown(&self) -> bool {
        self.sh.shown.load(Ordering::SeqCst)
    }

    /// Raison pour laquelle le widget est masqué alors qu'il devrait s'afficher.
    pub fn hidden_reason(&self) -> Hidden {
        match self.sh.hidden.load(Ordering::SeqCst) {
            1 => Hidden::Fullscreen,
            2 => Hidden::NoRoom,
            3 => Hidden::NoBar,
            _ => Hidden::No,
        }
    }

    /// Les écrans qui ont une barre des tâches (pour les réglages).
    pub fn screens(&self) -> Vec<Env> {
        self.sh.envs()
    }

    /// Appelé à chaque image de la fenêtre principale : crée les fenêtres quand il y a lieu, les abandonne sinon (egui les
    /// détruit).
    pub fn update(&self, ctx: &egui::Context, family: FontFamily, view: &View) {
        let sh = &self.sh;
        *sh.family.lock().unwrap() = family;
        let s = sh.mgr.settings();
        let cfg = s.taskbar.clone();
        let np = super::overlay::now_playing(view);
        let wanted = wanted(s.taskbar_enabled, view.flags.running, np.is_some(), &cfg);
        let envs = if wanted { sh.envs() } else { Vec::new() };
        let chosen = select(&envs, &cfg.monitors);
        let mut why = Hidden::NoBar;
        let mut visible = Vec::new();
        for env in chosen {
            if env.hidden {
                why = Hidden::Fullscreen;
                continue;
            }
            let text_w = sh.panels.lock().unwrap().get(&env.id).map_or(0.0, |p| p.text_w);
            let (w, min) = widths(&cfg, text_w);
            if layout(env, &cfg, env.scale, w, min).is_none() {
                why = Hidden::NoRoom;
                continue;
            }
            visible.push(env.clone());
        }
        sh.shown.store(!visible.is_empty(), Ordering::SeqCst);
        sh.hidden.store(if wanted && visible.is_empty() { why as u8 } else { 0 }, Ordering::SeqCst);
        *sh.live.lock().unwrap() = visible.iter().map(panel_id).collect();
        sh.panels.lock().unwrap().retain(|id, _| visible.iter().any(|e| &e.id == id));
        if visible.is_empty() {
            sh.close_flyout();
            return;
        }
        if np.is_some() {
            sh.detect_new_track(ctx, view, &cfg);
        }
        #[cfg(windows)]
        if !sh.waker_set.swap(true, Ordering::SeqCst) {
            let ctx = ctx.clone();
            let sh = sh.clone();
            icons::on_change(Box::new(move || {
                ctx.request_repaint();
                // jamais vers une fenêtre qui n'existe pas (egui en créerait une vide : « egui window »)
                for id in sh.live.lock().unwrap().iter() {
                    ctx.request_repaint_of(*id);
                }
            }));
        }
        let card = sh.card_time(&cfg).is_some();
        let flyout = sh.flyout.lock().unwrap().as_ref().map(|f| f.screen.clone());
        if flyout.as_ref().is_some_and(|id| !visible.iter().any(|e| &e.id == id)) || !cfg.flyout {
            sh.close_flyout();
        }
        for env in visible {
            let (s, id) = (sh.clone(), env.id.clone());
            ctx.show_viewport_deferred(panel_id(&env), builder(window_title(TITLE, &env)), move |ui, _| panel_frame(ui, &s, &id));
            if flyout.as_ref() == Some(&env.id) && cfg.flyout {
                let (s, id) = (sh.clone(), env.id.clone());
                let vp = ViewportId::from_hash_of(("music-compagnon-taskbar-flyout", &env.id, env.tray));
                ctx.show_viewport_deferred(vp, builder(window_title(FLYOUT_TITLE, &env)), move |ui, _| flyout::frame(ui, &s, &id));
            } else if card && flyout.is_none() {
                let (s, id) = (sh.clone(), env.id.clone());
                let vp = ViewportId::from_hash_of(("music-compagnon-taskbar-card", &env.id, env.tray));
                ctx.show_viewport_deferred(vp, builder(window_title(CARD_TITLE, &env)), move |ui, _| draw::card_frame(ui, &s, &id));
            } else if let Some(p) = sh.panels.lock().unwrap().get_mut(&env.id) {
                p.card = None;
            }
        }
    }
}

impl Shared {
    /// État des barres, relu au plus toutes les 500 ms (les icônes, elles, à chaque fois).
    fn envs(&self) -> Vec<Env> {
        let mut g = self.envs.lock().unwrap();
        if g.as_ref().is_none_or(|(t, _)| t.elapsed() >= Duration::from_millis(500)) {
            *g = Some((Instant::now(), query_envs()));
        }
        g.as_ref().map_or_else(Vec::new, |(_, e)| e.iter().map(live_icons).collect())
    }

    fn env(&self, screen: &str) -> Option<Env> {
        self.envs.lock().unwrap().as_ref().and_then(|(_, all)| all.iter().find(|e| e.id == screen).map(live_icons))
    }

    /// Un nouveau titre qui joue ouvre le volet « À suivre » et demande la liste de lecture à jour.
    fn detect_new_track(&self, ctx: &egui::Context, view: &View, cfg: &TaskbarConfig) {
        let Some(np) = super::overlay::now_playing(view) else { return };
        if !np.playing {
            return;
        }
        let key = format!("{}\u{1}{}", np.title, np.artist);
        {
            let mut a = self.announce.lock().unwrap();
            if a.0.as_deref() == Some(key.as_str()) {
                return;
            }
            *a = (Some(key), Some(Instant::now()));
        }
        if cfg.next_up {
            match view.state.as_ref().map(Platform::of_state) {
                Some(Platform::Deezer) => {
                    let _ = self.mgr.hub.command_from_gui(serde_json::json!({"action": "getTracks", "playlistId": "0"}));
                }
                Some(Platform::Spotify) if self.mgr.spotify_playlists_available() => self.mgr.spotify_load_queue(true),
                _ => {}
            }
        }
        ctx.request_repaint();
    }

    /// Secondes écoulées et durée du volet en cours, `None` s'il est fermé.
    fn card_time(&self, cfg: &TaskbarConfig) -> Option<(f32, f32)> {
        if !cfg.next_up {
            return None;
        }
        let t = self.announce.lock().unwrap().1?.elapsed().as_secs_f32();
        let total = cfg.next_up_ms as f32 / 1000.0;
        (t < total).then_some((t, total))
    }

    fn close_flyout(&self) {
        *self.flyout.lock().unwrap() = None;
    }

    fn send(&self, v: serde_json::Value) {
        if let Err(e) = self.mgr.hub.command_from_gui(v) {
            tracing::debug!("commande de la barre des tâches refusée : {e}");
        }
    }

    fn act(&self, ctx: &egui::Context, screen: &str, act: draw::Act) {
        match act {
            draw::Act::Prev => self.send(serde_json::json!({"action": "prev"})),
            draw::Act::Next => self.send(serde_json::json!({"action": "next"})),
            draw::Act::Toggle => {
                if let Err(e) = self.mgr.hub.toggle_from_gui() {
                    tracing::debug!("commande de la barre des tâches refusée : {e}");
                }
            }
            draw::Act::Open => {
                if !self.mgr.settings().taskbar.flyout {
                    super::tray::show_main_window(ctx, self.mgr.window_handle());
                    return;
                }
                let mut f = self.flyout.lock().unwrap();
                *f = match f.as_ref() {
                    Some(open) if open.screen == screen => None,
                    _ => Some(Flyout { screen: screen.to_string(), opened: Instant::now(), touched: Instant::now(), applied: None }),
                };
                self.announce.lock().unwrap().1 = None;
                drop(f);
                ctx.request_repaint_of(ViewportId::ROOT);
            }
        }
    }

    /// Molette au-dessus du widget : `notches` crans (fractions comprises). Rend le niveau obtenu (0..1).
    fn wheel(&self, mode: WheelVolume, np: Option<&super::overlay::NowPlaying>, notches: f32) -> Option<f32> {
        let mut w = self.wheel.lock().unwrap();
        w.rest += notches;
        let steps = w.rest.trunc();
        if steps == 0.0 {
            return None;
        }
        w.rest -= steps;
        let delta = steps * WHEEL_STEP;
        match mode {
            WheelVolume::Off => None,
            #[cfg(windows)]
            WheelVolume::System => win::system_volume(delta),
            #[cfg(not(windows))]
            WheelVolume::System => None,
            WheelVolume::Player => {
                let np = np.filter(|n| n.can_volume)?;
                let from = w.level.filter(|(t, _)| t.elapsed() < Duration::from_millis(1500)).map_or(np.volume as f32, |(_, v)| v);
                let to = (from + delta).clamp(0.0, 1.0);
                w.level = Some((Instant::now(), to));
                self.send(serde_json::json!({"action": "volume", "value": to}));
                Some(to)
            }
        }
    }
}

/// Image d'une fenêtre de widget.
fn panel_frame(ui: &mut egui::Ui, sh: &Shared, screen: &str) {
    let ctx = ui.ctx().clone();
    let cfg = sh.mgr.settings().taskbar;
    let view = sh.mgr.hub.view();
    let np = super::overlay::now_playing(&view);
    if np.is_none() && cfg.hide_without_media {
        return;
    }
    let Some(env) = sh.env(screen) else { return };
    let ppp = ctx.pixels_per_point();
    let family = sh.family.lock().unwrap().clone();
    // largeur du plus long texte : sert à la taille adaptée et au défilement
    let text_w = np.as_ref().map_or(0.0, |n| {
        let measure = |t: &str, size: f32| ui.painter().layout_no_wrap(t.to_string(), FontId::new(size, family.clone()), egui::Color32::WHITE).size().x;
        measure(&n.title, 13.0).max(measure(&n.artist, 11.0))
    });
    let (w_units, min_units) = widths(&cfg, text_w);
    // la taille adaptée change en douceur d'un titre à l'autre
    let w_units = if cfg.auto_size { ctx.animate_value_with_time(egui::Id::unique(("tb-width", screen)), w_units, 0.2) } else { w_units };
    let Some((px, k)) = layout(&env, &cfg, ppp, w_units, min_units) else { return };
    {
        let mut panels = sh.panels.lock().unwrap();
        let p = panels.entry(screen.to_string()).or_default();
        p.px = Some(px);
        p.text_w = text_w;
        place_window(&mut p.applied, &window_title(TITLE, &env), &ctx, px, ppp, env.tray, false, None);
    }
    let area = Rect::from_min_size(ui.max_rect().min, Vec2::new(px.w() as f32 / ppp, H * k));
    draw::panel(ui, sh, screen, area, k, &cfg, &env, np.as_ref(), &family);
}

// ---------------------------------------------------------------------------------------------------------------------
// Plateforme
// ---------------------------------------------------------------------------------------------------------------------

#[cfg(windows)]
fn query_envs() -> Vec<Env> {
    win::envs()
}

/// Étendue des icônes, toujours à jour (jamais mise en cache avec le reste de l'état de la barre).
#[cfg(windows)]
fn live_icons(env: &Env) -> Env {
    Env { icons: icons::peek(env.tray), ..env.clone() }
}

#[cfg(not(windows))]
fn live_icons(env: &Env) -> Env {
    Env { icons: fake_icons(), ..env.clone() }
}

/// Hors Windows (tests visuels) : `MC_FAKE_ICONS="gauche droite"` simule des icônes d'applications dans la barre.
#[cfg(not(windows))]
fn fake_icons() -> Option<(i32, i32)> {
    let v = std::env::var("MC_FAKE_ICONS").ok()?;
    let mut it = v.split_whitespace().map(|x| x.parse::<i32>());
    Some((it.next()?.ok()?, it.next()?.ok()?))
}

/// Hors Windows (développement / tests) : une « barre » de 48 px en bas d'un écran de 1920×1080.
#[cfg(not(windows))]
fn query_envs() -> Vec<Env> {
    let bar = PxRect { left: 0, top: 1032, right: 1920, bottom: 1080 };
    vec![Env {
        id: r"\\.\DISPLAY1".into(),
        primary: true,
        size: (1920, 1080),
        work: PxRect { left: 0, top: 0, right: 1920, bottom: 1032 },
        bar,
        anchor_right: 1700,
        scale: 1.0,
        hidden: false,
        light: false,
        icons: fake_icons(),
        tray: 0,
    }]
}

/// Met la fenêtre à sa place. `backdrop` : `Some(clair)` pour les fenêtres à fond flouté (menu et volet).
#[allow(clippy::too_many_arguments)]
#[cfg(windows)]
fn place_window(last: &mut Applied, title: &str, _ctx: &egui::Context, px: PxRect, _ppp: f32, owner: isize, rounded: bool, backdrop: Option<bool>) {
    let moved = last.is_none_or(|(r, _)| r != px);
    let stale = last.is_none_or(|(_, t)| t.elapsed() >= Duration::from_millis(250));
    if (moved || stale) && win::apply(title, px, moved, owner, rounded) {
        if let (None, Some(light)) = (&last, backdrop) {
            win::acrylic(title, true, light);
        }
        *last = Some((px, Instant::now()));
    }
}

#[allow(clippy::too_many_arguments)]
#[cfg(not(windows))]
fn place_window(last: &mut Applied, _title: &str, ctx: &egui::Context, px: PxRect, ppp: f32, _owner: isize, _rounded: bool, _backdrop: Option<bool>) {
    if last.is_none_or(|(r, _)| r != px) {
        let pos = Pos2::new(px.left as f32 / ppp, px.top as f32 / ppp);
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(px.w() as f32 / ppp, px.h() as f32 / ppp)));
        *last = Some((px, Instant::now()));
    }
}

/// Bouton gauche enfoncé hors de toutes ces zones (pixels) ? Hors Windows : jamais.
#[cfg(windows)]
fn outside_click(inside: &[PxRect]) -> bool {
    win::left_button_down_outside(inside)
}

#[cfg(not(windows))]
fn outside_click(_inside: &[PxRect]) -> bool {
    false
}

/// Étendue horizontale (gauche, droite) couverte par des boutons `(gauche, droite)` en pixels ; `None` s'il n'y en a pas.
#[cfg_attr(not(windows), allow(dead_code))]
fn icon_extent(buttons: impl IntoIterator<Item = (i32, i32)>) -> Option<(i32, i32)> {
    buttons.into_iter().filter(|&(l, r)| r > l).fold(None, |acc, (l, r)| Some(acc.map_or((l, r), |(a, b): (i32, i32)| (a.min(l), b.max(r)))))
}

#[cfg(test)]
mod tests;
