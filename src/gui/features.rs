//! Page « Fonctionnalités » : un tableau de cartes rangées par famille, puis une page de réglages par fonctionnalité.
//! Un réglage secondaire n'apparaît que lorsque son réglage principal est activé.

use super::*;
use crate::config::{FlyoutPosition, TaskbarConfig, TaskbarSide, VizStyle, WheelVolume};
use kit::lc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FeaturePage {
    Widget,
    Visualizer,
    Flyout,
    NextUp,
    Overlay,
    Stream,
    Discord,
    Minecraft,
    Phone,
}

const GROUPS: [(&str, &[FeaturePage]); 3] = [
    ("Barre des tâches Windows", &[FeaturePage::Widget, FeaturePage::Visualizer, FeaturePage::Flyout, FeaturePage::NextUp]),
    ("Affichage", &[FeaturePage::Overlay, FeaturePage::Stream]),
    ("Discord, jeux et téléphone", &[FeaturePage::Discord, FeaturePage::Minecraft, FeaturePage::Phone]),
];

impl FeaturePage {
    fn title(self) -> &'static str {
        match self {
            FeaturePage::Widget => crate::i18n::ts("Panneau"),
            FeaturePage::Visualizer => crate::i18n::ts("Visualiseur audio"),
            FeaturePage::Flyout => crate::i18n::ts("Menu déroulant"),
            FeaturePage::NextUp => crate::i18n::ts("Volet « À suivre »"),
            FeaturePage::Overlay => crate::i18n::ts("Overlay musical"),
            FeaturePage::Stream => crate::i18n::ts("Stream (OBS)"),
            FeaturePage::Discord => "Discord",
            FeaturePage::Minecraft => "Minecraft",
            FeaturePage::Phone => "PhoneBox",
        }
    }

    fn icon(self) -> char {
        match self {
            FeaturePage::Widget => lc::TASKBAR,
            FeaturePage::Visualizer => lc::WAVES,
            FeaturePage::Flyout => lc::FLYOUT,
            FeaturePage::NextUp => lc::NEXT_UP,
            FeaturePage::Overlay => lc::OVERLAY,
            FeaturePage::Stream => lc::CAST,
            FeaturePage::Discord => lc::BOT, // remplacée par le logo Discord
            FeaturePage::Minecraft => lc::CUBE,
            FeaturePage::Phone => lc::PHONE,
        }
    }
}

fn state_chip(on: bool) -> Chip {
    if on {
        Chip { color: GREEN, label: crate::i18n::ts("Activé"), detail: "" }
    } else {
        Chip { color: GREY, label: crate::i18n::ts("Désactivé"), detail: "" }
    }
}

/// Une carte du tableau : icône, nom, état, chevron. Toute la carte est cliquable.
fn tile(ui: &mut egui::Ui, page: FeaturePage, chip: &Chip, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 68.0), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, page.title()));
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(12), card_bg().lerp_to_gamma(Color32::from_white_alpha(26), hover * 0.5));
    if resp.has_focus() {
        p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
    }
    let badge = egui::Rect::from_center_size(egui::pos2(rect.left() + 34.0, rect.center().y), Vec2::splat(40.0));
    p.rect_filled(badge, CornerRadius::same(11), accent().gamma_multiply(0.22));
    if page == FeaturePage::Discord {
        let tex = icons::texture(ui.ctx(), icons::Icon::Discord);
        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        p.image(tex.id(), badge.shrink(9.0), uv, accent());
    } else {
        kit::paint_icon(p, badge.center(), page.icon(), 20.0, accent());
    }
    let p = ui.painter();
    let text_w = (width - 62.0 - 30.0).max(20.0);
    let elided = |text: &str, font: FontId, color: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
        p.layout_job(job)
    };
    let x = rect.left() + 64.0;
    p.galley(egui::pos2(x, rect.center().y - 20.0), elided(page.title(), kit::bold(15.0), Color32::WHITE), Color32::WHITE);
    p.circle_filled(egui::pos2(x + 4.0, rect.center().y + 11.0), 4.0, chip.color);
    p.galley(egui::pos2(x + 13.0, rect.center().y + 2.0), elided(chip.label, FontId::proportional(13.0), TEXT_DIM), TEXT_DIM);
    kit::paint_icon(p, egui::pos2(rect.right() - 18.0, rect.center().y), lc::CHEVRON_RIGHT, 18.0, TEXT_DIM);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn slider_row(ui: &mut egui::Ui, label: &str, slider: egui::Slider<'_>) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.add(slider));
    });
}

fn sub(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.indent(id, add);
}

fn group(ui: &mut egui::Ui, icon: char, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    card(ui, |ui| {
        kit::section(ui, icon, name);
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 10.0;
        add(ui);
    });
}

fn position_label(p: FlyoutPosition) -> &'static str {
    match p {
        FlyoutPosition::Panel => crate::i18n::ts("Au-dessus du panneau"),
        FlyoutPosition::BottomLeft => crate::i18n::ts("Bas gauche"),
        FlyoutPosition::BottomCenter => crate::i18n::ts("Bas milieu"),
        FlyoutPosition::BottomRight => crate::i18n::ts("Bas droit"),
        FlyoutPosition::TopLeft => crate::i18n::ts("Haut gauche"),
        FlyoutPosition::TopCenter => crate::i18n::ts("Haut milieu"),
        FlyoutPosition::TopRight => crate::i18n::ts("Haut droit"),
    }
}

impl GuiApp {
    pub(super) fn features(&mut self, ui: &mut egui::Ui, view: &View) {
        match self.feature_page {
            None => self.features_home(ui, view),
            Some(page) => self.feature_detail(ui, view, page),
        }
    }

    fn features_home(&mut self, ui: &mut egui::Ui, view: &View) {
        title(ui, crate::i18n::ts("Fonctionnalités"));
        let columns = if ui.available_width() >= 500.0 { 2 } else { 1 };
        let gap = 10.0;
        for (name, pages) in GROUPS {
            ui.label(kit::heading(crate::i18n::ts(name), 14.0).color(TEXT_DIM));
            let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
            for row in pages.chunks(columns) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &page in row {
                        let chip = self.feature_chip(view, page);
                        if tile(ui, page, &chip, width) {
                            self.feature_page = Some(page);
                        }
                    }
                });
            }
            ui.add_space(10.0);
        }
    }

    fn feature_chip(&self, view: &View, page: FeaturePage) -> Chip {
        let s = self.mgr.settings();
        let stopped = || Chip { color: GREY, label: crate::i18n::ts("Services arrêtés"), detail: "" };
        let failed = || Chip { color: RED, label: crate::i18n::ts("Erreur (voir ci-dessous)"), detail: "" };
        let playing = overlay::now_playing(view).is_some();
        match page {
            FeaturePage::Discord => discord_chip(view),
            FeaturePage::Minecraft => minecraft_chip(view),
            FeaturePage::Visualizer => state_chip(s.taskbar_enabled && s.taskbar.show_visualizer),
            FeaturePage::Flyout => state_chip(s.taskbar_enabled && s.taskbar.flyout),
            FeaturePage::NextUp => state_chip(s.taskbar_enabled && s.taskbar.next_up),
            FeaturePage::Overlay if !s.overlay_enabled => state_chip(false),
            FeaturePage::Overlay if self.overlay.is_interactive() => Chip { color: ORANGE, label: crate::i18n::ts("Déplacement en cours"), detail: "" },
            FeaturePage::Overlay if !playing && s.overlay.only_when_playing => Chip { color: GREEN, label: crate::i18n::ts("Prêt (rien en lecture)"), detail: "" },
            FeaturePage::Overlay => Chip { color: GREEN, label: crate::i18n::ts("Affiché"), detail: "" },
            FeaturePage::Widget if !s.taskbar_enabled => state_chip(false),
            FeaturePage::Widget if !view.flags.running => stopped(),
            FeaturePage::Widget if matches!(self.mgr.media_status(), MediaStatus::Failed(_)) => Chip { color: RED, label: crate::i18n::ts("Erreur touches média (voir Journal)"), detail: "" },
            FeaturePage::Widget if self.taskbar.is_shown() => Chip { color: GREEN, label: crate::i18n::ts("Panneau affiché"), detail: "" },
            FeaturePage::Widget if !playing && s.taskbar.hide_without_media => Chip { color: GREEN, label: crate::i18n::ts("Prêt (rien en lecture)"), detail: "" },
            FeaturePage::Widget => {
                let label = match self.taskbar.hidden_reason() {
                    taskbar::Hidden::Fullscreen => crate::i18n::ts("Masqué : plein écran"),
                    taskbar::Hidden::NoRoom => crate::i18n::ts("Masqué : barre trop remplie"),
                    _ => crate::i18n::ts("Masqué : barre introuvable"),
                };
                Chip { color: ORANGE, label, detail: "" }
            }
            FeaturePage::Phone if !s.phonebox_enabled => state_chip(false),
            FeaturePage::Phone if !view.flags.running => stopped(),
            FeaturePage::Phone if self.mgr.phone.lock().is_ok_and(|p| p.link_error.is_some()) => failed(),
            FeaturePage::Phone => state_chip(true),
            FeaturePage::Stream => match self.mgr.stream_status() {
                StreamStatus::On(_) => Chip { color: GREEN, label: crate::i18n::ts("Page disponible"), detail: "" },
                StreamStatus::Failed(_) => failed(),
                StreamStatus::Off if s.stream_enabled && !view.flags.running => stopped(),
                StreamStatus::Off => state_chip(false),
            },
        }
    }

    fn feature_detail(&mut self, ui: &mut egui::Ui, view: &View, page: FeaturePage) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if kit::icon_button(ui, lc::CHEVRON_LEFT, 20.0, 34.0, Color32::WHITE, None, crate::i18n::ts("Fonctionnalités")).clicked() {
                self.feature_page = None;
            }
            ui.label(kit::heading(page.title(), 24.0));
        });
        ui.add_space(10.0);
        let chip = self.feature_chip(view, page);
        let s = self.mgr.settings();
        match page {
            FeaturePage::Discord => self.feature_card(
                ui,
                "Discord Rich Presence",
                crate::i18n::ts("Affiche la musique en cours dans ton statut Discord."),
                s.discord_enabled,
                Some(chip),
                |m, on| m.set_feature(Feature::Discord, on),
                |this, ui| this.discord_settings(ui),
            ),
            FeaturePage::Minecraft => self.feature_row(ui, crate::i18n::ts("Intégration Minecraft"), "", s.minecraft_enabled, Some(chip), |m, on| m.set_feature(Feature::Minecraft, on)),
            FeaturePage::Overlay => self.feature_card(
                ui,
                crate::i18n::ts("Overlay musical permanent"),
                "",
                s.overlay_enabled,
                Some(chip),
                |m, on| m.set_feature(Feature::Overlay, on),
                |this, ui| this.overlay_settings(ui, view),
            ),
            FeaturePage::Stream => self.feature_card(
                ui,
                crate::i18n::ts("Overlay pour les streams (OBS)"),
                crate::i18n::ts("Une page web locale à ajouter comme « Source navigateur » dans OBS ou un autre logiciel de stream."),
                s.stream_enabled,
                Some(chip),
                |m, on| m.set_feature(Feature::Stream, on),
                |this, ui| this.stream_settings(ui),
            ),
            FeaturePage::Phone => {
                self.feature_card(
                    ui,
                    "PhoneBox",
                    crate::i18n::ts("Un vieux téléphone Android commande toute l'application, comme un Stream Deck."),
                    s.phonebox_enabled,
                    Some(chip),
                    |m, on| m.set_phonebox(on),
                    |this, ui| this.phonebox_settings(ui),
                );
                // à l'activation, la page est ajoutée toute seule
                if !s.phonebox_enabled && self.mgr.settings().phonebox_enabled {
                    self.phonebox_connect(ui.ctx());
                }
            }
            FeaturePage::Widget => {
                self.feature_row(ui, crate::i18n::ts("Panneau dans la barre des tâches Windows"), "", s.taskbar_enabled, Some(chip), |m, on| m.set_feature(Feature::Taskbar, on));
                if s.taskbar_enabled {
                    ui.add_space(10.0);
                    self.taskbar_edit(ui, Self::widget_settings);
                }
            }
            FeaturePage::Visualizer | FeaturePage::Flyout | FeaturePage::NextUp => {
                if !s.taskbar_enabled {
                    card(ui, |ui| {
                        ui.label(crate::i18n::tr("Active d'abord le panneau de la barre des tâches."));
                        if ui.button(crate::i18n::tr("Activer le panneau")).clicked() {
                            self.mgr.set_feature(Feature::Taskbar, true);
                        }
                    });
                } else {
                    let body = match page {
                        FeaturePage::Visualizer => Self::visualizer_settings,
                        FeaturePage::Flyout => Self::flyout_settings,
                        _ => Self::next_up_settings,
                    };
                    self.taskbar_edit(ui, body);
                }
            }
        }
    }

    /// Modifie une copie des réglages du panneau ; elle n'est enregistrée qu'une fois la souris relâchée (curseurs).
    fn taskbar_edit(&mut self, ui: &mut egui::Ui, body: fn(&mut Self, &mut egui::Ui, &mut TaskbarConfig)) {
        let saved = self.mgr.settings().taskbar;
        let mut n = self.taskbar_draft.take().unwrap_or_else(|| saved.clone());
        body(self, ui, &mut n);
        if n == saved {
            return;
        }
        if ui.input(|i| i.pointer.any_down()) {
            self.taskbar_draft = Some(n);
        } else {
            self.mgr.update_overlay(|st| st.taskbar = n.sanitized());
        }
    }

    fn widget_settings(&mut self, ui: &mut egui::Ui, n: &mut TaskbarConfig) {
        if self.taskbar.hidden_reason() == taskbar::Hidden::NoRoom {
            ui.label(
                RichText::new(crate::i18n::tr("Pas assez de place dans la barre des tâches, même en réduisant le panneau : ferme ou regroupe quelques icônes, ou réduis la distance au bord."))
                    .color(ORANGE),
            );
        }
        group(ui, lc::MONITOR, crate::i18n::ts("Position"), |ui| {
            let screens = self.taskbar.screens();
            let chosen: Vec<String> = taskbar::select(&screens, &n.monitors).iter().map(|e| e.id.clone()).collect();
            ui.label(crate::i18n::tr("Écran"));
            sub(ui, "tb-screens", |ui| {
                for screen in &screens {
                    let mut on = chosen.contains(&screen.id);
                    if switch_row(ui, &mut on, &screen.label(), "") {
                        let mut next = chosen.clone();
                        next.retain(|id| id != &screen.id);
                        if on {
                            next.push(screen.id.clone());
                        }
                        if !next.is_empty() {
                            n.monitors = next; // il reste toujours au moins un écran
                        }
                    }
                }
                if screens.len() < 2 {
                    ui.label(
                        RichText::new(crate::i18n::tr("Un seul écran a une barre des tâches. Pour les autres : Paramètres Windows → Barre des tâches → afficher sur tous les écrans."))
                            .size(12.5)
                            .color(TEXT_DIM),
                    );
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Côté :"));
                ui.selectable_value(&mut n.side, TaskbarSide::Left, crate::i18n::ts("Gauche"));
                ui.selectable_value(&mut n.side, TaskbarSide::Right, crate::i18n::ts("Droite (avant la zone de notification)"));
            });
            slider_row(ui, &crate::i18n::tr("Distance au bord"), egui::Slider::new(&mut n.offset, 0..=1500).suffix(" px"));
        });
        group(ui, lc::EXPAND, crate::i18n::ts("Affichage et dimensions"), |ui| {
            switch_row(ui, &mut n.hide_without_media, &crate::i18n::tr("Masquer en l'absence de média"), "");
            if n.hide_without_media {
                sub(ui, "tb-hide", |ui| {
                    switch_row(ui, &mut n.pause_icon, &crate::i18n::tr("Icône de pause sur la pochette"), "");
                });
            }
            switch_row(ui, &mut n.auto_size, &crate::i18n::tr("Adapter la taille au titre"), "");
            if n.auto_size {
                sub(ui, "tb-size", |ui| slider_row(ui, &crate::i18n::tr("Largeur maximale"), egui::Slider::new(&mut n.max_width, 220..=600).suffix(" px")));
            }
            switch_row(ui, &mut n.controls, &crate::i18n::tr("Boutons de lecture"), "");
            switch_row(ui, &mut n.acrylic, &crate::i18n::tr("Fond flouté (menu et volet « À suivre »)"), "");
        });
        group(ui, lc::VOLUME, crate::i18n::ts("Volume"), |ui| {
            ui.label(crate::i18n::tr("Molette de la souris sur le panneau"));
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut n.wheel, WheelVolume::Off, crate::i18n::ts("Inactif"));
                ui.selectable_value(&mut n.wheel, WheelVolume::System, crate::i18n::ts("Activé (global)"));
                ui.selectable_value(&mut n.wheel, WheelVolume::Player, crate::i18n::ts("Activé (lecteur)"));
            });
        });
        group(ui, lc::PLAYLIST, crate::i18n::ts("Texte défilant"), |ui| {
            switch_row(ui, &mut n.marquee, &crate::i18n::tr("Faire défiler les textes trop longs"), "");
            if n.marquee {
                sub(ui, "tb-marquee", |ui| slider_row(ui, &crate::i18n::tr("Vitesse"), egui::Slider::new(&mut n.marquee_speed, 5..=100).suffix(" px/s")));
            }
        });
        group(ui, lc::MUSIC, crate::i18n::ts("Progression et lecteur"), |ui| {
            switch_row(ui, &mut n.show_progress, &crate::i18n::tr("Barre de progression"), "");
            switch_row(ui, &mut n.player_icon, &crate::i18n::tr("Icône de la plateforme qui joue"), "");
        });
    }

    fn visualizer_settings(&mut self, ui: &mut egui::Ui, n: &mut TaskbarConfig) {
        group(ui, lc::WAVES, crate::i18n::ts("Visualiseur audio"), |ui| {
            switch_row(ui, &mut n.show_visualizer, &crate::i18n::tr("Activer"), &crate::i18n::tr("Animation d'après le son que joue l'ordinateur. Aussi dans le menu de l'icône de notification."));
            if !n.show_visualizer {
                return;
            }
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Côté du panneau"));
                ui.selectable_value(&mut n.viz_side, TaskbarSide::Left, crate::i18n::ts("Gauche"));
                ui.selectable_value(&mut n.viz_side, TaskbarSide::Right, crate::i18n::ts("Droite"));
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Style :"));
                viz_style_picker(ui, "viz-taskbar", &mut n.visualizer_style);
            });
            slider_row(ui, &crate::i18n::tr("Nombre de barres"), egui::Slider::new(&mut n.viz_bars, 1..=20));
            if matches!(n.visualizer_style, VizStyle::Bars | VizStyle::Blocks) {
                switch_row(ui, &mut n.viz_centered, &crate::i18n::tr("Barres centrées"), "");
            }
            switch_row(ui, &mut n.viz_baseline, &crate::i18n::tr("Ligne quand le volume est nul"), "");
        });
    }

    fn flyout_settings(&mut self, ui: &mut egui::Ui, n: &mut TaskbarConfig) {
        group(ui, lc::FLYOUT, crate::i18n::ts("Menu déroulant"), |ui| {
            switch_row(ui, &mut n.flyout, &crate::i18n::tr("Ouvrir en cliquant sur le panneau"), "");
            if !n.flyout {
                return;
            }
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Position :"));
                egui::ComboBox::from_id_salt("tb-flyout-pos").selected_text(position_label(n.flyout_position)).show_ui(ui, |ui| {
                    for p in FlyoutPosition::ALL {
                        ui.selectable_value(&mut n.flyout_position, p, position_label(p));
                    }
                });
            });
            switch_row(ui, &mut n.flyout_pinned, &crate::i18n::tr("Rester ouvert jusqu'à un clic à l'extérieur"), "");
            if !n.flyout_pinned {
                slider_row(ui, &crate::i18n::tr("Durée d'affichage"), egui::Slider::new(&mut n.flyout_ms, 500..=30_000).step_by(500.0).suffix(" ms"));
            }
            switch_row(ui, &mut n.flyout_shuffle, &crate::i18n::tr("Bouton Aléatoire"), "");
        });
    }

    fn next_up_settings(&mut self, ui: &mut egui::Ui, n: &mut TaskbarConfig) {
        group(ui, lc::NEXT_UP, crate::i18n::ts("Volet « À suivre »"), |ui| {
            switch_row(ui, &mut n.next_up, &crate::i18n::tr("Afficher à chaque nouveau titre"), "");
            if n.next_up {
                slider_row(ui, &crate::i18n::tr("Durée d'affichage"), egui::Slider::new(&mut n.next_up_ms, 500..=15_000).step_by(500.0).suffix(" ms"));
            }
        });
    }
}
