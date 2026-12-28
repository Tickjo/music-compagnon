//! Palette dérivée d'UNE couleur d'accent, avec exactement les formules du mod Minecraft (`Theme.java`) :
//! l'application et l'overlay changent ensemble de couleur et restent cohérents.

use crate::config::ColorPreset;
use eframe::egui::Color32;
use std::sync::RwLock;

/// Mélange canal par canal, arrondi comme `Ui.lerp` (Java).
pub fn lerp(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let ch = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    [ch(0), ch(1), ch(2)]
}

pub fn c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Luminance perçue 0..1.
pub fn luminance(c: [u8; 3]) -> f32 {
    0.299 * c[0] as f32 / 255.0 + 0.587 * c[1] as f32 / 255.0 + 0.114 * c[2] as f32 / 255.0
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub accent: [u8; 3],
    pub accent_hi: [u8; 3],
    pub bg: [u8; 3],
    pub panel: [u8; 3],
    pub panel_hi: [u8; 3],
    pub border: [u8; 3],
    pub track: [u8; 3],
    pub on_accent: [u8; 3],
}

pub const TEXT: [u8; 3] = [0xF2, 0xF2, 0xF7];
pub const MUTED: [u8; 3] = [0x9A, 0x9A, 0xAE];
pub const OK: [u8; 3] = [0x5B, 0xD6, 0x8A];
pub const ALBUM: [u8; 3] = [0x6F, 0x6F, 0x85];

impl Palette {
    pub fn derive(accent: [u8; 3]) -> Self {
        Self {
            accent,
            accent_hi: lerp(accent, [255, 255, 255], 0.28),
            bg: lerp([0x12, 0x12, 0x18], accent, 0.07),
            panel: lerp([0x1A, 0x1A, 0x22], accent, 0.07),
            panel_hi: lerp([0x26, 0x26, 0x32], accent, 0.11),
            border: lerp([0x2E, 0x2E, 0x3A], accent, 0.22),
            track: lerp([0x2C, 0x2C, 0x38], accent, 0.12),
            on_accent: if luminance(accent) > 0.58 { [0x11, 0x11, 0x16] } else { [255, 255, 255] },
        }
    }

    /// Palette « thème Windows » : gris neutres des fenêtres Windows 11 sombres, sans teinte de couleur.
    pub fn windows() -> Self {
        let accent = [0x8C, 0x8C, 0x94];
        Self {
            accent,
            accent_hi: lerp(accent, [255, 255, 255], 0.28),
            bg: [32, 32, 32],
            panel: [43, 43, 43],
            panel_hi: [58, 58, 58],
            border: [70, 70, 70],
            track: [74, 74, 74],
            on_accent: if luminance(accent) > 0.58 { [0x11, 0x11, 0x16] } else { [255, 255, 255] },
        }
    }

    /// Palette de la fenêtre (style « Studio ») : fonds presque neutres, l'accent ne colore que ce qui est actif.
    /// L'overlay et le mod Minecraft gardent `derive`.
    pub fn studio(accent: [u8; 3]) -> Self {
        Self {
            bg: lerp([0x11, 0x13, 0x1B], accent, 0.02),
            panel: lerp([0x0C, 0x0E, 0x15], accent, 0.02),
            panel_hi: lerp([0x17, 0x1A, 0x24], accent, 0.03),
            border: lerp([0x2B, 0x30, 0x40], accent, 0.08),
            track: lerp([0x24, 0x28, 0x36], accent, 0.08),
            ..Self::derive(accent)
        }
    }

    pub fn for_preset(preset: ColorPreset, hue: f32) -> Self {
        Self::derive(preset.accent(hue))
    }
}

impl Default for Palette {
    fn default() -> Self {
        Self::for_preset(ColorPreset::Violet, 0.75)
    }
}

/// Fond en dégradé de la fenêtre (couleur du haut/gauche, couleur du bas/droite).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    pub a: [u8; 3],
    pub b: [u8; 3],
    pub vertical: bool,
}

/// Palette et fond de la fenêtre pour les réglages donnés. `cover` : accent de la pochette en cours (mode « pochette »).
pub fn resolve(st: &crate::config::Settings, cover: Option<[u8; 3]>) -> (Palette, Option<Gradient>) {
    use crate::config::{ColorMode, GradientDir};
    let c1 = st.theme_color.accent(st.theme_hue);
    match st.theme_mode {
        ColorMode::Cover => (Palette::studio(cover.unwrap_or(c1)), None),
        ColorMode::Gradient => {
            let c2 = st.theme_color2.accent(st.theme_hue2);
            let base = [0x12, 0x12, 0x18];
            let g = Gradient { a: lerp(base, c1, 0.30), b: lerp(base, c2, 0.30), vertical: st.theme_gradient_dir == GradientDir::Vertical };
            (Palette::studio(lerp(c1, c2, 0.5)), Some(g))
        }
        _ => (Palette::studio(c1), None),
    }
}

static BLUR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Fond de pochette floue actif ? (les panneaux sont alors transparents.)
pub fn blur() -> bool {
    BLUR.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_blur(on: bool) {
    BLUR.store(on, std::sync::atomic::Ordering::Relaxed);
}

static GRADIENT: RwLock<Option<Gradient>> = RwLock::new(None);

/// Dégradé de fond actuel (None = fond uni de la palette).
pub fn gradient() -> Option<Gradient> {
    GRADIENT.read().ok().and_then(|g| *g)
}

pub fn set_gradient(g: Option<Gradient>) {
    if let Ok(mut w) = GRADIENT.write() {
        *w = g;
    }
}

static CURRENT: RwLock<Option<Palette>> = RwLock::new(None);

/// Palette actuelle de l'application (violet tant qu'aucun thème n'a été appliqué).
pub fn get() -> Palette {
    CURRENT.read().ok().and_then(|g| *g).unwrap_or_default()
}

pub fn set(p: Palette) {
    if let Ok(mut g) = CURRENT.write() {
        *g = Some(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn violet_palette_follows_the_java_formulas() {
        let p = Palette::for_preset(ColorPreset::Violet, 0.0);
        assert_eq!(p.accent, [0xA2, 0x38, 0xFF]);
        // ACCENT_HI = lerp(accent, blanc, 0,28)
        assert_eq!(p.accent_hi, [0xA2 + ((255 - 0xA2) as f32 * 0.28).round() as u8, 0x38 + ((255 - 0x38) as f32 * 0.28).round() as u8, 0xFF]);
        // BG = lerp(0x121218, accent, 0,07) : 18 + (162-18)*0,07 = 28,08 → 28
        assert_eq!(p.bg, [28, 21, 40]);
        assert_eq!(p.on_accent, [255, 255, 255], "accent sombre : icône blanche");
    }

    #[test]
    fn app_theme_modes_resolve_to_palette_and_background() {
        use crate::config::{ColorMode, ColorPreset, Settings};
        let mut st = Settings::default();
        assert_eq!(resolve(&st, Some([1, 2, 3])).1, None, "unie : pas de dégradé");
        st.theme_mode = ColorMode::Cover;
        assert_eq!(resolve(&st, Some([200, 40, 40])).0.accent, [200, 40, 40]);
        assert_eq!(resolve(&st, None).0.accent, ColorPreset::Blue.accent(0.75), "sans pochette : couleur de secours");
        st.theme_mode = ColorMode::Gradient;
        let (p, g) = resolve(&st, None);
        let g = g.expect("dégradé");
        assert!(g.vertical && g.a != g.b && luminance(g.a) < 0.3 && luminance(g.b) < 0.3, "fond toujours sombre");
        assert_eq!(p.accent, lerp(ColorPreset::Blue.accent(0.75), ColorPreset::Pink.accent(0.9), 0.5));
    }

    #[test]
    fn light_accents_get_dark_icons() {
        assert_eq!(Palette::for_preset(ColorPreset::Yellow, 0.0).on_accent, [0x11, 0x11, 0x16]);
        assert_eq!(Palette::for_preset(ColorPreset::White, 0.0).on_accent, [0x11, 0x11, 0x16]);
        assert_eq!(Palette::for_preset(ColorPreset::Blue, 0.0).on_accent, [255, 255, 255]);
    }

    #[test]
    fn every_preset_gives_a_distinct_readable_palette() {
        let mut seen = vec![];
        for p in ColorPreset::ALL.iter().filter(|p| **p != ColorPreset::Custom) {
            let pal = Palette::for_preset(*p, 0.0);
            assert!(!seen.contains(&pal.accent));
            seen.push(pal.accent);
            assert!(luminance(pal.bg) < 0.2, "fond toujours sombre");
        }
    }
}
