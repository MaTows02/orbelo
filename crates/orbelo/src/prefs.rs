//! Paramètres en vigueur, partagés entre le thread de l'interface et les
//! threads de travail.
//!
//! Chargés une fois au démarrage depuis `settings.ini` (dossier [`dir`])
//! (fichier texte, quelques centaines d'octets), modifiés par la fenêtre des
//! paramètres et lus au moment de chaque interaction : aucune surveillance de
//! fichier, aucun timer, aucune ressource au repos.

use settings::{Accent, Destination, Gpu, Key, Settings, Theme};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS};

/// Alt dans l'état des touches d'un glisser-déposer (absent des liaisons `windows`).
const MK_ALT: MODIFIERKEYS_FLAGS = MODIFIERKEYS_FLAGS(0x20);
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_MENU, VK_SHIFT};

static CURRENT: RwLock<Option<Arc<Settings>>> = RwLock::new(None);

/// Dossier des données locales d'Orbelo : `%LOCALAPPDATA%\Orbelo`, ou le
/// dossier `orbelo-data` à côté de l'exécutable (version portable : rien n'est
/// écrit dans le profil de l'utilisateur, hormis le démarrage avec Windows si
/// on l'active).
pub fn dir() -> PathBuf {
    static DIR: OnceLock<(PathBuf, bool)> = OnceLock::new();
    DIR.get_or_init(|| {
        let portable = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.join(install::PORTABLE_DATA)))
            .filter(|d| d.is_dir());
        match portable {
            Some(d) => (d, true),
            None => (
                std::env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(std::env::temp_dir)
                    .join("Orbelo"),
                false,
            ),
        }
    })
    .0
    .clone()
}

/// Version portable (données à côté de l'exécutable) ?
pub fn portable() -> bool {
    let d = dir();
    d.file_name().is_some_and(|n| n == install::PORTABLE_DATA)
}

pub fn file() -> PathBuf {
    dir().join("settings.ini")
}

pub fn history_file() -> PathBuf {
    dir().join("history.txt")
}

/// Charge les paramètres ; renvoie `true` au tout premier lancement.
pub fn init() -> bool {
    let path = file();
    let first = !path.exists();
    let s = Settings::load(&path);
    if first {
        if let Err(e) = s.save(&path) {
            log!("paramètres : écriture impossible ({e})");
        }
    }
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(s));
    first
}

/// Paramètres en vigueur (copie partagée, sans verrou tenu).
pub fn get() -> Arc<Settings> {
    CURRENT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

/// Modifie, enregistre et publie les paramètres. Désactiver l'historique
/// l'efface aussitôt.
pub fn update(f: impl FnOnce(&mut Settings)) -> Arc<Settings> {
    let mut s = (*get()).clone();
    f(&mut s);
    if let Err(e) = s.save(&file()) {
        log!("paramètres : écriture impossible ({e})");
    }
    if !s.history {
        let _ = settings::history_clear(&history_file());
    }
    let s = Arc::new(s);
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(s.clone());
    s
}

/// Thème clair pour l'interface (paramètre, ou thème des applications Windows).
pub fn light() -> bool {
    match get().theme {
        Theme::System => crate::sys::light_theme(),
        Theme::Light => true,
        Theme::Dark => false,
    }
}

/// Couleur d'accent en (r, g, b) 0..1.
pub fn accent() -> (f32, f32, f32) {
    accent_of(get().accent)
}

pub fn accent_of(a: Accent) -> (f32, f32, f32) {
    match a.rgb() {
        Some((r, g, b)) => (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0),
        None => crate::sys::accent(),
    }
}

/// Code de touche virtuelle (Raw Input) d'une touche de modification.
pub fn vk(k: Key) -> u16 {
    match k {
        Key::Shift => VK_SHIFT.0,
        Key::Ctrl => VK_CONTROL.0,
        Key::Alt => VK_MENU.0,
    }
}

/// Indicateur correspondant dans l'état des touches d'un glisser-déposer OLE.
pub fn mk(k: Key) -> MODIFIERKEYS_FLAGS {
    match k {
        Key::Shift => MK_SHIFT,
        Key::Ctrl => MK_CONTROL,
        Key::Alt => MK_ALT,
    }
}

/// Nom affiché d'une touche.
pub fn key_name(k: Key) -> &'static str {
    match k {
        Key::Shift => crate::i18n::t("Maj"),
        Key::Ctrl => "Ctrl",
        Key::Alt => "Alt",
    }
}

/// Rendu matériel du menu radial (`--gpu` force l'option).
pub fn menu_gpu(forced: bool) -> bool {
    forced || get().gpu == Gpu::On
}

/// Les éditeurs peuvent-ils utiliser le GPU ?
pub fn editor_gpu() -> bool {
    get().gpu != Gpu::Off
}

/// Options d'écriture des résultats. Un dossier choisi qui n'existe plus est
/// ignoré : le résultat est créé à côté de l'original.
pub fn output() -> engines::Output {
    let s = get();
    let folder = match s.destination {
        Destination::Folder => s.folder.clone().filter(|f| f.is_dir()),
        Destination::Original => None,
    };
    engines::Output {
        jpeg_quality: s.jpeg_quality,
        png: match s.png {
            settings::PngLevel::Fast => engines::PngLevel::Fast,
            settings::PngLevel::Balanced => engines::PngLevel::Balanced,
            settings::PngLevel::Max => engines::PngLevel::Max,
        },
        avif_quality: s.avif_quality,
        pdf_dpi: s.pdf_dpi.dpi(),
        max_side: s.max_side.pixels(),
        folder,
        naming: match s.naming {
            settings::Naming::English => engines::Naming::English,
            settings::Naming::French => engines::Naming::French,
            settings::Naming::Number => engines::Naming::Number,
        },
    }
}
