//! Formats ajoutés en 0.3 : documents, tableurs, archives, son, images
//! supplémentaires et mise en ZIP. Chaque test convertit un vrai fichier et
//! relit le résultat.
//!
//! Les fichiers de `tests/fixtures` ont été produits par Pandoc, LibreOffice
//! et FFmpeg (texte « Bonjour Orbelo, été 2026. », tableau à 3 lignes, son
//! sinusoïdal de 0,3 s). `doc.md` est écrit à la main ; `md-pandoc.docx` est
//! sa conversion par Pandoc (DOCX produit par un autre outil qu'Orbelo).

use engines::registry::{available, by_id};
use engines::{run, Ctx, Output, Report};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("orbelo-formats-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Copie un fichier de test dans un dossier de travail (les résultats sont
/// écrits à côté de l'original).
fn copy(d: &Path, name: &str) -> PathBuf {
    let p = d.join(name);
    std::fs::copy(fixture(name), &p).unwrap();
    p
}

fn go(id: &str, inputs: &[PathBuf]) -> Report {
    let cancel = AtomicBool::new(false);
    let ctx = Ctx {
        cancel: &cancel,
        progress: &|_, _| {},
        out: &Output::default(),
    };
    run(by_id(id).unwrap(), inputs, &ctx)
}

fn ok(r: &Report) -> &PathBuf {
    assert!(r.failures.is_empty(), "échecs : {:?}", r.failures);
    assert_eq!(r.outputs.len(), 1, "{r:?}");
    &r.outputs[0]
}

fn ids(path: &str) -> Vec<&'static str> {
    available(&[PathBuf::from(path)], &[])
        .iter()
        .map(|a| a.id)
        .collect()
}

fn text_of_pdf(pdf: &Path) -> String {
    let r = go("to.txt", &[pdf.to_path_buf()]);
    std::fs::read_to_string(ok(&r)).unwrap()
}

#[test]
fn menus_par_famille() {
    assert_eq!(ids("a.docx"), vec!["doc.pdf", "doc.txt", "to.md", "to.zip"]);
    assert_eq!(ids("a.xlsx"), vec!["sheet.csv", "to.md", "to.zip"]);
    assert_eq!(
        ids("a.ods"),
        vec!["sheet.csv", "to.xlsx", "to.md", "to.zip"]
    );
    assert_eq!(ids("a.csv"), vec!["text.pdf", "to.xlsx", "to.md", "to.zip"]);
    assert_eq!(
        ids("a.md"),
        vec!["doc.pdf", "doc.txt", "md.html", "md.docx", "to.zip"]
    );
    assert_eq!(ids("a.mp3"), vec!["audio.wav", "to.zip"]);
    assert_eq!(ids("a.wav"), vec!["to.zip"]);
    assert_eq!(ids("a.mp4"), vec!["audio.wav", "to.zip"]);
    assert_eq!(ids("a.7z"), vec!["to.zip", "archive.extract"]);
    assert_eq!(ids("a.rs"), vec!["text.pdf", "to.md", "to.zip"]);
    // Formats sans moteur : seule la mise en ZIP, jamais une conversion inventée.
    for e in ["heic", "psd", "mkv", "exe", "dwg", "inconnu"] {
        assert_eq!(ids(&format!("a.{e}")), vec!["to.zip"], "{e}");
    }
    // TGA : lu, converti, mais jamais « pivoté » (non réenregistrable en TGA).
    let tga = ids("a.tga");
    assert!(tga.contains(&"to.png") && tga.contains(&"edit.crop") && !tga.contains(&"edit.rotate"));
    // Toutes les extensions du clic droit ont au moins une action.
    for e in engines::registry::INPUT_EXTENSIONS {
        assert!(!ids(&format!("a.{e}")).is_empty(), "{e}");
    }
}

#[test]
fn documents_vers_texte_et_pdf() {
    let d = dir("docs");
    for name in [
        "doc.docx", "doc.odt", "doc.rtf", "doc.epub", "doc.html", "doc.fb2", "doc.pptx", "doc.odp",
    ] {
        let input = copy(&d, name);
        let r = go("doc.txt", std::slice::from_ref(&input));
        let txt = std::fs::read_to_string(ok(&r)).unwrap();
        assert!(txt.starts_with('\u{feff}'), "{name} : BOM UTF-8");
        assert!(txt.contains("Bonjour Orbelo"), "{name} : {txt:?}");
        assert!(
            txt.contains("été 2026"),
            "{name} : accents perdus : {txt:?}"
        );
        assert!(txt.contains("Deuxième paragraphe"), "{name} : {txt:?}");
        assert!(!txt.contains('<'), "{name} : balise restée : {txt:?}");
        let r = go("doc.pdf", std::slice::from_ref(&input));
        let pdf = ok(&r);
        assert!(std::fs::read(pdf).unwrap().starts_with(b"%PDF"));
        // Le PDF produit est relu par le moteur PDF d'Orbelo.
        let back = text_of_pdf(pdf);
        assert!(back.contains("Bonjour Orbelo"), "{name} : {back:?}");
    }
}

#[test]
fn document_corrompu_refuse_proprement() {
    let d = dir("docbad");
    let p = d.join("faux.docx");
    std::fs::write(&p, b"ceci n'est pas un docx").unwrap();
    let r = go("doc.txt", std::slice::from_ref(&p));
    assert!(r.outputs.is_empty() && r.failures.len() == 1, "{r:?}");
}

#[test]
fn classeurs_vers_csv_et_xlsx() {
    let d = dir("sheets");
    for name in ["t.xls", "t.ods"] {
        let input = copy(&d, name);
        let r = go("sheet.csv", std::slice::from_ref(&input));
        let csv = std::fs::read_to_string(ok(&r)).unwrap();
        assert!(csv.contains("Nom,Âge,Ville\r\n"), "{name} : {csv:?}");
        assert!(csv.contains("Alice,30,Paris\r\n"), "{name} : {csv:?}");
        assert!(csv.contains("Bob,25,\"Lyon, France\""), "{name} : {csv:?}");
        let r = go("to.xlsx", std::slice::from_ref(&input));
        let back = engines::sheet::read_workbook(ok(&r)).unwrap();
        assert_eq!(
            back[0].rows[1][1],
            engines::sheet::Cell::Number(30.0),
            "{name}"
        );
    }

    // CSV (point-virgule, décimales à virgule) → XLSX → relu.
    let csv = d.join("ventes.csv");
    std::fs::write(
        &csv,
        "Produit;Prix;Code\nPomme;1,5;007\n\"Poire; bio\";2;010\n",
    )
    .unwrap();
    let r = go("to.xlsx", std::slice::from_ref(&csv));
    let back = engines::sheet::read_workbook(ok(&r)).unwrap();
    use engines::sheet::Cell::*;
    assert_eq!(
        back[0].rows[1],
        vec![Text("Pomme".into()), Number(1.5), Text("007".into())]
    );
    assert_eq!(back[0].rows[2][0], Text("Poire; bio".into()));

    // Classeur XLSX à deux feuilles → un CSV par feuille.
    let sheets = vec![
        engines::sheet::Sheet {
            name: "Janvier".into(),
            rows: vec![vec![Text("a".into()), Number(1.0)], vec![Date(46000.0)]],
        },
        engines::sheet::Sheet {
            name: "Février".into(),
            rows: vec![vec![Bool(true)]],
        },
    ];
    let xlsx = d.join("Budget.xlsx");
    std::fs::write(&xlsx, engines::sheet::to_xlsx(&sheets).unwrap()).unwrap();
    let r = go("sheet.csv", std::slice::from_ref(&xlsx));
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let mut names: Vec<String> = r
        .outputs
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["Budget - Février.csv", "Budget - Janvier.csv"]);
    let jan = std::fs::read_to_string(d.join("Budget - Janvier.csv")).unwrap();
    assert_eq!(jan, "\u{feff}a,1\r\n2025-12-09\r\n");
}

#[test]
fn son_vers_wav() {
    let d = dir("audio");
    for name in [
        "a.mp3", "a.flac", "a.m4a", "alac.m4a", "a.ogg", "a.aiff", "a.caf", "v.mp4",
    ] {
        let input = copy(&d, name);
        let r = go("audio.wav", std::slice::from_ref(&input));
        let wav = std::fs::read(ok(&r)).unwrap();
        assert_eq!(&wav[0..4], b"RIFF", "{name}");
        assert_eq!(&wav[8..12], b"WAVE", "{name}");
        let channels = u16::from_le_bytes([wav[22], wav[23]]);
        let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
        let data = u32::from_le_bytes(wav[40..44].try_into().unwrap());
        assert_eq!(data as usize, wav.len() - 44, "{name} : taille des données");
        assert_eq!((channels, rate), (2, 22_050), "{name}");
        let secs = data as f64 / (rate as f64 * channels as f64 * 2.0);
        assert!((0.25..0.45).contains(&secs), "{name} : durée {secs}");
        // Le son n'est pas muet.
        let peak = wav[44..]
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
            .max()
            .unwrap();
        assert!(peak > 1000, "{name} : silence");
    }
    let bad = d.join("faux.mp3");
    std::fs::write(&bad, vec![0u8; 4096]).unwrap();
    let r = go("audio.wav", std::slice::from_ref(&bad));
    assert!(r.outputs.is_empty() && r.failures.len() == 1, "{r:?}");
}

/// Arborescence de test : deux fichiers, un sous-dossier, des accents.
fn tree(d: &Path) -> PathBuf {
    let root = d.join("Vacances été");
    std::fs::create_dir_all(root.join("photos")).unwrap();
    std::fs::write(root.join("notes.txt"), "Bonjour\n".repeat(500)).unwrap();
    std::fs::write(
        root.join("photos/a.bin"),
        (0..20_000u32).map(|i| (i * 7) as u8).collect::<Vec<_>>(),
    )
    .unwrap();
    std::fs::write(root.join("photos/vide.txt"), b"").unwrap();
    root
}

fn same_tree(a: &Path, b: &Path) {
    for rel in ["notes.txt", "photos/a.bin", "photos/vide.txt"] {
        assert_eq!(
            std::fs::read(a.join(rel)).unwrap(),
            std::fs::read(b.join(rel)).unwrap(),
            "{rel}"
        );
    }
}

#[test]
fn zip_puis_extraction() {
    let d = dir("zip");
    let root = tree(&d);
    let r = go("to.zip", std::slice::from_ref(&root));
    let zip = ok(&r).clone();
    assert_eq!(zip.file_name().unwrap(), "Vacances été.zip");
    std::fs::rename(&zip, d.join("copie.zip")).unwrap();
    let r = go("archive.extract", &[d.join("copie.zip")]);
    let out = ok(&r);
    assert_eq!(out.file_name().unwrap(), "copie");
    same_tree(&root, &out.join("Vacances été"));
    // Une seconde extraction ne remplace rien : « copie (2) ».
    let r = go("archive.extract", &[d.join("copie.zip")]);
    assert_eq!(ok(&r).file_name().unwrap(), "copie (2)");
    // Plusieurs éléments : un seul ZIP, nommé d'après le dossier parent.
    let r = go("to.zip", &[root.join("notes.txt"), root.join("photos")]);
    assert_eq!(ok(&r).file_name().unwrap(), "Vacances été.zip");
    // N'importe quel fichier, même inconnu.
    let other = d.join("IMG_1278.HEIC");
    std::fs::write(&other, b"donnees").unwrap();
    let r = go("to.zip", std::slice::from_ref(&other));
    assert_eq!(ok(&r).file_name().unwrap(), "IMG_1278.zip");
    for e in std::fs::read_dir(&d).unwrap() {
        let n = e.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!n.starts_with(".orbelo-"), "temporaire oublié : {n}");
    }
}

#[test]
fn tar_gz_xz_bz2_et_fichier_unique() {
    let d = dir("tar");
    let root = tree(&d);
    let mut tar_bytes = Vec::new();
    {
        let mut b = tar::Builder::new(&mut tar_bytes);
        b.append_dir_all("Vacances été", &root).unwrap();
        b.finish().unwrap();
    }
    let gz = {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(&tar_bytes).unwrap();
        e.finish().unwrap()
    };
    let bz = {
        let mut e = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
        e.write_all(&tar_bytes).unwrap();
        e.finish().unwrap()
    };
    let xz = {
        let mut e =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::default()).unwrap();
        e.write_all(&tar_bytes).unwrap();
        e.finish().unwrap()
    };
    for (name, bytes) in [
        ("a.tar", &tar_bytes),
        ("b.tar.gz", &gz),
        ("c.tgz", &gz),
        ("d.tar.bz2", &bz),
        ("e.tar.xz", &xz),
    ] {
        let p = d.join(name);
        std::fs::write(&p, bytes).unwrap();
        let r = go("archive.extract", std::slice::from_ref(&p));
        let out = ok(&r);
        same_tree(&root, &out.join("Vacances été"));
    }
    // « notes.txt.gz » → « notes.txt ».
    let p = d.join("journal.txt.gz");
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(b"ligne 1\nligne 2\n").unwrap();
    std::fs::write(&p, e.finish().unwrap()).unwrap();
    let r = go("archive.extract", std::slice::from_ref(&p));
    let out = ok(&r);
    assert_eq!(out.file_name().unwrap(), "journal.txt");
    assert_eq!(std::fs::read(out).unwrap(), b"ligne 1\nligne 2\n");
}

#[test]
fn sept_zip() {
    let d = dir("7z");
    let root = tree(&d);
    let p = d.join("Archive.7z");
    sevenz_rust2::compress_to_path(&root, &p).unwrap();
    let r = go("archive.extract", std::slice::from_ref(&p));
    let out = ok(&r);
    // 7-Zip range le contenu du dossier à la racine de l'archive.
    same_tree(&root, out);
}

#[test]
fn extraction_ne_sort_jamais_du_dossier() {
    let d = dir("evil");
    let inner = d.join("inner");
    std::fs::create_dir_all(&inner).unwrap();
    // ZIP avec des chemins piégés.
    let p = inner.join("piege.zip");
    {
        let f = std::fs::File::create(&p).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default();
        for name in [
            "../evil.txt",
            "ok/../../evil2.txt",
            "/abs.txt",
            "C:/win.txt",
            "bon.txt",
        ] {
            z.start_file(name, o).unwrap();
            z.write_all(b"x").unwrap();
        }
        z.finish().unwrap();
    }
    let r = go("archive.extract", std::slice::from_ref(&p));
    let out = ok(&r);
    assert!(!d.join("evil.txt").exists() && !inner.join("evil.txt").exists());
    assert!(!d.join("evil2.txt").exists() && !inner.join("evil2.txt").exists());
    assert!(out.join("bon.txt").exists() && out.join("abs.txt").exists());
    assert!(out.join("C_").join("win.txt").exists());

    // TAR avec « ../ » écrit directement dans l'en-tête.
    let mut header = tar::Header::new_old();
    {
        let name = b"../evil3.txt";
        header.as_old_mut().name[..name.len()].copy_from_slice(name);
    }
    header.set_size(1);
    header.set_entry_type(tar::EntryType::Regular);
    header.set_cksum();
    let mut bytes = Vec::new();
    {
        let mut b = tar::Builder::new(&mut bytes);
        b.append(&header, &b"y"[..]).unwrap();
        let mut h2 = tar::Header::new_gnu();
        h2.set_path("sain.txt").unwrap();
        h2.set_size(1);
        h2.set_cksum();
        b.append(&h2, &b"z"[..]).unwrap();
        b.finish().unwrap();
    }
    let t = inner.join("piege.tar");
    std::fs::write(&t, bytes).unwrap();
    let r = go("archive.extract", std::slice::from_ref(&t));
    let out = ok(&r);
    assert!(!d.join("evil3.txt").exists() && !inner.join("evil3.txt").exists());
    assert!(out.join("sain.txt").exists());
}

#[test]
fn archive_corrompue_sans_reste() {
    let d = dir("badzip");
    let p = d.join("casse.zip");
    std::fs::write(&p, b"PK\x03\x04 pas vraiment un zip").unwrap();
    let r = go("archive.extract", std::slice::from_ref(&p));
    assert!(r.outputs.is_empty() && r.failures.len() == 1, "{r:?}");
    let left: Vec<_> = std::fs::read_dir(&d).unwrap().collect();
    assert_eq!(left.len(), 1, "aucun dossier temporaire laissé");
}

#[test]
fn images_supplementaires() {
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
    let d = dir("img");
    let img = DynamicImage::ImageRgb8(RgbImage::from_fn(40, 30, |x, y| {
        Rgb([(x * 6) as u8, (y * 8) as u8, 99])
    }));
    let mut files = Vec::new();
    for (name, fmt) in [
        ("a.tga", ImageFormat::Tga),
        ("a.ppm", ImageFormat::Pnm),
        ("a.qoi", ImageFormat::Qoi),
    ] {
        let p = d.join(name);
        img.save_with_format(&p, fmt).unwrap();
        files.push(p);
    }
    let p = d.join("a.hdr");
    DynamicImage::ImageRgb32F(img.to_rgb32f())
        .save_with_format(&p, ImageFormat::Hdr)
        .unwrap();
    files.push(p);
    let p = d.join("a.exr");
    DynamicImage::ImageRgba32F(img.to_rgba32f())
        .save_with_format(&p, ImageFormat::OpenExr)
        .unwrap();
    files.push(p);
    // JPEG XL sans perte, produit par un encodeur indépendant (zune-jpegxl).
    let p = d.join("a.jxl");
    let rgb = img.to_rgb8();
    let opts = zune_core::options::EncoderOptions::new(
        40,
        30,
        zune_core::colorspace::ColorSpace::RGB,
        zune_core::bit_depth::BitDepth::Eight,
    );
    let mut jxl = Vec::new();
    zune_jpegxl::JxlSimpleEncoder::new(rgb.as_raw(), opts)
        .encode(&mut jxl)
        .unwrap();
    std::fs::write(&p, jxl).unwrap();
    files.push(p);
    // Curseur : un ICO dont le type vaut 2.
    let p = d.join("a.cur");
    let mut ico = Vec::new();
    // Le décodeur ICO exige des images PNG internes en RVBA.
    DynamicImage::ImageRgba8(img.to_rgba8())
        .write_to(&mut std::io::Cursor::new(&mut ico), ImageFormat::Ico)
        .unwrap();
    ico[2] = 2;
    std::fs::write(&p, ico).unwrap();
    files.push(p);
    for f in &files {
        let r = go("to.png", std::slice::from_ref(f));
        let out = image::open(ok(&r)).unwrap();
        assert_eq!((out.width(), out.height()), (40, 30), "{f:?}");
        if f.extension().unwrap() == "jxl" {
            assert_eq!(
                out.to_rgb8().as_raw(),
                rgb.as_raw(),
                "JPEG XL sans perte relu à l'identique"
            );
        }
    }
    // Plusieurs formats différents vers un seul PDF.
    let r = go("to.pdf", &files);
    let pdf = ok(&r);
    let mut head = [0u8; 4];
    std::fs::File::open(pdf)
        .unwrap()
        .read_exact(&mut head)
        .unwrap();
    assert_eq!(&head, b"%PDF");
}

#[test]
fn textes_et_code() {
    let d = dir("txt");
    let rs = d.join("main.rs");
    std::fs::write(&rs, "fn main() {\n\tprintln!(\"Bonjour Orbelo\");\n}\n").unwrap();
    let r = go("text.pdf", std::slice::from_ref(&rs));
    assert!(text_of_pdf(ok(&r)).contains("Bonjour Orbelo"));
    // Fichier binaire déguisé en texte : refusé, rien n'est créé.
    let bin = d.join("faux.json");
    std::fs::write(
        &bin,
        (0..4096u32).map(|i| (i % 7) as u8).collect::<Vec<_>>(),
    )
    .unwrap();
    let r = go("text.pdf", std::slice::from_ref(&bin));
    assert!(r.outputs.is_empty(), "{r:?}");
    assert!(r.failures[0].1.contains("texte"), "{:?}", r.failures);
}

#[test]
fn document_des_extensions_a_jour() {
    let doc = include_str!("../../../docs/EXTENSIONS.md");
    assert!(
        doc == engines::registry::extensions_markdown(),
        "docs/EXTENSIONS.md est périmé : cargo run -p engines --example extensions > docs/EXTENSIONS.md"
    );
}

fn read(p: &Path) -> String {
    let b = std::fs::read(p).unwrap();
    String::from_utf8(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b).to_vec()).unwrap()
}

#[test]
fn markdown_vers_pdf_docx_html_texte() {
    let d = dir("md-out");
    let md = copy(&d, "doc.md");
    // PDF mis en page : tout le texte est présent (relu par notre lecteur PDF).
    let pdf = ok(&go("doc.pdf", std::slice::from_ref(&md))).clone();
    let t = text_of_pdf(&pdf);
    for want in [
        "Rapport d",
        "Bonjour Orbelo",
        "gras",
        "sous-étape deux",
        "citation",
        "def bonjour",
        "Juillet",
        "Fin du document",
    ] {
        assert!(t.contains(want), "PDF sans « {want} » : {t}");
    }
    assert!(!t.contains("Fiche d'essai"), "métadonnées YAML imprimées");
    // Texte brut.
    let txt = read(ok(&go("doc.txt", std::slice::from_ref(&md))));
    assert!(
        txt.starts_with("Rapport d'été 2026\r\n\r\nBonjour Orbelo"),
        "{txt}"
    );
    assert!(
        txt.contains("• Première étape") && txt.contains("  1. sous-étape une"),
        "{txt}"
    );
    assert!(
        txt.contains("lien (https://example.org/page?a=1&b=2)"),
        "{txt}"
    );
    // HTML autonome.
    let html = read(ok(&go("md.html", std::slice::from_ref(&md))));
    assert!(
        html.contains("<title>Rapport d’été 2026</title>")
            || html.contains("<title>Rapport d'été 2026</title>"),
        "{html}"
    );
    for want in [
        "<h1>",
        "<table>",
        "href=\"https://example.org/page?a=1&amp;b=2\"",
        "<blockquote>",
        "type=\"checkbox\"",
    ] {
        assert!(html.contains(want), "HTML sans {want}");
    }
    // DOCX, relu par notre lecteur : structure conservée.
    let docx = ok(&go("md.docx", std::slice::from_ref(&md))).clone();
    let back = read(ok(&go("to.md", &[docx])));
    for want in [
        "# Rapport d'été 2026",
        "## Liste des tâches",
        "**gras**",
        "*italique*",
        "[lien](https://example.org/page?a=1&b=2)",
        "- Première étape",
        "    1. sous-étape une\n    2. sous-étape deux",
        "> Une citation",
        "| Mois | Ventes | Évolution |",
        "| Juillet | 98 | −18 % |",
    ] {
        assert!(back.contains(want), "DOCX → MD sans « {want} » :\n{back}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn documents_vers_markdown() {
    let d = dir("to-md");
    // DOCX écrit par Pandoc à partir de doc.md.
    let docx = copy(&d, "md-pandoc.docx");
    let md = read(ok(&go("to.md", &[docx])));
    for want in [
        "# Rapport d",
        "## Liste des tâches",
        "**gras**",
        "*italique*",
        "(https://example.org/page?a=1&b=2)",
        "- Première étape",
        "1. sous-étape une",
        "| Mois | Ventes | Évolution |",
    ] {
        assert!(
            md.contains(want),
            "Pandoc DOCX → MD sans « {want} » :\n{md}"
        );
    }
    // HTML, EPUB, ODT, RTF : texte conservé, en Markdown valide.
    for f in ["doc.html", "doc.epub", "doc.odt", "doc.rtf", "doc.pptx"] {
        let p = copy(&d, f);
        let md = read(ok(&go("to.md", &[p])));
        assert!(md.contains("Bonjour Orbelo"), "{f} : {md}");
    }
    // Code : bloc avec son langage.
    let rs = d.join("main.rs");
    std::fs::write(&rs, "fn main() {\n    println!(\"ok\");\n}\n").unwrap();
    let md = read(ok(&go("to.md", &[rs])));
    assert_eq!(md, "```rust\nfn main() {\n    println!(\"ok\");\n}\n```\n");
    // Texte brut : les caractères spéciaux du Markdown sont échappés.
    let txt = d.join("notes.txt");
    std::fs::write(&txt, "# pas un titre\n2 * 3 = 6\n").unwrap();
    let md = read(ok(&go("to.md", &[txt])));
    assert_eq!(md, "\\# pas un titre\\\n2 \\* 3 = 6\n");
    // Classeur : un tableau par feuille.
    let ods = copy(&d, "t.ods");
    let md = read(ok(&go("to.md", &[ods])));
    assert!(md.contains("| --- |"), "{md}");
    // PDF : texte extrait en paragraphes.
    let pdf = ok(&go("doc.pdf", &[copy(&d, "doc.md")])).clone();
    let md = read(ok(&go("to.md", &[pdf])));
    assert!(md.contains("Bonjour Orbelo"), "{md}");
    let _ = std::fs::remove_dir_all(&d);
}
