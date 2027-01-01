//! Menu déroulant du widget : pochette, titre, barre de lecture, commandes et volume.

use super::draw::{self, Colors, colors};
use super::{Shared, appear, menu_place, outside_click, place_window, window_title};
use crate::config::TaskbarConfig;
use crate::gui::kit::{self, lc};
use crate::gui::overlay::NowPlaying;
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Vec2};
use std::time::{Duration, Instant};

const W: f32 = 320.0;
const PAD: f32 = 12.0;
const COVER: f32 = 64.0;

/// Ce qu'on a demandé dans le menu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmd {
    Prev,
    Toggle,
    Next,
    Shuffle,
    Playlists,
    OpenApp,
    Seek(f64),
    Volume(f64),
}

/// Taille du menu (points) : la barre de lecture et le volume ne prennent de la place que s'ils existent.
pub fn size(np: Option<&NowPlaying>) -> Vec2 {
    let mut h = PAD + COVER + 8.0 + 36.0 + PAD;
    if np.is_some_and(|n| n.duration > 0.0) {
        h += 26.0;
    }
    if np.is_some_and(|n| n.can_volume) {
        h += 26.0;
    }
    Vec2::new(W, h)
}

fn time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Barre réglable : rend (position choisie pendant le glissement, position à appliquer au relâchement).
fn slider(ui: &mut egui::Ui, id: &str, r: Rect, value: f32, c: Colors, accent: Color32) -> (Option<f32>, Option<f32>) {
    let resp = ui.interact(r, ui.make_persistent_id(id), Sense::click_and_drag());
    let at = resp.interact_pointer_pos().map(|p| ((p.x - r.left()) / r.width()).clamp(0.0, 1.0));
    let dragging = if resp.is_pointer_button_down_on() || resp.dragged() { at } else { None };
    let released = if resp.clicked() || resp.drag_stopped() { at } else { None };
    let v = dragging.or(released).unwrap_or(value).clamp(0.0, 1.0);
    let y = r.center().y;
    let track = Rect::from_min_max(Pos2::new(r.left(), y - 2.0), Pos2::new(r.right(), y + 2.0));
    ui.painter().rect_filled(track, CornerRadius::same(2), c.edge);
    let x = r.left() + r.width() * v;
    ui.painter().rect_filled(Rect::from_min_max(track.min, Pos2::new(x, track.bottom())), CornerRadius::same(2), accent);
    let grow = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() || dragging.is_some(), 0.12);
    ui.painter().circle_filled(Pos2::new(x, y), 4.0 + 2.0 * grow, c.fg);
    (dragging, released)
}

#[allow(clippy::too_many_arguments)]
fn button(ui: &mut egui::Ui, center: Pos2, glyph: char, id: &str, tip: &str, color: Color32, c: Colors) -> bool {
    let r = Rect::from_center_size(center, Vec2::splat(36.0));
    let resp = ui.interact(r, ui.make_persistent_id(("fly", id)), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    if t > 0.0 {
        ui.painter().rect_filled(r, CornerRadius::same(8), c.hover.gamma_multiply(t));
    }
    kit::paint_icon(ui.painter(), center, glyph, 17.0, color);
    let clicked = resp.clicked();
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
    clicked
}

/// Contenu du menu dans `rect`. `shuffle` : `None` si le bouton ne doit pas apparaître, sinon son état (s'il est connu).
#[allow(clippy::too_many_arguments)]
pub(super) fn content(ui: &mut egui::Ui, rect: Rect, cfg: &TaskbarConfig, np: Option<&NowPlaying>, cover: Option<&egui::TextureHandle>, shuffle: Option<Option<bool>>, light: bool, family: &FontFamily, cmds: &mut Vec<Cmd>) {
    let c = colors(light);
    let accent = crate::gui::theme::c32(crate::gui::theme::get().accent);
    let inner = rect.shrink(PAD);
    let cr = Rect::from_min_size(inner.min, Vec2::splat(COVER));
    draw::cover_or_note(ui, cr, 6.0, cover, c);
    let tx = cr.right() + 12.0;
    let tw = inner.right() - tx;
    let font = |s: f32| FontId::new(s, family.clone());
    let scroll = cfg.marquee.then(|| (ui.input(|i| i.time), cfg.marquee_speed as f32));
    match np {
        Some(n) => {
            draw::text_line(ui, Pos2::new(tx, inner.top() + 4.0), tw, &n.title, font(15.0), c.fg, scroll);
            draw::text_line(ui, Pos2::new(tx, inner.top() + 25.0), tw, &n.artist, font(12.5), c.dim, scroll);
            if !n.album.is_empty() {
                draw::text_line(ui, Pos2::new(tx, inner.top() + 43.0), tw, &n.album, font(11.0), c.dim, None);
            }
            if cfg.player_icon {
                draw::brand_badge(ui, cr.right_bottom() - Vec2::splat(6.0), 18.0, n.service);
            }
        }
        None => {
            draw::text_line(ui, Pos2::new(tx, inner.top() + 22.0), tw, crate::i18n::ts("Rien en lecture"), font(13.0), c.dim, None);
        }
    }
    let mut y = cr.bottom() + 8.0;
    if let Some(n) = np.filter(|n| n.duration > 0.0) {
        let row = Rect::from_min_max(Pos2::new(inner.left(), y), Pos2::new(inner.right(), y + 18.0));
        let bar = Rect::from_min_max(Pos2::new(row.left() + 40.0, row.top()), Pos2::new(row.right() - 40.0, row.bottom()));
        let (dragging, released) = if n.can_seek {
            slider(ui, "fly-seek", bar, n.progress(), c, accent)
        } else {
            let track = Rect::from_center_size(bar.center(), Vec2::new(bar.width(), 4.0));
            ui.painter().rect_filled(track, CornerRadius::same(2), c.edge);
            ui.painter().rect_filled(Rect::from_min_size(track.min, Vec2::new(track.width() * n.progress(), 4.0)), CornerRadius::same(2), accent);
            (None, None)
        };
        let shown = dragging.map_or(n.position, |f| f64::from(f) * n.duration);
        ui.painter().text(Pos2::new(row.left(), row.center().y), egui::Align2::LEFT_CENTER, time(shown), font(11.0), c.dim);
        ui.painter().text(Pos2::new(row.right(), row.center().y), egui::Align2::RIGHT_CENTER, time(n.duration), font(11.0), c.dim);
        if let Some(f) = released {
            cmds.push(Cmd::Seek(f64::from(f) * n.duration));
        }
        y += 26.0;
    }

    // commandes : aléatoire (si demandé), précédent, lecture, suivant, playlists, application
    let mut row: Vec<(&str, char, &str, Cmd, Color32)> = Vec::new();
    if let Some(on) = shuffle {
        row.push(("shuffle", lc::SHUFFLE, crate::i18n::ts("Aléatoire"), Cmd::Shuffle, if on == Some(true) { accent } else { c.dim }));
    }
    let playing = np.is_some_and(|n| n.playing);
    row.push(("prev", lc::SKIP_BACK, crate::i18n::ts("Précédent"), Cmd::Prev, c.fg));
    row.push(("toggle", if playing { lc::PAUSE } else { lc::PLAY }, crate::i18n::ts("Lecture / pause"), Cmd::Toggle, c.fg));
    row.push(("next", lc::SKIP_FORWARD, crate::i18n::ts("Suivant"), Cmd::Next, c.fg));
    row.push(("lists", lc::PLAYLIST, crate::i18n::ts("Playlists"), Cmd::Playlists, c.fg));
    row.push(("app", lc::EXPAND, crate::i18n::ts("Ouvrir Music Compagnon"), Cmd::OpenApp, c.fg));
    let step = inner.width() / row.len() as f32;
    for (i, (id, glyph, tip, cmd, color)) in row.into_iter().enumerate() {
        if button(ui, Pos2::new(inner.left() + step * (i as f32 + 0.5), y + 18.0), glyph, id, tip, color, c) {
            cmds.push(cmd);
        }
    }
    y += 36.0;

    if let Some(n) = np.filter(|n| n.can_volume) {
        let cy = y + 17.0;
        kit::paint_icon(ui.painter(), Pos2::new(inner.left() + 8.0, cy), lc::VOLUME, 15.0, c.dim);
        let bar = Rect::from_min_max(Pos2::new(inner.left() + 24.0, cy - 9.0), Pos2::new(inner.right() - 40.0, cy + 9.0));
        let key = egui::Id::unique("fly-volume-value");
        let held: Option<(f64, f32)> = ui.data(|d| d.get_temp(key));
        let now = ui.input(|i| i.time);
        // juste après un réglage, on garde la valeur demandée le temps que le lecteur la confirme
        let value = held.filter(|(t, _)| now - t < 1.0).map_or(n.volume as f32, |(_, v)| v);
        let (dragging, released) = slider(ui, "fly-volume", bar, value, c, accent);
        if let Some(v) = released.or(dragging)
            && (released.is_some() || (v - value).abs() >= 0.02) {
                ui.data_mut(|d| d.insert_temp(key, (now, v)));
                cmds.push(Cmd::Volume(f64::from(v)));
            }
        ui.painter().text(Pos2::new(inner.right(), cy), egui::Align2::RIGHT_CENTER, format!("{} %", (value * 100.0).round()), font(11.0), c.dim);
    }
}

fn run(sh: &Shared, ctx: &egui::Context, cmd: Cmd) {
    match cmd {
        Cmd::Prev => sh.send(serde_json::json!({"action": "prev"})),
        Cmd::Next => sh.send(serde_json::json!({"action": "next"})),
        Cmd::Toggle => {
            if let Err(e) = sh.mgr.hub.toggle_from_gui() {
                tracing::debug!("commande du menu refusée : {e}");
            }
        }
        Cmd::Shuffle => {
            if let Err(e) = sh.mgr.toggle_shuffle() {
                tracing::debug!("aléatoire : {e}");
            }
        }
        Cmd::Seek(s) => sh.send(serde_json::json!({"action": "seek", "seconds": s})),
        Cmd::Volume(v) => sh.send(serde_json::json!({"action": "volume", "value": v})),
        Cmd::Playlists => {
            sh.overlay.playlists().open(ctx);
            sh.close_flyout();
        }
        Cmd::OpenApp => {
            sh.close_flyout();
            crate::gui::tray::show_main_window(ctx, sh.mgr.window_handle());
        }
    }
}

/// Image de la fenêtre du menu.
pub(super) fn frame(ui: &mut egui::Ui, sh: &Shared, screen: &str) {
    let ctx = ui.ctx().clone();
    let cfg = sh.mgr.settings().taskbar;
    let view = sh.mgr.hub.view();
    let np = crate::gui::overlay::now_playing(&view);
    let Some(env) = sh.env(screen) else { return };
    let Some(panel) = sh.panels.lock().unwrap().get(screen).and_then(|p| p.px) else { return };
    // sans clic à l'intérieur depuis le délai choisi, le menu se referme (sauf « affichage permanent »)
    let inside = ui.input(|i| i.pointer.has_pointer());
    let (opened, idle) = {
        let mut g = sh.flyout.lock().unwrap();
        let Some(f) = g.as_mut().filter(|f| f.screen == screen) else { return };
        if inside {
            f.touched = Instant::now();
        }
        (f.opened.elapsed().as_secs_f32(), f.touched.elapsed().as_secs_f32())
    };
    let total = (!cfg.flyout_pinned).then_some(cfg.flyout_ms as f32 / 1000.0);
    if total.is_some_and(|d| idle >= d) {
        sh.close_flyout();
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        return;
    }
    let ppp = ctx.pixels_per_point();
    let size = size(np.as_ref());
    let (_, ease) = appear(opened, None);
    // fondu de sortie : compté depuis la dernière présence de la souris
    let (fade, _) = appear(idle.max(0.2), total);
    let mut px = menu_place(&env, panel, cfg.flyout_position, (size.x * ppp).round() as i32, (size.y * ppp).round() as i32);
    let top = matches!(cfg.flyout_position, crate::config::FlyoutPosition::TopLeft | crate::config::FlyoutPosition::TopCenter | crate::config::FlyoutPosition::TopRight);
    let slide = ((1.0 - ease) * 16.0 * env.scale).round() as i32 * if top { -1 } else { 1 };
    px.top += slide;
    px.bottom += slide;
    if let Some(f) = sh.flyout.lock().unwrap().as_mut() {
        place_window(&mut f.applied, &window_title(super::FLYOUT_TITLE, &env), &ctx, px, ppp, env.tray, true, cfg.acrylic.then_some(env.light));
    }
    let rect = Rect::from_min_size(ui.max_rect().min, size);
    ui.set_opacity(ease.min(fade));
    draw::backdrop(ui, rect, colors(env.light), cfg.acrylic);
    let tex = np.as_ref().and_then(|n| n.cover.as_deref()).and_then(|u| sh.covers.texture(&ctx, u));
    let family = sh.family.lock().unwrap().clone();
    let shuffle = view.state.as_ref().filter(|_| cfg.flyout_shuffle).and_then(|s| sh.mgr.shuffle_of(s));
    let mut cmds = Vec::new();
    content(ui, rect, &cfg, np.as_ref(), tex.as_ref(), shuffle, env.light, &family, &mut cmds);
    for cmd in cmds {
        run(sh, &ctx, cmd);
    }
    // clic ailleurs (la fenêtre n'a pas le focus : on interroge le bouton de la souris) : le menu se referme
    if opened > 0.25 && outside_click(&[px, panel]) {
        sh.close_flyout();
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        return;
    }
    ctx.request_repaint_after(Duration::from_millis(if ease < 1.0 || fade < 1.0 { 16 } else { 50 }));
}
