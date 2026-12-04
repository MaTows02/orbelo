//! Détection des touches et des clics sans hook global.
//!
//! On utilise Raw Input avec RIDEV_INPUTSINK : Windows envoie WM_INPUT à notre
//! fenêtre cachée pour chaque événement clavier, sans que notre processus soit
//! inséré dans la chaîne de traitement des entrées (contrairement à
//! WH_KEYBOARD_LL, un retard de notre part ne peut pas ralentir la saisie).
//! Chaque événement est réduit immédiatement à « Maj, Ctrl, Alt ou Échap
//! enfoncée / relâchée » ou à « une autre touche a été enfoncée », sans que
//! l'identité de cette autre touche soit lue ni stockée.
//!
//! La souris n'est écoutée que brièvement : pendant qu'on tient la touche
//! d'activation dans l'Explorateur (pour distinguer un appui seul d'un
//! Maj+clic) et pendant que le menu ouvert au clic est affiché. Seuls les
//! appuis de boutons sont retenus.

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_ESCAPE, VK_MENU, VK_SHIFT};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
};

const RI_KEY_BREAK: u16 = 1;
/// Appui sur un bouton de souris (gauche, droit, milieu, 4, 5).
const BUTTON_DOWN: u16 = 0x0001 | 0x0004 | 0x0010 | 0x0040 | 0x0100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Maj, Ctrl, Alt ou Échap : touche virtuelle, enfoncée (`true`) ou relâchée.
    Key(u16, bool),
    /// Une autre touche a été enfoncée (laquelle n'est pas lue).
    OtherKey,
    /// Un bouton de souris a été enfoncé.
    MouseDown,
}

fn device(
    usage: u16,
    flags: windows::Win32::UI::Input::RAWINPUTDEVICE_FLAGS,
    hwnd: HWND,
) -> RAWINPUTDEVICE {
    RAWINPUTDEVICE {
        usUsagePage: 0x01, // Generic Desktop
        usUsage: usage,
        dwFlags: flags,
        hwndTarget: hwnd,
    }
}

pub fn register(hwnd: HWND) -> windows::core::Result<()> {
    let dev = device(0x06, RIDEV_INPUTSINK, hwnd); // clavier
                                                   // SAFETY: tableau d'un élément valide, taille de structure exacte.
    unsafe { RegisterRawInputDevices(&[dev], size_of::<RAWINPUTDEVICE>() as u32) }
}

/// Active ou coupe l'écoute des boutons de souris.
pub fn watch_mouse(hwnd: HWND, on: bool) {
    let dev = if on {
        device(0x02, RIDEV_INPUTSINK, hwnd)
    } else {
        device(0x02, RIDEV_REMOVE, HWND::default())
    };
    // SAFETY: tableau d'un élément valide, taille de structure exacte.
    let _ = unsafe { RegisterRawInputDevices(&[dev], size_of::<RAWINPUTDEVICE>() as u32) };
}

/// Décode un WM_INPUT.
pub fn event(lparam: LPARAM) -> Option<Event> {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: `raw` est un tampon de la taille annoncée ; clavier et souris
    // produisent toujours un RAWINPUT de taille fixe. En cas d'erreur, la
    // fonction renvoie u32::MAX et on ignore l'événement.
    let n = unsafe {
        GetRawInputData(
            HRAWINPUT(lparam.0 as _),
            RID_INPUT,
            Some(&mut raw as *mut RAWINPUT as *mut _),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if n == u32::MAX || n == 0 {
        return None;
    }
    if raw.header.dwType == RIM_TYPEMOUSE.0 {
        // SAFETY: dwType == RIM_TYPEMOUSE garantit que l'union contient `mouse`.
        let flags = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags };
        return (flags & BUTTON_DOWN != 0).then_some(Event::MouseDown);
    }
    if raw.header.dwType != RIM_TYPEKEYBOARD.0 {
        return None;
    }
    // SAFETY: dwType == RIM_TYPEKEYBOARD garantit que l'union contient `keyboard`.
    let kb = unsafe { raw.data.keyboard };
    let down = kb.Flags & RI_KEY_BREAK == 0;
    if [VK_SHIFT.0, VK_CONTROL.0, VK_MENU.0, VK_ESCAPE.0].contains(&kb.VKey) {
        Some(Event::Key(kb.VKey, down))
    } else if down && kb.VKey != 0xFF {
        Some(Event::OtherKey)
    } else {
        None
    }
}
