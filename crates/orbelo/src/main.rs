//! Orbelo — glisser un fichier, appuyer sur Maj, choisir l'action.
//!
//! Un processus Rust léger récupère, sans injection ni hook global, les
//! fichiers d'un glisser-déposer déjà engagé dans l'Explorateur et affiche un
//! menu radial sous le curseur quand l'utilisateur appuie sur la touche
//! d'activation. Les conversions (crate `engines`) s'exécutent sur des threads
//! de fond créés à la demande ; une notification annonce le résultat.
//!
//! Options : `--console` (affiche le journal dans le terminal parent),
//! `--verbose` (journalise les chemins complets), `--gpu` (rendu Direct2D
//! matériel au lieu du rendu logiciel, pour comparer les mesures),
//! `--uninstall [--silent]` (désinstallation, lancée par Windows),
//! `--run <action> <fichier>` (commande du clic droit de l'Explorateur).
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[macro_use]
mod log;
#[cfg(windows)]
mod app;
#[cfg(windows)]
mod drop_target;
#[cfg(windows)]
mod editor;
#[cfg(windows)]
mod i18n;
#[cfg(windows)]
mod input;
#[cfg(windows)]
mod jobs;
#[cfg(windows)]
mod notify;
#[cfg(windows)]
mod prefs;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod selection;
#[cfg(windows)]
mod settings_ui;
#[cfg(windows)]
mod shell_menu;
#[cfg(windows)]
mod sys;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod uninstall;

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(cmd) = install::Uninstall::parse(&args) {
        std::process::exit(uninstall::run(cmd));
    }
    if let Err(e) = app::run() {
        log!("ERREUR fatale : {e}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Orbelo est une application Windows : compilez avec --target x86_64-pc-windows-gnu ou -msvc.");
    std::process::exit(1);
}
