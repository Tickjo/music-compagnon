//! Dessin du widget et du volet « À suivre ».

use super::{Env, H, Shared, VIZ_W, appear, flyout_place, place_window, window_title};
use crate::config::{Platform, TaskbarConfig, TaskbarSide, VizStyle, WheelVolume};
use crate::gui::icons::Icon;
use crate::gui::kit::{self, lc};
use crate::gui::overlay::NowPlaying;
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Prev,
    Toggle,
    Next,
    /// Clic sur le widget lui-même.
    Open,
}

/// Couleurs selon le thème de Windows.
#[derive(Clone, Copy)]
pub struct Colors {
    pub fg: Color32,
    pub dim: Color32,
    pub hover: Color32,
    pub edge: Color32,
    pub back: Color32,
}

pub fn colors(light: bool) -> Colors {
    if light {
        Colors { fg: Color32::from_rgb(20, 20, 20), dim: Color32::from_rgb(90, 90, 90), hover: Color32::from_black_alpha(22), edge: Color32::from_black_alpha(36), back: Color32::from_rgb(243, 243, 243) }
    } else {
        Colors { fg: Color32::WHITE, dim: Color32::from_rgb(190, 190, 190), hover: Color32::from_white_alpha(24), edge: Color32::from_white_alpha(34), back: Color32::from_rgb(32, 32, 32) }
    }
}

pub fn brand(service: &str) -> Option<Icon> {
    Platform::ALL.iter().find(|p| p.label() == service).map(|p| match p {
        Platform::Deezer => Icon::Deezer,
        Platform::Spotify => Icon::Spotify,
        Platform::Youtube => Icon::Youtube,
        Platform::Twitch => Icon::Twitch,
        Platform::Local => Icon::Music,
    })
}

/// Pastille ronde avec le logo de la plateforme.
pub fn brand_badge(ui: &egui::Ui, center: Pos2, size: f32, service: &str) {
    let Some(icon) = brand(service) else { return };
    let back = match icon {
        Icon::Deezer => Color32::from_rgb(162, 56, 255),
        Icon::Spotify => Color32::from_rgb(30, 215, 96),
        Icon::Youtube => Color32::from_rgb(255, 0, 0),
        Icon::Twitch => Color32::from_rgb(145, 70, 255),
        _ => Color32::from_rgb(59, 130, 246),
    };
    ui.painter().circle_filled(center, size / 2.0, back);
    let tex = crate::gui::icons::texture(ui.ctx(), icon);
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    ui.painter().image(tex.id(), Rect::from_center_size(center, Vec2::splat(size * 0.68)), uv, Color32::WHITE);
}

pub fn cover_or_note(ui: &egui::Ui, rect: Rect, radius: f32, tex: Option<&egui::TextureHandle>, c: Colors) {
    let r = CornerRadius::same(radius as u8);
    match tex {
        Some(t) => {
            egui::Image::new(t).corner_radius(r).paint_at(ui, rect);
        }
        None => {
            ui.painter().rect_filled(rect, r, c.hover);
            kit::paint_icon(ui.painter(), rect.center(), lc::MUSIC, rect.height() * 0.5, c.dim);
        }
    }
}

/// Décalage (points) d'un texte défilant : il avance de `speed` points par seconde, marque une pause d'1,5 s au début, et
/// reboucle après un écart de `gap` points. 0 si le texte tient dans `room`.
pub fn marquee_offset(seconds: f64, text_w: f32, room: f32, speed: f32, gap: f32) -> f32 {
    if text_w <= room || speed <= 0.0 {
        return 0.0;
    }
    const PAUSE: f64 = 1.5;
    let travel = f64::from(text_w + gap);
    let cycle = PAUSE + travel / f64::from(speed);
    let t = seconds % cycle;
    ((t - PAUSE).max(0.0) * f64::from(speed)) as f32
}

/// Une ligne de texte dans `max_w` points : défilante si demandé, sinon coupée par « … ». Vrai si elle défile.
#[allow(clippy::too_many_arguments)]
pub fn text_line(ui: &egui::Ui, pos: Pos2, max_w: f32, text: &str, font: FontId, color: Color32, scroll: Option<(f64, f32)>) -> bool {
    if let Some((seconds, speed)) = scroll {
        let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), color);
        let w = galley.size().x;
        if w > max_w {
            let gap = 28.0;
            let x = pos.x - marquee_offset(seconds, w, max_w, speed, gap);
            let clip = Rect::from_min_size(pos, Vec2::new(max_w, galley.size().y));
            let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
            painter.galley(Pos2::new(x, pos.y), galley.clone(), color);
            painter.galley(Pos2::new(x + w + gap, pos.y), galley, color);
            return true;
        }
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: max_w, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(pos, galley, color);
    false
}

/// Ramène les niveaux mesurés à `n` barres (chaque barre garde le plus fort de sa tranche).
pub fn resample(levels: &[f32], n: usize) -> Vec<f32> {
    if levels.is_empty() || n == 0 {
        return vec![0.0; n];
    }
    (0..n)
        .map(|i| {
            let from = (i * levels.len() / n).min(levels.len() - 1);
            let to = ((i + 1) * levels.len() / n).clamp(from + 1, levels.len());
            levels[from..to].iter().copied().fold(0.0, f32::max)
        })
        .collect()
}

fn silent(levels: &[f32]) -> bool {
    levels.iter().all(|l| *l < 0.02)
}

/// Le visualiseur dans `r`. Vrai s'il a dessiné quelque chose qui bouge.
pub fn visualizer(ui: &egui::Ui, r: Rect, cfg: &TaskbarConfig, levels: &[f32], color: Color32) -> bool {
    let lv = resample(levels, cfg.viz_bars.clamp(1, 20) as usize);
    if silent(&lv) {
        if cfg.viz_baseline {
            let y = if cfg.viz_centered || cfg.visualizer_style == VizStyle::Mirror { r.center().y } else { r.bottom() - 1.0 };
            ui.painter().hline(r.x_range(), y, Stroke::new(1.5, color));
        }
        return false;
    }
    let style = match cfg.visualizer_style {
        VizStyle::Bars if cfg.viz_centered => VizStyle::Mirror,
        VizStyle::Blocks if cfg.viz_centered => VizStyle::Mirror,
        other => other,
    };
    crate::gui::vizdraw::paint(ui.painter(), style, &lv, r, color);
    true
}

fn control(ui: &mut egui::Ui, r: Rect, k: f32, glyph: char, id: &str, c: Colors, enabled: bool) -> bool {
    let resp = ui.interact(r, ui.make_persistent_id(("tb", id)), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, enabled && resp.hovered(), 0.12);
    if t > 0.0 {
        ui.painter().rect_filled(r.shrink(1.0 * k), CornerRadius::same((6.0 * k) as u8), c.hover.gamma_multiply(t));
    }
    kit::paint_icon(ui.painter(), r.center(), glyph, 15.0 * k, if enabled { c.fg } else { c.dim.gamma_multiply(0.5) });
    enabled && resp.clicked()
}

/// Dessine le widget dans `area` et traite les clics et la molette.
#[allow(clippy::too_many_arguments)]
pub(super) fn panel(ui: &mut egui::Ui, sh: &Shared, screen: &str, area: Rect, k: f32, cfg: &TaskbarConfig, env: &Env, np: Option<&NowPlaying>, family: &FontFamily) {
    let ctx = ui.ctx().clone();
    let tex = np.and_then(|n| n.cover.as_deref()).and_then(|u| sh.covers.texture(&ctx, u));
    let mut acts = Vec::new();
    let tip = tip_of(&ctx, screen);
    let moving = content(ui, area, k, cfg, np, tex.as_ref(), env.light, family, tip, &mut acts);
    if cfg.wheel != WheelVolume::Off && ui.rect_contains_pointer(area) {
        let notches: f32 = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => Some(if *unit == egui::MouseWheelUnit::Point { delta.y / 50.0 } else { delta.y }),
                    _ => None,
                })
                .sum()
        });
        if notches != 0.0
            && let Some(level) = sh.wheel(cfg.wheel, np, notches) {
                ctx.data_mut(|d| d.insert_temp(egui::Id::unique(("tb-volume", screen)), (ctx.input(|i| i.time), (level * 100.0).round() as u32)));
            }
    }
    for a in acts {
        sh.act(&ctx, screen, a);
    }
    let playing = np.is_some_and(|n| n.playing);
    let every = if moving { 33 } else if tip.is_some() || playing { 250 } else { 500 };
    ctx.request_repaint_after(Duration::from_millis(every));
}

/// Volume à afficher pendant 1,5 s après un coup de molette.
fn tip_of(ctx: &egui::Context, screen: &str) -> Option<u32> {
    let now = ctx.input(|i| i.time);
    ctx.data(|d| d.get_temp::<(f64, u32)>(egui::Id::unique(("tb-volume", screen)))).filter(|(t, _)| now - t < 1.5).map(|(_, v)| v)
}

/// Le contenu du widget ; remplit `acts` avec les clics. Vrai si quelque chose est animé (défilement, visualiseur).
#[allow(clippy::too_many_arguments)]
pub(super) fn content(ui: &mut egui::Ui, area: Rect, k: f32, cfg: &TaskbarConfig, np: Option<&NowPlaying>, cover: Option<&egui::TextureHandle>, light: bool, family: &FontFamily, tip: Option<u32>, acts: &mut Vec<Act>) -> bool {
    let c = colors(light);
    let mut moving = false;
    let buttons_w = if cfg.controls { 3.0 * super::BUTTON_W * k } else { 0.0 };
    // visualiseur : une bande à gauche ou à droite, absente si le widget a dû trop rétrécir
    let min_w = (super::MIN_TEXT_W * k) + buttons_w;
    let room = cfg.show_visualizer && area.width() >= min_w + VIZ_W * k - 1.0;
    let (main, viz_rect) = if room {
        let band = VIZ_W * k;
        let (main, band_rect) = match cfg.viz_side {
            TaskbarSide::Right => (Rect::from_min_max(area.min, Pos2::new(area.right() - band, area.bottom())), Rect::from_min_max(Pos2::new(area.right() - band, area.top()), area.max)),
            TaskbarSide::Left => (Rect::from_min_max(Pos2::new(area.left() + band, area.top()), area.max), Rect::from_min_max(area.min, Pos2::new(area.left() + band, area.bottom()))),
        };
        (main, Some(band_rect.shrink2(Vec2::new(6.0 * k, 8.0 * k))))
    } else {
        (area, None)
    };

    // zone entière : un clic ouvre le menu (les boutons passent devant)
    let body = ui.interact(area, ui.make_persistent_id("tb-body"), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(body.id, body.hovered(), 0.15);
    if hover > 0.0 {
        ui.painter().rect_filled(area, CornerRadius::same((6.0 * k) as u8), c.hover.gamma_multiply(hover));
        ui.painter().rect_stroke(area, CornerRadius::same((6.0 * k) as u8), Stroke::new(1.0, c.edge.gamma_multiply(hover * 0.6)), egui::StrokeKind::Inside);
    }
    if body.clicked() {
        acts.push(Act::Open);
    }

    let progress = cfg.show_progress && np.is_some_and(|n| n.duration > 0.0);
    let under = if cfg.show_progress { 4.0 * k } else { 0.0 };
    let pad = 4.0 * k;
    let cover_sz = main.height() - 2.0 * pad - under;
    let cover_rect = Rect::from_min_size(main.min + Vec2::new(pad, pad), Vec2::splat(cover_sz));
    cover_or_note(ui, cover_rect, 4.0 * k, cover, c);
    if let Some(n) = np {
        if cfg.hide_without_media && cfg.pause_icon && !n.playing {
            ui.painter().rect_filled(cover_rect, CornerRadius::same((4.0 * k) as u8), Color32::from_black_alpha(130));
            kit::paint_icon(ui.painter(), cover_rect.center(), lc::PAUSE, cover_sz * 0.5, Color32::WHITE);
        }
        if cfg.player_icon {
            brand_badge(ui, cover_rect.right_bottom() - Vec2::splat(3.0 * k), 13.0 * k, n.service);
        }
    }

    let tx = cover_rect.right() + 8.0 * k;
    let right = main.right() - pad - buttons_w;
    let tw = (right - tx - if buttons_w > 0.0 { 4.0 * k } else { 0.0 }).max(10.0);
    let title_font = FontId::new(13.0 * k, family.clone());
    let artist_font = FontId::new(11.0 * k, family.clone());
    let scroll = cfg.marquee.then(|| (ui.input(|i| i.time), cfg.marquee_speed as f32 * k));
    match np {
        Some(n) => {
            let second = tip.map(|v| format!("{} : {v} %", crate::i18n::ts("Volume"))).unwrap_or_else(|| n.artist.clone());
            let y = main.top() + if second.is_empty() { main.height() * 0.5 - 8.0 * k } else { 3.0 * k };
            moving |= text_line(ui, Pos2::new(tx, y), tw, &n.title, title_font, c.fg, scroll);
            if !second.is_empty() {
                moving |= text_line(ui, Pos2::new(tx, y + 17.0 * k), tw, &second, artist_font, c.dim, scroll.filter(|_| tip.is_none()));
            }
        }
        None => {
            let text = tip.map_or_else(|| crate::i18n::ts("Rien en lecture").to_string(), |v| format!("{} : {v} %", crate::i18n::ts("Volume")));
            text_line(ui, Pos2::new(tx, main.top() + main.height() * 0.5 - 8.0 * k), tw, &text, artist_font, c.dim, None);
        }
    }

    if cfg.controls {
        let btn = super::BUTTON_W * k;
        let by = main.top() + (main.height() - under - btn) / 2.0;
        let play = if np.is_some_and(|n| n.playing) { lc::PAUSE } else { lc::PLAY };
        for (i, (id, glyph, act)) in [("prev", lc::SKIP_BACK, Act::Prev), ("toggle", play, Act::Toggle), ("next", lc::SKIP_FORWARD, Act::Next)].into_iter().enumerate() {
            let r = Rect::from_min_size(Pos2::new(right + i as f32 * btn, by), Vec2::splat(btn));
            if control(ui, r, k, glyph, id, c, np.is_some()) {
                acts.push(act);
            }
        }
    }

    if let (true, Some(n)) = (progress, np) {
        let y = main.bottom() - 3.0 * k;
        let track = Rect::from_min_max(Pos2::new(main.left() + pad, y - 1.5 * k), Pos2::new(main.right() - pad, y + 1.5 * k));
        ui.painter().rect_filled(track, CornerRadius::same(2), Color32::from_rgba_unmultiplied(c.fg.r(), c.fg.g(), c.fg.b(), 70));
        let fill = Rect::from_min_max(track.min, Pos2::new(track.left() + track.width() * n.progress(), track.bottom()));
        ui.painter().rect_filled(fill, CornerRadius::same(2), c.fg);
    }

    if let Some(r) = viz_rect {
        let acc = crate::gui::theme::c32(crate::gui::theme::get().accent_hi);
        let color = Color32::from_rgba_unmultiplied(acc.r(), acc.g(), acc.b(), 190);
        let playing = np.is_some_and(|n| n.playing);
        let levels = if playing { crate::visualizer::levels().to_vec() } else { Vec::new() };
        moving |= visualizer(ui, r, cfg, &levels, color) || playing;
    }
    moving
}

/// Fond d'une fenêtre flottante : translucide quand le flou de Windows est derrière, presque opaque sinon.
pub fn backdrop(ui: &egui::Ui, rect: Rect, c: Colors, acrylic: bool) {
    let alpha = if acrylic && cfg!(windows) { 175 } else { 247 };
    let fill = Color32::from_rgba_unmultiplied(c.back.r(), c.back.g(), c.back.b(), alpha);
    let r = CornerRadius::same(8);
    ui.painter().rect_filled(rect, r, fill);
    ui.painter().rect_stroke(rect, r, Stroke::new(1.0, c.edge), egui::StrokeKind::Inside);
}

/// Taille du volet, en points.
pub const CARD: Vec2 = Vec2::new(280.0, 60.0);

/// Contenu du volet : « À suivre » avec le titre suivant quand la plateforme le donne, sinon « En lecture ».
#[allow(clippy::too_many_arguments)]
pub(super) fn card_content(ui: &egui::Ui, rect: Rect, k: f32, label: &str, title: &str, artist: &str, cover: Option<&egui::TextureHandle>, c: Colors, family: &FontFamily) {
    let pad = 8.0 * k;
    let size = rect.height() - 2.0 * pad;
    let cr = Rect::from_min_size(rect.min + Vec2::splat(pad), Vec2::splat(size));
    cover_or_note(ui, cr, 4.0 * k, cover, c);
    let tx = cr.right() + 10.0 * k;
    let tw = (rect.right() - pad - tx).max(10.0);
    let acc = crate::gui::theme::c32(crate::gui::theme::get().accent_hi);
    text_line(ui, Pos2::new(tx, rect.top() + 5.0 * k), tw, label, FontId::new(10.5 * k, family.clone()), acc, None);
    let ty = if artist.is_empty() { rect.center().y - 4.0 * k } else { rect.top() + 21.0 * k };
    text_line(ui, Pos2::new(tx, ty), tw, title, FontId::new(12.5 * k, family.clone()), c.fg, None);
    if !artist.is_empty() {
        text_line(ui, Pos2::new(tx, ty + 17.0 * k), tw, artist, FontId::new(10.5 * k, family.clone()), c.dim, None);
    }
}

/// Image de la fenêtre du volet « À suivre ».
pub(super) fn card_frame(ui: &mut egui::Ui, sh: &Shared, screen: &str) {
    let ctx = ui.ctx().clone();
    let cfg = sh.mgr.settings().taskbar;
    let Some((t, total)) = sh.card_time(&cfg) else { return };
    let view = sh.mgr.hub.view();
    let Some(np) = crate::gui::overlay::now_playing(&view) else { return };
    let Some(env) = sh.env(screen) else { return };
    let Some(panel) = sh.panels.lock().unwrap().get(screen).and_then(|p| p.px) else { return };
    let ppp = ctx.pixels_per_point();
    let k = (panel.h() as f32 / (H * ppp)).clamp(0.5, 1.0);
    let w = (CARD.x * k * ppp).round().max(panel.w() as f32) as i32;
    let h = (CARD.y * k * ppp).round() as i32;
    let (alpha, ease) = appear(t, Some(total));
    let mut px = flyout_place(env.bar, panel, w, h, env.scale);
    // il monte depuis la barre
    let slide = ((1.0 - ease) * 12.0 * env.scale).round() as i32;
    px.top += slide;
    px.bottom += slide;
    if let Some(p) = sh.panels.lock().unwrap().get_mut(screen) {
        place_window(&mut p.card, &window_title(super::CARD_TITLE, &env), &ctx, px, ppp, env.tray, true, cfg.acrylic.then_some(env.light));
    }
    let c = colors(env.light);
    let rect = Rect::from_min_size(ui.max_rect().min, Vec2::new(px.w() as f32 / ppp, px.h() as f32 / ppp));
    let family = sh.family.lock().unwrap().clone();
    ui.set_opacity(alpha);
    backdrop(ui, rect, c, cfg.acrylic);
    let next = view.state.as_ref().and_then(|s| sh.mgr.up_next(s));
    let (label, title, artist, cover) = match next {
        Some(n) => (crate::i18n::ts("À suivre"), n.title, n.artist, n.cover),
        None => (crate::i18n::ts("En lecture"), np.title, np.artist, np.cover),
    };
    let tex = cover.as_deref().and_then(|u| sh.covers.texture(&ctx, u));
    card_content(ui, rect, k, label, &title, &artist, tex.as_ref(), c, &family);
    ctx.request_repaint_after(Duration::from_millis(16));
}
