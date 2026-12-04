//! PDF : rendu des pages (hayro, Rust pur), extraction simple du texte, et
//! création d'un PDF à partir d'images (pdf-writer).
//!
//! Limites connues de hayro 0.9 : PDF chiffrés (mot de passe) non pris en
//! charge, quelques modes de fusion manquants. Les erreurs sont signalées
//! proprement, sans plantage.

use crate::{Error, Result};
use hayro::hayro_interpret::font::GlyphRun;
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image,
    ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask,
};
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::{BezPath, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::io::Cursor;
use std::path::Path;

/// Taille maximale d'un PDF source.
const MAX_PDF_BYTES: u64 = 512 << 20;
/// Résolution de rendu par défaut des pages (points PDF = 1/72 pouce).
pub const RENDER_DPI: f32 = 150.0;
/// Côté maximal d'une page rendue, en pixels.
const MAX_PAGE_SIDE: f32 = 8000.0;

pub struct Document {
    pdf: Pdf,
}

impl Document {
    pub fn open(path: &Path) -> Result<Self> {
        if std::fs::metadata(path)?.len() > MAX_PDF_BYTES {
            return Err(Error("PDF trop volumineux".into()));
        }
        Self::open_bytes(std::fs::read(path)?)
    }

    pub fn open_bytes(data: Vec<u8>) -> Result<Self> {
        let pdf = Pdf::new(data).map_err(|e| Error(pdf_error(&format!("{e:?}"))))?;
        if pdf.pages().is_empty() {
            return Err(Error("le PDF ne contient aucune page lisible".into()));
        }
        Ok(Document { pdf })
    }

    pub fn page_count(&self) -> usize {
        self.pdf.pages().len()
    }

    /// Rend chaque page sur fond blanc et la passe à `each` (index, image).
    /// S'arrête dès que `each` renvoie `false` (annulation).
    pub fn render_pages(
        &self,
        dpi: f32,
        mut each: impl FnMut(usize, DynamicImage) -> Result<bool>,
    ) -> Result<()> {
        let cache = RenderCache::new();
        let settings = InterpreterSettings::default();
        let render_settings = RenderSettings::default();
        for (i, page) in self.pdf.pages().iter().enumerate() {
            let (w, h) = page.render_dimensions();
            let mut scale = dpi.clamp(36.0, 600.0) / 72.0;
            let long = w.max(h).max(1.0);
            if long * scale > MAX_PAGE_SIDE {
                scale = MAX_PAGE_SIDE / long;
            }
            let pixmap = hayro::render(
                page,
                &cache,
                &settings,
                &render_settings,
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let (pw, ph) = (pixmap.width() as u32, pixmap.height() as u32);
            // Fond blanc opaque : l'alpha prémultiplié vaut l'alpha droit.
            let raw = pixmap.data_as_u8_slice().to_vec();
            let img = RgbaImage::from_raw(pw, ph, raw)
                .ok_or_else(|| Error("rendu de page incohérent".into()))?;
            let rgb = DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(img).to_rgb8());
            if !each(i, rgb)? {
                break;
            }
        }
        Ok(())
    }

    /// Texte brut de toutes les pages, une ligne par ligne de base détectée.
    pub fn extract_text(&self) -> String {
        let cache = InterpreterCache::new();
        let mut out = String::new();
        for (i, page) in self.pdf.pages().iter().enumerate() {
            let (w, h) = page.render_dimensions();
            let mut ctx = Context::new(
                page.initial_transform(true).to_kurbo(),
                Rect::new(0.0, 0.0, w as f64, h as f64),
                &cache,
                page.xref(),
                InterpreterSettings::default(),
            );
            let mut dev = TextDevice::default();
            interpret_page(page, &mut ctx, &mut dev);
            if i > 0 {
                out.push_str("\n\u{000C}\n"); // saut de page
            }
            out.push_str(dev.finish().trim_end());
            out.push('\n');
        }
        out
    }
}

fn pdf_error(debug: &str) -> String {
    if debug.to_ascii_lowercase().contains("encrypt")
        || debug.to_ascii_lowercase().contains("password")
    {
        "PDF protégé par mot de passe : non pris en charge".into()
    } else {
        "PDF illisible ou corrompu".into()
    }
}

/// Périphérique hayro qui ne dessine rien et collecte le texte des glyphes.
#[derive(Default)]
struct TextDevice {
    out: String,
    last: Option<(f64, f64, f64)>, // x, y, taille
}

impl TextDevice {
    fn push(&mut self, x: f64, y: f64, size: f64, s: &str) {
        if let Some((lx, ly, lsize)) = self.last {
            let tol = lsize.max(size).max(1.0);
            if (y - ly).abs() > 0.5 * tol {
                self.out.push('\n');
            } else if x - lx > 0.9 * tol && !self.out.ends_with(' ') && !s.starts_with(' ') {
                self.out.push(' ');
            }
        }
        self.out.push_str(s);
        self.last = Some((x, y, size));
    }

    fn finish(self) -> String {
        self.out
    }
}

impl<'a> Device<'a> for TextDevice {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for g in run.glyphs() {
            let t = props.transform * g.transform();
            let [a, b, c, d, e, f] = t.as_coeffs();
            // Taille apparente du glyphe (racine du déterminant de la matrice).
            // Corps du texte en unités de page : la matrice du glyphe inclut la
            // matrice de police (1/1000 d'em pour les polices Type1/TrueType/CFF).
            let size = (a * d - b * c).abs().sqrt() * 1000.0;
            let text = match g.as_unicode() {
                Some(BfString::Char(ch)) => ch.to_string(),
                Some(BfString::String(s)) => s,
                None => continue,
            };
            self.push(e, f, size, &text);
        }
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

// ---- Images → PDF ------------------------------------------------------------

use pdf_writer::{Content, Filter, Finish, Name, Pdf as PdfWriter, Rect as PdfRect, Ref};

/// Construit un PDF d'une page par image. Les JPEG RVB/gris sans rotation
/// EXIF sont intégrés tels quels (aucune perte, aucun réencodage) ; les autres
/// images sont compressées sans perte (Flate), avec masque si transparence.
/// `cancelled` est consulté entre les images.
pub fn images_to_pdf(
    paths: &[&Path],
    cancelled: &dyn Fn() -> bool,
    progress: &dyn Fn(usize),
) -> Result<Vec<u8>> {
    let mut pdf = PdfWriter::new();
    let catalog = Ref::new(1);
    let tree = Ref::new(2);
    let mut next = 3;
    let mut alloc = || {
        let r = Ref::new(next);
        next += 1;
        r
    };
    let mut page_ids = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        if cancelled() {
            return Err(Error("annulé".into()));
        }
        let page_id = alloc();
        let content_id = alloc();
        let image_id = alloc();
        let mask_id = alloc();
        let embedded = embed_image(path)?;
        let (w, h) = (embedded.width, embedded.height);
        // Taille de page : 1 px = 0,75 pt (96 ppp), comme une image affichée à 100 %.
        let (pw, ph) = (w as f32 * 0.75, h as f32 * 0.75);

        {
            let mut x = pdf.image_xobject(image_id, &embedded.data);
            x.filter(embedded.filter);
            x.width(w as i32);
            x.height(h as i32);
            if embedded.gray {
                x.color_space().device_gray();
            } else {
                x.color_space().device_rgb();
            }
            x.bits_per_component(8);
            if embedded.alpha.is_some() {
                x.s_mask(mask_id);
            }
            x.finish();
        }
        if let Some(alpha) = &embedded.alpha {
            let mut m = pdf.image_xobject(mask_id, alpha);
            m.filter(Filter::FlateDecode);
            m.width(w as i32);
            m.height(h as i32);
            m.color_space().device_gray();
            m.bits_per_component(8);
            m.finish();
        }
        let mut content = Content::new();
        content.save_state();
        content.transform([pw, 0.0, 0.0, ph, 0.0, 0.0]);
        content.x_object(Name(b"Im0"));
        content.restore_state();
        pdf.stream(content_id, &content.finish());

        let mut page = pdf.page(page_id);
        page.media_box(PdfRect::new(0.0, 0.0, pw, ph));
        page.parent(tree);
        page.contents(content_id);
        page.resources().x_objects().pair(Name(b"Im0"), image_id);
        page.finish();
        page_ids.push(page_id);
        progress(i + 1);
    }
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);
    Ok(pdf.finish())
}

struct Embedded {
    data: Vec<u8>,
    filter: Filter,
    width: u32,
    height: u32,
    gray: bool,
    alpha: Option<Vec<u8>>,
}

fn deflate(raw: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(raw, 6)
}

fn embed_image(path: &Path) -> Result<Embedded> {
    let bytes = std::fs::read(path)?;
    // JPEG intégré tel quel quand c'est sûr.
    if bytes.starts_with(&[0xFF, 0xD8]) {
        use image::ExtendedColorType as E;
        let (w, h, original, upright) = {
            let mut reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
            reader.limits(crate::raster::limits());
            let mut dec = reader.into_decoder()?;
            let (w, h) = dec.dimensions();
            let original = dec.original_color_type();
            let upright = matches!(
                dec.orientation(),
                Ok(image::metadata::Orientation::NoTransforms) | Err(_)
            );
            (w, h, original, upright)
        };
        if upright && matches!(original, E::Rgb8 | E::L8) {
            return Ok(Embedded {
                data: bytes,
                filter: Filter::DctDecode,
                width: w,
                height: h,
                gray: original == E::L8,
                alpha: None,
            });
        }
    }
    let decoded = crate::raster::load(path)?;
    let img = decoded.image;
    let (w, h) = (img.width(), img.height());
    if img.color().has_alpha() {
        let rgba = img.to_rgba8();
        let opaque = rgba.pixels().all(|p| p[3] == 255);
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        let mut alpha = Vec::with_capacity((w * h) as usize);
        for p in rgba.pixels() {
            rgb.extend_from_slice(&p.0[..3]);
            alpha.push(p[3]);
        }
        Ok(Embedded {
            data: deflate(&rgb),
            filter: Filter::FlateDecode,
            width: w,
            height: h,
            gray: false,
            alpha: (!opaque).then(|| deflate(&alpha)),
        })
    } else {
        let rgb = img.to_rgb8();
        Ok(Embedded {
            data: deflate(rgb.as_raw()),
            filter: Filter::FlateDecode,
            width: w,
            height: h,
            gray: false,
            alpha: None,
        })
    }
}

/// Caractère en WinAnsi (police standard Courier, sans police intégrée) ;
/// `?` pour ce qui n'y figure pas.
pub(crate) fn win_ansi(c: char) -> u8 {
    match c {
        ' '..='~' => c as u8,
        '\u{A0}'..='\u{FF}' => c as u32 as u8,
        '€' => 0x80,
        '‚' => 0x82,
        '„' => 0x84,
        '…' => 0x85,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        'Œ' => 0x8C,
        'œ' => 0x9C,
        'Ÿ' => 0x9F,
        _ => b'?',
    }
}

/// Texte brut → PDF A4, Courier 10 pt, lignes longues renvoyées à la ligne.
pub fn text_to_pdf(text: &str) -> Vec<u8> {
    const W: f32 = 595.0;
    const H: f32 = 842.0;
    const MARGIN: f32 = 50.0;
    const SIZE: f32 = 10.0;
    const LEAD: f32 = 12.0;
    // Courier : chaque caractère fait 0,6 em.
    let per_line = ((W - 2.0 * MARGIN) / (SIZE * 0.6)) as usize;
    let per_page = ((H - 2.0 * MARGIN) / LEAD) as usize;
    let mut lines: Vec<Vec<u8>> = Vec::new();
    for raw in text.lines() {
        let bytes: Vec<u8> = raw
            .replace('\t', "    ")
            .chars()
            .filter(|c| !c.is_control())
            .map(win_ansi)
            .collect();
        if bytes.is_empty() {
            lines.push(Vec::new());
        }
        for chunk in bytes.chunks(per_line) {
            lines.push(chunk.to_vec());
        }
    }
    if lines.is_empty() {
        lines.push(Vec::new());
    }
    let mut pdf = PdfWriter::new();
    let catalog = Ref::new(1);
    let tree = Ref::new(2);
    let font = Ref::new(3);
    pdf.type1_font(font)
        .base_font(Name(b"Courier"))
        .encoding_predefined(Name(b"WinAnsiEncoding"));
    let mut next = 4;
    let mut page_ids = Vec::new();
    for page_lines in lines.chunks(per_page) {
        let (page_id, content_id) = (Ref::new(next), Ref::new(next + 1));
        next += 2;
        let mut content = Content::new();
        for (i, l) in page_lines.iter().enumerate() {
            if l.is_empty() {
                continue;
            }
            let y = H - MARGIN - SIZE - i as f32 * LEAD;
            content.begin_text();
            content.set_font(Name(b"F1"), SIZE);
            content.set_text_matrix([1.0, 0.0, 0.0, 1.0, MARGIN, y]);
            content.show(pdf_writer::Str(l));
            content.end_text();
        }
        let raw = content.finish();
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
        pdf.stream(content_id, &packed)
            .filter(pdf_writer::Filter::FlateDecode);
        let mut page = pdf.page(page_id);
        page.media_box(PdfRect::new(0.0, 0.0, W, H));
        page.parent(tree);
        page.contents(content_id);
        page.resources().fonts().pair(Name(b"F1"), font);
        page.finish();
        page_ids.push(page_id);
    }
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);
    pdf.finish()
}

/// Lit un fichier texte (UTF-8, UTF-16 avec BOM, sinon Windows-1252 approché).
pub fn read_text(data: &[u8]) -> String {
    if let Some(rest) = data.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = data.strip_prefix(b"\xFF\xFE") {
        let w: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&w);
    }
    if let Some(rest) = data.strip_prefix(b"\xFE\xFF") {
        let w: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&w);
    }
    match std::str::from_utf8(data) {
        Ok(s) => s.to_owned(),
        // Ancien fichier Windows (ANSI) : Latin-1 couvre les accents français.
        Err(_) => data.iter().map(|&b| cp1252(b)).collect(),
    }
}

/// Octet Windows-1252 → caractère.
pub fn cp1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9F => HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// Le contenu ressemble-t-il à du texte ? (refuse les fichiers binaires
/// portant une extension de texte). Les 64 premiers Ko sont examinés.
pub fn looks_like_text(data: &[u8]) -> bool {
    if data.starts_with(b"\xFF\xFE") || data.starts_with(b"\xFE\xFF") {
        return true;
    }
    let head = &data[..data.len().min(64 << 10)];
    let bad = head
        .iter()
        .filter(|&&b| {
            b == 0 || (b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0C | 0x1A | 0x1B))
        })
        .count();
    bad * 100 <= head.len()
}

#[cfg(test)]
mod text_tests {
    use super::*;

    #[test]
    fn texte_vers_pdf() {
        let long = "é".repeat(200);
        let text = format!("Bonjour €\n\n{long}\n{}", "ligne\n".repeat(150));
        let pdf = text_to_pdf(&text);
        assert!(pdf.starts_with(b"%PDF"));
        let doc = Document::open_bytes(pdf).unwrap();
        assert_eq!(doc.page_count(), 3);
        assert!(doc.extract_text().contains("Bonjour"));
        assert_eq!(read_text(b"\xEF\xBB\xBFa\xC3\xA9"), "aé");
        assert_eq!(read_text(b"caf\xE9"), "café");
    }
}
