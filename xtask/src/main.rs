//! Outils de développement d'Orbelo (jamais distribués) :
//!
//! - `cargo xtask licenses [--target T] [--out fichier]` : liste les crates
//!   compilées dans les exécutables distribués, vérifie que leurs licences
//!   permettent une redistribution (même commerciale) et écrit
//!   `THIRD-PARTY-LICENSES.txt` avec le texte de chaque licence ;
//! - `cargo xtask dist [--target T]` : compile Orbelo et son installateur, puis
//!   écrit dans `dist/` l'exécutable, l'installateur, la version portable
//!   (zip) et les empreintes SHA-256.
//!
//! Cible par défaut : `x86_64-pc-windows-msvc` sous Windows,
//! `x86_64-pc-windows-gnu` ailleurs (compilation croisée).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

mod zip;

type Res<T> = Result<T, String>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("licenses") => licenses_cmd(&args[1..]),
        Some("dist") => dist(&args[1..]),
        _ => Err("usage : cargo xtask licenses|dist [--target T] [--out fichier]".into()),
    };
    if let Err(e) = r {
        eprintln!("xtask : {e}");
        std::process::exit(1);
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("dossier du workspace")
        .to_path_buf()
}

fn cargo() -> Command {
    Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
}

fn opt(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn default_target() -> String {
    if cfg!(windows) {
        "x86_64-pc-windows-msvc".into()
    } else {
        "x86_64-pc-windows-gnu".into()
    }
}

fn run(cmd: &mut Command) -> Res<()> {
    let st = cmd.status().map_err(|e| format!("{cmd:?} : {e}"))?;
    if st.success() {
        Ok(())
    } else {
        Err(format!("échec de {cmd:?}"))
    }
}

fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

// ---- Licences ---------------------------------------------------------------------

/// Licences SPDX acceptées : permissives, compatibles avec une redistribution
/// commerciale de l'exécutable. MPL-2.0 est acceptée (copyleft limité aux
/// fichiers de la bibliothèque, non modifiés ici).
const ALLOWED: &[&str] = &[
    "MIT",
    "MIT-0",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "0BSD",
    "ISC",
    "Zlib",
    "BSL-1.0",
    "CC0-1.0",
    "Unlicense",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "MPL-2.0",
    "OFL-1.1",
];

/// Évalue une expression SPDX : vraie si la combinaison permet la
/// redistribution (OR : l'une des branches suffit ; AND : toutes requises).
fn license_ok(expr: &str) -> bool {
    let spaced = expr
        .replace('(', " ( ")
        .replace(')', " ) ")
        .replace('/', " OR ");
    let tokens: Vec<&str> = spaced.split_whitespace().collect();
    let mut pos = 0;
    let ok = or_expr(&tokens, &mut pos);
    ok == Some(true) && pos == tokens.len()
}

fn or_expr(t: &[&str], pos: &mut usize) -> Option<bool> {
    let mut v = and_expr(t, pos)?;
    while t.get(*pos) == Some(&"OR") {
        *pos += 1;
        v |= and_expr(t, pos)?;
    }
    Some(v)
}

fn and_expr(t: &[&str], pos: &mut usize) -> Option<bool> {
    let mut v = factor(t, pos)?;
    while t.get(*pos) == Some(&"AND") {
        *pos += 1;
        v &= factor(t, pos)?;
    }
    Some(v)
}

fn factor(t: &[&str], pos: &mut usize) -> Option<bool> {
    let tok = *t.get(*pos)?;
    *pos += 1;
    if tok == "(" {
        let v = or_expr(t, pos)?;
        (t.get(*pos) == Some(&")")).then(|| *pos += 1)?;
        return Some(v);
    }
    if matches!(tok, ")" | "OR" | "AND" | "WITH") {
        return None;
    }
    let mut id = tok.to_string();
    if t.get(*pos) == Some(&"WITH") {
        id = format!("{id} WITH {}", t.get(*pos + 1)?);
        *pos += 2;
    }
    Some(ALLOWED.contains(&id.as_str()))
}

struct Crate {
    name: String,
    version: String,
    license: String,
    files: Vec<(String, String)>,
}

fn registry_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|h| PathBuf::from(h).join(".cargo"))
        })
        .unwrap_or_default();
    std::fs::read_dir(home.join("registry").join("src"))
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

fn license_files(dir: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    let mut names: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    names.sort();
    for p in names {
        let n = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let l = n.to_lowercase();
        let wanted = ["license", "licence", "copying", "notice", "copyright"]
            .iter()
            .any(|k| l.starts_with(k));
        if wanted && p.is_file() {
            if let Ok(t) = std::fs::read_to_string(&p) {
                out.push((n, t));
            }
        }
    }
    out
}

/// Crates compilées dans orbelo.exe et l'installateur, pour `target`.
fn crates(target: &str) -> Res<Vec<Crate>> {
    let out = cargo()
        .current_dir(root())
        .args([
            "tree",
            "-p",
            "orbelo",
            "-p",
            "setup",
            "-p",
            "orbelo-shell",
            "--target",
            target,
        ])
        .args(["-e", "normal", "--prefix", "none", "--format", "{p}|{l}"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let registries = registry_dirs();
    let mut seen = BTreeMap::new();
    for line in text.lines() {
        let Some((p, l)) = line.split_once('|') else {
            continue;
        };
        let l = l.trim_end_matches(" (*)").trim();
        let mut it = p.split_whitespace();
        let (Some(name), Some(v)) = (it.next(), it.next()) else {
            continue;
        };
        // Crates du workspace (chemin local) : licence d'Orbelo.
        if p.contains(" (") && !p.contains("registry") {
            continue;
        }
        let version = v.trim_start_matches('v').to_string();
        let key = format!("{name} {version}");
        if seen.contains_key(&key) {
            continue;
        }
        let dir = registries
            .iter()
            .map(|r| r.join(format!("{name}-{version}")))
            .find(|d| d.is_dir());
        let files = dir.map(|d| license_files(&d)).unwrap_or_default();
        seen.insert(
            key,
            Crate {
                name: name.to_string(),
                version,
                license: l.to_string(),
                files,
            },
        );
    }
    Ok(seen.into_values().collect())
}

fn licenses_text(target: &str) -> Res<String> {
    let list = crates(target)?;
    let refused: Vec<String> = list
        .iter()
        .filter(|c| !license_ok(&c.license))
        .map(|c| format!("{} {} ({})", c.name, c.version, c.license))
        .collect();
    if !refused.is_empty() {
        return Err(format!(
            "licences non vérifiées automatiquement, à examiner avant toute distribution :\n  {}",
            refused.join("\n  ")
        ));
    }
    let mut s = String::new();
    s.push_str(&format!(
        "Orbelo {} — licences des composants tiers\n\
         ==========================================\n\n\
         Orbelo est distribué sous licence MIT (LICENSE.txt). Les exécutables\n\
         distribués (orbelo.exe et l'installateur) intègrent les {} crates Rust\n\
         ci-dessous, compilées statiquement. Aucune n'impose de condition\n\
         incompatible avec une redistribution, y compris commerciale.\n\n",
        version(),
        list.len()
    ));
    let w = list.iter().map(|c| c.name.len()).max().unwrap_or(10);
    for c in &list {
        s.push_str(&format!(
            "  {:w$}  {:10}  {}\n",
            c.name,
            c.version,
            c.license,
            w = w
        ));
    }
    if target.ends_with("-gnu") {
        s.push_str(
            "\nChaîne de compilation GNU (MinGW-w64) : l'exécutable contient aussi des\n\
             parties statiques du runtime MinGW-w64 (licences en fin de fichier) et de\n\
             libgcc (GPLv3 avec l'exception de bibliothèque d'exécution GCC, qui\n\
             autorise la distribution du programme compilé sous toute licence).\n",
        );
    } else if target.ends_with("-msvc") {
        s.push_str(
            "\nChaîne de compilation MSVC : le runtime C de Microsoft est lié\n\
             statiquement (code redistribuable selon la licence de Visual Studio).\n",
        );
    }
    // Textes regroupés : un texte identique n'est écrit qu'une fois.
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut missing = Vec::new();
    for c in &list {
        if c.files.is_empty() {
            missing.push(format!("{} {} ({})", c.name, c.version, c.license));
        }
        for (file, t) in &c.files {
            texts
                .entry(t.trim().replace("\r\n", "\n"))
                .or_default()
                .push(format!("{} {} ({file})", c.name, c.version));
        }
    }
    s.push_str("\n\nTextes des licences\n===================\n");
    for (text, users) in &texts {
        s.push_str(&format!("\n----- {} -----\n\n{text}\n", users.join(", ")));
    }
    if !missing.is_empty() {
        s.push_str(&format!(
            "\nCrates sans fichier de licence dans leur paquet (licence déclarée entre\n\
             parenthèses ; texte standard identique à ceux ci-dessus) :\n  {}\n",
            missing.join("\n  ")
        ));
    }
    if target.ends_with("-gnu") {
        let p = std::env::var_os("MINGW_COPYRIGHT")
            .map(PathBuf::from)
            .unwrap_or_else(|| "/usr/share/doc/mingw-w64-x86-64-dev/copyright".into());
        match std::fs::read_to_string(&p) {
            Ok(t) => s.push_str(&format!("\n----- Runtime MinGW-w64 -----\n\n{}\n", t.trim())),
            Err(_) => {
                return Err(format!(
                    "{} introuvable : indiquez le fichier de licence du runtime MinGW-w64 avec MINGW_COPYRIGHT",
                    p.display()
                ))
            }
        }
    }
    // Fins de ligne Windows : le fichier s'ouvre correctement dans le Bloc-notes.
    Ok(s.replace("\r\n", "\n").replace('\n', "\r\n"))
}

fn licenses_cmd(args: &[String]) -> Res<()> {
    let target = opt(args, "--target").unwrap_or_else(default_target);
    let text = licenses_text(&target)?;
    match opt(args, "--out") {
        Some(p) => std::fs::write(&p, text).map_err(|e| format!("{p} : {e}"))?,
        None => print!("{text}"),
    }
    Ok(())
}

// ---- Distribution -------------------------------------------------------------------

const PORTABLE_README: &str = "Orbelo — version portable\r\n\
=========================\r\n\
\r\n\
Lancez orbelo.exe : aucune installation n'est nécessaire. Tant que le dossier\r\n\
« orbelo-data » se trouve à côté de orbelo.exe, les paramètres, l'historique et\r\n\
le journal y sont enregistrés (rien dans votre profil Windows).\r\n\
\r\n\
Exceptions : « Démarrer avec Windows » et le sous-menu du clic droit inscrivent\r\n\
le chemin de cet orbelo.exe dans le registre de votre compte, et le menu court\r\n\
de Windows 11 (si vous l'activez) inscrit un paquet pour ce dossier. Désactivez\r\n\
ces options dans les paramètres avant de supprimer le dossier.\r\n\
\r\n\
Pour supprimer Orbelo : quittez-le (clic droit sur son icône, Quitter), puis\r\n\
supprimez ce dossier.\r\n\
\r\n\
---\r\n\
\r\n\
Orbelo — portable version\r\n\
\r\n\
Run orbelo.exe: nothing to install. As long as the « orbelo-data » folder sits\r\n\
next to orbelo.exe, settings, history and log are stored there (nothing in your\r\n\
Windows profile). Exceptions: « Start with Windows », the right-click submenu\r\n\
and the Windows 11 compact menu register this folder in your account; turn them\r\n\
off in the settings before deleting the folder. To remove Orbelo, quit it (right-click its icon, Quit) and\r\n\
delete this folder.\r\n";

const DATA_README: &str = "Ce dossier contient les données de cette copie portable d'Orbelo\r\n\
(paramètres, historique, journal). Le supprimer remet Orbelo dans son mode\r\n\
installé : les données iraient alors dans %LOCALAPPDATA%\\Orbelo.\r\n";

fn dist(args: &[String]) -> Res<()> {
    let target = opt(args, "--target").unwrap_or_else(default_target);
    let root = root();
    let bin = root.join("target").join(&target).join("release");
    eprintln!("== Orbelo ({target})");
    run(cargo().current_dir(&root).args([
        "build",
        "--release",
        "-p",
        "orbelo",
        "--target",
        &target,
    ]))?;
    let exe = bin.join("orbelo.exe");
    eprintln!("== Menu court de Windows 11 (orbelo_shell.dll)");
    run(cargo().current_dir(&root).args([
        "build",
        "--release",
        "-p",
        "orbelo-shell",
        "--target",
        &target,
    ]))?;
    let dll = bin.join("orbelo_shell.dll");
    let work = root.join("target").join("dist-work");
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    eprintln!("== Licences des dépendances");
    let licenses = work.join("THIRD-PARTY-LICENSES.txt");
    // Ne bloque jamais la production des fichiers : en cas d'échec, une liste
    // simple renvoie vers `cargo xtask licenses`.
    let text = licenses_text(&target).unwrap_or_else(|e| {
        eprintln!("   (avertissement) {e}");
        format!(
            "Orbelo {} — composants tiers : voir Cargo.lock et `cargo xtask licenses`.\r\n",
            version()
        )
    });
    std::fs::write(&licenses, text).map_err(|e| e.to_string())?;
    eprintln!("== Installateur");
    run(cargo()
        .current_dir(&root)
        .env("ORBELO_EXE", &exe)
        .env("ORBELO_LICENSES", &licenses)
        .env("ORBELO_SHELL_DLL", &dll)
        .args(["build", "--release", "-p", "setup", "--target", &target]))?;

    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).map_err(|e| e.to_string())?;
    let v = version();
    let setup_name = format!("Orbelo-Setup-{v}.exe");
    let zip_name = format!("Orbelo-{v}-portable.zip");
    let copy = |from: &Path, name: &str| {
        std::fs::copy(from, dist.join(name))
            .map(drop)
            .map_err(|e| format!("{} : {e}", from.display()))
    };
    copy(&exe, "orbelo.exe")?;
    copy(&dll, "orbelo_shell.dll")?;
    copy(&bin.join("orbelo-setup.exe"), &setup_name)?;
    let read = |p: &Path| std::fs::read(p).map_err(|e| format!("{} : {e}", p.display()));
    let license = read(&root.join("LICENSE"))?;
    let mut z = zip::Writer::new();
    z.dir("Orbelo/");
    z.file("Orbelo/orbelo.exe", &read(&exe)?);
    z.file("Orbelo/orbelo_shell.dll", &read(&dll)?);
    z.file("Orbelo/LISEZ-MOI.txt", PORTABLE_README.as_bytes());
    z.file("Orbelo/LICENSE.txt", &license);
    z.file("Orbelo/THIRD-PARTY-LICENSES.txt", &read(&licenses)?);
    z.dir("Orbelo/orbelo-data/");
    z.file("Orbelo/orbelo-data/LISEZ-MOI.txt", DATA_README.as_bytes());
    std::fs::write(dist.join(&zip_name), z.finish()).map_err(|e| e.to_string())?;

    let mut sums = String::new();
    for name in [
        "orbelo.exe",
        "orbelo_shell.dll",
        setup_name.as_str(),
        zip_name.as_str(),
    ] {
        let data = read(&dist.join(name))?;
        sums.push_str(&format!("{}  {name}\n", zip::hex(&zip::sha256(&data))));
        eprintln!("   {name:28} {:>12} octets", data.len());
    }
    std::fs::write(dist.join("SHA256SUMS.txt"), sums).map_err(|e| e.to_string())?;
    eprintln!("== Fichiers prêts dans {}", dist.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_spdx() {
        assert!(license_ok("MIT"));
        assert!(license_ok("MIT OR Apache-2.0"));
        assert!(license_ok("(MIT OR Apache-2.0) AND Unicode-3.0"));
        assert!(license_ok(
            "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT"
        ));
        assert!(license_ok("MIT/Apache-2.0"));
        assert!(license_ok("Zlib OR Apache-2.0 OR MIT"));
        assert!(!license_ok("GPL-3.0"));
        assert!(!license_ok("LGPL-2.1-or-later"));
        assert!(
            license_ok("GPL-3.0 OR MIT"),
            "une alternative permissive suffit"
        );
        assert!(!license_ok("MIT AND GPL-2.0"));
        assert!(!license_ok("(MIT OR GPL-3.0) AND GPL-3.0"));
        assert!(!license_ok("MIT OR"));
        assert!(!license_ok(""));
    }
}
