//! Appels Windows du panneau : barres des tâches de chaque écran, placement de nos fenêtres, fond acrylique, volume du système.
//! Rien ici n'est compilé hors de Windows.

use super::{Env, PxRect};

type Hwnd = isize;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct MonitorInfoEx {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
    device: [u16; 32],
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(h: Hwnd, attr: u32, data: *const core::ffi::c_void, size: u32) -> i32;
}

#[link(name = "user32")]
#[allow(clashing_extern_declarations)] // overlay/game.rs lit GetMonitorInfoW sans le nom de l'écran
unsafe extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetCursorPos(p: *mut Point) -> i32;
    fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
    fn FindWindowExW(parent: Hwnd, after: Hwnd, class: *const u16, title: *const u16) -> Hwnd;
    fn GetWindowRect(h: Hwnd, r: *mut Rect) -> i32;
    fn IsWindowVisible(h: Hwnd) -> i32;
    fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn GetWindowLongPtrW(h: Hwnd, index: i32) -> isize;
    fn SetWindowLongPtrW(h: Hwnd, index: i32, value: isize) -> isize;
    fn GetDpiForWindow(h: Hwnd) -> u32;
    fn MonitorFromWindow(h: Hwnd, flags: u32) -> isize;
    fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfoEx) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> isize;
    fn GetProcAddress(module: isize, name: *const u8) -> *const core::ffi::c_void;
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHQueryUserNotificationState(state: *mut i32) -> i32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, ty: *mut u32, data: *mut core::ffi::c_void, len: *mut u32) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn px(r: Rect) -> PxRect {
    PxRect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

fn rect_of(h: Hwnd) -> Option<PxRect> {
    let mut r = Rect::default();
    (unsafe { GetWindowRect(h, &mut r) } != 0).then(|| px(r))
}

/// Valeur DWORD de `HKEY_CURRENT_USER`.
fn dword(sub: &str, value: &str) -> Option<u32> {
    let (sub, value) = (wide(sub), wide(value));
    let (mut data, mut len, mut ty) = (0u32, 4u32, 0u32);
    // HKEY_CURRENT_USER = 0x80000001 ; RRF_RT_REG_DWORD = 0x10
    let rc = unsafe { RegGetValueW(0x8000_0001u32 as i32 as isize, sub.as_ptr(), value.as_ptr(), 0x10, &mut ty, &mut data as *mut u32 as *mut _, &mut len) };
    (rc == 0).then_some(data)
}

/// Toutes les barres des tâches : la principale, puis une par écran supplémentaire (si Windows les affiche).
fn trays() -> Vec<(Hwnd, bool)> {
    let mut all = Vec::new();
    let main = unsafe { FindWindowW(wide("Shell_TrayWnd").as_ptr(), std::ptr::null()) };
    if main != 0 {
        all.push((main, true));
    }
    let class = wide("Shell_SecondaryTrayWnd");
    let mut h = 0;
    while all.len() < 8 {
        h = unsafe { FindWindowExW(0, h, class.as_ptr(), std::ptr::null()) };
        if h == 0 {
            break;
        }
        all.push((h, false));
    }
    all
}

pub fn envs() -> Vec<Env> {
    let light = dword("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", "SystemUsesLightTheme") == Some(1);
    // QUNS_BUSY (2, plein écran), QUNS_RUNNING_D3D_FULL_SCREEN (3), QUNS_PRESENTATION_MODE (4)
    let mut state = 0i32;
    let fullscreen = unsafe { SHQueryUserNotificationState(&mut state) } == 0 && matches!(state, 2..=4);
    let mut out = Vec::new();
    for (tray, primary) in trays() {
        let Some(bar) = rect_of(tray) else { continue };
        // MONITOR_DEFAULTTONEAREST = 2
        let monitor = unsafe { MonitorFromWindow(tray, 2) };
        let mut info = MonitorInfoEx { size: std::mem::size_of::<MonitorInfoEx>() as u32, monitor: Rect::default(), work: Rect::default(), flags: 0, device: [0; 32] };
        if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
            continue;
        }
        let end = info.device.iter().position(|c| *c == 0).unwrap_or(info.device.len());
        let dpi = unsafe { GetDpiForWindow(tray) };
        let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
        let anchor_right = if primary {
            let notify = unsafe { FindWindowExW(tray, 0, wide("TrayNotifyWnd").as_ptr(), std::ptr::null()) };
            rect_of(notify).map(|r| r.left).filter(|l| *l > bar.left && *l <= bar.right).unwrap_or(bar.right)
        } else {
            // les barres secondaires n'exposent pas leur horloge : on lui réserve sa place habituelle
            bar.right - (110.0 * scale) as i32
        };
        let screen = px(info.monitor);
        out.push(Env {
            id: String::from_utf16_lossy(&info.device[..end]),
            primary,
            size: (screen.w(), screen.h()),
            work: px(info.work),
            bar,
            anchor_right,
            scale,
            hidden: fullscreen || unsafe { IsWindowVisible(tray) } == 0,
            light,
            icons: super::icons::range(tray),
            tray,
        });
    }
    out
}

/// Place la fenêtre (pixels physiques) et la remet au-dessus de la barre sans l'activer (`WS_EX_NOACTIVATE` : un clic ne
/// prend jamais le focus). La barre des tâches devient sa « propriétaire » : Windows garde alors toujours la fenêtre
/// au-dessus d'elle, même quand on clique sur la barre. On ne touche surtout PAS aux styles de cadre ni au rendu du cadre
/// (`SWP_FRAMECHANGED`, `DWMWA_NCRENDERING_POLICY`…) : ces changements font réapparaître un fond blanc.
/// `false` si la fenêtre n'existe pas encore (nouvel essai à l'image suivante).
pub fn apply(title: &str, at: PxRect, moved: bool, owner: isize, rounded: bool) -> bool {
    let h = unsafe { FindWindowW(std::ptr::null(), wide(title).as_ptr()) };
    if h == 0 {
        return false;
    }
    // GWL_EXSTYLE = -20 ; WS_EX_NOACTIVATE = 0x08000000
    let ex = unsafe { GetWindowLongPtrW(h, -20) };
    if ex & 0x0800_0000 == 0 {
        unsafe { SetWindowLongPtrW(h, -20, ex | 0x0800_0000) };
    }
    // GWLP_HWNDPARENT = -8 : propriétaire (et non parent) d'une fenêtre de premier niveau
    if owner != 0 && unsafe { GetWindowLongPtrW(h, -8) } != owner {
        unsafe { SetWindowLongPtrW(h, -8, owner) };
    }
    if moved {
        // DWMWA_BORDER_COLOR (34) = DWMWA_COLOR_NONE ; DWMWA_WINDOW_CORNER_PREFERENCE (33) : arrondis (2) ou droits (1) ;
        // DWMWA_SYSTEMBACKDROP_TYPE (38) = DWMSBT_NONE (1) : aucun fond Mica sous la fenêtre
        let (border, corner, none) = (0xFFFF_FFFEu32, if rounded { 2u32 } else { 1u32 }, 1u32);
        unsafe {
            DwmSetWindowAttribute(h, 34, &border as *const u32 as *const _, 4);
            DwmSetWindowAttribute(h, 33, &corner as *const u32 as *const _, 4);
            DwmSetWindowAttribute(h, 38, &none as *const u32 as *const _, 4);
        }
    }
    // SWP_NOACTIVATE 0x10 | SWP_NOOWNERZORDER 0x200 | SWP_SHOWWINDOW 0x40 ; sans déplacement : SWP_NOMOVE 2 | SWP_NOSIZE 1
    let flags = if moved { 0x10 | 0x200 | 0x40 } else { 0x10 | 0x200 | 0x40 | 0x2 | 0x1 };
    // HWND_TOPMOST = -1
    unsafe { SetWindowPos(h, -1, at.left, at.top, at.w(), at.h(), flags) };
    true
}

/// Fond flouté « acrylique » derrière une fenêtre transparente (comme FluentFlyout). Fonction Windows non documentée, cherchée
/// à l'exécution : absente, la fenêtre garde simplement sa teinte translucide.
pub fn acrylic(title: &str, on: bool, light: bool) {
    #[repr(C)]
    struct Accent {
        state: u32,
        flags: u32,
        color: u32,
        animation: u32,
    }
    #[repr(C)]
    struct Data {
        attribute: u32,
        data: *const Accent,
        size: usize,
    }
    type SetAttribute = unsafe extern "system" fn(Hwnd, *const Data) -> i32;
    let h = unsafe { FindWindowW(std::ptr::null(), wide(title).as_ptr()) };
    if h == 0 {
        return;
    }
    let f = unsafe { GetProcAddress(GetModuleHandleW(wide("user32.dll").as_ptr()), c"SetWindowCompositionAttribute".as_ptr().cast()) };
    if f.is_null() {
        return;
    }
    let f: SetAttribute = unsafe { std::mem::transmute(f) };
    // ACCENT_ENABLE_ACRYLICBLURBEHIND = 4, teinte en 0xAABBGGRR ; 0 = désactivé
    let accent = Accent { state: if on { 4 } else { 0 }, flags: 0, color: if light { 0x66F3_F3F3 } else { 0x6620_2020 }, animation: 0 };
    // WCA_ACCENT_POLICY = 19
    let data = Data { attribute: 19, data: &accent, size: std::mem::size_of::<Accent>() };
    unsafe { f(h, &data) };
}

/// Bouton gauche enfoncé alors que le curseur est hors de toutes ces zones.
pub fn left_button_down_outside(inside: &[PxRect]) -> bool {
    let down = unsafe { GetAsyncKeyState(0x01) } as u16 & 0x8000 != 0;
    if !down {
        return false;
    }
    let mut p = Point::default();
    if unsafe { GetCursorPos(&mut p) } == 0 {
        return false;
    }
    !inside.iter().any(|r| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom)
}

/// Monte ou baisse le volume de Windows (sortie par défaut) ; rend le nouveau niveau.
pub fn system_volume(delta: f32) -> Option<f32> {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
    fn change(delta: f32) -> windows::core::Result<f32> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let volume: IAudioEndpointVolume = all.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
            let next = (volume.GetMasterVolumeLevelScalar()? + delta).clamp(0.0, 1.0);
            volume.SetMasterVolumeLevelScalar(next, std::ptr::null())?;
            Ok(next)
        }
    }
    // dans son propre fil : le fil de l'interface a déjà son mode COM
    std::thread::spawn(move || {
        let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let result = change(delta);
        if init.is_ok() {
            unsafe { CoUninitialize() };
        }
        result.map_err(|e| tracing::debug!("volume du système : {e}")).ok()
    })
    .join()
    .ok()
    .flatten()
}
