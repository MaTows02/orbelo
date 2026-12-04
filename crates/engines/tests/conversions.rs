//! Conversions réelles de bout en bout : fichiers créés, convertis, relus.

use engines::registry::by_id;
use engines::{actions_for, run, Ctx, Naming, Output, Report};
use image::{DynamicImage, GenericImageView, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("orbelo-engines-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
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

fn no_temp_left(d: &Path) {
    for e in std::fs::read_dir(d).unwrap() {
        let n = e.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!n.ends_with(".tmp"), "temporaire oublié : {n}");
    }
}

/// PNG 300×200 avec dégradé et transparence.
fn sample_png(d: &Path, name: &str) -> PathBuf {
    let img = RgbaImage::from_fn(300, 200, |x, y| {
        Rgba([
            (x % 256) as u8,
            (y % 256) as u8,
            160,
            if x < 150 { 255 } else { 128 },
        ])
    });
    let p = d.join(name);
    img.save(&p).unwrap();
    p
}

/// JPEG 640×480 bruité (photo réaliste à compresser), qualité 98.
fn sample_jpeg(d: &Path, name: &str) -> PathBuf {
    let mut seed = 12345u32;
    let img = RgbImage::from_fn(640, 480, |x, y| {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        let n = (seed >> 24) as u8 / 8;
        Rgb([
            ((x / 3) as u8).wrapping_add(n),
            ((y / 2) as u8).wrapping_add(n),
            90 + n,
        ])
    });
    let p = d.join(name);
    let f = std::fs::File::create(&p).unwrap();
    image::codecs::jpeg::JpegEncoder::new_with_quality(f, 98)
        .encode_image(&img)
        .unwrap();
    p
}

#[test]
fn png_vers_tous_les_formats() {
    let d = dir("png-all");
    let src = sample_png(&d, "Image test.png");
    for (id, fmt, ext) in [
        ("to.jpg", Some(ImageFormat::Jpeg), "jpg"),
        ("to.webp", Some(ImageFormat::WebP), "webp"),
        ("to.tiff", Some(ImageFormat::Tiff), "tiff"),
        ("to.bmp", Some(ImageFormat::Bmp), "bmp"),
        ("to.gif", Some(ImageFormat::Gif), "gif"),
        ("to.ico", Some(ImageFormat::Ico), "ico"),
        ("to.avif", None, "avif"),
    ] {
        let r = go(id, std::slice::from_ref(&src));
        assert!(r.failures.is_empty(), "{id}: {:?}", r.failures);
        assert_eq!(r.outputs.len(), 1, "{id}");
        let out = &r.outputs[0];
        assert_eq!(out, &d.join(format!("Image test.{ext}")), "{id}");
        let bytes = std::fs::read(out).unwrap();
        match fmt {
            Some(ImageFormat::Ico) => {
                let img = image::load_from_memory_with_format(&bytes, ImageFormat::Ico).unwrap();
                assert_eq!(img.dimensions(), (256, 256), "plus grande icône, carrée");
                let count = u16::from_le_bytes([bytes[4], bytes[5]]);
                assert!(count >= 5, "ICO multi-résolution, {count} tailles");
            }
            Some(f) => {
                let img = image::load_from_memory_with_format(&bytes, f).unwrap();
                assert_eq!(img.dimensions(), (300, 200), "{id}");
            }
            None => assert_eq!(&bytes[4..12], b"ftypavif", "en-tête AVIF"),
        }
    }
    no_temp_left(&d);
}

#[test]
fn jpeg_avec_transparence_aplatie_sur_blanc() {
    let d = dir("flatten");
    let img = RgbaImage::from_pixel(10, 10, Rgba([0, 0, 0, 0]));
    let p = d.join("vide.png");
    img.save(&p).unwrap();
    let r = go("to.jpg", &[p]);
    let out = image::open(&r.outputs[0]).unwrap().to_rgb8();
    assert!(out.get_pixel(5, 5)[0] > 240, "transparent → blanc");
}

#[test]
fn jamais_d_ecrasement() {
    let d = dir("collision");
    let src = sample_png(&d, "Photo.png");
    std::fs::write(d.join("Photo.jpg"), b"original intouchable").unwrap();
    let r1 = go("to.jpg", std::slice::from_ref(&src));
    let r2 = go("to.jpg", &[src]);
    assert_eq!(r1.outputs, vec![d.join("Photo (2).jpg")]);
    assert_eq!(r2.outputs, vec![d.join("Photo (3).jpg")]);
    assert_eq!(
        std::fs::read(d.join("Photo.jpg")).unwrap(),
        b"original intouchable"
    );
}

#[test]
fn compression_gagne_ou_s_abstient() {
    let d = dir("compress");
    let src = sample_jpeg(&d, "Vacances été.jpg");
    let r = go("edit.compress", std::slice::from_ref(&src));
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(r.outputs, vec![d.join("Vacances été Compressed.jpg")]);
    let saved = r.saved_percent().unwrap();
    assert!(saved > 10.0, "gain réel attendu, obtenu {saved:.1} %");
    assert!(r.bytes_out < r.bytes_in);
    // Un PNG déjà passé par « Compresser » ne peut plus gagner : rien n'est publié.
    let p = sample_png(&d, "dégradé.png");
    let once = go("edit.compress", &[p]);
    assert_eq!(once.outputs.len(), 1, "{once:?}");
    let r = go("edit.compress", &[once.outputs[0].clone()]);
    assert!(r.outputs.is_empty() && r.skipped.len() == 1, "{r:?}");
    no_temp_left(&d);
}

#[test]
fn fichier_corrompu_signale_sans_planter() {
    let d = dir("corrupt");
    let bad = d.join("faux.png");
    std::fs::write(&bad, b"\x89PNG\r\n\x1a\nceci n'est pas un png").unwrap();
    let good = sample_png(&d, "bon.png");
    let r = go("to.jpg", &[bad.clone(), good]);
    assert_eq!(r.failures.len(), 1);
    assert_eq!(r.failures[0].0, bad);
    assert_eq!(r.outputs.len(), 1, "les autres fichiers sont traités");
    let fake = d.join("texte.jpg");
    std::fs::write(&fake, b"bonjour").unwrap();
    let r = go("to.png", &[fake]);
    assert_eq!(
        r.failures.len(),
        1,
        "contenu vérifié, pas seulement l'extension"
    );
    no_temp_left(&d);
}

#[test]
fn image_geante_refusee() {
    let d = dir("bomb");
    // PNG valide déclarant 40 000 × 40 000 px (1 ligne compressée seulement).
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, 40_000, 40_000);
        enc.set_color(png::ColorType::Grayscale);
        let mut w = enc.write_header().unwrap();
        let _ = w.write_image_data(&[]);
    }
    let p = d.join("bombe.png");
    std::fs::write(&p, &buf).unwrap();
    let r = go("to.jpg", &[p]);
    assert_eq!(r.failures.len(), 1, "{r:?}");
    assert!(r.outputs.is_empty());
}

#[test]
fn annulation() {
    let d = dir("cancel");
    let a = sample_png(&d, "a.png");
    let cancel = AtomicBool::new(true);
    let ctx = Ctx {
        cancel: &cancel,
        progress: &|_, _| {},
        out: &Output::default(),
    };
    let r = run(by_id("to.jpg").unwrap(), &[a], &ctx);
    assert!(r.cancelled && r.outputs.is_empty());
    no_temp_left(&d);
}

#[test]
fn svg_vers_png() {
    let d = dir("svg");
    let p = d.join("logo.svg");
    std::fs::write(
        &p,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="24" viewBox="0 0 48 24">
             <rect width="48" height="24" fill="#ff0000"/><circle cx="36" cy="12" r="8" fill="#0000ff"/></svg>"##,
    )
    .unwrap();
    let r = go("to.png", &[p]);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let img = image::open(&r.outputs[0]).unwrap().to_rgba8();
    assert_eq!(
        img.dimensions(),
        (1024, 512),
        "rendu à 1024 px de large minimum"
    );
    assert_eq!(img.get_pixel(10, 10).0, [255, 0, 0, 255]);
    assert_eq!(img.get_pixel(768, 256).0, [0, 0, 255, 255]);
}

#[test]
fn images_vers_pdf_puis_pdf_vers_images() {
    let d = dir("pdf-roundtrip");
    let red = d.join("rouge.jpg");
    RgbImage::from_pixel(200, 100, Rgb([220, 20, 20]))
        .save(&red)
        .unwrap();
    let blue = d.join("bleu.png");
    RgbaImage::from_pixel(100, 100, Rgba([20, 20, 220, 255]))
        .save(&blue)
        .unwrap();

    let r = go("to.pdf", &[red, blue]);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let pdf = r.outputs[0].clone();
    assert_eq!(pdf, d.join("rouge.pdf"));
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF-"));

    // Relecture par notre propre moteur PDF : 2 pages, couleurs conservées.
    let r = go("to.png", &[pdf]);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(
        r.outputs,
        vec![d.join("rouge - page 1.png"), d.join("rouge - page 2.png")]
    );
    let p1 = image::open(&r.outputs[0]).unwrap().to_rgb8();
    let c = p1.get_pixel(p1.width() / 2, p1.height() / 2);
    assert!(c[0] > 180 && c[2] < 80, "page 1 rouge, obtenu {c:?}");
    // 200 px à 96 ppp = 150 pt ; rendu à 150 ppp ≈ 312 px.
    assert!((300..=325).contains(&p1.width()), "largeur {}", p1.width());
    let p2 = image::open(&r.outputs[1]).unwrap().to_rgb8();
    let c = p2.get_pixel(p2.width() / 2, p2.height() / 2);
    assert!(c[2] > 180 && c[0] < 80, "page 2 bleue, obtenu {c:?}");
}

/// PDF d'une page avec du texte en Helvetica (police standard).
fn text_pdf(path: &Path) {
    use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};
    let mut pdf = Pdf::new();
    let (cat, tree, page, font, content) = (
        Ref::new(1),
        Ref::new(2),
        Ref::new(3),
        Ref::new(4),
        Ref::new(5),
    );
    pdf.catalog(cat).pages(tree);
    pdf.pages(tree).kids([page]).count(1);
    let mut p = pdf.page(page);
    p.media_box(Rect::new(0.0, 0.0, 595.0, 842.0));
    p.parent(tree);
    p.contents(content);
    p.resources().fonts().pair(Name(b"F1"), font);
    p.finish();
    pdf.type1_font(font).base_font(Name(b"Helvetica"));
    let mut c = Content::new();
    c.begin_text();
    c.set_font(Name(b"F1"), 24.0);
    c.next_line(72.0, 760.0);
    c.show(Str(b"Bonjour Orbelo"));
    c.next_line(0.0, -40.0);
    c.show(Str(b"Ligne deux 2026"));
    c.end_text();
    pdf.stream(content, &c.finish());
    std::fs::write(path, pdf.finish()).unwrap();
}

#[test]
fn pdf_texte_et_rendu() {
    let d = dir("pdf-text");
    let src = d.join("Document.pdf");
    text_pdf(&src);

    let r = go("to.txt", std::slice::from_ref(&src));
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let txt = std::fs::read_to_string(&r.outputs[0]).unwrap();
    let txt = txt.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = txt
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(
        lines,
        vec!["Bonjour Orbelo", "Ligne deux 2026"],
        "texte extrait : {txt:?}"
    );

    let r = go("to.jpg", &[src]);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(
        r.outputs,
        vec![d.join("Document.jpg")],
        "PDF d'une page → nom simple"
    );
    let img = image::open(&r.outputs[0]).unwrap().to_rgb8();
    // A4 à 150 ppp ≈ 1240 × 1754.
    assert!(
        (1235..=1245).contains(&img.width()) && (1750..=1758).contains(&img.height()),
        "{:?}",
        img.dimensions()
    );
    let dark = img.pixels().filter(|p| p[0] < 100).count();
    assert!(
        dark > 500,
        "le texte doit être rendu ({dark} pixels sombres)"
    );
}

#[test]
fn pdf_corrompu() {
    let d = dir("pdf-bad");
    let p = d.join("cassé.pdf");
    std::fs::write(&p, b"%PDF-1.7\n1 0 obj << /Type /Catalog >> endobj\n%%EOF").unwrap();
    let r = go("to.jpg", &[p]);
    assert_eq!(r.failures.len(), 1, "{r:?}");
    no_temp_left(&d);
}

#[test]
fn le_registre_ne_propose_que_ce_qui_marche() {
    let d = dir("registry");
    let png = sample_png(&d, "x.png");
    // Chaque action proposée pour un PNG s'exécute réellement sans échec.
    for a in actions_for(std::slice::from_ref(&png)) {
        if matches!(a.op, engines::Op::Editor(_)) {
            continue; // ouvre une fenêtre : couvert par scenario_de_validation
        }
        let r = run(
            a,
            std::slice::from_ref(&png),
            &Ctx {
                cancel: &AtomicBool::new(false),
                progress: &|_, _| {},
                out: &Output::default(),
            },
        );
        assert!(r.failures.is_empty(), "{} : {:?}", a.id, r.failures);
        assert!(!r.outputs.is_empty() || !r.skipped.is_empty(), "{}", a.id);
    }
    let _ = DynamicImage::new_rgb8(1, 1);
}

/// Scénario de validation du cahier des charges, hors interface :
/// PDF → JPG, recadrage carré, arrière-plan personnalisé → PNG.
#[test]
fn scenario_de_validation() {
    use engines::edit::{self, Background, Color, Edit, Fill};
    let d = dir("scenario");
    let pdf = d.join("Document.pdf");
    text_pdf(&pdf);
    let pdf_before = std::fs::read(&pdf).unwrap();

    // 1. PDF → JPG.
    let r = go("to.jpg", std::slice::from_ref(&pdf));
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let jpg = d.join("Document.jpg");
    assert_eq!(r.outputs, vec![jpg.clone()]);
    let (w, h) = image::image_dimensions(&jpg).unwrap();

    // 2. Recadrage carré centré.
    let sq = edit::centered_ratio(w, h, (1, 1));
    let cropped = edit::apply(&jpg, &Edit::Crop(sq)).unwrap();
    assert_eq!(cropped, d.join("Document Cropped.jpg"));
    let side = w.min(h);
    assert_eq!(image::image_dimensions(&cropped).unwrap(), (side, side));

    // 3. Arrière-plan : fond personnalisé, marges, coins arrondis, ombre.
    let bg = Background {
        fill: Fill::Linear {
            from: Color([0x2F, 0x6F, 0x5E, 255]),
            to: Color([0xE9, 0xD8, 0xB8, 255]),
            angle: 45.0,
        },
        padding: 0.1,
        radius: 0.05,
        shadow: 0.4,
        ..Default::default()
    };
    let fin = edit::apply(&cropped, &Edit::Background(bg)).unwrap();
    assert_eq!(fin, d.join("Document Cropped With Background.png"));
    let out = image::open(&fin).unwrap().to_rgba8();
    let pad = (0.1 * side as f32).round() as u32;
    assert_eq!(out.dimensions(), (side + 2 * pad, side + 2 * pad));
    assert_eq!(
        out.get_pixel(out.width() / 2, out.height() / 2).0[3],
        255,
        "contenu opaque"
    );
    let corner = out.get_pixel(1, 1).0;
    assert!(
        corner[1] > corner[0],
        "fond dégradé visible dans l'angle : {corner:?}"
    );

    // Originaux intacts, aucun temporaire, quatre fichiers exactement.
    assert_eq!(
        std::fs::read(&pdf).unwrap(),
        pdf_before,
        "PDF d'origine modifié"
    );
    assert_eq!(
        image::image_dimensions(&jpg).unwrap(),
        (w, h),
        "JPG intermédiaire modifié"
    );
    no_temp_left(&d);
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 4);

    // Rejouer le scénario ne remplace rien : nouveaux noms numérotés.
    let again = edit::apply(&jpg, &Edit::Crop(sq)).unwrap();
    assert_eq!(again, d.join("Document Cropped (2).jpg"));
}

/// Insère un segment APP1 EXIF (orientation 6 + texte « secret ») après SOI.
fn jpeg_with_exif(d: &Path) -> PathBuf {
    let src = sample_jpeg(d, "tmp.jpg");
    let data = std::fs::read(&src).unwrap();
    std::fs::remove_file(&src).unwrap();
    let mut tiff = b"II\x2A\0\x08\0\0\0".to_vec();
    tiff.extend_from_slice(&[2, 0]); // deux entrées
    tiff.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]); // Orientation = 6
    tiff.extend_from_slice(&[0x0E, 0x01, 2, 0, 16, 0, 0, 0, 38, 0, 0, 0]); // ImageDescription
    tiff.extend_from_slice(&[0, 0, 0, 0]);
    tiff.extend_from_slice(b"GPS secret 48.8\0");
    let mut app1 = vec![0xFF, 0xE1];
    app1.extend_from_slice(&((2 + 6 + tiff.len()) as u16).to_be_bytes());
    app1.extend_from_slice(b"Exif\0\0");
    app1.extend_from_slice(&tiff);
    let mut com = vec![0xFF, 0xFE, 0, 2 + 11];
    com.extend_from_slice(b"commentaire");
    let mut out = data[..2].to_vec();
    out.extend_from_slice(&app1);
    out.extend_from_slice(&com);
    out.extend_from_slice(&data[2..]);
    let p = d.join("Photo.jpg");
    std::fs::write(&p, out).unwrap();
    p
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn metadonnees_retirees_sans_perte() {
    let d = dir("strip");
    // JPEG : EXIF et commentaire retirés, orientation conservée, pixels identiques.
    let jpg = jpeg_with_exif(&d);
    let r = go("edit.strip", std::slice::from_ref(&jpg));
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let out = &r.outputs[0];
    assert_eq!(out, &d.join("Photo No Metadata.jpg"));
    let bytes = std::fs::read(out).unwrap();
    assert!(!contains(&bytes, b"secret") && !contains(&bytes, b"commentaire"));
    let a = image::open(&jpg).unwrap();
    let b = image::open(out).unwrap();
    assert_eq!(a.to_rgb8(), b.to_rgb8(), "aucun réencodage");
    let mut dec = image::ImageReader::open(out)
        .unwrap()
        .into_decoder()
        .unwrap();
    use image::ImageDecoder;
    assert_eq!(
        dec.orientation().unwrap(),
        image::metadata::Orientation::Rotate90,
        "orientation gardée"
    );
    // Deuxième passage : plus rien à retirer → aucun fichier.
    let r2 = go("edit.strip", std::slice::from_ref(out));
    assert!(r2.outputs.is_empty() && r2.skipped.len() == 1, "{r2:?}");

    // PNG : bloc tEXt retiré, pixels identiques.
    let png = sample_png(&d, "Capture.png");
    let raw = std::fs::read(&png).unwrap();
    let mut text = Vec::new();
    let payload = b"Author\0Jean Secret";
    text.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    text.extend_from_slice(b"tEXt");
    text.extend_from_slice(payload);
    text.extend_from_slice(&[0, 0, 0, 0]); // CRC non vérifiée par le retrait
    let iend = raw.len() - 12;
    let mut with_text = raw[..33].to_vec(); // signature + IHDR
    with_text.extend_from_slice(&text);
    with_text.extend_from_slice(&raw[33..iend]);
    with_text.extend_from_slice(&raw[iend..]);
    std::fs::write(&png, with_text).unwrap();
    let r = go("edit.strip", std::slice::from_ref(&png));
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let bytes = std::fs::read(&r.outputs[0]).unwrap();
    assert!(!contains(&bytes, b"Secret"));
    assert_eq!(bytes, raw, "PNG identique à l'original sans le bloc tEXt");

    // WebP étendu (VP8X) avec bloc EXIF : bloc et drapeau retirés.
    let wsrc = sample_png(&d, "w.png");
    let r = go("to.webp", &[wsrc]);
    let webp = std::fs::read(&r.outputs[0]).unwrap();
    let vp8l = &webp[12..];
    let mut body = b"WEBP".to_vec();
    body.extend_from_slice(b"VP8X");
    body.extend_from_slice(&10u32.to_le_bytes());
    body.extend_from_slice(&[0x08 | 0x10, 0, 0, 0]);
    body.extend_from_slice(&(299u32.to_le_bytes()[..3]));
    body.extend_from_slice(&(199u32.to_le_bytes()[..3]));
    body.extend_from_slice(vp8l);
    body.extend_from_slice(b"EXIF");
    body.extend_from_slice(&7u32.to_le_bytes());
    body.extend_from_slice(b"secret!\0");
    let mut file = b"RIFF".to_vec();
    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    let wp = d.join("Web.webp");
    std::fs::write(&wp, &file).unwrap();
    assert!(image::open(&wp).is_ok(), "fixture WebP valide");
    let r = go("edit.strip", std::slice::from_ref(&wp));
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let bytes = std::fs::read(&r.outputs[0]).unwrap();
    assert!(!contains(&bytes, b"secret") && bytes[20] & 0x08 == 0);
    assert_eq!(
        image::open(&wp).unwrap().to_rgba8(),
        image::open(&r.outputs[0]).unwrap().to_rgba8()
    );
    no_temp_left(&d);
}

#[test]
fn rotation() {
    let d = dir("rotate");
    let png = sample_png(&d, "Plan.png");
    let r = go("edit.rotate", std::slice::from_ref(&png));
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(r.outputs, vec![d.join("Plan Rotated.png")]);
    let a = image::open(&png).unwrap().to_rgba8();
    let b = image::open(&r.outputs[0]).unwrap().to_rgba8();
    assert_eq!(b.dimensions(), (200, 300));
    // Rotation horaire : le pixel (0, 0) de l'original passe en haut à droite.
    assert_eq!(b.get_pixel(199, 0), a.get_pixel(0, 0));
}

/// Éditeurs appliqués à un fichier : nouveaux noms, orientation appliquée,
/// EXIF jamais recopié (sa miniature montrerait les zones anonymisées).
#[test]
fn annoter_anonymiser_redimensionner() {
    use engines::annotate::{Mark, Shape};
    use engines::edit::{self, Color, Edit, Filter, PixelRect, Redact};
    let d = dir("editeurs");
    let jpg = jpeg_with_exif(&d);

    let zone = PixelRect {
        x: 100,
        y: 100,
        w: 200,
        h: 150,
    };
    let red = edit::apply(
        &jpg,
        &Edit::Redact {
            zones: vec![zone],
            mode: Redact::Opaque,
        },
    )
    .unwrap();
    assert_eq!(red, d.join("Photo Redacted.jpg"));
    let bytes = std::fs::read(&red).unwrap();
    assert!(!contains(&bytes, b"Exif") && !contains(&bytes, b"GPS secret"));
    let img = image::open(&red).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (480, 640), "orientation 6 appliquée");
    let p = img.get_pixel(200, 175).0;
    assert!(p.iter().all(|&c| c < 16), "zone masquée : {p:?}");

    let frame = Mark {
        shape: Shape::Frame {
            a: (40.0, 40.0),
            b: (300.0, 300.0),
        },
        color: Color([230, 20, 30, 255]),
        width: 8.0,
    };
    let ann = edit::apply(&jpg, &Edit::Annotate(vec![frame])).unwrap();
    assert_eq!(ann, d.join("Photo Annotated.jpg"));
    let p = image::open(&ann).unwrap().to_rgb8().get_pixel(170, 40).0;
    assert!(
        p[0] > 180 && p[1] < 90 && p[2] < 100,
        "bord du cadre : {p:?}"
    );
    assert!(edit::apply(&jpg, &Edit::Annotate(vec![])).is_err());

    let rs = edit::apply(
        &jpg,
        &Edit::Resize {
            w: 240,
            h: 320,
            filter: Filter::Lanczos,
        },
    )
    .unwrap();
    assert_eq!(rs, d.join("Photo Resized.jpg"));
    assert_eq!(image::image_dimensions(&rs).unwrap(), (240, 320));
    no_temp_left(&d);
}

/// Paramètres de sortie : dossier choisi, conventions de nommage, qualité JPEG.
#[test]
fn options_de_sortie() {
    let d = dir("sortie");
    let dest = d.join("Sorties choisies");
    std::fs::create_dir_all(&dest).unwrap();
    let png = sample_png(&d, "logo.png");
    let jpg = sample_jpeg(&d, "photo.jpg");
    let with = |id: &str, input: &Path, out: Output| {
        let cancel = AtomicBool::new(false);
        let ctx = Ctx {
            cancel: &cancel,
            progress: &|_, _| {},
            out: &out,
        };
        run(by_id(id).unwrap(), &[input.to_path_buf()], &ctx)
    };

    // Dossier choisi : le résultat n'est pas à côté de l'original.
    let r = with(
        "to.jpg",
        &png,
        Output {
            folder: Some(dest.clone()),
            ..Output::default()
        },
    );
    assert_eq!(r.outputs, vec![dest.join("logo.jpg")], "{:?}", r.failures);
    assert!(!d.join("logo.jpg").exists());

    // Qualité : 50 produit un fichier plus petit que 100.
    let q = |quality: u8| {
        let r = with(
            "to.jpg",
            &png,
            Output {
                jpeg_quality: quality,
                ..Output::default()
            },
        );
        let p = r.outputs[0].clone();
        let n = std::fs::metadata(&p).unwrap().len();
        (p, n)
    };
    let ((p50, low), (p100, high)) = (q(50), q(100));
    assert!(low < high, "qualité 50 : {low} octets, 100 : {high} octets");
    assert_eq!(p50, d.join("logo.jpg"));
    assert_eq!(p100, d.join("logo (2).jpg"), "jamais d'écrasement");

    // Nommage français et « numéro seulement ».
    let fr = with(
        "edit.rotate",
        &jpg,
        Output {
            naming: Naming::French,
            ..Output::default()
        },
    );
    assert_eq!(fr.outputs, vec![d.join("photo pivoté.jpg")]);
    let num = with(
        "edit.rotate",
        &jpg,
        Output {
            naming: Naming::Number,
            ..Output::default()
        },
    );
    assert_eq!(num.outputs, vec![d.join("photo (2).jpg")]);
    let en = with("edit.rotate", &jpg, Output::default());
    assert_eq!(en.outputs, vec![d.join("photo Rotated.jpg")]);

    // Éditeurs : mêmes options.
    let edited = engines::edit::apply_with(
        &jpg,
        &engines::edit::Edit::Turn(engines::edit::Turn::Cw90),
        &Output {
            folder: Some(dest.clone()),
            naming: Naming::French,
            ..Output::default()
        },
    )
    .unwrap();
    assert_eq!(edited, dest.join("photo pivoté.jpg"));
    no_temp_left(&d);
    no_temp_left(&dest);
    let _ = std::fs::remove_dir_all(&d);
}
