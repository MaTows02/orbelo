//! Ressources Windows de l'exécutable : icônes (application, zone de
//! notification claire et sombre), informations de version et manifeste.
//! Les numéros des groupes d'icônes sont ceux utilisés dans `src/tray.rs`.

use std::path::PathBuf;

fn main() {
    let assets = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../assets");
    println!("cargo:rerun-if-changed=build.rs");
    winres::embed(&winres::Resources {
        icons: &[
            (1, assets.join("orbelo.ico")),
            (2, assets.join("tray-light.ico")),
            (3, assets.join("tray-dark.ico")),
        ],
        version: env!("CARGO_PKG_VERSION"),
        description: "Orbelo",
        internal_name: "orbelo",
        original_filename: "orbelo.exe",
        comments: "Conversion et modification de fichiers depuis le curseur, hors ligne",
        assembly_name: "Orbelo",
    });
}
