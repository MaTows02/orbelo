//! Désinstallation, lancée par Windows depuis Paramètres > Applications
//! (`orbelo.exe --uninstall`, ou `--uninstall --silent` pour la variante sans
//! question).
//!
//! 1. Cet exécutable (dans le dossier d'installation) demande confirmation,
//!    ferme l'instance en cours, retire l'inscription, les raccourcis, le
//!    sous-menu du clic droit et le démarrage avec Windows, puis lance une copie temporaire de lui-même et
//!    se termine.
//! 2. La copie attend la fin du premier processus, supprime les fichiers
//!    installés (et les paramètres si demandé), puis se termine ; Windows
//!    supprime alors la copie (handle `FILE_FLAG_DELETE_ON_CLOSE` hérité).
//!
//! Seuls les fichiers installés sont supprimés : jamais un dossier entier.

use crate::i18n::{t, tf};
use install::Uninstall;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION,
    MB_ICONWARNING, MB_YESNO, MESSAGEBOX_STYLE,
};

fn message(text: &str, style: MESSAGEBOX_STYLE) -> bool {
    // SAFETY: chaînes HSTRING valides pendant l'appel.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(t("Désinstallation d'Orbelo")),
            style,
        ) == IDYES
    }
}

/// Exécute la commande ; renvoie le code de sortie du processus.
pub fn run(cmd: Uninstall) -> i32 {
    // Langue choisie dans les paramètres (lus sans rien écrire), sinon celle de Windows.
    let s = settings::Settings::load(&crate::prefs::file());
    crate::i18n::apply(s.language);
    // SAFETY: initialisation COM du thread principal (dossiers connus du Shell).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    match cmd {
        Uninstall::Start { silent } => start(silent),
        Uninstall::Finish {
            parent,
            dir,
            purge,
            silent,
        } => {
            let r = install::finish(parent, &dir, purge);
            if !silent {
                match r {
                    Ok(()) => message(t("Orbelo a été désinstallé."), MB_ICONINFORMATION),
                    Err(e) => message(
                        &tf(
                            "Orbelo a été désinstallé, mais certains fichiers n'ont pas pu être supprimés ({}). Vous pouvez supprimer le dossier {} vous-même.",
                            &[&e, &dir.display()],
                        ),
                        MB_ICONWARNING,
                    ),
                };
            }
            0
        }
    }
}

fn start(silent: bool) -> i32 {
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.to_path_buf()))
    else {
        return 1;
    };
    if !install::is_installed_dir(&dir) {
        if !silent {
            message(
                t("Cette copie d'Orbelo n'est pas installée (version portable) : il suffit de supprimer son dossier, après avoir désactivé « Démarrer avec Windows » dans ses paramètres."),
                MB_ICONINFORMATION,
            );
        }
        return 1;
    }
    if !silent
        && !message(
            t("Désinstaller Orbelo ?\n\nL'application, ses raccourcis et son inscription dans Windows seront supprimés. Les fichiers que vous avez créés avec Orbelo ne sont pas touchés."),
            MB_YESNO | MB_ICONQUESTION,
        )
    {
        return 2;
    }
    let data = install::data_dir();
    let purge = !silent
        && data.is_dir()
        && message(
            &tf(
                "Supprimer aussi vos paramètres, l'historique et le journal ?\n\n{}\n\nChoisissez Non pour les retrouver après une réinstallation.",
                &[&data.display()],
            ),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        );
    if !install::stop_running(Duration::from_secs(10)) {
        if !silent {
            message(
                t("Orbelo est encore ouvert et n'a pas pu être fermé. Quittez-le depuis son icône (clic droit, Quitter), puis réessayez."),
                MB_ICONERROR,
            );
        }
        return 1;
    }
    if install::autostart_points_to(&dir) {
        let _ = install::set_autostart(None);
    }
    install::remove_shortcuts();
    // Menu court de Windows 11 : le paquet est retiré (avec l'accord
    // administrateur si Windows l'exige et que la désinstallation est visible).
    if install::is_windows_11() {
        if let Err(e) = install::unregister_modern_menu(!silent) {
            log!("désinstallation : paquet du menu court non retiré ({e})");
        }
    }
    let _ = install::remove_context_menu();
    // Menu complet de Windows 11 : rétabli seulement s'il avait été activé par Orbelo.
    let _ = install::set_classic_menu(false);
    let _ = install::unregister();
    match install::spawn_finish(&dir, purge, silent) {
        Ok(()) => 0,
        Err(e) => {
            if !silent {
                message(
                    &tf(
                        "Orbelo a été retiré de Windows, mais ses fichiers n'ont pas pu être supprimés ({}). Vous pouvez supprimer le dossier {} vous-même.",
                        &[&e.message(), &dir.display()],
                    ),
                    MB_ICONWARNING,
                );
            }
            1
        }
    }
}
