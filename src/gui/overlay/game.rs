//! Jeu ou plein écran au premier plan : l'overlay laisse alors passer la souris, pour qu'un mouvement ou un tir ne le
//! touche pas et ne fasse pas perdre la main au jeu (vu avec Fortnite).

/// Ce que Windows dit de la fenêtre au premier plan et du curseur.
#[derive(Clone, Copy, Default)]
struct Front {
    /// Une de nos fenêtres, ou le bureau.
    ours_or_desktop: bool,
    cursor_hidden: bool,
    covers_screen: bool,
    has_title_bar: bool,
}

/// Curseur caché (la souris dirige la caméra), ou fenêtre sans barre de titre qui couvre tout l'écran (menus d'un jeu).
fn is_game(f: Front) -> bool {
    !f.ours_or_desktop && (f.cursor_hidden || (f.covers_screen && !f.has_title_bar))
}

pub fn in_front() -> bool {
    #[cfg(windows)]
    {
        is_game(win::front())
    }
    #[cfg(not(windows))]
    {
        is_game(Front::default())
    }
}

#[cfg(windows)]
mod win {
    use super::Front;

    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct CursorInfo {
        size: u32,
        flags: u32,
        cursor: isize,
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }

    #[link(name = "user32")]
    #[allow(clashing_extern_declarations)]
    unsafe extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetWindowThreadProcessId(h: isize, pid: *mut u32) -> u32;
        fn GetClassNameW(h: isize, name: *mut u16, max: i32) -> i32;
        fn GetCursorInfo(info: *mut CursorInfo) -> i32;
        fn GetWindowRect(h: isize, r: *mut Rect) -> i32;
        fn GetWindowLongPtrW(h: isize, index: i32) -> isize;
        fn MonitorFromWindow(h: isize, flags: u32) -> isize;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    }

    pub(super) fn front() -> Front {
        let mut f = Front::default();
        unsafe {
            let h = GetForegroundWindow();
            let mut pid = 0;
            let mut name = [0u16; 32];
            if h != 0 {
                GetWindowThreadProcessId(h, &mut pid);
            }
            let len = if h != 0 { GetClassNameW(h, name.as_mut_ptr(), name.len() as i32).max(0) as usize } else { 0 };
            let class = String::from_utf16_lossy(&name[..len]);
            f.ours_or_desktop = h == 0 || pid == std::process::id() || matches!(class.as_str(), "Progman" | "WorkerW");
            let mut c = CursorInfo { size: std::mem::size_of::<CursorInfo>() as u32, ..Default::default() };
            // 0 = caché par l'application ; CURSOR_SHOWING = 1 ; CURSOR_SUPPRESSED = 2 (écran tactile)
            f.cursor_hidden = GetCursorInfo(&mut c) != 0 && c.flags == 0;
            let mut r = Rect::default();
            let mut m = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, ..Default::default() };
            // MONITOR_DEFAULTTONEAREST = 2
            if h != 0 && GetWindowRect(h, &mut r) != 0 && GetMonitorInfoW(MonitorFromWindow(h, 2), &mut m) != 0 {
                f.covers_screen = r.left <= m.monitor.left && r.top <= m.monitor.top && r.right >= m.monitor.right && r.bottom >= m.monitor.bottom;
            }
            // GWL_STYLE = -16 ; WS_CAPTION = 0x00C00000
            f.has_title_bar = h != 0 && GetWindowLongPtrW(h, -16) & 0x00C0_0000 == 0x00C0_0000;
        }
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overlay_lets_the_mouse_through_while_a_game_is_in_front() {
        let window = Front { has_title_bar: true, ..Front::default() };
        assert!(!is_game(window));
        assert!(!is_game(Front { covers_screen: true, ..window }), "fenêtre agrandie ordinaire");
        assert!(is_game(Front { cursor_hidden: true, ..window }), "jeu fenêtré qui tient la souris");
        assert!(is_game(Front { covers_screen: true, ..Front::default() }), "menu d'un jeu en plein écran");
        assert!(!is_game(Front { ours_or_desktop: true, covers_screen: true, ..Front::default() }));
    }
}
