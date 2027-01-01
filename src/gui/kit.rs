//! Briques du style « Studio » : icônes Lucide (police `assets/fonts/lucide.ttf`), gras Manrope et composants communs.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Response, RichText, Sense, Stroke, Ui, Vec2};

/// Icônes Lucide utilisées (points de code de la police).
pub mod lc {
    pub const HOUSE: char = '\u{e0f5}';
    pub const USERS: char = '\u{e1a4}';
    pub const BOT: char = '\u{e116}';
    pub const BLOCKS: char = '\u{e4fa}';
    pub const HISTORY: char = '\u{e1f5}';
    pub const SETTINGS: char = '\u{e154}';
    pub const POWER: char = '\u{e140}';
    pub const BOOK: char = '\u{e05f}';
    pub const LOG: char = '\u{e45f}';
    pub const SHUFFLE: char = '\u{e15e}';
    pub const SKIP_BACK: char = '\u{e15f}';
    pub const SKIP_FORWARD: char = '\u{e160}';
    pub const PLAY: char = '\u{e13c}';
    pub const PAUSE: char = '\u{e12e}';
    pub const REPEAT: char = '\u{e146}';
    pub const REPEAT_ONE: char = '\u{e1fd}';
    pub const VOLUME: char = '\u{e1ab}';
    pub const PLAYLIST: char = '\u{e2e0}';
    pub const OVERLAY: char = '\u{e3af}';
    pub const TASKBAR: char = '\u{e42c}';
    pub const CUBE: char = '\u{e061}';
    pub const MUSIC: char = '\u{e122}';
    pub const MINUS: char = '\u{e11c}';
    pub const PLUS: char = '\u{e13d}';
    pub const EXPAND: char = '\u{e113}';
    pub const GLOBE: char = '\u{e0e8}';
    pub const PLUG: char = '\u{e37f}';
    pub const KEYBOARD: char = '\u{e284}';
    pub const PALETTE: char = '\u{e1dd}';
    pub const DOWNLOAD: char = '\u{e0b2}';
    pub const INFO: char = '\u{e0f9}';
    pub const MONITOR: char = '\u{e11d}';
    pub const CAST: char = '\u{e066}';
    pub const SERVER: char = '\u{e142}';
    pub const LOGIN: char = '\u{e10d}';
    pub const PHONE: char = '\u{e163}';
    pub const WAVES: char = '\u{e55a}';
    pub const FLYOUT: char = '\u{e42f}';
    pub const NEXT_UP: char = '\u{e2df}';
    pub const CHEVRON_LEFT: char = '\u{e06e}';
    pub const CHEVRON_RIGHT: char = '\u{e06f}';
}

const BOLD: &str = "bold";
const ICONS: &str = "icons";

/// Ajoute Manrope (texte), Manrope ExtraBold (titres) et les icônes aux polices ; les polices d'egui restent en secours.
pub fn add_fonts(defs: &mut egui::FontDefinitions) {
    use egui::FontData;
    use std::sync::Arc;
    defs.font_data.insert("manrope".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/fonts/Manrope-Medium.ttf"))));
    defs.font_data.insert("manrope-bold".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/fonts/Manrope-ExtraBold.ttf"))));
    defs.font_data.insert(ICONS.into(), Arc::new(FontData::from_static(include_bytes!("../../assets/fonts/lucide.ttf"))));
    let prop = defs.families.entry(FontFamily::Proportional).or_default();
    prop.insert(0, "manrope".into());
    let mut bold = prop.clone();
    bold[0] = "manrope-bold".into();
    defs.families.insert(FontFamily::Name(BOLD.into()), bold);
    defs.families.insert(FontFamily::Name(ICONS.into()), vec![ICONS.into()]);
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub fn heading(text: &str, size: f32) -> RichText {
    RichText::new(text).font(bold(size)).color(Color32::WHITE)
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

pub fn glyph(c: char, size: f32) -> RichText {
    RichText::new(c.to_string()).font(icon_font(size))
}

/// Icône dessinée au centre d'un point.
pub fn paint_icon(p: &egui::Painter, at: egui::Pos2, c: char, size: f32, color: Color32) {
    p.text(at, egui::Align2::CENTER_CENTER, c, icon_font(size), color);
}

/// Bouton rond ou carré arrondi ne contenant qu'une icône ; `tip` sert d'infobulle et de nom pour les lecteurs d'écran.
pub fn icon_button(ui: &mut Ui, c: char, size: f32, side: f32, color: Color32, fill: Option<Color32>, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    let base = fill.unwrap_or(Color32::TRANSPARENT);
    let bg = base.lerp_to_gamma(if fill.is_some() { Color32::WHITE } else { Color32::from_white_alpha(22) }, if fill.is_some() { hover * 0.12 } else { hover });
    ui.painter().rect_filled(rect, CornerRadius::same((side * 0.28) as u8), bg);
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, CornerRadius::same((side * 0.28) as u8), Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Inside);
    }
    paint_icon(ui.painter(), rect.center(), c, size, color);
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Titre d'une carte ou d'une partie : icône à la couleur d'accent et texte en gras.
pub fn section(ui: &mut Ui, c: char, text: &str) {
    let accent = super::accent();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(glyph(c, 17.0).color(accent));
        ui.label(heading(text, 16.0));
    });
}
