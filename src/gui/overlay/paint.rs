//! Dessin de l'overlay : port fidèle de `Overlay.java` (5 styles), `Ui.java` (primitives) et `Icon.java` (icônes).
//! Toutes les coordonnées sont en « unités » identiques à celles du mod ; `Canvas` les convertit en points egui.
//! Limite connue : la police est celle d'egui, pas la police pixel de Minecraft (largeurs de texte légèrement différentes).

use super::NowPlaying;
use super::layout::{VOL_H, VOL_W};
use crate::config::{ColorMode, GradientDir, OverlayConfig, OverlayStyle, hsb_to_rgb};
use crate::gui::theme::{ALBUM, MUTED, OK, Palette, TEXT, lerp, luminance};
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Mesh, Pos2, Rect, Sense, Shape, TextureHandle, Vec2};
use std::time::Instant;

const BTN: i32 = 14;
/// Taille de police (points par unité) et décalage vertical pour que le texte tombe où tombe celui de Minecraft.
const FONT: f32 = 9.5;
const TEXT_DY: f32 = -1.5;

// Identifiants des zones cliquables (mêmes que dans le mod)
const PREV: usize = 0;
const PLAY: usize = 1;
const NEXT: usize = 2;
const VOL: usize = 3;
const MENU: usize = 4;
const BAR: usize = 5;
const VBAR: usize = 6;
const PANEL: usize = 7;
const PLIST: usize = 8;

/// Valeur animée qui se rapproche exponentiellement de sa cible, indépendante du nombre d'images par seconde.
#[derive(Debug, Clone)]
pub struct Anim {
    pub v: f32,
    last: Option<Instant>,
}

impl Anim {
    pub fn new(v: f32) -> Self {
        Self { v, last: None }
    }

    pub fn update(&mut self, target: f32, speed: f32, instant: bool) -> f32 {
        let now = Instant::now();
        let dt = self.last.map_or(0.016, |t| (now - t).as_secs_f32()).min(0.1);
        self.last = Some(now);
        self.step(target, speed, instant, dt)
    }

    pub fn step(&mut self, target: f32, speed: f32, instant: bool, dt: f32) -> f32 {
        if instant {
            self.v = target;
        } else {
            self.v += (target - self.v) * (dt * speed).min(1.0);
        }
        if (target - self.v).abs() < 0.002 {
            self.v = target;
        }
        self.v
    }
}

/// État d'animation et de popup de l'overlay (vit entre deux images).
#[derive(Debug, Clone)]
pub struct Fx {
    pub visible: Anim,
    pub vol: Anim,
    pub hov: [Anim; 9],
    pub vol_open: bool,
    /// Le curseur de volume a été ouvert par le Stream Deck (il se referme tout seul à la fin de l'affichage).
    pub vol_flashed: bool,
    pub vol_opened_ms: u64,
    pub track_key: String,
    pub track_changed_ms: u64,
    pub last_playing_ms: Option<u64>,
    /// Ligne de paroles affichée et instant où elle est apparue (départ du défilement des lignes trop longues).
    pub lyric_line: String,
    pub lyric_changed_ms: u64,
    /// Vrai quand une ligne de paroles défile : l'overlay se redessine alors plus souvent pour un mouvement fluide.
    pub scrolling: bool,
}

impl Default for Fx {
    fn default() -> Self {
        Self {
            visible: Anim::new(0.0),
            vol: Anim::new(0.0),
            hov: std::array::from_fn(|_| Anim::new(0.0)),
            vol_open: false,
            vol_flashed: false,
            vol_opened_ms: 0,
            track_key: String::new(),
            track_changed_ms: 0,
            last_playing_ms: None,
            lyric_line: String::new(),
            lyric_changed_ms: 0,
            scrolling: false,
        }
    }
}

impl Fx {
    /// Suit la piste en cours (fondu à chaque changement) et le dernier instant de lecture.
    pub fn track(&mut self, np: Option<&NowPlaying>, now_ms: u64) {
        let key = np.map(|n| format!("{}\0{}", n.title, n.artist)).unwrap_or_default();
        let line = np.and_then(|n| n.lyric.clone()).unwrap_or_default();
        if line != self.lyric_line {
            self.lyric_line = line;
            self.lyric_changed_ms = now_ms;
        }
        if key != self.track_key {
            self.track_key = key;
            self.track_changed_ms = now_ms;
        }
        if np.is_some_and(|n| n.playing) {
            self.last_playing_ms = Some(now_ms);
        }
    }

    pub fn recently_playing(&self, np: Option<&NowPlaying>, now_ms: u64) -> bool {
        np.is_some_and(|n| n.playing || self.last_playing_ms.is_some_and(|t| now_ms.saturating_sub(t) < 4000))
    }

    /// Vrai tant que quelque chose bouge à l'écran (la fenêtre doit alors se redessiner souvent).
    pub fn busy(&self) -> bool {
        let v = self.visible.v;
        (v > 0.0 && v < 1.0) || (self.vol.v > 0.0 && self.vol.v < 1.0) || self.hov.iter().any(|h| h.v > 0.0 && h.v < 1.0)
    }
}

/// Texte d'état affiché quand aucune musique n'est détectée (équivalent de `ConnectionStatus`).
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub text: String,
    pub ok: bool,
}

/// Ce que l'utilisateur a demandé en cliquant sur l'overlay.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Prev,
    Toggle,
    Next,
    Seek(f64),
    Volume(f64),
    /// Ouvre la fenêtre de Music Compagnon (équivalent du menu du mod).
    Menu,
    /// Ouvre la fenêtre des playlists (équivalent de l'écran de playlists du mod).
    Playlists,
}

pub struct Input<'a> {
    pub cfg: &'a OverlayConfig,
    pub pal: Palette,
    pub np: Option<&'a NowPlaying>,
    pub status: &'a Status,
    pub cover: Option<&'a TextureHandle>,
    pub now_ms: u64,
    /// Les zones sont-elles cliquables ? (faux pour l'aperçu des réglages et en mode « clics traversants »)
    pub live: bool,
    /// Le popup de volume s'ouvre au-dessus (panneau dans la moitié basse de l'écran) ou au-dessous.
    pub bottom: bool,
    /// Famille de police de l'overlay (police choisie, ou celle par défaut).
    pub family: FontFamily,
}

/// Couleur d'accent de l'overlay selon le type choisi : unie, dégradé (deux couleurs) ou arc-en-ciel qui tourne.
/// Chaque élément demande sa couleur à l'endroit où il est dessiné (fractions 0..1 du panneau).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tint {
    mode: ColorMode,
    a: [u8; 3],
    b: [u8; 3],
    dir: GradientDir,
    /// Position de l'arc-en-ciel (0..1, tourne avec le temps ; fixe si les animations sont coupées).
    phase: f32,
}

impl Tint {
    pub fn of(cfg: &OverlayConfig, now_ms: u64) -> Self {
        let phase = if cfg.animations { (now_ms % 8000) as f32 / 8000.0 } else { 0.0 };
        let a = match (cfg.color_mode, cfg.cover_accent) {
            (ColorMode::Cover, Some(c)) => c,
            _ => cfg.color.accent(cfg.custom_hue),
        };
        Self { mode: cfg.color_mode, a, b: cfg.color2.accent(cfg.custom_hue2), dir: cfg.gradient_dir, phase }
    }

    /// Couleur à la fraction `(fx, fy)` du panneau.
    pub fn at(&self, fx: f32, fy: f32) -> [u8; 3] {
        let (fx, fy) = (fx.clamp(0.0, 1.0), fy.clamp(0.0, 1.0));
        match self.mode {
            ColorMode::Solid | ColorMode::Cover => self.a,
            ColorMode::Gradient => lerp(self.a, self.b, if self.dir == GradientDir::Vertical { fy } else { fx }),
            // Bandes en diagonale qui défilent : la teinte avance avec le temps
            ColorMode::Rainbow => hsb_to_rgb((fx * 0.8 + fy * 0.35 - self.phase).rem_euclid(1.0), 0.72, 1.0),
        }
    }

    pub fn is_solid(&self) -> bool {
        matches!(self.mode, ColorMode::Solid | ColorMode::Cover)
    }
}

/// Remplissage d'une barre : couleur fixe, ou couleur d'accent de l'overlay (qui peut être un dégradé).
#[derive(Debug, Clone, Copy)]
enum Fill {
    Solid([u8; 3]),
    Accent,
}

fn a3(c: [u8; 3], mul: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (255.0 * mul.clamp(0.0, 1.0)).round() as u8)
}

fn jround(x: f32) -> i32 {
    (x + 0.5).floor() as i32
}

pub struct Canvas<'a> {
    ui: &'a mut egui::Ui,
    painter: egui::Painter,
    origin: Pos2,
    sc: f32,
    live: bool,
    family: FontFamily,
    tint: Tint,
    /// Taille du panneau en unités (pour convertir une position en fraction).
    size: (f32, f32),
}

impl<'a> Canvas<'a> {
    /// Couleur d'accent à l'endroit `(x, y)` (unités du panneau).
    fn acc(&self, x: f32, y: f32) -> [u8; 3] {
        self.tint.at(x / self.size.0.max(1.0), y / self.size.1.max(1.0))
    }

    /// Version éclaircie de la couleur d'accent (`accent_hi`).
    fn hi(&self, x: f32, y: f32) -> [u8; 3] {
        lerp(self.acc(x, y), [255, 255, 255], 0.28)
    }

    /// Grille de sommets colorés (dégradé réel entre sommets) : `col(x, y)` donne la couleur de chaque sommet (unités).
    fn mesh(&self, x0: f32, y0: f32, x1: f32, y1: f32, nx: usize, ny: usize, col: impl Fn(f32, f32) -> Color32) {
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let mut m = Mesh::default();
        for j in 0..=ny {
            for i in 0..=nx {
                let (x, y) = (x0 + (x1 - x0) * i as f32 / nx as f32, y0 + (y1 - y0) * j as f32 / ny as f32);
                m.vertices.push(egui::epaint::Vertex { pos: self.origin + Vec2::new(x, y) * self.sc, uv: egui::epaint::WHITE_UV, color: col(x, y) });
            }
        }
        let row = (nx + 1) as u32;
        for j in 0..ny as u32 {
            for i in 0..nx as u32 {
                let a = j * row + i;
                m.indices.extend([a, a + 1, a + row + 1, a, a + row + 1, a + row]);
            }
        }
        self.painter.add(Shape::mesh(m));
    }

    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.origin + Vec2::new(x, y) * self.sc, Vec2::new(w, h) * self.sc)
    }

    fn fill(&self, x0: i32, y0: i32, x1: i32, y1: i32, c: Color32) {
        if x1 > x0 && y1 > y0 {
            self.painter.rect_filled(self.r(x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32), 0.0, c);
        }
    }

    fn rrect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = r.clamp(0.0, w.min(h) / 2.0);
        let rad = CornerRadius::same(((r * self.sc).round() as i32).clamp(0, 255) as u8);
        self.painter.rect_filled(self.r(x, y, w, h), rad, c);
    }

    fn panel(&self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Color32, border: Color32) {
        // Fond puis contour seul, tracé en dehors : un contour plein dessiné sous le fond transparaîtrait à travers lui dès que
        // l'opacité baisse (au lieu de laisser voir le bureau).
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = r.clamp(0.0, w.min(h) / 2.0);
        let rad = CornerRadius::same(((r * self.sc).round() as i32).clamp(0, 255) as u8);
        self.painter.rect(self.r(x, y, w, h), rad, fill, egui::Stroke::new(self.sc.max(1.0), border), egui::StrokeKind::Outside);
    }

    fn font(&self, mult: f32) -> FontId {
        FontId::new(FONT * self.sc * mult, self.family.clone())
    }

    /// Largeur d'un texte en unités.
    pub fn width(&self, s: &str, mult: f32) -> f32 {
        self.painter.layout_no_wrap(s.to_string(), self.font(mult), Color32::WHITE).size().x / self.sc
    }

    fn text(&self, x: f32, y: f32, s: &str, c: Color32) {
        self.painter.text(self.origin + Vec2::new(x, y + TEXT_DY) * self.sc, egui::Align2::LEFT_TOP, s, self.font(1.0), c);
    }

    /// Texte limité à un rectangle `(x, y, largeur, hauteur)` en unités : ce qui dépasse n'est pas dessiné (défilement des paroles).
    fn text_clipped(&self, x: f32, y: f32, s: &str, c: Color32, clip: (f32, f32, f32, f32)) {
        let p = self.painter.with_clip_rect(self.r(clip.0, clip.1, clip.2, clip.3).intersect(self.painter.clip_rect()));
        p.text(self.origin + Vec2::new(x, y + TEXT_DY) * self.sc, egui::Align2::LEFT_TOP, s, self.font(1.0), c);
    }

    /// Tronque avec « … » (même recherche dichotomique que `Ui.fit`).
    fn fit(&self, s: &str, max_w: f32) -> String {
        if max_w <= 0.0 {
            return String::new();
        }
        if self.width(s, 1.0) <= max_w {
            return s.to_string();
        }
        let chars: Vec<char> = s.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let t: String = chars[..mid].iter().collect::<String>() + "…";
            if self.width(&t, 1.0) <= max_w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        if lo == 0 { String::new() } else { chars[..lo].iter().collect::<String>() + "…" }
    }

    /// Barre de progression / volume à bouts arrondis, avec poignée optionnelle (`Ui.bar`).
    #[allow(clippy::too_many_arguments)]
    fn bar(&self, x: i32, y: i32, w: i32, h: i32, frac: f32, bg: [u8; 3], fg: Fill, knob: f32, alpha: f32) {
        self.rrect(x as f32, y as f32, w as f32, h as f32, (h / 2) as f32, a3(bg, alpha));
        let fw = jround(w as f32 * frac.clamp(0.0, 1.0));
        if fw > 0 {
            let len = fw.max(h);
            let cy = y as f32 + h as f32 / 2.0;
            match fg {
                Fill::Solid(c) => self.rrect(x as f32, y as f32, len as f32, h as f32, (h / 2) as f32, a3(c, alpha)),
                Fill::Accent if self.tint.is_solid() => self.rrect(x as f32, y as f32, len as f32, h as f32, (h / 2) as f32, a3(self.tint.a, alpha)),
                Fill::Accent => {
                    // Bouts arrondis dans la couleur du bout, entre les deux : dégradé réel
                    let r = h as f32 / 2.0;
                    self.rrect(x as f32, y as f32, h as f32, h as f32, r, a3(self.acc(x as f32 + r, cy), alpha));
                    let end = (x + len) as f32;
                    self.rrect(end - h as f32, y as f32, h as f32, h as f32, r, a3(self.acc(end - r, cy), alpha));
                    let nx = ((len / 3).clamp(1, 80)) as usize;
                    self.mesh(x as f32 + r, y as f32, end - r, (y + h) as f32, nx, 1, |px, _| a3(self.acc(px, cy), alpha));
                }
            }
        }
        if knob > 0.01 {
            let k = h + 3;
            let kx = x + (fw - k / 2).clamp(0, (w - k).max(0));
            self.rrect(kx as f32, (y + h / 2 - k / 2) as f32, k as f32, k as f32, (k / 2) as f32, a3([255, 255, 255], alpha * knob));
        }
    }

    /// Zone cliquable. `None` si l'overlay n'est pas interactif.
    fn hit(&mut self, id: usize, x: f32, y: f32, w: f32, h: f32) -> Option<egui::Response> {
        self.live.then(|| {
            let rect = self.r(x, y, w, h);
            // Le fond du panneau ne capte que les clics : le glisser reste libre pour déplacer l'overlay.
            let sense = if id == PANEL { Sense::click() } else { Sense::click_and_drag() };
            self.ui.interact(rect, self.ui.scope_id().with(("ov-hit", id)), sense)
        })
    }

    /// Zone qui absorbe le clic sans rien faire (le glisser reste libre pour déplacer l'overlay).
    fn inert(&mut self, id: usize, x: f32, y: f32, w: f32, h: f32) {
        if self.live {
            let rect = self.r(x, y, w, h);
            self.ui.interact(rect, self.ui.scope_id().with(("ov-hit", id)), Sense::click());
        }
    }

    /// Fraction horizontale (0..1) du pointeur dans une zone de largeur `w` commençant à `x` (unités).
    fn frac_x(&self, resp: &egui::Response, x: f32, w: f32) -> Option<f32> {
        let p = resp.interact_pointer_pos()?;
        Some(((p.x - self.origin.x) / self.sc - x) / w).map(|f| f.clamp(0.0, 1.0))
    }

    fn icon(&self, ic: Icon, cx: i32, cy: i32, s: i32, c: Color32) {
        let h = s / 2;
        let f = |x0: i32, y0: i32, x1: i32, y1: i32| self.fill(x0, y0, x1, y1, c);
        let tri = |x0: i32, w: i32, hh: i32, right: bool| {
            let (a, b, tip) = if right {
                (Pos2::new(x0 as f32, 0.0), Pos2::new(x0 as f32, 0.0), x0 + w)
            } else {
                (Pos2::new((x0 + w) as f32, 0.0), Pos2::new((x0 + w) as f32, 0.0), x0)
            };
            let pts = vec![
                self.origin + Vec2::new(a.x, cy as f32 - hh as f32 / 2.0) * self.sc,
                self.origin + Vec2::new(tip as f32, cy as f32) * self.sc,
                self.origin + Vec2::new(b.x, cy as f32 + hh as f32 / 2.0) * self.sc,
            ];
            self.painter.add(Shape::convex_polygon(pts, c, egui::Stroke::NONE));
        };
        match ic {
            Icon::Play => tri(cx - s / 3, s * 2 / 3, s, true),
            Icon::Pause => {
                let bw = (s / 4).max(2);
                f(cx - bw - 1, cy - h, cx - 1, cy + h);
                f(cx + 1, cy - h, cx + bw + 1, cy + h);
            }
            Icon::Next => {
                tri(cx - s / 2, s / 2 + 1, s, true);
                f(cx + s / 4, cy - h, cx + s / 4 + (s / 6).max(2), cy + h);
            }
            Icon::Prev => {
                tri(cx - 1, s / 2 + 1, s, false);
                f(cx - s / 4 - (s / 6).max(2), cy - h, cx - s / 4, cy + h);
            }
            Icon::Volume | Icon::Mute => {
                f(cx - h, cy - s / 6, cx - h + s / 4, cy + s / 6 + 1);
                tri(cx - h + s / 4, s / 3, s * 2 / 3, false);
                if ic == Icon::Volume {
                    f(cx + s / 8 + 1, cy - s / 5, cx + s / 8 + 2, cy + s / 5 + 1);
                    f(cx + s / 4 + 2, cy - s / 3, cx + s / 4 + 3, cy + s / 3 + 1);
                } else {
                    for i in -(s / 5)..=(s / 5) {
                        f(cx + s / 8 + 3 + i, cy + i, cx + s / 8 + 4 + i, cy + i + 1);
                        f(cx + s / 8 + 3 + i, cy - i, cx + s / 8 + 4 + i, cy - i + 1);
                    }
                }
            }
            Icon::List => {
                for i in -1..=1 {
                    f(cx - h, cy + i * (s / 3) - 1, cx - h + 2, cy + i * (s / 3) + 1);
                    f(cx - h + 4, cy + i * (s / 3) - 1, cx + h, cy + i * (s / 3) + 1);
                }
            }
            Icon::Playlist => {
                // trois lignes + une note : « file de lecture »
                for i in -1..=1 {
                    f(cx - h, cy + i * (s / 3) - 1, cx + h / 2, cy + i * (s / 3) + 1);
                }
                tri(cx + h / 2 + 1, s / 3, s / 3 + 1, true);
            }
            Icon::Note => {
                f(cx - h, cy + h / 2, cx - h + s / 3 + 1, cy + h / 2 + s / 4);
                f(cx - h + s / 3, cy - h, cx - h + s / 3 + 1, cy + h / 2 + 1);
                f(cx - h + s / 3, cy - h, cx + h, cy - h + 2);
                f(cx + h - 1, cy - h, cx + h, cy - h + s / 3);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Prev,
    Volume,
    Mute,
    List,
    Note,
    Playlist,
}

fn artist_of(np: &NowPlaying) -> String {
    if np.artist.trim().is_empty() { crate::i18n::ts("Artiste inconnu").to_string() } else { np.artist.clone() }
}

fn vol_icon(np: &NowPlaying) -> Icon {
    if np.can_volume && np.volume <= 0.001 { Icon::Mute } else { Icon::Volume }
}

fn minimal_line(cfg: &OverlayConfig, np: &NowPlaying) -> String {
    let title = if cfg.show_title { np.title.as_str() } else { "" };
    let artist = if cfg.show_artist { np.artist.trim() } else { "" };
    match (title.is_empty(), artist.is_empty()) {
        (false, false) => format!("{title}  ·  {artist}"),
        (false, true) => title.to_string(),
        (true, false) => artist.to_string(),
        (true, true) => String::new(),
    }
}

/// Largeur (unités) du texte « titre · artiste » du style minimaliste, mesurée avec la police de l'overlay.
pub fn measure_minimal(painter: &egui::Painter, cfg: &OverlayConfig, np: &NowPlaying, family: &FontFamily) -> f32 {
    painter.layout_no_wrap(minimal_line(cfg, np), FontId::new(FONT, family.clone()), Color32::WHITE).size().x
}

/// Dessine l'overlay entier. `origin` = coin haut-gauche du panneau (déjà décalé par l'animation de glissement),
/// `sc` = échelle, `(w, h)` = taille du panneau en unités, `al` = opacité globale (réglage × apparition).
pub fn draw(ui: &mut egui::Ui, origin: Pos2, sc: f32, size: (f32, f32), al: f32, inp: &Input, fx: &mut Fx, out: &mut Vec<Act>) {
    let painter = ui.painter().clone();
    let tint = Tint::of(inp.cfg, inp.now_ms);
    let mut cv = Canvas { ui, painter, origin, sc, live: inp.live, family: inp.family.clone(), tint, size };
    let (w, h) = (size.0 as i32, size.1 as i32);
    let anim = inp.cfg.animations;
    let pal = inp.pal;
    let Some(np) = inp.np else {
        let small = matches!(inp.cfg.style, OverlayStyle::Compact | OverlayStyle::Minimal);
        cv.panel(0.0, 0.0, w as f32, h as f32, if small { 5.0 } else { 6.0 }, a3(pal.bg, al), a3(pal.border, al));
        if small {
            cv.icon(Icon::Note, 13, h / 2, 10, a3(cv.acc(13.0, (h / 2) as f32), al));
            let t = cv.fit(&inp.status.text, (w - 30) as f32);
            cv.text(24.0, ((h - 8) / 2) as f32, &t, a3(if inp.status.ok { OK } else { MUTED }, al));
            if let Some(r) = cv.hit(PANEL, 0.0, 0.0, w as f32, h as f32)
                && (r.clicked() || r.secondary_clicked()) {
                    out.push(Act::Menu);
                }
        } else {
            cv.icon(Icon::Note, 20, 20, 14, a3(cv.acc(20.0, 20.0), al));
            let t = cv.fit("Music Compagnon", (w - 36 - 40) as f32);
            cv.text(36.0, 11.0, &t, a3(TEXT, al));
            let t = cv.fit(&inp.status.text, (w - 36 - 40) as f32);
            cv.text(36.0, 22.0, &t, a3(if inp.status.ok { OK } else { MUTED }, al));
            button(&mut cv, fx, inp, out, MENU, w - 8 - BTN, 13, BTN, Icon::List, 9, false, al);
        }
        return;
    };
    let fade = if anim { ((inp.now_ms.saturating_sub(fx.track_changed_ms)) as f32 / 350.0).min(1.0) } else { 1.0 };
    let ctx = Ctx { inp, np, w, h, al, anim, fade };
    match inp.cfg.style {
        OverlayStyle::Compact => compact(&mut cv, fx, &ctx, out),
        OverlayStyle::Minimal => minimal(&mut cv, &ctx, out),
        OverlayStyle::Extended => extended(&mut cv, fx, &ctx, out),
        OverlayStyle::Modern => modern(&mut cv, fx, &ctx, out),
        OverlayStyle::Classic => classic(&mut cv, fx, &ctx, out),
    }
    if inp.cfg.show_visualizer && np.playing && !matches!(inp.cfg.style, OverlayStyle::Minimal) {
        // la zone du visualiseur s'arrête au-dessus de la bande de paroles (elle ne la recouvre plus)
        let lyrics_h = if !inp.cfg.visualizer_on_lyrics && inp.cfg.show_lyrics && np.lyric.is_some() && matches!(inp.cfg.style, OverlayStyle::Classic | OverlayStyle::Extended | OverlayStyle::Modern) { super::layout::LYRICS_H } else { 0.0 };
        let bottom = h as f32 - lyrics_h - 1.0;
        let zone_h = (h as f32 * 0.30).min(bottom - 4.0).max(4.0);
        let lv = crate::visualizer::levels();
        let col = a3(cv.acc(w as f32 / 2.0, h as f32), 0.45 * al);
        let r = cv.r(8.0, bottom - zone_h, w as f32 - 16.0, zone_h);
        super::super::vizdraw::paint(&cv.painter, inp.cfg.visualizer_style, &lv, r, col);
    }
    // les paroles sont dessinées APRÈS le visualiseur : en mode « sur les paroles », le texte reste lisible devant les barres
    if inp.cfg.show_lyrics && matches!(inp.cfg.style, OverlayStyle::Classic | OverlayStyle::Extended | OverlayStyle::Modern) {
        lyrics_strip(&mut cv, fx, &ctx);
    }
    let popup = (matches!(inp.cfg.style, OverlayStyle::Classic | OverlayStyle::Modern) && inp.cfg.show_buttons) || fx.vol_flashed || fx.vol.v > 0.01;
    if popup {
        volume_popup(&mut cv, fx, &ctx, out);
    }
}

struct Ctx<'a> {
    inp: &'a Input<'a>,
    np: &'a NowPlaying,
    w: i32,
    h: i32,
    al: f32,
    anim: bool,
    fade: f32,
}

impl Ctx<'_> {
    fn tal(&self) -> f32 {
        self.al * (0.25 + 0.75 * self.fade)
    }
}

fn draw_cover(cv: &Canvas, c: &Ctx, x: i32, y: i32, size: i32) {
    let alpha = c.al * (0.3 + 0.7 * c.fade);
    let pal = c.inp.pal;
    match c.inp.cover {
        Some(tex) => {
            let rect = cv.r(x as f32, y as f32, size as f32, size as f32);
            let tint = Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
            egui::Image::new(tex).tint(tint).paint_at(cv.ui, rect);
        }
        None => {
            cv.rrect(x as f32, y as f32, size as f32, size as f32, (size / 12).max(2) as f32, a3(pal.panel_hi, alpha));
            cv.icon(Icon::Note, x + size / 2, y + size / 2, (size / 3).max(8), a3(MUTED, alpha));
        }
    }
}

fn equalizer(cv: &Canvas, c: &Ctx, x: i32, baseline: i32, bars: i32, max_h: i32) {
    for i in 0..bars {
        let h = if c.np.playing && c.anim {
            2 + jround((max_h - 2) as f32 * ((c.inp.now_ms as f64 / 170.0 + i as f64 * 1.9).sin().abs() as f32))
        } else if c.np.playing {
            max_h
        } else {
            2
        };
        cv.fill(x + i * 3, baseline - h, x + i * 3 + 2, baseline, a3(cv.acc((x + i * 3) as f32, baseline as f32), c.al));
    }
}

#[allow(clippy::too_many_arguments)]
fn button(cv: &mut Canvas, fx: &mut Fx, inp: &Input, out: &mut Vec<Act>, id: usize, bx: i32, by: i32, size: i32, icon: Icon, is: i32, primary: bool, al: f32) {
    let resp = cv.hit(id, bx as f32, by as f32, size as f32, size as f32);
    let over = resp.as_ref().is_some_and(|r| r.hovered());
    let hv = fx.hov[id].update(if over { 1.0 } else { 0.0 }, 14.0, !inp.cfg.animations);
    let pal = inp.pal;
    if primary || hv > 0.01 {
        let gi = if inp.cfg.animations { jround(hv) } else { 0 };
        let (x, y, s) = ((bx - gi) as f32, (by - gi) as f32, (size + 2 * gi) as f32);
        let bg = if primary {
            let (cx, cy) = ((bx + size / 2) as f32, (by + size / 2) as f32);
            a3(lerp(cv.acc(cx, cy), cv.hi(cx, cy), hv), al)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, (0x30 as f32 * hv * al).round() as u8)
        };
        cv.rrect(x, y, s, s, s / 2.0, bg);
    }
    let fg = if primary {
        if cv.tint.is_solid() { pal.on_accent } else if luminance(cv.acc((bx + size / 2) as f32, (by + size / 2) as f32)) > 0.58 { [0x11, 0x11, 0x16] } else { [255, 255, 255] }
    } else {
        lerp(MUTED, TEXT, hv)
    };
    cv.icon(icon, bx + size / 2, by + size / 2, is, a3(fg, al));
    if let Some(r) = resp
        && r.clicked() {
            match id {
                PREV => out.push(Act::Prev),
                PLAY => out.push(Act::Toggle),
                NEXT => out.push(Act::Next),
                MENU => out.push(Act::Menu),
                PLIST => out.push(Act::Playlists),
                VOL => {
                    fx.vol_open = !fx.vol_open;
                    fx.vol_opened_ms = inp.now_ms;
                }
                _ => {}
            }
        }
}

/// Barre de progression cliquable + temps écoulé / durée. `glow` : tête lumineuse (style moderne).
#[allow(clippy::too_many_arguments)]
fn progress(cv: &mut Canvas, fx: &mut Fx, c: &Ctx, out: &mut Vec<Act>, bx: i32, by: i32, bw: i32, bh: i32, text_y: i32, glow: bool) {
    let pal = c.inp.pal;
    let resp = cv.hit(BAR, bx as f32, (by - 4) as f32, bw as f32, 12.0);
    let over = c.np.can_seek && resp.as_ref().is_some_and(|r| r.hovered());
    let hv = fx.hov[BAR].update(if over { 1.0 } else { 0.0 }, 14.0, !c.anim);
    let frac = c.np.progress();
    cv.bar(bx, by, bw, bh, frac, pal.track, Fill::Accent, hv, c.al);
    if glow {
        let hx = bx + jround(bw as f32 * frac);
        cv.rrect((hx - 5) as f32, (by + bh / 2 - 5) as f32, 10.0, 10.0, 5.0, a3(cv.acc(hx as f32, (by + bh / 2) as f32), c.al * 0.28));
    }
    cv.text(bx as f32, text_y as f32, &fmt_time(c.np.position), a3(MUTED, c.al));
    let total = fmt_time(c.np.duration);
    let tw = cv.width(&total, 1.0);
    cv.text(bx as f32 + bw as f32 - tw, text_y as f32, &total, a3(MUTED, c.al));
    seek_click(cv, c, out, resp, bx, bw);
}

fn seek_click(cv: &Canvas, c: &Ctx, out: &mut Vec<Act>, resp: Option<egui::Response>, bx: i32, bw: i32) {
    if let Some(r) = resp
        && (r.clicked() || r.drag_stopped()) && c.np.can_seek && c.np.duration > 0.0
            && let Some(f) = cv.frac_x(&r, bx as f32, bw as f32) {
                out.push(Act::Seek(f as f64 * c.np.duration));
            }
}

pub fn fmt_time(sec: f64) -> String {
    let s = sec.max(0.0).round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn service_pill(cv: &Canvas, c: &Ctx, right_margin: i32, y: i32, eq_dx: i32, eq_y: i32, bars: i32, max_h: i32, extra: i32) -> i32 {
    let name = c.np.service;
    let pw = cv.width(name, 1.0).round() as i32;
    cv.text((c.w - right_margin - pw) as f32, y as f32, name, a3(cv.hi((c.w - right_margin - pw) as f32, y as f32), c.al));
    equalizer(cv, c, c.w - right_margin - pw - eq_dx, eq_y, bars, max_h);
    pw + extra
}

/// Bande de paroles : séparateur fin puis la ligne en cours, centrée, en couleur d'accent.
fn lyrics_strip(cv: &mut Canvas, fx: &mut Fx, c: &Ctx) {
    fx.scrolling = false;
    let Some(line) = &c.np.lyric else { return };
    let y = c.h - super::layout::LYRICS_H as i32;
    let pal = c.inp.pal;
    cv.fill(8, y, c.w - 8, y + 1, a3(pal.border, c.al));
    let avail = (c.w - 16) as f32;
    let tw = cv.width(line, 1.0);
    let col = if c.np.playing { cv.hi(c.w as f32 / 2.0, y as f32) } else { MUTED };
    let col = a3(col, c.al * (0.4 + 0.6 * c.fade));
    // passage sans paroles : une note dessinée (la police de l'overlay n'a pas le caractère ♫)
    if line == crate::lyrics::NOTE {
        note_icon(cv, c.w / 2, y + 2, col);
        return;
    }
    if tw <= avail {
        cv.text((c.w as f32 - tw) / 2.0, (y + 4) as f32, line, col);
        return;
    }
    // Ligne trop longue pour le panneau : elle défile de gauche à droite puis revient (aller-retour), au lieu d'être coupée par « … ».
    let elapsed = c.inp.now_ms.saturating_sub(fx.lyric_changed_ms) as f64 / 1000.0;
    let off = if c.np.playing && c.anim { marquee_offset(elapsed, tw - avail) } else { 0.0 };
    fx.scrolling = c.np.playing && c.anim;
    cv.text_clipped(8.0 - off, (y + 4) as f32, line, col, (8.0, y as f32 + 1.0, avail, super::layout::LYRICS_H - 1.0));
}

/// Deux croches liées (♫), 11 × 11 unités, centrées en `cx`.
fn note_icon(cv: &mut Canvas, cx: i32, y: i32, col: Color32) {
    let x = cx - 5;
    cv.fill(x + 3, y, x + 11, y + 2, col); // barre
    cv.fill(x + 3, y, x + 4, y + 9, col); // hampes
    cv.fill(x + 10, y, x + 11, y + 8, col);
    cv.fill(x, y + 8, x + 4, y + 11, col); // têtes
    cv.fill(x + 7, y + 7, x + 11, y + 10, col);
}

/// Décalage horizontal (unités) d'une ligne qui dépasse de `overflow` : pause au début, défilement jusqu'au bout, pause, retour, en boucle.
pub fn marquee_offset(elapsed_s: f64, overflow: f32) -> f32 {
    const SPEED: f64 = 32.0; // unités par seconde
    const PAUSE: f64 = 0.9;
    let travel = (overflow as f64 / SPEED).max(0.8);
    let cycle = 2.0 * (PAUSE + travel);
    let t = elapsed_s.max(0.0) % cycle;
    let frac = if t < PAUSE {
        0.0
    } else if t < PAUSE + travel {
        (t - PAUSE) / travel
    } else if t < 2.0 * PAUSE + travel {
        1.0
    } else {
        1.0 - (t - 2.0 * PAUSE - travel) / travel
    };
    (frac.clamp(0.0, 1.0) * overflow as f64) as f32
}

// ── Classique ────────────────────────────────────────────────────────────────
fn classic(cv: &mut Canvas, fx: &mut Fx, c: &Ctx, out: &mut Vec<Act>) {
    let (cfg, pal, np) = (c.inp.cfg, c.inp.pal, c.np);
    cv.panel(0.0, 0.0, c.w as f32, c.h as f32, 6.0, a3(pal.bg, c.al), a3(pal.border, c.al));
    let text_x = if cfg.show_cover { 64 } else { 8 };
    let tal = c.tal();
    if cfg.show_cover {
        draw_cover(cv, c, 8, 8, 48);
    }
    let mut pill = 0;
    if cfg.show_service {
        pill = service_pill(cv, c, 8, 9, 12, 17, 3, 5, 16);
    }
    let mut ty = 9;
    let max_w = c.w - text_x - 8;
    if cfg.show_title {
        let t = cv.fit(&np.title, (max_w - pill) as f32);
        cv.text(text_x as f32, ty as f32, &t, a3(TEXT, tal));
        ty += 11;
    }
    if cfg.show_artist {
        let t = cv.fit(&artist_of(np), max_w as f32);
        cv.text(text_x as f32, ty as f32, &t, a3(MUTED, tal));
        ty += 11;
    }
    if cfg.show_album && !np.album.trim().is_empty() {
        let t = cv.fit(&np.album, max_w as f32);
        cv.text(text_x as f32, ty as f32, &t, a3(ALBUM, tal));
    }
    if cfg.show_buttons {
        let by = 42;
        let i = c.inp;
        button(cv, fx, i, out, PREV, text_x, by, BTN, Icon::Prev, 8, false, c.al);
        button(cv, fx, i, out, PLAY, text_x + 17, by, BTN, if np.playing { Icon::Pause } else { Icon::Play }, 8, true, c.al);
        button(cv, fx, i, out, NEXT, text_x + 34, by, BTN, Icon::Next, 8, false, c.al);
        button(cv, fx, i, out, VOL, text_x + 56, by, BTN, vol_icon(np), 9, false, c.al);
        button(cv, fx, i, out, MENU, c.w - 8 - BTN, by, BTN, Icon::List, 9, false, c.al);
        button(cv, fx, i, out, PLIST, c.w - 8 - BTN * 2 - 3, by, BTN, Icon::Playlist, 9, false, c.al);
    }
    if cfg.show_progress {
        progress(cv, fx, c, out, 8, 63, c.w - 16, 4, 71, false);
    }
}

// ── Compact ──────────────────────────────────────────────────────────────────
fn compact(cv: &mut Canvas, _fx: &mut Fx, c: &Ctx, out: &mut Vec<Act>) {
    let (cfg, pal, np) = (c.inp.cfg, c.inp.pal, c.np);
    cv.panel(0.0, 0.0, c.w as f32, c.h as f32, 5.0, a3(pal.bg, c.al), a3(pal.border, c.al));
    let panel = cv.hit(PANEL, 0.0, 0.0, c.w as f32, c.h as f32); // enregistré d'abord : les zones suivantes sont prioritaires
    let tal = c.tal();
    let mut text_x = 6;
    if cfg.show_cover {
        draw_cover(cv, c, 4, 4, 20);
        text_x = 29;
    }
    let max_w = (c.w - text_x - 18) as f32;
    let mut ty = if cfg.show_title && cfg.show_artist { 5.0 } else { 10.0 };
    if cfg.show_title {
        let t = cv.fit(&np.title, max_w);
        cv.text(text_x as f32, ty, &t, a3(TEXT, tal));
        ty += 10.0;
    }
    if cfg.show_artist {
        let t = cv.fit(&artist_of(np), max_w);
        cv.text(text_x as f32, ty, &t, a3(MUTED, tal));
    }
    equalizer(cv, c, c.w - 13, 13, 3, 6);
    if cfg.show_progress {
        // Barre purement visuelle : ni déplacement dans le morceau, ni survol, ni clic. La zone est quand même enregistrée (et
        // ignorée) pour qu'un clic dessus ne déclenche pas non plus lecture / pause : il ne fait RIEN.
        cv.inert(BAR, 4.0, 22.0, (c.w - 8) as f32, 8.0);
        cv.bar(4, 26, c.w - 8, 2, np.progress(), pal.track, Fill::Accent, 0.0, c.al * 0.8);
    }
    panel_click(panel, true, out);
}

fn panel_click(panel: Option<egui::Response>, has_track: bool, out: &mut Vec<Act>) {
    if let Some(r) = panel {
        if r.secondary_clicked() || (r.clicked() && !has_track) {
            out.push(Act::Menu);
        } else if r.clicked() {
            out.push(Act::Toggle);
        }
    }
}

// ── Minimaliste ──────────────────────────────────────────────────────────────
fn minimal(cv: &mut Canvas, c: &Ctx, out: &mut Vec<Act>) {
    let (pal, np) = (c.inp.pal, c.np);
    let al = c.al;
    cv.panel(0.0, 0.0, c.w as f32, c.h as f32, 5.0, a3(pal.bg, al * 0.9), a3(pal.border, al * 0.9));
    let panel = cv.hit(PANEL, 0.0, 0.0, c.w as f32, c.h as f32);
    cv.icon(if np.playing { Icon::Play } else { Icon::Pause }, 11, c.h / 2, 7, a3(cv.acc(11.0, (c.h / 2) as f32), al));
    let max_w = (c.w - 22 - 6) as f32;
    let cfg = c.inp.cfg;
    let ty = ((c.h - 8) / 2) as f32;
    let title = if cfg.show_title { cv.fit(&np.title, max_w) } else { String::new() };
    cv.text(22.0, ty, &title, a3(TEXT, al));
    let used = cv.width(&title, 1.0);
    if cfg.show_artist && !np.artist.trim().is_empty() && used < max_w {
        let lead = if cfg.show_title { "  ·  " } else { "" };
        let t = cv.fit(&format!("{lead}{}", np.artist.trim()), max_w - used);
        cv.text(22.0 + used, ty, &t, a3(MUTED, al));
    }
    panel_click(panel, true, out);
}

// ── Étendu ───────────────────────────────────────────────────────────────────
fn extended(cv: &mut Canvas, fx: &mut Fx, c: &Ctx, out: &mut Vec<Act>) {
    let (cfg, pal, np) = (c.inp.cfg, c.inp.pal, c.np);
    cv.panel(0.0, 0.0, c.w as f32, c.h as f32, 7.0, a3(pal.bg, c.al), a3(pal.border, c.al));
    let tal = c.tal();
    let mut text_x = 8;
    if cfg.show_cover {
        draw_cover(cv, c, 8, 8, 64);
        text_x = 80;
    }
    let mut pill = 0;
    if cfg.show_service {
        pill = service_pill(cv, c, 8, 9, 12, 17, 3, 5, 16);
    }
    let max_w = c.w - text_x - 8;
    let mut ty = 9;
    if cfg.show_title {
        let t = cv.fit(&np.title, (max_w - pill) as f32);
        cv.text(text_x as f32, ty as f32, &t, a3(TEXT, tal));
        ty += 11;
    }
    if cfg.show_artist {
        let t = cv.fit(&artist_of(np), max_w as f32);
        cv.text(text_x as f32, ty as f32, &t, a3(MUTED, tal));
        ty += 11;
    }
    if cfg.show_album && !np.album.trim().is_empty() {
        let t = cv.fit(&np.album, max_w as f32);
        cv.text(text_x as f32, ty as f32, &t, a3(ALBUM, tal));
    }
    let state = if np.playing { crate::i18n::ts("En lecture") } else { crate::i18n::ts("En pause") };
    let t = cv.fit(state, max_w as f32);
    cv.text(text_x as f32, 46.0, &t, a3(if np.playing { cv.hi(text_x as f32, 46.0) } else { MUTED }, c.al));
    if cfg.show_buttons {
        let by = 64;
        let i = c.inp;
        button(cv, fx, i, out, PREV, 8, by, 16, Icon::Prev, 9, false, c.al);
        button(cv, fx, i, out, PLAY, 28, by, 16, if np.playing { Icon::Pause } else { Icon::Play }, 9, true, c.al);
        button(cv, fx, i, out, NEXT, 48, by, 16, Icon::Next, 9, false, c.al);
        let can = np.can_volume;
        cv.icon(Icon::Volume, 88, by + 8, 9, a3(if can { MUTED } else { [0x55, 0x55, 0x6A] }, c.al));
        let (vx, vw) = (98, 96);
        let resp = cv.hit(VBAR, vx as f32, by as f32, vw as f32, 16.0);
        let over = can && resp.as_ref().is_some_and(|r| r.hovered());
        let hv = fx.hov[VBAR].update(if over { 1.0 } else { 0.0 }, 14.0, !c.anim);
        cv.bar(vx, by + 6, vw, 4, if can { np.volume as f32 } else { 0.0 }, pal.track, if can { Fill::Accent } else { Fill::Solid(MUTED) }, hv, c.al);
        let label = if can { format!("{}%", (np.volume * 100.0).round() as i32) } else { "–".into() };
        cv.text((vx + vw + 6) as f32, (by + 4) as f32, &label, a3(MUTED, c.al));
        volume_click(cv, c, out, resp, vx, vw);
        button(cv, fx, i, out, MENU, c.w - 8 - 16, by, 16, Icon::List, 9, false, c.al);
        button(cv, fx, i, out, PLIST, c.w - 8 - 16 * 2 - 4, by, 16, Icon::Playlist, 9, false, c.al);
    }
    if cfg.show_progress {
        progress(cv, fx, c, out, 8, 92, c.w - 16, 4, 100, false);
    }
}

fn volume_click(cv: &Canvas, c: &Ctx, out: &mut Vec<Act>, resp: Option<egui::Response>, x: i32, w: i32) {
    if let Some(r) = resp
        && (r.clicked() || r.dragged()) && c.np.can_volume
            && let Some(f) = cv.frac_x(&r, x as f32, w as f32) {
                out.push(Act::Volume(f as f64));
            }
}

// ── Moderne ──────────────────────────────────────────────────────────────────
fn modern(cv: &mut Canvas, fx: &mut Fx, c: &Ctx, out: &mut Vec<Act>) {
    let (cfg, pal, np) = (c.inp.cfg, c.inp.pal, c.np);
    let al = c.al;
    let mid = cv.acc(c.w as f32 / 2.0, c.h as f32 / 2.0);
    cv.panel(0.0, 0.0, c.w as f32, c.h as f32, 8.0, a3(pal.bg, al), a3(lerp(pal.border, mid, 0.45), al));
    // Dégradé d'accent : de 20 % d'opacité en haut à 0 en bas (hors coins arrondis)
    let (top, bottom) = (8, c.h - 8);
    if bottom > top {
        let (hh, ww) = (c.h as f32, c.w as f32);
        let nx = if cv.tint.is_solid() { 1 } else { 24 };
        cv.mesh(1.0, top as f32, ww - 1.0, bottom as f32, nx, 2, |x, y| {
            let t = ((y - top as f32) / (bottom - top) as f32).clamp(0.0, 1.0);
            a3(cv.acc(x, y.min(hh)), al * 0.20 * (1.0 - t))
        });
    }
    // Bandeau du haut : bouts arrondis + milieu en dégradé
    cv.rrect(1.0, 1.0, 5.0, 7.0, 2.5, a3(cv.acc(3.0, 4.0), al * 0.20));
    cv.rrect((c.w - 6) as f32, 1.0, 5.0, 7.0, 2.5, a3(cv.acc((c.w - 3) as f32, 4.0), al * 0.20));
    cv.mesh(6.0, 1.0, (c.w - 6) as f32, 8.0, if cv.tint.is_solid() { 1 } else { 24 }, 1, |x, y| a3(cv.acc(x, y), al * 0.20));
    let tal = c.tal();
    let pulse = if np.playing && c.anim { 0.5 + 0.5 * ((c.inp.now_ms as f64 / 450.0).sin() as f32) } else { 0.5 };
    let mut text_x = 10;
    if cfg.show_cover {
        for k in (1..=5).rev() {
            cv.rrect((10 - k) as f32, (10 - k) as f32, (56 + 2 * k) as f32, (56 + 2 * k) as f32, (5 + k) as f32, a3(cv.acc(38.0, 38.0), al * (0.03 + 0.05 * pulse)));
        }
        cv.rrect(9.0, 9.0, 58.0, 58.0, 5.0, a3(cv.acc(38.0, 38.0), al * 0.9));
        draw_cover(cv, c, 10, 10, 56);
        text_x = 76;
    }
    let mut pill = 0;
    if cfg.show_service {
        pill = service_pill(cv, c, 10, 11, 17, 19, 5, 8, 22);
    }
    let max_w = c.w - text_x - 10;
    let mut ty = 11;
    if cfg.show_title {
        // Titre agrandi ×1,15
        let tmax = (max_w - pill) as f32 / 1.15;
        let title = cv.fit(&np.title, tmax);
        cv.painter.text(
            cv.origin + Vec2::new(text_x as f32, 11.0 + TEXT_DY * 1.15) * cv.sc,
            egui::Align2::LEFT_TOP,
            &title,
            cv.font(1.15),
            a3(TEXT, tal),
        );
        ty = 26;
    }
    if cfg.show_artist {
        let t = cv.fit(&artist_of(np), max_w as f32);
        cv.text(text_x as f32, ty as f32, &t, a3(lerp(MUTED, cv.hi(text_x as f32, ty as f32), 0.35), tal));
        ty += 11;
    }
    if cfg.show_album && !np.album.trim().is_empty() {
        let t = cv.fit(&np.album, max_w as f32);
        cv.text(text_x as f32, ty as f32, &t, a3([0x77, 0x77, 0x8C], tal));
    }
    if cfg.show_buttons {
        let by = 50;
        let i = c.inp;
        button(cv, fx, i, out, PREV, text_x, by, 16, Icon::Prev, 9, false, al);
        let px = text_x + 20;
        if np.playing && c.anim {
            cv.rrect((px - 3) as f32, (by - 3) as f32, 24.0, 24.0, 12.0, a3(cv.acc((px + 9) as f32, (by + 9) as f32), al * 0.22 * pulse));
        }
        button(cv, fx, i, out, PLAY, px, by, 18, if np.playing { Icon::Pause } else { Icon::Play }, 10, true, al);
        button(cv, fx, i, out, NEXT, px + 22, by, 16, Icon::Next, 9, false, al);
        button(cv, fx, i, out, VOL, px + 46, by, 16, vol_icon(np), 9, false, al);
        button(cv, fx, i, out, MENU, c.w - 10 - 16, by, 16, Icon::List, 9, false, al);
        button(cv, fx, i, out, PLIST, c.w - 10 - 16 * 2 - 4, by, 16, Icon::Playlist, 9, false, al);
    }
    if cfg.show_progress {
        progress(cv, fx, c, out, 10, 80, c.w - 20, 4, 88, true);
    }
}

// ── Popup de volume (styles classique et moderne) ────────────────────────────
pub fn popup_origin(w: i32, h: i32, bottom: bool) -> (i32, i32) {
    (w - VOL_W as i32 - 8, if bottom { -(VOL_H as i32) - 4 } else { h + 4 })
}

fn volume_popup(cv: &mut Canvas, fx: &mut Fx, c: &Ctx, out: &mut Vec<Act>) {
    let (vw, vh) = (VOL_W as i32, VOL_H as i32);
    let (vx, vy) = popup_origin(c.w, c.h, c.inp.bottom);
    let pal = c.inp.pal;
    let region = cv.hit(VBAR + 100, vx as f32, vy as f32, vw as f32, vh as f32);
    let inside = region.as_ref().is_some_and(|r| r.hovered());
    if fx.vol_open && c.inp.now_ms.saturating_sub(fx.vol_opened_ms) > 4000 && !inside {
        fx.vol_open = false;
    }
    let va = fx.vol.update(if fx.vol_open { 1.0 } else { 0.0 }, 12.0, !c.anim);
    if va < 0.01 {
        return;
    }
    let al = c.al * va;
    cv.panel(vx as f32, vy as f32, vw as f32, vh as f32, 5.0, a3(pal.bg, al), a3(pal.border, al));
    let can = c.np.can_volume;
    cv.icon(Icon::Volume, vx + 11, vy + vh / 2, 9, a3(if can { MUTED } else { [0x55, 0x55, 0x6A] }, al));
    let frac = if can { c.np.volume as f32 } else { 0.0 };
    let over = can && inside;
    let hv = fx.hov[VBAR].update(if over { 1.0 } else { 0.0 }, 14.0, !c.anim);
    cv.bar(vx + 22, vy + vh / 2 - 2, vw - 36, 4, frac, pal.track, if can { Fill::Accent } else { Fill::Solid(MUTED) }, hv, al);
    let label = if can { format!("{}", (frac * 100.0).round() as i32) } else { "–".into() };
    cv.text((vx + vw - 12 - if can && frac >= 0.995 { 4 } else { 0 }) as f32, (vy + 5) as f32, &label, a3(MUTED, al));
    if let Some(r) = region
        && (r.clicked() || r.dragged()) && can && fx.vol_open
            && let Some(f) = cv.frac_x(&r, (vx + 22) as f32, (vw - 36) as f32) {
                out.push(Act::Volume(f as f64));
                fx.vol_opened_ms = c.inp.now_ms;
            }
}

#[cfg(test)]
mod tint_tests {
    use super::*;
    use crate::config::ColorPreset;

    fn cfg(mode: ColorMode, dir: GradientDir, anim: bool) -> OverlayConfig {
        OverlayConfig { color_mode: mode, color: ColorPreset::Red, color2: ColorPreset::Blue, gradient_dir: dir, animations: anim, ..OverlayConfig::default() }
    }

    #[test]
    fn cover_mode_uses_the_cover_accent_else_the_fallback_colour() {
        let mut c = cfg(ColorMode::Cover, GradientDir::Vertical, true);
        assert_eq!(Tint::of(&c, 0).at(0.5, 0.5), ColorPreset::Red.accent(c.custom_hue), "sans pochette : couleur de secours");
        c.cover_accent = Some([10, 200, 30]);
        let t = Tint::of(&c, 0);
        assert_eq!(t.at(0.0, 0.0), [10, 200, 30]);
        assert_eq!(t.at(1.0, 1.0), [10, 200, 30], "uni, pas de dégradé");
        assert!(t.is_solid());
    }

    #[test]
    fn cover_accent_is_never_saved() {
        let mut c = OverlayConfig { color_mode: ColorMode::Cover, ..OverlayConfig::default() };
        c.cover_accent = Some([1, 2, 3]);
        let json = serde_json::to_string(&c).unwrap();
        assert!(json.contains("\"cover\"") && !json.contains("cover_accent"), "{json}");
        let back: OverlayConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.color_mode, ColorMode::Cover);
        assert_eq!(back.cover_accent, None);
    }

    #[test]
    fn solid_is_the_chosen_color_everywhere() {
        let t = Tint::of(&cfg(ColorMode::Solid, GradientDir::Vertical, true), 1234);
        assert!(t.is_solid());
        assert_eq!(t.at(0.0, 0.0), t.at(1.0, 1.0));
        assert_eq!(t.at(0.3, 0.9), ColorPreset::Red.accent(0.75));
    }

    #[test]
    fn gradient_goes_from_color_1_to_color_2_in_the_chosen_direction() {
        let (r, b) = (ColorPreset::Red.accent(0.75), ColorPreset::Blue.accent(0.75));
        let v = Tint::of(&cfg(ColorMode::Gradient, GradientDir::Vertical, true), 0);
        assert_eq!((v.at(0.5, 0.0), v.at(0.5, 1.0)), (r, b), "haut = couleur 1, bas = couleur 2");
        assert_eq!(v.at(0.0, 0.5), v.at(1.0, 0.5), "vertical : ne dépend pas de x");
        let h = Tint::of(&cfg(ColorMode::Gradient, GradientDir::Horizontal, true), 0);
        assert_eq!((h.at(0.0, 0.5), h.at(1.0, 0.5)), (r, b), "gauche = couleur 1, droite = couleur 2");
        assert_eq!(h.at(0.5, 0.0), h.at(0.5, 1.0));
        assert_ne!(h.at(0.5, 0.0), r);
    }

    #[test]
    fn rainbow_rotates_with_time_and_stands_still_without_animations() {
        let moving = |ms| Tint::of(&cfg(ColorMode::Rainbow, GradientDir::Vertical, true), ms);
        assert_ne!(moving(0).at(0.2, 0.5), moving(2000).at(0.2, 0.5));
        assert_eq!(moving(0).at(0.2, 0.5), moving(8000).at(0.2, 0.5), "un tour complet = 8 s");
        assert_ne!(moving(0).at(0.0, 0.5), moving(0).at(0.5, 0.5), "les couleurs varient le long du panneau");
        let still = |ms| Tint::of(&cfg(ColorMode::Rainbow, GradientDir::Vertical, false), ms);
        assert_eq!(still(0).at(0.2, 0.5), still(5000).at(0.2, 0.5));
    }

    #[test]
    fn old_settings_files_keep_the_solid_color() {
        let c: OverlayConfig = serde_json::from_str(r#"{"color":"green","custom_hue":0.3}"#).unwrap();
        assert_eq!(c.color_mode, ColorMode::Solid);
        assert_eq!(c.color, ColorPreset::Green);
    }
}
