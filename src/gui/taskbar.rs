//! Panneau de contrôle dans la barre des tâches Windows : une petite fenêtre sans bordure, transparente, sans prise de focus,
//! posée sur la partie libre de la barre (cover, titre, artiste, précédent / lecture-pause / suivant, fine ligne de
//! progression), comme le font les « flyouts » multimédias de la barre des tâches.
//!
//! - La fenêtre n'existe que si l'option est ON, qu'une musique est détectée et que la barre est visible
//!   (masquée en plein écran / présentation, barre verticale ou masquée automatiquement).
//! - Windows range la barre au-dessus des fenêtres « toujours au premier plan » dès qu'on clique dessus : le panneau
//!   est donc remis au premier plan toutes les ~500 ms (sans jamais voler le focus).
//! - La logique de placement (`place`) est pure et testée ; seuls les appels Win32 (module `win`) sont propres à Windows.

use super::covers::CoverSet;
use crate::config::{Settings, TaskbarSide};
use crate::manager::Manager;
use crate::state::View;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Stroke, Vec2, ViewportBuilder, ViewportId,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Taille de référence du panneau, en points (réduite proportionnellement si la barre est plus basse).
const W: f32 = 290.0;
const H: f32 = 40.0;
const TITLE: &str = "Music Compagnon — Barre des tâches";
const FLYOUT_TITLE: &str = "Music Compagnon — Menu de la barre des tâches";
/// Espace entre le menu et le haut de la barre des tâches (pixels à 100 %).
const FLYOUT_GAP: i32 = 8;
/// Durée de l'animation « nouvelle musique » et hauteur de la carte (points, avant échelle).
const ANNOUNCE_SECS: f32 = 4.0;
const ANNOUNCE_H: f32 = H;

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

/// Ce qu'on sait de la barre des tâches (pixels physiques).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Env {
    pub bar: PxRect,
    /// Bord droit utilisable (début de la zone de notification) ; `bar.right` si inconnu.
    pub anchor_right: i32,
    /// Échelle Windows de la barre (1.0 = 100 %).
    pub scale: f32,
    /// Plein écran, présentation, barre introuvable / masquée : le panneau ne s'affiche pas.
    pub hidden: bool,
    /// Thème Windows clair : texte sombre.
    pub light: bool,
    /// Couleur d'accentuation de Windows.
    pub accent: [u8; 3],
    /// Étendue (gauche, droite) des icônes d'applications de la barre, si connue : le panneau ne se pose jamais dessus.
    pub icons: Option<(i32, i32)>,
}

/// Rectangle de la fenêtre (pixels physiques) et facteur d'échelle du dessin. `None` si la barre est verticale ou trop basse.
#[cfg(test)]
pub fn place(bar: PxRect, anchor_right: i32, side: TaskbarSide, offset: u32, scale: f32, ppp: f32) -> Option<(PxRect, f32)> {
    place_w(bar, anchor_right, side, offset, scale, ppp, W)
}

/// Largeur ajoutée au panneau (points, échelle 1) quand le visualiseur est affiché, à droite des boutons.
pub const VIZ_W: f32 = 56.0;

/// Comme `place`, pour un panneau de `w_units` points de large (échelle 1).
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

/// Largeur minimale du panneau (points, à l'échelle 1) : pochette, un bout de titre et les trois boutons.
pub const MIN_W: f32 = 170.0;

/// Étendue des icônes, toujours à jour (jamais mise en cache avec le reste de l'état de la barre).
#[cfg(windows)]
fn live_icons() -> Option<(i32, i32)> {
    icons::peek()
}

#[cfg(not(windows))]
fn live_icons() -> Option<(i32, i32)> {
    fake_icons()
}

/// Écarte le panneau des icônes d'applications. S'il les touche, il se RÉTRÉCIT pour tenir dans la place libre (jamais sous
/// `min_w` pixels) : à gauche des icônes si c'est possible (côté gauche), sinon à leur droite, avant la zone de notification
/// (`limit`). `None` : vraiment plus de place, le panneau se masque.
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

/// Emplacement final du panneau : `place` puis `fit_icons`.
fn layout(env: &Env, s: &Settings, ppp: f32) -> Option<(PxRect, f32)> {
    let w_units = if s.taskbar.show_visualizer { W + VIZ_W } else { W };
    let (px, k) = place_w(env.bar, env.anchor_right, s.taskbar.side, s.taskbar.offset, env.scale, ppp, w_units)?;
    let gap = (6.0 * env.scale).round() as i32;
    let min_w = (MIN_W * k * ppp).round() as i32;
    let px = fit_icons(px, s.taskbar.side, env.icons, env.anchor_right.clamp(env.bar.left, env.bar.right), gap, min_w)?;
    Some((px, k))
}

/// Pourquoi le panneau n'est pas affiché (pastille des réglages).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hidden {
    No,
    Fullscreen,
    NoRoom,
    NoBar,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Act {
    Prev,
    Toggle,
    Next,
    Open,
}

struct Shared {
    mgr: Arc<Manager>,
    covers: CoverSet,
    family: Mutex<FontFamily>,
    env: Mutex<Option<(Instant, Env)>>,
    shown: AtomicBool,
    hidden: std::sync::atomic::AtomicU8,
    #[cfg_attr(not(windows), allow(dead_code))]
    waker_set: AtomicBool,
    last_applied: Mutex<Option<(PxRect, Instant)>>,
    overlay: super::overlay::Overlay,
    /// Menu (overlay moderne) ouvert au-dessus du panneau.
    flyout_open: AtomicBool,
    flyout_applied: Mutex<Option<(PxRect, Instant)>>,
    /// Dernière position du panneau (pixels), pour placer le menu au-dessus.
    panel_px: Mutex<Option<PxRect>>,
    /// Animation « nouvelle musique » : titre annoncé et début.
    announce: Mutex<(Option<String>, Option<Instant>)>,
}

#[derive(Clone)]
pub struct Taskbar {
    sh: Arc<Shared>,
    ctx: Arc<Mutex<Option<egui::Context>>>,
}

impl Taskbar {
    pub fn new(mgr: Arc<Manager>, covers: CoverSet, overlay: super::overlay::Overlay) -> Self {
        Self {
            ctx: Arc::default(),
            sh: Arc::new(Shared {
                mgr,
                covers,
                family: Mutex::new(FontFamily::Proportional),
                env: Mutex::new(None),
                shown: AtomicBool::new(false),
                hidden: std::sync::atomic::AtomicU8::new(0),
                waker_set: AtomicBool::new(false),
                last_applied: Mutex::new(None),
                overlay,
                flyout_open: AtomicBool::new(false),
                flyout_applied: Mutex::new(None),
                panel_px: Mutex::new(None),
                announce: Mutex::new((None, None)),
            }),
        }
    }

    /// Le panneau est affiché en ce moment (pour la pastille des réglages).
    pub fn is_shown(&self) -> bool {
        self.sh.shown.load(Ordering::SeqCst)
    }

    /// Raison pour laquelle le panneau est masqué alors qu'il devrait s'afficher.
    pub fn hidden_reason(&self) -> Hidden {
        match self.sh.hidden.load(Ordering::SeqCst) {
            1 => Hidden::Fullscreen,
            2 => Hidden::NoRoom,
            3 => Hidden::NoBar,
            _ => Hidden::No,
        }
    }

    /// Appelé à chaque image de la fenêtre principale : crée la fenêtre quand il y a lieu, l'abandonne sinon (egui la détruit).
    pub fn update(&self, ctx: &egui::Context, family: FontFamily, view: &View) {
        *self.sh.family.lock().unwrap() = family;
        *self.ctx.lock().unwrap() = Some(ctx.clone());
        let s = self.sh.mgr.settings();
        let wanted = s.taskbar_enabled && view.flags.running && super::overlay::now_playing(view).is_some();
        let env = if wanted { self.env() } else { None };
        let why = match env {
            None => Hidden::NoBar,
            Some(e) if e.hidden => Hidden::Fullscreen,
            Some(e) if layout(&e, &s, e.scale).is_none() => Hidden::NoRoom,
            Some(_) => Hidden::No,
        };
        let show = wanted && why == Hidden::No;
        self.sh.shown.store(show, Ordering::SeqCst);
        self.sh.hidden.store(if wanted { why as u8 } else { 0 }, Ordering::SeqCst);
        if !show {
            *self.sh.last_applied.lock().unwrap() = None;
            self.sh.close_flyout();
            return;
        }
        self.detect_new_track(view);
        #[cfg(windows)]
        if !self.sh.waker_set.swap(true, Ordering::SeqCst) {
            let ctx = ctx.clone();
            let sh = self.sh.clone();
            icons::on_change(Box::new(move || {
                ctx.request_repaint();
                // jamais vers une fenêtre qui n'existe pas (egui en créerait une vide : « egui window »)
                if sh.shown.load(Ordering::SeqCst) {
                    ctx.request_repaint_of(ViewportId::from_hash_of("music-compagnon-taskbar"));
                }
            }));
        }
        let builder = ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size(Vec2::splat(1.0))
            .with_position(Pos2::ZERO)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop)
            .with_taskbar(false)
            .with_active(false);
        let sh = self.sh.clone();
        ctx.show_viewport_deferred(ViewportId::from_hash_of("music-compagnon-taskbar"), builder, move |ui, _| frame(ui, &sh));
        if self.sh.flyout_open.load(Ordering::SeqCst) {
            let builder = ViewportBuilder::default()
                .with_title(FLYOUT_TITLE)
                .with_inner_size(Vec2::splat(1.0))
                .with_position(Pos2::ZERO)
                .with_decorations(false)
                .with_transparent(true)
                .with_resizable(false)
                .with_window_level(egui::WindowLevel::AlwaysOnTop)
                .with_taskbar(false)
                .with_active(false);
            let sh = self.sh.clone();
            ctx.show_viewport_deferred(ViewportId::from_hash_of("music-compagnon-taskbar-flyout"), builder, move |ui, _| flyout_frame(ui, &sh));
        }
    }

    /// Une nouvelle musique (titre ou artiste différent) qui joue déclenche l'animation au-dessus du panneau.
    fn detect_new_track(&self, view: &View) {
        let Some(np) = super::overlay::now_playing(view) else { return };
        if !np.playing {
            return;
        }
        let key = format!("{}\u{1}{}", np.title, np.artist);
        let mut a = self.sh.announce.lock().unwrap();
        if a.0.as_deref() != Some(key.as_str()) {
            *a = (Some(key), Some(Instant::now()));
            drop(a);
            self.ctx_repaint_announce();
        }
    }

    fn ctx_repaint_announce(&self) {
        if let Some(c) = self.ctx.lock().unwrap().as_ref() {
            if self.sh.shown.load(Ordering::SeqCst) {
                c.request_repaint_of(ViewportId::from_hash_of("music-compagnon-taskbar"));
            } else {
                c.request_repaint();
            }
        }
    }

    /// État de la barre, relu au plus toutes les 500 ms.
    fn env(&self) -> Option<Env> {
        let mut g = self.sh.env.lock().unwrap();
        if let Some((t, e)) = *g
            && t.elapsed() < Duration::from_millis(500) {
                return Some(Env { icons: live_icons(), ..e });
            }
        let e = query_env();
        *g = e.map(|e| (Instant::now(), e));
        e
    }
}

impl Shared {
    /// Avancement (0..1) de l'animation « nouvelle musique », `None` si elle est finie / pas en cours.
    fn announce_progress(&self) -> Option<f32> {
        let t = self.announce.lock().unwrap().1?.elapsed().as_secs_f32();
        (t < ANNOUNCE_SECS).then_some(t / ANNOUNCE_SECS)
    }

    fn close_flyout(&self) {
        if self.flyout_open.swap(false, Ordering::SeqCst) {
            self.overlay.flyout_reset();
        }
        *self.flyout_applied.lock().unwrap() = None;
    }
}

fn send(sh: &Shared, v: serde_json::Value) {
    if let Err(e) = sh.mgr.hub.command_from_gui(v) {
        tracing::debug!("commande de la barre des tâches refusée : {e}");
    }
}

fn apply(sh: &Shared, ctx: &egui::Context, acts: Vec<Act>) {
    for a in acts {
        match a {
            Act::Prev => send(sh, serde_json::json!({"action": "prev"})),
            Act::Next => send(sh, serde_json::json!({"action": "next"})),
            Act::Toggle => {
                if let Err(e) = sh.mgr.hub.toggle_from_gui() {
                    tracing::debug!("commande de la barre des tâches refusée : {e}");
                }
            }
            Act::Open => {
                // clic sur le panneau : ouvre / ferme le menu (overlay moderne) au-dessus de la barre
                if sh.flyout_open.load(Ordering::SeqCst) {
                    sh.close_flyout();
                } else {
                    sh.flyout_open.store(true, Ordering::SeqCst);
                    sh.announce.lock().unwrap().1 = None;
                }
                ctx.request_repaint();
            }
        }
    }
}

fn frame(ui: &mut egui::Ui, sh: &Shared) {
    let ctx = ui.ctx().clone();
    let s = sh.mgr.settings();
    let view = sh.mgr.hub.view();
    let Some(np) = super::overlay::now_playing(&view) else { return };
    let Some(env) = sh.env.lock().unwrap().map(|(_, e)| Env { icons: live_icons(), ..e }) else { return };
    let ppp = ctx.pixels_per_point();
    let Some((px, k)) = layout(&env, &s, ppp) else { return };
    *sh.panel_px.lock().unwrap() = Some(px);

    // animation « nouvelle musique » : la fenêtre s'agrandit vers le haut, le panneau reste exactement à sa place
    let anim = sh.announce_progress().filter(|_| !sh.flyout_open.load(Ordering::SeqCst));
    let card_h_px = (ANNOUNCE_H * k * ppp).round() as i32;
    let win = if anim.is_some() { panel_with_card(env.bar, px, card_h_px, env.scale) } else { px };
    place_window(&sh.last_applied, TITLE, &ctx, win, ppp);

    let family = sh.family.lock().unwrap().clone();
    let tex = np.cover.as_deref().and_then(|u| sh.covers.texture(&ctx, u));
    let top = ui.max_rect().min;
    let panel_off = (px.top - win.top) as f32 / ppp;
    let wpt = px.w() as f32 / ppp; // largeur réelle (le panneau rétrécit quand la barre est pleine)
    let area = Rect::from_min_size(top + Vec2::new(0.0, panel_off), Vec2::new(wpt, H * k));
    let mut acts = Vec::new();
    // visualiseur : une bande à droite des boutons (absente si la barre est trop pleine et que le panneau a dû rétrécir)
    let viz_w = VIZ_W * k;
    let room = s.taskbar.show_visualizer && area.width() >= (MIN_W + VIZ_W) * k;
    let (main, viz_rect) = if room {
        (Rect::from_min_size(area.min, Vec2::new(area.width() - viz_w, area.height())), Some(Rect::from_min_max(Pos2::new(area.right() - viz_w + 2.0 * k, area.top() + 8.0 * k), Pos2::new(area.right() - 8.0 * k, area.bottom() - 8.0 * k))))
    } else {
        (area, None)
    };
    draw(ui, main, k, &np, tex.as_ref(), env.light, s.taskbar.show_progress, &family, &mut acts);
    let viz = viz_rect.is_some() && np.playing;
    if let (Some(r), true) = (viz_rect, viz) {
        let acc = super::theme::c32(super::theme::get().accent_hi);
        let lv = crate::visualizer::levels();
        super::vizdraw::paint(ui.painter(), s.taskbar.visualizer_style, &lv, r, Color32::from_rgba_unmultiplied(acc.r(), acc.g(), acc.b(), 190));
    }
    if let Some(p) = anim {
        let (alpha, _) = announce_curve(p);
        let card = Rect::from_min_size(top, Vec2::new(wpt, ANNOUNCE_H * k));
        ui.scope(|ui| {
            ui.set_opacity(alpha);
            draw_announce(ui, card, k, &np, tex.as_ref(), env.light, &family);
        });
        ctx.request_repaint_after(Duration::from_millis(16));
    } else {
        ctx.request_repaint_after(Duration::from_millis(if viz { 33 } else if np.playing { 250 } else { 500 }));
    }
    apply(sh, &ctx, acts);
}

/// Dessine le panneau dans `area` (points) ; remplit `acts` avec les clics.
#[allow(clippy::too_many_arguments)]
fn draw(ui: &mut egui::Ui, area: Rect, k: f32, np: &super::overlay::NowPlaying, cover: Option<&egui::TextureHandle>, light: bool, progress: bool, family: &FontFamily, acts: &mut Vec<Act>) {
    let (fg, dim) = if light {
        (Color32::from_rgb(20, 20, 20), Color32::from_rgb(90, 90, 90))
    } else {
        (Color32::WHITE, Color32::from_rgb(190, 190, 190))
    };
    let hover_fill = if light { Color32::from_black_alpha(22) } else { Color32::from_white_alpha(26) };
    let pad = 4.0 * k;
    let cover_sz = area.height() - 2.0 * pad - if progress { 4.0 * k } else { 0.0 };
    let btn = 28.0 * k;
    let btns_w = btn * 3.0;

    // zone entière : un clic ouvre la fenêtre principale (les boutons passent devant)
    let body = ui.interact(area, ui.make_persistent_id("tb-body"), Sense::click());
    if body.hovered() {
        ui.painter().rect_filled(area, CornerRadius::same((6.0 * k) as u8), hover_fill);
    }
    if body.clicked() {
        acts.push(Act::Open);
    }

    let cover_rect = Rect::from_min_size(area.min + Vec2::new(pad, pad), Vec2::splat(cover_sz));
    match cover {
        Some(t) => {
            egui::Image::new(t).corner_radius(CornerRadius::same((4.0 * k) as u8)).paint_at(ui, cover_rect);
        }
        None => {
            ui.painter().rect_filled(cover_rect, CornerRadius::same((4.0 * k) as u8), hover_fill);
            ui.painter().text(cover_rect.center(), Align2::CENTER_CENTER, "♪", FontId::new(16.0 * k, FontFamily::Proportional), dim);
        }
    }

    // texte (tronqué avec « … »)
    let tx = cover_rect.right() + 8.0 * k;
    let tw = (area.right() - btns_w - pad - tx).max(10.0);
    let title_pos = Pos2::new(tx, area.top() + if np.artist.is_empty() { area.height() * 0.5 - 8.0 * k } else { 4.0 * k });
    text_line(ui, title_pos, tw, &np.title, FontId::new(13.0 * k, family.clone()), fg);
    if !np.artist.is_empty() {
        text_line(ui, Pos2::new(tx, title_pos.y + 17.0 * k), tw, &np.artist, FontId::new(11.0 * k, family.clone()), dim);
    }

    // boutons
    let by = area.top() + (area.height() - if progress { 4.0 * k } else { 0.0 } - btn) / 2.0;
    let bx = area.right() - pad - btns_w;
    for (i, (id, act)) in [("prev", Act::Prev), ("toggle", Act::Toggle), ("next", Act::Next)].into_iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(bx + i as f32 * btn, by), Vec2::splat(btn));
        let resp = ui.interact(r, ui.make_persistent_id(("tb", id)), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r.shrink(1.0 * k), CornerRadius::same((6.0 * k) as u8), hover_fill);
        }
        icon(ui, r.center(), 6.0 * k, act, np.playing, fg);
        if resp.clicked() {
            acts.push(act);
        }
    }

    if progress && np.duration > 0.0 {
        let y = area.bottom() - 3.0 * k;
        let track = Rect::from_min_max(Pos2::new(area.left() + pad, y - 1.5 * k), Pos2::new(area.right() - pad, y + 1.5 * k));
        ui.painter().rect_filled(track, CornerRadius::same(2), Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 70));
        let fill = Rect::from_min_max(track.min, Pos2::new(track.left() + track.width() * np.progress(), track.bottom()));
        ui.painter().rect_filled(fill, CornerRadius::same(2), fg);
    }
}

fn text_line(ui: &egui::Ui, pos: Pos2, max_w: f32, text: &str, font: FontId, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: max_w, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(pos, galley, color);
}

/// Icônes dessinées à la main (indépendantes de la police) : triangles et barres.
fn icon(ui: &egui::Ui, c: Pos2, r: f32, act: Act, playing: bool, col: Color32) {
    let p = ui.painter();
    let tri = |x: f32, dir: f32| {
        p.add(egui::Shape::convex_polygon(
            vec![Pos2::new(x + dir * r, c.y), Pos2::new(x - dir * r * 0.7, c.y - r), Pos2::new(x - dir * r * 0.7, c.y + r)],
            col,
            Stroke::NONE,
        ));
    };
    match act {
        Act::Toggle if playing => {
            for dx in [-0.55, 0.55] {
                p.rect_filled(Rect::from_center_size(Pos2::new(c.x + dx * r, c.y), Vec2::new(r * 0.6, r * 2.0)), CornerRadius::same(1), col);
            }
        }
        Act::Toggle => tri(c.x + r * 0.15, 1.0),
        Act::Prev => {
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x - r * 0.9, c.y), Vec2::new(r * 0.35, r * 2.0)), CornerRadius::same(1), col);
            tri(c.x - r * 0.1, -1.0);
        }
        Act::Next => {
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x + r * 0.9, c.y), Vec2::new(r * 0.35, r * 2.0)), CornerRadius::same(1), col);
            tri(c.x + r * 0.1, 1.0);
        }
        Act::Open => {}
    }
}

/// Courbe de l'animation : (opacité, décalage vertical 0..1 où 1 = tout en bas) pour un avancement `p` de 0 à 1.
/// Entrée : glisse vers le haut en fondu (0 – 10 %) ; maintien ; sortie : fondu (85 – 100 %).
pub fn announce_curve(p: f32) -> (f32, f32) {
    let p = p.clamp(0.0, 1.0);
    let enter = (p / 0.10).min(1.0);
    let ease = 1.0 - (1.0 - enter).powi(3);
    let leave = ((p - 0.85) / 0.15).clamp(0.0, 1.0);
    (ease * (1.0 - leave), 1.0 - ease)
}

/// Fenêtre du panneau pendant l'animation : même largeur et même bord gauche, prolongée vers le haut pour contenir la carte, qui
/// se pose juste au-dessus de la barre des tâches (2 px), jamais dessus. Une SEULE fenêtre : en ouvrir / déplacer une seconde
/// fait ressortir la barre des tâches au-dessus du panneau (clignotement).
pub fn panel_with_card(bar: PxRect, panel: PxRect, card_h: i32, scale: f32) -> PxRect {
    let gap = (2.0 * scale).round() as i32;
    PxRect { left: panel.left, top: bar.top - gap - card_h, right: panel.right, bottom: panel.bottom }
}

fn draw_announce(ui: &mut egui::Ui, card: Rect, k: f32, np: &super::overlay::NowPlaying, cover: Option<&egui::TextureHandle>, light: bool, family: &FontFamily) {
    // même style que les flyouts Windows : carte arrondie couleur du thème, « ♪ En lecture : » puis pochette, titre, artiste
    let (bg, fg, dim, edge) = if light {
        (Color32::from_rgb(243, 243, 243), Color32::from_rgb(20, 20, 20), Color32::from_rgb(90, 90, 90), Color32::from_black_alpha(36))
    } else {
        (Color32::from_rgb(32, 32, 32), Color32::WHITE, Color32::from_rgb(190, 190, 190), Color32::from_white_alpha(34))
    };
    let r = CornerRadius::same((10.0 * k) as u8);
    ui.painter().rect_filled(card, r, bg);
    let pad = 8.0 * k;
    // carte étroite (panneau rétréci) : on garde « ♪ » seul, le titre prend la place
    let wide = card.width() >= 235.0 * k;
    let label = ui.painter().layout_no_wrap(if wide { "♪ En lecture :" } else { "♪" }.to_string(), FontId::new(11.0 * k, family.clone()), fg);
    ui.painter().galley(Pos2::new(card.left() + pad, card.center().y - label.size().y / 2.0), label.clone(), fg);
    let cs = card.height() - 2.0 * 5.0 * k;
    let cr = Rect::from_min_size(Pos2::new(card.left() + pad + label.size().x + if wide { 8.0 } else { 6.0 } * k, card.top() + 5.0 * k), Vec2::splat(cs));
    match cover {
        Some(t) => {
            egui::Image::new(t).corner_radius(CornerRadius::same((4.0 * k) as u8)).paint_at(ui, cr);
        }
        None => {
            ui.painter().rect_filled(cr, CornerRadius::same((4.0 * k) as u8), edge);
            ui.painter().text(cr.center(), Align2::CENTER_CENTER, "♪", FontId::new(14.0 * k, FontFamily::Proportional), dim);
        }
    }
    let tx = cr.right() + 9.0 * k;
    let tw = (card.right() - pad - tx).max(10.0);
    let ty = if np.artist.is_empty() { card.center().y - 7.0 * k } else { card.top() + 5.0 * k };
    text_line(ui, Pos2::new(tx, ty), tw, &np.title, FontId::new(12.0 * k, family.clone()), fg);
    if !np.artist.is_empty() {
        text_line(ui, Pos2::new(tx, ty + 15.0 * k), tw, &np.artist, FontId::new(10.5 * k, family.clone()), dim);
    }
}

/// Position du menu (pixels) : centré sur le panneau, juste au-dessus de la barre des tâches, sans sortir de la barre en largeur.
pub fn flyout_place(bar: PxRect, panel: PxRect, w: i32, h: i32, scale: f32) -> PxRect {
    let gap = (FLYOUT_GAP as f32 * scale).round() as i32;
    let cx = (panel.left + panel.right) / 2;
    let x = (cx - w / 2).clamp(bar.left + gap, (bar.right - w - gap).max(bar.left));
    let y = bar.top - gap - h;
    PxRect { left: x, top: y, right: x + w, bottom: y + h }
}

fn flyout_frame(ui: &mut egui::Ui, sh: &Shared) {
    let ctx = ui.ctx().clone();
    if !sh.flyout_open.load(Ordering::SeqCst) {
        return;
    }
    let view = sh.mgr.hub.view();
    let Some(env) = sh.env.lock().unwrap().map(|(_, e)| Env { icons: live_icons(), ..e }) else { return };
    let Some(panel) = *sh.panel_px.lock().unwrap() else { return };
    let width = panel.w() as f32 / ctx.pixels_per_point();
    let Some((win, origin)) = sh.overlay.flyout_layout(ui, &view, width) else {
        sh.close_flyout();
        return;
    };
    let ppp = ctx.pixels_per_point();
    let px = flyout_place(env.bar, panel, (win.x * ppp).round() as i32, (win.y * ppp).round() as i32, env.scale);
    place_window(&sh.flyout_applied, FLYOUT_TITLE, &ctx, px, ppp);
    let pal = super::theme::Palette::windows();
    if sh.overlay.flyout_draw(ui, &view, origin, width, pal) {
        sh.close_flyout();
        super::tray::show_main_window(&ctx, sh.mgr.window_handle());
        return;
    }
    // clic ailleurs (la fenêtre n'a pas le focus : on interroge le bouton de la souris) : le menu se referme
    if outside_click(&[px, panel]) {
        sh.close_flyout();
        ctx.request_repaint();
        return;
    }
    ctx.request_repaint_after(Duration::from_millis(50));
}

// ---------------------------------------------------------------------------------------------------------------------
// Plateforme
// ---------------------------------------------------------------------------------------------------------------------

#[cfg(windows)]
fn query_env() -> Option<Env> {
    win::env()
}

/// Hors Windows (tests visuels) : `MC_FAKE_ICONS="gauche droite"` simule des icônes d'applications dans la barre.
#[cfg(not(windows))]
fn fake_icons() -> Option<(i32, i32)> {
    let v = std::env::var("MC_FAKE_ICONS").ok()?;
    let mut it = v.split_whitespace().map(|x| x.parse::<i32>());
    Some((it.next()?.ok()?, it.next()?.ok()?))
}

/// Hors Windows (développement / tests) : une « barre » de 48 px en bas de l'écran, pour pouvoir voir le panneau.
#[cfg(not(windows))]
fn query_env() -> Option<Env> {
    Some(Env { bar: PxRect { left: 0, top: 1032, right: 1920, bottom: 1080 }, anchor_right: 1700, scale: 1.0, hidden: false, light: false, accent: [0x00, 0x78, 0xD4], icons: fake_icons() })
}

#[cfg(windows)]
fn place_window(last: &Mutex<Option<(PxRect, Instant)>>, title: &str, _ctx: &egui::Context, px: PxRect, _ppp: f32) {
    let mut last = last.lock().unwrap();
    let moved = last.is_none_or(|(r, _)| r != px);
    let stale = last.is_none_or(|(_, t)| t.elapsed() >= Duration::from_millis(250));
    if (moved || stale) && win::apply(title, px, moved) {
        *last = Some((px, Instant::now()));
    }
}

#[cfg(not(windows))]
fn place_window(last: &Mutex<Option<(PxRect, Instant)>>, _title: &str, ctx: &egui::Context, px: PxRect, ppp: f32) {
    let mut last = last.lock().unwrap();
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

/// Étendue des icônes d'applications de la barre (Windows), lue par l'API UI Automation du système (comme FluentFlyout), ~5 fois
/// par seconde, dans un fil de l'application : aucun processus PowerShell n'est lancé. Sans résultat, le panneau garde sa place demandée.
#[cfg(windows)]
mod icons {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Mutex, Once};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Descendants};
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::{PCWSTR, w};

    static RANGE: Mutex<Option<(i32, i32)>> = Mutex::new(None);
    static START: Once = Once::new();
    /// Dernier appel de `range()` (ms depuis 1970) : sans demande récente (fonction désactivée), l'observateur ne lit plus la barre.
    static LAST_USE: AtomicU64 = AtomicU64::new(0);
    const IDLE_AFTER_MS: u64 = 3_000;

    fn now_ms() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
    }
    type Waker = Box<dyn Fn() + Send + Sync>;
    static WAKE: Mutex<Option<Waker>> = Mutex::new(None);

    /// Appelé dès que l'étendue des icônes change (réaffichage immédiat du panneau).
    pub fn on_change(f: Waker) {
        *WAKE.lock().unwrap() = Some(f);
    }

    /// Dernière valeur connue, sans lancer l'observateur.
    pub fn peek() -> Option<(i32, i32)> {
        *RANGE.lock().unwrap()
    }

    /// Une lecture : boutons de la barre (classe « …TaskListButton… ») → étendue en pixels.
    fn read(uia: &IUIAutomation) -> windows::core::Result<Option<(i32, i32)>> {
        unsafe {
            let bar = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null())?;
            let root = uia.ElementFromHandle(bar)?;
            let all = root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
            let mut buttons = Vec::new();
            for i in 0..all.Length()? {
                let e = all.GetElement(i)?;
                if e.CurrentClassName().is_ok_and(|c| c.to_string().contains("TaskListButton")) {
                    if let Ok(r) = e.CurrentBoundingRectangle() {
                        buttons.push((r.left, r.right));
                    }
                }
            }
            Ok(super::icon_extent(buttons))
        }
    }

    fn publish(now: Option<(i32, i32)>) {
        let changed = std::mem::replace(&mut *RANGE.lock().unwrap(), now) != now;
        if changed {
            if let Some(f) = WAKE.lock().unwrap().as_ref() {
                f();
            }
        }
    }

    fn watch() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: windows::core::Result<IUIAutomation> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER);
            let Ok(uia) = uia else {
                tracing::warn!("UI Automation indisponible : le panneau de la barre des tâches garde sa position demandée");
                return;
            };
            let mut failures = 0u32;
            loop {
                if now_ms().saturating_sub(LAST_USE.load(Ordering::Relaxed)) > IDLE_AFTER_MS {
                    // personne ne lit l'étendue (panneau désactivé) : pas de lecture, pas de charge sur l'explorateur
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
                match read(&uia) {
                    Ok(r) => {
                        failures = 0;
                        publish(r);
                        std::thread::sleep(Duration::from_millis(300));
                    }
                    Err(_) => {
                        // barre absente (explorateur redémarré…) : on réessaie, de moins en moins souvent
                        publish(None);
                        failures = (failures + 1).min(10);
                        std::thread::sleep(Duration::from_millis(500 * u64::from(failures)));
                    }
                }
            }
        }
    }

    /// Dernière étendue connue (lance l'observateur au premier appel).
    pub fn range() -> Option<(i32, i32)> {
        LAST_USE.store(now_ms(), Ordering::Relaxed);
        START.call_once(|| {
            std::thread::spawn(watch);
        });
        *RANGE.lock().unwrap()
    }
}

#[cfg(windows)]
mod win {
    use super::{Env, PxRect};

    type Hwnd = isize;

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(h: Hwnd, attr: u32, data: *const core::ffi::c_void, size: u32) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
        fn GetCursorPos(p: *mut Point) -> i32;
        fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
        fn FindWindowExW(parent: Hwnd, after: Hwnd, class: *const u16, title: *const u16) -> Hwnd;
        fn GetWindowRect(h: Hwnd, r: *mut Rect) -> i32;
        fn IsWindowVisible(h: Hwnd) -> i32;
        fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        fn GetWindowLongPtrW(h: Hwnd, index: i32) -> isize;
        fn SetWindowLongPtrW(h: Hwnd, index: i32, value: isize) -> isize;
        fn GetDpiForWindow(h: Hwnd) -> u32;
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHQueryUserNotificationState(state: *mut i32) -> i32;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, ty: *mut u32, data: *mut core::ffi::c_void, len: *mut u32) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn rect_of(h: Hwnd) -> Option<PxRect> {
        let mut r = Rect::default();
        (unsafe { GetWindowRect(h, &mut r) } != 0).then_some(PxRect { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
    }

    /// Thème d'applications Windows clair ? (`AppsUseLightTheme`, 1 = clair ; la barre suit `SystemUsesLightTheme`.)
    fn light_theme() -> bool {
        let sub = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let val = wide("SystemUsesLightTheme");
        let (mut data, mut len, mut ty) = (0u32, 4u32, 0u32);
        // HKEY_CURRENT_USER = 0x80000001 ; RRF_RT_REG_DWORD = 0x10
        let rc = unsafe { RegGetValueW(0x8000_0001u32 as i32 as isize, sub.as_ptr(), val.as_ptr(), 0x10, &mut ty, &mut data as *mut u32 as *mut _, &mut len) };
        rc == 0 && data == 1
    }

    /// Couleur d'accentuation (`HKCU\Software\Microsoft\Windows\DWM\AccentColor`, DWORD 0xAABBGGRR).
    fn accent_color() -> [u8; 3] {
        let sub = wide("Software\\Microsoft\\Windows\\DWM");
        let val = wide("AccentColor");
        let (mut data, mut len, mut ty) = (0u32, 4u32, 0u32);
        let rc = unsafe { RegGetValueW(0x8000_0001u32 as i32 as isize, sub.as_ptr(), val.as_ptr(), 0x10, &mut ty, &mut data as *mut u32 as *mut _, &mut len) };
        if rc == 0 { [(data & 0xFF) as u8, ((data >> 8) & 0xFF) as u8, ((data >> 16) & 0xFF) as u8] } else { [0x00, 0x78, 0xD4] }
    }

    pub fn env() -> Option<Env> {
        let tray = unsafe { FindWindowW(wide("Shell_TrayWnd").as_ptr(), std::ptr::null()) };
        if tray == 0 {
            return None;
        }
        let bar = rect_of(tray)?;
        let visible = unsafe { IsWindowVisible(tray) } != 0;
        let notify = unsafe { FindWindowExW(tray, 0, wide("TrayNotifyWnd").as_ptr(), std::ptr::null()) };
        let anchor_right = rect_of(notify).map(|r| r.left).filter(|l| *l > bar.left && *l <= bar.right).unwrap_or(bar.right);
        let dpi = unsafe { GetDpiForWindow(tray) };
        let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
        // QUNS_BUSY (2, plein écran), QUNS_RUNNING_D3D_FULL_SCREEN (3), QUNS_PRESENTATION_MODE (4)
        let mut state = 0i32;
        let fullscreen = unsafe { SHQueryUserNotificationState(&mut state) } == 0 && matches!(state, 2..=4);
        Some(Env { bar, anchor_right, scale, hidden: fullscreen || !visible, light: light_theme(), accent: accent_color(), icons: super::icons::range() })
    }

    /// Place la fenêtre (pixels physiques) et la remet au-dessus de la barre sans l'activer (`WS_EX_NOACTIVATE` : un clic ne
    /// prend jamais le focus). On ne touche surtout PAS aux styles de cadre ni au rendu du cadre (`SWP_FRAMECHANGED`,
    /// `DWMWA_NCRENDERING_POLICY`…) : winit rend la fenêtre transparente à sa création et ces changements font réapparaître un
    /// fond blanc (ou une légende Windows). `false` si la fenêtre n'existe pas encore (nouvel essai à l'image suivante).
    pub fn apply(title: &str, px: PxRect, moved: bool) -> bool {
        let h = unsafe { FindWindowW(std::ptr::null(), wide(title).as_ptr()) };
        if h == 0 {
            return false;
        }
        // GWL_EXSTYLE = -20 ; WS_EX_NOACTIVATE = 0x08000000
        let ex = unsafe { GetWindowLongPtrW(h, -20) };
        if ex & 0x0800_0000 == 0 {
            unsafe { SetWindowLongPtrW(h, -20, ex | 0x0800_0000) };
        }
        if moved {
            // DWMWA_BORDER_COLOR (34) = DWMWA_COLOR_NONE (0xFFFFFFFE) : plus de liseré ; DWMWA_WINDOW_CORNER_PREFERENCE (33) =
            // DWMWCP_DONOTROUND (1). Rien d'autre : pas de DWMWA_NCRENDERING_POLICY ni de SWP_FRAMECHANGED (fond blanc / légende).
            let (border, corner) = (0xFFFF_FFFEu32, 1u32);
            unsafe {
                DwmSetWindowAttribute(h, 34, &border as *const u32 as *const _, 4);
                DwmSetWindowAttribute(h, 33, &corner as *const u32 as *const _, 4);
                // DWMWA_SYSTEMBACKDROP_TYPE (38) = DWMSBT_NONE (1) : aucun fond Mica / acrylique sous la fenêtre
                let none = 1u32;
                DwmSetWindowAttribute(h, 38, &none as *const u32 as *const _, 4);
            }
        }
        // SWP_NOACTIVATE 0x10 | SWP_NOOWNERZORDER 0x200 | SWP_SHOWWINDOW 0x40 ; sans déplacement : SWP_NOMOVE 2 | SWP_NOSIZE 1
        let flags = if moved { 0x10 | 0x200 | 0x40 } else { 0x10 | 0x200 | 0x40 | 0x2 | 0x1 };
        // HWND_TOPMOST = -1
        unsafe { SetWindowPos(h, -1, px.left, px.top, px.w(), px.h(), flags) };
        true
    }

    /// Bouton gauche enfoncé alors que le curseur est hors de toutes ces zones.
    pub fn left_button_down_outside(inside: &[PxRect]) -> bool {
        let down = unsafe { GetAsyncKeyState(0x01) } as u16 & 0x8000 != 0;
        if !down {
            return false;
        }
        let mut p = Point::default();
        if unsafe { GetCursorPos(&mut p) } == 0 {
            return false;
        }
        !inside.iter().any(|r| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{BridgeConfig, Settings};

    const BAR: PxRect = PxRect { left: 0, top: 1032, right: 1920, bottom: 1080 };

    #[test]
    fn left_and_right_placement() {
        let (r, k) = place(BAR, 1700, TaskbarSide::Left, 12, 1.0, 1.0).unwrap();
        assert_eq!((r.left, k), (12, 1.0));
        assert_eq!(r.w(), 290);
        assert_eq!(r.h(), 40);
        assert_eq!(r.top, 1032 + 4);
        let (r, _) = place(BAR, 1700, TaskbarSide::Right, 12, 1.0, 1.0).unwrap();
        assert_eq!(r.right, 1700 - 12);
    }

    #[test]
    fn scales_with_dpi_and_shrinks_in_a_low_bar() {
        // 150 % : barre de 72 px, points → pixels ×1.5, offset ×1.5
        let bar = PxRect { left: 0, top: 1008, right: 2880, bottom: 1080 };
        let (r, k) = place(bar, 2600, TaskbarSide::Left, 10, 1.5, 1.5).unwrap();
        assert_eq!(r.left, 15);
        assert!(k <= 1.0 && r.h() <= bar.h());
        // barre basse (30 px) : le panneau rétrécit sans dépasser
        let low = PxRect { left: 0, top: 1050, right: 1920, bottom: 1080 };
        let (r, k) = place(low, 1700, TaskbarSide::Left, 0, 1.0, 1.0).unwrap();
        assert!(k < 1.0 && r.h() <= 30 && r.top >= low.top && r.bottom <= low.bottom);
    }

    #[test]
    fn flyout_sits_above_the_bar_centered_on_the_panel_and_inside_the_screen() {
        let (panel, _) = place(BAR, 1700, TaskbarSide::Left, 12, 1.0, 1.0).unwrap();
        let f = flyout_place(BAR, panel, 250, 100, 1.0);
        assert_eq!((f.w(), f.h()), (250, 100));
        assert_eq!(f.bottom, BAR.top - FLYOUT_GAP, "juste au-dessus de la barre, jamais dessus");
        assert!(f.left >= BAR.left + FLYOUT_GAP, "ne sort pas de l'écran à gauche");
        let right = PxRect { left: 1700, top: 1036, right: 1990, bottom: 1076 };
        let f = flyout_place(BAR, right, 250, 100, 1.0);
        assert!(f.right <= BAR.right - FLYOUT_GAP, "ne sort pas à droite");
        let mid = PxRect { left: 900, top: 1036, right: 1190, bottom: 1076 };
        let f = flyout_place(BAR, mid, 250, 100, 1.0);
        assert_eq!((f.left + f.right) / 2, 1045, "centré sur le panneau");
    }

    #[test]
    fn panel_shrinks_next_to_the_icons_then_hides_when_there_is_no_room() {
        let px = PxRect { left: 1400, top: 1036, right: 1690, bottom: 1076 };
        let min = 170;
        // icônes loin : inchangé
        assert_eq!(fit_icons(px, TaskbarSide::Right, Some((600, 1100)), 1700, 6, min), Some(px));
        assert_eq!(fit_icons(px, TaskbarSide::Right, None, 1700, 6, min), Some(px));
        // à droite : les icônes mordent sur 50 px → le panneau rétrécit par la gauche, son bord droit ne bouge pas
        let r = fit_icons(px, TaskbarSide::Right, Some((600, 1450)), 1700, 6, min).unwrap();
        assert_eq!((r.left, r.right, r.top, r.bottom), (1456, 1690, 1036, 1076));
        // à droite, encore plus serré : le plus petit possible, sinon masqué
        let r = fit_icons(px, TaskbarSide::Right, Some((600, 1510)), 1700, 6, min).unwrap();
        assert_eq!((r.left, r.right), (1516, 1690));
        assert!(fit_icons(px, TaskbarSide::Right, Some((600, 1580)), 1700, 6, min).is_none(), "110 px : trop petit → masqué");
        // à gauche : les icônes (barre centrée) commencent à 300 → rétrécit avant elles
        let left = PxRect { left: 12, top: 1036, right: 302, bottom: 1076 };
        let r = fit_icons(left, TaskbarSide::Left, Some((300, 1500)), 1700, 6, min).unwrap();
        assert_eq!((r.left, r.right), (12, 294));
        // à gauche, plus la place avant les icônes : il passe APRÈS elles, rétréci si besoin
        let r = fit_icons(left, TaskbarSide::Left, Some((100, 1500)), 1800, 6, min).unwrap();
        assert_eq!((r.left, r.w()), (1506, 290));
        let r = fit_icons(left, TaskbarSide::Left, Some((100, 1500)), 1700, 6, min).unwrap();
        assert_eq!((r.left, r.right), (1506, 1700));
        assert!(fit_icons(left, TaskbarSide::Left, Some((100, 1560)), 1700, 6, min).is_none());
    }

    #[test]
    fn icon_extent_spans_all_buttons_and_ignores_empty_ones() {
        assert_eq!(icon_extent([(600, 650), (700, 750), (650, 700)]), Some((600, 750)));
        assert_eq!(icon_extent([(5, 5), (0, 0)]), None);
        assert_eq!(icon_extent([(5, 5), (100, 140)]), Some((100, 140)));
        assert_eq!(icon_extent([]), None);
    }

    #[test]
    fn announce_curve_slides_in_holds_and_fades_out() {
        assert_eq!(announce_curve(0.0), (0.0, 1.0), "départ : invisible, en bas");
        let (a, sl) = announce_curve(0.5);
        assert!(a == 1.0 && sl < 1e-4, "maintien : opaque, en place");
        let (a, _) = announce_curve(0.925);
        assert!(a > 0.0 && a < 1.0, "sortie en fondu");
        assert!(announce_curve(1.0).0 < 1e-4);
        let mut last = -1.0;
        for i in 0..=10 {
            let (a, _) = announce_curve(i as f32 / 100.0);
            assert!(a >= last, "l'entrée est monotone");
            last = a;
        }
    }

    #[test]
    fn announce_card_renders_with_and_without_artist() {
        let ctx = egui::Context::default();
        let mut np = super::super::overlay::sample();
        for (light, artist) in [(false, "Artiste"), (true, "")] {
            np.artist = artist.into();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(W, 70.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                ui.set_opacity(0.5);
                let card = Rect::from_min_size(Pos2::new(0.0, 8.0), Vec2::new(W, ANNOUNCE_H));
                draw_announce(ui, card, 1.0, &np, None, light, &FontFamily::Proportional);
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn announce_card_is_glued_to_the_panel_with_the_same_width() {
        let (panel, _) = place(BAR, 1700, TaskbarSide::Left, 12, 1.0, 1.0).unwrap();
        let w = panel_with_card(BAR, panel, 40, 1.0);
        assert_eq!((w.left, w.w()), (panel.left, panel.w()), "même largeur, même bord gauche");
        assert_eq!(w.bottom, panel.bottom, "le panneau ne bouge pas");
        assert_eq!(w.top, BAR.top - 2 - 40, "la carte se pose à 2 px AU-DESSUS de la barre des tâches");
        assert!(w.top + 40 + 2 == BAR.top, "elle ne chevauche pas la barre");
    }

    #[test]
    fn stays_inside_the_bar_and_refuses_unusable_bars() {
        let (r, _) = place(BAR, 1700, TaskbarSide::Left, 5000, 1.0, 1.0).unwrap();
        assert!(r.right <= BAR.right);
        let (r, _) = place(BAR, 100, TaskbarSide::Right, 0, 1.0, 1.0).unwrap();
        assert!(r.left >= BAR.left);
        // barre verticale
        assert!(place(PxRect { left: 0, top: 0, right: 60, bottom: 1080 }, 60, TaskbarSide::Left, 0, 1.0, 1.0).is_none());
        // barre masquée automatiquement (quelques pixels visibles)
        assert!(place(PxRect { left: 0, top: 1076, right: 1920, bottom: 1080 }, 1700, TaskbarSide::Left, 0, 1.0, 1.0).is_none());
    }

    #[tokio::test]
    async fn panel_renders_and_clicks_send_the_right_acts() {
        let dir = std::env::temp_dir().join(format!("tb-ui-{}", crate::config::random_token(6)));
        let mgr = Manager::new(tokio::runtime::Handle::current(), dir.clone(), BridgeConfig { port: 0, token: "t".into() }, Settings::default());
        let _ = &mgr;
        let ctx = egui::Context::default();
        let np = super::super::overlay::sample();
        for (light, progress, artist) in [(false, true, "Artiste"), (true, false, ""), (false, false, "Un nom d'artiste vraiment beaucoup trop long pour tenir")] {
            let mut np = np.clone();
            np.artist = artist.into();
            np.title = "Un titre extrêmement long qui doit être tronqué avec des points de suspension".into();
            for k in [0.5_f32, 1.0] {
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(W, H))), ..Default::default() };
                let mut acts = Vec::new();
                let mut out = ctx.run_ui(input, |ui| {
                    let area = Rect::from_min_size(ui.max_rect().min, Vec2::new(W * k, H * k));
                    draw(ui, area, k, &np, None, light, progress, &FontFamily::Proportional, &mut acts);
                });
                out.textures_delta.clear();
                assert!(acts.is_empty());
            }
        }
        // clic sur « suivant » (bouton le plus à droite) puis sur « lecture »
        let click = |x: f32| {
            let mut acts = Vec::new();
            let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(W, H));
            let p = Pos2::new(x, H * 0.45);
            let mk = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            for events in [vec![egui::Event::PointerMoved(p)], vec![mk(true)], vec![mk(false)]] {
                let input = egui::RawInput { screen_rect: Some(area), events, ..Default::default() };
                ctx.run_ui(input, |ui| draw(ui, area, 1.0, &np, None, false, true, &FontFamily::Proportional, &mut acts)).textures_delta.clear();
            }
            acts
        };
        let pad = 4.0;
        let btn = 28.0;
        let first = W - pad - btn * 3.0;
        assert_eq!(click(first + btn * 2.5), vec![Act::Next]);
        assert_eq!(click(first + btn * 1.5), vec![Act::Toggle]);
        assert_eq!(click(first + btn * 0.5), vec![Act::Prev]);
        assert_eq!(click(150.0), vec![Act::Open]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
