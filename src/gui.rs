//! Interface graphique (egui / eframe). Aucune logique métier ici : elle lit l'état du `Hub` et appelle le `Manager`.

use crate::config::{Choice, Platform};
use crate::logbuf::LogBuf;
use crate::manager::{Feature, Manager, StreamStatus};
use crate::media::MediaStatus;
use crate::state::View;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use std::sync::Arc;
use std::time::Duration;

mod covers;
mod icons;
mod kit;
mod party_ui;
mod global_ui;
mod home;
mod local_ui;
mod fonts;
pub(crate) mod overlay;
mod playlists;
mod taskbar;
mod vizdraw;
mod theme;
mod bigtext;
mod extras;
mod tray;
mod update_ui;
mod tuto;
mod wizard;

/// Couleurs du thème (dérivées de la couleur d'accent choisie, comme dans le mod Minecraft).
fn accent() -> Color32 {
    theme::c32(theme::get().accent)
}
/// Avec un fond en dégradé, les panneaux n'ont pas de fond plein : le dégradé (peint derrière) se voit au travers.
fn bg() -> Color32 {
    if theme::gradient().is_some() || theme::blur() { Color32::TRANSPARENT } else { theme::c32(theme::get().bg) }
}
fn sidebar() -> Color32 {
    let p = theme::c32(theme::get().panel);
    if theme::gradient().is_some() || theme::blur() { Color32::from_rgba_unmultiplied(p.r(), p.g(), p.b(), 150) } else { p }
}

/// Peint le dégradé de fond sur toute la fenêtre (derrière les panneaux).
fn paint_gradient(painter: &egui::Painter, rect: egui::Rect, g: theme::Gradient) {
    let (a, b) = (theme::c32(g.a), theme::c32(g.b));
    let (tl, tr, bl, br) = if g.vertical { (a, a, b, b) } else { (a, b, a, b) };
    let mut m = egui::Mesh::default();
    let v = |pos: egui::Pos2, color: Color32| egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color };
    m.vertices.extend([v(rect.left_top(), tl), v(rect.right_top(), tr), v(rect.right_bottom(), br), v(rect.left_bottom(), bl)]);
    m.indices.extend([0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(m));
}
fn card_bg() -> Color32 {
    theme::c32(theme::get().panel_hi)
}
const TEXT_DIM: Color32 = Color32::from_rgb(150, 150, 170);
const GREEN: Color32 = Color32::from_rgb(72, 199, 116);
const ORANGE: Color32 = Color32::from_rgb(245, 166, 35);
const RED: Color32 = Color32::from_rgb(235, 87, 87);
const GREY: Color32 = Color32::from_rgb(110, 110, 130);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Dashboard,
    Features,
    History,
    Settings,
    /// Journal de toutes les versions (ouvert depuis Paramètres → Mises à jour, absent de la barre latérale).
    Versions,
    /// « Écouter avec des amis » (ouvert depuis le tableau de bord ou la barre latérale).
    Party,
    /// Bot Discord (fichiers audio locaux).
    Voice,
    Tuto,
    Log,
}

/// Où en est l'ajout de la page dans PhoneBox.
#[derive(Clone, Default, PartialEq)]
enum PhoneboxState {
    #[default]
    Idle,
    Working,
    Done(crate::phonebox::Outcome),
}

/// Formulaire d'envoi d'un retour à l'auteur (voir `feedback`).
struct FeedbackForm {
    kind: crate::feedback::Kind,
    text: String,
    contact: String,
    with_log: bool,
    sending: bool,
    result: Arc<std::sync::Mutex<Option<Result<(), String>>>>,
}

pub struct GuiApp {
    mgr: Arc<Manager>,
    logs: LogBuf,
    tab: Tab,
    /// Instant (secondes egui) où la page affichée est apparue : sert à l'animation de changement de page.
    tab_since: f64,
    tab_shown: Option<Tab>,
    // pochette
    covers: covers::Covers,
    cover_tex: Option<egui::TextureHandle>,
    overlay: overlay::Overlay,
    // champs d'édition (appliqués au clic sur « Appliquer »)
    port_edit: String,
    spotify_id_edit: String,
    client_id_edit: String,
    /// Dernière ligne du statut Discord (0, 1, 2) où l'utilisateur a cliqué : les variables s'y ajoutent.
    lines_focus: usize,
    rt: tokio::runtime::Handle,
    /// Formulaire « avis / bug / suggestion » (None = fermé).
    fb: Option<FeedbackForm>,
    phonebox: Arc<std::sync::Mutex<PhoneboxState>>,
    /// Rapport de plantage, « Quoi de neuf » et diagnostic (voir `extras`).
    extras: extras::Extras,
    big_lyrics: Arc<bigtext::BigLyrics>,
    /// Saisies des identifiants Discord propres aux plateformes (Spotify, YouTube, Twitch).
    client_id_edits: Vec<(Platform, String)>,
    show_token: bool,
    logo: egui::TextureHandle,
    taskbar: taskbar::Taskbar,
    /// Thème actuellement appliqué à egui (pour ne le recalculer que s'il change).
    theme_key: Option<(theme::Palette, Option<theme::Gradient>, bool)>,
    tray: Option<tray::Tray>,
    quitting: bool,
    /// Lancement discret (démarrage de Windows) : la fenêtre se masque dès qu'elle a dessiné ses premières images.
    start_hidden: bool,
    frames: u32,
    notice: Option<(String, bool)>, // (message, erreur ?)
    /// Raccourci en cours de saisie (identifiant d'action) ; les raccourcis globaux sont suspendus pendant ce temps.
    hk_capture: Option<String>,
    /// La section des raccourcis a été dessinée pendant cette image (sinon la saisie est abandonnée).
    hk_seen: bool,
    /// Assistant de première installation : sous-écran ouvert (mod / Stream Deck), dossier de l'extension téléchargée, mod téléchargé.
    wiz_sub: Option<wizard::Sub>,
    /// Cases du premier écran de l'assistant, avant « Suivant ».
    wiz_choices: Option<wizard::Choices>,
    wiz_ext_path: Option<std::path::PathBuf>,
    wiz_mod_dl: bool,
    /// Onglet « Tuto d'installation » : mêmes écrans, avancement local.
    tuto_page: Option<tuto::TutoPage>,
    tuto_imgs: wizard::TutoImages,
}

impl GuiApp {
    pub fn new(cc: &eframe::CreationContext<'_>, mgr: Arc<Manager>, rt: tokio::runtime::Handle, logs: LogBuf, start_minimized: bool) -> Self {
        let st = mgr.settings();
        crate::single::watch({
            let ctx = cc.egui_ctx.clone();
            let mgr = mgr.clone();
            move || {
                // directement, sans attendre l'interface : réduite ou masquée, elle ne tourne plus et ne verrait pas la demande
                tray::show_native(mgr.window_handle());
                ctx.request_repaint();
            }
        });
        // Stream Deck : une demande (playlists, déplacer, volume) redessine la fenêtre principale ET l'overlay tout de suite.
        mgr.party.set_on_change({
            let ctx = cc.egui_ctx.clone();
            Arc::new(move || ctx.request_repaint())
        });
        mgr.global.set_on_change({
            let ctx = cc.egui_ctx.clone();
            Arc::new(move || ctx.request_repaint())
        });
        mgr.hub.set_waker({
            let ctx = cc.egui_ctx.clone();
            Arc::new(move || {
                ctx.request_repaint();
                overlay::repaint_if_live(&ctx);
            })
        });
        let (pal, grad) = theme::resolve(&st, None);
        cc.egui_ctx.set_fonts(fonts::definitions(None)); // avant la première image : les familles nommées doivent exister
        theme::set(pal);
        theme::set_gradient(grad);
        theme::set_blur(st.theme_blur);
        apply_style(&cc.egui_ctx);
        let logo = load_logo(&cc.egui_ctx);
        let hwnd = native_window_handle(cc);
        if let Some(h) = hwnd {
            mgr.set_window_handle(h); // nécessaire à l'intégration multimédia de Windows (SMTC)
        }
        let tray = window_icon().and_then(|i| tray::Tray::new(&cc.egui_ctx, &i, hwnd, st.visualizer_wanted()));
        let start_hidden = start_minimized && tray.is_some() && st.run_in_background;
        crate::startlog::note(mgr.dir(), &format!("interface créée (démarrage réduit : {start_minimized}, icône de notification : {}, masquée au départ : {start_hidden})", tray.is_some()));
        let big_lyrics = bigtext::BigLyrics::new(mgr.clone());
        let extras = extras::Extras::new(mgr.dir(), &st.last_seen_version, st.setup_step >= crate::config::SETUP_DONE);
        let rt_handle = rt.clone();
        let covers = covers::Covers::new(rt);
        let overlay = overlay::Overlay::new(mgr.clone(), covers.clone());
        let taskbar = taskbar::Taskbar::new(mgr.clone(), covers.set(), overlay.clone());
        let s = mgr.settings();
        let b = mgr.bridge_cfg();
        let client_id_edits = [Platform::Spotify, Platform::Youtube, Platform::Twitch, Platform::Local].into_iter().map(|p| (p, s.discord_override(p).to_string())).collect();
        let app = Self {
            spotify_id_edit: mgr.settings().spotify_client_id,
            mgr,
            logs,
            tab: Tab::Dashboard,
            tab_since: -10.0,
            tab_shown: None,
            covers,
            cover_tex: None,
            overlay,
            port_edit: b.port.to_string(),
            client_id_edit: s.discord_client_id,
            lines_focus: 0,
            rt: rt_handle,
            fb: None,
            phonebox: Default::default(),
            client_id_edits,
            show_token: false,
            logo,
            taskbar,
            theme_key: Some((pal, grad, st.theme_blur)),
            tray,
            quitting: false,
            start_hidden,
            frames: 0,
            notice: None,
            extras,
            big_lyrics,
            hk_capture: None,
            hk_seen: false,
            wiz_sub: None,
            wiz_choices: None,
            wiz_ext_path: None,
            wiz_mod_dl: false,
            tuto_page: None,
            tuto_imgs: wizard::TutoImages::load(&cc.egui_ctx),
        };
        app.watch_age(&cc.egui_ctx);
        app
    }
}

fn apply_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = bg();
    v.window_fill = card_bg();
    v.window_corner_radius = CornerRadius::same(16);
    v.menu_corner_radius = CornerRadius::same(12);
    let pal = theme::get();
    let border = theme::c32(pal.border);
    v.extreme_bg_color = theme::c32(theme::lerp(pal.bg, [0, 0, 0], 0.35));
    v.selection.bg_fill = accent();
    v.selection.stroke = Stroke::new(1.0, theme::c32(pal.on_accent));
    v.slider_trailing_fill = true;
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(10);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_white_alpha(14));
    v.widgets.inactive.weak_bg_fill = border;
    v.widgets.inactive.bg_fill = border;
    v.widgets.hovered.weak_bg_fill = theme::c32(theme::lerp(pal.border, pal.accent, 0.35));
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(10.0, 10.0);
        s.spacing.button_padding = Vec2::new(14.0, 8.0);
        s.spacing.interact_size.y = 28.0;
        use egui::{FontFamily::Proportional, TextStyle};
        s.text_styles.insert(TextStyle::Body, FontId::new(14.0, Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(14.0, Proportional));
        s.text_styles.insert(TextStyle::Small, FontId::new(11.5, Proportional));
        s.text_styles.insert(TextStyle::Heading, kit::bold(20.0));
    });
}

/// Rangée de pastilles de couleur (mêmes préréglages que le mod) + curseur de teinte pour « Personnalisée ».
/// Renvoie le préréglage et la teinte choisis.
fn color_picker(ui: &mut egui::Ui, id: &str, preset: crate::config::ColorPreset, hue: f32) -> (crate::config::ColorPreset, f32) {
    use crate::config::ColorPreset;
    let mut out = (preset, hue);
    ui.horizontal_wrapped(|ui| {
        for p in ColorPreset::ALL {
            let col = theme::c32(p.accent(if p == preset { hue } else { 0.75 }));
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            let resp = resp.on_hover_text(p.label());
            ui.painter().circle_filled(rect.center(), 10.0, col);
            if p == ColorPreset::Custom {
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, "+", FontId::proportional(15.0), Color32::from_gray(20));
            }
            if p == preset {
                ui.painter().circle_stroke(rect.center(), 12.0, Stroke::new(2.0, Color32::WHITE));
            } else if resp.hovered() {
                ui.painter().circle_stroke(rect.center(), 12.0, Stroke::new(1.0, TEXT_DIM));
            }
            if resp.clicked() {
                out.0 = p;
            }
        }
    });
    if out.0 == ColorPreset::Custom
        && let Some(h) = commit_slider(ui, crate::i18n::ts("Teinte :"), &format!("{id}-hue"), hue, 0.0..=1.0) {
            out.1 = h;
        }
    out
}

/// Curseur qui n'enregistre qu'au relâchement. `Some(valeur)` à l'enregistrement.
fn commit_slider(ui: &mut egui::Ui, label: &str, id: &str, cur: f32, range: std::ops::RangeInclusive<f32>) -> Option<f32> {
    let key = ui.make_persistent_id(("commit-slider", id));
    let editing: Option<f32> = ui.data(|d| d.get_temp(key));
    let mut v = editing.unwrap_or(cur);
    let mut res = None;
    ui.horizontal(|ui| {
        ui.label(label);
        let is_hue = id.ends_with("-hue");
        let mut slider = egui::Slider::new(&mut v, range);
        if !is_hue {
            slider = slider
                .custom_formatter(|n, _| format!("{:.0} %", n * 100.0))
                .custom_parser(|t| t.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|x| x / 100.0));
        } else {
            slider = slider.show_value(false);
        }
        let r = ui.add(slider);
        if r.dragged() {
            ui.data_mut(|d| d.insert_temp(key, v));
        } else {
            ui.data_mut(|d| d.remove_temp::<f32>(key));
            if r.drag_stopped() || r.changed() {
                res = Some(v);
            }
        }
    });
    res
}

/// Interrupteur ON/OFF animé.
fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = Vec2::new(38.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let (enabled, state) = (ui.is_enabled(), *on);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, state, ""));
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let bg = theme::c32(theme::get().border).lerp_to_gamma(accent(), t);
    ui.painter().rect(rect, CornerRadius::same(11), bg, Stroke::NONE, StrokeKind::Inside);
    let x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), 8.0, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Ligne « libellé … interrupteur », l'explication au survol. Vrai quand l'interrupteur vient de changer.
fn switch_row(ui: &mut egui::Ui, on: &mut bool, label: &str, tip: &str) -> bool {
    ui.horizontal(|ui| {
        let l = ui.label(label);
        if !tip.is_empty() {
            l.on_hover_text(tip);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| toggle(ui, on).changed()).inner
    })
    .inner
}

fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    Frame::new()
        .fill(card_bg())
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn title(ui: &mut egui::Ui, text: &str) {
    ui.label(kit::heading(text, 28.0));
    ui.add_space(8.0);
}

fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    if color == GREEN {
        // « En marche » : un halo qui respire, pour distinguer d'un coup d'œil ce qui est actif.
        let t = ui.input(|i| i.time) as f32;
        let phase = (t * 0.9).fract();
        let alpha = ((1.0 - phase) * 90.0) as u8;
        ui.painter().circle_filled(rect.center(), 5.0 + phase * 4.0, GREEN.gamma_multiply(alpha as f32 / 255.0));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
    }
    ui.painter().circle_filled(rect.center(), 5.0, color);
}

fn fmt_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

struct Chip {
    color: Color32,
    label: &'static str,
    detail: &'static str,
}

fn brave_chip(v: &View) -> Chip {
    if !v.flags.deezer_on() {
        off_chip(v)
    } else if !v.needs_extension() {
        Chip { color: GREY, label: crate::i18n::ts("Non nécessaire"), detail: crate::i18n::ts("Aucune plateforme cochée ne passe par le navigateur") }
    } else if v.status.extensions > 0 {
        Chip { color: GREEN, label: crate::i18n::ts("Connecté"), detail: crate::i18n::ts("Extension active") }
    } else {
        Chip { color: ORANGE, label: crate::i18n::ts("En attente"), detail: crate::i18n::ts("Ouvre ton navigateur avec l'extension installée") }
    }
}

/// Pastille de la plateforme musicale choisie (Deezer, Spotify, YouTube ou Twitch).
fn player_chip(v: &View) -> Chip {
    if v.platform == Platform::Local {
        // lecteur intégré : ne dépend ni de Brave ni de l'extension
        return if v.state.is_some() {
            Chip { color: GREEN, label: crate::i18n::ts("Lecteur intégré"), detail: crate::i18n::ts("Fichier local en lecture") }
        } else {
            Chip { color: ORANGE, label: crate::i18n::ts("Rien en lecture"), detail: crate::i18n::ts("Lance un dossier dans « Fichier local »") }
        };
    }
    if !v.flags.deezer_on() {
        off_chip(v)
    } else if v.platform == Platform::Spotify && v.spotify_app {
        if v.state.is_some() {
            Chip { color: GREEN, label: crate::i18n::ts("Lecteur détecté"), detail: crate::i18n::ts("Lu depuis ton compte Spotify") }
        } else {
            Chip { color: ORANGE, label: crate::i18n::ts("Aucun lecteur"), detail: crate::i18n::ts("Lance une musique dans l'application Spotify") }
        }
    } else if v.state.is_some() {
        Chip { color: GREEN, label: crate::i18n::ts("Lecteur détecté"), detail: match v.platform { Platform::Deezer => crate::i18n::ts("Deezer Web est ouvert"), Platform::Spotify => crate::i18n::ts("Spotify Web est ouvert"), Platform::Youtube => crate::i18n::ts("YouTube est ouvert"), Platform::Twitch => crate::i18n::ts("Twitch est ouvert"), Platform::Local => crate::i18n::ts("Fichier local") } }
    } else if v.status.extensions > 0 {
        Chip { color: ORANGE, label: crate::i18n::ts("Aucun lecteur"), detail: match v.platform { Platform::Deezer => crate::i18n::ts("Ouvre deezer.com dans ton navigateur"), Platform::Spotify => crate::i18n::ts("Ouvre open.spotify.com dans ton navigateur"), Platform::Youtube => crate::i18n::ts("Ouvre youtube.com dans ton navigateur"), Platform::Twitch => crate::i18n::ts("Ouvre twitch.tv dans ton navigateur"), Platform::Local => crate::i18n::ts("Fichier local") } }
    } else {
        Chip { color: ORANGE, label: crate::i18n::ts("En attente"), detail: crate::i18n::ts("Pas de communication avec le navigateur") }
    }
}

fn discord_chip(v: &View) -> Chip {
    if !v.flags.discord_on() {
        off_chip(v)
    } else if v.status.discord {
        Chip { color: GREEN, label: crate::i18n::ts("Connecté"), detail: crate::i18n::ts("Rich Presence actif") }
    } else {
        Chip { color: ORANGE, label: crate::i18n::ts("Discord introuvable"), detail: crate::i18n::ts("Lance l'application Discord") }
    }
}

fn minecraft_chip(v: &View) -> Chip {
    if !v.flags.minecraft_on() {
        off_chip(v)
    } else if v.status.mods > 0 {
        Chip { color: GREEN, label: crate::i18n::ts("Mod connecté"), detail: crate::i18n::ts("Music Overlay actif") }
    } else {
        Chip { color: ORANGE, label: crate::i18n::ts("En attente du mod"), detail: crate::i18n::ts("Lance Minecraft avec le mod") }
    }
}

fn off_chip(v: &View) -> Chip {
    if v.flags.running {
        Chip { color: GREY, label: crate::i18n::ts("Désactivé"), detail: crate::i18n::ts("Interrupteur sur OFF") }
    } else {
        Chip { color: GREY, label: crate::i18n::ts("Services arrêtés"), detail: crate::i18n::ts("Clique sur « Démarrer »") }
    }
}

impl GuiApp {
    /// Exécution en arrière-plan : fermer = masquer (si l'option est active et que l'icône existe), commandes de l'icône.
    fn background(&mut self, ctx: &egui::Context, run_in_background: bool) {
        // une seconde instance lancée par l'utilisateur : on se montre (comme « Ouvrir » dans l'icône de notification)
        if crate::single::take_show_request() {
            tray::show_main_window(ctx, self.mgr.window_handle());
        }
        if let Some(t) = &self.tray {
            for cmd in t.drain() {
                match cmd {
                    tray::TrayCmd::Open => tray::show_main_window(ctx, self.mgr.window_handle()),
                    tray::TrayCmd::ToggleVisualizer => {
                        // la case de l'icône s'est déjà inversée : on aligne les deux affichages dessus
                        let on = !self.mgr.settings().visualizer_wanted();
                        self.mgr.update_overlay(|s| {
                            s.overlay.show_visualizer = on;
                            s.taskbar.show_visualizer = on;
                        });
                    }
                    tray::TrayCmd::Quit => {
                        self.quitting = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }
        if ctx.input(|i| i.viewport().close_requested())
            && tray::close_action(run_in_background, self.tray.is_some(), self.quitting) == tray::CloseAction::HideToTray
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            tracing::info!("fenêtre masquée : Music Compagnon continue dans la zone de notification");
        }
        if self.frames == 3 {
            crate::startlog::note(self.mgr.dir(), "interface affichée (3 images dessinées)");
        }
        if self.start_hidden && self.frames >= 3 {
            self.start_hidden = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }
}

impl eframe::App for GuiApp {
    /// Fond transparent : nécessaire à la fenêtre de l'overlay (même couleur d'effacement pour toutes les fenêtres).
    /// La fenêtre principale est entièrement recouverte par ses panneaux opaques, elle n'est donc pas affectée.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    /// Fenêtre réduite et aucune autre fenêtre à l'écran : eframe n'appelle plus `ui`, qui fait pourtant vivre le panneau
    /// de la barre des tâches et l'overlay (et écoute l'icône de notification). On le redemande, sinon un panneau retiré un
    /// instant (entre deux titres, plein écran) ne revenait plus tant que la fenêtre restait réduite.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().visible()) == Some(false) {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.request_repaint_after(Duration::from_millis(250));
        let st = self.mgr.settings();
        self.frames += 1;
        self.background(&ctx, st.run_in_background);
        self.outdated_popup(&ctx);
        let resolved = theme::resolve(&st, self.covers.accent());
        let key = (resolved.0, resolved.1, st.theme_blur);
        if self.theme_key != Some(key) {
            theme::set(resolved.0);
            theme::set_gradient(resolved.1);
            theme::set_blur(st.theme_blur);
            apply_style(&ctx);
            self.theme_key = Some(key);
        }
        if let Some(g) = resolved.1 {
            paint_gradient(ui.painter(), ctx.content_rect(), g);
        } else if st.theme_blur {
            ui.painter().rect_filled(ctx.content_rect(), 0.0, theme::c32(theme::get().bg));
        }
        if st.theme_blur
            && let Some(t) = self.covers.blur_texture()
        {
            let r = ctx.content_rect();
            ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(150)); // assombrit : le texte reste lisible
        }
        let view = self.mgr.hub.view();
        let cover_url = view.state.as_ref().and_then(|s| s.get("cover")).and_then(|c| c.as_str()).filter(|c| !c.is_empty());
        self.cover_tex = self.covers.texture(&ctx, cover_url);
        if self.hk_capture.is_some() && !self.hk_seen {
            self.hk_capture = None; // on a quitté la page pendant la saisie : les raccourcis reviennent
            self.mgr.hotkeys.set_paused(false);
        }
        self.hk_seen = false;
        self.overlay.update(&ctx);
        self.big_lyrics.update(&ctx);
        self.taskbar.update(&ctx, self.overlay.font_family(), &view);

        if st.setup_step < crate::config::SETUP_DONE {
            // Première installation : l'assistant occupe toute la fenêtre (pas de menu tant qu'il n'est pas terminé).
            egui::Panel::bottom("wiz_nav")
                .frame(Frame::new().fill(sidebar()).inner_margin(Margin::symmetric(24, 12)))
                .show(ui, |ui| {
                    self.show_notice(ui); // en bas : l'apparition d'un message ne décale pas le contenu de l'étape
                    self.wizard_nav(ui, &view);
                });
            egui::CentralPanel::default().frame(Frame::new().fill(bg()).inner_margin(Margin::same(24))).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.wizard(ui, &view));
            });
            return;
        }

        egui::Panel::left("nav")
            .exact_size(70.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(sidebar()).inner_margin(Margin::symmetric(12, 18)))
            .show(ui, |ui| self.sidebar(ui));

        // Changement de page : fondu + léger glissement vers le haut (0,25 s).
        let now = ui.input(|i| i.time);
        if self.tab_shown != Some(self.tab) {
            self.tab_shown = Some(self.tab);
            self.tab_since = now;
        }
        let p = (((now - self.tab_since) / 0.25) as f32).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - p).powi(3);
        if p < 1.0 {
            ui.ctx().request_repaint();
        }
        egui::CentralPanel::default().frame(Frame::new().fill(bg()).inner_margin(Margin { left: 32, right: 22, top: 20, bottom: 16 })).show(ui, |ui| {
            self.show_notice(ui);
            self.extra_banners(ui);
            self.update_banner(ui);
            self.extension_banner(ui);
            self.deck_banner(ui);
            self.cover_banner(ui);
            ui.set_opacity(ease);
            ui.add_space((1.0 - ease) * 14.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| Frame::new().inner_margin(Margin { right: 12, ..Margin::ZERO }).show(ui, |ui| match self.tab {
                Tab::Dashboard => self.dashboard(ui, &view),
                Tab::Features => self.features(ui, &view),
                Tab::History => self.history_tab(ui),
                Tab::Versions => self.versions_tab(ui),
                Tab::Party => self.party_tab(ui),
                Tab::Voice => self.bot_tab(ui),
                Tab::Settings => self.settings(ui),
                Tab::Tuto => self.tuto(ui, &view),
                Tab::Log => self.log(ui),
            }));
        });
    }
}

impl GuiApp {
    /// Bandeau d'information / d'erreur en haut de la page.
    fn show_notice(&mut self, ui: &mut egui::Ui) {
        if let Some((msg, err)) = self.notice.clone() {
            let mut close = false;
            Frame::new()
                .fill(if err { Color32::from_rgb(70, 28, 32) } else { Color32::from_rgb(26, 58, 40) })
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(msg);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button(crate::i18n::tr("Fermer")).clicked() {
                                close = true;
                            }
                        });
                    });
                });
            if close {
                self.notice = None;
            }
        }
    }

    fn feature_row(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        desc: &str,
        on: bool,
        chip: Option<Chip>,
        apply: impl FnOnce(&Arc<Manager>, bool),
    ) {
        self.feature_card_impl(ui, title, desc, on, chip, apply, false, |_, _| {});
    }

    /// Une seule carte par fonctionnalité : interrupteur + description en haut, réglages dessous (visibles seulement quand elle est active).
    #[allow(clippy::too_many_arguments)]
    fn feature_card(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        desc: &str,
        on: bool,
        chip: Option<Chip>,
        apply: impl FnOnce(&Arc<Manager>, bool),
        body: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        self.feature_card_impl(ui, title, desc, on, chip, apply, true, body);
    }

    #[allow(clippy::too_many_arguments)]
    fn feature_card_impl(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        desc: &str,
        mut on: bool,
        chip: Option<Chip>,
        apply: impl FnOnce(&Arc<Manager>, bool),
        has_body: bool,
        body: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        let enabled = on;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                if toggle(ui, &mut on).changed() {
                    apply(&self.mgr, on);
                }
                // la pastille prend la largeur de son texte (mesurée) : le texte de gauche ne passe jamais dessous
                let chip_w = chip.as_ref().map_or(0.0, |c| ui.painter().layout_no_wrap(c.label.to_string(), egui::FontId::proportional(14.0), TEXT_DIM).size().x + 40.0);
                let w = if chip.is_some() { (ui.available_width() - chip_w - 16.0).max(160.0) } else { ui.available_width() };
                ui.vertical(|ui| {
                    ui.set_max_width(w);
                    let t = ui.label(RichText::new(title).font(kit::bold(16.0)).strong());
                    if !desc.is_empty() {
                        t.on_hover_text(desc);
                    }
                });
                if let Some(c) = chip {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(c.label).color(TEXT_DIM));
                        dot(ui, c.color);
                    });
                }
            });
            if enabled && has_body {
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
                body(self, ui);
            }
        });
    }

    fn features(&mut self, ui: &mut egui::Ui, view: &View) {
        title(ui, crate::i18n::ts("Fonctionnalités"));
        let s = self.mgr.settings();
        self.feature_card(
            ui,
            "Discord Rich Presence",
            crate::i18n::ts("Affiche la musique en cours dans ton statut Discord."),
            s.discord_enabled,
            Some(discord_chip(view)),
            |m, on| m.set_feature(Feature::Discord, on),
            |this, ui| this.discord_settings(ui),
        );
        self.feature_row(
            ui,
            crate::i18n::ts("Intégration Minecraft"),
            "",
            s.minecraft_enabled,
            Some(minecraft_chip(view)),
            |m, on| m.set_feature(Feature::Minecraft, on),
        );
        ui.add_space(8.0);
        kit::section(ui, kit::lc::MONITOR, &crate::i18n::tr("Affichage sur Windows"));
        let np = overlay::now_playing(view);
        let overlay_chip = if !s.overlay_enabled {
            Chip { color: GREY, label: crate::i18n::ts("Désactivé"), detail: "" }
        } else if self.overlay.is_interactive() {
            Chip { color: ORANGE, label: crate::i18n::ts("Déplacement en cours"), detail: "" }
        } else if np.is_none() && s.overlay.only_when_playing {
            Chip { color: GREEN, label: crate::i18n::ts("Prêt (rien en lecture)"), detail: "" }
        } else {
            Chip { color: GREEN, label: crate::i18n::ts("Affiché"), detail: "" }
        };
        self.feature_card(
            ui,
            crate::i18n::ts("Overlay musical permanent"),
            "",
            s.overlay_enabled,
            Some(overlay_chip),
            |m, on| m.set_feature(Feature::Overlay, on),
            |this, ui| this.overlay_settings(ui, view),
        );
        let np_present = np.is_some();
        let media_chip = if !s.taskbar_enabled {
            Chip { color: GREY, label: crate::i18n::ts("Désactivé"), detail: "" }
        } else if !view.flags.running {
            Chip { color: GREY, label: crate::i18n::ts("Services arrêtés"), detail: "" }
        } else if matches!(self.mgr.media_status(), MediaStatus::Failed(_)) {
            Chip { color: RED, label: crate::i18n::ts("Erreur touches média (voir Journal)"), detail: "" }
        } else if self.taskbar.is_shown() {
            Chip { color: GREEN, label: crate::i18n::ts("Panneau affiché"), detail: "" }
        } else if !np_present {
            Chip { color: GREEN, label: crate::i18n::ts("Prêt (rien en lecture)"), detail: "" }
        } else {
            match self.taskbar.hidden_reason() {
                taskbar::Hidden::Fullscreen => Chip { color: ORANGE, label: crate::i18n::ts("Masqué : plein écran"), detail: "" },
                taskbar::Hidden::NoRoom => Chip { color: ORANGE, label: crate::i18n::ts("Masqué : barre trop remplie"), detail: "" },
                _ => Chip { color: ORANGE, label: crate::i18n::ts("Masqué : barre introuvable"), detail: "" },
            }
        };
        self.feature_card(
            ui,
            crate::i18n::ts("Panneau dans la barre des tâches Windows"),
            "",
            s.taskbar_enabled,
            Some(media_chip),
            |m, on| m.set_feature(Feature::Taskbar, on),
            |this, ui| this.taskbar_settings(ui),
        );
        ui.add_space(8.0);
        kit::section(ui, kit::lc::PHONE, &crate::i18n::tr("Téléphone"));
        let phone_chip = if !s.phonebox_enabled {
            Chip { color: GREY, label: crate::i18n::ts("Désactivé"), detail: "" }
        } else if !view.flags.running {
            Chip { color: GREY, label: crate::i18n::ts("Services arrêtés"), detail: "" }
        } else if self.mgr.phone.lock().is_ok_and(|p| p.link_error.is_some()) {
            Chip { color: RED, label: crate::i18n::ts("Erreur (voir ci-dessous)"), detail: "" }
        } else {
            Chip { color: GREEN, label: crate::i18n::ts("Activé"), detail: "" }
        };
        self.feature_card(
            ui,
            "PhoneBox",
            crate::i18n::ts("Un vieux téléphone Android commande toute l'application, comme un Stream Deck."),
            s.phonebox_enabled,
            Some(phone_chip),
            |m, on| m.set_phonebox(on),
            |this, ui| this.phonebox_settings(ui),
        );
        // à l'activation, la page est ajoutée toute seule
        if !s.phonebox_enabled && self.mgr.settings().phonebox_enabled {
            self.phonebox_connect(ui.ctx());
        }
        ui.add_space(8.0);
        kit::section(ui, kit::lc::CAST, &crate::i18n::tr("Streaming"));
        let stream_chip = match self.mgr.stream_status() {
            StreamStatus::On(_) => Chip { color: GREEN, label: crate::i18n::ts("Page disponible"), detail: "" },
            StreamStatus::Failed(_) => Chip { color: RED, label: crate::i18n::ts("Erreur (voir ci-dessous)"), detail: "" },
            StreamStatus::Off if s.stream_enabled && !view.flags.running => Chip { color: GREY, label: crate::i18n::ts("Services arrêtés"), detail: "" },
            StreamStatus::Off => Chip { color: GREY, label: crate::i18n::ts("Désactivé"), detail: "" },
        };
        self.feature_card(
            ui,
            crate::i18n::ts("Overlay pour les streams (OBS)"),
            crate::i18n::ts("Une page web locale à ajouter comme « Source navigateur » dans OBS ou un autre logiciel de stream."),
            s.stream_enabled,
            Some(stream_chip),
            |m, on| m.set_feature(Feature::Stream, on),
            |this, ui| this.stream_settings(ui),
        );
    }

    /// Ajoute la page « Music Compagnon » dans PhoneBox, sans bloquer l'interface.
    fn phonebox_connect(&mut self, ctx: &egui::Context) {
        let result = self.phonebox.clone();
        let mgr = self.mgr.clone();
        if let Ok(mut r) = result.lock() {
            *r = PhoneboxState::Working;
        }
        let ctx = ctx.clone();
        self.rt.spawn(async move {
            let outcome = crate::phonebox::add_to_phone(&mgr).await;
            if let Ok(mut r) = result.lock() {
                *r = PhoneboxState::Done(outcome);
            }
            ctx.request_repaint();
        });
    }

    fn phonebox_settings(&mut self, ui: &mut egui::Ui) {
        use crate::phonebox::Outcome;
        let state = self.phonebox.lock().map(|s| s.clone()).unwrap_or_default();
        let message = match &state {
            PhoneboxState::Idle => None,
            PhoneboxState::Working => Some((crate::i18n::tr("Connexion à PhoneBox…"), TEXT_DIM)),
            PhoneboxState::Done(Outcome::Added) => Some((crate::i18n::tr("C'est fait : sur le téléphone, glisse jusqu'à la page « Music Compagnon »."), GREEN)),
            PhoneboxState::Done(Outcome::AlreadyThere) => Some((crate::i18n::tr("Tout est déjà sur le téléphone."), GREEN)),
            PhoneboxState::Done(Outcome::NotRunning) => Some((crate::i18n::tr("PhoneBox ne répond pas. Installe-le et lance-le sur ce PC, puis réessaie."), ORANGE)),
            PhoneboxState::Done(Outcome::Failed(why)) => Some((crate::i18n::tr(&format!("PhoneBox : {why}")), RED)),
        };
        if let Some((text, color)) = message {
            ui.label(RichText::new(text).color(color));
        }
        if let Some(why) = self.mgr.phone.lock().ok().and_then(|p| p.link_error.clone()) {
            ui.label(RichText::new(format!("{} {why}", crate::i18n::tr("Le téléphone ne peut pas commander l'application :"))).color(RED));
        }
        ui.label(RichText::new(crate::i18n::tr("Le téléphone doit être sur le même Wi-Fi que le PC. Si Windows le demande, autorise Music Compagnon sur le réseau.")).color(TEXT_DIM));
        ui.horizontal(|ui| {
            let busy = state == PhoneboxState::Working;
            if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Mettre à jour le téléphone"))).clicked() {
                self.phonebox_connect(ui.ctx());
            }
            if ui.button(crate::i18n::tr("Télécharger PhoneBox")).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(crate::phonebox::DOWNLOAD_URL));
            }
        });
    }

    /// Adresse à copier dans OBS, port et options d'affichage de la page.
    fn stream_settings(&mut self, ui: &mut egui::Ui) {
        let s = self.mgr.settings();
        let status = self.mgr.stream_status();
        {
            if let StreamStatus::Failed(e) = &status {
                ui.label(RichText::new(crate::i18n::tr(&format!("Impossible de démarrer la page : {e}"))).color(RED));
            }
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Port :"));
                let id = ui.scope_id().with("stream-port");
                let mut port = ui.data_mut(|d| *d.get_temp_mut_or(id, s.stream_port));
                let r = ui.add(egui::DragValue::new(&mut port).range(1024..=65535));
                ui.data_mut(|d| d.insert_temp(id, port));
                if (r.drag_stopped() || r.lost_focus()) && port != s.stream_port {
                    self.mgr.set_stream_port(port);
                } else if !r.dragged() && !r.has_focus() && port != s.stream_port {
                    ui.data_mut(|d| d.insert_temp(id, s.stream_port)); // valeur enregistrée ailleurs : on la suit
                }
            });
            let url = crate::stream::url(s.stream_port);
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Adresse :"));
                ui.label(RichText::new(&url).monospace());
                if ui.button(crate::i18n::tr("Copier")).clicked() {
                    ui.ctx().copy_text(url.clone());
                    self.notice = Some((crate::i18n::ts("Adresse copiée : colle-la dans la source navigateur d'OBS.").into(), false));
                }
            });
            ui.label(RichText::new(crate::i18n::tr("Dans OBS : Sources → + → Navigateur, colle l'adresse, largeur 520, hauteur 220 (fond transparent automatique). Les réglages ci-dessous s'appliquent tout de suite : il n'y a rien à ajouter à l'adresse.")).size(12.5).color(TEXT_DIM));
            ui.add_space(4.0);
            let mut st = s.stream_style.clone();
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut st.cover, crate::i18n::tr("Pochette"));
                ui.checkbox(&mut st.lyrics, crate::i18n::tr("Paroles"));
                ui.checkbox(&mut st.bar, crate::i18n::tr("Barre de progression"));
                ui.checkbox(&mut st.always, crate::i18n::tr("Toujours visible (même sans musique)"));
            });
            ui.horizontal_wrapped(|ui| {
                let mut fixed = !st.color.is_empty();
                let mut accent = st.accent && !fixed;
                if ui.add_enabled(!fixed, egui::Checkbox::new(&mut accent, crate::i18n::tr("Couleur de la pochette"))).changed() {
                    st.accent = accent;
                }
                if ui.checkbox(&mut fixed, crate::i18n::tr("Couleur fixe")).changed() {
                    st.color = if fixed { "a238ff".into() } else { String::new() };
                }
                if fixed {
                    let hex = |c: &str| u32::from_str_radix(c, 16).unwrap_or(0xa238ff);
                    let v = hex(&st.color);
                    let mut rgb = [(v >> 16) as u8, (v >> 8) as u8, v as u8];
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        st.color = format!("{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Taille"));
                ui.add(egui::Slider::new(&mut st.size, 0.5..=3.0).step_by(0.05).fixed_decimals(2));
                ui.label(crate::i18n::tr("Opacité du fond"));
                let mut pct = (st.bg * 100.0).round();
                if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix(" %")).changed() {
                    st.bg = pct / 100.0;
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Position dans la source"));
                ui.selectable_value(&mut st.align_right, false, crate::i18n::tr("À gauche"));
                ui.selectable_value(&mut st.align_right, true, crate::i18n::tr("À droite"));
                if ui.button(crate::i18n::tr("Réinitialiser")).clicked() {
                    st = crate::config::StreamStyle::default();
                }
            });
            if st != s.stream_style {
                self.mgr.update_overlay(|s| s.stream_style = st);
            }
        }
    }


    /// Les trois réglages de démarrage (page Paramètres).
    /// Boutons de choix de la langue de l'interface (assistant et Paramètres) ; le choix s'applique tout de suite et est enregistré.
    pub(super) fn language_picker(&mut self, ui: &mut egui::Ui) {
        let current = crate::i18n::get();
        ui.horizontal(|ui| {
            icons::show(ui, icons::Icon::Globe, 18.0, TEXT_DIM);
            for l in crate::i18n::Lang::ALL {
                if ui.selectable_label(current == l, l.label()).clicked() && current != l {
                    crate::i18n::set(l);
                    self.mgr.update_overlay(|s| s.language = Some(l));
                    ui.ctx().request_repaint();
                }
            }
        });
    }

    fn startup_settings(&mut self, ui: &mut egui::Ui) {
        let s = self.mgr.settings();
        card(ui, |ui| {
            kit::section(ui, kit::lc::GLOBE, &crate::i18n::tr("Langue"));
            self.language_picker(ui);
        });
        card(ui, |ui| {
            kit::section(ui, kit::lc::POWER, &crate::i18n::tr("Démarrage"));
            let mut auto = s.autostart_services;
            if switch_row(ui, &mut auto, &crate::i18n::tr("Démarrer automatiquement les services"), "") {
                self.mgr.set_autostart_services(auto);
            }
            let mut bg = s.run_in_background;
            let tip = if cfg!(windows) {
                crate::i18n::ts("Fermer la fenêtre ne quitte pas l'application : elle continue dans la zone de notification (à droite de la barre des tâches). Clic sur l'icône pour la rouvrir, clic droit › Quitter pour l'arrêter.")
            } else {
                crate::i18n::ts("Disponible sous Windows uniquement : ailleurs, fermer la fenêtre quitte l'application.")
            };
            if switch_row(ui, &mut bg, &crate::i18n::tr("Rester en arrière-plan"), tip) {
                self.mgr.update_overlay(|s| s.run_in_background = bg);
            }
            let mut win = s.launch_with_windows;
            if switch_row(ui, &mut win, &crate::i18n::tr("Lancer avec Windows"), &crate::i18n::tr("Ouvre Music Compagnon à l'ouverture de ta session, directement dans la zone de notification si « Rester en arrière-plan » est actif."))
                && let Err(e) = self.mgr.set_launch_with_windows(win)
            {
                self.notice = Some((crate::i18n::tr(&format!("Lancement avec Windows : {e}")), true));
            }
        });
    }

    /// « Votre avis », « Signaler un bug », « Suggestions » : envoyés directement à l'auteur sur Discord.
    fn feedback_card(&mut self, ui: &mut egui::Ui) {
        use crate::feedback::{self, Kind};
        // Résultat d'un envoi terminé.
        if let Some(f) = &mut self.fb {
            let done = f.result.lock().ok().and_then(|mut r| r.take());
            if let Some(r) = done {
                f.sending = false;
                match r {
                    Ok(()) => {
                        self.notice = Some((crate::i18n::ts("Merci ! Ton message est bien arrivé.").into(), false));
                        self.fb = None;
                    }
                    Err(e) => {
                        feedback::LIMITER.release();
                        self.notice = Some((e, true));
                    }
                }
            }
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);
        (|ui: &mut egui::Ui| {
            ui.label(RichText::new(crate::i18n::tr("Aide et retours")).font(kit::bold(15.0)).strong());
            let url = feedback::webhook_url();
            if url.is_none() {
                ui.label(RichText::new(crate::i18n::tr("L'envoi n'est pas disponible dans cette version (compilation sans canal de retours).")).size(12.5).color(ORANGE));
            }
            ui.horizontal(|ui| {
                for k in Kind::ALL {
                    let open = self.fb.as_ref().is_some_and(|f| f.kind == k);
                    if ui.add_enabled(url.is_some(), egui::Button::new(crate::i18n::tr(k.label())).selected(open)).clicked() {
                        self.fb = if open {
                            None
                        } else {
                            let keep = self.fb.take();
                            Some(FeedbackForm {
                                kind: k,
                                text: keep.as_ref().map(|f| f.text.clone()).unwrap_or_default(),
                                contact: keep.as_ref().map(|f| f.contact.clone()).unwrap_or_default(),
                                with_log: false,
                                sending: false,
                                result: Default::default(),
                            })
                        };
                    }
                }
            });
            let Some(url) = url else { return };
            let Some(f) = &mut self.fb else { return };
            ui.add_space(6.0);
            ui.add(
                egui::TextEdit::multiline(&mut f.text)
                    .hint_text(crate::i18n::ts(f.kind.placeholder()))
                    .desired_rows(5)
                    .desired_width(f32::INFINITY)
                    .char_limit(feedback::MAX_MESSAGE),
            );
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Ton pseudo Discord (facultatif) :"));
                ui.add(egui::TextEdit::singleline(&mut f.contact).desired_width(160.0).char_limit(60));
            });
            ui.checkbox(&mut f.with_log, crate::i18n::tr("Joindre la fin du journal de l'application"))
                .on_hover_text(crate::i18n::tr("Utile pour un bug. Le dossier de ton compte Windows est masqué ; le journal peut mentionner les titres écoutés."));
            ui.label(RichText::new(crate::i18n::tr("Envoyés avec le message : la version de l'application et ton système. Rien d'autre.")).size(12.0).color(TEXT_DIM));
            let mut cancel = false;
            ui.horizontal(|ui| {
                let ready = f.text.trim().chars().count() >= 5 && !f.sending;
                if ui.add_enabled(ready, egui::Button::new(if f.sending { crate::i18n::ts("Envoi…") } else { crate::i18n::ts("Envoyer") })).clicked() {
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                    match feedback::LIMITER.take(now) {
                        Err(wait) => self.notice = Some((crate::i18n::tr(&format!("Patiente encore {wait} s avant d'envoyer un autre message.")), true)),
                        Ok(()) => {
                            let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok();
                            let log = f.with_log.then(|| {
                                let l = self.logs.lines().join("\n");
                                crate::report::anonymize(&l, home.as_deref())
                            });
                            let body = feedback::payload(f.kind, &f.text, &f.contact, crate::update::CURRENT_VERSION, log.as_deref());
                            f.sending = true;
                            let slot = f.result.clone();
                            let ctx = ui.ctx().clone();
                            self.rt.spawn(async move {
                                let r = feedback::send(url, &body).await;
                                if let Ok(mut g) = slot.lock() {
                                    *g = Some(r);
                                }
                                ctx.request_repaint();
                            });
                        }
                    }
                }
                if ui.button(crate::i18n::tr("Annuler")).clicked() {
                    cancel = true;
                }
                ui.label(RichText::new(format!("{}/{}", f.text.chars().count(), feedback::MAX_MESSAGE)).size(12.0).color(TEXT_DIM));
            });
            if cancel {
                self.fb = None;
            }
        })(ui);
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        title(ui, crate::i18n::ts("Paramètres"));

        self.startup_settings(ui);
        card(ui, |ui| {
            kit::section(ui, kit::lc::PLUG, &crate::i18n::tr("Communication avec le navigateur"));
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Port :"));
                ui.add(egui::TextEdit::singleline(&mut self.port_edit).desired_width(80.0));
                if ui.button(crate::i18n::tr("Appliquer")).clicked() {
                    self.notice = Some(match self.port_edit.trim().parse::<u16>().map_err(|_| "port invalide".to_string()).and_then(|p| self.mgr.set_bridge_port(p)) {
                        Ok(()) => (crate::i18n::ts("Port enregistré. Le mod le relit seul ; l'extension utilise le même port par défaut.").into(), false),
                        Err(e) => (crate::i18n::tr(&format!("Port : {e}")), true),
                    });
                }
                ui.label(RichText::new(crate::i18n::tr("ne pas modifier")).italics().color(ORANGE));
            });
            let token = self.mgr.bridge_cfg().token;
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Jeton de l'extension :"));
                let shown = if self.show_token { token.clone() } else { "•".repeat(16) };
                ui.label(RichText::new(shown).monospace());
            });
            ui.horizontal(|ui| {
                if ui.button(if self.show_token { crate::i18n::ts("Masquer") } else { crate::i18n::ts("Afficher") }).clicked() {
                    self.show_token = !self.show_token;
                }
                if ui.button(crate::i18n::tr("Copier")).clicked() {
                    ui.ctx().copy_text(token.clone());
                    self.notice = Some((crate::i18n::ts("Jeton copié : colle-le dans le popup de l'extension (une seule fois).").into(), false));
                }
                if ui.button(crate::i18n::tr("Régénérer")).clicked() {
                    self.notice = Some(match self.mgr.regenerate_token() {
                        Ok(()) => (crate::i18n::ts("Nouveau jeton créé : les clients ont été déconnectés. Recolle-le dans l'extension.").into(), false),
                        Err(e) => (crate::i18n::tr(&format!("Jeton : {e}")), true),
                    });
                }
            });
        });

        self.hotkey_settings(ui);

        self.theme_settings(ui);

        self.update_settings(ui);
        card(ui, |ui| {
            kit::section(ui, kit::lc::INFO, &crate::i18n::tr("À propos"));
            ui.label(crate::i18n::tr(&format!("Music Compagnon {}", env!("CARGO_PKG_VERSION"))));
            ui.label(RichText::new(crate::i18n::tr(&format!("Dossier de configuration : {}", self.mgr.dir().display()))).color(TEXT_DIM));
            self.feedback_card(ui);
        });
    }

    /// Réglages Discord (identifiants, type de statut, pause) : dans la carte « Discord Rich Presence ».
    fn discord_settings(&mut self, ui: &mut egui::Ui) {
        {
            egui::CollapsingHeader::new(crate::i18n::ts("Avancé : identifiants des applications Discord")).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Identifiant Deezer :"));
                ui.add(egui::TextEdit::singleline(&mut self.client_id_edit).desired_width(200.0));
                if ui.button(crate::i18n::tr("Appliquer")).clicked() {
                    if self.client_id_edit.trim().bytes().all(|b| b.is_ascii_digit()) && !self.client_id_edit.trim().is_empty() {
                        self.mgr.set_discord_client_id(self.client_id_edit.clone());
                        self.notice = Some((crate::i18n::ts("Identifiant Discord enregistré.").into(), false));
                    } else {
                        self.notice = Some((crate::i18n::ts("L'identifiant doit être un nombre.").into(), true));
                    }
                }
                if ui.button(crate::i18n::tr("Réinitialiser")).on_hover_text(crate::i18n::tr("Remet l'identifiant d'origine")).clicked() {
                    let d = crate::config::Platform::Deezer.default_discord_id().to_string();
                    self.client_id_edit = d.clone();
                    self.mgr.set_discord_client_id(d);
                    self.notice = Some((crate::i18n::ts("Identifiant Deezer remis à sa valeur d'origine.").into(), false));
                }
                ui.label(RichText::new(crate::i18n::tr("ne pas modifier")).italics().color(ORANGE));
            });
            for i in 0..self.client_id_edits.len() {
                let p = self.client_id_edits[i].0;
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr(&format!("Identifiant {} :", p.label())));
                    ui.add(egui::TextEdit::singleline(&mut self.client_id_edits[i].1).desired_width(200.0));
                    if ui.button(crate::i18n::tr("Appliquer")).clicked() {
                        let v = self.client_id_edits[i].1.trim().to_string();
                        if v.bytes().all(|b| b.is_ascii_digit()) {
                            self.mgr.set_discord_client_id_for(p, v.clone());
                            self.notice = Some((
                                if v.is_empty() { crate::i18n::tr(&format!("{} utilise de nouveau l'identifiant principal.", p.label())) } else { crate::i18n::tr(&format!("Identifiant Discord de {} enregistré.", p.label())) },
                                false,
                            ));
                        } else {
                            self.notice = Some((crate::i18n::ts("L'identifiant doit être un nombre (ou vide).").into(), true));
                        }
                    }
                    if ui.button(crate::i18n::tr("Réinitialiser")).on_hover_text(crate::i18n::tr("Remet l'identifiant d'origine")).clicked() {
                        let d = p.default_discord_id().to_string();
                        self.client_id_edits[i].1 = d.clone();
                        self.mgr.set_discord_client_id_for(p, d);
                        self.notice = Some((crate::i18n::tr(&format!("Identifiant {} remis à sa valeur d'origine.", p.label())), false));
                    }
                    ui.label(RichText::new(crate::i18n::tr("ne pas modifier")).italics().color(ORANGE));
                });
            }
            });
            ui.label(crate::i18n::tr("Affichage du statut, par plateforme :"));
            for p in crate::config::Platform::ALL {
                let cur = self.mgr.settings().activity_type_for(p);
                let mut t = cur;
                let name = |t: u8| match t {
                    0 => crate::i18n::ts("Joue à (Playing)"),
                    3 => crate::i18n::ts("Regarde (Watching)"),
                    _ => crate::i18n::ts("Écoute (Listening)"),
                };
                ui.horizontal(|ui| {
                    ui.add_sized([90.0, 20.0], egui::Label::new(p.label()));
                    egui::ComboBox::from_id_salt(("acttype", p.id())).selected_text(name(t)).show_ui(ui, |ui| {
                        for v in [2u8, 0, 3] {
                            ui.selectable_value(&mut t, v, name(v));
                        }
                    });
                });
                if t != cur {
                    self.mgr.set_activity_type_for(p, t);
                }
            }
            self.discord_lines_ui(ui);
            let mut paused = self.mgr.settings().discord_show_paused;
            if ui
                .checkbox(&mut paused, crate::i18n::tr("Pendant une pause, garder le statut (« en pause ») au lieu de le retirer"))
                .on_hover_text(crate::i18n::tr("Désactivé : le statut disparaît 5 secondes après la pause."))
                .changed()
            {
                self.mgr.set_discord_show_paused(paused);
            }
        }
    }

    /// Texte de chaque ligne du statut Discord, avec variables (dont les paroles en direct) et aperçu.
    fn discord_lines_ui(&mut self, ui: &mut egui::Ui) {
        use crate::discord::template::{self, Values};
        ui.add_space(6.0);
        ui.label(RichText::new(crate::i18n::tr("Texte du statut")).strong());
        let cur = self.mgr.settings().discord_lines;
        let mut lines = cur.clone();
        let labels = [crate::i18n::ts("Ligne 1"), crate::i18n::ts("Ligne 2"), crate::i18n::ts("Info-bulle de la pochette")];
        for (i, label) in labels.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.add_sized([150.0, 20.0], egui::Label::new(*label));
                let text = match i {
                    0 => &mut lines.details,
                    1 => &mut lines.state,
                    _ => &mut lines.tooltip,
                };
                let r = ui.add(egui::TextEdit::singleline(text).desired_width(280.0).char_limit(template::MAX_LEN));
                if r.has_focus() || r.clicked() {
                    self.lines_focus = i;
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::tr("Ajouter :"));
            for t in template::TOKENS {
                let tag = format!("{{{t}}}");
                let hint = if t == "lyric" { crate::i18n::ts("La parole chantée en ce moment (active la fonctionnalité Paroles)") } else { crate::i18n::ts("Insère cette variable dans la ligne choisie") };
                if ui.small_button(&tag).on_hover_text(hint).clicked() {
                    match self.lines_focus {
                        0 => lines.details.push_str(&tag),
                        1 => lines.state.push_str(&tag),
                        _ => lines.tooltip.push_str(&tag),
                    }
                }
            }
            if ui.small_button(crate::i18n::tr("Rétablir")).on_hover_text(crate::i18n::tr("Remet les textes d'origine")).clicked() {
                lines = Default::default();
            }
        });
        ui.checkbox(&mut lines.lyric_ahead, crate::i18n::tr("Afficher aussi la ligne suivante des paroles"))
            .on_hover_text(crate::i18n::tr("Discord n'accepte qu'environ 5 mises à jour par 20 secondes : le statut ne peut donc pas suivre chaque ligne. En ajoutant la ligne suivante (« ligne ⏵ suivante »), chaque mise à jour couvre deux lignes et le statut reste juste entre deux envois."));
        if lines != cur {
            self.mgr.set_discord_lines(lines.clone());
        }
        // Aperçu : le morceau en cours, ou un exemple.
        let v = self.mgr.hub.view();
        let get = |k: &str| v.state.as_ref().and_then(|s| s.get(k)).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let (title, artist, album) = if v.state.is_some() { (get("title"), get("artist"), get("album")) } else { (crate::i18n::ts("Titre du morceau").into(), crate::i18n::ts("Artiste").into(), crate::i18n::ts("Album").into()) };
        let service = v.platform.label();
        let lyric = if lines.uses_lyric() {
            v.state
                .as_ref()
                .and_then(|s| {
                    let (k, l) = v.lyrics.as_ref()?;
                    (crate::lyrics::track_key(s)?.0 == *k).then(|| crate::lyrics::shown_at(l, s.get("position").and_then(|p| p.as_f64()).unwrap_or(0.0) + 0.15))
                })
                .unwrap_or_else(|| if v.state.is_none() { crate::i18n::ts("Les paroles défilent ici").into() } else { String::new() })
        } else {
            String::new()
        };
        let (d, st, tip) = lines.render(&Values { title: &title, artist: &artist, album: &album, service, lyric: &lyric });
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::tr("Aperçu")).small().weak());
            ui.label(RichText::new(d).strong());
            ui.label(st);
            ui.label(RichText::new(crate::i18n::tr(&format!("Pochette : {tip}"))).small().weak());
        });
        ui.add_space(6.0);
    }

    /// Apparence de l'application elle-même.
    /// Raccourcis clavier globaux : un par action, vides par défaut. Cliquer sur « Définir » puis appuyer sur la combinaison.
    fn hotkey_settings(&mut self, ui: &mut egui::Ui) {
        use crate::hotkeys::{Combo, HotkeyState, MOD_ALT, MOD_CTRL, MOD_SHIFT};
        self.hk_seen = true;
        // Saisie en cours : on lit la prochaine combinaison pressée.
        if let Some(id) = self.hk_capture.clone() {
            self.mgr.hotkeys.set_paused(true);
            let events = ui.ctx().input(|i| i.events.clone());
            for ev in events {
                if let egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } = ev {
                    if key == egui::Key::Escape {
                        self.hk_capture = None;
                        break;
                    }
                    let mut mods = 0u8;
                    if modifiers.ctrl {
                        mods |= MOD_CTRL;
                    }
                    if modifiers.alt {
                        mods |= MOD_ALT;
                    }
                    if modifiers.shift {
                        mods |= MOD_SHIFT;
                    }
                    match Combo::new(mods, key.name()) {
                        Some(c) => {
                            self.hk_capture = None;
                            self.mgr.hotkeys.set_paused(false);
                            self.mgr.set_hotkey(&id, Some(c));
                        }
                        None => {
                            self.notice = Some((crate::i18n::ts("Ajoute Ctrl ou Alt à la touche (ou utilise une touche F1–F24), ou essaie une autre touche.").into(), true));
                        }
                    }
                    break;
                }
            }
            if self.hk_capture.is_none() {
                self.mgr.hotkeys.set_paused(false);
            }
            ui.ctx().request_repaint();
        }
        let st = self.mgr.settings();
        let status = self.mgr.hotkeys.status();
        card(ui, |ui| {
            kit::section(ui, kit::lc::KEYBOARD, &crate::i18n::tr("Raccourcis clavier"));
            let mut step = st.hotkey_volume_step as i32;
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Pas du volume :"));
                if ui.add(egui::Slider::new(&mut step, 1..=25).suffix(" %")).changed() {
                    self.mgr.set_hotkey_volume_step(step as u8);
                }
            });
            let all = crate::hotkeys::actions();
            let mut groups: Vec<&str> = Vec::new();
            for a in &all {
                if !groups.contains(&a.group) {
                    groups.push(a.group);
                }
            }
            for g in groups {
                let assigned = all.iter().filter(|a| a.group == g && st.hotkeys.contains_key(&a.id)).count();
                let open_now = self.hk_capture.as_ref().is_some_and(|c| all.iter().any(|a| a.group == g && a.id == *c));
                let mut h = egui::CollapsingHeader::new(RichText::new(format!("{}  ({assigned} {})", crate::i18n::tr(g), crate::i18n::tr(if assigned > 1 { "définis" } else { "défini" }))).strong())
                    .id_salt(("hkgroup", g));
                if open_now {
                    h = h.open(Some(true));
                }
                h.show(ui, |ui| {
                    egui::Grid::new(("hkgrid", g)).num_columns(4).spacing([12.0, 6.0]).show(ui, |ui| {
                        for a in all.iter().filter(|a| a.group == g) {
                            ui.label(crate::i18n::tr(a.label.as_str()));
                            let capturing = self.hk_capture.as_deref() == Some(a.id.as_str());
                            let cur = st.hotkeys.get(&a.id).cloned();
                            let text = if capturing {
                                crate::i18n::ts("Appuie sur la combinaison…").to_string()
                            } else {
                                cur.clone().unwrap_or_else(|| "—".into())
                            };
                            ui.label(RichText::new(text).monospace().color(if capturing { ORANGE } else { TEXT_DIM }));
                            ui.horizontal(|ui| {
                                if ui.button(if capturing { crate::i18n::ts("Annuler") } else { crate::i18n::ts("Définir") }).clicked() {
                                    if capturing {
                                        self.hk_capture = None;
                                        self.mgr.hotkeys.set_paused(false);
                                    } else {
                                        self.hk_capture = Some(a.id.clone());
                                    }
                                }
                                if cur.is_some() && ui.button(crate::i18n::tr("Effacer")).clicked() {
                                    self.mgr.set_hotkey(&a.id, None);
                                }
                            });
                            match status.get(&a.id) {
                                Some(HotkeyState::Failed(why)) => {
                                    ui.horizontal(|ui| {
                                        icons::show(ui, icons::Icon::Warn, 13.0, RED);
                                        ui.label(RichText::new(crate::i18n::tr(why)).small().color(RED));
                                    })
                                    .response
                                }
                                _ => ui.label(""),
                            };
                            ui.end_row();
                        }
                    });
                });
            }
        });
    }

    fn theme_settings(&mut self, ui: &mut egui::Ui) {
        let s = self.mgr.settings();
        card(ui, |ui| {
            kit::section(ui, kit::lc::PALETTE, &crate::i18n::tr("Apparence de l'application"));
            use crate::config::ColorMode;
            let mut n = (s.theme_mode, s.theme_color, s.theme_hue, s.theme_color2, s.theme_hue2, s.theme_gradient_dir);
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Type de couleur :"));
                egui::ComboBox::from_id_salt("theme-color-mode").selected_text(n.0.label()).show_ui(ui, |ui| {
                    for m in [ColorMode::Solid, ColorMode::Gradient, ColorMode::Cover] {
                        ui.selectable_value(&mut n.0, m, m.label());
                    }
                });
            });
            match n.0 {
                ColorMode::Gradient => {
                    ui.label(crate::i18n::tr("Couleur 1 :"));
                    (n.1, n.2) = color_picker(ui, "theme", n.1, n.2);
                    ui.label(crate::i18n::tr("Couleur 2 :"));
                    (n.3, n.4) = color_picker(ui, "theme2", n.3, n.4);
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Sens du dégradé :"));
                        egui::ComboBox::from_id_salt("theme-grad-dir").selected_text(n.5.label()).show_ui(ui, |ui| {
                            for d in crate::config::GradientDir::ALL {
                                ui.selectable_value(&mut n.5, d, d.label());
                            }
                        });
                    });
                }
                ColorMode::Cover => {
                    ui.label(crate::i18n::tr("Couleur de secours :"));
                    (n.1, n.2) = color_picker(ui, "theme", n.1, n.2);
                }
                _ => {
                    ui.label(crate::i18n::tr("Couleur :"));
                    (n.1, n.2) = color_picker(ui, "theme", n.1, n.2);
                }
            }
            let mut blur = s.theme_blur;
            ui.checkbox(&mut blur, crate::i18n::tr("Fond flou de la pochette")).on_hover_text(crate::i18n::tr("La pochette en cours, agrandie, floue et assombrie, derrière la fenêtre."));
            if blur != s.theme_blur {
                self.mgr.update_overlay(|s| s.theme_blur = blur);
            }
            if n != (s.theme_mode, s.theme_color, s.theme_hue, s.theme_color2, s.theme_hue2, s.theme_gradient_dir) {
                self.mgr.update_overlay(|s| {
                    (s.theme_mode, s.theme_color, s.theme_hue, s.theme_color2, s.theme_hue2, s.theme_gradient_dir) = n;
                });
            }
        });
    }

    /// Réglages du panneau de la barre des tâches : côté, distance au bord, ligne de progression.
    fn taskbar_settings(&mut self, ui: &mut egui::Ui) {
        use crate::config::TaskbarSide;
        let s = self.mgr.settings();
        let mut n = s.taskbar.clone();
        {
            if s.taskbar_enabled && self.taskbar.hidden_reason() == taskbar::Hidden::NoRoom {
                ui.label(
                    RichText::new(crate::i18n::tr("Pas assez de place dans la barre des tâches, même en réduisant le panneau : ferme ou regroupe quelques icônes, ou réduis la distance au bord."))
                        .color(ORANGE),
                );
            }
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Côté :"));
                ui.selectable_value(&mut n.side, TaskbarSide::Left, crate::i18n::ts("Gauche"));
                ui.selectable_value(&mut n.side, TaskbarSide::Right, crate::i18n::ts("Droite (avant la zone de notification)"));
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Distance au bord :"));
                ui.add(egui::DragValue::new(&mut n.offset).range(0..=1500).suffix(" px"));
            });
            ui.checkbox(&mut n.show_progress, crate::i18n::tr("Ligne de progression sous le panneau"));
            ui.horizontal(|ui| {
                ui.checkbox(&mut n.show_visualizer, crate::i18n::tr("Visualiseur audio")).on_hover_text(crate::i18n::tr("Animation à droite des boutons, d'après le son que joue l'ordinateur. Aussi dans le menu de l'icône de notification."));
                if n.show_visualizer {
                    viz_style_picker(ui, "viz-taskbar", &mut n.visualizer_style);
                }
            });
        }
        if n != s.taskbar {
            self.mgr.update_overlay(|st| st.taskbar = n.clone());
        }
    }

    /// Réglages de l'overlay Windows : les mêmes que ceux de l'overlay Minecraft. Les curseurs n'enregistrent qu'au relâchement.
    fn overlay_settings(&mut self, ui: &mut egui::Ui, view: &View) {
        use crate::config::{OverlayPosition, OverlayStyle};
        let s = self.mgr.settings();
        let o = s.overlay.clone();
        {
            let mut n = o.clone();
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Style :"));
                egui::ComboBox::from_id_salt("ov-style").selected_text(n.style.label()).show_ui(ui, |ui| {
                    for st in OverlayStyle::ALL {
                        ui.selectable_value(&mut n.style, st, st.label());
                    }
                });
                ui.add_space(12.0);
                ui.label(crate::i18n::tr("Position :"));
                egui::ComboBox::from_id_salt("ov-pos").selected_text(n.position.label()).show_ui(ui, |ui| {
                    for p in OverlayPosition::ALL {
                        ui.selectable_value(&mut n.position, p, p.label());
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Type de couleur :"));
                egui::ComboBox::from_id_salt("ov-color-mode").selected_text(n.color_mode.label()).show_ui(ui, |ui| {
                    for m in crate::config::ColorMode::ALL {
                        ui.selectable_value(&mut n.color_mode, m, m.label());
                    }
                });
            });
            match n.color_mode {
                crate::config::ColorMode::Solid => {
                    ui.label(crate::i18n::tr("Couleur :"));
                    let (c, h) = color_picker(ui, "overlay", n.color, n.custom_hue);
                    n.color = c;
                    n.custom_hue = h;
                }
                crate::config::ColorMode::Gradient => {
                    ui.label(crate::i18n::tr("Couleur 1 :"));
                    let (c, h) = color_picker(ui, "overlay", n.color, n.custom_hue);
                    n.color = c;
                    n.custom_hue = h;
                    ui.label(crate::i18n::tr("Couleur 2 :"));
                    let (c, h) = color_picker(ui, "overlay2", n.color2, n.custom_hue2);
                    n.color2 = c;
                    n.custom_hue2 = h;
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Sens du dégradé :"));
                        egui::ComboBox::from_id_salt("ov-grad-dir").selected_text(n.gradient_dir.label()).show_ui(ui, |ui| {
                            for d in crate::config::GradientDir::ALL {
                                ui.selectable_value(&mut n.gradient_dir, d, d.label());
                            }
                        });
                    });
                    ui.label(RichText::new(match n.gradient_dir {
                        crate::config::GradientDir::Vertical => crate::i18n::ts("La couleur 1 est en haut, la couleur 2 en bas."),
                        crate::config::GradientDir::Horizontal => crate::i18n::ts("La couleur 1 est à gauche, la couleur 2 à droite."),
                    }).size(12.5).color(TEXT_DIM));
                }
                crate::config::ColorMode::Cover => {
                    ui.label(crate::i18n::tr("Couleur de secours :"));
                    let (c, h) = color_picker(ui, "overlay", n.color, n.custom_hue);
                    n.color = c;
                    n.custom_hue = h;
                }
                crate::config::ColorMode::Rainbow => {
                    ui.label(RichText::new(crate::i18n::tr("Arc-en-ciel qui tourne (immobile si les animations sont désactivées).")).size(12.5).color(TEXT_DIM));
                }
            }
            if let Some(v) = commit_slider(ui, crate::i18n::ts("Taille :"), "ov-scale", n.scale, 0.6..=2.0) {
                n.scale = v;
            }
            if let Some(v) = commit_slider(ui, crate::i18n::ts("Opacité :"), "ov-opacity", n.opacity, 0.2..=1.0) {
                n.opacity = v;
            }
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Police :"));
                let fonts = fonts::installed();
                let shown = if n.font.is_empty() { crate::i18n::ts("Police par défaut").to_string() } else { n.font.clone() };
                egui::ComboBox::from_id_salt("ov-font").width(220.0).selected_text(shown).show_ui(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        ui.selectable_value(&mut n.font, String::new(), crate::i18n::ts("Police par défaut"));
                        for f in fonts {
                            ui.selectable_value(&mut n.font, f.family.clone(), &f.family);
                        }
                    });
                });
                if ui.add_enabled(!n.font.is_empty(), egui::Button::new(crate::i18n::tr("Réinitialiser la police"))).clicked() {
                    n.font = String::new();
                }
            });
            if !n.font.is_empty() && !fonts::installed().iter().any(|f| f.family.eq_ignore_ascii_case(&n.font)) {
                ui.label(RichText::new(crate::i18n::tr("Cette police n'est plus installée : la police par défaut est utilisée.")).size(12.5).color(TEXT_DIM));
            }
            ui.add_space(2.0);
            egui::Grid::new("ov-checks").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                ui.checkbox(&mut n.animations, crate::i18n::tr("Animations"));
                ui.checkbox(&mut n.only_when_playing, crate::i18n::tr("Seulement pendant la lecture"));
                ui.end_row();
                ui.checkbox(&mut n.show_cover, crate::i18n::tr("Pochette"));
                ui.checkbox(&mut n.show_title, crate::i18n::tr("Titre"));
                ui.end_row();
                ui.checkbox(&mut n.show_artist, crate::i18n::tr("Artiste"));
                ui.checkbox(&mut n.show_album, crate::i18n::tr("Album"));
                ui.end_row();
                ui.checkbox(&mut n.show_progress, crate::i18n::tr("Barre de progression"));
                ui.checkbox(&mut n.show_buttons, crate::i18n::tr("Boutons"));
                ui.end_row();
                ui.checkbox(&mut n.show_service, crate::i18n::tr("Nom du service"));
                ui.checkbox(&mut n.clickable, crate::i18n::tr("Overlay cliquable"));
                ui.end_row();
                ui.checkbox(&mut n.show_lyrics, crate::i18n::tr("Paroles"));
                ui.checkbox(&mut n.drag_anywhere, crate::i18n::tr("Déplacer en maintenant le clic gauche"));
                ui.end_row();
                ui.horizontal(|ui| {
                    ui.checkbox(&mut n.show_visualizer, crate::i18n::tr("Visualiseur audio")).on_hover_text(crate::i18n::tr("Animation au bas du panneau (au-dessus des paroles), d'après le son que joue l'ordinateur. Aussi dans le menu de l'icône de notification."));
                    if n.show_visualizer {
                        viz_style_picker(ui, "viz-overlay", &mut n.visualizer_style);
                        ui.checkbox(&mut n.visualizer_on_lyrics, crate::i18n::tr("Sur les paroles")).on_hover_text(crate::i18n::tr("Le visualiseur passe derrière la ligne de paroles au lieu de rester au-dessus."));
                    }
                });
                ui.end_row();
            });
            if n != o {
                self.mgr.update_overlay(|s| s.overlay = n.clone());
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let moving = self.overlay.is_interactive();
                let label = if moving { crate::i18n::ts("Terminer le déplacement") } else { crate::i18n::ts("Déplacer l'overlay") };
                if ui.add_enabled(s.overlay_enabled, egui::Button::new(label)).clicked() {
                    self.overlay.set_interactive(!moving);
                }
                if ui.button(crate::i18n::tr("Réinitialiser la position")).clicked() {
                    self.mgr.update_overlay(|s| {
                        s.overlay.position = OverlayPosition::TopRight;
                        s.overlay.pos_x = 1.0;
                        s.overlay.pos_y = 0.0;
                    });
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new(crate::i18n::tr("Aperçu")).color(TEXT_DIM));
            self.overlay.preview(ui, view, ui.available_width().min(420.0));
        }
    }

    /// Rassemble l'état actuel et écrit le rapport de diagnostic (Bureau, sinon dossier de configuration).
    fn export_report(&self, lines: &[String]) -> Result<std::path::PathBuf, String> {
        let view = self.mgr.hub.view();
        let s = self.mgr.settings();
        let settings_json = serde_json::to_string(&s).map_err(|e| e.to_string())?;
        let dir = self.mgr.dir().to_path_buf();
        let mut status = vec![
            crate::i18n::tr(&format!("Spotify officiel : {:?} (activé : {})", self.mgr.spotify.status(), self.mgr.settings().spotify_official)),
            crate::i18n::tr(&format!("Overlay stream : {:?}", self.mgr.stream_status())),
            crate::i18n::tr(&format!("Extensions connectées : {} (version {:?} ; livrée : {})", view.status.extensions, view.status.extension_version, crate::extension_pack::bundled_version())),
            crate::i18n::tr(&format!("Mods Minecraft connectés : {}", view.status.mods)),
            crate::i18n::tr(&format!("Stream Deck connectés : {}", view.status.decks)),
            crate::i18n::tr(&format!("Discord connecté : {}", view.status.discord)),
            crate::i18n::tr(&format!("Source en cours : {:?} ; plateformes actives : {:?}", view.platform, view.active)),
            crate::i18n::tr(&format!("Services démarrés : {}", view.flags.running)),
            crate::i18n::tr(&format!("Port du pont : {:?}", self.mgr.bound_port())),
            crate::i18n::tr(&format!("Musique reçue : {}", view.state.is_some())),
            crate::i18n::tr(&format!("Mises à jour : {:?}", self.mgr.updater.status())),
        ];
        if let Some(e) = &view.bridge_error {
            status.push(crate::i18n::tr(&format!("Erreur du pont : {e}")));
        }
        let startup = std::fs::read_to_string(dir.join("startup.log")).unwrap_or_default();
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).ok();
        let text = crate::report::build(&crate::report::Inputs {
            version: crate::update::CURRENT_VERSION,
            settings_json: &settings_json,
            status,
            app_log: lines,
            startup_log: &startup,
            home: home.as_deref(),
        });
        let target = crate::report::target_dir(home.as_deref(), &dir);
        crate::report::write(&target, &text).map_err(|e| crate::i18n::tr(&format!("écriture dans {} : {e}", target.display())))
    }

    fn log(&mut self, ui: &mut egui::Ui) {
        title(ui, crate::i18n::ts("Journal"));
        let lines = self.logs.lines();
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Copier le journal")).clicked() {
                ui.ctx().copy_text(lines.iter().map(|l| crate::logbuf::localize(l)).collect::<Vec<_>>().join("\n"));
            }
            if ui.button(crate::i18n::tr("Exporter un rapport")).on_hover_text(crate::i18n::tr("Crée un fichier avec la version, les réglages (sans jeton), l'état, le journal et startup.log, à m'envoyer en cas de problème")).clicked() {
                self.notice = Some(match self.export_report(&lines) {
                    Ok(p) => {
                        ui.ctx().copy_text(p.display().to_string());
                        (crate::i18n::tr(&format!("Rapport créé : {} (chemin copié). Envoie ce fichier pour le diagnostic.", p.display())), false)
                    }
                    Err(e) => (crate::i18n::tr(&format!("Rapport impossible : {e}")), true),
                });
            }
        });
        card(ui, |ui| {
            egui::ScrollArea::vertical().stick_to_bottom(true).max_height(ui.available_height().max(300.0)).show(ui, |ui| {
                for l in &lines {
                    // enlève l'horodatage détaillé pour la lisibilité
                    ui.label(RichText::new(crate::logbuf::localize(l)).monospace().size(11.5).color(TEXT_DIM));
                }
                if lines.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr("(vide)")).color(TEXT_DIM));
                }
            });
        });
    }
}

/// Poignée native (HWND sous Windows) de la fenêtre principale ; `None` ailleurs.
fn native_window_handle(cc: &eframe::CreationContext<'_>) -> Option<usize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as usize),
        _ => None,
    }
}

const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

fn load_logo(ctx: &egui::Context) -> egui::TextureHandle {
    let img = image::load_from_memory(LOGO_PNG).expect("logo intégré").to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR)
}

fn window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(LOGO_PNG).ok()?.to_rgba8();
    Some(egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

/// Rendu wgpu avec fenêtres réellement transparentes. Sous Windows, wgpu crée par défaut une chaîne d'échange DXGI liée à la
/// fenêtre (mode « Opaque » seulement) : le fond transparent de l'overlay devient noir et l'opacité ne fait qu'assombrir.
/// Avec DirectX 12 + DirectComposition (« visual »), le mode de composition avec transparence est disponible.
#[cfg_attr(not(windows), allow(dead_code))]
fn transparent_wgpu() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
    setup.instance_descriptor.backend_options.dx12.presentation_system = eframe::wgpu::Dx12SwapchainKind::DxgiFromVisual;
    WgpuConfiguration { wgpu_setup: WgpuSetup::CreateNew(setup), ..Default::default() }
}

pub fn run(mgr: Arc<Manager>, rt: tokio::runtime::Handle, logs: LogBuf, start_minimized: bool) -> Result<(), eframe::Error> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Music Compagnon")
        .with_inner_size([960.0, 720.0])
        .with_min_inner_size([760.0, 520.0])
        .with_transparent(true); // requis pour que la fenêtre de l'overlay puisse être transparente (rendu wgpu)
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let launch = |options: eframe::NativeOptions| {
        let (mgr, rt, logs) = (mgr.clone(), rt.clone(), logs.clone());
        eframe::run_native("Music Compagnon", options, Box::new(move |cc| Ok(Box::new(GuiApp::new(cc, mgr, rt, logs, start_minimized)))))
    };
    if cfg!(windows) {
        let options = eframe::NativeOptions { viewport: viewport.clone(), wgpu_options: transparent_wgpu(), ..Default::default() };
        match launch(options) {
            Err(e) => tracing::warn!("rendu DirectX 12 transparent indisponible ({e}) : rendu par défaut (l'overlay ne sera pas transparent)"),
            ok => return ok,
        }
    }
    launch(eframe::NativeOptions { viewport, ..Default::default() })
}

/// Liste de choix du style du visualiseur.
fn viz_style_picker(ui: &mut egui::Ui, id: &str, style: &mut crate::config::VizStyle) {
    egui::ComboBox::from_id_salt(id).selected_text(style.label()).show_ui(ui, |ui| {
        for s in crate::config::VizStyle::ALL {
            ui.selectable_value(style, s, s.label());
        }
    });
}
