//! Fichiers sélectionnés dans la fenêtre de l'Explorateur au premier plan, ou
//! sur le Bureau, lus par l'automatisation documentée du Shell
//! (IShellWindows → IShellBrowser → IFolderView2). Aucune injection : ce sont
//! des appels COM vers l'Explorateur, faits seulement quand l'utilisateur
//! appuie sur la touche d'activation.

use crate::sys;
use std::path::PathBuf;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{IFolderView2, IShellBrowser, IWebBrowserApp, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Explorer(HWND),
    Desktop,
}

/// La fenêtre au premier plan est-elle l'Explorateur ou le Bureau, avec le
/// focus dans la liste des fichiers (et non dans un champ de saisie : renommage,
/// barre d'adresse, recherche) ?
pub fn target() -> Option<Target> {
    // SAFETY: appels sans pointeur, ou structure locale correctement dimensionnée.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return None;
        }
        let t = match sys::class_name(fg).as_str() {
            "CabinetWClass" | "ExploreWClass" => Target::Explorer(fg),
            "Progman" | "WorkerW" => Target::Desktop,
            _ => return None,
        };
        let tid = GetWindowThreadProcessId(fg, None);
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        GetGUIThreadInfo(tid, &mut gui).ok()?;
        matches!(
            sys::class_name(gui.hwndFocus).as_str(),
            "DirectUIHWND" | "SysListView32" | "SHELLDLL_DefView"
        )
        .then_some(t)
    }
}

/// Navigateur du Shell de la fenêtre visée (onglet actif sous Windows 11).
fn browser(t: Target) -> windows::core::Result<IShellBrowser> {
    let windows = install::shell::shell_windows()?;
    let Target::Explorer(top) = t else {
        return install::shell::desktop_browser(&windows);
    };
    // Onglets de Windows 11 : tous partagent la fenêtre principale ; l'onglet
    // affiché est la première fenêtre « ShellTabWindowClass ».
    // SAFETY: recherche d'une fenêtre enfant, chaînes statiques.
    let tab =
        unsafe { FindWindowExW(Some(top), None, w!("ShellTabWindowClass"), PCWSTR::null()) }.ok();
    let mut fallback = None;
    // SAFETY: appels COM documentés vers l'Explorateur.
    unsafe {
        let n = windows.Count()?;
        for i in 0..n {
            let Ok(disp) = windows.Item(&install::shell::variant_i4(i)) else {
                continue;
            };
            let Ok(app) = disp.cast::<IWebBrowserApp>() else {
                continue;
            };
            if app.HWND().map(|h| h.0).ok() != Some(top.0 as isize) {
                continue;
            }
            let Ok(b) = install::shell::browser_of(&disp) else {
                continue;
            };
            match tab {
                Some(tab) if b.GetWindow().ok() != Some(tab) => {
                    fallback.get_or_insert(b);
                }
                _ => return Ok(b),
            }
        }
    }
    fallback.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))
}

/// Chemins des éléments sélectionnés (seulement les vrais fichiers).
pub fn selected_files(t: Target) -> windows::core::Result<Vec<PathBuf>> {
    let b = browser(t)?;
    let mut out = Vec::new();
    // SAFETY: appels COM documentés ; chaînes libérées par CoTaskMemFree.
    unsafe {
        let view = b.QueryActiveShellView()?;
        let fv: IFolderView2 = view.cast()?;
        let Ok(items) = fv.GetSelection(false) else {
            return Ok(out); // aucune sélection
        };
        let n = items.GetCount()?;
        for i in 0..n.min(10_000) {
            let Ok(item) = items.GetItemAt(i) else {
                continue;
            };
            if let Ok(p) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                let path = PathBuf::from(s);
                if path.is_file() {
                    out.push(path);
                }
            }
        }
    }
    Ok(out)
}
