//! Registre des actions : la source de vérité du menu radial.
//!
//! Une action n'est proposée que si le moteur correspondant sait la réaliser
//! pour **chacun** des fichiers sélectionnés.

use crate::format::Format;
use std::path::PathBuf;

/// Page du menu radial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Convert,
    Edit,
}

/// Opération exécutable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Image, SVG ou PDF (chaque page) vers une image du format donné.
    ToImage(Format),
    /// Une ou plusieurs images vers **un** PDF (une page par image).
    ImagesToPdf,
    /// Texte brut d'un PDF (extraction simple, sans mise en page).
    PdfToText,
    /// Fichier texte (ou CSV) vers PDF (Courier, A4).
    TextToPdf,
    /// Texte d'un document bureautique ou d'un livre (DOCX, ODT, RTF, EPUB…).
    DocToText,
    /// Texte d'un document mis en page dans un PDF simple.
    DocToPdf,
    /// Markdown vers une page HTML autonome.
    MdToHtml,
    /// Markdown vers un document Word (titres, listes, liens, tableaux).
    MdToDocx,
    /// Document, texte, code, PDF ou classeur vers Markdown.
    ToMarkdown,
    /// Chaque feuille d'un classeur en CSV.
    SheetToCsv,
    /// CSV ou ancien classeur vers XLSX (valeurs).
    ToXlsx,
    /// Son (ou piste son d'une vidéo MP4/MOV) vers WAV.
    ToWav,
    /// Extrait une archive dans un nouveau dossier.
    Extract,
    /// Met la sélection (fichiers et dossiers) dans **un** ZIP.
    Zip,
    /// Réencodage plus compact (JPEG qualité 80, PNG compression maximale) ;
    /// le résultat n'est gardé que s'il est plus petit.
    Compress,
    /// Ouvre un éditeur natif (un seul fichier image à la fois).
    Editor(Editor),
    /// Quart de tour dans le sens horaire (réencodage dans le même format).
    Rotate,
    /// Retire EXIF (GPS, appareil, dates), XMP, IPTC et commentaires sans
    /// réencoder l'image (JPEG, PNG, WebP).
    StripMetadata,
}

/// Éditeurs interactifs : l'action ouvre une fenêtre au lieu d'une tâche.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editor {
    Crop,
    Background,
    Annotate,
    Resize,
    Redact,
}

impl Op {
    /// L'action ne s'applique qu'à une sélection d'un seul fichier.
    pub fn single_file(self) -> bool {
        matches!(self, Op::Editor(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    /// Identifiant stable (journal, paramètres, favoris).
    pub id: &'static str,
    /// Intitulé court affiché dans le menu.
    pub label: &'static str,
    pub category: Category,
    pub op: Op,
}

const fn conv(id: &'static str, label: &'static str, op: Op) -> Action {
    Action {
        id,
        label,
        category: Category::Convert,
        op,
    }
}

const fn edit(id: &'static str, label: &'static str, op: Op) -> Action {
    Action {
        id,
        label,
        category: Category::Edit,
        op,
    }
}

/// Toutes les actions, dans l'ordre de priorité d'affichage.
pub const ALL: &[Action] = &[
    conv("to.jpg", "JPG", Op::ToImage(Format::Jpeg)),
    conv("to.png", "PNG", Op::ToImage(Format::Png)),
    conv("to.pdf", "PDF", Op::ImagesToPdf),
    conv("to.webp", "WEBP", Op::ToImage(Format::Webp)),
    conv("to.avif", "AVIF", Op::ToImage(Format::Avif)),
    conv("to.ico", "ICO", Op::ToImage(Format::Ico)),
    conv("to.txt", "Texte", Op::PdfToText),
    conv("text.pdf", "PDF", Op::TextToPdf),
    conv("doc.pdf", "PDF", Op::DocToPdf),
    conv("doc.txt", "Texte", Op::DocToText),
    conv("sheet.csv", "CSV", Op::SheetToCsv),
    conv("to.xlsx", "XLSX", Op::ToXlsx),
    conv("md.html", "HTML", Op::MdToHtml),
    conv("md.docx", "DOCX", Op::MdToDocx),
    conv("to.md", "Markdown", Op::ToMarkdown),
    conv("audio.wav", "WAV", Op::ToWav),
    conv("to.tiff", "TIFF", Op::ToImage(Format::Tiff)),
    conv("to.gif", "GIF", Op::ToImage(Format::Gif)),
    conv("to.bmp", "BMP", Op::ToImage(Format::Bmp)),
    conv("to.zip", "ZIP", Op::Zip),
    edit("edit.crop", "Recadrer", Op::Editor(Editor::Crop)),
    edit(
        "edit.background",
        "Arrière-plan",
        Op::Editor(Editor::Background),
    ),
    edit("edit.annotate", "Annoter", Op::Editor(Editor::Annotate)),
    edit("edit.resize", "Redimensionner", Op::Editor(Editor::Resize)),
    edit("edit.redact", "Anonymiser", Op::Editor(Editor::Redact)),
    edit("edit.compress", "Compresser", Op::Compress),
    edit("edit.rotate", "Pivoter", Op::Rotate),
    edit("edit.strip", "Sans métadonnées", Op::StripMetadata),
    edit("archive.extract", "Extraire", Op::Extract),
];

/// Nombre maximal de segments par page de menu.
pub const MAX_PER_PAGE: usize = 8;

/// L'opération accepte-t-elle ce format source ?
fn accepts(op: Op, src: Format) -> bool {
    match op {
        Op::ToImage(dst) => match src {
            s if s.is_raster_source() => dst.is_raster_target(),
            Format::Svg => dst.is_raster_target(),
            // PDF → images : seulement JPG et PNG (formats utiles pour des pages).
            Format::Pdf => matches!(dst, Format::Jpeg | Format::Png),
            _ => false,
        },
        Op::ImagesToPdf => src.is_raster_source(),
        Op::PdfToText => src == Format::Pdf,
        Op::TextToPdf => matches!(src, Format::Txt | Format::Csv),
        Op::DocToText | Op::DocToPdf => matches!(src, Format::Document | Format::Markdown),
        Op::MdToHtml | Op::MdToDocx => src == Format::Markdown,
        Op::ToMarkdown => matches!(
            src,
            Format::Document
                | Format::Txt
                | Format::Csv
                | Format::Xlsx
                | Format::Sheet
                | Format::Pdf
        ),
        Op::SheetToCsv => matches!(src, Format::Xlsx | Format::Sheet),
        Op::ToXlsx => matches!(src, Format::Csv | Format::Sheet),
        Op::ToWav => matches!(src, Format::Audio | Format::Video),
        Op::Extract => src == Format::Archive,
        // Tout fichier ou dossier peut être mis dans un ZIP.
        Op::Zip => true,
        Op::Compress => matches!(src, Format::Jpeg | Format::Png),
        Op::Editor(_) => src.is_raster_source(),
        // Pivoter réenregistre dans le format d'origine : il doit être encodable.
        Op::Rotate => src.is_raster_source() && src.is_raster_target(),
        Op::StripMetadata => matches!(src, Format::Jpeg | Format::Png | Format::Webp),
    }
}

/// Préférences d'affichage de l'utilisateur.
#[derive(Clone, Copy, Debug, Default)]
pub struct Prefs<'a> {
    /// Actions jamais proposées.
    pub hidden: &'a [&'a str],
    /// Actions placées en tête de leur page, dans cet ordre.
    pub favorites: &'a [&'a str],
}

/// Actions disponibles pour une sélection, limitées à [`MAX_PER_PAGE`] par page.
pub fn actions_for(paths: &[PathBuf]) -> Vec<Action> {
    actions_with(paths, Prefs::default())
}

/// Extensions pour lesquelles le clic droit de l'Explorateur propose Orbelo :
/// tout le répertoire d'extensions du projet, plus quelques variantes.
/// Pour celles qu'aucun moteur ne convertit, seule la mise en ZIP est offerte.
pub const INPUT_EXTENSIONS: &[&str] = &[
    "jpg",
    "jpeg",
    "jpe",
    "jfif",
    "png",
    "apng",
    "gif",
    "webp",
    "avif",
    "bmp",
    "dib",
    "tiff",
    "tif",
    "heic",
    "heif",
    "hif",
    "ico",
    "cur",
    "icns",
    "jp2",
    "j2k",
    "jpf",
    "jpx",
    "jxl",
    "tga",
    "pcx",
    "ppm",
    "pgm",
    "pbm",
    "pnm",
    "pam",
    "qoi",
    "xbm",
    "xpm",
    "raw",
    "dng",
    "cr2",
    "cr3",
    "crw",
    "nef",
    "nrw",
    "arw",
    "srf",
    "sr2",
    "raf",
    "orf",
    "rw2",
    "pef",
    "srw",
    "rwl",
    "3fr",
    "fff",
    "iiq",
    "x3f",
    "hdr",
    "exr",
    "pfm",
    "dds",
    "svg",
    "svgz",
    "eps",
    "ps",
    "ai",
    "cdr",
    "afdesign",
    "psd",
    "psb",
    "xcf",
    "kra",
    "ora",
    "afphoto",
    "clip",
    "sai",
    "sai2",
    "fig",
    "sketch",
    "xd",
    "ase",
    "aseprite",
    "abr",
    "pat",
    "indd",
    "idml",
    "afpub",
    "sla",
    "mp4",
    "m4v",
    "mov",
    "qt",
    "mkv",
    "avi",
    "wmv",
    "asf",
    "webm",
    "flv",
    "f4v",
    "mpeg",
    "mpg",
    "m2v",
    "mpv",
    "ts",
    "mts",
    "m2ts",
    "vob",
    "3gp",
    "3g2",
    "ogv",
    "rm",
    "rmvb",
    "divx",
    "xvid",
    "mxf",
    "braw",
    "r3d",
    "h264",
    "h265",
    "hevc",
    "av1",
    "mp3",
    "wav",
    "wave",
    "flac",
    "m4a",
    "aac",
    "alac",
    "ogg",
    "oga",
    "opus",
    "wma",
    "aif",
    "aiff",
    "aifc",
    "amr",
    "ac3",
    "eac3",
    "dts",
    "mka",
    "ape",
    "wv",
    "tta",
    "au",
    "snd",
    "caf",
    "pcm",
    "mid",
    "midi",
    "kar",
    "flp",
    "als",
    "logicx",
    "band",
    "rpp",
    "aup",
    "aup3",
    "sesx",
    "cpr",
    "prproj",
    "aep",
    "drp",
    "fcpxml",
    "srt",
    "vtt",
    "ass",
    "ssa",
    "sub",
    "idx",
    "sup",
    "m3u",
    "m3u8",
    "pls",
    "xspf",
    "pdf",
    "xps",
    "oxps",
    "doc",
    "docx",
    "docm",
    "dot",
    "dotx",
    "dotm",
    "odt",
    "ott",
    "rtf",
    "txt",
    "text",
    "md",
    "markdown",
    "mdown",
    "mkd",
    "mkdn",
    "mdwn",
    "mdtxt",
    "mdtext",
    "rst",
    "adoc",
    "asciidoc",
    "tex",
    "latex",
    "bib",
    "wpd",
    "wps",
    "pages",
    "log",
    "nfo",
    "readme",
    "xls",
    "xlsx",
    "xlsm",
    "xlsb",
    "xlt",
    "xltx",
    "xltm",
    "ods",
    "ots",
    "numbers",
    "csv",
    "tsv",
    "dif",
    "slk",
    "ppt",
    "pptx",
    "pptm",
    "pps",
    "ppsx",
    "ppsm",
    "pot",
    "potx",
    "potm",
    "odp",
    "otp",
    "key",
    "vsd",
    "vsdx",
    "vss",
    "vssx",
    "vst",
    "vstx",
    "mpp",
    "mpt",
    "epub",
    "mobi",
    "azw",
    "azw3",
    "kfx",
    "fb2",
    "cbz",
    "cbr",
    "cb7",
    "djvu",
    "djv",
    "eml",
    "emlx",
    "msg",
    "mbox",
    "pst",
    "ost",
    "vcf",
    "vcard",
    "ics",
    "ifb",
    "json",
    "jsonl",
    "ndjson",
    "xml",
    "xsd",
    "xsl",
    "xslt",
    "yaml",
    "yml",
    "toml",
    "ini",
    "cfg",
    "conf",
    "parquet",
    "avro",
    "orc",
    "arrow",
    "feather",
    "zip",
    "zipx",
    "rar",
    "7z",
    "tar",
    "gz",
    "tgz",
    "bz2",
    "tbz2",
    "tbz",
    "xz",
    "txz",
    "zst",
    "tzst",
    "lz",
    "lzma",
    "lzo",
    "z",
    "cab",
    "arj",
    "lzh",
    "lha",
    "ace",
    "sit",
    "sitx",
    "cpio",
    "ar",
    "deb",
    "rpm",
    "apk",
    "jar",
    "war",
    "ear",
    "aab",
    "ipa",
    "001",
    "r00",
    "r01",
    "iso",
    "img",
    "bin",
    "cue",
    "nrg",
    "mdf",
    "mds",
    "dmg",
    "sparseimage",
    "sparsebundle",
    "vhd",
    "vhdx",
    "vmdk",
    "vdi",
    "qcow",
    "qcow2",
    "ova",
    "ovf",
    "vmx",
    "vbox",
    "wim",
    "esd",
    "swm",
    "exe",
    "msi",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "com",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "psd1",
    "sh",
    "bash",
    "zsh",
    "fish",
    "app",
    "pkg",
    "appimage",
    "flatpak",
    "snap",
    "elf",
    "so",
    "dylib",
    "dll",
    "ocx",
    "sys",
    "drv",
    "inf",
    "cat",
    "kext",
    "reg",
    "lnk",
    "url",
    "desktop",
    "bak",
    "old",
    "tmp",
    "temp",
    "dmp",
    "core",
    "lock",
    "pid",
    "dat",
    "cache",
    "py",
    "pyw",
    "pyc",
    "pyi",
    "ipynb",
    "js",
    "mjs",
    "cjs",
    "jsx",
    "tsx",
    "rs",
    "go",
    "zig",
    "nim",
    "c",
    "h",
    "cpp",
    "cxx",
    "cc",
    "hpp",
    "hxx",
    "cs",
    "fs",
    "fsx",
    "vb",
    "java",
    "class",
    "kt",
    "kts",
    "scala",
    "groovy",
    "swift",
    "m",
    "mm",
    "php",
    "phtml",
    "rb",
    "erb",
    "pl",
    "pm",
    "lua",
    "r",
    "rmd",
    "jl",
    "dart",
    "ex",
    "exs",
    "erl",
    "hrl",
    "hs",
    "lhs",
    "clj",
    "cljs",
    "asm",
    "s",
    "nasm",
    "vhdl",
    "v",
    "sv",
    "html",
    "htm",
    "xhtml",
    "css",
    "scss",
    "sass",
    "less",
    "vue",
    "svelte",
    "astro",
    "wasm",
    "jsp",
    "asp",
    "aspx",
    "cshtml",
    "env",
    "properties",
    "plist",
    "service",
    "timer",
    "sln",
    "csproj",
    "vcxproj",
    "fsproj",
    "gradle",
    "lockfile",
    "map",
    "patch",
    "diff",
    "sql",
    "db",
    "sqlite",
    "sqlite3",
    "db3",
    "mdb",
    "accdb",
    "dbf",
    "fdb",
    "bson",
    "dump",
    "rdb",
    "pcap",
    "pcapng",
    "cap",
    "pem",
    "crt",
    "cer",
    "der",
    "csr",
    "pfx",
    "p12",
    "p7b",
    "p7c",
    "pub",
    "asc",
    "gpg",
    "pgp",
    "sig",
    "ovpn",
    "rdp",
    "ppk",
    "obj",
    "stl",
    "fbx",
    "dae",
    "3ds",
    "ply",
    "gltf",
    "glb",
    "usd",
    "usda",
    "usdc",
    "usdz",
    "blend",
    "max",
    "ma",
    "mb",
    "c4d",
    "lwo",
    "lws",
    "dwg",
    "dxf",
    "dwt",
    "step",
    "stp",
    "iges",
    "igs",
    "sldprt",
    "sldasm",
    "slddrw",
    "f3d",
    "fcstd",
    "3mf",
    "amf",
    "gcode",
    "scad",
    "ifc",
    "rvt",
    "rfa",
    "skp",
    "ttf",
    "otf",
    "woff",
    "woff2",
    "eot",
    "ttc",
    "shp",
    "shx",
    "geojson",
    "kml",
    "kmz",
    "gpx",
    "gpkg",
    "las",
    "laz",
    "fits",
    "fit",
    "dcm",
    "dicom",
    "nii",
    "h5",
    "hdf",
    "hdf5",
    "nc",
    "mat",
    "sav",
    "sps",
    "dta",
    "sas7bdat",
    "fasta",
    "fa",
    "fastq",
    "fq",
    "bam",
    "sam",
    "nes",
    "sfc",
    "smc",
    "gb",
    "gbc",
    "gba",
    "nds",
    "n64",
    "z64",
    "v64",
    "gcm",
    "wbfs",
    "xci",
    "nsp",
    "cia",
    "pak",
    "wad",
    "pck",
    "bsa",
    "ba2",
    "vpk",
    "unity",
    "unitypackage",
    "uasset",
    "umap",
    "godot",
    "tscn",
    "tres",
    "mcworld",
    "mcpack",
    "mcaddon",
    "schem",
    "schematic",
    "rom",
    "srm",
    "state",
];

/// Toutes les actions exécutables pour une sélection, dans l'ordre du
/// registre, sans limite par page (clic droit de l'Explorateur).
pub fn available(paths: &[PathBuf], hidden: &[&str]) -> Vec<Action> {
    let formats: Vec<Format> = paths.iter().map(|p| Format::of(p)).collect();
    if formats.is_empty() {
        return Vec::new();
    }
    ALL.iter()
        .copied()
        .filter(|a| usable(a, &formats) && !hidden.contains(&a.id))
        .collect()
}

/// L'action s'applique-t-elle à ces formats ?
fn usable(a: &Action, formats: &[Format]) -> bool {
    formats.iter().all(|&f| accepts(a.op, f))
        && (!a.op.single_file() || formats.len() == 1)
        // Convertir vers le format que tous les fichiers ont déjà n'a pas de sens.
        && !matches!(a.op, Op::ToImage(dst) if formats.iter().all(|&f| f == dst))
}

/// Comme [`actions_for`], en tenant compte des actions masquées et favorites.
/// Le tri a lieu avant la limite par page : une favorite n'est jamais évincée
/// par une action ordinaire.
pub fn actions_with(paths: &[PathBuf], prefs: Prefs) -> Vec<Action> {
    let formats: Vec<Format> = paths.iter().map(|p| Format::of(p)).collect();
    if formats.is_empty() {
        return Vec::new();
    }
    let mut candidates: Vec<Action> = ALL
        .iter()
        .copied()
        .filter(|a| usable(a, &formats) && !prefs.hidden.contains(&a.id))
        .collect();
    // Tri stable : les favorites d'abord (dans leur ordre), puis l'ordre du registre.
    candidates.sort_by_key(|a| {
        prefs
            .favorites
            .iter()
            .position(|f| *f == a.id)
            .unwrap_or(usize::MAX)
    });
    let mut out = Vec::new();
    let (mut convert, mut edit) = (0, 0);
    for a in candidates {
        let n = match a.category {
            Category::Convert => &mut convert,
            Category::Edit => &mut edit,
        };
        if *n < MAX_PER_PAGE {
            *n += 1;
            out.push(a);
        }
    }
    out
}

/// Tableau Markdown de toutes les extensions du clic droit et de ce
/// qu'Orbelo en fait (docs/EXTENSIONS.md, vérifié par un test).
pub fn extensions_markdown() -> String {
    fn family(f: Format) -> &'static str {
        match f {
            Format::Svg => "Image vectorielle",
            f if f.is_raster_source() => "Image",
            Format::Pdf => "PDF",
            Format::Txt => "Texte et code",
            Format::Csv => "Tableau texte",
            Format::Document => "Document",
            Format::Markdown => "Markdown",
            Format::Xlsx | Format::Sheet => "Classeur",
            Format::Archive => "Archive",
            Format::Audio => "Son",
            Format::Video => "Vidéo",
            _ => "",
        }
    }
    let labels = |acts: &[Action], cat: Category| -> String {
        let v: Vec<String> = acts
            .iter()
            .filter(|a| a.category == cat && a.op != Op::Zip)
            .map(|a| {
                let star = if a.op.single_file() { "\\*" } else { "" };
                format!("{}{star}", a.label)
            })
            .collect();
        if v.is_empty() {
            "—".into()
        } else {
            v.join(", ")
        }
    };
    // Regroupe les extensions qui ont exactement les mêmes actions.
    struct Group {
        family: &'static str,
        ids: Vec<&'static str>,
        convert: String,
        edit: String,
        exts: Vec<&'static str>,
    }
    let mut groups: Vec<Group> = Vec::new();
    let mut zip_only = Vec::new();
    for ext in INPUT_EXTENSIONS {
        let f = Format::from_ext(ext).unwrap_or(Format::Other);
        let acts = available(&[PathBuf::from(format!("x.{ext}"))], &[]);
        let ids: Vec<&'static str> = acts.iter().map(|a| a.id).collect();
        if ids == ["to.zip"] {
            zip_only.push(*ext);
            continue;
        }
        let fam = family(f);
        match groups.iter_mut().find(|g| g.family == fam && g.ids == ids) {
            Some(g) => g.exts.push(ext),
            None => groups.push(Group {
                family: fam,
                convert: labels(&acts, Category::Convert),
                edit: labels(&acts, Category::Edit),
                ids,
                exts: vec![*ext],
            }),
        }
    }
    let converted: usize = groups.iter().map(|g| g.exts.len()).sum();
    let mut out = String::new();
    out.push_str("# Extensions prises en compte\n\n");
    out.push_str("<!-- Fichier généré par `cargo run -p engines --example extensions` ; un test vérifie qu'il reste à jour. -->\n\n");
    out.push_str(&format!(
        "Le sous-menu « Orbelo » du clic droit est inscrit pour **{} extensions** \
         (le répertoire d'extensions du projet), et pour les dossiers.\n\n\
         - **{converted}** extensions ont de vraies conversions ou modifications ;\n\
         - **{}** extensions n'ont que *Compresser en ZIP* : aucun décodeur hors ligne \
         en Rust pur ne sait les lire (voir la fin de ce document).\n\n\
         Tout fichier ou dossier, quel que soit son type, peut être mis dans un ZIP \
         (un seul ZIP pour toute la sélection). Le type est déduit de l'extension pour \
         composer le menu, puis le **contenu** est vérifié au moment de la conversion.\n\n",
        INPUT_EXTENSIONS.len(),
        zip_only.len()
    ));
    out.push_str("## Conversions et modifications\n\n");
    out.push_str("| Famille | Extensions | Convertir en | Modifier |\n|---|---|---|---|\n");
    for g in &groups {
        let e: Vec<String> = g.exts.iter().map(|e| format!("`.{e}`")).collect();
        out.push_str(&format!(
            "| {} | {} | {}, ZIP | {} |\n",
            g.family,
            e.join(" "),
            g.convert,
            g.edit
        ));
    }
    out.push_str(
        "\n\\* une seule image à la fois : ouvre une fenêtre d'édition.\n\n\
         « Texte » extrait le texte seul (sans mise en page ni images). Les classeurs \
         convertis gardent les valeurs des cellules (une formule devient son résultat). \
         « WAV » produit un son PCM 16 bits ; pour une vidéo, c'est sa piste son. \
         « Extraire » crée un nouveau dossier à côté de l'archive.\n\n",
    );
    out.push_str("## ZIP seulement\n\n");
    let e: Vec<String> = zip_only.iter().map(|e| format!("`.{e}`")).collect();
    out.push_str(&e.join(" "));
    out.push_str(
        "\n\nCes formats demanderaient un décodeur absent en Rust pur (HEIC/HEIF, AVIF, \
         JPEG 2000, RAW des appareils photo, PSD, Opus, WMA, RAR…), un format \
         propriétaire fermé (DOC, PPT, Pages, Keynote…), ou ne sont pas des documents \
         à convertir (programmes, bases de données, images disque, modèles 3D, \
         polices…). Orbelo ne télécharge jamais rien : il ne les propose donc pas.\n",
    );
    out
}

/// Retrouve une action par identifiant.
pub fn by_id(id: &str) -> Option<Action> {
    ALL.iter().copied().find(|a| a.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(paths: &[&str]) -> Vec<&'static str> {
        let v: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        actions_for(&v).iter().map(|a| a.id).collect()
    }

    #[test]
    fn clic_droit_sans_limite() {
        let one = |e: &str| available(&[PathBuf::from(format!("a.{e}"))], &[]);
        // Photo : 8 conversions (pas JPG), le ZIP et 8 modifications, sans limite par page.
        assert_eq!(one("jpg").len(), 17);
        assert!(available(&[PathBuf::from("a.png")], &["to.jpg"])
            .iter()
            .all(|a| a.id != "to.jpg"));
        for e in INPUT_EXTENSIONS {
            assert!(!one(e).is_empty(), "{e}");
        }
        assert_eq!(one("docx").len(), 4, "PDF, texte, Markdown et ZIP");
        assert_eq!(
            one("md").iter().map(|a| a.id).collect::<Vec<_>>(),
            vec!["doc.pdf", "doc.txt", "md.html", "md.docx", "to.zip"]
        );
        assert!(one("py").iter().any(|a| a.id == "to.md"));
        assert!(one("xlsx").iter().any(|a| a.id == "to.md"));
    }

    #[test]
    fn jpg_ne_propose_pas_jpg() {
        let a = ids(&["photo.jpg"]);
        assert!(!a.contains(&"to.jpg"));
        assert!(a.contains(&"to.png") && a.contains(&"to.pdf") && a.contains(&"edit.compress"));
    }

    #[test]
    fn pdf() {
        assert_eq!(
            ids(&["doc.pdf"]),
            vec!["to.jpg", "to.png", "to.txt", "to.md", "to.zip"]
        );
    }

    #[test]
    fn svg_vers_raster_seulement() {
        let a = ids(&["logo.svg"]);
        assert!(a.contains(&"to.png") && !a.contains(&"to.pdf") && !a.contains(&"edit.compress"));
    }

    #[test]
    fn rien_pour_l_inconnu_ou_le_non_decodable() {
        // Sans moteur capable de le lire, seul le ZIP reste proposé.
        assert_eq!(ids(&["a.heic"]), vec!["to.zip"]);
        assert_eq!(
            ids(&["a.avif"]),
            vec!["to.zip"],
            "AVIF n'est pas décodable : jamais proposé comme source"
        );
        assert_eq!(ids(&["a.jpg", "b.zip"]), vec!["to.zip"]);
        assert!(ids(&[]).is_empty());
    }

    #[test]
    fn editeurs_pour_une_seule_image() {
        let one = ids(&["photo.jpg"]);
        assert!(
            one.contains(&"edit.crop")
                && one.contains(&"edit.background")
                && one.contains(&"edit.strip")
        );
        let two = ids(&["a.jpg", "b.jpg"]);
        assert!(!two.contains(&"edit.crop") && !two.contains(&"edit.background"));
        assert!(two.contains(&"edit.rotate") && two.contains(&"edit.strip"));
        assert!(!ids(&["a.gif"]).contains(&"edit.strip"));
        // Page Modifier d'une photo : 8 actions, la limite de 8 segments.
        let edits: Vec<_> = one.iter().filter(|i| i.starts_with("edit.")).collect();
        assert_eq!(edits.len(), MAX_PER_PAGE, "{edits:?}");
        assert!(
            one.contains(&"edit.resize")
                && one.contains(&"edit.redact")
                && one.contains(&"edit.annotate")
        );
    }

    #[test]
    fn favorites_en_tete_et_actions_masquees() {
        let photo = vec![PathBuf::from("photo.jpg")];
        let prefs = Prefs {
            hidden: &["to.webp", "edit.crop", "inconnue"],
            favorites: &["edit.strip", "to.bmp", "to.webp", "to.jpg"],
        };
        let a: Vec<&str> = actions_with(&photo, prefs).iter().map(|a| a.id).collect();
        assert!(!a.contains(&"to.webp") && !a.contains(&"edit.crop"));
        assert!(
            !a.contains(&"to.jpg"),
            "une favorite inapplicable reste absente"
        );
        let convert: Vec<_> = a.iter().filter(|i| i.starts_with("to.")).collect();
        let edit: Vec<_> = a.iter().filter(|i| i.starts_with("edit.")).collect();
        assert_eq!(convert[0], &"to.bmp");
        assert_eq!(convert[1], &"to.png", "puis l'ordre du registre");
        assert_eq!(edit[0], &"edit.strip");
        assert_eq!(edit[1], &"edit.background");
        // Une favorite placée en fin de registre passe avant la limite de 8.
        let many = vec![PathBuf::from("a.png"), PathBuf::from("b.bmp")];
        let prefs = Prefs {
            hidden: &[],
            favorites: &["to.bmp"],
        };
        let a: Vec<&str> = actions_with(&many, prefs).iter().map(|a| a.id).collect();
        assert_eq!(a[0], "to.bmp");
        assert!(a.iter().filter(|i| i.starts_with("to.")).count() <= MAX_PER_PAGE);
        assert_eq!(
            actions_with(&photo, Prefs::default())
                .iter()
                .map(|a| a.id)
                .collect::<Vec<_>>(),
            ids(&["photo.jpg"])
        );
    }

    #[test]
    fn selection_mixte_intersection() {
        let a = ids(&["a.jpg", "b.pdf"]);
        assert_eq!(a, vec!["to.jpg", "to.png", "to.zip"]);
        let b = ids(&["a.jpg", "b.png"]);
        assert!(b.contains(&"to.jpg") && b.contains(&"to.png") && b.contains(&"edit.compress"));
    }

    #[test]
    fn jamais_plus_de_huit_par_page() {
        for set in [
            &["a.jpg", "b.png"][..],
            &["a.gif"],
            &["a.svg"],
            &["a.bmp", "b.tiff"],
        ] {
            let v: Vec<PathBuf> = set.iter().map(PathBuf::from).collect();
            let acts = actions_for(&v);
            assert!(
                acts.iter()
                    .filter(|a| a.category == Category::Convert)
                    .count()
                    <= MAX_PER_PAGE
            );
        }
    }
}
