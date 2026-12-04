//! Automatisation documentée du Shell (IShellWindows) : vue du Bureau,
//! lancement d'un programme sans élévation, élévation du processus.
//! Suppose COM initialisé sur le thread appelant.

use std::mem::ManuallyDrop;
use std::path::Path;
use windows::core::{Interface, Result, BSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Com::{
    CoCreateInstance, IDispatch, IServiceProvider, CLSCTX_LOCAL_SERVER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::Variant::{VariantClear, VARIANT, VT_BSTR, VT_I4};
use windows::Win32::UI::Shell::{
    IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, SID_STopLevelBrowser,
    ShellWindows, CSIDL_DESKTOP, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};

/// VARIANT entier 32 bits.
pub fn variant_i4(v: i32) -> VARIANT {
    let mut x = VARIANT::default();
    // SAFETY: écriture du type puis du champ correspondant de l'union.
    unsafe {
        let inner = &mut *x.Anonymous.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = v;
    }
    x
}

/// VARIANT chaîne (à libérer par `VariantClear`).
fn variant_str(s: &str) -> VARIANT {
    let mut x = VARIANT::default();
    // SAFETY: écriture du type puis du champ correspondant de l'union.
    unsafe {
        let inner = &mut *x.Anonymous.Anonymous;
        inner.vt = VT_BSTR;
        inner.Anonymous.bstrVal = ManuallyDrop::new(BSTR::from(s));
    }
    x
}

/// Fenêtres de l'Explorateur et du Bureau (objet ShellWindows).
pub fn shell_windows() -> Result<IShellWindows> {
    // SAFETY: objet COM standard du Shell, hors processus.
    unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER) }
}

/// Navigateur du Shell (IShellBrowser) d'une fenêtre de ShellWindows.
pub fn browser_of(disp: &IDispatch) -> Result<IShellBrowser> {
    let sp: IServiceProvider = disp.cast()?;
    // SAFETY: service documenté des fenêtres de l'Explorateur.
    unsafe { sp.QueryService(&SID_STopLevelBrowser) }
}

/// Navigateur du Shell du Bureau.
pub fn desktop_browser(windows: &IShellWindows) -> Result<IShellBrowser> {
    let loc = variant_i4(CSIDL_DESKTOP as i32);
    let empty = VARIANT::default();
    let mut hwnd = 0i32;
    // SAFETY: VARIANT valides pendant l'appel.
    let disp =
        unsafe { windows.FindWindowSW(&loc, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)? };
    browser_of(&disp)
}

/// Le processus courant est-il élevé (administrateur) ?
pub fn is_elevated() -> bool {
    let mut token = HANDLE::default();
    // SAFETY: jeton du processus courant, fermé avant de sortir.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut e as *mut _ as *mut _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && e.TokenIsElevated != 0
    }
}

/// Lance `exe` par l'Explorateur, donc avec les droits normaux de
/// l'utilisateur même si ce processus est élevé : une application élevée ne
/// reçoit pas les glisser-déposer de l'Explorateur.
pub fn launch_unelevated(exe: &Path) -> Result<()> {
    let windows = shell_windows()?;
    let browser = desktop_browser(&windows)?;
    // SAFETY: appels COM documentés ; VARIANT libérés après usage.
    unsafe {
        let view = browser.QueryActiveShellView()?;
        let bg: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
        let folder: IShellFolderViewDual = bg.cast()?;
        let app: IShellDispatch2 = folder.Application()?.cast()?;
        let empty = VARIANT::default();
        let mut dir = variant_str(
            &exe.parent()
                .map(|d| d.display().to_string())
                .unwrap_or_default(),
        );
        let show = variant_i4(1); // SW_SHOWNORMAL
        let r = app.ShellExecute(
            &BSTR::from(exe.display().to_string()),
            &empty,
            &dir,
            &empty,
            &show,
        );
        let _ = VariantClear(&mut dir);
        r
    }
}
