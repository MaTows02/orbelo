//! Ressources de l'installateur (icône, version, manifeste sans élévation) et
//! charge utile : `orbelo.exe` et les licences des dépendances, compressés
//! (zlib, somme de contrôle Adler-32 vérifiée à la décompression).
//!
//! Variables d'environnement (posées par `cargo xtask dist`) :
//! - `ORBELO_EXE` : chemin de l'`orbelo.exe` compilé à embarquer ;
//! - `ORBELO_LICENSES` : chemin de `THIRD-PARTY-LICENSES.txt` ;
//! - `ORBELO_SHELL_DLL` : chemin d'`orbelo_shell.dll` (menu court de Windows 11).
//!
//! Sans `ORBELO_EXE`, l'installateur est compilé sans application et le dit
//! clairement à l'exécution (cas des simples `cargo build` / `cargo clippy`).

use std::path::{Path, PathBuf};

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets = root.join("../../assets");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=ORBELO_EXE");
    println!("cargo:rerun-if-env-changed=ORBELO_LICENSES");
    println!("cargo:rerun-if-env-changed=ORBELO_SHELL_DLL");
    winres::embed(&winres::Resources {
        icons: &[(1, assets.join("orbelo.ico"))],
        version: env!("CARGO_PKG_VERSION"),
        description: "Installation d'Orbelo",
        internal_name: "orbelo-setup",
        original_filename: "Orbelo-Setup.exe",
        comments: "Installateur autonome et hors ligne, sans droits administrateur",
        assembly_name: "Orbelo.Setup",
    });

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let exe = std::env::var_os("ORBELO_EXE").map(PathBuf::from);
    let licenses = std::env::var_os("ORBELO_LICENSES").map(PathBuf::from);
    let shell = std::env::var_os("ORBELO_SHELL_DLL").map(PathBuf::from);
    let (exe, licenses, shell) = match (exe, licenses, shell) {
        (Some(e), Some(l), Some(d)) => (read(&e), read(&l), read(&d)),
        (Some(_), _, _) => {
            panic!("ORBELO_LICENSES et ORBELO_SHELL_DLL doivent accompagner ORBELO_EXE")
        }
        _ => (Vec::new(), Vec::new(), Vec::new()),
    };
    let mut rs = String::new();
    for (name, data) in [("EXE", &exe), ("LICENSES", &licenses), ("SHELL", &shell)] {
        let file = out.join(format!("{}.zlib", name.to_lowercase()));
        let packed = if data.is_empty() {
            Vec::new()
        } else {
            miniz_oxide::deflate::compress_to_vec_zlib(data, 9)
        };
        std::fs::write(&file, &packed).unwrap();
        rs.push_str(&format!(
            "pub const {name}: &[u8] = include_bytes!({:?});\npub const {name}_LEN: usize = {};\n",
            file.display().to_string(),
            data.len()
        ));
    }
    std::fs::write(out.join("payload.rs"), rs).unwrap();
}

fn read(p: &Path) -> Vec<u8> {
    println!("cargo:rerun-if-changed={}", p.display());
    std::fs::read(p).unwrap_or_else(|e| panic!("{} : {e}", p.display()))
}
