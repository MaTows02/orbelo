//! Fenêtre de l'installateur (contrôles Windows natifs, thème du système) et
//! étapes de l'installation.

use crate::{payload, unpack, Options, LICENSE};
use settings::i18n::{self, Lang};
use std::cell::RefCell;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, DeleteObject, EndPaint, GetSysColorBrush, SetBkMode, SetTextColor,
    UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_WINDOW, DEFAULT_CHARSET,
    DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS,
    PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    CheckDlgButton, InitCommonControlsEx, IsDlgButtonChecked, LoadIconWithScaleDown, BST_CHECKED,
    BST_UNCHECKED, ICC_PROGRESS_CLASS, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, PBM_SETPOS,
    PBS_SMOOTH, PROGRESS_CLASSW,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, FOS_FORCEFILESYSTEM,
    FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, DrawIconEx, GetMessageW,
    GetWindowTextLengthW, GetWindowTextW, IsDialogMessageW, LoadCursorW, MessageBoxW,
    PostQuitMessage, RegisterClassW, SendMessageW, SetWindowPos, SetWindowTextW, ShowWindow,
    SystemParametersInfoW, TranslateMessage, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON,
    DI_NORMAL, ES_AUTOHSCROLL, HICON, HMENU, IDC_ARROW, MB_ICONERROR, MSG, SPI_GETWORKAREA,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CTLCOLORSTATIC, WM_DESTROY,
    WM_DPICHANGED, WM_PAINT, WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE,
    WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

// ---- Langue -----------------------------------------------------------------------

fn lang() -> Lang {
    static LANG: OnceLock<Lang> = OnceLock::new();
    // SAFETY: fonction sans paramètre.
    *LANG.get_or_init(|| Lang::from_langid(unsafe { GetUserDefaultUILanguage() }))
}

fn t(fr: &'static str) -> &'static str {
    i18n::tr(lang(), fr)
}

fn tf(fr: &'static str, args: &[&dyn Display]) -> String {
    i18n::fill(t(fr), args)
}

// ---- Installation -----------------------------------------------------------------

/// Installe dans `dir` ; `step` reçoit l'avancement (0..100) et l'étape en cours.
/// Renvoie un avertissement à afficher si le menu court de Windows 11 n'a pas
/// pu être ajouté (l'installation, elle, a réussi).
fn install(
    o: &Options,
    dir: &Path,
    step: &mut dyn FnMut(u32, &str),
) -> std::result::Result<Option<String>, String> {
    if payload::EXE.is_empty() {
        return Err(t("Ce programme d'installation a été compilé sans l'application : utilisez celui produit par « cargo xtask dist ».").into());
    }
    step(5, t("Fermeture d'Orbelo s'il est ouvert…"));
    if !install::stop_running(Duration::from_secs(10)) {
        return Err(t("Orbelo est encore ouvert et n'a pas pu être fermé. Quittez-le depuis son icône (clic droit, Quitter), puis réessayez.").into());
    }
    step(15, t("Décompression…"));
    let damaged =
        || t("Le programme d'installation est endommagé : téléchargez-le à nouveau.").to_string();
    let exe = unpack(payload::EXE, payload::EXE_LEN).map_err(|_| damaged())?;
    let licenses = unpack(payload::LICENSES, payload::LICENSES_LEN).map_err(|_| damaged())?;
    let shell = unpack(payload::SHELL, payload::SHELL_LEN).map_err(|_| damaged())?;
    step(55, t("Copie des fichiers…"));
    install::write_files(
        dir,
        &[
            (install::EXE, &exe),
            (install::modern::DLL, &shell),
            ("LICENSE.txt", LICENSE.as_bytes()),
            ("THIRD-PARTY-LICENSES.txt", &licenses),
        ],
    )
    .map_err(|e| tf("Impossible d'écrire dans {} : {}", &[&dir.display(), &e]))?;
    let target = dir.join(install::EXE);
    step(75, t("Création des raccourcis…"));
    let description = t("Convertir et modifier des fichiers depuis le curseur");
    let shortcut_error =
        |e: windows::core::Error| tf("Raccourci impossible à créer : {}", &[&e.message()]);
    if let Some(lnk) = install::start_menu_shortcut() {
        install::create_shortcut(&lnk, &target, description).map_err(shortcut_error)?;
    }
    if let Some(lnk) = install::desktop_shortcut() {
        if o.desktop {
            install::create_shortcut(&lnk, &target, description).map_err(shortcut_error)?;
        } else {
            let _ = std::fs::remove_file(&lnk);
        }
    }
    step(90, t("Inscription dans Windows…"));
    let size = (exe.len() + shell.len() + LICENSE.len() + licenses.len()) as u64;
    let reg_error =
        |e: windows::core::Error| tf("Inscription dans Windows impossible : {}", &[&e.message()]);
    install::register(dir, size).map_err(reg_error)?;
    install::set_autostart(o.autostart.then_some(target.as_path())).map_err(reg_error)?;
    let mut note = None;
    // Menu court de Windows 11 : paquet inscrit avec l'accord administrateur.
    // Déjà inscrit (mise à jour) : rien à refaire, la DLL vient d'être remplacée.
    if o.modern_menu && install::is_windows_11() && install::modern_menu_registered() != Some(true)
    {
        step(
            95,
            t("Ajout au menu du clic droit de Windows 11 : acceptez la demande de Windows…"),
        );
        note = match install::register_modern_menu(dir) {
            Ok(()) => None,
            Err(install::ModernMenuError::Cancelled) => Some(t("Menu court de Windows 11 non ajouté (accord refusé) : activez-le plus tard dans les paramètres d'Orbelo.").to_string()),
            Err(install::ModernMenuError::Failed(m)) => Some(tf(
                "Menu court de Windows 11 non ajouté : {}. Orbelo reste dans « Afficher d'autres options ».",
                &[&m],
            )),
        };
    }
    step(100, t("Terminé."));
    Ok(note)
}

pub fn main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // SAFETY: initialisation COM du thread principal (raccourcis, choix de dossier).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let opts = match Options::parse(&args) {
        Ok(o) => o,
        Err(bad) => {
            if !args.iter().any(|a| a == "/S" || a == "--silent") {
                error_box(None, &tf("Option inconnue ou invalide : {}", &[&bad]));
            }
            return 2;
        }
    };
    if opts.silent {
        let dir = opts.dir.clone().unwrap_or_else(default_dir);
        return match install(&opts, &dir, &mut |_, _| {}) {
            Ok(_) => {
                if opts.launch {
                    let _ = install::launch(&dir.join(install::EXE));
                }
                0
            }
            Err(_) => 1,
        };
    }
    match gui(opts) {
        Ok(code) => code,
        Err(e) => {
            error_box(None, &e.message());
            1
        }
    }
}

fn default_dir() -> PathBuf {
    install::installed_dir().unwrap_or_else(install::default_dir)
}

fn error_box(owner: Option<HWND>, text: &str) {
    // SAFETY: chaînes HSTRING valides pendant l'appel.
    unsafe {
        MessageBoxW(
            owner,
            &HSTRING::from(text),
            &HSTRING::from(t("Installation d'Orbelo")),
            MB_ICONERROR,
        );
    }
}

// ---- Fenêtre ------------------------------------------------------------------------

const ID_DIR: i32 = 101;
const ID_BROWSE: i32 = 102;
const ID_AUTOSTART: i32 = 103;
const ID_DESKTOP: i32 = 104;
const ID_LAUNCH: i32 = 105;
const ID_PROGRESS: i32 = 106;
const ID_STATUS: i32 = 107;
const ID_TITLE: i32 = 108;
const ID_SUB: i32 = 109;
const ID_LABEL: i32 = 110;
const ID_NOTE: i32 = 111;
const ID_MODERN: i32 = 112;
const ID_OK: i32 = 1; // IDOK : Entrée
const ID_CANCEL: i32 = 2; // IDCANCEL : Échap

/// Taille de la zone cliente, en pixels à 96 ppp.
const CLIENT_W: i32 = 520;
const CLIENT_H: i32 = 410;
const ICON: i32 = 48;

/// Position (x, y, largeur, hauteur) de chaque contrôle, à 96 ppp.
const LAYOUT: &[(i32, [i32; 4])] = &[
    (ID_TITLE, [88, 22, 408, 28]),
    (ID_SUB, [88, 52, 408, 38]),
    (ID_LABEL, [24, 100, 472, 20]),
    (ID_DIR, [24, 122, 376, 26]),
    (ID_BROWSE, [408, 121, 88, 28]),
    (ID_NOTE, [24, 154, 472, 36]),
    (ID_AUTOSTART, [24, 196, 472, 22]),
    (ID_DESKTOP, [24, 222, 472, 22]),
    (ID_LAUNCH, [24, 248, 472, 22]),
    (ID_MODERN, [24, 274, 472, 22]),
    (ID_PROGRESS, [24, 310, 472, 12]),
    (ID_STATUS, [24, 328, 472, 34]),
    (ID_OK, [300, 366, 96, 30]),
    (ID_CANCEL, [404, 366, 92, 30]),
];

struct Ui {
    dpi: u32,
    font: HFONT,
    bold: HFONT,
    icon: Option<HICON>,
    opts: Options,
    /// `Some(code)` une fois l'installation terminée (réussie ou non).
    done: Option<i32>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn scale(v: i32, dpi: u32) -> i32 {
    (v as i64 * dpi as i64 / 96) as i32
}

fn hinstance() -> HINSTANCE {
    // SAFETY: module du processus, toujours valide.
    unsafe { GetModuleHandleW(None).map(Into::into).unwrap_or_default() }
}

fn item(hwnd: HWND, id: i32) -> HWND {
    // SAFETY: fenêtre valide ; renvoie un handle nul si l'enfant n'existe pas.
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetDlgItem(Some(hwnd), id).unwrap_or_default()
    }
}

fn fonts(dpi: u32) -> (HFONT, HFONT) {
    let make = |pt: i32, weight: i32| {
        // SAFETY: nom de police statique, paramètres valides.
        unsafe {
            CreateFontW(
                -(pt * dpi as i32 / 72),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                w!("Segoe UI"),
            )
        }
    };
    (make(9, FW_NORMAL.0 as i32), make(15, FW_SEMIBOLD.0 as i32))
}

fn gui(opts: Options) -> Result<i32> {
    // SAFETY: création de fenêtres et boucle de messages standard sur ce thread.
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES | ICC_PROGRESS_CLASS,
        };
        let _ = InitCommonControlsEx(&icc);
        let hinst = hinstance();
        let class = w!("Orbelo.Setup");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc_),
            hInstance: hinst,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            hIcon: windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                Some(hinst),
                make_int_resource(1),
            )
            .unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let dpi = GetDpiForSystem().max(96);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let (w, h) = outer_size(style, dpi);
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let x = work.left + ((work.right - work.left) - w) / 2;
        let y = work.top + ((work.bottom - work.top) - h) / 2;
        let title = tf("Installation d'Orbelo {}", &[&install::VERSION]);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            &HSTRING::from(title),
            style,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hinst),
            None,
        )?;
        let dpi = GetDpiForWindow(hwnd).max(96);
        let (font, bold) = fonts(dpi);
        UI.with(|u| {
            *u.borrow_mut() = Some(Ui {
                dpi,
                font,
                bold,
                icon: load_icon(dpi),
                opts: opts.clone(),
                done: None,
            })
        });
        create_controls(hwnd, &opts);
        layout(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetFocus(Some(item(hwnd, ID_OK)));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if IsDialogMessageW(hwnd, &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let code = UI.with(|u| {
            u.borrow_mut().take().map(|ui| {
                let _ = DeleteObject(ui.font.into());
                let _ = DeleteObject(ui.bold.into());
                ui.done.unwrap_or(2)
            })
        });
        Ok(code.unwrap_or(2))
    }
}

fn outer_size(style: WINDOW_STYLE, dpi: u32) -> (i32, i32) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: scale(CLIENT_W, dpi),
        bottom: scale(CLIENT_H, dpi),
    };
    // SAFETY: rectangle local valide.
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), dpi);
    }
    (r.right - r.left, r.bottom - r.top)
}

fn load_icon(dpi: u32) -> Option<HICON> {
    let size = scale(ICON, dpi);
    // SAFETY: ressource d'icône n° 1 de cet exécutable.
    unsafe { LoadIconWithScaleDown(Some(hinstance()), make_int_resource(1), size, size).ok() }
}

fn create_controls(hwnd: HWND, o: &Options) {
    let dir = o.dir.clone().unwrap_or_else(default_dir);
    let update = install::installed_version();
    let title = match &update {
        Some(v) if v != install::VERSION => {
            tf("Mettre à jour Orbelo {} vers {}", &[v, &install::VERSION])
        }
        Some(_) => tf("Réinstaller Orbelo {}", &[&install::VERSION]),
        None => tf("Installer Orbelo {}", &[&install::VERSION]),
    };
    let child = |class: PCWSTR, text: &str, id: i32, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE| {
        // SAFETY: fenêtre parente valide ; classes système enregistrées.
        unsafe {
            let _ = CreateWindowExW(
                ex,
                class,
                &HSTRING::from(text),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                Some(hwnd),
                Some(HMENU(id as isize as *mut _)),
                Some(hinstance()),
                None,
            );
        }
    };
    let none = WINDOW_STYLE(0);
    let no_ex = WINDOW_EX_STYLE(0);
    let tab = WS_TABSTOP;
    child(w!("STATIC"), &title, ID_TITLE, none, no_ex);
    child(
        w!("STATIC"),
        t("Convertir et modifier des fichiers depuis le curseur. 100 % hors ligne, aucune télémétrie."),
        ID_SUB,
        none,
        no_ex,
    );
    child(
        w!("STATIC"),
        t("Dossier d'installation"),
        ID_LABEL,
        none,
        no_ex,
    );
    child(
        w!("EDIT"),
        &dir.display().to_string(),
        ID_DIR,
        tab | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        WS_EX_CLIENTEDGE,
    );
    child(
        w!("BUTTON"),
        t("Parcourir…"),
        ID_BROWSE,
        tab | WINDOW_STYLE(BS_PUSHBUTTON as u32),
        no_ex,
    );
    child(
        w!("STATIC"),
        t("Pour votre compte uniquement, sans droits administrateur. Rien n'est téléchargé : tout est dans ce fichier."),
        ID_NOTE,
        none,
        no_ex,
    );
    let check = tab | WINDOW_STYLE(BS_AUTOCHECKBOX as u32);
    child(
        w!("BUTTON"),
        t("Démarrer Orbelo avec Windows"),
        ID_AUTOSTART,
        check,
        no_ex,
    );
    child(
        w!("BUTTON"),
        t("Créer un raccourci sur le Bureau"),
        ID_DESKTOP,
        check,
        no_ex,
    );
    child(
        w!("BUTTON"),
        t("Lancer Orbelo à la fin de l'installation"),
        ID_LAUNCH,
        check,
        no_ex,
    );
    child(
        w!("BUTTON"),
        t("Orbelo dans le menu court du clic droit (accord administrateur)"),
        ID_MODERN,
        check,
        no_ex,
    );
    child(
        PROGRESS_CLASSW,
        "",
        ID_PROGRESS,
        WINDOW_STYLE(PBS_SMOOTH),
        no_ex,
    );
    child(w!("STATIC"), "", ID_STATUS, none, no_ex);
    let install_label = if update.is_some() {
        t("Mettre à jour")
    } else {
        t("Installer")
    };
    child(
        w!("BUTTON"),
        install_label,
        ID_OK,
        tab | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
        no_ex,
    );
    child(
        w!("BUTTON"),
        t("Annuler"),
        ID_CANCEL,
        tab | WINDOW_STYLE(BS_PUSHBUTTON as u32),
        no_ex,
    );
    let set = |id, on: bool| {
        // SAFETY: case à cocher enfant de `hwnd`.
        unsafe {
            let _ = CheckDlgButton(hwnd, id, if on { BST_CHECKED } else { BST_UNCHECKED });
        }
    };
    set(ID_AUTOSTART, o.autostart);
    set(ID_DESKTOP, o.desktop);
    set(ID_LAUNCH, o.launch);
    set(ID_MODERN, o.modern_menu);
    // SAFETY: contrôles enfants de `hwnd`.
    unsafe {
        let _ = ShowWindow(item(hwnd, ID_PROGRESS), SW_HIDE);
        // Le menu court n'existe que sous Windows 11.
        if !install::is_windows_11() {
            let _ = ShowWindow(item(hwnd, ID_MODERN), SW_HIDE);
        }
    }
}

/// Place les contrôles et leur police selon la résolution de la fenêtre.
fn layout(hwnd: HWND) {
    let Some((dpi, font, bold)) = UI.with(|u| u.borrow().as_ref().map(|u| (u.dpi, u.font, u.bold)))
    else {
        return;
    };
    for &(id, [x, y, w, h]) in LAYOUT {
        let c = item(hwnd, id);
        // SAFETY: contrôles enfants de `hwnd`, polices vivantes tant que l'interface existe.
        unsafe {
            let _ = SetWindowPos(
                c,
                None,
                scale(x, dpi),
                scale(y, dpi),
                scale(w, dpi),
                scale(h, dpi),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let f = if id == ID_TITLE { bold } else { font };
            SendMessageW(c, WM_SETFONT, Some(WPARAM(f.0 as usize)), Some(LPARAM(1)));
        }
    }
}

fn text_of(hwnd: HWND, id: i32) -> String {
    let c = item(hwnd, id);
    // SAFETY: tampon dimensionné d'après la longueur du texte.
    unsafe {
        let n = GetWindowTextLengthW(c).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        let got = GetWindowTextW(c, &mut buf).max(0) as usize;
        String::from_utf16_lossy(&buf[..got])
    }
}

fn set_text(hwnd: HWND, id: i32, text: &str) {
    // SAFETY: contrôle enfant de `hwnd`.
    unsafe {
        let _ = SetWindowTextW(item(hwnd, id), &HSTRING::from(text));
    }
}

fn checked(hwnd: HWND, id: i32) -> bool {
    // SAFETY: case à cocher enfant de `hwnd`.
    unsafe { IsDlgButtonChecked(hwnd, id) == BST_CHECKED.0 }
}

fn enable(hwnd: HWND, ids: &[i32], on: bool) {
    for &id in ids {
        // SAFETY: contrôles enfants de `hwnd`.
        unsafe {
            let _ = EnableWindow(item(hwnd, id), on);
        }
    }
}

fn pick_folder(owner: HWND, start: &Path) -> Option<PathBuf> {
    // SAFETY: objet COM in-process du Shell sur ce thread STA ; la chaîne
    // renvoyée par GetDisplayName est libérée par CoTaskMemFree.
    unsafe {
        let dlg: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .ok()?;
        let _ = dlg.SetTitle(&HSTRING::from(t("Dossier d'installation")));
        if let Some(dir) = start.ancestors().find(|d| d.is_dir()) {
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                &HSTRING::from(dir.as_os_str()),
                None,
            ) {
                let _ = dlg.SetFolder(&item);
            }
        }
        dlg.Show(Some(owner)).ok()?;
        let item = dlg.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

fn on_install(hwnd: HWND) {
    if UI.with(|u| u.borrow().as_ref().is_some_and(|u| u.done.is_some())) {
        // Déjà terminé : le bouton « Terminer » ferme la fenêtre.
        // SAFETY: fenêtre de ce thread.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    }
    let dir = PathBuf::from(text_of(hwnd, ID_DIR).trim());
    if !dir.is_absolute() {
        set_text(hwnd, ID_STATUS, t("Indiquez un dossier complet, par exemple C:\\Users\\vous\\AppData\\Local\\Programs\\Orbelo."));
        return;
    }
    let mut o = UI
        .with(|u| u.borrow().as_ref().map(|u| u.opts.clone()))
        .unwrap_or_default();
    o.autostart = checked(hwnd, ID_AUTOSTART);
    o.desktop = checked(hwnd, ID_DESKTOP);
    o.launch = checked(hwnd, ID_LAUNCH);
    o.modern_menu = checked(hwnd, ID_MODERN);
    let all = [
        ID_DIR,
        ID_BROWSE,
        ID_AUTOSTART,
        ID_DESKTOP,
        ID_LAUNCH,
        ID_MODERN,
        ID_OK,
        ID_CANCEL,
    ];
    enable(hwnd, &all, false);
    let progress = item(hwnd, ID_PROGRESS);
    // SAFETY: contrôles enfants de `hwnd` ; l'installation s'exécute sur ce
    // thread, l'affichage est rafraîchi à chaque étape.
    unsafe {
        let _ = ShowWindow(progress, SW_SHOW);
    }
    let r = install(&o, &dir, &mut |pct, what| {
        set_text(hwnd, ID_STATUS, what);
        // SAFETY: voir ci-dessus.
        unsafe {
            SendMessageW(progress, PBM_SETPOS, Some(WPARAM(pct as usize)), None);
            let _ = UpdateWindow(hwnd);
        }
    });
    match r {
        Ok(note) => {
            let launched = o.launch && install::launch(&dir.join(install::EXE)).is_ok();
            let done = if launched {
                t("Orbelo est installé et lancé : glissez un fichier, appuyez sur Maj sans lâcher, puis relâchez sur une action.")
            } else {
                t("Orbelo est installé. Lancez-le depuis le menu Démarrer.")
            };
            set_text(
                hwnd,
                ID_STATUS,
                &match note {
                    Some(n) => n,
                    None => done.to_string(),
                },
            );
            set_text(hwnd, ID_OK, t("Terminer"));
            enable(hwnd, &[ID_OK], true);
            // SAFETY: contrôle enfant de `hwnd`.
            unsafe {
                let _ = ShowWindow(item(hwnd, ID_CANCEL), SW_HIDE);
                let _ = SetFocus(Some(item(hwnd, ID_OK)));
            }
            UI.with(|u| {
                if let Some(u) = u.borrow_mut().as_mut() {
                    u.done = Some(0);
                }
            });
        }
        Err(e) => {
            // SAFETY: contrôle enfant de `hwnd`.
            unsafe {
                let _ = ShowWindow(progress, SW_HIDE);
            }
            set_text(hwnd, ID_STATUS, &e);
            enable(hwnd, &all, true);
        }
    }
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: procédure de fenêtre appelée par Windows sur le thread de la boucle.
    unsafe {
        match msg {
            WM_COMMAND => {
                let id = (wp.0 & 0xFFFF) as i32;
                match id {
                    ID_OK => on_install(hwnd),
                    ID_CANCEL => {
                        let _ = DestroyWindow(hwnd);
                    }
                    ID_BROWSE => {
                        let current = PathBuf::from(text_of(hwnd, ID_DIR).trim());
                        if let Some(p) = pick_folder(hwnd, &current) {
                            set_text(
                                hwnd,
                                ID_DIR,
                                &install::with_app_folder(&p).display().to_string(),
                            );
                        }
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC => {
                // Textes et cases à cocher sur le fond blanc de la fenêtre.
                let hdc = HDC(wp.0 as *mut _);
                SetBkMode(hdc, TRANSPARENT);
                let _ = SetTextColor(hdc, COLORREF(0x0020_2020));
                LRESULT(GetSysColorBrush(COLOR_WINDOW).0 as isize)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                if let Some((icon, dpi)) =
                    UI.with(|u| u.borrow().as_ref().and_then(|u| u.icon.map(|i| (i, u.dpi))))
                {
                    let s = scale(ICON, dpi);
                    let _ = DrawIconEx(
                        hdc,
                        scale(24, dpi),
                        scale(22, dpi),
                        icon,
                        s,
                        s,
                        0,
                        Some(HBRUSH::default()),
                        DI_NORMAL,
                    );
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let dpi = (wp.0 >> 16) as u32 & 0xFFFF;
                let r = &*(lp.0 as *const RECT);
                let (font, bold) = fonts(dpi);
                UI.with(|u| {
                    if let Some(u) = u.borrow_mut().as_mut() {
                        let _ = DeleteObject(u.font.into());
                        let _ = DeleteObject(u.bold.into());
                        u.font = font;
                        u.bold = bold;
                        u.dpi = dpi;
                        u.icon = load_icon(dpi);
                    }
                });
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                layout(hwnd);
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Équivalent de MAKEINTRESOURCEW : identifiant numérique de ressource.
fn make_int_resource(id: u16) -> PCWSTR {
    PCWSTR(usize::from(id) as *const u16)
}
