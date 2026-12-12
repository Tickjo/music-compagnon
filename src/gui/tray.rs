//! Exécution en arrière-plan : icône dans la zone de notification de Windows (à droite de la barre des tâches).
//!
//! - Fermer la fenêtre la masque au lieu de quitter (si « Rester en arrière-plan » est actif) ; les services
//!   (Discord, Minecraft, overlay, barre des tâches) continuent de tourner.
//! - Clic gauche sur l'icône : rouvre la fenêtre. Clic droit : menu « Ouvrir » / « Quitter ».
//!
//! La partie Windows (icône, menu, affichage natif de la fenêtre) n'a PAS pu être exécutée ici (pas de Windows) :
//! elle est écrite d'après l'API de la bibliothèque `tray-icon`. La décision « fermer = masquer ou quitter »
//! (`close_action`) est, elle, pure et testée.

use eframe::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAction {
    /// Laisser la fenêtre se fermer : l'application s'arrête.
    Quit,
    /// Annuler la fermeture et masquer la fenêtre : l'application continue dans la zone de notification.
    HideToTray,
}

/// Que faire quand l'utilisateur ferme la fenêtre ? On ne masque que si l'icône existe réellement : sans elle,
/// l'application deviendrait impossible à rouvrir ni à quitter.
pub fn close_action(run_in_background: bool, tray_available: bool, quitting: bool) -> CloseAction {
    if run_in_background && tray_available && !quitting { CloseAction::HideToTray } else { CloseAction::Quit }
}

#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCmd {
    Open,
    Quit,
    /// « Visualiseur audio » coché/décoché dans le menu de l'icône.
    ToggleVisualizer,
}

/// Affiche la fenêtre principale directement par le système, depuis N'IMPORTE QUEL fil : une fenêtre réduite ou masquée ne dessine
/// plus, donc la boucle de l'interface ne tourne pas et ne verrait jamais la demande (seconde instance lancée).
pub fn show_native(hwnd: Option<usize>) {
    #[cfg(windows)]
    imp::native_show(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// Affiche et met au premier plan la fenêtre principale (même masquée).
pub fn show_main_window(ctx: &egui::Context, hwnd: Option<usize>) {
    #[cfg(windows)]
    imp::native_show(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
    ctx.request_repaint();
}

#[cfg(windows)]
pub use imp::Tray;

#[cfg(not(windows))]
pub struct Tray;

#[cfg(not(windows))]
impl Tray {
    pub fn new(_ctx: &egui::Context, _icon: &egui::IconData, _hwnd: Option<usize>, _visualizer: bool) -> Option<Self> {
        None // pas d'icône de notification en dehors de Windows : fermer la fenêtre quitte l'application
    }

    pub fn drain(&self) -> Vec<TrayCmd> {
        Vec::new()
    }
}

#[cfg(windows)]
mod imp {
    use super::TrayCmd;
    use eframe::egui;
    use std::sync::{Arc, Mutex};
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    unsafe extern "system" {
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn BringWindowToTop(hwnd: isize) -> i32;
        fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    }

    /// `ShowWindow` direct : une fenêtre masquée peut ne plus traiter les commandes d'egui, le système, lui, répond toujours.
    pub fn native_show(hwnd: Option<usize>) {
        if let Some(h) = hwnd {
            const SW_SHOW: i32 = 5;
            const SW_RESTORE: i32 = 9;
            unsafe {
                ShowWindow(h as isize, SW_SHOW);
                ShowWindow(h as isize, SW_RESTORE);
                // Windows refuse parfois SetForegroundWindow à un processus qui n'est pas au premier plan : passer un instant en
                // « toujours au-dessus » puis revenir amène quand même la fenêtre devant les autres.
                const HWND_TOPMOST: isize = -1;
                const HWND_NOTOPMOST: isize = -2;
                const FLAGS: u32 = 0x0001 | 0x0002; // SWP_NOSIZE | SWP_NOMOVE
                SetWindowPos(h as isize, HWND_TOPMOST, 0, 0, 0, 0, FLAGS);
                SetWindowPos(h as isize, HWND_NOTOPMOST, 0, 0, 0, 0, FLAGS);
                BringWindowToTop(h as isize);
                SetForegroundWindow(h as isize);
            }
        }
    }

    pub struct Tray {
        _icon: TrayIcon,
        queue: Arc<Mutex<Vec<TrayCmd>>>,
    }

    impl Tray {
        pub fn new(ctx: &egui::Context, icon: &egui::IconData, hwnd: Option<usize>, visualizer: bool) -> Option<Self> {
            let queue: Arc<Mutex<Vec<TrayCmd>>> = Arc::default();
            let menu = Menu::new();
            let open = MenuItem::with_id("open", crate::i18n::ts("Ouvrir Music Compagnon"), true, None);
            let quit = MenuItem::with_id("quit", crate::i18n::ts("Quitter"), true, None);
            let viz = CheckMenuItem::with_id("visualizer", crate::i18n::ts("Visualiseur audio"), true, visualizer, None);
            menu.append(&open).ok()?;
            menu.append(&viz).ok()?;
            menu.append(&quit).ok()?;
            let img = Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height).ok()?;
            let tray = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .with_tooltip("Music Compagnon")
                .with_icon(img)
                .build()
                .map_err(|e| tracing::warn!("icône de notification indisponible : {e}"))
                .ok()?;

            let (q, c) = (queue.clone(), ctx.clone());
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                let open = matches!(
                    e,
                    TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                        | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
                );
                if open {
                    native_show(hwnd);
                    q.lock().unwrap().push(TrayCmd::Open);
                    c.request_repaint();
                }
            }));
            let (q, c) = (queue.clone(), ctx.clone());
            MenuEvent::set_event_handler(Some(move |e: MenuEvent| match e.id.0.as_str() {
                "open" => {
                    native_show(hwnd);
                    q.lock().unwrap().push(TrayCmd::Open);
                    c.request_repaint();
                }
                "visualizer" => {
                    q.lock().unwrap().push(TrayCmd::ToggleVisualizer);
                    c.request_repaint();
                }
                "quit" => {
                    q.lock().unwrap().push(TrayCmd::Quit);
                    c.send_viewport_cmd(egui::ViewportCommand::Close);
                    c.request_repaint();
                    // Filet de sécurité : une fenêtre masquée peut ne plus traiter la demande de fermeture.
                    std::thread::spawn(|| {
                        std::thread::sleep(std::time::Duration::from_millis(2500));
                        std::process::exit(0);
                    });
                }
                _ => {}
            }));
            Some(Self { _icon: tray, queue })
        }

        pub fn drain(&self) -> Vec<TrayCmd> {
            std::mem::take(&mut *self.queue.lock().unwrap())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_hides_only_when_background_is_on_and_the_icon_exists() {
        assert_eq!(close_action(true, true, false), CloseAction::HideToTray);
        assert_eq!(close_action(false, true, false), CloseAction::Quit, "option désactivée : fermer quitte");
        assert_eq!(close_action(true, false, false), CloseAction::Quit, "pas d'icône : jamais de fenêtre introuvable");
        assert_eq!(close_action(true, true, true), CloseAction::Quit, "« Quitter » du menu doit vraiment quitter");
    }
}
