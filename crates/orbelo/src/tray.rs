//! Icône de zone de notification (Paramètres, fichiers récents, journal,
//! Quitter) et notifications natives (bulle Shell, affichée comme toast par
//! Windows 11).
//!
//! L'icône suit le thème de la barre des tâches : groupes d'icônes 2 (barre
//! claire) et 3 (barre sombre) des ressources de l'exécutable (`build.rs`).

use crate::i18n::{t, tf};
use std::path::PathBuf;
use windows::core::HSTRING;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO,
    NIIF_NOSOUND, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetSystemMetrics, LoadIconW,
    LoadImageW, SetForegroundWindow, SetMenuDefaultItem, TrackPopupMenu, HICON, IDI_APPLICATION,
    IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    SM_CXSMICON, SW_SHOWNORMAL, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP,
};

pub const WM_TRAY: u32 = WM_APP + 1;
pub const CMD_QUIT: usize = 1;
pub const CMD_LOG: usize = 2;
pub const CMD_CANCEL: usize = 3;
pub const CMD_SETTINGS: usize = 4;
/// Fichiers récents : CMD_RECENT + rang.
pub const CMD_RECENT: usize = 100;
pub const MAX_RECENT: usize = 10;
/// Clic sur une notification (WM_USER + 5).
pub const NIN_BALLOONUSERCLICK: u32 = 0x0400 + 5;

/// Info-bulle au repos, avec la touche d'activation choisie.
pub fn idle_tip() -> String {
    let key = crate::prefs::key_name(crate::prefs::get().activation);
    tf("Orbelo — glisser un fichier puis {}", &[&key])
}

fn copy(dst: &mut [u16], s: &str) {
    let n = dst.len() - 1;
    let mut i = 0;
    for u in s.encode_utf16().take(n) {
        dst[i] = u;
        i += 1;
    }
    dst[i] = 0;
}

fn base(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

/// Icône adaptée au thème de la barre des tâches, à la taille des petites icônes.
fn icon() -> HICON {
    let id = if crate::sys::light_taskbar() { 2 } else { 3 };
    // SAFETY: ressource de notre exécutable ; LR_SHARED : libérée par le système.
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON);
        GetModuleHandleW(None)
            .and_then(|m| {
                LoadImageW(
                    Some(m.into()),
                    PCWSTR(std::ptr::without_provenance(id)),
                    IMAGE_ICON,
                    size,
                    size,
                    LR_DEFAULTCOLOR | LR_SHARED,
                )
            })
            .map(|h| HICON(h.0))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default()
    }
}

pub fn add(hwnd: HWND) {
    let mut d = base(hwnd);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = WM_TRAY;
    d.hIcon = icon();
    copy(&mut d.szTip, &idle_tip());
    // SAFETY: structure initialisée avec cbSize.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &d);
    }
}

/// Thème de la barre des tâches changé : nouvelle icône.
pub fn refresh_icon(hwnd: HWND) {
    let mut d = base(hwnd);
    d.uFlags = NIF_ICON;
    d.hIcon = icon();
    // SAFETY: structure initialisée avec cbSize.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

pub fn remove(hwnd: HWND) {
    let d = base(hwnd);
    // SAFETY: structure initialisée avec cbSize.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    }
}

pub fn notify(hwnd: HWND, title: &str, body: &str) {
    let mut d = base(hwnd);
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND;
    copy(&mut d.szInfoTitle, title);
    copy(&mut d.szInfo, body);
    // SAFETY: structure initialisée avec cbSize.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

/// Menu contextuel ; renvoie la commande choisie (0 si aucune). `recent` :
/// fichiers récents de l'historique (sous-menu absent si vide).
pub fn menu(hwnd: HWND, busy: bool, recent: &[PathBuf]) -> usize {
    // SAFETY: menus créés et détruits localement (le sous-menu est détruit avec
    // son parent) ; SetForegroundWindow est requis par la documentation pour
    // que le menu se ferme correctement.
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return 0 };
        let add = |menu, id: usize, text: &str| {
            let _ = AppendMenuW(menu, MF_STRING, id, &HSTRING::from(text));
        };
        let _ = AppendMenuW(m, MF_STRING | MF_GRAYED, 0, w!("Orbelo"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        if busy {
            add(m, CMD_CANCEL, t("Annuler les tâches en cours"));
        }
        add(m, CMD_SETTINGS, t("Paramètres…"));
        let _ = SetMenuDefaultItem(m, CMD_SETTINGS as u32, 0);
        if !recent.is_empty() {
            if let Ok(sub) = CreatePopupMenu() {
                for (i, p) in recent.iter().take(MAX_RECENT).enumerate() {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().replace('&', "&&"))
                        .unwrap_or_default();
                    add(sub, CMD_RECENT + i, &name);
                }
                let _ = AppendMenuW(
                    m,
                    MF_STRING | MF_POPUP,
                    sub.0 as usize,
                    &HSTRING::from(t("Fichiers récents")),
                );
            }
        }
        add(m, CMD_LOG, t("Ouvrir le journal"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        add(m, CMD_QUIT, t("Quitter"));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            p.x,
            p.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = DestroyMenu(m);
        cmd.0 as usize
    }
}

pub fn open_log() {
    let path = windows::core::HSTRING::from(crate::log::path().as_os_str());
    // SAFETY: chaînes valides pendant l'appel.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Met à jour l'info-bulle de l'icône (progression).
pub fn set_tip(hwnd: HWND, text: &str) {
    let mut d = base(hwnd);
    d.uFlags = NIF_TIP;
    copy(&mut d.szTip, text);
    // SAFETY: structure initialisée avec cbSize.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

/// Ouvre l'Explorateur sur le dossier du fichier, fichier sélectionné.
pub fn reveal(path: &std::path::Path) {
    let args = windows::core::HSTRING::from(format!("/select,\"{}\"", path.display()));
    // SAFETY: chaînes valides pendant l'appel.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("explorer.exe"),
            &args,
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}
