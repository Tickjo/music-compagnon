use super::draw::{self, Act};
use super::flyout::{self, Cmd};
use super::*;
use eframe::egui::{Color32, Rect};

const BAR: PxRect = PxRect { left: 0, top: 1032, right: 1920, bottom: 1080 };

#[test]
fn left_and_right_placement() {
    let (r, k) = place(BAR, 1700, TaskbarSide::Left, 12, 1.0, 1.0).unwrap();
    assert_eq!((r.left, k), (12, 1.0));
    assert_eq!(r.w(), 290);
    assert_eq!(r.h(), 40);
    assert_eq!(r.top, 1032 + 4);
    let (r, _) = place(BAR, 1700, TaskbarSide::Right, 12, 1.0, 1.0).unwrap();
    assert_eq!(r.right, 1700 - 12);
}

#[test]
fn scales_with_dpi_and_shrinks_in_a_low_bar() {
    // 150 % : barre de 72 px, points → pixels ×1.5, offset ×1.5
    let bar = PxRect { left: 0, top: 1008, right: 2880, bottom: 1080 };
    let (r, k) = place(bar, 2600, TaskbarSide::Left, 10, 1.5, 1.5).unwrap();
    assert_eq!(r.left, 15);
    assert!(k <= 1.0 && r.h() <= bar.h());
    // barre basse (30 px) : le panneau rétrécit sans dépasser
    let low = PxRect { left: 0, top: 1050, right: 1920, bottom: 1080 };
    let (r, k) = place(low, 1700, TaskbarSide::Left, 0, 1.0, 1.0).unwrap();
    assert!(k < 1.0 && r.h() <= 30 && r.top >= low.top && r.bottom <= low.bottom);
}

#[test]
fn flyout_sits_above_the_bar_centered_on_the_panel_and_inside_the_screen() {
    let (panel, _) = place(BAR, 1700, TaskbarSide::Left, 12, 1.0, 1.0).unwrap();
    let f = flyout_place(BAR, panel, 250, 100, 1.0);
    assert_eq!((f.w(), f.h()), (250, 100));
    assert_eq!(f.bottom, BAR.top - FLYOUT_GAP, "juste au-dessus de la barre, jamais dessus");
    assert!(f.left >= BAR.left + FLYOUT_GAP, "ne sort pas de l'écran à gauche");
    let right = PxRect { left: 1700, top: 1036, right: 1990, bottom: 1076 };
    let f = flyout_place(BAR, right, 250, 100, 1.0);
    assert!(f.right <= BAR.right - FLYOUT_GAP, "ne sort pas à droite");
    let mid = PxRect { left: 900, top: 1036, right: 1190, bottom: 1076 };
    let f = flyout_place(BAR, mid, 250, 100, 1.0);
    assert_eq!((f.left + f.right) / 2, 1045, "centré sur le panneau");
}

#[test]
fn panel_shrinks_next_to_the_icons_then_hides_when_there_is_no_room() {
    let px = PxRect { left: 1400, top: 1036, right: 1690, bottom: 1076 };
    let min = 170;
    // icônes loin : inchangé
    assert_eq!(fit_icons(px, TaskbarSide::Right, Some((600, 1100)), 1700, 6, min), Some(px));
    assert_eq!(fit_icons(px, TaskbarSide::Right, None, 1700, 6, min), Some(px));
    // à droite : les icônes mordent sur 50 px → le panneau rétrécit par la gauche, son bord droit ne bouge pas
    let r = fit_icons(px, TaskbarSide::Right, Some((600, 1450)), 1700, 6, min).unwrap();
    assert_eq!((r.left, r.right, r.top, r.bottom), (1456, 1690, 1036, 1076));
    // à droite, encore plus serré : le plus petit possible, sinon masqué
    let r = fit_icons(px, TaskbarSide::Right, Some((600, 1510)), 1700, 6, min).unwrap();
    assert_eq!((r.left, r.right), (1516, 1690));
    assert!(fit_icons(px, TaskbarSide::Right, Some((600, 1580)), 1700, 6, min).is_none(), "110 px : trop petit → masqué");
    // à gauche : les icônes (barre centrée) commencent à 300 → rétrécit avant elles
    let left = PxRect { left: 12, top: 1036, right: 302, bottom: 1076 };
    let r = fit_icons(left, TaskbarSide::Left, Some((300, 1500)), 1700, 6, min).unwrap();
    assert_eq!((r.left, r.right), (12, 294));
    // à gauche, plus la place avant les icônes : il passe APRÈS elles, rétréci si besoin
    let r = fit_icons(left, TaskbarSide::Left, Some((100, 1500)), 1800, 6, min).unwrap();
    assert_eq!((r.left, r.w()), (1506, 290));
    let r = fit_icons(left, TaskbarSide::Left, Some((100, 1500)), 1700, 6, min).unwrap();
    assert_eq!((r.left, r.right), (1506, 1700));
    assert!(fit_icons(left, TaskbarSide::Left, Some((100, 1560)), 1700, 6, min).is_none());
}

#[test]
fn icon_extent_spans_all_buttons_and_ignores_empty_ones() {
    assert_eq!(icon_extent([(600, 650), (700, 750), (650, 700)]), Some((600, 750)));
    assert_eq!(icon_extent([(5, 5), (0, 0)]), None);
    assert_eq!(icon_extent([(5, 5), (100, 140)]), Some((100, 140)));
    assert_eq!(icon_extent([]), None);
}

#[test]
fn stays_inside_the_bar_and_refuses_unusable_bars() {
    let (r, _) = place(BAR, 1700, TaskbarSide::Left, 5000, 1.0, 1.0).unwrap();
    assert!(r.right <= BAR.right);
    let (r, _) = place(BAR, 100, TaskbarSide::Right, 0, 1.0, 1.0).unwrap();
    assert!(r.left >= BAR.left);
    // barre verticale
    assert!(place(PxRect { left: 0, top: 0, right: 60, bottom: 1080 }, 60, TaskbarSide::Left, 0, 1.0, 1.0).is_none());
    // barre masquée automatiquement (quelques pixels visibles)
    assert!(place(PxRect { left: 0, top: 1076, right: 1920, bottom: 1080 }, 1700, TaskbarSide::Left, 0, 1.0, 1.0).is_none());
}


fn env(id: &str, primary: bool) -> Env {
    Env { id: id.into(), primary, size: (1920, 1080), work: PxRect { left: 0, top: 0, right: 1920, bottom: 1032 }, bar: BAR, anchor_right: 1700, scale: 1.0, hidden: false, light: false, icons: None, tray: 1 }
}

#[test]
fn the_chosen_screens_get_the_widget_and_the_main_one_by_default() {
    let all = [env("A", true), env("B", false)];
    let ids = |w: &[&str]| select(&all, &w.iter().map(|s| s.to_string()).collect::<Vec<_>>()).iter().map(|e| e.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&[]), ["A"]);
    assert_eq!(ids(&["B"]), ["B"]);
    assert_eq!(ids(&["A", "B"]), ["A", "B"]);
    assert_eq!(ids(&["débranché"]), ["A"], "l'écran choisi a disparu : retour au principal");
    assert!(select(&[], &[]).is_empty());
}

#[test]
fn width_follows_the_settings() {
    let cfg = TaskbarConfig::default();
    assert_eq!(widths(&cfg, 500.0), (290.0, 170.0), "par défaut : la largeur d'avant");
    let bare = TaskbarConfig { controls: false, ..cfg.clone() };
    assert_eq!(widths(&bare, 0.0), (206.0, 86.0));
    let viz = TaskbarConfig { show_visualizer: true, ..cfg.clone() };
    assert_eq!(widths(&viz, 0.0).0, 290.0 + VIZ_W);
    let auto = TaskbarConfig { auto_size: true, max_width: 400, ..cfg };
    assert_eq!(widths(&auto, 10.0).0, 170.0, "jamais plus petit que le minimum");
    assert_eq!(widths(&auto, 150.0).0, 4.0 + 32.0 + 8.0 + 150.0 + 8.0 + 84.0 + 4.0);
    assert_eq!(widths(&auto, 2000.0).0, 400.0, "plafonné");
}

#[test]
fn the_widget_stays_without_media_only_when_asked() {
    let hide = TaskbarConfig::default();
    let keep = TaskbarConfig { hide_without_media: false, ..hide.clone() };
    assert!(!wanted(true, true, false, &hide) && wanted(true, true, false, &keep));
    assert!(wanted(true, true, true, &hide));
    assert!(!wanted(false, true, true, &keep) && !wanted(true, false, true, &keep));
}

#[test]
fn every_menu_position_stays_on_its_screen() {
    let second = Env { work: PxRect { left: -1280, top: 0, right: 0, bottom: 984 }, bar: PxRect { left: -1280, top: 984, right: 0, bottom: 1024 }, ..env("B", false) };
    let panel = PxRect { left: -1268, top: 988, right: -978, bottom: 1020 };
    for pos in FlyoutPosition::ALL {
        let r = menu_place(&second, panel, pos, 320, 180);
        assert!(r.left >= -1280 && r.right <= 0 && r.top >= 0 && r.bottom <= 984, "{pos:?} : {r:?}");
    }
    let r = menu_place(&second, panel, FlyoutPosition::TopRight, 320, 180);
    assert_eq!((r.right, r.top), (-12, 12));
    let r = menu_place(&second, panel, FlyoutPosition::BottomCenter, 320, 180);
    assert_eq!(((r.left + r.right) / 2, r.bottom), (-640, 972));
}

#[test]
fn a_window_fades_in_holds_and_fades_out() {
    assert_eq!(appear(0.0, Some(2.0)).0, 0.0);
    assert!((appear(1.0, Some(2.0)).0 - 1.0).abs() < 1e-4);
    assert!(appear(1.9, Some(2.0)).0 < 1.0);
    assert_eq!(appear(2.0, Some(2.0)).0, 0.0);
    assert_eq!(appear(100.0, None).0, 1.0, "affichage permanent : jamais de fondu");
}

#[test]
fn long_text_scrolls_at_the_chosen_speed() {
    assert_eq!(draw::marquee_offset(9.0, 80.0, 100.0, 20.0, 28.0), 0.0, "il tient : immobile");
    assert_eq!(draw::marquee_offset(1.0, 200.0, 100.0, 20.0, 28.0), 0.0, "pause au début");
    assert!((draw::marquee_offset(2.5, 200.0, 100.0, 20.0, 28.0) - 20.0).abs() < 0.01, "20 px par seconde");
    let cycle = 1.5 + 228.0 / 20.0;
    assert!(draw::marquee_offset(cycle + 0.1, 200.0, 100.0, 20.0, 28.0) < 0.01, "il reboucle");
}

#[test]
fn visualizer_bars_follow_the_chosen_number() {
    let levels: Vec<f32> = (0..24).map(|i| i as f32 / 23.0).collect();
    for n in 1..=20 {
        assert_eq!(draw::resample(&levels, n).len(), n);
    }
    assert_eq!(draw::resample(&levels, 1), [1.0]);
    assert_eq!(draw::resample(&[], 3), [0.0; 3]);
}

#[test]
fn silence_shows_a_line_only_when_asked() {
    let count = |cfg: &TaskbarConfig| {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            draw::visualizer(ui, Rect::from_min_size(Pos2::ZERO, Vec2::new(50.0, 24.0)), cfg, &[0.0; 24], Color32::WHITE);
        });
        out.textures_delta.clear();
        out.shapes.len()
    };
    let off = TaskbarConfig::default();
    assert!(count(&TaskbarConfig { viz_baseline: true, ..off.clone() }) > count(&off));
}

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    let mut fonts = egui::FontDefinitions::default();
    crate::gui::kit::add_fonts(&mut fonts);
    ctx.set_fonts(fonts);
    ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
    ctx
}

/// Clic à un point, sur trois images (arrivée, appui, relâchement).
fn click(ctx: &egui::Context, area: Rect, at: Pos2, mut draw: impl FnMut(&mut egui::Ui)) {
    let mk = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    for events in [vec![], vec![egui::Event::PointerMoved(at)], vec![mk(true)], vec![mk(false)]] {
        let input = egui::RawInput { screen_rect: Some(area), events, ..Default::default() };
        ctx.run_ui(input, &mut draw).textures_delta.clear();
    }
}

#[test]
fn widget_clicks_follow_its_settings() {
    let ctx = context();
    let np = crate::gui::overlay::sample();
    let run = |cfg: &TaskbarConfig, x: f32| {
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(widths(cfg, 0.0).0, H));
        let mut acts = Vec::new();
        click(&ctx, area, Pos2::new(x, H * 0.45), |ui| {
            draw::content(ui, area, 1.0, cfg, Some(&np), None, false, &FontFamily::Proportional, None, &mut acts);
        });
        acts
    };
    let cfg = TaskbarConfig::default();
    let first = 290.0 - 4.0 - 84.0;
    assert_eq!(run(&cfg, first + 14.0), [Act::Prev]);
    assert_eq!(run(&cfg, first + 42.0), [Act::Toggle]);
    assert_eq!(run(&cfg, first + 70.0), [Act::Next]);
    assert_eq!(run(&cfg, 100.0), [Act::Open]);
    let bare = TaskbarConfig { controls: false, ..cfg.clone() };
    assert_eq!(run(&bare, 190.0), [Act::Open], "sans boutons, tout le widget ouvre le menu");
    // visualiseur à gauche : les boutons restent à droite
    let left = TaskbarConfig { show_visualizer: true, viz_side: TaskbarSide::Left, ..cfg };
    assert_eq!(run(&left, 290.0 + VIZ_W - 4.0 - 14.0), [Act::Next]);
    assert_eq!(run(&left, 20.0), [Act::Open]);
}

#[test]
fn every_widget_option_draws_without_panicking() {
    let ctx = context();
    let mut np = crate::gui::overlay::sample();
    np.title = "Un titre extrêmement long qui doit défiler ou être tronqué avec des points".into();
    np.playing = false;
    let on = TaskbarConfig { pause_icon: true, player_icon: true, marquee: true, show_visualizer: true, viz_baseline: true, viz_centered: true, ..TaskbarConfig::default() };
    for cfg in [TaskbarConfig::default(), on] {
        for np in [Some(&np), None] {
            for (light, k) in [(false, 1.0), (true, 0.5)] {
                let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(widths(&cfg, 400.0).0 * k, H * k));
                let input = egui::RawInput { screen_rect: Some(area), ..Default::default() };
                ctx.run_ui(input, |ui| {
                    draw::content(ui, area, k, &cfg, np, None, light, &FontFamily::Proportional, Some(40), &mut Vec::new());
                })
                .textures_delta
                .clear();
            }
        }
    }
}

#[test]
fn menu_buttons_send_their_commands_and_shuffle_can_be_removed() {
    let ctx = context();
    let np = crate::gui::overlay::sample();
    let cfg = TaskbarConfig::default();
    let size = flyout::size(Some(&np));
    let area = Rect::from_min_size(Pos2::ZERO, size);
    let buttons_y = 12.0 + 64.0 + 8.0 + if np.duration > 0.0 { 26.0 } else { 0.0 } + 18.0;
    let run = |shuffle: Option<Option<bool>>, i: usize, n: usize| {
        let mut cmds = Vec::new();
        let x = 12.0 + (size.x - 24.0) / n as f32 * (i as f32 + 0.5);
        click(&ctx, area, Pos2::new(x, buttons_y), |ui| flyout::content(ui, area, &cfg, Some(&np), None, shuffle, false, &FontFamily::Proportional, &mut cmds));
        cmds
    };
    let with = [Cmd::Shuffle, Cmd::Prev, Cmd::Toggle, Cmd::Next, Cmd::Playlists, Cmd::OpenApp];
    for (i, want) in with.iter().enumerate() {
        assert_eq!(run(Some(Some(true)), i, 6), [*want]);
    }
    assert_eq!(run(None, 0, 5), [Cmd::Prev], "sans le bouton aléatoire");
}
