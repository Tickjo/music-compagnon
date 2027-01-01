//! Style « Studio » : barre d'icônes à gauche et tableau de bord (plateformes, pochette, paroles, lecteur, sorties).

use super::kit::{self, lc};
use super::*;

/// Dessine une barre de progression ; renvoie la position choisie (0..1) quand on clique ou qu'on relâche après avoir glissé.
fn seek_bar(ui: &mut egui::Ui, width: f32, frac: f32, label: &str) -> Option<f32> {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::click_and_drag());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, enabled, label));
    let at = |x: f32| ((x - rect.left()) / rect.width()).clamp(0.0, 1.0);
    let shown = match resp.interact_pointer_pos() {
        Some(p) if resp.dragged() => at(p.x),
        _ => frac.clamp(0.0, 1.0),
    };
    let track = egui::Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 4.0));
    ui.painter().rect_filled(track, CornerRadius::same(2), theme::c32(theme::get().track));
    let x = rect.left() + rect.width() * shown;
    ui.painter().rect_filled(egui::Rect::from_min_max(track.min, egui::pos2(x, track.max.y)), CornerRadius::same(2), accent());
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), if resp.hovered() || resp.dragged() { 7.0 } else { 6.0 }, accent());
    (resp.clicked() || resp.drag_stopped()).then(|| resp.interact_pointer_pos().map(|p| at(p.x))).flatten()
}

/// Entrée de la barre d'icônes.
fn rail_item(ui: &mut egui::Ui, icon: char, tip: &str, selected: bool) -> bool {
    let fill = selected.then(accent);
    let color = if selected { theme::c32(theme::get().on_accent) } else { TEXT_DIM };
    kit::icon_button(ui, icon, 20.0, 42.0, color, fill, tip).clicked()
}

/// Même bouton que `rail_item`, avec une icône en image.
fn rail_image(ui: &mut egui::Ui, icon: icons::Icon, tip: &str, selected: bool) -> bool {
    let fill = selected.then(accent);
    let color = if selected { theme::c32(theme::get().on_accent) } else { TEXT_DIM };
    let resp = kit::icon_button(ui, ' ', 20.0, 42.0, color, fill, tip);
    let tex = icons::texture(ui.ctx(), icon);
    let at = egui::Rect::from_center_size(resp.rect.center(), Vec2::splat(21.0));
    ui.painter().image(tex.id(), at, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), color);
    resp.clicked()
}

/// Petit témoin d'état : point de couleur et nom ; le détail est au survol.
fn status_dot(ui: &mut egui::Ui, name: &str, chip: &Chip) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        dot(ui, chip.color);
        ui.label(RichText::new(name).size(12.0).color(TEXT_DIM));
    })
    .response
    .on_hover_text(format!("{} — {}", chip.label, chip.detail));
}

impl GuiApp {
    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.add(egui::Image::new(&self.logo).fit_to_exact_size(Vec2::splat(34.0))).on_hover_text("Music Compagnon");
            ui.add_space(8.0);
            if rail_item(ui, lc::HOUSE, crate::i18n::ts("Tableau de bord"), self.tab == Tab::Dashboard) {
                self.tab = Tab::Dashboard;
            }
            for (tab, icon, label) in [
                (Tab::Features, lc::BLOCKS, crate::i18n::ts("Fonctionnalités")),
                (Tab::Party, lc::USERS, crate::i18n::ts("Écouter avec des amis")),
                (Tab::Voice, lc::BOT, crate::i18n::ts("Bot Discord")),
                (Tab::History, lc::HISTORY, crate::i18n::ts("Historique")),
            ] {
                // le bot porte le logo Discord, absent de la police d'icônes
                let clicked = if tab == Tab::Voice { rail_image(ui, icons::Icon::Discord, label, self.tab == tab) } else { rail_item(ui, icon, label, self.tab == tab) };
                if clicked {
                    self.tab = tab;
                    self.feature_page = None;
                }
            }
        });
        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for (tab, icon, label) in [
                (Tab::Settings, lc::SETTINGS, crate::i18n::ts("Paramètres")),
                (Tab::Log, lc::LOG, crate::i18n::ts("Journal")),
                (Tab::Tuto, lc::BOOK, crate::i18n::ts("Tuto d'installation")),
            ] {
                if rail_item(ui, icon, label, self.tab == tab) {
                    self.tab = tab;
                }
            }
        });
    }

    pub(super) fn dashboard(&mut self, ui: &mut egui::Ui, view: &View) {
        if let Some(err) = view.bridge_error.clone() {
            Frame::new().fill(Color32::from_rgb(70, 28, 32)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(err).color(Color32::WHITE));
                    if ui.button(crate::i18n::tr("Réessayer")).clicked() {
                        self.mgr.reapply();
                    }
                });
            });
        }
        if !view.flags.running {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    dot(ui, GREY);
                    ui.label(crate::i18n::tr("Services arrêtés"));
                    if ui.button(crate::i18n::tr("Démarrer les services")).clicked() {
                        self.mgr.set_running(true);
                    }
                });
            });
        }
        self.platform_bar(ui, view);
        ui.add_space(4.0);
        self.now_playing(ui, view);
        ui.add_space(8.0);
        self.output_row(ui, view);
        ui.add_space(6.0);
        // Bot Discord : son lecteur (ou la télécommande d'un ami) est aussi sur le tableau de bord.
        if self.global_dash_card(ui) {
            ui.add_space(6.0);
        }
        // « Fichier local » : dossiers de musique (demandés tant qu'il n'y en a pas, puis mémorisés)
        if view.active.contains(&Platform::Local) {
            self.local_dashboard_card(ui);
        }
        self.party_dashboard_card(ui);
    }

    /// Plateformes musicales : on peut en activer plusieurs en même temps (au moins une). Chaque pastille s'active / se désactive
    /// tout de suite, sans redémarrage. La SOURCE affichée partout est la plateforme qui a démarré une lecture en dernier ; elle
    /// est marquée d'un point.
    fn platform_bar(&mut self, ui: &mut egui::Ui, view: &View) {
        let settings = self.mgr.settings();
        let mut refused = false;
        ui.horizontal_wrapped(|ui| {
            Frame::new().fill(card_bg()).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(4)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for c in Choice::ALL {
                        let p = c.platform();
                        let on = c.is_on(&settings);
                        let source = on && view.platform == p && view.active.len() > 1;
                        let text = RichText::new(c.label()).font(kit::bold(12.5)).color(if on { Color32::WHITE } else { TEXT_DIM });
                        let btn = egui::Button::new(text)
                            .fill(if on { theme::c32(theme::get().border) } else { Color32::TRANSPARENT })
                            .min_size(Vec2::new(0.0, 30.0));
                        let mut tip = if on { crate::i18n::ts("Cliquer pour désactiver") } else { crate::i18n::ts("Cliquer pour activer") }.to_string();
                        if source {
                            tip = crate::i18n::tr(&format!("{}  ·  source", c.label()));
                        }
                        let r = ui.add(btn).on_hover_text(tip);
                        if source {
                            ui.painter().circle_filled(egui::pos2(r.rect.right() - 7.0, r.rect.top() + 7.0), 3.0, accent());
                        }
                        if r.clicked() && !self.mgr.set_choice(c, !on) {
                            refused = true;
                        }
                    }
                });
            });
            ui.add_space(6.0);
            status_dot(ui, "Extension", &brave_chip(view));
            let player = if view.platform == Platform::Spotify {
                if view.spotify_app { crate::i18n::ts("Spotify appli") } else { "Spotify web" }
            } else {
                view.platform.label()
            };
            status_dot(ui, player, &player_chip(view));
        });
        if refused {
            self.notice = Some((crate::i18n::tr("Au moins une plateforme doit rester activée."), true));
        }
        if Choice::SpotifyApp.is_on(&self.mgr.settings()) && !self.mgr.spotify.has_account() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tr("Spotify appli : ton compte n'est pas encore relié.")).size(12.5).color(ORANGE));
                if ui.button(crate::i18n::tr("Le configurer")).clicked() {
                    self.tab = Tab::Tuto;
                    self.tuto_page = Some(tuto::TutoPage::Spotify);
                }
            });
        }
    }

    /// Commande envoyée au lecteur ; l'échec est signalé en haut de la page.
    fn player_command(&mut self, result: Result<(), &'static str>) {
        if let Err(e) = result {
            self.notice = Some((crate::i18n::tr(&format!("Commande impossible : {e}")), true));
        }
    }

    fn now_playing(&mut self, ui: &mut egui::Ui, view: &View) {
        let st = view.state.as_ref();
        let text_of = |key: &str| st.and_then(|s| s.get(key)).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let title = text_of("title");
        let artist = text_of("artist");
        let album = text_of("album");
        let width = ui.available_width();
        let side = (ui.clip_rect().height() - 340.0).min(width * 0.42).clamp(160.0, 340.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 36.0;
            match self.cover_tex.as_ref().filter(|_| st.is_some()) {
                Some(t) => {
                    ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(side)).corner_radius(CornerRadius::same(12)));
                }
                None => {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                    ui.painter().rect_filled(rect, CornerRadius::same(12), card_bg());
                    kit::paint_icon(ui.painter(), rect.center(), lc::MUSIC, side * 0.22, TEXT_DIM);
                }
            }
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), side), Layout::top_down(Align::Min), |ui| {
                ui.set_min_height(side);
                if st.is_some() {
                    self.lyrics_panel(ui, view, side - 40.0);
                } else {
                    ui.add_space(side * 0.3);
                    ui.label(kit::heading(crate::i18n::ts("Aucune musique détectée"), 20.0));
                    if view.platform == Platform::Local {
                        ui.label(RichText::new(crate::i18n::tr("Lance une playlist de « Fichier local » pour commencer.")).color(TEXT_DIM));
                    } else if view.platform == Platform::Spotify && view.spotify_app {
                        ui.label(RichText::new(crate::i18n::tr("Lance une musique dans l'application Spotify.")).color(TEXT_DIM));
                    }
                    if view.active.contains(&Platform::Local) && ui.button(crate::i18n::tr("Playlists")).on_hover_text(crate::i18n::tr("Playlists locales : choisis un dossier à lancer")).clicked() {
                        self.overlay.playlists().open(ui.ctx());
                    }
                }
            });
        });
        let Some(st) = st else { return };

        ui.add_space(2.0);
        ui.add(egui::Label::new(kit::heading(if title.is_empty() { "—" } else { &title }, 26.0)).truncate());
        ui.spacing_mut().item_spacing.y = 4.0;
        let sub = [artist, album].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" — ");
        ui.add(egui::Label::new(RichText::new(sub).size(14.0).color(TEXT_DIM)).truncate());
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.y = 8.0;

        let playing = st.get("playing").and_then(|v| v.as_bool()).unwrap_or(false);
        let duration = st.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let pos = crate::state::live_position(st, view.state_age_ms); // la barre avance entre deux mises à jour
        ui.horizontal(|ui| {
            ui.label(RichText::new(fmt_time(pos)).size(11.5).color(TEXT_DIM));
            let frac = if duration > 0.0 { (pos / duration) as f32 } else { 0.0 };
            let w = (ui.available_width() - 48.0).max(80.0);
            if let Some(f) = seek_bar(ui, w, frac, crate::i18n::ts("Position"))
                && duration > 0.0
            {
                let r = self.mgr.hub.command_from_gui(serde_json::json!({ "action": "seek", "seconds": f as f64 * duration }));
                self.player_command(r);
            }
            ui.label(RichText::new(fmt_time(duration)).size(11.5).color(TEXT_DIM));
        });
        self.transport(ui, st, playing);
    }

    /// Commandes de lecture centrées, playlists à gauche, volume à droite.
    fn transport(&mut self, ui: &mut egui::Ui, st: &serde_json::Value, playing: bool) {
        let is_local = st.get("provider").and_then(|v| v.as_str()) == Some("local");
        let volume = st.get("volume").and_then(|v| v.as_f64());
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::hover());
        let white = Color32::WHITE;

        let mut left = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
        if kit::icon_button(&mut left, lc::PLAYLIST, 20.0, 38.0, TEXT_DIM, None, &crate::i18n::tr("Playlists (Deezer ou fichiers locaux) : lire une playlist ou un titre")).clicked() {
            self.overlay.playlists().open(left.ctx());
        }
        if let Some(on) = self.mgr.shuffle_of(st) {
            let color = if on == Some(true) { accent() } else { TEXT_DIM };
            if kit::icon_button(&mut left, lc::SHUFFLE, 18.0, 38.0, color, None, &crate::i18n::tr("Aléatoire")).clicked() {
                let r = self.mgr.toggle_shuffle();
                self.player_command(r);
            }
        }

        // largeur des boutons du centre, pour les placer au milieu
        let mid_w = if is_local { 38.0 * 2.0 + 40.0 * 2.0 + 54.0 + 4.0 * 14.0 } else { 40.0 * 2.0 + 54.0 + 2.0 * 14.0 };
        let mid_rect = egui::Rect::from_center_size(rect.center(), Vec2::new(mid_w, 54.0));
        let mut mid = ui.new_child(egui::UiBuilder::new().max_rect(mid_rect).layout(Layout::left_to_right(Align::Center)));
        mid.spacing_mut().item_spacing.x = 14.0;
        let lv = is_local.then(|| self.mgr.local.view());
        if lv.is_some() {
            mid.add_space(38.0); // en face du bouton répétition : lecture reste au milieu
        }
        if kit::icon_button(&mut mid, lc::SKIP_BACK, 24.0, 40.0, white, None, &crate::i18n::tr("Précédent")).clicked() {
            let r = self.mgr.hub.command_from_gui(serde_json::json!({ "action": "prev" }));
            self.player_command(r);
        }
        let (icon, tip) = if playing { (lc::PAUSE, "Pause") } else { (lc::PLAY, "Lecture") };
        let (play_rect, play) = mid.allocate_exact_size(Vec2::splat(54.0), Sense::click());
        let enabled = mid.is_enabled();
        let tip = crate::i18n::tr(tip);
        play.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &tip));
        mid.painter().circle_filled(play_rect.center(), if play.hovered() { 27.0 } else { 26.0 }, white);
        kit::paint_icon(mid.painter(), play_rect.center(), icon, 22.0, theme::c32(theme::get().bg));
        if play.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            // ordre explicite (play / pause) selon l'état affiché : jamais « inverser » (voir Hub::toggle_from_gui)
            let r = self.mgr.hub.toggle_from_gui();
            self.player_command(r);
        }
        if kit::icon_button(&mut mid, lc::SKIP_FORWARD, 24.0, 40.0, white, None, &crate::i18n::tr("Suivant")).clicked() {
            let r = self.mgr.hub.command_from_gui(serde_json::json!({ "action": "next" }));
            self.player_command(r);
        }
        if let Some(lv) = &lv {
            use crate::voice::queue::Repeat;
            let (icon, rep) = match lv.settings.repeat {
                Repeat::Off => (lc::REPEAT, "Répétition : non"),
                Repeat::All => (lc::REPEAT, "Répétition : la file"),
                Repeat::One => (lc::REPEAT_ONE, "Répétition : le titre"),
            };
            let color = if lv.settings.repeat != Repeat::Off { accent() } else { TEXT_DIM };
            if kit::icon_button(&mut mid, icon, 18.0, 38.0, color, None, &crate::i18n::tr(rep)).clicked() {
                self.mgr.local.set_repeat(lv.settings.repeat.cycle());
            }
        }

        let mut right = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)));
        if let Some(vol) = volume {
            let mut v = vol as f32;
            right.spacing_mut().slider_width = 96.0;
            if right.add(egui::Slider::new(&mut v, 0.0..=1.0).show_value(false)).on_hover_text(crate::i18n::tr("Volume")).drag_stopped() {
                let r = self.mgr.hub.command_from_gui(serde_json::json!({ "action": "volume", "value": v }));
                self.player_command(r);
            }
            right.label(kit::glyph(lc::VOLUME, 18.0).color(TEXT_DIM));
        }
        // fichiers locaux : tous les morceaux au même niveau sonore, comme sur les plateformes de streaming
        if let Some(lv) = &lv {
            let on = lv.settings.normalize;
            let tip = format!("{} — {}", crate::i18n::tr("Volume égalisé"), crate::i18n::tr("Met tous les morceaux au même niveau : aucun n'est beaucoup plus fort qu'un autre"));
            if kit::icon_button(&mut right, lc::BLOCKS, 17.0, 34.0, if on { accent() } else { TEXT_DIM }, None, &tip).clicked() {
                self.mgr.local.set_normalize(!on);
            }
        }
    }

    /// Paroles synchronisées à côté de la pochette : la ligne en cours en grand, les suivantes en retrait, puis les réglages.
    fn lyrics_panel(&mut self, ui: &mut egui::Ui, view: &View, height: f32) {
        let st = view.state.as_ref();
        let lines = st.and_then(|s| {
            let (k, _) = crate::lyrics::track_key(s)?;
            view.lyrics.as_ref().filter(|(lk, _)| *lk == k).map(|(_, l)| l.clone())
        });
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
        let painter = ui.painter().with_clip_rect(rect);
        match lines.filter(|l| !l.is_empty()) {
            Some(lines) => {
                let pos = st.map_or(0.0, |s| crate::state::live_position(s, view.state_age_ms) + 0.15);
                let items = crate::lyrics::with_notes(&lines);
                let now = crate::lyrics::current_item(&items, pos);
                let mut y = rect.top() + 8.0;
                for (i, it) in items.iter().enumerate().skip(now.saturating_sub(1)).take(6) {
                    let current = i == now;
                    let color = if current { Color32::WHITE } else { TEXT_DIM.gamma_multiply(0.6) };
                    let font = kit::bold(if current { 23.0 } else { 18.0 });
                    let text = if it.note { "♫".to_string() } else { it.text.clone() };
                    let galley = painter.layout(text, font, color, rect.width() - 8.0);
                    let h = galley.size().y;
                    painter.galley(egui::pos2(rect.left(), y), galley, color);
                    y += h + 14.0;
                    if y > rect.bottom() {
                        break;
                    }
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(crate::i18n::tr("Paroles en grand")).clicked() {
                    self.big_lyrics.open(ui.ctx());
                }
            }
            None => {
                painter.text(rect.left_center(), Align2::LEFT_CENTER, crate::i18n::ts("Pas de paroles"), kit::bold(18.0), TEXT_DIM.gamma_multiply(0.6));
            }
        }
        if let Some(s) = st {
            self.lyrics_row(ui, s);
        }
    }

    /// Les quatre sorties : un interrupteur chacune, l'état au survol du point.
    fn output_row(&mut self, ui: &mut egui::Ui, view: &View) {
        let s = self.mgr.settings();
        let outputs: [(&str, char, bool, Option<Chip>, Feature); 4] = [
            ("Discord", lc::BOT, s.discord_enabled, Some(discord_chip(view)), Feature::Discord),
            ("Overlay", lc::OVERLAY, s.overlay_enabled, None, Feature::Overlay),
            (crate::i18n::ts("Barre"), lc::TASKBAR, s.taskbar_enabled, None, Feature::Taskbar),
            ("Minecraft", lc::CUBE, s.minecraft_enabled, Some(minecraft_chip(view)), Feature::Minecraft),
        ];
        ui.columns(4, |cols| {
            for (col, (name, icon, on, chip, feature)) in cols.iter_mut().zip(outputs) {
                Frame::new().fill(card_bg()).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(12, 12)).show(col, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(kit::glyph(icon, 18.0).color(Color32::WHITE));
                        ui.label(RichText::new(name).font(kit::bold(13.0)).color(Color32::WHITE));
                        if let Some(c) = &chip
                            && on
                        {
                            dot(ui, c.color);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut v = on;
                            let r = toggle(ui, &mut v);
                            if r.changed() {
                                self.mgr.set_feature(feature, v);
                            }
                            if let Some(c) = &chip {
                                r.on_hover_text(format!("{} — {}", c.label, c.detail));
                            }
                        });
                    });
                });
            }
        });
    }
}
