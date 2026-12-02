//! Géométrie de l'overlay, sans aucune dépendance à egui ni à une fenêtre (testable seule).
//! Port de `Overlay.size`, `Placement.java` et de la réduction d'échelle de `Overlay.render`.

use crate::config::{OverlayConfig, OverlayPosition, OverlayStyle};

pub const MARGIN: f32 = 6.0;
/// Décalage des presets « bas centre » (dans le mod : laisse la barre d'objets visible).
pub const HOTBAR_OFFSET: f32 = 46.0;
pub const SNAP: f32 = 5.0;
pub const VOL_W: f32 = 124.0;
pub const VOL_H: f32 = 18.0;
/// Course de l'animation d'apparition (en unités avant échelle).
pub const SLIDE: f32 = 16.0;

/// {largeur, hauteur} du panneau en unités (avant échelle). `text_w` mesure un texte en unités.
/// Hauteur de la bande de paroles ajoutée sous les styles classique, étendu et moderne.
pub const LYRICS_H: f32 = 16.0;

pub fn panel_size(c: &OverlayConfig, has_track: bool, lyrics: bool, minimal_line_w: f32) -> (f32, f32) {
    use OverlayStyle::*;
    if !has_track {
        return if matches!(c.style, Compact | Minimal) { (150.0, 26.0) } else { (232.0, 40.0) };
    }
    let extra = if lyrics && c.show_lyrics && matches!(c.style, Classic | Extended | Modern) { LYRICS_H } else { 0.0 };
    let (w, h) = match c.style {
        Compact => (150.0, 30.0),
        Minimal => ((minimal_line_w + 34.0).round().clamp(90.0, 230.0), 18.0),
        Extended => (280.0, 112.0),
        Modern => (250.0, if c.show_progress { 100.0 } else { 78.0 }),
        Classic => (232.0, if c.show_progress { 84.0 } else { 64.0 }),
    };
    (w, h + extra)
}

/// Échelle réellement appliquée : réduite si le panneau ne tient pas dans l'écran (minimum 0,3).
pub fn effective_scale(scale: f32, w: f32, h: f32, screen: (f32, f32)) -> f32 {
    scale.min(screen.0 / w).min(screen.1 / h).max(0.3)
}

/// Coin haut-gauche du panneau (points), dans l'écran. `pw`, `ph` : taille réelle (déjà mise à l'échelle).
pub fn resolve(c: &OverlayConfig, sw: f32, sh: f32, pw: f32, ph: f32) -> (f32, f32) {
    let free_x = (sw - pw).max(0.0);
    let free_y = (sh - ph).max(0.0);
    let (x, y) = match c.position {
        OverlayPosition::Custom => (c.pos_x * free_x, c.pos_y * free_y),
        OverlayPosition::TopLeft => (MARGIN, MARGIN),
        OverlayPosition::TopCenter => ((sw - pw) / 2.0, MARGIN),
        OverlayPosition::BottomLeft => (MARGIN, sh - ph - MARGIN),
        OverlayPosition::BottomCenter => ((sw - pw) / 2.0, sh - ph - MARGIN - HOTBAR_OFFSET),
        OverlayPosition::BottomRight => (sw - pw - MARGIN, sh - ph - MARGIN),
        OverlayPosition::TopRight => (sw - pw - MARGIN, MARGIN),
    };
    (x.clamp(0.0, free_x), y.clamp(0.0, free_y))
}

/// Enregistre une position en points comme position libre (fractions de l'espace libre).
pub fn set_from_pixels(c: &mut OverlayConfig, x: f32, y: f32, sw: f32, sh: f32, pw: f32, ph: f32) {
    let free_x = (sw - pw).max(0.0);
    let free_y = (sh - ph).max(0.0);
    c.position = OverlayPosition::Custom;
    c.pos_x = if free_x <= 0.0 { 0.0 } else { (x / free_x).clamp(0.0, 1.0) };
    c.pos_y = if free_y <= 0.0 { 0.0 } else { (y / free_y).clamp(0.0, 1.0) };
}

/// Aimantation douce aux marges et au centre de l'écran.
pub fn snap(x: f32, y: f32, sw: f32, sh: f32, pw: f32, ph: f32) -> (f32, f32) {
    (snap1(x, sw, pw), snap1(y, sh, ph))
}

fn snap1(v: f32, screen: f32, size: f32) -> f32 {
    if size >= screen {
        return v;
    }
    for t in [MARGIN, (screen - size) / 2.0, screen - size - MARGIN] {
        if (v - t).abs() <= SNAP {
            return t;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(p: OverlayPosition) -> OverlayConfig {
        OverlayConfig { position: p, ..OverlayConfig::default() }
    }

    #[test]
    fn panel_sizes_match_the_mod() {
        let mut c = OverlayConfig::default();
        assert_eq!(panel_size(&c, true, false, 0.0), (232.0, 84.0));
        c.show_progress = false;
        assert_eq!(panel_size(&c, true, false, 0.0), (232.0, 64.0));
        c.style = OverlayStyle::Modern;
        assert_eq!(panel_size(&c, true, false, 0.0), (250.0, 78.0));
        c.show_progress = true;
        assert_eq!(panel_size(&c, true, false, 0.0), (250.0, 100.0));
        c.style = OverlayStyle::Extended;
        assert_eq!(panel_size(&c, true, false, 0.0), (280.0, 112.0));
        c.style = OverlayStyle::Compact;
        assert_eq!(panel_size(&c, true, false, 0.0), (150.0, 30.0));
        assert_eq!(panel_size(&c, false, false, 0.0), (150.0, 26.0));
        c.style = OverlayStyle::Minimal;
        assert_eq!(panel_size(&c, true, false, 10.0), (90.0, 18.0), "largeur minimale 90");
        assert_eq!(panel_size(&c, true, false, 100.0), (134.0, 18.0));
        assert_eq!(panel_size(&c, true, false, 1000.0), (230.0, 18.0), "largeur maximale 230");
        assert_eq!(panel_size(&c, false, false, 0.0), (150.0, 26.0));
        c.style = OverlayStyle::Classic;
        assert_eq!(panel_size(&c, false, false, 0.0), (232.0, 40.0));
        // paroles : +16 sous classique / étendu / moderne seulement, et seulement si l'option est active
        assert_eq!(panel_size(&c, true, true, 0.0), (232.0, 100.0));
        c.style = OverlayStyle::Extended;
        assert_eq!(panel_size(&c, true, true, 0.0), (280.0, 128.0));
        c.style = OverlayStyle::Compact;
        assert_eq!(panel_size(&c, true, true, 0.0), (150.0, 30.0));
        c.style = OverlayStyle::Modern;
        c.show_lyrics = false;
        assert_eq!(panel_size(&c, true, true, 0.0), (250.0, 100.0));
        assert_eq!(panel_size(&c, false, true, 0.0), (232.0, 40.0), "sans morceau : pas de paroles");
    }

    #[test]
    fn scale_shrinks_to_fit_the_screen_but_never_below_03() {
        assert_eq!(effective_scale(1.0, 232.0, 84.0, (1920.0, 1080.0)), 1.0);
        assert_eq!(effective_scale(2.0, 232.0, 84.0, (300.0, 1080.0)), 300.0 / 232.0);
        assert_eq!(effective_scale(2.0, 232.0, 84.0, (10.0, 10.0)), 0.3);
    }

    #[test]
    fn presets_are_placed_like_in_the_mod() {
        let (sw, sh, pw, ph) = (1920.0, 1080.0, 232.0, 84.0);
        assert_eq!(resolve(&cfg(OverlayPosition::TopRight), sw, sh, pw, ph), (1682.0, 6.0));
        assert_eq!(resolve(&cfg(OverlayPosition::TopLeft), sw, sh, pw, ph), (6.0, 6.0));
        assert_eq!(resolve(&cfg(OverlayPosition::TopCenter), sw, sh, pw, ph), (844.0, 6.0));
        assert_eq!(resolve(&cfg(OverlayPosition::BottomLeft), sw, sh, pw, ph), (6.0, 990.0));
        assert_eq!(resolve(&cfg(OverlayPosition::BottomRight), sw, sh, pw, ph), (1682.0, 990.0));
        assert_eq!(resolve(&cfg(OverlayPosition::BottomCenter), sw, sh, pw, ph), (844.0, 944.0), "décalage de 46");
    }

    #[test]
    fn custom_position_is_a_fraction_of_the_free_space_and_survives_resolution_changes() {
        let mut c = cfg(OverlayPosition::TopRight);
        c.position = OverlayPosition::Custom;
        c.pos_x = 0.5;
        c.pos_y = 1.0;
        assert_eq!(resolve(&c, 1000.0, 500.0, 200.0, 100.0), (400.0, 400.0));
        assert_eq!(resolve(&c, 2000.0, 1000.0, 200.0, 100.0), (900.0, 900.0), "même place relative");
        // panneau plus grand que l'écran : collé en haut à gauche, jamais négatif
        assert_eq!(resolve(&c, 100.0, 50.0, 200.0, 100.0), (0.0, 0.0));
        let mut d = OverlayConfig::default();
        set_from_pixels(&mut d, 400.0, 400.0, 1000.0, 500.0, 200.0, 100.0);
        assert_eq!((d.position, d.pos_x, d.pos_y), (OverlayPosition::Custom, 0.5, 1.0));
        set_from_pixels(&mut d, -50.0, 9000.0, 1000.0, 500.0, 200.0, 100.0);
        assert_eq!((d.pos_x, d.pos_y), (0.0, 1.0), "toujours dans l'écran");
    }

    #[test]
    fn snap_sticks_to_margins_and_center_only_when_close() {
        let (sw, sh, pw, ph) = (1000.0, 500.0, 200.0, 100.0);
        assert_eq!(snap(9.0, 2.0, sw, sh, pw, ph), (6.0, 6.0));
        assert_eq!(snap(401.0, 197.0, sw, sh, pw, ph), (400.0, 200.0));
        assert_eq!(snap(795.0, 395.0, sw, sh, pw, ph), (794.0, 394.0));
        assert_eq!(snap(120.0, 120.0, sw, sh, pw, ph), (120.0, 120.0), "loin des repères : libre");
        assert_eq!(snap(3.0, 3.0, 100.0, 100.0, 200.0, 200.0), (3.0, 3.0), "panneau plus grand que l'écran");
    }
}
