//! Partie Windows : registre de l'utilisateur, dossiers connus, raccourcis,
//! arrêt de l'instance en cours et suppression des fichiers installés.
//!
//! Les fonctions qui créent des objets COM (raccourcis) supposent COM
//! initialisé sur le thread appelant.

use super::*;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::time::Duration;
use windows::core::{Interface, Result, GUID, HSTRING, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, E_FAIL, GENERIC_READ, WAIT_OBJECT_0, WIN32_ERROR,
};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, DELETE, FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_DELETE, FILE_SHARE_READ,
    OPEN_EXISTING,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER,
};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER,
    REG_DWORD, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcessId, OpenProcess, WaitForSingleObject, CREATE_NO_WINDOW,
    PROCESS_INFORMATION, PROCESS_SYNCHRONIZE, STARTUPINFOW,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, FOLDERID_UserProgramFiles,
    IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DONT_VERIFY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, PostMessageW, RegisterWindowMessageW,
};

fn fail(e: impl std::fmt::Display) -> windows::core::Error {
    windows::core::Error::new(E_FAIL, e.to_string())
}

fn ok_or_absent(r: WIN32_ERROR) -> Result<()> {
    if r == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        r.ok()
    }
}

// ---- Registre (HKEY_CURRENT_USER uniquement) ------------------------------------

fn set_value(key: &str, name: &str, ty: REG_VALUE_TYPE, data: &[u8]) -> Result<()> {
    // SAFETY: chaînes HSTRING terminées par zéro ; `data` valide pour `len` octets.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            ty.0,
            Some(data.as_ptr() as *const _),
            data.len() as u32,
        )
        .ok()
    }
}

fn set_str(key: &str, name: &str, value: &str) -> Result<()> {
    let bytes: Vec<u8> = value
        .encode_utf16()
        .chain(Some(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    set_value(key, name, REG_SZ, &bytes)
}

fn set_dword(key: &str, name: &str, value: u32) -> Result<()> {
    set_value(key, name, REG_DWORD, &value.to_le_bytes())
}

/// Valeur texte d'une clé de l'utilisateur.
pub fn get_str(key: &str, name: &str) -> Option<String> {
    let (k, n) = (HSTRING::from(key), HSTRING::from(name));
    let mut size = 0u32;
    // SAFETY: première lecture sans tampon, taille seulement.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &k,
            &n,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let mut buf = vec![0u16; (size as usize).div_ceil(2).max(1)];
    size = (buf.len() * 2) as u32;
    // SAFETY: tampon de `size` octets.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &k,
            &n,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Inscrit Orbelo dans « Applications installées » (Paramètres > Applications).
pub fn register(dir: &Path, installed_bytes: u64) -> Result<()> {
    let exe = dir.join(EXE);
    // SAFETY: fonction sans paramètre d'entrée.
    let now = unsafe { GetLocalTime() };
    let k = UNINSTALL_KEY;
    set_str(k, "DisplayName", PRODUCT)?;
    set_str(k, "DisplayVersion", VERSION)?;
    set_str(k, "Publisher", PRODUCT)?;
    set_str(
        k,
        "Comments",
        "Conversion et modification de fichiers depuis le curseur",
    )?;
    set_str(k, "DisplayIcon", &format!("{},0", exe.display()))?;
    set_str(k, "InstallLocation", &dir.display().to_string())?;
    set_str(k, "UninstallString", &uninstall_command(&exe, false))?;
    set_str(k, "QuietUninstallString", &uninstall_command(&exe, true))?;
    set_str(
        k,
        "InstallDate",
        &install_date(now.wYear, now.wMonth, now.wDay),
    )?;
    set_dword(k, "NoModify", 1)?;
    set_dword(k, "NoRepair", 1)?;
    set_dword(k, "EstimatedSize", installed_bytes.div_ceil(1024) as u32)?;
    Ok(())
}

/// Retire l'inscription (sans erreur si elle n'existe pas).
pub fn unregister() -> Result<()> {
    // SAFETY: chaîne HSTRING valide pendant l'appel.
    ok_or_absent(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL_KEY)) })
}

/// Dossier d'installation inscrit, s'il contient bien l'application.
pub fn installed_dir() -> Option<PathBuf> {
    get_str(UNINSTALL_KEY, "InstallLocation")
        .map(PathBuf::from)
        .filter(|d| d.join(EXE).is_file())
}

/// Version installée, d'après l'inscription.
pub fn installed_version() -> Option<String> {
    installed_dir()?;
    get_str(UNINSTALL_KEY, "DisplayVersion")
}

/// Démarrage avec Windows : `Some(exe)` l'inscrit, `None` le retire.
pub fn set_autostart(exe: Option<&Path>) -> Result<()> {
    match exe {
        Some(exe) => set_str(RUN_KEY, RUN_VALUE, &format!("\"{}\"", exe.display())),
        // SAFETY: chaînes HSTRING valides pendant l'appel.
        None => ok_or_absent(unsafe {
            RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(RUN_KEY),
                &HSTRING::from(RUN_VALUE),
            )
        }),
    }
}

/// Commande inscrite au démarrage de la session, si elle existe.
pub fn autostart_command() -> Option<String> {
    get_str(RUN_KEY, RUN_VALUE)
}

// ---- Dossiers connus et raccourcis ------------------------------------------------

fn known(id: &GUID) -> Option<PathBuf> {
    // SAFETY: la chaîne allouée par le Shell est libérée par CoTaskMemFree.
    unsafe {
        let p: PWSTR = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

fn local_app_data() -> PathBuf {
    known(&FOLDERID_LocalAppData)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir)
}

/// Dossier d'installation proposé : `%LOCALAPPDATA%\Programs\Orbelo`.
pub fn default_dir() -> PathBuf {
    known(&FOLDERID_UserProgramFiles)
        .unwrap_or_else(|| local_app_data().join("Programs"))
        .join(PRODUCT)
}

/// Dossier des données de l'utilisateur (paramètres, historique, journal).
pub fn data_dir() -> PathBuf {
    local_app_data().join(PRODUCT)
}

/// Raccourci du menu Démarrer.
pub fn start_menu_shortcut() -> Option<PathBuf> {
    known(&FOLDERID_Programs).map(|d| d.join(format!("{PRODUCT}.lnk")))
}

/// Raccourci du Bureau.
pub fn desktop_shortcut() -> Option<PathBuf> {
    known(&FOLDERID_Desktop).map(|d| d.join(format!("{PRODUCT}.lnk")))
}

/// Crée (ou remplace) un raccourci vers `target`.
pub fn create_shortcut(lnk: &Path, target: &Path, description: &str) -> Result<()> {
    // SAFETY: objet COM in-process du Shell ; chaînes valides pendant les appels.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target.as_os_str()))?;
        if let Some(dir) = target.parent() {
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
        }
        link.SetDescription(&HSTRING::from(description))?;
        link.SetIconLocation(&HSTRING::from(target.as_os_str()), 0)?;
        let file: IPersistFile = link.cast()?;
        file.Save(&HSTRING::from(lnk.as_os_str()), true)
    }
}

fn remove_if_exists(p: &Path) -> io::Result<()> {
    match std::fs::remove_file(p) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Écarte un fichier impossible à supprimer ou à remplacer parce qu'il est
/// chargé (la DLL du menu court, tenue par `dllhost.exe` jusqu'à sa fin) :
/// Windows permet de renommer un module chargé. Le fichier part dans le
/// dossier temporaire (ou, sur un autre volume, reste à côté sous un autre nom).
fn set_aside(p: &Path) -> io::Result<()> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let away = std::env::temp_dir().join(format!("{name}.{stamp}.old"));
    std::fs::rename(p, &away)
        .or_else(|_| std::fs::rename(p, p.with_file_name(format!("{name}.{stamp}.old"))))
}

/// Supprime les raccourcis créés par l'installateur.
pub fn remove_shortcuts() {
    for lnk in [start_menu_shortcut(), desktop_shortcut()]
        .into_iter()
        .flatten()
    {
        let _ = remove_if_exists(&lnk);
    }
}

// ---- Instance en cours ------------------------------------------------------------

/// Demande à l'instance en cours (s'il y en a une, autre que ce processus) de
/// se fermer, et attend sa fin. Renvoie `false` si elle tourne encore.
pub fn stop_running(timeout: Duration) -> bool {
    // SAFETY: appels Win32 avec des chaînes HSTRING valides ; le handle de
    // processus est fermé avant de sortir.
    unsafe {
        let sink = match FindWindowW(&HSTRING::from(SINK_CLASS), None) {
            Ok(h) if !h.is_invalid() => h,
            _ => return true,
        };
        let mut pid = 0u32;
        GetWindowThreadProcessId(sink, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return true;
        }
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid).ok();
        let msg = RegisterWindowMessageW(&HSTRING::from(QUIT_MESSAGE));
        let _ = PostMessageW(Some(sink), msg, Default::default(), Default::default());
        match process {
            Some(h) => {
                let done = WaitForSingleObject(h, timeout.as_millis() as u32) == WAIT_OBJECT_0;
                let _ = CloseHandle(h);
                done
            }
            None => false,
        }
    }
}

/// Lance l'application installée (sans attendre).
pub fn launch(exe: &Path) -> io::Result<()> {
    // Installateur lancé en administrateur : Orbelo doit tout de même tourner
    // avec les droits normaux, sinon Windows bloque le glisser depuis l'Explorateur.
    if crate::shell::is_elevated() && crate::shell::launch_unelevated(exe).is_ok() {
        return Ok(());
    }
    let mut cmd = std::process::Command::new(exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.spawn().map(drop)
}

// ---- Fichiers ---------------------------------------------------------------------

/// Écrit les fichiers dans `dir` : chacun dans un temporaire `nom.new`, puis
/// renommé (remplace l'ancienne version d'une mise à jour). En cas d'échec,
/// le temporaire est supprimé.
pub fn write_files(dir: &Path, files: &[(&str, &[u8])]) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, data) in files {
        let dst = dir.join(name);
        let tmp = dir.join(format!("{name}.new"));
        let r = (|| {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(data)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, &dst).or_else(|e| {
                // Ancienne version encore chargée : on l'écarte, puis on réessaie.
                if dst.exists() && set_aside(&dst).is_ok() {
                    std::fs::rename(&tmp, &dst)
                } else {
                    Err(e)
                }
            })
        })();
        if r.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        r?;
    }
    Ok(())
}

/// Supprime les fichiers installés ([`FILES`]) puis le dossier s'il est vide.
/// Quelques nouvelles tentatives : un antivirus peut garder un fichier ouvert
/// un instant après la fin du processus.
pub fn remove_files(dir: &Path) -> io::Result<()> {
    let mut last = Ok(());
    for _ in 0..20 {
        last = FILES.iter().chain([&"orbelo.exe.new"]).try_for_each(|f| {
            let p = dir.join(f);
            remove_if_exists(&p).or_else(|e| {
                if *f == crate::modern::DLL {
                    set_aside(&p)
                } else {
                    Err(e)
                }
            })
        });
        if last.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let _ = std::fs::remove_dir(dir); // seulement s'il est vide
    last
}

/// Supprime les données d'Orbelo (paramètres, historique, journal) puis le
/// dossier s'il est vide. Les autres fichiers éventuels ne sont pas touchés.
pub fn purge_data(dir: &Path) -> io::Result<()> {
    for e in std::fs::read_dir(dir)?.flatten() {
        if e.file_name().to_str().is_some_and(is_data_file) {
            remove_if_exists(&e.path())?;
        }
    }
    let _ = std::fs::remove_dir(dir);
    Ok(())
}

// ---- Désinstallation en deux étapes ------------------------------------------------

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// Lance la seconde étape depuis une copie temporaire de cet exécutable, qui
/// attend la fin de ce processus pour supprimer `orbelo.exe`.
///
/// La copie est ouverte avec `FILE_FLAG_DELETE_ON_CLOSE` par un handle hérité
/// par le processus enfant : Windows la supprime quand celui-ci se termine.
pub fn spawn_finish(dir: &Path, purge: bool, silent: bool) -> Result<()> {
    let me = std::env::current_exe().map_err(fail)?;
    let temp = std::env::temp_dir();
    // SAFETY: fonction sans paramètre.
    let pid = unsafe { GetCurrentProcessId() };
    let copy = temp.join(format!("Orbelo-uninstall-{pid}.exe"));
    std::fs::copy(&me, &copy).map_err(fail)?;
    let mut cmd = format!(
        "\"{}\" --uninstall-finish {pid} \"{}\"",
        copy.display(),
        dir.display()
    );
    if purge {
        cmd.push_str(" --purge");
    }
    if silent {
        cmd.push_str(" --silent");
    }
    let mut cmd = wide(std::ffi::OsStr::new(&cmd));
    let copy_w = wide(copy.as_os_str());
    let temp_w = wide(temp.as_os_str());
    // SAFETY: chaînes terminées par zéro et structures locales valides pendant
    // les appels ; handles fermés avant de sortir.
    unsafe {
        let inherit = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: true.into(),
        };
        let keep = CreateFileW(
            windows::core::PCWSTR(copy_w.as_ptr()),
            GENERIC_READ.0 | DELETE.0,
            FILE_SHARE_READ | FILE_SHARE_DELETE,
            Some(&inherit),
            OPEN_EXISTING,
            FILE_FLAG_DELETE_ON_CLOSE,
            None,
        )?;
        let si = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        let r = CreateProcessW(
            windows::core::PCWSTR(copy_w.as_ptr()),
            Some(PWSTR(cmd.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW,
            None,
            // Dossier courant hors du dossier d'installation, pour pouvoir le supprimer.
            windows::core::PCWSTR(temp_w.as_ptr()),
            &si,
            &mut pi,
        );
        let _ = CloseHandle(keep);
        if r.is_err() {
            let _ = std::fs::remove_file(&copy);
        }
        r?;
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
    }
    Ok(())
}

/// Seconde étape : attend la fin de la première, puis supprime les fichiers.
pub fn finish(parent: u32, dir: &Path, purge: bool) -> io::Result<()> {
    // SAFETY: handle de processus fermé après l'attente.
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, parent) {
            let _ = WaitForSingleObject(h, 30_000);
            let _ = CloseHandle(h);
        }
    }
    remove_files(dir)?;
    if purge {
        let data = data_dir();
        if data.is_dir() {
            purge_data(&data)?;
        }
    }
    Ok(())
}

/// Vrai si la commande de démarrage inscrite désigne l'exécutable de `dir`.
pub fn autostart_points_to(dir: &Path) -> bool {
    let exe = dir.join(EXE).display().to_string().to_lowercase();
    autostart_command().is_some_and(|c| c.trim_matches('"').to_lowercase() == exe)
}

/// Est-ce que `p` est le dossier inscrit (comparaison insensible à la casse) ?
pub fn is_installed_dir(p: &Path) -> bool {
    installed_dir().is_some_and(|d| {
        d.display().to_string().to_lowercase() == p.display().to_string().to_lowercase()
    })
}

/// Lignes utiles d'une version installée, pour le journal.
pub fn describe() -> String {
    match (installed_dir(), installed_version()) {
        (Some(d), Some(v)) => format!("installé : {v} dans {}", d.display()),
        _ => "non inscrit (version portable ou compilée)".into(),
    }
}

// ---- Sous-menu du clic droit ----------------------------------------------------

/// Inscrit le sous-menu « Orbelo » (remplace l'ancien s'il a changé).
/// Renvoie `true` si le registre a été modifié.
pub fn set_context_menu(writes: &[RegWrite]) -> Result<bool> {
    let sig = writes_signature(writes);
    if get_str(STATE_KEY, "ContextMenu").as_deref() == Some(sig.as_str()) {
        return Ok(false);
    }
    remove_context_menu_keys();
    for (key, name, value) in writes {
        match value {
            RegValue::Str(s) => set_str(key, name, s)?,
            RegValue::Dword(d) => set_dword(key, name, *d)?,
        }
    }
    set_str(STATE_KEY, "ContextMenu", &sig)?;
    assoc_changed();
    Ok(true)
}

/// Retire le sous-menu « Orbelo » de toutes les extensions.
pub fn remove_context_menu() -> Result<()> {
    let had = get_str(STATE_KEY, "ContextMenu").is_some();
    remove_context_menu_keys();
    let r = delete_value(STATE_KEY, "ContextMenu");
    if had {
        assoc_changed();
    }
    r
}

fn delete_value(key: &str, name: &str) -> Result<()> {
    // SAFETY: chaînes HSTRING valides pendant l'appel.
    ok_or_absent(unsafe {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name))
    })
}

/// Menu complet du clic droit sous Windows 11 (réglage de l'utilisateur
/// courant). Orbelo ne retire que ce qu'il a lui-même ajouté : un réglage
/// fait auparavant par l'utilisateur est laissé tel quel.
/// Renvoie `true` si le registre a changé (effet au redémarrage de l'Explorateur).
pub fn set_classic_menu(on: bool) -> Result<bool> {
    let present = get_str(CLASSIC_MENU_KEY, "").is_some();
    let ours = get_str(STATE_KEY, "ClassicMenu").as_deref() == Some("1");
    if on {
        if present {
            return Ok(false);
        }
        set_str(CLASSIC_MENU_KEY, "", "")?;
        set_str(STATE_KEY, "ClassicMenu", "1")?;
        Ok(true)
    } else {
        if !(present && ours) {
            if ours {
                delete_value(STATE_KEY, "ClassicMenu")?;
            }
            return Ok(false);
        }
        let clsid = CLASSIC_MENU_KEY.trim_end_matches(r"\InprocServer32");
        // SAFETY: chaîne HSTRING valide pendant l'appel.
        ok_or_absent(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(clsid)) })?;
        delete_value(STATE_KEY, "ClassicMenu")?;
        Ok(true)
    }
}

/// Le menu complet de Windows 11 est-il actif (par Orbelo ou non) ?
pub fn classic_menu_active() -> bool {
    get_str(CLASSIC_MENU_KEY, "").is_some()
}

/// Redémarre l'Explorateur pour appliquer le changement de menu : les
/// fenêtres de dossiers ouvertes sont fermées, la barre des tâches revient
/// aussitôt.
pub fn restart_explorer() -> io::Result<()> {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
    // SAFETY: recherche de la fenêtre de la barre des tâches.
    let tray = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }
        .map_err(|e| io::Error::other(e.to_string()))?;
    let mut pid = 0u32;
    // SAFETY: fenêtre valide renvoyée ci-dessus.
    unsafe { GetWindowThreadProcessId(tray, Some(&mut pid)) };
    if pid == 0 {
        return Err(io::Error::other("Explorateur introuvable"));
    }
    use windows::Win32::System::Threading::{TerminateProcess, PROCESS_TERMINATE};
    // SAFETY: processus de l'Explorateur de la session ; le handle est fermé.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid)
            .map_err(|e| io::Error::other(e.to_string()))?;
        let _ = TerminateProcess(h, 1);
        let _ = WaitForSingleObject(h, 5000);
        let _ = CloseHandle(h);
    }
    // Winlogon relance l'Explorateur s'il s'arrête ; sinon on le relance.
    std::thread::sleep(Duration::from_millis(1500));
    // SAFETY: simple recherche de fenêtre.
    if unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.is_err() {
        let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        std::process::Command::new(std::path::Path::new(&windir).join("explorer.exe")).spawn()?;
    }
    Ok(())
}

/// Supprime `…\.ext\shell\Orbelo` pour chaque extension inscrite par l'utilisateur.
fn remove_context_menu_keys() {
    // SAFETY: HSTRING valide pendant l'appel ; clé absente sans effet.
    unsafe {
        let _ = RegDeleteTreeW(
            HKEY_CURRENT_USER,
            &HSTRING::from(format!(r"{DIRECTORY_SHELL}\{VERB}")),
        );
    }
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, KEY_READ,
    };
    let mut root = HKEY::default();
    // SAFETY: HSTRING valide ; la clé ouverte est fermée plus bas.
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(ASSOC_ROOT),
            None,
            KEY_READ,
            &mut root,
        )
    }
    .is_err()
    {
        return;
    }
    let mut names = Vec::new();
    for i in 0.. {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        // SAFETY: tampon de `len` caractères.
        let r = unsafe {
            RegEnumKeyExW(
                root,
                i,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if r.is_err() {
            break;
        }
        names.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    // SAFETY: clé ouverte ci-dessus.
    unsafe {
        let _ = RegCloseKey(root);
    }
    let keys = names
        .iter()
        .map(|n| format!(r"{ASSOC_ROOT}\{n}\shell\{VERB}"));
    for key in keys {
        // SAFETY: HSTRING valide pendant l'appel ; clé absente sans effet.
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key));
        }
    }
}

/// Prévient l'Explorateur que les associations ont changé.
fn assoc_changed() {
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    // SAFETY: notification sans élément.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}
