//! Moteur d'images matricielles (crate `image`, décodeurs et encodeurs en Rust pur).

use crate::format::Format;
use crate::{Error, Result};
use image::codecs::avif::AvifEncoder;
use image::codecs::bmp::BmpEncoder;
use image::codecs::gif::GifEncoder;
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::codecs::tiff::TiffEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType as Resize;
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader, Limits, RgbaImage,
};
use std::borrow::Cow;
use std::io::{BufRead, Seek, Write};
use std::path::Path;

/// Côté maximal accepté à la lecture (protège contre les « bombes » d'image).
pub const MAX_SIDE: u32 = 30_000;
/// Mémoire maximale allouée par décodage.
pub const MAX_ALLOC: u64 = 1 << 30;

/// Qualité JPEG par défaut des conversions (visuellement sans perte).
pub const JPEG_QUALITY: u8 = 90;
/// Qualité JPEG de l'action « Compresser ».
pub const JPEG_COMPRESS_QUALITY: u8 = 80;
/// AVIF : qualité et vitesse de l'encodeur rav1e (1 = lent/meilleur, 10 = rapide).
pub const AVIF_QUALITY: u8 = 75;
pub const AVIF_SPEED: u8 = 7;

/// Niveau de compression PNG.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PngLevel {
    /// Le plus rapide, fichiers un peu plus gros.
    Fast,
    /// Bon compromis (par défaut des conversions).
    #[default]
    Balanced,
    /// Fichiers les plus petits, plus lent (toujours utilisé par « Compresser »).
    Max,
}

/// Réglages des encodeurs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encode {
    pub jpeg_quality: u8,
    pub png: PngLevel,
    pub avif_quality: u8,
}

impl Default for Encode {
    fn default() -> Self {
        Encode {
            jpeg_quality: JPEG_QUALITY,
            png: PngLevel::Balanced,
            avif_quality: AVIF_QUALITY,
        }
    }
}

impl Encode {
    /// Réglages de l'action « Compresser » : JPEG 80, PNG compression maximale.
    pub fn compress() -> Self {
        Encode {
            jpeg_quality: JPEG_COMPRESS_QUALITY,
            png: PngLevel::Max,
            avif_quality: AVIF_QUALITY,
        }
    }
}

pub(crate) fn limits() -> Limits {
    let mut l = Limits::default();
    l.max_image_width = Some(MAX_SIDE);
    l.max_image_height = Some(MAX_SIDE);
    l.max_alloc = Some(MAX_ALLOC);
    l
}

/// Image décodée et ses métadonnées utiles à la réécriture.
pub struct Decoded {
    pub image: DynamicImage,
    /// Profil colorimétrique ICC d'origine, recopié quand l'encodeur le permet.
    pub icc: Option<Vec<u8>>,
}

/// Décode une image en vérifiant son **contenu** (pas seulement l'extension),
/// applique l'orientation EXIF et conserve le profil ICC.
pub fn load(path: &Path) -> Result<Decoded> {
    if Format::from_path(path) == Some(Format::Jxl) {
        return load_jxl(path);
    }
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    if reader.format().is_none() {
        // Formats sans signature : TGA, et CUR (curseur, structure d'ICO).
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "tga" => reader.set_format(image::ImageFormat::Tga),
            "cur" => reader.set_format(image::ImageFormat::Ico),
            _ => {}
        }
    }
    reader.limits(limits());
    load_reader(reader)
}

/// JPEG XL (jxl-oxide, Rust pur).
fn load_jxl(path: &Path) -> Result<Decoded> {
    let f = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut decoder = jxl_oxide::integration::JxlDecoder::new(f)?;
    let (w, h) = decoder.dimensions();
    if w > MAX_SIDE || h > MAX_SIDE || (w as u64 * h as u64 * 16) > MAX_ALLOC {
        return Err(Error(
            "image trop grande pour être traitée en sécurité".into(),
        ));
    }
    let icc = decoder.icc_profile().ok().flatten();
    let image = DynamicImage::from_decoder(decoder)?;
    Ok(Decoded { image, icc })
}

pub fn load_reader<R: BufRead + Seek>(reader: ImageReader<R>) -> Result<Decoded> {
    if reader.format().is_none() {
        return Err(Error(
            "contenu non reconnu comme une image prise en charge".into(),
        ));
    }
    let mut decoder = reader.into_decoder()?;
    let icc = decoder.icc_profile().ok().flatten();
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder)?;
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
    Ok(Decoded { image, icc })
}

/// Aplatit la transparence sur fond blanc (formats sans alpha : JPEG).
/// Une image déjà en RVB 8 bits est empruntée telle quelle, sans copie.
pub fn flatten_on_white(img: &DynamicImage) -> Cow<'_, image::RgbImage> {
    if let DynamicImage::ImageRgb8(rgb) = img {
        return Cow::Borrowed(rgb);
    }
    if !img.color().has_alpha() {
        return Cow::Owned(img.to_rgb8());
    }
    let rgba = rgba8(img);
    let (w, h) = rgba.dimensions();
    let mut out = image::RgbImage::new(w, h);
    for (dst, src) in out.pixels_mut().zip(rgba.pixels()) {
        let a = src[3] as u32;
        for c in 0..3 {
            dst[c] = ((src[c] as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        }
    }
    Cow::Owned(out)
}

/// RVBA 8 bits, emprunté quand l'image l'est déjà.
fn rgba8(img: &DynamicImage) -> Cow<'_, RgbaImage> {
    match img {
        DynamicImage::ImageRgba8(i) => Cow::Borrowed(i),
        _ => Cow::Owned(img.to_rgba8()),
    }
}

fn png_level(l: PngLevel) -> CompressionType {
    match l {
        PngLevel::Fast => CompressionType::Fast,
        PngLevel::Balanced => CompressionType::Default,
        PngLevel::Max => CompressionType::Best,
    }
}

/// Image ramenée à 8 bits par canal, en conservant ou non l'alpha.
/// Empruntée (aucune copie) quand elle l'est déjà.
fn to_8bit(img: &DynamicImage) -> Cow<'_, DynamicImage> {
    match img {
        DynamicImage::ImageLuma8(_)
        | DynamicImage::ImageLumaA8(_)
        | DynamicImage::ImageRgb8(_)
        | DynamicImage::ImageRgba8(_) => Cow::Borrowed(img),
        _ if img.color().has_alpha() => Cow::Owned(DynamicImage::ImageRgba8(img.to_rgba8())),
        _ => Cow::Owned(DynamicImage::ImageRgb8(img.to_rgb8())),
    }
}

/// Encode `img` au format `fmt` dans `w`.
pub fn save<W: Write + Seek>(
    img: &DynamicImage,
    icc: Option<&[u8]>,
    fmt: Format,
    enc: &Encode,
    w: &mut W,
) -> Result<()> {
    let jpeg_quality = enc.jpeg_quality.clamp(1, 100);
    // Images en virgule flottante (HDR, EXR) : ramenées à 16 bits (valeurs
    // au-delà du blanc écrêtées) ; aucun encodeur courant ne les accepte.
    let img: Cow<'_, DynamicImage> = match img {
        DynamicImage::ImageRgb32F(_) => Cow::Owned(DynamicImage::ImageRgb16(img.to_rgb16())),
        DynamicImage::ImageRgba32F(_) => Cow::Owned(DynamicImage::ImageRgba16(img.to_rgba16())),
        _ => Cow::Borrowed(img),
    };
    let img: &DynamicImage = &img;
    match fmt {
        Format::Jpeg => {
            let rgb = flatten_on_white(img);
            let mut enc = JpegEncoder::new_with_quality(&mut *w, jpeg_quality);
            if let Some(p) = icc {
                let _ = enc.set_icc_profile(p.to_vec());
            }
            enc.write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                ExtendedColorType::Rgb8,
            )?;
        }
        Format::Png => {
            // PNG accepte 16 bits : on garde la profondeur d'origine.
            let mut enc =
                PngEncoder::new_with_quality(&mut *w, png_level(enc.png), FilterType::Adaptive);
            if let Some(p) = icc {
                let _ = enc.set_icc_profile(p.to_vec());
            }
            img.write_with_encoder(enc)?;
        }
        Format::Webp => {
            // L'encodeur WebP en Rust pur est sans perte uniquement.
            let i = to_8bit(img);
            let i = if matches!(
                *i,
                DynamicImage::ImageLuma8(_) | DynamicImage::ImageLumaA8(_)
            ) {
                Cow::Owned(DynamicImage::ImageRgba8(i.to_rgba8()))
            } else {
                i
            };
            i.write_with_encoder(WebPEncoder::new_lossless(&mut *w))?;
        }
        Format::Avif => {
            // RVB ou RVBA 8 bits selon la présence d'alpha : pas de plan alpha
            // inutile à encoder, et aucune copie si l'image l'est déjà.
            let i = to_8bit(img);
            let i = match *i {
                DynamicImage::ImageLuma8(_) => Cow::Owned(DynamicImage::ImageRgb8(i.to_rgb8())),
                DynamicImage::ImageLumaA8(_) => Cow::Owned(DynamicImage::ImageRgba8(i.to_rgba8())),
                _ => i,
            };
            i.write_with_encoder(AvifEncoder::new_with_speed_quality(
                &mut *w,
                AVIF_SPEED,
                enc.avif_quality.clamp(1, 100),
            ))?;
        }
        Format::Tiff => {
            let i = to_8bit(img);
            let mut enc = TiffEncoder::new(&mut *w);
            if let Some(p) = icc {
                let _ = enc.set_icc_profile(p.to_vec());
            }
            i.write_with_encoder(enc)?;
        }
        Format::Bmp => {
            let i = to_8bit(img);
            let i = if i.color().has_alpha() || matches!(*i, DynamicImage::ImageRgb8(_)) {
                i
            } else {
                Cow::Owned(DynamicImage::ImageRgb8(i.to_rgb8()))
            };
            i.write_with_encoder(BmpEncoder::new(&mut *w))?;
        }
        Format::Gif => {
            let rgba = rgba8(img);
            let mut enc = GifEncoder::new_with_speed(&mut *w, 10);
            enc.encode(
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                ExtendedColorType::Rgba8,
            )?;
        }
        Format::Ico => write_ico(img, w)?,
        other => {
            return Err(Error(format!(
                "{} n'est pas un format d'image enregistrable",
                other.label()
            )));
        }
    }
    Ok(())
}

/// Icône Windows multi-résolution (256, 128, 64, 48, 32, 24, 16 px),
/// chaque taille ne dépassant pas l'original ; image carrée centrée.
fn write_ico<W: Write>(img: &DynamicImage, w: &mut W) -> Result<()> {
    let square = pad_square(img);
    let side = square.width();
    let mut frames = Vec::new();
    for s in [256u32, 128, 64, 48, 32, 24, 16] {
        if s > side && s != 16 {
            continue;
        }
        let small = image::imageops::resize(&*square, s, s, Resize::Lanczos3);
        frames.push(IcoFrame::as_png(
            small.as_raw(),
            s,
            s,
            ExtendedColorType::Rgba8,
        )?);
    }
    IcoEncoder::new(w).encode_images(&frames)?;
    Ok(())
}

fn pad_square(img: &DynamicImage) -> Cow<'_, RgbaImage> {
    let rgba = rgba8(img);
    let (w, h) = rgba.dimensions();
    if w == h {
        return rgba;
    }
    let side = w.max(h);
    let mut out = RgbaImage::new(side, side);
    image::imageops::overlay(
        &mut out,
        &*rgba,
        ((side - w) / 2) as i64,
        ((side - h) / 2) as i64,
    );
    Cow::Owned(out)
}
