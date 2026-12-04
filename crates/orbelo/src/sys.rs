//! Petites requêtes système, toutes appelées uniquement au moment d'une
//! interaction (jamais au repos).

use radial_core::Rect;
use std::sync::OnceLock;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, GWL_STYLE, WS_CAPTION,
    WS_MAXIMIZE,
};

/// Horodatage haute résolution (ticks QPC).
pub fn now() -> i64 {
    let mut v = 0i64;
    // SAFETY: pointeur valide vers un i64 local ; l'appel ne peut pas échouer depuis XP.
    unsafe {
        let _ = QueryPerformanceCounter(&mut v);
    }
    v
}

/// Durée en millisecondes entre deux horodatages QPC.
pub fn ms(from: i64, to: i64) -> f64 {
    static FREQ: OnceLock<i64> = OnceLock::new();
    let f = *FREQ.get_or_init(|| {
        let mut f = 0i64;
        // SAFETY: pointeur valide vers un i64 local.
        unsafe {
            let _ = QueryPerformanceFrequency(&mut f);
        }
        f.max(1)
    });
    (to - from) as f64 * 1000.0 / f as f64
}

/// Un bouton de souris est-il physiquement enfoncé ? (lecture d'état ponctuelle)
pub fn mouse_button_down() -> bool {
    // SAFETY: fonction sans pointeur ; renvoie l'état asynchrone de la touche.
    unsafe {
        GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0
    }
}

/// Classe de fenêtre (« CabinetWClass » pour l'Explorateur).
pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    // SAFETY: tampon local de 128 caractères.
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Fenêtres du Shell : Explorateur, Bureau, barre des tâches. Jamais
/// considérées comme une application plein écran.
pub fn is_shell_class(class: &str) -> bool {
    matches!(
        class,
        "CabinetWClass"
            | "ExploreWClass"
            | "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
    )
}

/// Une application plein écran (jeu, vidéo, présentation) est-elle au
/// premier plan ? Renvoie la raison, pour le journal. Dans ce cas Orbelo ne
/// s'arme pas.
///
/// L'état global de Windows (QUNS_BUSY) n'est pas utilisé seul : il signale
/// aussi une vidéo plein écran sur un autre écran, ou un fond d'écran animé,
/// alors que l'utilisateur glisse un fichier depuis l'Explorateur.
pub fn fullscreen_busy() -> Option<String> {
    // SAFETY: appels sans pointeur, ou structures locales correctement dimensionnées.
    unsafe {
        let fg = GetForegroundWindow();
        let class = class_name(fg);
        if fg.is_invalid() || is_shell_class(&class) {
            return None;
        }
        if let Ok(s) = SHQueryUserNotificationState() {
            if s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE {
                return Some(format!("état Windows {} ({class})", s.0));
            }
        }
        // Fenêtre sans bordure qui couvre tout son écran (jeu « plein écran fenêtré »).
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return None;
        }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return None;
        }
        let m = info.rcMonitor;
        let covers =
            r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        let captionless = style & WS_CAPTION.0 != WS_CAPTION.0;
        // Une fenêtre agrandie (barre des tâches masquée) n'est pas un jeu plein écran.
        let maximized = style & WS_MAXIMIZE.0 != 0;
        (covers && captionless && !maximized).then(|| format!("fenêtre plein écran ({class})"))
    }
}

/// Zone de travail et facteur d'échelle du moniteur contenant `pt`.
pub fn monitor_at(pt: POINT) -> (Rect, f32) {
    // SAFETY: structures locales correctement dimensionnées (cbSize renseigné).
    unsafe {
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(mon, &mut info).as_bool() {
            info.rcWork
        } else {
            RECT {
                left: pt.x - 2000,
                top: pt.y - 2000,
                right: pt.x + 2000,
                bottom: pt.y + 2000,
            }
        };
        let (mut dx, mut dy) = (96u32, 96u32);
        let scale = if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() {
            dx as f32 / 96.0
        } else {
            1.0
        };
        (
            Rect {
                left: work.left,
                top: work.top,
                right: work.right,
                bottom: work.bottom,
            },
            scale,
        )
    }
}

/// Valeur DWORD de la clé de personnalisation du thème (registre utilisateur).
fn personalize(name: PCWSTR) -> Option<u32> {
    let mut v = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: tampon de 4 octets et taille cohérente pour une valeur REG_DWORD.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    r.is_ok().then_some(v)
}

/// Thème des applications (clair/sombre).
pub fn light_theme() -> bool {
    personalize(w!("AppsUseLightTheme")).is_some_and(|v| v != 0)
}

/// Thème de la barre des tâches (indépendant de celui des applications).
pub fn light_taskbar() -> bool {
    personalize(w!("SystemUsesLightTheme")).is_some_and(|v| v != 0)
}

/// Couleur d'accentuation de DWM, en (r, g, b) 0..1.
pub fn accent() -> (f32, f32, f32) {
    let mut c = 0u32;
    let mut opaque = Default::default();
    // SAFETY: pointeurs valides vers des variables locales.
    if unsafe { DwmGetColorizationColor(&mut c, &mut opaque) }.is_err() {
        return (0.0, 0.47, 0.83);
    }
    let r = ((c >> 16) & 0xFF) as f32 / 255.0;
    let g = ((c >> 8) & 0xFF) as f32 / 255.0;
    let b = (c & 0xFF) as f32 / 255.0;
    (r, g, b)
}

/// Orbelo est-il inscrit au démarrage de la session (clé Run de l'utilisateur) ?
pub fn autostart() -> bool {
    install::autostart_command().is_some()
}

/// Inscrit (chemin actuel de l'exécutable, entre guillemets) ou retire Orbelo
/// du démarrage de la session. Aucun droit administrateur : clé de l'utilisateur.
pub fn set_autostart(on: bool) -> windows::core::Result<()> {
    if !on {
        return install::set_autostart(None);
    }
    let exe = std::env::current_exe().map_err(|e| {
        windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string())
    })?;
    install::set_autostart(Some(&exe))
}

/// Numéro de build de Windows (22000 et plus : Windows 11). L'exécutable
/// déclare Windows 10/11 dans son manifeste : la valeur n'est pas maquillée.
pub fn windows_build() -> u32 {
    use windows::Win32::System::SystemInformation::{GetVersionExW, OSVERSIONINFOW};
    static BUILD: OnceLock<u32> = OnceLock::new();
    *BUILD.get_or_init(|| {
        let mut v = OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        // SAFETY: structure initialisée avec sa taille.
        #[allow(deprecated)]
        let r = unsafe { GetVersionExW(&mut v) };
        if r.is_ok() {
            v.dwBuildNumber
        } else {
            0
        }
    })
}

/// Windows 11 ou plus récent.
pub fn is_windows_11() -> bool {
    windows_build() >= 22_000
}
