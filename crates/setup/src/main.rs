//! Installateur autonome d'Orbelo.
//!
//! Un seul fichier, aucun téléchargement : `orbelo.exe` et les licences sont
//! embarqués (compressés) dans l'installateur. Installation par utilisateur,
//! sans droits administrateur (voir la crate `install`).
//!
//! Ligne de commande (installation automatisée, tests) :
//! `Orbelo-Setup.exe [/S | --silent] [/D=<dossier> | --dir <dossier>]
//!  [--no-autostart] [--desktop] [--no-launch] [--modern-menu | --no-modern-menu]`
//! En mode silencieux, le menu court de Windows 11 (qui demande l'accord
//! administrateur) n'est ajouté qu'avec `--modern-menu`.
//! Codes de sortie : 0 installé, 1 échec, 2 annulé ou option invalide.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;

#[allow(dead_code)]
mod payload {
    include!(concat!(env!("OUT_DIR"), "/payload.rs"));
}

/// Licence d'Orbelo, copiée dans le dossier d'installation.
#[cfg_attr(not(windows), allow(dead_code))]
const LICENSE: &str = include_str!("../../../LICENSE");

/// Choix d'installation (fenêtre ou ligne de commande).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Options {
    dir: Option<PathBuf>,
    autostart: bool,
    desktop: bool,
    launch: bool,
    /// Windows 11 : Orbelo dans le menu court du clic droit (paquet clairsemé,
    /// accord administrateur demandé).
    modern_menu: bool,
    silent: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            dir: None,
            autostart: true,
            desktop: false,
            launch: true,
            modern_menu: true,
            silent: false,
        }
    }
}

impl Options {
    fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut modern = None;
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "/S" | "/s" | "--silent" => o.silent = true,
                "--dir" => o.dir = Some(PathBuf::from(it.next().ok_or("--dir")?)),
                "--no-autostart" => o.autostart = false,
                "--desktop" => o.desktop = true,
                "--no-launch" => o.launch = false,
                "--modern-menu" => modern = Some(true),
                "--no-modern-menu" => modern = Some(false),
                _ if a.starts_with("/D=") => o.dir = Some(PathBuf::from(&a[3..])),
                _ => return Err(a.clone()),
            }
        }
        o.modern_menu = modern.unwrap_or(!o.silent);
        if let Some(d) = &o.dir {
            if !d.is_absolute() {
                return Err(d.display().to_string());
            }
        }
        Ok(o)
    }
}

/// Décompresse un élément de la charge utile et vérifie sa taille ; la somme
/// de contrôle Adler-32 du flux zlib est vérifiée par le décodeur.
#[cfg_attr(not(windows), allow(dead_code))]
fn unpack(packed: &[u8], len: usize) -> Result<Vec<u8>, ()> {
    let data =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(packed, len).map_err(drop)?;
    if data.len() == len {
        Ok(data)
    } else {
        Err(())
    }
}

#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    std::process::exit(win::main());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("L'installateur d'Orbelo est un programme Windows.");
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn options() {
        assert_eq!(Options::parse(&[]).unwrap(), Options::default());
        let o = Options::parse(&s(&["/S", "--no-autostart", "--desktop", "--no-launch"])).unwrap();
        assert!(o.silent && !o.autostart && o.desktop && !o.launch);
        // Silencieux : pas de demande d'accord administrateur sans --modern-menu.
        assert!(!o.modern_menu);
        assert!(
            Options::parse(&s(&["/S", "--modern-menu"]))
                .unwrap()
                .modern_menu
        );
        assert!(
            !Options::parse(&s(&["--no-modern-menu"]))
                .unwrap()
                .modern_menu
        );
        let abs = if cfg!(windows) {
            "C:\\Outils\\Orbelo"
        } else {
            "/opt/Orbelo"
        };
        assert_eq!(
            Options::parse(&s(&[&format!("/D={abs}")])).unwrap().dir,
            Some(PathBuf::from(abs))
        );
        assert_eq!(
            Options::parse(&s(&["--dir", abs])).unwrap().dir,
            Some(PathBuf::from(abs))
        );
        assert!(Options::parse(&s(&["--dir"])).is_err());
        assert!(Options::parse(&s(&["/D=relatif"])).is_err());
        assert!(Options::parse(&s(&["--inconnu"])).is_err());
    }

    #[test]
    fn charge_utile() {
        let data: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(&data, 9);
        assert_eq!(unpack(&packed, data.len()).unwrap(), data);
        assert!(
            unpack(&packed, data.len() - 1).is_err(),
            "taille différente"
        );
        let mut bad = packed.clone();
        let n = bad.len();
        bad[n - 1] ^= 0xFF; // somme de contrôle altérée
        assert!(unpack(&bad, data.len()).is_err());
    }
}
