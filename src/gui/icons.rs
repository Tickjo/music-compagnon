//! Icônes de l'interface : jeux open source Papicons (Association Papillon, licence MIT, `assets/icons/LICENSE-Papicons.txt`) et
//! Lucide (licence ISC, `assets/icons/LICENSE-Lucide.txt`) pour les commandes de lecture ; les logos Discord, Deezer, Spotify, YouTube et Twitch viennent de Simple Icons (CC0, `assets/icons/LICENSE-SimpleIcons.txt`).
//! Les PNG blancs sont intégrés au programme, chargés une seule fois en texture, et teintés à l'affichage.

use eframe::egui::{self, Color32, Image, Response, RichText, TextureHandle, Ui, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Check,
    Warn,
    Play,
    Pause,
    SkipBack,
    SkipForward,
    Stop,
    Shuffle,
    Repeat,
    RepeatOne,
    Left,
    Right,
    Star,
    Globe,
    Music,
    Discord,
    Deezer,
    Spotify,
    Youtube,
    Twitch,
}

impl Icon {
    fn bytes(self) -> &'static [u8] {
        match self {
            Icon::Check => include_bytes!("../../assets/icons/check.png"),
            Icon::Warn => include_bytes!("../../assets/icons/alert-triangle.png"),
            Icon::Play => include_bytes!("../../assets/icons/lucide-play.png"),
            Icon::Pause => include_bytes!("../../assets/icons/lucide-pause.png"),
            Icon::SkipBack => include_bytes!("../../assets/icons/lucide-skip-back.png"),
            Icon::SkipForward => include_bytes!("../../assets/icons/lucide-skip-forward.png"),
            Icon::Stop => include_bytes!("../../assets/icons/lucide-square.png"),
            Icon::Shuffle => include_bytes!("../../assets/icons/lucide-shuffle.png"),
            Icon::Repeat => include_bytes!("../../assets/icons/lucide-repeat.png"),
            Icon::RepeatOne => include_bytes!("../../assets/icons/lucide-repeat-1.png"),
            Icon::Left => include_bytes!("../../assets/icons/arrow-left.png"),
            Icon::Right => include_bytes!("../../assets/icons/arrow-right.png"),
            Icon::Star => include_bytes!("../../assets/icons/star.png"),
            Icon::Globe => include_bytes!("../../assets/icons/globe.png"),
            Icon::Music => include_bytes!("../../assets/icons/playlist.png"),
            Icon::Discord => include_bytes!("../../assets/icons/discord.png"),
            Icon::Deezer => include_bytes!("../../assets/icons/brand-deezer.png"),
            Icon::Spotify => include_bytes!("../../assets/icons/brand-spotify.png"),
            Icon::Youtube => include_bytes!("../../assets/icons/brand-youtube.png"),
            Icon::Twitch => include_bytes!("../../assets/icons/brand-twitch.png"),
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

/// Bouton « icône seule » (commandes de lecture) ; le texte n'apparaît qu'en infobulle et pour les lecteurs d'écran.
pub fn tool(ui: &mut Ui, icon: Icon, tip: &str) -> Response {
    let color = ui.visuals().text_color();
    let r = ui.add(egui::Button::image(image(ui.ctx(), icon, 16.0, color)).min_size(Vec2::new(34.0, 26.0)));
    r.on_hover_text(tip)
}

/// Comme `tool`, mais bouton à bascule (aléatoire, répétition) : mis en évidence quand `on`.
pub fn toggle(ui: &mut Ui, icon: Icon, on: bool, tip: &str) -> Response {
    let color = if on { Color32::WHITE } else { ui.visuals().text_color() };
    let r = ui.add(egui::Button::image(image(ui.ctx(), icon, 16.0, color)).min_size(Vec2::new(34.0, 26.0)).selected(on));
    r.on_hover_text(tip)
}
