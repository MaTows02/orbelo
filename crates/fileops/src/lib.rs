//! Écriture sûre des fichiers produits par Orbelo.
//!
//! Règles du cahier des charges appliquées ici :
//! - un résultat est toujours un **nouveau** fichier, dans le dossier de l'original ;
//! - un fichier existant n'est **jamais** écrasé, même en cas de course avec un
//!   autre programme : la publication échoue si le nom est pris, et on essaie
//!   le nom suivant (« Photo (2).jpg ») ;
//! - le contenu est d'abord écrit dans un fichier temporaire du même dossier,
//!   puis publié par un renommage atomique : un résultat incomplet n'apparaît
//!   jamais sous son nom final ;
//! - le temporaire est supprimé automatiquement en cas d'erreur, d'annulation
//!   ou de panique (Drop).
#![deny(unsafe_code)]

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Nombre maximal de candidats essayés avant d'abandonner (« Photo (999).jpg »).
const MAX_CANDIDATES: u32 = 999;

/// Nom de sortie souhaité, à partir de l'original.
///
/// `suffix` est ajouté au nom (« Photo » + « Compressed » → « Photo Compressed ») ;
/// `ext` est la nouvelle extension, sans point.
pub fn desired_name(source: &Path, suffix: Option<&str>, ext: &str) -> OsString {
    let mut name = source
        .file_stem()
        .map(OsString::from)
        .unwrap_or_else(|| OsString::from("Orbelo"));
    if let Some(s) = suffix.filter(|s| !s.is_empty()) {
        name.push(" ");
        name.push(s);
    }
    name.push(".");
    name.push(ext);
    name
}

/// N-ième candidat pour un nom donné : 1 → nom tel quel, 2 → « nom (2).ext ».
pub fn candidate(name: &Path, n: u32) -> PathBuf {
    if n <= 1 {
        return name.to_path_buf();
    }
    let stem = name.file_stem().map(OsString::from).unwrap_or_default();
    let mut s = stem;
    s.push(format!(" ({n})"));
    if let Some(ext) = name.extension() {
        s.push(".");
        s.push(ext);
    }
    match name.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.join(s),
        _ => PathBuf::from(s),
    }
}

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Fichier de sortie en cours d'écriture. Tant que [`Pending::publish`] n'a
/// pas réussi, le fichier temporaire est supprimé à la destruction.
pub struct Pending {
    tmp: PathBuf,
    target: PathBuf,
    writer: Option<BufWriter<File>>,
}

impl Pending {
    /// Prépare l'écriture de `target` (chemin complet souhaité) via un
    /// temporaire caché dans le même dossier.
    pub fn create(target: impl Into<PathBuf>) -> io::Result<Self> {
        let target = target.into();
        let dir = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".orbelo-{}-{n}.tmp", std::process::id()));
        // create_new : n'écrase jamais rien, même un temporaire.
        let file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        Ok(Pending {
            tmp,
            target,
            writer: Some(BufWriter::with_capacity(1 << 16, file)),
        })
    }

    /// Flux d'écriture (tamponné).
    pub fn writer(&mut self) -> &mut BufWriter<File> {
        self.writer
            .as_mut()
            .expect("écrivain présent tant que non publié")
    }

    /// Chemin du temporaire (pour les bibliothèques qui écrivent par chemin).
    pub fn tmp_path(&self) -> &Path {
        &self.tmp
    }

    /// Vide les tampons et renvoie la taille actuelle du résultat (pour
    /// décider de ne pas publier une compression sans gain).
    pub fn written_len(&mut self) -> io::Result<u64> {
        self.writer().flush()?;
        Ok(std::fs::metadata(&self.tmp)?.len())
    }

    /// Vide les tampons, force l'écriture sur disque et publie sous le premier
    /// nom libre. Renvoie le chemin final.
    pub fn publish(mut self) -> io::Result<PathBuf> {
        if let Some(w) = self.writer.take() {
            let file = w.into_inner().map_err(|e| e.into_error())?;
            file.sync_all()?;
        }
        for n in 1..=MAX_CANDIDATES {
            let dst = candidate(&self.target, n);
            match rename_no_replace(&self.tmp, &dst) {
                Ok(()) => {
                    self.tmp = PathBuf::new(); // plus rien à nettoyer
                    return Ok(dst);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "aucun nom libre pour le résultat",
        ))
    }
}

impl Write for Pending {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writer().write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.writer().flush()
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.writer = None; // ferme le handle avant suppression (obligatoire sous Windows)
        if !self.tmp.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}

/// Renomme `from` en `to` **sans jamais remplacer** un fichier existant.
/// Renvoie `ErrorKind::AlreadyExists` si `to` existe.
#[cfg(windows)]
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    win::move_no_replace(from, to)
}

/// Renomme `from` en `to` **sans jamais remplacer** un fichier existant.
/// Renvoie `ErrorKind::AlreadyExists` si `to` existe.
#[cfg(not(windows))]
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    // Un lien physique échoue si la destination existe : publication atomique
    // sans remplacement, puis retrait du nom temporaire.
    std::fs::hard_link(from, to)?;
    std::fs::remove_file(from)
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win {
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Path, Prefix};
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};

    /// Chemin « verbatim » (`\\?\`) pour lever la limite de 260 caractères.
    /// Les chemins reçus de l'Explorateur sont absolus et normalisés.
    fn verbatim(p: &Path) -> Vec<u16> {
        let mut out: Vec<u16> = Vec::new();
        let mut comps = p.components();
        match comps.next() {
            Some(Component::Prefix(pre)) => match pre.kind() {
                Prefix::Disk(_) => {
                    out.extend(r"\\?\".encode_utf16());
                    out.extend(pre.as_os_str().encode_wide());
                }
                Prefix::UNC(server, share) => {
                    out.extend(r"\\?\UNC\".encode_utf16());
                    out.extend(server.encode_wide());
                    out.push(b'\\' as u16);
                    out.extend(share.encode_wide());
                }
                _ => out.extend(pre.as_os_str().encode_wide()),
            },
            _ => {
                // Chemin relatif (tests) : laissé tel quel.
                out.extend(p.as_os_str().encode_wide());
                out.push(0);
                return out;
            }
        }
        for c in comps {
            match c {
                Component::RootDir => {}
                Component::Normal(s) => {
                    out.push(b'\\' as u16);
                    out.extend(s.encode_wide());
                }
                _ => {}
            }
        }
        out.push(0);
        out
    }

    pub fn move_no_replace(from: &Path, to: &Path) -> io::Result<()> {
        let (f, t) = (verbatim(from), verbatim(to));
        // SAFETY: deux chaînes UTF-16 terminées par zéro, vivantes pendant l'appel.
        // Sans MOVEFILE_REPLACE_EXISTING, l'appel échoue si la destination existe.
        let ok = unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), MOVEFILE_WRITE_THROUGH) };
        if ok != 0 {
            Ok(())
        } else {
            let e = io::Error::last_os_error();
            // ERROR_FILE_EXISTS (80) / ERROR_ALREADY_EXISTS (183)
            match e.raw_os_error() {
                Some(80) | Some(183) => Err(io::Error::new(io::ErrorKind::AlreadyExists, e)),
                _ => Err(e),
            }
        }
    }
}

/// Dossier de sortie en cours de remplissage (extraction d'archive).
/// Créé caché dans le dossier de destination, publié par renommage sous le
/// premier nom libre ; supprimé avec son contenu s'il n'est pas publié.
pub struct PendingDir {
    tmp: PathBuf,
    target: PathBuf,
}

impl PendingDir {
    pub fn create(target: impl Into<PathBuf>) -> io::Result<Self> {
        let target = target.into();
        let dir = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".orbelo-{}-{n}.tmpdir", std::process::id()));
        std::fs::create_dir(&tmp)?;
        Ok(PendingDir { tmp, target })
    }

    /// Dossier temporaire où écrire le contenu.
    pub fn path(&self) -> &Path {
        &self.tmp
    }

    /// Publie le dossier sous le premier nom libre (« Photos (2) »).
    pub fn publish(mut self) -> io::Result<PathBuf> {
        for n in 1..=MAX_CANDIDATES {
            let dst = candidate(&self.target, n);
            match rename_dir_no_replace(&self.tmp, &dst) {
                Ok(()) => {
                    self.tmp = PathBuf::new();
                    return Ok(dst);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "aucun nom libre pour le résultat",
        ))
    }
}

impl Drop for PendingDir {
    fn drop(&mut self) {
        if !self.tmp.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.tmp);
        }
    }
}

/// Renomme un dossier sans jamais remplacer une entrée existante.
#[cfg(windows)]
pub fn rename_dir_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    win::move_no_replace(from, to)
}

/// Renomme un dossier sans jamais remplacer une entrée existante (hors
/// Windows, utilisé par les tests : la vérification précède le renommage).
#[cfg(not(windows))]
pub fn rename_dir_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "existe déjà"));
    }
    std::fs::rename(from, to)
}

/// Taille d'un fichier, ou 0 s'il est illisible.
pub fn size_of(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("orbelo-fileops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn noms() {
        assert_eq!(
            desired_name(Path::new("C:/x/Document.pdf"), None, "jpg"),
            "Document.jpg"
        );
        assert_eq!(
            desired_name(Path::new("Photo.jpg"), Some("Compressed"), "jpg"),
            "Photo Compressed.jpg"
        );
        assert_eq!(
            desired_name(Path::new("archive.tar.gz"), None, "zip"),
            "archive.tar.zip"
        );
        assert_eq!(
            candidate(Path::new("/a/Photo.jpg"), 1),
            PathBuf::from("/a/Photo.jpg")
        );
        assert_eq!(
            candidate(Path::new("/a/Photo.jpg"), 2),
            PathBuf::from("/a/Photo (2).jpg")
        );
        assert_eq!(
            candidate(Path::new("été 日本.png"), 3),
            PathBuf::from("été 日本 (3).png")
        );
    }

    #[test]
    fn publication_sans_ecrasement() {
        let d = tmpdir("pub");
        let target = d.join("Photo.jpg");
        std::fs::write(&target, b"original").unwrap();
        let mut p = Pending::create(&target).unwrap();
        p.write_all(b"nouveau").unwrap();
        let out = p.publish().unwrap();
        assert_eq!(out, d.join("Photo (2).jpg"));
        assert_eq!(
            std::fs::read(&target).unwrap(),
            b"original",
            "l'original n'est jamais modifié"
        );
        assert_eq!(std::fs::read(&out).unwrap(), b"nouveau");
        let mut p = Pending::create(&target).unwrap();
        p.write_all(b"3").unwrap();
        assert_eq!(p.publish().unwrap(), d.join("Photo (3).jpg"));
        // Aucun temporaire ne reste.
        let left: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name())
            .collect();
        assert!(
            left.iter().all(|n| !n.to_string_lossy().ends_with(".tmp")),
            "{left:?}"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn nettoyage_si_abandon() {
        let d = tmpdir("drop");
        let tmp;
        {
            let mut p = Pending::create(d.join("X.png")).unwrap();
            p.write_all(&[0u8; 1000]).unwrap();
            tmp = p.tmp_path().to_path_buf();
            assert!(tmp.exists());
        } // abandon (erreur, annulation)
        assert!(!tmp.exists());
        assert!(!d.join("X.png").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn renommage_refuse_si_existe() {
        let d = tmpdir("ren");
        std::fs::write(d.join("a"), b"a").unwrap();
        std::fs::write(d.join("b"), b"b").unwrap();
        let e = rename_no_replace(&d.join("a"), &d.join("b")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(d.join("b")).unwrap(), b"b");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
