//! Formats connus et ce que les moteurs savent réellement en faire.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Jpeg,
    Png,
    Webp,
    Avif,
    Tiff,
    Bmp,
    Gif,
    Ico,
    Svg,
    Pdf,
    Txt,
    // Images lues seulement (décodeurs Rust purs).
    Tga,
    Pnm,
    Qoi,
    Hdr,
    Exr,
    Jxl,
    Dds,
    /// Tableau texte (CSV, TSV).
    Csv,
    /// Document bureautique ou livre (DOCX, ODT, RTF, EPUB, PPTX, HTML, XPS…) :
    /// texte extrait.
    Document,
    /// Markdown (MD, MARKDOWN…) : mis en page vers PDF, DOCX, HTML.
    Markdown,
    /// Classeur Excel récent (XLSX, XLSM…).
    Xlsx,
    /// Autre classeur (XLS, XLSB, ODS…).
    Sheet,
    /// Archive extractible (ZIP, 7z, TAR, GZ, XZ…).
    Archive,
    /// WAV : déjà le format de sortie du son.
    Wav,
    /// Son décodable (MP3, WAV, FLAC, AAC/M4A, OGG Vorbis, AIFF, CAF).
    Audio,
    /// Vidéo MP4/MOV : seule sa piste son est exploitable.
    Video,
    /// Dossier.
    Folder,
    /// Tout autre fichier : seule la mise en ZIP est possible.
    Other,
}

/// Extensions de texte brut (code, configuration, sous-titres, notes…).
/// Exclues volontairement : `ts` (vidéo MPEG-TS), `v`, `sub`, `map`, `plist`
/// (souvent binaires).
const TEXT: &[&str] = &[
    "txt",
    "text",
    "rst",
    "adoc",
    "asciidoc",
    "tex",
    "latex",
    "bib",
    "log",
    "nfo",
    "readme",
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
    "srt",
    "vtt",
    "ass",
    "ssa",
    "m3u",
    "m3u8",
    "pls",
    "xspf",
    "eml",
    "vcf",
    "vcard",
    "ics",
    "ifb",
    "py",
    "pyw",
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
    "sv",
    "css",
    "scss",
    "sass",
    "less",
    "vue",
    "svelte",
    "astro",
    "jsp",
    "asp",
    "aspx",
    "cshtml",
    "env",
    "properties",
    "service",
    "timer",
    "sln",
    "csproj",
    "vcxproj",
    "fsproj",
    "gradle",
    "lockfile",
    "patch",
    "diff",
    "sql",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "psd1",
    "sh",
    "bash",
    "zsh",
    "fish",
    "reg",
    "inf",
    "desktop",
    "gcode",
    "scad",
    "geojson",
    "kml",
    "gpx",
    "fasta",
    "fa",
    "fastq",
    "fq",
    "sam",
    "pem",
    "csr",
    "asc",
    "ovpn",
    "tscn",
    "tres",
    "godot",
];

impl Format {
    /// Déduit le format de l'extension (insensible à la casse). Le contenu est
    /// vérifié ensuite par le moteur : l'extension sert seulement au menu.
    /// `None` : pas un format d'image, de document ni de son connu (seule la
    /// mise en ZIP reste possible, voir [`Format::of`]).
    pub fn from_path(p: &Path) -> Option<Self> {
        let ext = p.extension()?.to_str()?.to_ascii_lowercase();
        Self::from_ext(&ext)
    }

    pub fn from_ext(ext: &str) -> Option<Self> {
        Some(match ext {
            "jpg" | "jpeg" | "jpe" | "jfif" => Format::Jpeg,
            "png" | "apng" => Format::Png,
            "webp" => Format::Webp,
            "avif" => Format::Avif,
            "tif" | "tiff" => Format::Tiff,
            "bmp" | "dib" => Format::Bmp,
            "gif" => Format::Gif,
            "ico" | "cur" => Format::Ico,
            "svg" => Format::Svg,
            "pdf" => Format::Pdf,
            "tga" => Format::Tga,
            "ppm" | "pgm" | "pbm" | "pnm" | "pam" => Format::Pnm,
            "qoi" => Format::Qoi,
            "hdr" => Format::Hdr,
            "exr" => Format::Exr,
            "jxl" => Format::Jxl,
            "dds" => Format::Dds,
            "csv" | "tsv" => Format::Csv,
            "docx" | "docm" | "dotx" | "dotm" | "odt" | "ott" | "rtf" | "epub" | "pptx"
            | "pptm" | "ppsx" | "ppsm" | "potx" | "potm" | "odp" | "otp" | "fb2" | "html"
            | "htm" | "xhtml" | "xps" | "oxps" => Format::Document,
            "xlsx" | "xlsm" | "xltx" | "xltm" => Format::Xlsx,
            "xls" | "xlt" | "xlsb" | "ods" | "ots" => Format::Sheet,
            "zip" | "cbz" | "jar" | "war" | "ear" | "apk" | "aab" | "ipa" | "tar" | "tgz"
            | "gz" | "xz" | "txz" | "lzma" | "bz2" | "tbz2" | "tbz" | "7z" | "cb7" => {
                Format::Archive
            }
            "wav" | "wave" => Format::Wav,
            "mp3" | "flac" | "m4a" | "aac" | "alac" | "ogg" | "oga" | "aif" | "aiff" | "aifc"
            | "caf" => Format::Audio,
            "mp4" | "m4v" | "mov" | "qt" => Format::Video,
            "md" | "markdown" | "mdown" | "mkd" | "mkdn" | "mdwn" | "mdtxt" | "mdtext" | "rmd" => {
                Format::Markdown
            }
            e if TEXT.contains(&e) => Format::Txt,
            _ => return None,
        })
    }

    /// Format d'un élément réel du disque : dossier, format connu ou `Other`.
    pub fn of(p: &Path) -> Self {
        if p.is_dir() {
            return Format::Folder;
        }
        Self::from_path(p).unwrap_or(Format::Other)
    }

    pub fn ext(self) -> &'static str {
        match self {
            Format::Jpeg => "jpg",
            Format::Png => "png",
            Format::Webp => "webp",
            Format::Avif => "avif",
            Format::Tiff => "tiff",
            Format::Bmp => "bmp",
            Format::Gif => "gif",
            Format::Ico => "ico",
            Format::Svg => "svg",
            Format::Pdf => "pdf",
            Format::Txt => "txt",
            Format::Tga => "tga",
            Format::Pnm => "pnm",
            Format::Qoi => "qoi",
            Format::Hdr => "hdr",
            Format::Exr => "exr",
            Format::Jxl => "jxl",
            Format::Dds => "dds",
            Format::Csv => "csv",
            Format::Document => "txt",
            Format::Markdown => "md",
            Format::Xlsx => "xlsx",
            Format::Sheet => "xlsx",
            Format::Archive => "zip",
            Format::Audio | Format::Wav => "wav",
            Format::Video => "wav",
            Format::Folder | Format::Other => "zip",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Jpeg => "JPG",
            Format::Png => "PNG",
            Format::Webp => "WEBP",
            Format::Avif => "AVIF",
            Format::Tiff => "TIFF",
            Format::Bmp => "BMP",
            Format::Gif => "GIF",
            Format::Ico => "ICO",
            Format::Svg => "SVG",
            Format::Pdf => "PDF",
            Format::Txt => "TXT",
            Format::Tga => "TGA",
            Format::Pnm => "PNM",
            Format::Qoi => "QOI",
            Format::Hdr => "HDR",
            Format::Exr => "EXR",
            Format::Jxl => "JXL",
            Format::Dds => "DDS",
            Format::Csv => "CSV",
            Format::Document => "Document",
            Format::Markdown => "Markdown",
            Format::Xlsx => "XLSX",
            Format::Sheet => "Classeur",
            Format::Archive => "Archive",
            Format::Audio => "Audio",
            Format::Wav => "WAV",
            Format::Video => "Vidéo",
            Format::Folder => "Dossier",
            Format::Other => "Fichier",
        }
    }

    /// Images matricielles que le moteur sait **décoder** (Rust pur).
    /// AVIF et HEIC ne sont pas décodables sans bibliothèque C : ils ne sont donc
    /// jamais proposés comme source.
    pub fn is_raster_source(self) -> bool {
        matches!(
            self,
            Format::Jpeg
                | Format::Png
                | Format::Webp
                | Format::Tiff
                | Format::Bmp
                | Format::Gif
                | Format::Ico
                | Format::Tga
                | Format::Pnm
                | Format::Qoi
                | Format::Hdr
                | Format::Exr
                | Format::Jxl
                | Format::Dds
        )
    }

    /// Formats d'image que le moteur sait **encoder**.
    pub fn is_raster_target(self) -> bool {
        matches!(
            self,
            Format::Jpeg
                | Format::Png
                | Format::Webp
                | Format::Avif
                | Format::Tiff
                | Format::Bmp
                | Format::Gif
                | Format::Ico
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        assert_eq!(Format::from_path(Path::new("a/B.JPEG")), Some(Format::Jpeg));
        assert_eq!(Format::from_path(Path::new("x.Pdf")), Some(Format::Pdf));
        assert_eq!(Format::from_path(Path::new("x.heic")), None);
        assert_eq!(Format::from_path(Path::new("sans")), None);
        assert_eq!(Format::from_path(Path::new("main.RS")), Some(Format::Txt));
        assert_eq!(Format::from_path(Path::new("clip.ts")), None);
        assert_eq!(
            Format::from_path(Path::new("a.docx")),
            Some(Format::Document)
        );
        assert_eq!(
            Format::from_path(Path::new("LISEZMOI.md")),
            Some(Format::Markdown)
        );
        assert_eq!(
            Format::from_path(Path::new("notes.markdown")),
            Some(Format::Markdown)
        );
        assert_eq!(
            Format::from_path(Path::new("a.tar.gz")),
            Some(Format::Archive)
        );
        assert_eq!(Format::of(Path::new("inexistant.heic")), Format::Other);
        assert_eq!(Format::of(&std::env::temp_dir()), Format::Folder);
        assert!(!Format::Avif.is_raster_source());
        assert!(Format::Avif.is_raster_target());
        assert!(Format::Jxl.is_raster_source() && !Format::Jxl.is_raster_target());
    }
}
