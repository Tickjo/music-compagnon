//! Overlay musical permanent : une VRAIE fenêtre indépendante (sans bordure, transparente, toujours au premier plan,
//! absente de la barre des tâches) qui reproduit l'overlay du mod Minecraft : mêmes 5 styles, mêmes positions,
//! mêmes réglages, mêmes animations, mêmes boutons. Elle lit le même `Hub` que le reste de l'application
//! (aucune seconde lecture de Deezer).
//!
//! - Par défaut les clics la traversent : elle ne gêne ni les jeux ni les autres applications.
//!   Avec l'option « Overlay cliquable », ses boutons (précédent / lecture / suivant / volume / barre de progression / menu) réagissent.
//! - « Déplacer l'overlay » (Fonctionnalités) la rend temporairement interactive : glisser pour la placer (aimantation aux
//!   marges et au centre à l'arrêt), « Réinitialiser », « Terminé ».
//! - La fenêtre n'existe que si l'interrupteur est sur ON (OFF = fenêtre détruite).
//!
//! Limites (voir le README) : un jeu en plein écran EXCLUSIF peut masquer toute fenêtre ; seul le plein écran fenêtré
//! sans bordure laisse passer l'overlay. L'overlay se place sur l'écran principal.

mod game;
mod layout;
mod paint;

pub use paint::{Act, Fx, Input, Status};

use super::covers::Covers;
use super::theme::Palette;
use crate::config::{OverlayConfig, OverlayPosition, Settings};
use crate::manager::Manager;
use crate::state::{UiRequest, View};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, ViewportBuilder, ViewportCommand, ViewportId,
    WindowLevel,
};
use std::sync::atomic::{AtomicBool, Ordering};

/// L'overlay est affiché en ce moment. Demander un redessin d'une fenêtre qui n'existe pas FAIT CRÉER à egui une fenêtre vide par
/// défaut (« egui window », blanche, avec barre de titre) : on ne le fait donc que si ce drapeau est vrai (voir `repaint_if_live`).
pub static LIVE: AtomicBool = AtomicBool::new(false);

/// Redessine l'overlay tout de suite, s'il existe.
pub fn repaint_if_live(ctx: &egui::Context) {
    if LIVE.load(Ordering::SeqCst) {
        ctx.request_repaint_of(ViewportId::from_hash_of("music-compagnon-overlay"));
    }
}
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TOOLBAR_W: f32 = 290.0;
const TOOLBAR_H: f32 = 26.0;

#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<String>,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub can_volume: bool,
    pub can_seek: bool,
    /// Ligne de paroles en cours (vide pendant un passage instrumental) ; `None` = pas de paroles synchronisées pour ce morceau.
    pub lyric: Option<String>,
    /// Nom de la plateforme affiché dans le badge du style (Deezer, Spotify).
    pub service: &'static str,
    /// Vitesse de lecture (1 = normale).
    pub rate: f64,
}

impl NowPlaying {
    pub fn progress(&self) -> f32 {
        if self.duration > 0.0 { (self.position / self.duration).clamp(0.0, 1.0) as f32 } else { 0.0 }
    }
}

/// État affichable, tiré de la vue du Hub ; la position avance entre deux messages de l'extension.
pub fn now_playing(v: &View) -> Option<NowPlaying> {
    let s = v.state.as_ref()?;
    let text = |k: &str| s.get(k).and_then(|x| x.as_str()).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string);
    let title = text("title")?;
    let playing = s.get("playing").and_then(|x| x.as_bool()).unwrap_or(false);
    let duration = s.get("duration").and_then(|x| x.as_f64()).filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0);
    let position = crate::state::live_position(s, v.state_age_ms);
    let can_volume = s.get("canVolume").and_then(|x| x.as_bool()).unwrap_or(false);
    let volume = s.get("volume").and_then(|x| x.as_f64()).filter(|x| x.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0);
    let can_seek = s.get("canSeek").and_then(|x| x.as_bool()).unwrap_or(false);
    let lyric = v.lyrics.as_ref().filter(|(k, _)| crate::lyrics::track_key(s).is_some_and(|(tk, _)| &tk == k)).map(|(_, l)| crate::lyrics::shown_at(l, position + 0.15));
    Some(NowPlaying {
        title,
        artist: text("artist").unwrap_or_default(),
        album: text("album").unwrap_or_default(),
        cover: text("cover"),
        playing,
        position,
        duration,
        volume,
        can_volume,
        can_seek,
        lyric,
        service: crate::config::Platform::of_state(s).label(),
        rate: crate::state::rate_of(s),
    })
}

/// Message affiché quand aucune musique n'est détectée (équivalent du `ConnectionStatus` du mod).
pub fn status_of(v: &View) -> Status {
    if !v.flags.running {
        Status { text: crate::i18n::ts("Services arrêtés").into(), ok: false }
    } else if v.needs_extension() && v.status.extensions == 0 {
        Status { text: crate::i18n::ts("Extension non connectée").into(), ok: false }
    } else if v.state.is_none() {
        let names: Vec<&str> = v.active.iter().map(|p| p.label()).collect();
        let text = match names.as_slice() {
            [_, ..] if !v.needs_extension() => crate::i18n::tr(&format!("Lance une musique sur {}", names.join(" / "))),
            [] => crate::i18n::ts("Aucune plateforme activée").to_string(),
            [one] => crate::i18n::tr(&format!("Ouvre {one} dans ton navigateur")),
            many => crate::i18n::tr(&format!("Ouvre {} dans ton navigateur", many.join(" ou "))),
        };
        Status { text, ok: false }
    } else {
        Status { text: crate::i18n::ts("Connecté").into(), ok: true }
    }
}

/// Exemple affiché dans l'aperçu des réglages quand rien ne joue.
pub fn sample() -> NowPlaying {
    NowPlaying {
        title: crate::i18n::ts("Titre d'exemple").into(),
        artist: crate::i18n::ts("Artiste").into(),
        album: crate::i18n::ts("Album").into(),
        cover: None,
        playing: true,
        position: 83.0,
        duration: 215.0,
        volume: 0.6,
        can_volume: true,
        can_seek: true,
        lyric: Some(crate::i18n::ts("Des paroles s'affichent ici").into()),
        service: "Deezer",
        rate: 1.0,
    }
}

/// Taille de l'écran principal en points. Windows : taille réelle via `GetSystemMetrics` ; ailleurs : écran de la fenêtre.
fn screen_size(ctx: &egui::Context) -> Vec2 {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetSystemMetrics(index: i32) -> i32;
        }
        // SM_CXSCREEN, SM_CYSCREEN : écran principal, en pixels
        let (w, h) = unsafe { (GetSystemMetrics(0), GetSystemMetrics(1)) };
        if w > 0 && h > 0 {
            let ppp = ctx.pixels_per_point().max(0.5);
            return Vec2::new(w as f32 / ppp, h as f32 / ppp);
        }
    }
    ctx.input(|i| i.viewport().monitor_size).unwrap_or(Vec2::new(1280.0, 720.0))
}

/// Géométrie complète d'une image de l'overlay, en points d'écran.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub sc: f32,
    pub panel_size: Vec2,
    /// Panneau à sa place définitive.
    pub rest: Rect,
    /// Panneau avec le décalage de l'animation d'apparition.
    pub shown: Rect,
    pub bottom: bool,
    pub popup: Option<Rect>,
    pub toolbar: Option<Rect>,
    /// Fenêtre : l'union de tout ce qui précède (rien de plus : le moins de zone transparente possible).
    pub window: Rect,
}

#[allow(clippy::too_many_arguments)]
pub fn geometry(cfg: &OverlayConfig, screen: Vec2, size_units: (f32, f32), visible: f32, popup_open: bool, moving: bool) -> Geometry {
    let (w, h) = size_units;
    let sc = layout::effective_scale(cfg.scale, w, h, (screen.x, screen.y));
    let (pw, ph) = ((w * sc).round(), (h * sc).round());
    let (x, y) = layout::resolve(cfg, screen.x, screen.y, pw, ph);
    let rest = Rect::from_min_size(Pos2::new(x, y), Vec2::new(pw, ph));
    let bottom = y + ph / 2.0 > screen.y / 2.0;
    let slide = (1.0 - visible) * layout::SLIDE * sc;
    let shown = rest.translate(Vec2::new(0.0, if bottom { slide } else { -slide }));
    let popup = popup_open.then(|| {
        let (vx, vy) = paint::popup_origin(w as i32, h as i32, bottom);
        Rect::from_min_size(rest.min + Vec2::new(vx as f32, vy as f32) * sc, Vec2::new(layout::VOL_W, layout::VOL_H) * sc)
    });
    let toolbar = moving.then(|| {
        let tx = (rest.right() - TOOLBAR_W).clamp(0.0, (screen.x - TOOLBAR_W).max(0.0));
        let ty = if bottom { rest.top() - 4.0 - TOOLBAR_H } else { rest.bottom() + 4.0 };
        Rect::from_min_size(Pos2::new(tx, ty), Vec2::new(TOOLBAR_W, TOOLBAR_H))
    });
    let mut window = rest.union(shown);
    for r in [popup, toolbar].into_iter().flatten() {
        window = window.union(r);
    }
    Geometry { sc, panel_size: Vec2::new(pw, ph), rest, shown, bottom, popup, toolbar, window }
}

/// État partagé avec le callback de la fenêtre (exécuté sur le fil de rendu de l'overlay).
struct Shared {
    mgr: Arc<Manager>,
    covers: Covers,
    moving: AtomicBool,
    epoch: Instant,
    fx: Mutex<Fx>,
    preview_fx: Mutex<Fx>,
    flyout_fx: Mutex<Fx>,
    last: Mutex<Last>,
    /// Taille et position de création de la fenêtre : figées, sinon egui rejoue le changement du `ViewportBuilder` comme une
    /// commande et se bat avec nos propres commandes de taille/position.
    initial: Mutex<Option<Rect>>,
    /// La police choisie est installée dans egui (famille « overlay » utilisable).
    font_ready: AtomicBool,
    /// Fenêtre des playlists (ouverte par le bouton de l'overlay ou depuis la fenêtre principale).
    playlists: Arc<super::playlists::Playlists>,
}

#[derive(Default)]
struct Last {
    passthrough: Option<bool>,
    window: Option<Rect>,
    /// Dernière position de fenêtre observée et depuis quand elle ne bouge plus.
    outer: Option<(Pos2, Instant)>,
    was_moving: bool,
    /// Dernière fenêtre demandée en mode déplacement : (coin attendu, décalage du panneau dans la fenêtre).
    move_geo: Option<(Pos2, Vec2)>,
    /// L'utilisateur a commencé à glisser la fenêtre : seul un vrai glisser peut changer la position enregistrée.
    dragged: bool,
    /// Le glisser de la fenêtre a déjà été demandé pour ce clic maintenu.
    drag_cmd: bool,
}

#[derive(Clone)]
pub struct Overlay {
    sh: Arc<Shared>,
}

impl Overlay {
    pub fn new(mgr: Arc<Manager>, covers: Covers) -> Self {
        let cover_set = covers.set();
        Self {
            sh: Arc::new(Shared {
                mgr: mgr.clone(),
                covers,
                moving: AtomicBool::new(false),
                epoch: Instant::now(),
                fx: Mutex::default(),
                preview_fx: Mutex::default(),
                flyout_fx: Mutex::default(),
                last: Mutex::default(),
                initial: Mutex::default(),
                font_ready: AtomicBool::new(false),
                playlists: super::playlists::Playlists::new(mgr.clone(), cover_set),
            }),
        }
    }

    pub fn playlists(&self) -> &Arc<super::playlists::Playlists> {
        &self.sh.playlists
    }

    /// Famille de police de l'overlay (réutilisée par le panneau de la barre des tâches).
    pub fn font_family(&self) -> egui::FontFamily {
        super::fonts::family(self.sh.font_ready.load(Ordering::SeqCst))
    }

    pub fn is_interactive(&self) -> bool {
        self.sh.moving.load(Ordering::SeqCst)
    }

    pub fn set_interactive(&self, on: bool) {
        self.sh.moving.store(on, Ordering::SeqCst);
    }

    /// Appelé à chaque image de la fenêtre principale : crée la fenêtre si ON, ne l'affiche plus si OFF
    /// (egui détruit une fenêtre qu'on ne redemande plus).
    pub fn update(&self, ctx: &egui::Context) {
        // Vrai seulement si la fenêtre existe (voir `LIVE`) ; remis à vrai juste avant `show_viewport_deferred`.
        LIVE.store(false, Ordering::SeqCst);
        let s = self.sh.mgr.settings();
        // Demandes du Stream Deck : playlists (au premier plan, même si elles sont déjà ouvertes) et mode « Déplacer ».
        for r in self.sh.mgr.hub.take_ui_requests() {
            match r {
                UiRequest::Playlists => self.sh.playlists.open(ctx),
                UiRequest::ToggleMove if s.overlay_enabled && !s.overlay.drag_anywhere => self.set_interactive(!self.is_interactive()),
                UiRequest::ToggleMove => {}
            }
        }
        self.sh.mgr.set_moving(s.overlay_enabled && self.is_interactive());
        self.sh.playlists.update(ctx, super::fonts::family(self.sh.font_ready.load(Ordering::SeqCst)));
        self.sh.font_ready.store(super::fonts::ensure(ctx, &s.overlay.font), Ordering::SeqCst);
        if !s.overlay_enabled {
            self.set_interactive(false);
            *self.sh.last.lock().unwrap() = Last::default();
            *self.sh.initial.lock().unwrap() = None;
            *self.sh.fx.lock().unwrap() = Fx::default();
            return;
        }
        let initial = *self.sh.initial.lock().unwrap().get_or_insert_with(|| {
            geometry(&s.overlay, screen_size(ctx), layout_default(&s.overlay), 1.0, false, false).window
        });
        // Sous Windows, la zone de la TAILLE INITIALE de la fenêtre reste blanche derrière le rendu dès que l'overlay est
        // translucide (rectangle blanc de la taille « rien ne joue » vu derrière le panneau). On crée donc la fenêtre toute
        // petite ; dès la première image elle est mise à sa vraie taille et position (voir `overlay_frame`).
        let create_size = if cfg!(windows) { Vec2::splat(1.0) } else { initial.size() };
        let builder = ViewportBuilder::default()
            .with_title("Music Compagnon — Overlay")
            .with_inner_size(create_size)
            .with_position(initial.min)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_taskbar(false)
            .with_active(false)
            .with_mouse_passthrough(true);
        let sh = self.sh.clone();
        LIVE.store(true, Ordering::SeqCst);
        ctx.show_viewport_deferred(ViewportId::from_hash_of("music-compagnon-overlay"), builder, move |ui, _class| {
            overlay_frame(ui, &sh);
        });
    }

    /// Aperçu des réglages actuels, dessiné dans `ui` (jamais cliquable), avec la vraie lecture ou un exemple.
    /// Réglages du menu de la barre des tâches : l'overlay « moderne » (mêmes couleurs, police, échelle), cliquable et opaque.
    fn flyout_cfg(&self) -> OverlayConfig {
        let mut c = with_cover_accent(&self.sh.mgr.settings().overlay, self.sh.covers.accent());
        c.style = crate::config::OverlayStyle::Modern;
        c.show_buttons = true;
        c.show_progress = true;
        c.show_lyrics = false;
        c.clickable = true;
        c.opacity = 1.0;
        c
    }

    /// Taille du menu (points), de largeur `width` et position du panneau dans la fenêtre : la fenêtre s'agrandit vers le haut quand le
    /// curseur de volume est ouvert. `None` : rien à afficher.
    pub fn flyout_layout(&self, ui: &egui::Ui, view: &View, width: f32) -> Option<(Vec2, Pos2)> {
        let mut np = now_playing(view)?;
        np.lyric = None; // pas de paroles dans le menu
        let cfg = self.flyout_cfg();
        let family = self.font_family();
        let (w, h) = paint_size(ui, &cfg, Some(&np), &family);
        // le menu fait exactement la largeur du panneau de la barre des tâches
        let sc = (width / w).clamp(0.3, 3.0);
        let (pw, ph) = ((w * sc).round(), (h * sc).round());
        let mut win = Rect::from_min_size(Pos2::ZERO, Vec2::new(pw, ph));
        if self.sh.flyout_fx.lock().unwrap().vol_open {
            let (vx, vy) = paint::popup_origin(w as i32, h as i32, true);
            win = win.union(Rect::from_min_size(Pos2::new(vx as f32, vy as f32) * sc, Vec2::new(layout::VOL_W, layout::VOL_H) * sc));
        }
        Some((win.size(), Pos2::ZERO - win.min.to_vec2()))
    }

    /// Dessine le menu ; `origin` = coin du panneau dans la fenêtre (voir `flyout_layout`). Renvoie `true` si « Ouvrir
    /// Music Compagnon » a été demandé (le menu se referme alors).
    pub fn flyout_draw(&self, ui: &mut egui::Ui, view: &View, origin: Pos2, width: f32, pal: Palette) -> bool {
        let sh = &self.sh;
        let ctx = ui.ctx().clone();
        let cfg = self.flyout_cfg();
        let mut np = now_playing(view);
        if let Some(n) = np.as_mut() {
            n.lyric = None; // pas de paroles dans le menu
        }
        let status = status_of(view);
        let tex = sh.covers.texture(&ctx, np.as_ref().and_then(|n| n.cover.as_deref()));
        let family = self.font_family();
        let size = paint_size(ui, &cfg, np.as_ref(), &family);
        let now_ms = sh.epoch.elapsed().as_millis() as u64;
        let mut fx = sh.flyout_fx.lock().unwrap();
        fx.track(np.as_ref(), now_ms);
        let inp = Input { cfg: &cfg, pal, np: np.as_ref(), status: &status, cover: tex.as_ref(), now_ms, live: true, bottom: true, family };
        let mut acts = Vec::new();
        let sc = (width / size.0).clamp(0.3, 3.0);
        paint::draw(ui, ui.max_rect().min + origin.to_vec2(), sc, size, 1.0, &inp, &mut fx, &mut acts);
        let open_main = acts.contains(&Act::Menu);
        drop(fx);
        apply_acts(sh, &ctx, acts);
        open_main
    }

    /// Le curseur de volume du menu se referme avec lui.
    pub fn flyout_reset(&self) {
        *self.sh.flyout_fx.lock().unwrap() = Fx::default();
    }

    pub fn preview(&self, ui: &mut egui::Ui, view: &View, max_w: f32) {
        let s = self.sh.mgr.settings();
        let real = now_playing(view);
        let np = real.clone().unwrap_or_else(sample);
        let cover = self.sh.covers.texture(ui.ctx(), real.as_ref().and_then(|n| n.cover.as_deref()));
        let cfg_owned = with_cover_accent(&s.overlay, self.sh.covers.accent());
        let cfg = &cfg_owned;
        let now_ms = self.sh.epoch.elapsed().as_millis() as u64;
        let family = super::fonts::family(self.sh.font_ready.load(Ordering::SeqCst));
        let size = paint_size(ui, cfg, Some(&np), &family);
        let sc = (max_w / size.0).min(1.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(size.0 * sc, size.1 * sc), Sense::hover());
        let status = status_of(view);
        let mut fx = self.sh.preview_fx.lock().unwrap();
        fx.track(Some(&np), now_ms);
        let inp = Input { cfg, pal: palette_of(cfg), np: Some(&np), status: &status, cover: cover.as_ref(), now_ms, live: false, bottom: false, family };
        paint::draw(ui, rect.min, sc, size, cfg.opacity, &inp, &mut fx, &mut Vec::new());
        if cfg.animations && (np.playing || rainbow_moves(cfg)) {
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }
    }
}

fn layout_default(cfg: &OverlayConfig) -> (f32, f32) {
    layout::panel_size(cfg, false, false, 0.0)
}

/// Réglages d'overlay avec l'accent de la pochette en cours (utile seulement en mode « Couleur de la pochette »).
fn with_cover_accent(cfg: &OverlayConfig, accent: Option<[u8; 3]>) -> OverlayConfig {
    let mut c = cfg.clone();
    if c.color_mode == crate::config::ColorMode::Cover {
        c.cover_accent = accent;
    }
    c
}

fn palette_of(cfg: &OverlayConfig) -> Palette {
    use crate::config::ColorMode;
    use crate::gui::theme::lerp;
    let a = cfg.color.accent(cfg.custom_hue);
    match cfg.color_mode {
        ColorMode::Solid => Palette::derive(a),
        ColorMode::Cover => Palette::derive(cfg.cover_accent.unwrap_or(a)),
        // Fond teinté par la moyenne des deux couleurs ; l'accent proprement dit est calculé à chaque endroit (`paint::Tint`)
        ColorMode::Gradient => Palette::derive(lerp(a, cfg.color2.accent(cfg.custom_hue2), 0.5)),
        ColorMode::Rainbow => Palette::derive([0x8C, 0x8C, 0x94]),
    }
}

/// L'overlay doit-il se redessiner en continu (arc-en-ciel qui tourne) ?
fn rainbow_moves(cfg: &OverlayConfig) -> bool {
    cfg.color_mode == crate::config::ColorMode::Rainbow && cfg.animations
}

fn paint_size(ui: &egui::Ui, cfg: &OverlayConfig, np: Option<&NowPlaying>, family: &egui::FontFamily) -> (f32, f32) {
    let minimal_w = np.map(|n| paint::measure_minimal(ui.painter(), cfg, n, family)).unwrap_or(0.0);
    layout::panel_size(cfg, np.is_some(), np.is_some_and(|n| n.lyric.is_some()), minimal_w)
}

fn send(sh: &Shared, v: serde_json::Value) {
    if let Err(e) = sh.mgr.hub.command_from_gui(v) {
        tracing::debug!("commande de l'overlay refusée : {e}");
    }
}

fn apply_acts(sh: &Shared, ctx: &egui::Context, acts: Vec<Act>) {
    for a in acts {
        match a {
            Act::Prev => send(sh, serde_json::json!({"action": "prev"})),
            // ordre explicite selon l'état affiché (jamais « inverser » : voir Hub::toggle_from_gui)
            Act::Toggle => {
                if let Err(e) = sh.mgr.hub.toggle_from_gui() {
                    tracing::debug!("commande de l'overlay refusée : {e}");
                }
            }
            Act::Next => send(sh, serde_json::json!({"action": "next"})),
            Act::Seek(s) => send(sh, serde_json::json!({"action": "seek", "seconds": s})),
            Act::Volume(v) => send(sh, serde_json::json!({"action": "volume", "value": v})),
            Act::Menu => super::tray::show_main_window(ctx, sh.mgr.window_handle()),
            Act::Playlists => sh.playlists.open(ctx),
        }
    }
}

fn overlay_frame(ui: &mut egui::Ui, sh: &Shared) {
    let ctx = ui.ctx().clone();
    let s = sh.mgr.settings();
    if !s.overlay_enabled {
        return;
    }
    let view = sh.mgr.hub.view();
    let np = now_playing(&view);
    let status = status_of(&view);
    let tex = sh.covers.texture(&ctx, np.as_ref().and_then(|n| n.cover.as_deref()));
    let cfg_owned = with_cover_accent(&s.overlay, sh.covers.accent());
    let cfg = &cfg_owned;
    let moving = sh.moving.load(Ordering::SeqCst);
    let now_ms = sh.epoch.elapsed().as_millis() as u64;
    let anim = cfg.animations;

    let mut fx = sh.fx.lock().unwrap();
    fx.track(np.as_ref(), now_ms);
    let show = moving || !cfg.only_when_playing || fx.recently_playing(np.as_ref(), now_ms);
    let v = fx.visible.update(if show { 1.0 } else { 0.0 }, 9.0, !anim);
    let has_track = np.is_some();
    // paroles à l'écran : redessin plus fréquent pour que le changement de ligne ne traîne pas (250 ms de retard sinon)
    let lyric_live = np.as_ref().is_some_and(|n| n.playing && n.lyric.is_some());
    let family = super::fonts::family(sh.font_ready.load(Ordering::SeqCst));
    let size_units = paint_size(ui, cfg, np.as_ref(), &family);
    let popup_style = matches!(cfg.style, crate::config::OverlayStyle::Classic | crate::config::OverlayStyle::Modern) && cfg.show_buttons && has_track;
    let live = cfg.clickable && !moving && v > 0.4;
    // Volume changé depuis le Stream Deck : le curseur s'ouvre tout seul un instant (même si l'overlay n'est pas cliquable).
    // (dans TOUS les styles : Compact et Minimaliste n'ont pas de curseur à eux, ils montrent alors la même barre)
    let flash = has_track && v > 0.4 && sh.mgr.hub.volume_flash();
    if flash {
        fx.vol_open = true;
        fx.vol_opened_ms = now_ms;
        fx.vol_flashed = true;
    } else if fx.vol_flashed {
        fx.vol_open = false;
        fx.vol_flashed = false;
    }
    let popup_open = ((live && popup_style) || flash || fx.vol_flashed || fx.vol.v > 0.01) && (fx.vol_open || fx.vol.v > 0.01);
    let g = geometry(cfg, screen_size(&ctx), size_units, v, popup_open, moving);

    {
        let mut last = sh.last.lock().unwrap();
        // Clics : traversants, sauf si l'overlay est cliquable / en cours de déplacement (et visible).
        // Un jeu au premier plan passe avant : seul « Déplacer l'overlay », demandé exprès, reste saisissable.
        let takes_mouse = (cfg.clickable || cfg.drag_anywhere || moving) && v > 0.005;
        let pass = !takes_mouse || (!moving && game::in_front());
        if last.passthrough != Some(pass) {
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(pass));
            last.passthrough = Some(pass);
        }
        // Fenêtre : suit exactement le panneau (+ popup / barre d'outils quand ils existent).
        let differs = last.window.is_none_or(|w| (w.min - g.window.min).length() > 0.5 || (w.size() - g.window.size()).length() > 0.5);
        if differs {
            // Position d'abord : agrandie sur place, la fenêtre déborderait de l'écran et le gestionnaire la repousserait.
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(g.window.min));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(g.window.size()));
            last.window = Some(g.window);
            if moving {
                last.move_geo = Some((g.window.min, g.rest.min - g.window.min));
            } else {
                last.move_geo = None; // c'est nous qui avons déplacé la fenêtre : aucun glisser en cours
                last.dragged = false;
            }
            last.outer = None; // c'est nous qui déplaçons : on ne prend pas ce mouvement pour un glisser de l'utilisateur
        }
    }

    let origin = ui.max_rect().min + (g.shown.min - g.window.min);
    let mut acts = Vec::new();
    if v > 0.005 {
        let inp = Input {
            cfg,
            pal: palette_of(cfg),
            np: np.as_ref(),
            status: &status,
            cover: tex.as_ref(),
            now_ms,
            live,
            bottom: g.bottom,
            family,
        };
        paint::draw(ui, origin, g.sc, size_units, cfg.opacity * v, &inp, &mut fx, &mut acts);
    }
    let busy = fx.busy() || flash || (anim && np.as_ref().is_some_and(|n| n.playing)) || (v > 0.005 && rainbow_moves(cfg));
    drop(fx);

    if moving {
        move_ui(ui, sh, &s, &g, origin, size_units);
    } else if cfg.drag_anywhere && v > 0.05 {
        free_drag(&ctx, sh, &g, origin);
    }
    apply_acts(sh, &ctx, acts);

    // Position : mémorisée dès que la fenêtre a été déplacée puis s'est immobilisée (le gestionnaire de fenêtres garde la
    // souris pendant un glisser : on ne peut pas se fier au relâchement du bouton), et à la fin du mode déplacement.
    {
        let mut last = sh.last.lock().unwrap();
        let outer = ctx.input(|i| i.viewport().outer_rect).map(|r| r.min);
        if let Some(p) = outer {
            if last.outer.is_none_or(|(q, _)| (q - p).length() > 0.5) {
                last.outer = Some((p, Instant::now()));
            }
            let stable = last.outer.is_some_and(|(_, t)| t.elapsed() > Duration::from_millis(500));
            let leaving = last.was_moving && !moving;
            if let Some((wm, off)) = last.move_geo {
                let at_rest = (wm - p).length() <= 0.5;
                if last.dragged && (((moving || cfg.drag_anywhere) && stable && !at_rest) || (leaving && !at_rest)) {
                    let panel = p + off;
                    let sc = screen_size(&ctx);
                    let (x, y) = layout::snap(panel.x, panel.y, sc.x, sc.y, g.panel_size.x, g.panel_size.y);
                    sh.mgr.update_overlay(|s| layout::set_from_pixels(&mut s.overlay, x, y, sc.x, sc.y, g.panel_size.x, g.panel_size.y));
                    last.move_geo = None;
                    last.dragged = false;
                }
            }
        }
        last.was_moving = moving;
    }
    let wait = if busy || moving || (cfg.show_visualizer && has_track) { Duration::from_millis(40) } else if has_track && lyric_live { Duration::from_millis(100) } else if has_track { Duration::from_millis(250) } else { Duration::from_secs(1) };
    // saisissable : on regarde souvent si un jeu vient de passer devant
    let takes_mouse = (cfg.clickable || cfg.drag_anywhere) && v > 0.005;
    ctx.request_repaint_after(if takes_mouse { wait.min(Duration::from_millis(200)) } else { wait });
}

/// Déplacement libre : clic gauche maintenu puis glissé sur le panneau (hors boutons et barres, qui gardent leur clic).
fn free_drag(ctx: &egui::Context, sh: &Shared, g: &Geometry, origin: Pos2) {
    let panel = Rect::from_min_size(origin, g.panel_size);
    let (down, press, dragging) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.press_origin(), i.pointer.is_decidedly_dragging()));
    let mut last = sh.last.lock().unwrap();
    if !down {
        last.drag_cmd = false;
        return;
    }
    if last.drag_cmd || !dragging || ctx.dragged_id().is_some() || !press.is_some_and(|p| panel.contains(p)) {
        return;
    }
    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    last.drag_cmd = true;
    last.dragged = true;
    last.move_geo = Some((g.window.min, g.rest.min - g.window.min));
}

/// Mode déplacement : contour, glisser-déposer de la fenêtre entière, « Réinitialiser » et « Terminé ».
fn move_ui(ui: &mut egui::Ui, sh: &Shared, s: &Settings, g: &Geometry, origin: Pos2, size_units: (f32, f32)) {
    let pal = palette_of(&s.overlay);
    let accent = super::theme::c32(pal.accent);
    let panel = Rect::from_min_size(origin, g.panel_size);
    ui.painter().rect_stroke(panel.expand(3.0), CornerRadius::same(8), Stroke::new(2.0, accent), StrokeKind::Outside);
    let drag = ui.interact(panel, ui.scope_id().with("ov-drag"), Sense::click_and_drag());
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        sh.last.lock().unwrap().dragged = true;
    }
    let _ = size_units;
    let Some(tb) = g.toolbar else { return };
    let tb = tb.translate(origin - g.shown.min);
    let p = ui.painter();
    p.rect_filled(tb, CornerRadius::same(6), super::theme::c32(pal.bg));
    p.rect_stroke(tb, CornerRadius::same(6), Stroke::new(1.0, super::theme::c32(pal.border)), StrokeKind::Inside);
    p.text(Pos2::new(tb.left() + 8.0, tb.center().y), Align2::LEFT_CENTER, crate::i18n::ts("Glisse l'overlay"), FontId::proportional(12.0), Color32::from_gray(190));
    let btn = |ui: &mut egui::Ui, x: f32, w: f32, label: &str, id: &str, primary: bool| -> bool {
        let r = Rect::from_min_size(Pos2::new(x, tb.top() + 3.0), Vec2::new(w, tb.height() - 6.0));
        let resp = ui.interact(r, ui.scope_id().with(id), Sense::click());
        let fill = if primary {
            if resp.hovered() { super::theme::c32(pal.accent_hi) } else { accent }
        } else if resp.hovered() {
            super::theme::c32(pal.panel_hi)
        } else {
            super::theme::c32(pal.panel)
        };
        ui.painter().rect_filled(r, CornerRadius::same(5), fill);
        let fg = if primary { super::theme::c32(pal.on_accent) } else { Color32::WHITE };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.0), fg);
        resp.clicked()
    };
    if btn(ui, tb.right() - 70.0 - 6.0, 70.0, crate::i18n::ts("Terminé"), "ov-done", true) {
        sh.moving.store(false, Ordering::SeqCst);
    }
    if btn(ui, tb.right() - 70.0 - 6.0 - 92.0 - 4.0, 92.0, crate::i18n::ts("Réinitialiser"), "ov-reset", false) {
        sh.mgr.update_overlay(|s| {
            s.overlay.position = OverlayPosition::TopRight;
            s.overlay.pos_x = 1.0;
            s.overlay.pos_y = 0.0;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::paint::{Act, Fx, Input, Status};
    use super::*;
    use crate::config::{OverlayStyle, Settings};
    use crate::state::{Flags, Status as HubStatus};
    use serde_json::json;

    fn view(state: Option<serde_json::Value>, age_ms: u128) -> View {
        View { flags: Flags::ALL_ON, status: HubStatus::default(), state, state_age_ms: age_ms, lyrics: None, platform: crate::config::Platform::Deezer, active: vec![crate::config::Platform::Deezer], spotify_app: false, bridge_error: None }
    }

    #[test]
    fn now_playing_interpolates_and_reads_every_field() {
        let v = view(
            Some(json!({"title":" T ","artist":"A","album":"Al","cover":"https://c/x","playing":true,"position":10.0,"duration":100.0,"volume":0.4,"canVolume":true,"canSeek":true})),
            2500,
        );
        let n = now_playing(&v).unwrap();
        assert_eq!((n.title.as_str(), n.artist.as_str(), n.album.as_str(), n.playing), ("T", "A", "Al", true));
        assert!((n.position - 12.5).abs() < 1e-9, "la position avance entre deux messages");
        assert_eq!((n.volume, n.can_volume, n.can_seek), (0.4, true, true));
        let paused = now_playing(&view(Some(json!({"title":"T","playing":false,"position":10.0,"duration":100.0})), 9000)).unwrap();
        assert_eq!(paused.position, 10.0, "en pause la position ne bouge pas");
        assert!(!paused.can_volume && !paused.can_seek, "pas de contrôle annoncé : désactivé");
        let end = now_playing(&view(Some(json!({"title":"T","playing":true,"position":99.0,"duration":100.0})), 9000)).unwrap();
        assert_eq!(end.position, 100.0, "jamais au-delà de la durée");
        assert!(now_playing(&view(None, 0)).is_none());
        assert!(now_playing(&view(Some(json!({"title":"  "})), 0)).is_none());
    }

    #[test]
    fn status_text_follows_the_connection_chain() {
        let mut v = view(None, 0);
        v.flags.running = false;
        assert_eq!(status_of(&v).text, "Services arrêtés");
        v.flags.running = true;
        assert_eq!(status_of(&v).text, "Extension non connectée");
        v.status.extensions = 1;
        assert_eq!(status_of(&v).text, "Ouvre Deezer dans ton navigateur");
        v.state = Some(json!({"title":"T"}));
        assert!(status_of(&v).ok);
        // Spotify : le texte et l'étiquette de source suivent la plateforme, sans « Deezer » nulle part
        v.state = None;
        v.platform = crate::config::Platform::Spotify;
        v.active = vec![crate::config::Platform::Spotify];
        assert_eq!(status_of(&v).text, "Ouvre Spotify dans ton navigateur");
        v.active = vec![crate::config::Platform::Deezer, crate::config::Platform::Spotify];
        assert_eq!(status_of(&v).text, "Ouvre Deezer ou Spotify dans ton navigateur", "plusieurs plateformes actives");
        v.state = Some(json!({"provider":"spotify","title":"T","artist":"A","playing":true,"position":1.0,"duration":100.0}));
        assert_eq!(now_playing(&v).unwrap().service, "Spotify");
        v.state = Some(json!({"title":"T","artist":"A","playing":true,"position":1.0,"duration":100.0}));
        assert_eq!(now_playing(&v).unwrap().service, "Deezer", "ancien script sans provider = Deezer");
    }

    #[test]
    fn window_is_exactly_the_panel_unless_a_popup_or_toolbar_or_slide_needs_room() {
        let cfg = OverlayConfig::default();
        let screen = Vec2::new(1920.0, 1080.0);
        let size = (232.0, 84.0);
        let g = geometry(&cfg, screen, size, 1.0, false, false);
        assert_eq!(g.window, g.rest, "rien d'autre que le panneau : aucune zone transparente à capter les clics");
        assert_eq!(g.rest.min, Pos2::new(1682.0, 6.0));
        assert!(!g.bottom);
        // apparition : le panneau glisse (vers le haut en haut d'écran) et la fenêtre l'englobe
        let g0 = geometry(&cfg, screen, size, 0.0, false, false);
        assert_eq!(g0.shown.min.y, 6.0 - 16.0);
        assert!(g0.window.contains_rect(g0.shown) && g0.window.contains_rect(g0.rest));
        // popup de volume : sous le panneau quand il est en haut, au-dessus quand il est en bas
        let gp = geometry(&cfg, screen, size, 1.0, true, false);
        assert_eq!(gp.popup.unwrap().min.y, 6.0 + 84.0 + 4.0);
        assert!(gp.window.contains_rect(gp.popup.unwrap()));
        let bottom = OverlayConfig { position: OverlayPosition::BottomRight, ..cfg.clone() };
        let gb = geometry(&bottom, screen, size, 1.0, true, true);
        assert!(gb.bottom && gb.popup.unwrap().max.y < gb.rest.min.y, "popup au-dessus");
        assert!(gb.toolbar.unwrap().max.y < gb.rest.min.y);
        // échelle : tout suit
        let big = OverlayConfig { scale: 2.0, ..cfg };
        assert_eq!(geometry(&big, screen, size, 1.0, false, false).rest.size(), Vec2::new(464.0, 168.0));
    }

    // ---------- rendu sans fenêtre ----------
    fn np(playing: bool) -> NowPlaying {
        NowPlaying {
            title: "Un titre".into(),
            artist: "Une artiste".into(),
            album: "Un album".into(),
            cover: None,
            playing,
            position: 65.0,
            duration: 200.0,
            volume: 0.5,
            can_volume: true,
            can_seek: true,
            lyric: None,
            service: "Deezer",
            rate: 1.0,
        }
    }

    fn collect(sh: &egui::Shape, texts: &mut Vec<String>, images: &mut usize) {
        match sh {
            egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => *images += 1,
            egui::Shape::Rect(r) if r.brush.is_some() => *images += 1,
            egui::Shape::Vec(v) => v.iter().for_each(|x| collect(x, texts, images)),
            _ => {}
        }
    }

    struct Harness {
        ctx: egui::Context,
        fx: Fx,
        cfg: OverlayConfig,
        np: Option<NowPlaying>,
        live: bool,
        now: u64,
    }

    struct Frame {
        texts: Vec<String>,
        images: usize,
        acts: Vec<Act>,
        right: f32,
        bottom: f32,
    }

    impl Harness {
        fn new(style: OverlayStyle) -> Self {
            let cfg = OverlayConfig { style, animations: false, ..OverlayConfig::default() };
            Self { ctx: egui::Context::default(), fx: Fx::default(), cfg, np: Some(np(true)), live: false, now: 10_000 }
        }

        fn size(&self) -> (f32, f32) {
            let mut w = 0.0;
            // largeur minimaliste mesurée avec la vraie police (dans un contexte jetable)
            if let Some(n) = &self.np {
                let c = egui::Context::default();
                let mut o = c.run_ui(Default::default(), |ui| w = paint::measure_minimal(ui.painter(), &self.cfg, n, &egui::FontFamily::Proportional));
                o.textures_delta.clear();
            }
            layout::panel_size(&self.cfg, self.np.is_some(), self.np.as_ref().is_some_and(|n| n.lyric.is_some()), w)
        }

        fn frame(&mut self, events: Vec<egui::Event>, cover: bool) -> Frame {
            let size = self.size();
            let tex = cover.then(|| self.ctx.load_texture("t", egui::ColorImage::filled([4, 4], Color32::RED), Default::default()));
            let status = Status { text: "Extension non connectée".into(), ok: false };
            let mut acts = vec![];
            self.fx.track(self.np.as_ref(), self.now);
            self.fx.visible.step(1.0, 9.0, true, 0.0);
            let (cfg, np, live, now) = (&self.cfg, self.np.as_ref(), self.live, self.now);
            let fx = &mut self.fx;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0))), events, ..Default::default() };
            let mut out = self.ctx.run_ui(input, |ui| {
                let inp = Input { cfg, pal: Palette::default(), np, status: &status, cover: tex.as_ref(), now_ms: now, live, bottom: false, family: egui::FontFamily::Proportional };
                paint::draw(ui, Pos2::ZERO, 1.0, size, cfg.opacity, &inp, fx, &mut acts);
            });
            out.textures_delta.clear();
            let (mut texts, mut images) = (vec![], 0);
            let (mut right, mut bottom) = (0.0f32, 0.0f32);
            fn extent(sh: &egui::Shape, r: &mut f32, b: &mut f32) {
                match sh {
                    egui::Shape::Text(t) => {
                        *r = r.max(t.visual_bounding_rect().right());
                        *b = b.max(t.visual_bounding_rect().bottom());
                    }
                    egui::Shape::Vec(v) => v.iter().for_each(|x| extent(x, r, b)),
                    _ => {}
                }
            }
            for cs in &out.shapes {
                collect(&cs.shape, &mut texts, &mut images);
                extent(&cs.shape, &mut right, &mut bottom);
            }
            Frame { texts, images, acts, right, bottom }
        }

        /// Clic complet à `pos` (déplacement, appui, relâchement : trois images).
        fn click(&mut self, pos: Pos2, button: egui::PointerButton) -> Vec<Act> {
            let m = egui::Modifiers::default();
            let mut acts = self.frame(vec![egui::Event::PointerMoved(pos)], false).acts;
            acts.extend(self.frame(vec![egui::Event::PointerButton { pos, button, pressed: true, modifiers: m }], false).acts);
            acts.extend(self.frame(vec![egui::Event::PointerButton { pos, button, pressed: false, modifiers: m }], false).acts);
            acts
        }
    }

    fn has(t: &[String], s: &str) -> bool {
        t.iter().any(|x| x == s)
    }

    #[test]
    fn classic_draws_everything_the_minecraft_overlay_draws() {
        let mut h = Harness::new(OverlayStyle::Classic);
        let f = h.frame(vec![], true);
        for e in ["Un titre", "Une artiste", "Un album", "Deezer", "1:05", "3:20"] {
            assert!(has(&f.texts, e), "{e} manquant dans {:?}", f.texts);
        }
        assert_eq!(f.images, 1, "pochette");
        let f = h.frame(vec![], false);
        assert_eq!(f.images, 0, "pas de pochette reçue : espace réservé (carré + note), pas d'image");
        // chaque option masque son élément
        h.cfg.show_cover = false;
        h.cfg.show_title = false;
        h.cfg.show_album = false;
        h.cfg.show_service = false;
        h.cfg.show_progress = false;
        let f = h.frame(vec![], true);
        assert_eq!(f.images, 0);
        for e in ["Un titre", "Un album", "Deezer", "1:05", "3:20"] {
            assert!(!has(&f.texts, e), "{e} devrait être masqué : {:?}", f.texts);
        }
        assert!(has(&f.texts, "Une artiste"));
    }

    #[test]
    fn every_style_shows_its_own_content() {
        let mut h = Harness::new(OverlayStyle::Compact);
        let f = h.frame(vec![], true);
        assert!(has(&f.texts, "Un titre") && has(&f.texts, "Une artiste"));
        assert!(!has(&f.texts, "1:05") && !has(&f.texts, "Un album"), "compact : ni durées ni album");
        h.cfg.style = OverlayStyle::Minimal;
        let f = h.frame(vec![], true);
        assert!(f.texts.iter().any(|t| t == "Un titre") && f.texts.iter().any(|t| t.contains("Une artiste")), "{:?}", f.texts);
        assert_eq!(f.images, 0, "minimaliste : pas de pochette");
        h.cfg.style = OverlayStyle::Extended;
        let f = h.frame(vec![], true);
        for e in ["Un titre", "Une artiste", "Un album", "En lecture", "50%", "1:05", "3:20", "Deezer"] {
            assert!(has(&f.texts, e), "{e} manquant dans {:?}", f.texts);
        }
        h.np.as_mut().unwrap().playing = false;
        assert!(has(&h.frame(vec![], true).texts, "En pause"));
        h.np.as_mut().unwrap().can_volume = false;
        assert!(has(&h.frame(vec![], true).texts, "–"), "volume indisponible : tiret");
        h.cfg.style = OverlayStyle::Modern;
        let f = h.frame(vec![], true);
        for e in ["Un titre", "Une artiste", "Un album", "1:05", "3:20", "Deezer"] {
            assert!(has(&f.texts, e), "{e} manquant dans {:?}", f.texts);
        }
    }

    #[test]
    fn long_lyric_scrolls_back_and_forth_and_short_ones_stay_put() {
        use super::paint::marquee_offset;
        let over = 64.0;
        assert_eq!(marquee_offset(0.0, over), 0.0, "pause au début");
        assert_eq!(marquee_offset(0.5, over), 0.0);
        let mid = marquee_offset(0.9 + 1.0, over);
        assert!(mid > 20.0 && mid < 44.0, "en route : {mid}");
        assert_eq!(marquee_offset(0.9 + 2.0 + 0.4, over), over, "pause au bout");
        let back = marquee_offset(0.9 + 2.0 + 0.9 + 1.0, over);
        assert!(back > 20.0 && back < 44.0, "retour : {back}");
        assert!(marquee_offset(0.9 + 2.0 + 0.9 + 2.0 + 0.1, over) < 1.0, "recommence à zéro");
        for t in 0..400 {
            let o = marquee_offset(t as f64 * 0.1, over);
            assert!((0.0..=over).contains(&o));
        }
    }

    #[test]
    fn lyrics_strip_appears_under_the_three_big_styles_only_and_follows_the_option() {
        for st in [OverlayStyle::Classic, OverlayStyle::Extended, OverlayStyle::Modern] {
            let mut h = Harness::new(st);
            let base = h.size().1;
            h.np.as_mut().unwrap().lyric = Some("Une ligne de paroles".into());
            assert_eq!(h.size().1, base + 16.0, "{st:?} : la bande ajoute 16 unités");
            let f = h.frame(vec![], true);
            assert!(has(&f.texts, "Une ligne de paroles"), "{st:?} : {:?}", f.texts);
            h.cfg.show_lyrics = false;
            assert_eq!(h.size().1, base, "{st:?} : option décochée");
            assert!(!has(&h.frame(vec![], true).texts, "Une ligne de paroles"));
        }
        for st in [OverlayStyle::Compact, OverlayStyle::Minimal] {
            let mut h = Harness::new(st);
            h.np.as_mut().unwrap().lyric = Some("Une ligne de paroles".into());
            assert!(!has(&h.frame(vec![], true).texts, "Une ligne de paroles"), "{st:?} : pas de place pour les paroles");
        }
        // passage instrumental : bande présente mais vide, rien d'autre ne bouge
        let mut h = Harness::new(OverlayStyle::Classic);
        h.np.as_mut().unwrap().lyric = Some(String::new());
        assert_eq!(h.size().1, 84.0 + 16.0);
    }

    #[test]
    fn lyric_line_comes_from_the_hub_only_for_the_same_track() {
        let st = json!({"title":"T","artist":"A","album":"Al","duration":200.0,"playing":true,"position":10.0});
        let (key, _) = crate::lyrics::track_key(&st).unwrap();
        let lines = std::sync::Arc::new(crate::lyrics::parse_lrc("[00:08.00]A\n[00:12.00]B"));
        let mut v = view(Some(st.clone()), 0);
        assert_eq!(now_playing(&v).unwrap().lyric, None, "pas de paroles reçues");
        v.lyrics = Some((key.clone(), lines.clone()));
        assert_eq!(now_playing(&v).unwrap().lyric.as_deref(), Some("A"));
        let mut later = view(Some(st.clone()), 11_000);
        later.lyrics = Some((key, lines.clone()));
        assert_eq!(now_playing(&later).unwrap().lyric.as_deref(), Some("B"), "la ligne suit la position interpolée");
        let mut other = view(Some(json!({"title":"Autre","artist":"A","album":"Al","duration":200.0,"playing":true,"position":10.0})), 0);
        other.lyrics = Some(("ancienne clé".into(), lines));
        assert_eq!(now_playing(&other).unwrap().lyric, None, "paroles d'un autre morceau : jamais affichées");
    }

    #[test]
    fn title_and_artist_options_work_in_every_style() {
        for st in [OverlayStyle::Classic, OverlayStyle::Compact, OverlayStyle::Minimal, OverlayStyle::Extended, OverlayStyle::Modern] {
            let mut h = Harness::new(st);
            let all = h.frame(vec![], true).texts.join("|");
            assert!(all.contains("Un titre") && all.contains("Une artiste"), "{st:?} : {all}");
            h.cfg.show_title = false;
            let t = h.frame(vec![], true).texts.join("|");
            assert!(!t.contains("Un titre") && t.contains("Une artiste"), "{st:?} sans titre : {t}");
            h.cfg.show_title = true;
            h.cfg.show_artist = false;
            let a = h.frame(vec![], true).texts.join("|");
            assert!(a.contains("Un titre") && !a.contains("Une artiste") && !a.contains("Artiste inconnu"), "{st:?} sans artiste : {a}");
            h.cfg.show_title = false;
            let none = h.frame(vec![], true).texts.join("|");
            assert!(!none.contains("Un titre") && !none.contains("Une artiste"), "{st:?} ni l'un ni l'autre : {none}");
        }
    }

    #[test]
    fn panel_background_does_not_stack_with_its_border_when_transparent() {
        // Un contour plein sous le fond transparaîtrait à travers lui : le contour doit être un trait, pas un rectangle plein.
        let mut h = Harness::new(OverlayStyle::Classic);
        h.cfg.opacity = 0.3;
        let size = h.size();
        let status = Status { text: String::new(), ok: false };
        let mut acts = vec![];
        h.fx.track(h.np.as_ref(), h.now);
        h.fx.visible.step(1.0, 9.0, true, 0.0);
        let (cfg, np, now) = (&h.cfg, h.np.as_ref(), h.now);
        let fx = &mut h.fx;
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0))), ..Default::default() };
        let mut out = h.ctx.run_ui(input, |ui| {
            let inp = Input { cfg, pal: Palette::default(), np, status: &status, cover: None, now_ms: now, live: false, bottom: false, family: egui::FontFamily::Proportional };
            paint::draw(ui, Pos2::ZERO, 1.0, size, cfg.opacity, &inp, fx, &mut acts);
        });
        out.textures_delta.clear();
        let mut filled_big = 0;
        fn walk(sh: &egui::Shape, n: &mut usize, w: f32) {
            match sh {
                egui::Shape::Rect(r) if r.fill.a() > 0 && r.rect.width() >= w - 0.5 => *n += 1,
                egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, n, w)),
                _ => {}
            }
        }
        for sh in &out.shapes {
            walk(&sh.shape, &mut filled_big, 232.0);
        }
        assert_eq!(filled_big, 1, "un seul rectangle plein couvre le panneau");
    }

    #[test]
    fn without_music_each_style_shows_the_connection_status() {
        for st in OverlayStyle::ALL {
            let mut h = Harness::new(st);
            h.np = None;
            let f = h.frame(vec![], false);
            assert!(f.texts.iter().any(|t| t.contains("Extension")), "{st:?} : {:?}", f.texts);
            if !matches!(st, OverlayStyle::Compact | OverlayStyle::Minimal) {
                assert!(has(&f.texts, "Music Compagnon"), "{st:?}");
            }
        }
    }

    #[test]
    fn long_titles_are_truncated_inside_the_panel_for_every_style() {
        for st in OverlayStyle::ALL {
            let mut h = Harness::new(st);
            let n = h.np.as_mut().unwrap();
            n.title = "Un titre absolument interminable qui ne tiendra jamais dans le panneau de l'overlay".into();
            n.artist = "Un nom d'artiste lui aussi beaucoup trop long pour tenir dans le panneau".into();
            n.album = "Un album au nom démesuré qui dépasse aussi largement la place disponible ici".into();
            let (w, hh) = h.size();
            let f = h.frame(vec![], true);
            assert!(f.right <= w + 1.0, "{st:?} : texte jusqu'à {} pour un panneau de {w}", f.right);
            assert!(f.bottom <= hh + 4.0, "{st:?} : texte jusqu'à {} pour une hauteur de {hh}", f.bottom);
            assert!(f.texts.iter().any(|t| t.ends_with('…')), "{st:?} : tronqué avec « … »");
        }
    }

    #[test]
    fn nothing_reacts_when_the_overlay_is_not_clickable() {
        let mut h = Harness::new(OverlayStyle::Classic);
        h.live = false;
        assert!(h.click(Pos2::new(88.0, 49.0), egui::PointerButton::Primary).is_empty());
    }

    #[test]
    fn classic_buttons_bar_and_volume_popup_send_the_right_actions() {
        let mut h = Harness::new(OverlayStyle::Classic);
        h.live = true;
        let p = egui::PointerButton::Primary;
        // positions du mod : boutons y = 42, taille 14 ; texte à x = 64 (pochette affichée)
        assert_eq!(h.click(Pos2::new(64.0 + 7.0, 49.0), p), vec![Act::Prev]);
        assert_eq!(h.click(Pos2::new(64.0 + 17.0 + 7.0, 49.0), p), vec![Act::Toggle]);
        assert_eq!(h.click(Pos2::new(64.0 + 34.0 + 7.0, 49.0), p), vec![Act::Next]);
        assert_eq!(h.click(Pos2::new(232.0 - 8.0 - 7.0, 49.0), p), vec![Act::Menu]);
        assert_eq!(h.click(Pos2::new(232.0 - 8.0 - 14.0 - 3.0 - 7.0, 49.0), p), vec![Act::Playlists], "bouton playlists, à gauche du menu");
        // barre de progression : x = 8 + (232-16) * 0,5 = 116 → moitié de 200 s
        let acts = h.click(Pos2::new(116.0, 65.0), p);
        assert!(matches!(acts.as_slice(), [Act::Seek(s)] if (s - 100.0).abs() < 2.0), "{acts:?}");
        // volume : le bouton ouvre le popup (dessiné sous le panneau), puis on règle le niveau dedans
        assert!(h.click(Pos2::new(64.0 + 56.0 + 7.0, 49.0), p).is_empty());
        assert!(h.fx.vol_open);
        h.frame(vec![], false);
        // popup : x = 232-124-8 = 100, y = 84+4 = 88 ; barre de x+22 sur 88 de large → milieu = 100+22+44 = 166
        let acts = h.click(Pos2::new(166.0, 97.0), p);
        assert!(matches!(acts.as_slice(), [Act::Volume(v)] if (v - 0.5).abs() < 0.05), "{acts:?}");
    }

    #[test]
    fn seeking_and_volume_are_ignored_when_deezer_says_they_are_unavailable() {
        let mut h = Harness::new(OverlayStyle::Classic);
        h.live = true;
        let n = h.np.as_mut().unwrap();
        n.can_seek = false;
        n.can_volume = false;
        assert!(h.click(Pos2::new(116.0, 65.0), egui::PointerButton::Primary).is_empty());
        h.cfg.style = OverlayStyle::Extended;
        // curseur de volume de l'étendu : x = 98..194, y = 64..80
        assert!(h.click(Pos2::new(150.0, 72.0), egui::PointerButton::Primary).is_empty());
    }

    #[test]
    fn compact_and_minimal_panel_click_toggles_and_right_click_opens_the_menu() {
        for st in [OverlayStyle::Compact, OverlayStyle::Minimal] {
            let mut h = Harness::new(st);
            h.live = true;
            assert_eq!(h.click(Pos2::new(60.0, 6.0), egui::PointerButton::Primary), vec![Act::Toggle], "{st:?}");
            assert_eq!(h.click(Pos2::new(60.0, 6.0), egui::PointerButton::Secondary), vec![Act::Menu], "{st:?}");
            h.np = None;
            assert_eq!(h.click(Pos2::new(60.0, 6.0), egui::PointerButton::Primary), vec![Act::Menu], "{st:?} : rien ne joue → menu");
        }
    }

    #[test]
    fn compact_progress_bar_is_visual_only() {
        let mut h = Harness::new(OverlayStyle::Compact);
        h.live = true;
        // barre fine : x 4..146, zone de clic y 22..30 — purement visuelle : ni déplacement dans le morceau, ni lecture / pause
        let acts = h.click(Pos2::new(75.0, 26.0), egui::PointerButton::Primary);
        assert!(acts.is_empty(), "la barre du mode compact ne réagit à aucun clic : {acts:?}");
    }

    #[test]
    fn animations_off_means_no_motion_and_fade_follows_track_changes() {
        let mut fx = Fx::default();
        fx.track(Some(&np(true)), 1000);
        assert_eq!(fx.track_changed_ms, 1000);
        fx.track(Some(&np(true)), 5000);
        assert_eq!(fx.track_changed_ms, 1000, "même piste : pas de nouveau fondu");
        let mut other = np(true);
        other.title = "Autre".into();
        fx.track(Some(&other), 6000);
        assert_eq!(fx.track_changed_ms, 6000);
        // « seulement en lecture » : 4 s de grâce après la pause, comme dans le mod
        let paused = NowPlaying { playing: false, ..other.clone() };
        fx.track(Some(&other), 7000);
        assert!(fx.recently_playing(Some(&paused), 10_900));
        assert!(!fx.recently_playing(Some(&paused), 11_100));
        assert!(!fx.recently_playing(None, 7000));
        let mut a = paint::Anim::new(0.0);
        assert_eq!(a.step(1.0, 9.0, true, 0.016), 1.0, "instantané sans animations");
        let mut b = paint::Anim::new(0.0);
        let v = b.step(1.0, 9.0, false, 0.05);
        assert!(v > 0.3 && v < 0.5, "exponentielle : {v}");
    }

    #[test]
    fn settings_defaults_match_the_mod() {
        let s = Settings::default();
        assert_eq!(s.overlay.style, OverlayStyle::Classic);
        assert_eq!((s.overlay.scale, s.overlay.opacity), (1.0, 0.92));
        assert!(s.overlay.clickable, "overlay cliquable par défaut");
    }
}
