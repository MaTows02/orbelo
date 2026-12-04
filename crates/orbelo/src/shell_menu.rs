//! Sous-menu « Orbelo » du clic droit de l'Explorateur et commandes `--run`.
//!
//! Deux présentations, mêmes actions :
//! - menu classique (« Afficher d'autres options » sous Windows 11, menu
//!   unique sous Windows 10) : verbes statiques du registre de l'utilisateur
//!   (crate `install`), sans DLL ;
//! - menu court de Windows 11 : paquet clairsemé enregistré une fois (une
//!   demande UAC) qui déclare `orbelo_shell.dll` ; cette DLL lit le fichier
//!   `orbelo-menu.txt` écrit ici par `sync()`. Quand ce paquet est présent,
//!   les verbes classiques sont retirés pour ne pas afficher Orbelo deux fois.
//!
//! Chaque commande lance `orbelo.exe --run <action> "<fichier>"`. L'Explorateur lance une
//! commande par fichier sélectionné : chacune transmet son fichier à
//! l'instance en cours (WM_COPYDATA), qui regroupe les fichiers arrivés dans
//! un court délai en une seule tâche.

use crate::i18n::t;
use crate::{jobs, notify, prefs};
use engines::{Category, Op};
use install::MenuNode;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, KillTimer, PostMessageW,
    SendMessageTimeoutW, SetTimer, SMTO_ABORTIFHUNG, WM_COPYDATA,
};

/// Marque des messages WM_COPYDATA d'Orbelo (« ORBL »).
pub const COPYDATA_RUN: usize = 0x4F52_424C;
/// Timer de regroupement (seulement après une commande, jamais au repos).
pub const TIMER_BATCH: usize = 41;
const BATCH_MS: u32 = 300;

thread_local! {
    static PENDING: RefCell<Vec<(String, Vec<PathBuf>)>> = const { RefCell::new(Vec::new()) };
}

/// Résultat d'une activation ou d'un retrait du menu court de Windows 11,
/// posté au puits : WPARAM = [`ModernResult`] en nombre.
pub const WM_MODERN_MENU: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 22;

/// État du paquet du menu court de Windows 11 (voir `install::modern`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modern {
    /// Pas encore vérifié (PowerShell interrogé au démarrage).
    Unknown = 0,
    Off = 1,
    On = 2,
    /// Activation ou retrait en cours.
    Busy = 3,
}

static MODERN: AtomicU8 = AtomicU8::new(Modern::Unknown as u8);

pub fn modern() -> Modern {
    match MODERN.load(Ordering::Relaxed) {
        1 => Modern::Off,
        2 => Modern::On,
        3 => Modern::Busy,
        _ => Modern::Unknown,
    }
}

fn set_modern(m: Modern) {
    MODERN.store(m as u8, Ordering::Relaxed);
}

/// Issue d'une demande de l'utilisateur (WPARAM de [`WM_MODERN_MENU`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModernResult {
    Added = 0,
    Removed = 1,
    Cancelled = 2,
    Failed = 3,
}

/// Active ou retire le menu court (selon l'état actuel), hors du thread de
/// l'interface : Windows affiche la demande d'accord administrateur.
pub fn toggle_modern(sink: HWND) {
    let was = modern();
    if was == Modern::Busy {
        return;
    }
    set_modern(Modern::Busy);
    let sink_raw = sink.0 as isize;
    std::thread::spawn(move || {
        let result = if was == Modern::On {
            match install::unregister_modern_menu(true) {
                Ok(()) => {
                    log!("menu court de Windows 11 : Orbelo retiré");
                    set_modern(Modern::Off);
                    ModernResult::Removed
                }
                Err(e) => {
                    log!("menu court de Windows 11 : retrait impossible ({e})");
                    set_modern(was);
                    match e {
                        install::ModernMenuError::Cancelled => ModernResult::Cancelled,
                        _ => ModernResult::Failed,
                    }
                }
            }
        } else {
            let dir = std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(PathBuf::from));
            let r = match dir {
                Some(d) => install::register_modern_menu(&d),
                None => Err(install::ModernMenuError::Failed(
                    "dossier d'Orbelo introuvable".into(),
                )),
            };
            match r {
                Ok(()) => {
                    log!("menu court de Windows 11 : Orbelo ajouté");
                    set_modern(Modern::On);
                    ModernResult::Added
                }
                Err(e) => {
                    log!("menu court de Windows 11 : ajout impossible ({e})");
                    set_modern(Modern::Off);
                    match e {
                        install::ModernMenuError::Cancelled => ModernResult::Cancelled,
                        _ => ModernResult::Failed,
                    }
                }
            }
        };
        // SAFETY: fenêtre puits de ce processus ; PostMessage est sûr depuis
        // n'importe quel thread.
        unsafe {
            let _ = PostMessageW(
                Some(HWND(sink_raw as *mut _)),
                WM_MODERN_MENU,
                WPARAM(result as usize),
                LPARAM(0),
            );
        }
    });
}

/// Réception de [`WM_MODERN_MENU`] sur le thread de l'interface.
pub fn on_modern_result(sink: HWND, wp: WPARAM) {
    let (title, body) = match wp.0 {
        0 => (
            t("Orbelo est dans le menu du clic droit"),
            t("Faites un clic droit sur un fichier : Orbelo apparaît directement dans le menu de Windows 11."),
        ),
        1 => (
            t("Orbelo est retiré du menu court"),
            t("Le sous-menu Orbelo reste disponible dans « Afficher d'autres options »."),
        ),
        2 => (
            t("Menu court de Windows 11 inchangé"),
            t("L'accord administrateur a été refusé. Vous pouvez réessayer depuis les paramètres d'Orbelo."),
        ),
        _ => (
            t("Menu court de Windows 11 : échec"),
            t("Windows a refusé l'opération. Le détail est dans le journal d'Orbelo ; le sous-menu reste disponible dans « Afficher d'autres options »."),
        ),
    };
    notify::info(sink, title, body);
    crate::settings_ui::refresh();
    sync();
}

/// Inscrit, met à jour ou retire le sous-menu selon les paramètres.
/// Ne réécrit le registre que si le contenu a changé ; l'écriture (plusieurs
/// milliers de valeurs la première fois) se fait hors du thread de l'interface.
///
/// Écrit aussi `orbelo-menu.txt`, lu par la commande du menu court de
/// Windows 11. Quand ce menu court est actif, les verbes classiques sont
/// retirés : la commande du paquet apparaît déjà dans les deux menus de
/// Windows 11 et Orbelo serait sinon affiché deux fois.
pub fn sync() {
    let s = prefs::get();
    let classic = s.classic_menu;
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => return,
    };
    let menus = s.context_menu.then(|| {
        let hidden: Vec<&str> = s.hidden.iter().map(String::as_str).collect();
        menus(&hidden)
    });
    let writes = menus
        .as_ref()
        .map(|m| install::context_menu_writes(&exe, m));
    let menu_text = menus.as_ref().map(|m| install::modern::menu_file_text(m));
    std::thread::spawn(move || {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = LOCK.lock();
        if let Err(e) = install::set_classic_menu(classic) {
            log!("menu complet de Windows 11 : modification impossible ({e})");
        }
        let win11 = install::is_windows_11();
        if win11 && modern() == Modern::Unknown {
            match install::modern_menu_registered() {
                Some(true) => set_modern(Modern::On),
                Some(false) => set_modern(Modern::Off),
                None => log!("menu court de Windows 11 : état inconnu (PowerShell indisponible)"),
            }
            log!("menu court de Windows 11 : {:?}", modern());
        }
        if let Some(dir) = exe.parent() {
            write_menu_file(&dir.join(install::modern::MENU_FILE), menu_text.as_deref());
        }
        let Some(writes) = writes else {
            if let Err(e) = install::remove_context_menu() {
                log!("clic droit : retrait impossible ({e})");
            }
            return;
        };
        if win11 && modern() == Modern::On {
            if let Err(e) = install::remove_context_menu() {
                log!("clic droit : retrait des verbes classiques impossible ({e})");
            }
            return;
        }
        match install::set_context_menu(&writes) {
            Ok(true) => log!(
                "clic droit : sous-menu Orbelo inscrit ({} valeurs)",
                writes.len()
            ),
            Ok(false) => {}
            Err(e) => log!("clic droit : inscription impossible ({e})"),
        }
    });
}

/// Écrit (seulement s'il change) ou supprime le fichier des menus.
fn write_menu_file(path: &std::path::Path, text: Option<&str>) {
    let Some(text) = text else {
        match std::fs::remove_file(path) {
            Ok(()) => log!("menu court : {} supprimé", path.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => log!(
                "menu court : suppression de {} impossible ({e})",
                path.display()
            ),
        }
        return;
    };
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return;
    }
    let tmp = path.with_extension("txt.new");
    let r = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, path));
    match r {
        Ok(()) => log!("menu court : {} écrit", path.display()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            log!(
                "menu court : écriture de {} impossible ({e})",
                path.display()
            );
        }
    }
}

/// Contenu du sous-menu pour chaque extension, et pour les dossiers.
fn menus(hidden: &[&str]) -> Vec<(String, Vec<MenuNode>)> {
    let probe = |ext: &str| -> Vec<engines::Action> {
        if ext == install::FOLDER_MENU {
            // Un dossier réel : le registre des moteurs le reconnaît comme tel.
            engines::available(&[std::env::temp_dir()], hidden)
        } else {
            engines::available(&[PathBuf::from(format!("x.{ext}"))], hidden)
        }
    };
    engines::registry::INPUT_EXTENSIONS
        .iter()
        .copied()
        .chain(std::iter::once(install::FOLDER_MENU))
        .map(|ext| {
            let acts = probe(ext);
            let convert: Vec<MenuNode> = acts
                .iter()
                .filter(|a| a.category == Category::Convert && a.op != Op::Zip)
                .map(|a| MenuNode::Item {
                    label: t(a.label).to_string(),
                    action: a.id.to_string(),
                    separator_before: false,
                })
                .collect();
            let mut nodes = Vec::new();
            if !convert.is_empty() {
                nodes.push(MenuNode::Sub {
                    label: t("Convertir en").to_string(),
                    items: convert,
                    separator_before: false,
                });
            }
            for (i, a) in acts
                .iter()
                .filter(|a| a.category == Category::Edit)
                .enumerate()
            {
                // « … » : l'action ouvre une fenêtre.
                let dots = if matches!(a.op, Op::Editor(_)) {
                    "…"
                } else {
                    ""
                };
                nodes.push(MenuNode::Item {
                    label: format!("{}{dots}", t(a.label)),
                    action: a.id.to_string(),
                    separator_before: i == 0 && !nodes.is_empty(),
                });
            }
            if let Some(zip) = acts.iter().find(|a| a.op == Op::Zip) {
                let sep = !nodes.is_empty();
                nodes.push(MenuNode::Item {
                    label: t("Compresser en ZIP").to_string(),
                    action: zip.id.to_string(),
                    separator_before: sep,
                });
            }
            (ext.to_string(), nodes)
        })
        .collect()
}

fn payload(action: &str, files: &[PathBuf]) -> Vec<u16> {
    let mut text = action.to_string();
    for f in files {
        text.push('\n');
        text.push_str(&f.to_string_lossy());
    }
    text.encode_utf16().collect()
}

fn parse(words: &[u16]) -> Option<(String, Vec<PathBuf>)> {
    let text = String::from_utf16_lossy(words);
    let mut parts = text.split('\n');
    let action = parts.next()?.to_string();
    let files: Vec<PathBuf> = parts.filter(|p| !p.is_empty()).map(PathBuf::from).collect();
    (!files.is_empty()).then_some((action, files))
}

/// Processus lancé par le clic droit alors qu'Orbelo tourne déjà : transmet
/// la commande à l'instance en cours. Attend jusqu'à 5 s que sa fenêtre
/// existe (plusieurs fichiers : plusieurs processus démarrent ensemble).
pub fn send(action: &str, files: &[PathBuf]) -> bool {
    let start = Instant::now();
    let sink = loop {
        // SAFETY: recherche de fenêtre par classe, chaîne statique.
        if let Ok(h) = unsafe { FindWindowW(w!("Orbelo.Sink"), PCWSTR::null()) } {
            if !h.is_invalid() {
                break h;
            }
        }
        if start.elapsed() > Duration::from_secs(5) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let data = payload(action, files);
    let cds = COPYDATASTRUCT {
        dwData: COPYDATA_RUN,
        cbData: (data.len() * 2) as u32,
        lpData: data.as_ptr() as *mut _,
    };
    // SAFETY: structure et tampon valides pendant l'appel synchrone.
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(sink, Some(&mut pid));
        // Lancé par un clic de l'utilisateur : ce processus peut céder le premier
        // plan à l'instance en cours (éditeurs).
        let _ = AllowSetForegroundWindow(pid);
        SendMessageTimeoutW(
            sink,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&cds as *const _ as isize),
            SMTO_ABORTIFHUNG,
            5000,
            None,
        )
        .0 != 0
    }
}

/// WM_COPYDATA reçu par l'instance en cours.
pub fn on_copydata(sink: HWND, lp: LPARAM) -> bool {
    // SAFETY: lParam de WM_COPYDATA : structure valide pendant le traitement du message.
    let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
    if cds.dwData != COPYDATA_RUN || cds.lpData.is_null() || cds.cbData > 4 << 20 {
        return false;
    }
    // SAFETY: tampon de `cbData` octets fourni par l'expéditeur.
    let words =
        unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) };
    match parse(words) {
        Some((action, files)) => {
            queue(sink, action, files);
            true
        }
        None => false,
    }
}

/// Met une commande en attente et (re)lance le court délai de regroupement.
pub fn queue(sink: HWND, action: String, files: Vec<PathBuf>) {
    PENDING.with(|p| {
        let mut p = p.borrow_mut();
        match p.iter_mut().find(|(a, _)| *a == action) {
            Some((_, f)) => f.extend(files),
            None => p.push((action, files)),
        }
    });
    // SAFETY: fenêtre puits de ce thread.
    unsafe {
        SetTimer(Some(sink), TIMER_BATCH, BATCH_MS, None);
    }
}

/// Fin du délai : lance les commandes regroupées.
pub fn flush(sink: HWND) {
    // SAFETY: timer de cette fenêtre.
    unsafe {
        let _ = KillTimer(Some(sink), TIMER_BATCH);
    }
    for (id, mut files) in PENDING.with(|p| std::mem::take(&mut *p.borrow_mut())) {
        files.dedup();
        let Some(action) = engines::registry::by_id(&id) else {
            log!("clic droit : action inconnue {id}");
            continue;
        };
        if let Op::Editor(kind) = action.op {
            // Un éditeur ouvre un fichier à la fois : le premier de la sélection.
            files.truncate(1);
            if engines::available(&files, &[])
                .iter()
                .any(|a| a.id == action.id)
            {
                log!("ACTION {} (clic droit)", action.id);
                crate::editor::request(sink, kind, files.remove(0));
                continue;
            }
        } else if engines::available(&files, &[])
            .iter()
            .any(|a| a.id == action.id)
        {
            log!(
                "ACTION {} (clic droit) sur {} fichier(s)",
                action.id,
                files.len()
            );
            jobs::submit(sink, jobs::Job::Run { action, files });
            continue;
        }
        log!("clic droit : {id} impossible pour cette sélection");
        notify::info(
            sink,
            "Orbelo",
            t("Cette action n'est pas possible pour tous les fichiers sélectionnés."),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour() {
        let f = vec![PathBuf::from(r"C:\a b\é.png"), PathBuf::from(r"D:\x.jpg")];
        assert_eq!(
            parse(&payload("to.pdf", &f)),
            Some(("to.pdf".to_string(), f))
        );
        assert_eq!(parse(&payload("to.pdf", &[])), None);
    }
}
