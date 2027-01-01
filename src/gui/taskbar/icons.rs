//! Étendue des icônes d'applications de chaque barre des tâches (Windows), lue par l'API UI Automation du système (comme
//! FluentFlyout), ~3 fois par seconde, dans un fil de l'application : aucun processus PowerShell n'est lancé. Sans résultat,
//! le panneau garde sa place demandée.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Descendants};
use windows::Win32::Foundation::HWND;

/// Une étendue par barre des tâches (repérée par sa fenêtre).
static RANGE: Mutex<Option<HashMap<isize, Option<(i32, i32)>>>> = Mutex::new(None);
static TRAYS: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static START: Once = Once::new();
/// Dernier appel de `range()` (ms depuis 1970) : sans demande récente (fonction désactivée), l'observateur ne lit plus la barre.
static LAST_USE: AtomicU64 = AtomicU64::new(0);
const IDLE_AFTER_MS: u64 = 3_000;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
type Waker = Box<dyn Fn() + Send + Sync>;
static WAKE: Mutex<Option<Waker>> = Mutex::new(None);

/// Appelé dès que l'étendue des icônes change (réaffichage immédiat du panneau).
pub fn on_change(f: Waker) {
    *WAKE.lock().unwrap() = Some(f);
}

/// Dernière valeur connue, sans lancer l'observateur.
pub fn peek(tray: isize) -> Option<(i32, i32)> {
    RANGE.lock().unwrap().as_ref().and_then(|m| m.get(&tray).copied().flatten())
}

/// Une lecture : boutons de la barre (classe « …TaskListButton… ») → étendue en pixels.
fn read(uia: &IUIAutomation, tray: isize) -> windows::core::Result<Option<(i32, i32)>> {
    unsafe {
        let root = uia.ElementFromHandle(HWND(tray as *mut core::ffi::c_void))?;
        let all = root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
        let mut buttons = Vec::new();
        for i in 0..all.Length()? {
            let e = all.GetElement(i)?;
            if e.CurrentClassName().is_ok_and(|c| c.to_string().contains("TaskListButton")) {
                if let Ok(r) = e.CurrentBoundingRectangle() {
                    buttons.push((r.left, r.right));
                }
            }
        }
        Ok(super::icon_extent(buttons))
    }
}

fn publish(tray: isize, now: Option<(i32, i32)>) {
    let changed = RANGE.lock().unwrap().get_or_insert_with(HashMap::new).insert(tray, now).flatten() != now;
    if changed {
        if let Some(f) = WAKE.lock().unwrap().as_ref() {
            f();
        }
    }
}

fn watch() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: windows::core::Result<IUIAutomation> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER);
        let Ok(uia) = uia else {
            tracing::warn!("UI Automation indisponible : le panneau de la barre des tâches garde sa position demandée");
            return;
        };
        let mut failures = 0u32;
        loop {
            if now_ms().saturating_sub(LAST_USE.load(Ordering::Relaxed)) > IDLE_AFTER_MS {
                // personne ne lit l'étendue (panneau désactivé) : pas de lecture, pas de charge sur l'explorateur
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            let trays = TRAYS.lock().unwrap().clone();
            let mut failed = false;
            for tray in trays {
                match read(&uia, tray) {
                    Ok(r) => publish(tray, r),
                    Err(_) => {
                        publish(tray, None);
                        failed = true;
                    }
                }
            }
            // barre absente (explorateur redémarré…) : on réessaie, de moins en moins souvent
            failures = if failed { (failures + 1).min(10) } else { 0 };
            std::thread::sleep(Duration::from_millis(if failed { 500 * u64::from(failures) } else { 300 }));
        }
    }
}

/// Dernière étendue connue (lance l'observateur au premier appel).
pub fn range(tray: isize) -> Option<(i32, i32)> {
    {
        let mut trays = TRAYS.lock().unwrap();
        if !trays.contains(&tray) {
            trays.push(tray);
            // les barres disparues (écran débranché, explorateur relancé) ne s'accumulent pas
            if trays.len() > 8 {
                trays.remove(0);
            }
        }
    }
    LAST_USE.store(now_ms(), Ordering::Relaxed);
    START.call_once(|| {
        std::thread::spawn(watch);
    });
    peek(tray)
}
