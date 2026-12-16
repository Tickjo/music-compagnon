//! Icônes de l'interface : jeu open source Papicons (Association Papillon, licence MIT, voir `assets/icons/LICENSE-Papicons.txt`).
//! Les PNG blancs sont intégrés au programme, chargés une seule fois en texture, et teintés à l'affichage.

use eframe::egui::{self, Color32, Image, Response, RichText, TextureHandle, Ui, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Check,
    Warn,
    Play,
    Pause,
    Left,
    Right,
    Star,
    Globe,
    Music,
}

impl Icon {
    fn bytes(self) -> &'static [u8] {
        match self {
            Icon::Check => include_bytes!("../../assets/icons/check.png"),
            Icon::Warn => include_bytes!("../../assets/icons/alert-triangle.png"),
            Icon::Play => include_bytes!("../../assets/icons/play.png"),
            Icon::Pause => include_bytes!("../../assets/icons/pause.png"),
            Icon::Left => include_bytes!("../../assets/icons/arrow-left.png"),
            Icon::Right => include_bytes!("../../assets/icons/arrow-right.png"),
            Icon::Star => include_bytes!("../../assets/icons/star.png"),
            Icon::Globe => include_bytes!("../../assets/icons/globe.png"),
            Icon::Music => include_bytes!("../../assets/icons/playlist.png"),
        }
    }
}

/// Texture de l'icône (décodée une fois, gardée dans la mémoire du contexte).
pub fn texture(ctx: &egui::Context, icon: Icon) -> TextureHandle {
    let id = egui::Id::NULL.with(("mc-icon", icon));
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t;
    }
    let img = image::load_from_memory(icon.bytes()).expect("icône intégrée valide").to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let tex = ctx.load_texture(format!("icon-{icon:?}"), egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

/// L'icône seule, à la taille et à la couleur voulues.
pub fn image(ctx: &egui::Context, icon: Icon, size: f32, color: Color32) -> Image<'static> {
    Image::new(&texture(ctx, icon)).fit_to_exact_size(Vec2::splat(size)).tint(color)
}

/// L'icône dans la ligne courante (à la hauteur du texte).
pub fn show(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    ui.add(image(ui.ctx(), icon, size, color))
}

/// Icône suivie d'un texte, sur une même ligne.
pub fn label(ui: &mut Ui, icon: Icon, text: RichText, color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        show(ui, icon, 15.0, color);
        ui.label(text.color(color));
    });
}

/// Bouton « icône + texte » (l'icône à gauche, ou à droite quand `trailing`).
pub fn button(ui: &mut Ui, icon: Icon, text: &str, trailing: bool) -> Response {
    let color = ui.visuals().text_color();
    let img = image(ui.ctx(), icon, 14.0, color);
    ui.add(if trailing { egui::Button::new((text, img)) } else { egui::Button::image_and_text(img, text) })
}
