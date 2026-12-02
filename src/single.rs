//! Une seule instance : relancer l'application alors qu'elle tourne déjà demande à l'instance existante de se montrer
//! (même réduite dans la zone de notification) au lieu d'en ouvrir une seconde.
//!
//! La seconde instance ne touche PAS à la fenêtre de la première (sinon l'état interne de l'interface ne correspondrait plus à
//! la fenêtre réelle et la croix ne fermerait plus rien) : elle signale un événement nommé, et la première s'affiche elle-même
//! par le même chemin que « Ouvrir » dans le menu de l'icône de notification.

use std::sync::atomic::{AtomicBool, Ordering};

static SHOW_REQUESTED: AtomicBool = AtomicBool::new(false);

/// `true` : on est la première instance (ou la plateforme ne gère pas ça). `false` : une autre tourne déjà et vient d'être
/// prévenue ; l'appelant doit quitter. `ask_to_show` : demander aussi à l'autre de se montrer (pas au démarrage automatique).
pub fn acquire(ask_to_show: bool) -> bool {
    #[cfg(windows)]
    {
        win::acquire(ask_to_show)
    }
    #[cfg(not(windows))]
    {
        let _ = ask_to_show;
        true
    }
}

/// Une autre instance a demandé à se montrer depuis le dernier appel ? (consomme la demande)
pub fn take_show_request() -> bool {
    SHOW_REQUESTED.swap(false, Ordering::SeqCst)
}

/// Surveille les demandes des autres instances ; `wake` réveille l'interface (comme l'icône de notification le fait).
pub fn watch(wake: impl Fn() + Send + 'static) {
    #[cfg(windows)]
    win::watch(wake);
    #[cfg(not(windows))]
    let _ = wake;
}

#[cfg(windows)]
mod win {
    use super::{Ordering, SHOW_REQUESTED};
    use std::sync::atomic::AtomicIsize;

    static EVENT: AtomicIsize = AtomicIsize::new(0);

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(attrs: *const core::ffi::c_void, initial_owner: i32, name: *const u16) -> isize;
        fn CreateEventW(attrs: *const core::ffi::c_void, manual_reset: i32, initial: i32, name: *const u16) -> isize;
        fn SetEvent(h: isize) -> i32;
        fn WaitForSingleObject(h: isize, ms: u32) -> u32;
        fn GetLastError() -> u32;
        fn CloseHandle(h: isize) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn AllowSetForegroundWindow(pid: u32) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn acquire(ask_to_show: bool) -> bool {
        const ERROR_ALREADY_EXISTS: u32 = 183;
        // Le mutex et l'événement vivent jusqu'à la fin du processus (jamais fermés volontairement).
        let m = unsafe { CreateMutexW(std::ptr::null(), 0, wide("Local\\MusicCompagnon-SingleInstance").as_ptr()) };
        let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS; // lu tout de suite : l'appel suivant écraserait le code
        let ev = unsafe { CreateEventW(std::ptr::null(), 0, 0, wide("Local\\MusicCompagnon-Show").as_ptr()) };
        EVENT.store(ev, Ordering::SeqCst);
        if m == 0 || !exists {
            return true;
        }
        if ask_to_show && ev != 0 {
            unsafe {
                AllowSetForegroundWindow(0xFFFF_FFFF); // ASFW_ANY : l'autre instance peut prendre le premier plan
                SetEvent(ev);
            }
        }
        // Nos poignées sur le mutex / l'événement de l'autre instance : les fermer, sinon elles les garderaient en vie
        // après la fin de l'autre instance et un nouvel essai (démarrage retardé, relance après mise à jour) échouerait toujours.
        unsafe {
            if m != 0 {
                CloseHandle(m);
            }
            if ev != 0 {
                CloseHandle(ev);
            }
        }
        EVENT.store(0, Ordering::SeqCst);
        false
    }

    pub fn watch(wake: impl Fn() + Send + 'static) {
        let ev = EVENT.load(Ordering::SeqCst);
        if ev == 0 {
            return;
        }
        std::thread::spawn(move || {
            loop {
                // WAIT_OBJECT_0 = 0 ; sinon (erreur) on abandonne
                if unsafe { WaitForSingleObject(ev, 0xFFFF_FFFF) } != 0 {
                    return;
                }
                SHOW_REQUESTED.store(true, Ordering::SeqCst);
                wake();
            }
        });
    }
}
