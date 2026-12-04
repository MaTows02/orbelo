//! Moteurs de conversion d'Orbelo et registre des capacités.
//!
//! Principe : le menu radial n'affiche **que** les actions que ces moteurs
//! savent réellement exécuter ([`registry::actions_for`]). Tout le code est
//! du Rust pur (aucune DLL, aucun runtime) : les décodeurs d'images, de SVG
//! et de PDF sont sûrs en mémoire face à des fichiers malveillants, et des
//! limites de taille bornent la mémoire consommée.
//!
//! Rien n'est chargé ni alloué tant qu'aucune action n'est lancée : le code
//! des moteurs n'est mappé en mémoire par Windows qu'au premier appel, et
//! toutes les ressources (polices pour le SVG, caches PDF, images décodées)
//! sont libérées à la fin de chaque tâche.
#![forbid(unsafe_code)]

pub mod annotate;
pub mod archive;
mod audio;
pub mod edit;
pub mod format;
pub mod job;
pub mod markdown;
mod mddocx;
mod mdpdf;
mod meta;
mod office;
mod pdf;
mod raster;
pub mod registry;
pub mod sheet;
mod svg;

pub use format::Format;
/// Réexporté pour que l'interface manipule les mêmes types d'image.
pub use image;
pub use job::{run, run_edit, Ctx, Naming, Output, Report};
pub use raster::{Encode, PngLevel};
pub use registry::{actions_for, actions_with, available, Action, Category, Editor, Op, Prefs};

/// Erreur lisible par l'utilisateur (français), sans données personnelles.
#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind::*;
        Error(match e.kind() {
            NotFound => "fichier introuvable".into(),
            PermissionDenied => "accès refusé (fichier verrouillé ou dossier protégé)".into(),
            StorageFull => "espace disque insuffisant".into(),
            _ => format!("erreur d'entrée/sortie : {e}"),
        })
    }
}

impl From<image::ImageError> for Error {
    fn from(e: image::ImageError) -> Self {
        use image::ImageError::*;
        Error(match e {
            Limits(_) => "image trop grande pour être traitée en sécurité".into(),
            Unsupported(u) => format!("format non pris en charge : {u}"),
            Decoding(d) => format!("image illisible ou corrompue : {d}"),
            Encoding(d) => format!("échec de l'encodage : {d}"),
            IoError(io) => return io.into(),
            other => other.to_string(),
        })
    }
}

pub type Result<T> = std::result::Result<T, Error>;
