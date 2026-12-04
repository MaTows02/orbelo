//! Archives : extraction (ZIP, 7z, TAR, GZ, XZ, LZMA, BZ2) et création de ZIP.
//!
//! Sécurité de l'extraction :
//! - chaque chemin est nettoyé : jamais de chemin absolu, de lecteur, de `..`
//!   ni de nom réservé de Windows ; un fichier ne peut sortir du dossier créé ;
//! - les liens symboliques et les fichiers spéciaux sont ignorés ;
//! - le volume total et le nombre d'entrées sont bornés (« bombes » d'archive) ;
//! - tout est extrait dans un dossier temporaire caché, publié d'un coup sous
//!   un nom libre, et supprimé en cas d'erreur ou d'annulation.

use crate::{Error, Result};
use fileops::PendingDir;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};

/// Volume décompressé maximal d'une extraction.
pub const MAX_TOTAL: u64 = 64 << 30;
/// Nombre maximal d'entrées.
pub const MAX_ENTRIES: usize = 500_000;

/// Contexte d'extraction : annulation et compteurs.
struct Sink<'a> {
    root: PathBuf,
    total: u64,
    entries: usize,
    cancel: &'a dyn Fn() -> bool,
}

impl Sink<'_> {
    fn check(&mut self) -> Result<()> {
        if (self.cancel)() {
            return Err(Error("annulé".into()));
        }
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(Error("archive trop grande (trop d'entrées)".into()));
        }
        Ok(())
    }

    fn dir(&mut self, name: &str) -> Result<()> {
        self.check()?;
        if let Some(rel) = safe_rel(name) {
            std::fs::create_dir_all(self.root.join(rel))?;
        }
        Ok(())
    }

    /// Écrit une entrée ; un nom en double est ignoré (jamais d'écrasement).
    fn file(&mut self, name: &str, r: &mut dyn Read) -> Result<()> {
        self.check()?;
        let Some(rel) = safe_rel(name) else {
            return Ok(());
        };
        let path = self.root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut f = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let mut buf = vec![0u8; 1 << 16];
        loop {
            if (self.cancel)() {
                return Err(Error("annulé".into()));
            }
            let n = match r.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(Error(format!("archive corrompue : {e}"))),
            };
            self.total += n as u64;
            if self.total > MAX_TOTAL {
                return Err(Error(
                    "archive trop volumineuse une fois décompressée (64 Go au plus)".into(),
                ));
            }
            f.write_all(&buf[..n])?;
        }
        Ok(())
    }
}

/// Chemin relatif sûr pour un nom d'entrée d'archive, ou `None` s'il n'en
/// reste rien. Les caractères interdits par Windows sont remplacés par `_`.
pub fn safe_rel(name: &str) -> Option<PathBuf> {
    const RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let mut out = PathBuf::new();
    for part in name.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            // Remonter hors du dossier : l'entrée entière est refusée.
            return None;
        }
        let mut clean: String = part
            .chars()
            .map(|c| {
                if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        // Windows ignore les points et espaces finaux : « a. » vaudrait « a ».
        while clean.ends_with(['.', ' ']) {
            clean.pop();
        }
        if clean.is_empty() {
            clean.push('_');
        }
        let stem = clean.split('.').next().unwrap_or("").to_ascii_uppercase();
        if RESERVED.contains(&stem.as_str()) {
            clean.insert(0, '_');
        }
        out.push(clean);
    }
    // Garde-fou : uniquement des composants normaux.
    if out.as_os_str().is_empty() || out.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(out)
}

/// Type d'archive d'après le nom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Zip,
    SevenZ,
    Tar(Codec),
    /// Un seul fichier compressé (« notes.txt.gz »).
    Single(Codec),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Codec {
    None,
    Gz,
    Xz,
    Lzma,
    Bz2,
}

fn kind(path: &Path) -> Option<Kind> {
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    let ext = name.rsplit('.').next()?;
    let inner_tar = |suffix: &str| {
        name.strip_suffix(suffix)
            .is_some_and(|s| s.ends_with(".tar"))
    };
    Some(match ext {
        "zip" | "cbz" | "jar" | "war" | "ear" | "apk" | "aab" | "ipa" => Kind::Zip,
        "7z" | "cb7" => Kind::SevenZ,
        "tar" => Kind::Tar(Codec::None),
        "tgz" => Kind::Tar(Codec::Gz),
        "txz" => Kind::Tar(Codec::Xz),
        "tbz2" | "tbz" => Kind::Tar(Codec::Bz2),
        "gz" if inner_tar(".gz") => Kind::Tar(Codec::Gz),
        "xz" if inner_tar(".xz") => Kind::Tar(Codec::Xz),
        "lzma" if inner_tar(".lzma") => Kind::Tar(Codec::Lzma),
        "bz2" if inner_tar(".bz2") => Kind::Tar(Codec::Bz2),
        "gz" => Kind::Single(Codec::Gz),
        "xz" => Kind::Single(Codec::Xz),
        "lzma" => Kind::Single(Codec::Lzma),
        "bz2" => Kind::Single(Codec::Bz2),
        _ => return None,
    })
}

fn decoder<'a>(codec: Codec, r: impl Read + 'a) -> Result<Box<dyn Read + 'a>> {
    Ok(match codec {
        Codec::None => Box::new(r),
        Codec::Gz => Box::new(flate2::read::MultiGzDecoder::new(r)),
        Codec::Xz => Box::new(lzma_rust2::XzReader::new(r, true)),
        Codec::Lzma => Box::new(
            lzma_rust2::LzmaReader::new_mem_limit(r, 1 << 20, None)
                .map_err(|e| Error(format!("archive LZMA illisible : {e}")))?,
        ),
        Codec::Bz2 => Box::new(bzip2::read::MultiBzDecoder::new(r)),
    })
}

/// Nom du dossier (ou du fichier) créé : l'archive sans ses extensions
/// (« Photos.tar.gz » → « Photos »).
pub fn output_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let lower = name.to_ascii_lowercase();
    for suffix in [".tar.gz", ".tar.xz", ".tar.lzma", ".tar.bz2"] {
        if lower.ends_with(suffix) && lower.len() > suffix.len() {
            return name[..name.len() - suffix.len()].to_string();
        }
    }
    match name.rfind('.') {
        Some(i) if i > 0 => name[..i].to_string(),
        _ => format!("{name} (extrait)"),
    }
}

/// Extrait `input` dans un nouveau dossier `dir/<nom de l'archive>` (ou, pour
/// un fichier unique compressé, crée ce fichier). Renvoie le chemin créé.
pub fn extract(input: &Path, dir: &Path, cancel: &dyn Fn() -> bool) -> Result<PathBuf> {
    let kind = kind(input).ok_or_else(|| Error("type d'archive non pris en charge".into()))?;
    let name = output_name(input);
    if let Kind::Single(codec) = kind {
        let f = BufReader::new(File::open(input)?);
        let mut r = decoder(codec, f)?;
        let mut p = fileops::Pending::create(dir.join(&name))?;
        let mut sink = Sink {
            root: PathBuf::new(),
            total: 0,
            entries: 0,
            cancel,
        };
        copy_limited(&mut sink, &mut r, &mut p)?;
        return Ok(p.publish()?);
    }
    let pending = PendingDir::create(dir.join(&name))?;
    let mut sink = Sink {
        root: pending.path().to_path_buf(),
        total: 0,
        entries: 0,
        cancel,
    };
    match kind {
        Kind::Zip => zip_extract(input, &mut sink)?,
        Kind::SevenZ => sevenz_extract(input, &mut sink)?,
        Kind::Tar(codec) => {
            let f = BufReader::new(File::open(input)?);
            tar_extract(decoder(codec, f)?, &mut sink)?;
        }
        Kind::Single(_) => unreachable!(),
    }
    if sink.entries == 0 {
        return Err(Error("archive vide".into()));
    }
    Ok(pending.publish()?)
}

fn copy_limited(sink: &mut Sink, r: &mut dyn Read, w: &mut dyn Write) -> Result<()> {
    let mut buf = vec![0u8; 1 << 16];
    loop {
        if (sink.cancel)() {
            return Err(Error("annulé".into()));
        }
        let n = match r.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Error(format!("archive corrompue : {e}"))),
        };
        sink.total += n as u64;
        if sink.total > MAX_TOTAL {
            return Err(Error(
                "archive trop volumineuse une fois décompressée (64 Go au plus)".into(),
            ));
        }
        w.write_all(&buf[..n])?;
    }
}

fn zip_extract(input: &Path, sink: &mut Sink) -> Result<()> {
    let f = BufReader::new(File::open(input)?);
    let mut z = zip::ZipArchive::new(f).map_err(|_| Error("archive ZIP illisible".into()))?;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(zip_err)?;
        let name = e.name().map_err(zip_err)?.into_owned();
        if e.is_dir() {
            sink.dir(&name)?;
        } else if e.is_symlink() {
            continue;
        } else {
            sink.file(&name, &mut e)?;
        }
    }
    Ok(())
}

fn zip_err(e: zip::result::ZipError) -> Error {
    let s = e.to_string();
    if s.to_ascii_lowercase().contains("password") || s.contains("encrypt") {
        Error("archive protégée par mot de passe : non prise en charge".into())
    } else if s.to_ascii_lowercase().contains("compression method") {
        Error(format!("méthode de compression non prise en charge ({s})"))
    } else {
        Error(format!("archive ZIP illisible : {s}"))
    }
}

fn tar_extract(r: impl Read, sink: &mut Sink) -> Result<()> {
    let mut a = tar::Archive::new(r);
    let entries = a
        .entries()
        .map_err(|e| Error(format!("archive TAR illisible : {e}")))?;
    for e in entries {
        let mut e = e.map_err(|e| Error(format!("archive TAR illisible : {e}")))?;
        let name = String::from_utf8_lossy(&e.path_bytes()).into_owned();
        match e.header().entry_type() {
            tar::EntryType::Directory => sink.dir(&name)?,
            tar::EntryType::Regular | tar::EntryType::Continuous => sink.file(&name, &mut e)?,
            // Liens, périphériques, métadonnées : ignorés.
            _ => {}
        }
    }
    Ok(())
}

fn sevenz_extract(input: &Path, sink: &mut Sink) -> Result<()> {
    let f = BufReader::new(File::open(input)?);
    let mut a =
        sevenz_rust2::ArchiveReader::new(f, sevenz_rust2::Password::empty()).map_err(sevenz_err)?;
    let mut failure: Option<Error> = None;
    let r = a.for_each_entries(|entry, reader| {
        let res = if entry.is_directory() {
            sink.dir(entry.name())
        } else if entry.is_anti_item {
            Ok(())
        } else {
            sink.file(entry.name(), reader)
        };
        match res {
            Ok(()) => Ok(true),
            Err(e) => {
                failure = Some(e);
                Err(std::io::Error::other("arrêt").into())
            }
        }
    });
    if let Some(e) = failure {
        return Err(e);
    }
    r.map_err(sevenz_err)
}

fn sevenz_err(e: sevenz_rust2::Error) -> Error {
    let s = e.to_string();
    if s.to_ascii_lowercase().contains("password") {
        Error("archive protégée par mot de passe : non prise en charge".into())
    } else {
        Error(format!(
            "archive 7z illisible : {}",
            s.chars().take(120).collect::<String>()
        ))
    }
}

// ---------------------------------------------------------------------------
// Création

/// Extensions déjà compressées : stockées telles quelles (le ZIP n'y gagne rien).
const STORED: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "avif", "heic", "heif", "jxl", "mp3", "m4a", "aac", "ogg",
    "opus", "flac", "mp4", "m4v", "mov", "mkv", "webm", "avi", "zip", "7z", "rar", "gz", "xz",
    "bz2", "zst", "docx", "xlsx", "pptx", "odt", "ods", "odp", "epub", "jar", "apk", "cbz", "pdf",
];

/// Crée une archive ZIP contenant `inputs` (fichiers et dossiers, récursivement).
/// Chaque élément est placé à la racine sous son nom.
pub fn create_zip<W: Write + Seek>(
    inputs: &[PathBuf],
    w: W,
    cancel: &dyn Fn() -> bool,
    skip: &dyn Fn(&Path) -> bool,
) -> Result<W> {
    let mut z = zip::ZipWriter::new(w);
    for input in inputs {
        let name = input
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| Error("élément sans nom".into()))?;
        add(&mut z, input, &name, cancel, skip)?;
    }
    z.finish()
        .map_err(|e| Error(format!("échec de l'écriture du ZIP : {e}")))
}

fn add<W: Write + Seek>(
    z: &mut zip::ZipWriter<W>,
    path: &Path,
    name: &str,
    cancel: &dyn Fn() -> bool,
    skip: &dyn Fn(&Path) -> bool,
) -> Result<()> {
    use zip::write::SimpleFileOptions;
    if cancel() {
        return Err(Error("annulé".into()));
    }
    if skip(path) {
        return Ok(());
    }
    let meta = std::fs::symlink_metadata(path)?;
    let zerr = |e: zip::result::ZipError| Error(format!("échec de l'écriture du ZIP : {e}"));
    let time = meta.modified().ok().and_then(dos_time);
    let mut opts = SimpleFileOptions::default();
    if let Some(t) = time {
        opts = opts.last_modified_time(t);
    }
    if meta.file_type().is_symlink() {
        // Les liens (et jonctions) ne sont pas suivis : rien hors de la sélection.
        return Ok(());
    }
    if meta.is_dir() {
        z.add_directory(format!("{name}/"), opts).map_err(zerr)?;
        let mut children: Vec<_> = std::fs::read_dir(path)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .collect();
        children.sort();
        for c in children {
            let child = c
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            add(z, &c, &format!("{name}/{child}"), cancel, skip)?;
        }
        return Ok(());
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let method = if STORED.contains(&ext.as_str()) {
        zip::CompressionMethod::Stored
    } else {
        zip::CompressionMethod::Deflated
    };
    let opts = opts
        .compression_method(method)
        .large_file(meta.len() >= 0xFFFF_0000);
    z.start_file(name, opts).map_err(zerr)?;
    let mut f = File::open(path)?;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        if cancel() {
            return Err(Error("annulé".into()));
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        z.write_all(&buf[..n])?;
    }
    Ok(())
}

/// Date de modification au format DOS du ZIP (UTC, 1980 à 2107).
fn dos_time(t: std::time::SystemTime) -> Option<zip::DateTime> {
    let secs = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    let (y, m, d) = crate::sheet::civil(secs.div_euclid(86_400));
    let s = secs.rem_euclid(86_400);
    zip::DateTime::from_date_and_time(
        u16::try_from(y).ok()?,
        m as u8,
        d as u8,
        (s / 3600) as u8,
        (s / 60 % 60) as u8,
        (s % 60) as u8,
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chemins_surs() {
        assert_eq!(safe_rel("a/b.txt"), Some(PathBuf::from("a").join("b.txt")));
        assert_eq!(safe_rel("../evil"), None);
        assert_eq!(safe_rel("a/../../evil"), None);
        assert_eq!(
            safe_rel("/etc/passwd"),
            Some(PathBuf::from("etc").join("passwd"))
        );
        assert_eq!(
            safe_rel("C:\\Windows\\x.dll"),
            Some(PathBuf::from("C_").join("Windows").join("x.dll"))
        );
        assert_eq!(safe_rel("dir\\..\\x"), None);
        assert_eq!(safe_rel("CON.txt"), Some(PathBuf::from("_CON.txt")));
        assert_eq!(safe_rel("a?b*.txt"), Some(PathBuf::from("a_b_.txt")));
        assert_eq!(safe_rel("trail. "), Some(PathBuf::from("trail")));
        assert_eq!(safe_rel("./"), None);
    }

    #[test]
    fn noms_de_sortie() {
        assert_eq!(output_name(Path::new("x/Photos.tar.gz")), "Photos");
        assert_eq!(output_name(Path::new("Photos.zip")), "Photos");
        assert_eq!(output_name(Path::new("notes.txt.gz")), "notes.txt");
        assert_eq!(output_name(Path::new(".zip")), ".zip (extrait)");
        assert_eq!(kind(Path::new("a.tar.gz")), Some(Kind::Tar(Codec::Gz)));
        assert_eq!(kind(Path::new("a.csv.gz")), Some(Kind::Single(Codec::Gz)));
        assert_eq!(kind(Path::new("a.CB7")), Some(Kind::SevenZ));
    }

    #[test]
    fn date_dos() {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let d = dos_time(t).unwrap();
        assert_eq!((d.year(), d.month(), d.day()), (2023, 11, 14));
    }
}
