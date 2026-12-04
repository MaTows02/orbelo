//! Installation et désinstallation d'Orbelo, partagées par l'installateur
//! (`Orbelo-Setup-x.y.z.exe`) et par `orbelo.exe --uninstall`.
//!
//! Installation **par utilisateur, sans droits administrateur** :
//! - fichiers dans `%LOCALAPPDATA%\Programs\Orbelo` (ou le dossier choisi) ;
//! - raccourci dans le menu Démarrer (et sur le Bureau si demandé) ;
//! - inscription dans « Applications installées » (clé `Uninstall` de l'utilisateur) ;
//! - démarrage avec Windows facultatif (clé `Run` de l'utilisateur).
//!
//! Rien d'autre : aucun service, aucune tâche planifiée, aucune association
//! de fichiers. Seule exception, facultative et sous Windows 11 : le paquet
//! du menu court du clic droit (module [`modern`]), qui demande l'accord
//! administrateur.
//!
//! La désinstallation ne supprime que les fichiers listés dans [`FILES`], jamais
//! un dossier entier : l'utilisateur a pu installer dans un dossier qui contient
//! d'autres fichiers.

use std::path::{Path, PathBuf};

/// Version du produit (celle du workspace).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Nom affiché dans Windows (menu Démarrer, Applications installées).
pub const PRODUCT: &str = "Orbelo";

/// Fichiers installés. Ce sont les seuls que la désinstallation supprime.
pub const FILES: &[&str] = &[
    "orbelo.exe",
    "orbelo_shell.dll",
    "orbelo-menu.txt",
    "LICENSE.txt",
    "THIRD-PARTY-LICENSES.txt",
];

/// Exécutable de l'application, dans le dossier d'installation.
pub const EXE: &str = "orbelo.exe";

/// Dossier des données d'une version portable, à côté de `orbelo.exe`.
/// Sa présence active le mode portable (aucune écriture dans le profil).
pub const PORTABLE_DATA: &str = "orbelo-data";

/// Clé d'inscription dans « Applications installées » (sous HKEY_CURRENT_USER).
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Orbelo";

/// Clé de démarrage de session (sous HKEY_CURRENT_USER) et nom de la valeur.
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE: &str = "Orbelo";

/// Classe de la fenêtre cachée de l'application (une par session).
pub const SINK_CLASS: &str = "Orbelo.Sink";

/// Message enregistré (RegisterWindowMessageW) qui demande à l'instance en
/// cours de se fermer proprement (installation d'une mise à jour, désinstallation).
pub const QUIT_MESSAGE: &str = "Orbelo.Quit";

/// Fichiers de données qu'Orbelo crée dans son dossier de données : supprimés
/// seulement si l'utilisateur le demande à la désinstallation.
pub fn is_data_file(name: &str) -> bool {
    matches!(
        name,
        "settings.ini" | "history.txt" | "orbelo.log" | "orbelo-proto.log"
    ) || (name.starts_with(".orbelo-") && name.ends_with(".tmp"))
}

/// Dossier choisi dans « Parcourir… » : on y ajoute `Orbelo`, sauf s'il
/// s'appelle déjà ainsi (comme le font les installateurs Windows usuels).
pub fn with_app_folder(picked: &Path) -> PathBuf {
    let named = picked
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(PRODUCT));
    if named {
        picked.to_path_buf()
    } else {
        picked.join(PRODUCT)
    }
}

/// Date d'installation au format attendu par Windows (AAAAMMJJ).
pub fn install_date(year: u16, month: u16, day: u16) -> String {
    format!("{year:04}{month:02}{day:02}")
}

/// Ligne de commande de désinstallation inscrite dans le registre.
pub fn uninstall_command(exe: &Path, silent: bool) -> String {
    let mut s = format!("\"{}\" --uninstall", exe.display());
    if silent {
        s.push_str(" --silent");
    }
    s
}

/// Commande de désinstallation reconnue sur la ligne de commande d'`orbelo.exe`.
#[derive(Debug, PartialEq, Eq)]
pub enum Uninstall {
    /// Première étape, lancée par Windows depuis le dossier d'installation.
    Start { silent: bool },
    /// Seconde étape : copie temporaire qui attend la fin de la première pour
    /// pouvoir supprimer `orbelo.exe`.
    Finish {
        parent: u32,
        dir: PathBuf,
        purge: bool,
        silent: bool,
    },
}

impl Uninstall {
    /// Reconnaît `--uninstall [--silent] [--purge]` et
    /// `--uninstall-finish <pid> <dossier> [--purge] [--silent]`.
    pub fn parse(args: &[String]) -> Option<Uninstall> {
        let has = |f: &str| args.iter().any(|a| a == f);
        let silent = has("--silent");
        if let Some(i) = args.iter().position(|a| a == "--uninstall-finish") {
            let parent = args.get(i + 1)?.parse().ok()?;
            let dir = PathBuf::from(args.get(i + 2)?);
            return dir.is_absolute().then_some(Uninstall::Finish {
                parent,
                dir,
                purge: has("--purge"),
                silent,
            });
        }
        has("--uninstall").then_some(Uninstall::Start { silent })
    }
}

// ---- Sous-menu « Orbelo » du clic droit de l'Explorateur ----------------------------

/// Verbes statiques sous `HKCU\Software\Classes\SystemFileAssociations\.ext\shell`,
/// lus par l'Explorateur de Windows 10 et 11 (sur Windows 11 : menu classique,
/// « Afficher plus d'options »). Aucune DLL ni extension du Shell : chaque
/// commande lance `orbelo.exe --run <action> "<fichier>"`.
pub const ASSOC_ROOT: &str = r"Software\Classes\SystemFileAssociations";
/// Pseudo-extension désignant les dossiers dans [`context_menu_writes`].
pub const FOLDER_MENU: &str = "<dossier>";
/// Clé du menu des dossiers.
pub const DIRECTORY_SHELL: &str = r"Software\Classes\Directory\shell";
/// Clé qui rétablit le menu complet du clic droit de Windows 11 (au lieu du
/// menu court) : la valeur par défaut vide masque le composant du menu court.
pub const CLASSIC_MENU_KEY: &str =
    r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32";
/// Nom du verbe d'Orbelo sous `shell`.
pub const VERB: &str = "Orbelo";
/// Clé d'état d'Orbelo (empreinte du sous-menu inscrit).
pub const STATE_KEY: &str = r"Software\Orbelo";
/// Argument de ligne de commande des commandes du sous-menu.
pub const RUN_ARG: &str = "--run";

/// Élément du sous-menu.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuNode {
    /// Commande : libellé et identifiant d'action passé à `--run`.
    Item {
        label: String,
        action: String,
        separator_before: bool,
    },
    /// Sous-menu en cascade.
    Sub {
        label: String,
        items: Vec<MenuNode>,
        separator_before: bool,
    },
}

/// Valeur de registre à écrire sous HKEY_CURRENT_USER.
#[derive(Clone, Debug, PartialEq)]
pub enum RegValue {
    Str(String),
    Dword(u32),
}

/// (clé, nom de valeur — vide pour la valeur par défaut —, valeur).
pub type RegWrite = (String, String, RegValue);

/// ECF_SEPARATORBEFORE : séparateur avant la commande.
const SEPARATOR_BEFORE: u32 = 0x20;

/// Écritures de registre du sous-menu « Orbelo » pour chaque extension.
pub fn context_menu_writes(exe: &Path, menus: &[(String, Vec<MenuNode>)]) -> Vec<RegWrite> {
    fn s(v: &str) -> RegValue {
        RegValue::Str(v.to_owned())
    }
    fn nodes(exe: &Path, key: &str, items: &[MenuNode], out: &mut Vec<RegWrite>) {
        for (i, n) in items.iter().enumerate() {
            // Les verbes sont triés par nom de clé : un numéro fixe l'ordre.
            let k = format!(r"{key}\shell\{:02}", i + 1);
            let (label, sep) = match n {
                MenuNode::Item {
                    label,
                    separator_before,
                    ..
                }
                | MenuNode::Sub {
                    label,
                    separator_before,
                    ..
                } => (label, *separator_before),
            };
            out.push((k.clone(), "MUIVerb".into(), s(label)));
            out.push((k.clone(), "MultiSelectModel".into(), s("Player")));
            if sep {
                out.push((
                    k.clone(),
                    "CommandFlags".into(),
                    RegValue::Dword(SEPARATOR_BEFORE),
                ));
            }
            match n {
                MenuNode::Item { action, .. } => out.push((
                    format!(r"{k}\command"),
                    String::new(),
                    s(&format!("\"{}\" {RUN_ARG} {action} \"%1\"", exe.display())),
                )),
                MenuNode::Sub { items, .. } => {
                    out.push((k.clone(), "SubCommands".into(), s("")));
                    nodes(exe, &k, items, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    for (ext, items) in menus {
        if items.is_empty() {
            continue;
        }
        let base = if ext == FOLDER_MENU {
            format!(r"{DIRECTORY_SHELL}\{VERB}")
        } else {
            format!(r"{ASSOC_ROOT}\.{ext}\shell\{VERB}")
        };
        out.push((base.clone(), "MUIVerb".into(), s(PRODUCT)));
        out.push((
            base.clone(),
            "Icon".into(),
            s(&format!("\"{}\",0", exe.display())),
        ));
        out.push((base.clone(), "SubCommands".into(), s("")));
        out.push((base.clone(), "MultiSelectModel".into(), s("Player")));
        nodes(exe, &base, items, &mut out);
    }
    out
}

/// Empreinte d'un ensemble d'écritures (FNV-1a 64 bits) : le sous-menu n'est
/// réécrit que s'il a changé (chemin, langue, actions masquées).
pub fn writes_signature(w: &[RegWrite]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (k, n, v) in w {
        let v = match v {
            RegValue::Str(s) => format!("s{s}"),
            RegValue::Dword(d) => format!("d{d}"),
        };
        for b in [k.as_str(), n.as_str(), v.as_str()]
            .iter()
            .flat_map(|x| x.bytes().chain(Some(0)))
        {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{VERSION}-{h:016x}")
}

/// Arguments `--run <action> <fichier>…` d'une commande du sous-menu.
pub fn parse_run(args: &[String]) -> Option<(String, Vec<PathBuf>)> {
    let i = args.iter().position(|a| a == RUN_ARG)?;
    let action = args.get(i + 1)?.clone();
    let files: Vec<PathBuf> = args[i + 2..].iter().map(PathBuf::from).collect();
    (!files.is_empty()).then_some((action, files))
}

pub mod modern;
#[cfg(windows)]
mod modern_win;
#[cfg(windows)]
pub mod shell;
#[cfg(windows)]
pub use modern_win::*;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(test)]
mod menu_tests {
    use super::*;

    #[test]
    fn ecritures_du_sous_menu() {
        let exe = Path::new(r"C:\Orbelo\orbelo.exe");
        let menus = vec![(
            "png".to_string(),
            vec![
                MenuNode::Sub {
                    label: "Convertir en".into(),
                    items: vec![MenuNode::Item {
                        label: "JPG".into(),
                        action: "to.jpg".into(),
                        separator_before: false,
                    }],
                    separator_before: false,
                },
                MenuNode::Item {
                    label: "Recadrer…".into(),
                    action: "edit.crop".into(),
                    separator_before: true,
                },
            ],
        )];
        let w = context_menu_writes(exe, &menus);
        let base = r"Software\Classes\SystemFileAssociations\.png\shell\Orbelo";
        assert!(w.contains(&(
            base.into(),
            "SubCommands".into(),
            RegValue::Str(String::new())
        )));
        assert!(w.contains(&(
            format!(r"{base}\shell\01\shell\01\command"),
            String::new(),
            RegValue::Str(r#""C:\Orbelo\orbelo.exe" --run to.jpg "%1""#.into())
        )));
        assert!(w.contains(&(
            format!(r"{base}\shell\02"),
            "CommandFlags".into(),
            RegValue::Dword(0x20)
        )));
        assert_ne!(writes_signature(&w), writes_signature(&w[1..]));
        assert!(context_menu_writes(exe, &[("gif".into(), vec![])]).is_empty());
    }

    #[test]
    fn commande_run() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse_run(&a(&["--run", "to.png", r"C:\a b.jpg"])),
            Some(("to.png".into(), vec![PathBuf::from(r"C:\a b.jpg")]))
        );
        assert_eq!(parse_run(&a(&["--run", "to.png"])), None);
        assert_eq!(parse_run(&a(&["--console"])), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dossier_choisi() {
        assert_eq!(
            with_app_folder(Path::new("/d/Outils")),
            Path::new("/d/Outils/Orbelo")
        );
        assert_eq!(
            with_app_folder(Path::new("/d/orbelo")),
            Path::new("/d/orbelo")
        );
        assert_eq!(with_app_folder(Path::new("/")), Path::new("/Orbelo"));
    }

    #[test]
    fn fichiers_de_donnees() {
        assert!(is_data_file("settings.ini"));
        assert!(is_data_file(".orbelo-1234-0.tmp"));
        assert!(!is_data_file("Photo.jpg"));
        assert!(!is_data_file("orbelo.exe"));
        assert!(!is_data_file(".orbelo-config"));
    }

    #[test]
    fn commandes() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            Uninstall::parse(&s(&["--uninstall"])),
            Some(Uninstall::Start { silent: false })
        );
        assert_eq!(
            Uninstall::parse(&s(&["--uninstall", "--silent"])),
            Some(Uninstall::Start { silent: true })
        );
        assert_eq!(
            Uninstall::parse(&s(&["--uninstall-finish", "42", "/opt/Orbelo", "--purge"])),
            Some(Uninstall::Finish {
                parent: 42,
                dir: PathBuf::from("/opt/Orbelo"),
                purge: true,
                silent: false
            })
        );
        // Dossier relatif ou pid invalide : refusé (jamais de suppression hasardeuse).
        assert_eq!(
            Uninstall::parse(&s(&["--uninstall-finish", "42", "Orbelo"])),
            None
        );
        assert_eq!(
            Uninstall::parse(&s(&["--uninstall-finish", "x", "/opt/Orbelo"])),
            None
        );
        assert_eq!(Uninstall::parse(&s(&["--verbose"])), None);
        assert_eq!(install_date(2026, 3, 7), "20260307");
        assert_eq!(
            uninstall_command(Path::new("C:/A b/orbelo.exe"), true),
            "\"C:/A b/orbelo.exe\" --uninstall --silent"
        );
    }
}
