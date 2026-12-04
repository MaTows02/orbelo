//! Partie Windows du menu court de Windows 11 (voir [`crate::modern`]) :
//! fabrication du paquet clairsemé avec l'API de Windows (`IAppxFactory`),
//! puis inscription par PowerShell (`Add-AppxPackage -AllowUnsigned`), avec
//! l'accord administrateur que Windows exige pour un paquet non signé.

use crate::modern::{self, MSIX_FILE, WINDOWS_11_BUILD};
use std::mem::ManuallyDrop;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::Storage::Packaging::Appx::{
    AppxFactory, IAppxFactory, APPX_COMPRESSION_OPTION_NONE, APPX_PACKAGE_SETTINGS,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CreateUri, Uri_CREATE_CANONICALIZE,
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, STGM_CREATE, STGM_READWRITE, STGM_SHARE_EXCLUSIVE,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW,
};
use windows::Win32::UI::Shell::{
    SHCreateMemStream, SHCreateStreamOnFileEx, ShellExecuteExW, SEE_MASK_NOASYNC,
    SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

const LOGOS: &[(&str, &[u8])] = &[
    (
        "Assets\\Logo44.png",
        include_bytes!("../../../assets/package/Logo44.png"),
    ),
    (
        "Assets\\Logo50.png",
        include_bytes!("../../../assets/package/Logo50.png"),
    ),
    (
        "Assets\\Logo150.png",
        include_bytes!("../../../assets/package/Logo150.png"),
    ),
];

/// Numéro de build de Windows, lu dans le registre (indépendant du manifeste
/// du programme appelant). 0 s'il est illisible.
pub fn windows_build() -> u32 {
    let mut buf = [0u16; 32];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: tampon local et sa taille en octets.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut len),
        )
    };
    if r.is_err() {
        return 0;
    }
    let n = (len as usize / 2).min(buf.len());
    String::from_utf16_lossy(&buf[..n])
        .trim_end_matches('\0')
        .trim()
        .parse()
        .unwrap_or(0)
}

/// Windows 11 ou plus récent : le menu court existe.
pub fn is_windows_11() -> bool {
    windows_build() >= WINDOWS_11_BUILD
}

struct Com(bool);
impl Com {
    fn init() -> Com {
        // SAFETY: initialisation COM du thread courant, défaite par Drop si
        // elle a réussi (un thread déjà initialisé garde son mode).
        Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: appariement de l'initialisation réussie ci-dessus.
            unsafe { CoUninitialize() }
        }
    }
}

/// Écrit le paquet clairsemé (manifeste + logos) dans `path`. Windows calcule
/// lui-même la carte des blocs et le reste du format.
pub fn build_package(path: &Path, version: &str) -> windows::core::Result<()> {
    let _com = Com::init();
    let manifest = modern::manifest(version);
    // SAFETY: objets COM créés et utilisés sur ce thread ; les flux mémoire
    // copient les données ; `settings.hashMethod` est libéré à la fin.
    unsafe {
        let factory: IAppxFactory = CoCreateInstance(&AppxFactory, None, CLSCTX_INPROC_SERVER)?;
        let out = SHCreateStreamOnFileEx(
            &HSTRING::from(path.as_os_str()),
            (STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE).0,
            FILE_ATTRIBUTE_NORMAL.0,
            true,
            None,
        )?;
        let uri = CreateUri(
            w!("http://www.w3.org/2001/04/xmlenc#sha256"),
            Uri_CREATE_CANONICALIZE,
            None,
        )?;
        let mut settings = APPX_PACKAGE_SETTINGS {
            forceZip32: true.into(),
            hashMethod: ManuallyDrop::new(Some(uri)),
        };
        let r = (|| {
            let writer = factory.CreatePackageWriter(&out, &settings)?;
            for (name, data) in LOGOS {
                let s = SHCreateMemStream(Some(data)).ok_or_else(|| {
                    windows::core::Error::from(windows::Win32::Foundation::E_OUTOFMEMORY)
                })?;
                writer.AddPayloadFile(
                    &HSTRING::from(*name),
                    w!("image/png"),
                    APPX_COMPRESSION_OPTION_NONE,
                    &s,
                )?;
            }
            let m = SHCreateMemStream(Some(manifest.as_bytes())).ok_or_else(|| {
                windows::core::Error::from(windows::Win32::Foundation::E_OUTOFMEMORY)
            })?;
            writer.Close(&m)
        })();
        ManuallyDrop::drop(&mut settings.hashMethod);
        r
    }
}

fn powershell_exe() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}

fn ps_args(script: &str) -> String {
    format!(
        "-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -EncodedCommand {}",
        modern::encode_command(script)
    )
}

/// Résultat d'un script PowerShell.
enum Ps {
    Exit(u32),
    /// L'utilisateur a refusé la demande d'élévation.
    Cancelled,
    Failed(String),
}

/// Exécute `script` avec les droits normaux (sans fenêtre).
fn powershell(script: &str, timeout: Duration) -> Ps {
    let child = std::process::Command::new(powershell_exe())
        .raw_arg(ps_args(script))
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return Ps::Failed(e.to_string()),
    };
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Ps::Exit(st.code().unwrap_or(1) as u32),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                return Ps::Failed("PowerShell ne répond pas".into());
            }
            Err(e) => return Ps::Failed(e.to_string()),
        }
    }
}

/// Exécute `script` avec les droits administrateur : Windows affiche la
/// demande d'accord (UAC).
fn powershell_elevated(script: &str, timeout: Duration) -> Ps {
    let _com = Com::init();
    let file = HSTRING::from(powershell_exe().as_os_str());
    let params = HSTRING::from(ps_args(script));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: structure valide, chaînes vivantes pendant l'appel ; le
    // processus obtenu est attendu puis son handle fermé.
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            return if e.code() == ERROR_CANCELLED.to_hresult() {
                Ps::Cancelled
            } else {
                Ps::Failed(e.message())
            };
        }
        let h = info.hProcess;
        if h.is_invalid() {
            return Ps::Failed("processus introuvable".into());
        }
        let w = WaitForSingleObject(h, timeout.as_millis().min(u32::MAX as u128) as u32);
        let r = if w == WAIT_OBJECT_0 {
            let mut code = 1u32;
            match GetExitCodeProcess(h, &mut code) {
                Ok(()) => Ps::Exit(code),
                Err(e) => Ps::Failed(e.message()),
            }
        } else {
            if w == WAIT_TIMEOUT {
                let _ = TerminateProcess(h, 1);
            }
            Ps::Failed("PowerShell ne répond pas".into())
        };
        let _ = CloseHandle(h);
        r
    }
}

/// Erreur d'activation du menu court.
#[derive(Debug)]
pub enum ModernMenuError {
    /// L'utilisateur a refusé la demande d'accord administrateur.
    Cancelled,
    /// Message (anglais ou langue de Windows, tel que renvoyé par Windows).
    Failed(String),
}

impl std::fmt::Display for ModernMenuError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            ModernMenuError::Cancelled => f.write_str("accord administrateur refusé"),
            ModernMenuError::Failed(m) => f.write_str(m),
        }
    }
}

/// Inscrit le paquet du menu court pour le dossier `app_dir` (celui
/// d'`orbelo.exe` et d'`orbelo_shell.dll`). Demande l'accord administrateur.
pub fn register_modern_menu(app_dir: &Path) -> Result<(), ModernMenuError> {
    if !app_dir.join(modern::DLL).is_file() {
        return Err(ModernMenuError::Failed(format!(
            "{} introuvable dans {}",
            modern::DLL,
            app_dir.display()
        )));
    }
    let tmp = std::env::temp_dir();
    let id = std::process::id();
    let msix = tmp.join(format!("{}-{id}.msix", MSIX_FILE.trim_end_matches(".msix")));
    let log = tmp.join(format!("Orbelo.ShellMenu-{id}.log"));
    let _ = std::fs::remove_file(&log);
    build_package(&msix, crate::VERSION)
        .map_err(|e| ModernMenuError::Failed(format!("paquet : {}", e.message())))?;
    let script = modern::register_script(&msix, app_dir, &log);
    let r = powershell_elevated(&script, Duration::from_secs(180));
    let detail = std::fs::read(&log)
        .ok()
        .map(|b| decode_log(&b))
        .unwrap_or_default();
    let _ = std::fs::remove_file(&msix);
    let _ = std::fs::remove_file(&log);
    match r {
        Ps::Exit(0) => Ok(()),
        Ps::Exit(c) => Err(ModernMenuError::Failed(if detail.is_empty() {
            format!("PowerShell a échoué (code {c})")
        } else {
            detail
        })),
        Ps::Cancelled => Err(ModernMenuError::Cancelled),
        Ps::Failed(m) => Err(ModernMenuError::Failed(m)),
    }
}

/// Texte du journal PowerShell (UTF-8 avec ou sans BOM), réduit à l'essentiel.
fn decode_log(b: &[u8]) -> String {
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    let text = String::from_utf8_lossy(b);
    let mut out: String = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(4)
        .collect::<Vec<_>>()
        .join(" ");
    if out.chars().count() > 400 {
        out = out.chars().take(400).collect::<String>() + "…";
    }
    out
}

/// Retire le paquet : d'abord avec les droits normaux, puis, si Windows le
/// refuse, avec l'accord administrateur (seulement si `may_elevate`).
pub fn unregister_modern_menu(may_elevate: bool) -> Result<(), ModernMenuError> {
    let script = modern::unregister_script();
    match powershell(&script, Duration::from_secs(60)) {
        Ps::Exit(0) => return Ok(()),
        _ if !may_elevate => {
            return Err(ModernMenuError::Failed(
                "retrait refusé sans droits administrateur".into(),
            ))
        }
        _ => {}
    }
    match powershell_elevated(&script, Duration::from_secs(120)) {
        Ps::Exit(0) => Ok(()),
        Ps::Exit(c) => Err(ModernMenuError::Failed(format!(
            "PowerShell a échoué (code {c})"
        ))),
        Ps::Cancelled => Err(ModernMenuError::Cancelled),
        Ps::Failed(m) => Err(ModernMenuError::Failed(m)),
    }
}

/// Le paquet du menu court est-il inscrit pour l'utilisateur ? `None` si la
/// question n'a pas pu être posée (PowerShell absent ou bloqué).
pub fn modern_menu_registered() -> Option<bool> {
    match powershell(&modern::status_script(), Duration::from_secs(30)) {
        Ps::Exit(0) => Some(true),
        Ps::Exit(1) => Some(false),
        _ => None,
    }
}
