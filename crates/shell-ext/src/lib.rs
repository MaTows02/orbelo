//! `orbelo_shell.dll` : commande « Orbelo » du menu court du clic droit de
//! Windows 11 (interface `IExplorerCommand`).
//!
//! Déclarée par le paquet clairsemé d'Orbelo (crate `install`, module
//! `modern`) comme serveur COM de substitution : Windows la charge dans un
//! `dllhost.exe`, jamais dans l'Explorateur, si bien qu'une erreur ici ne
//! peut pas faire tomber l'Explorateur.
//!
//! Elle ne contient aucun moteur de conversion : elle lit le fichier
//! `orbelo-menu.txt` écrit par `orbelo.exe` dans le même dossier (sous-menus
//! déjà traduits, actions masquées exclues) et, au clic, lance
//! `orbelo.exe --run <action> "<fichier>"…` comme le sous-menu classique.
//! Sans ce fichier (clic droit désactivé dans les paramètres), la commande
//! est masquée.

#[cfg(windows)]
mod win;

#[cfg(windows)]
pub use win::{DllCanUnloadNow, DllGetClassObject};
