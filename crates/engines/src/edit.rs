//! Opérations d'édition (phase 4), indépendantes de l'interface.
//!
//! Les éditeurs natifs (recadrage, arrière-plan…) ne font que choisir des
//! paramètres sur un aperçu réduit ; l'opération finale est appliquée ici, sur
//! l'image en pleine résolution, puis écrite dans un **nouveau** fichier.

use crate::annotate::{self, Mark};
use crate::format::Format;
use crate::raster;
use crate::{Error, Result};
use fileops::Pending;
use image::imageops::{self, FilterType};
use image::{DynamicImage, GenericImageView, GrayImage, ImageBuffer, Pixel, Rgba, RgbaImage};
use resvg::tiny_skia::{
    self, FillRule, GradientStop, LinearGradient, Mask, Paint, PathBuilder, Pixmap, PixmapPaint,
    Point, Shader, SpreadMode, Transform,
};
use std::path::{Path, PathBuf};

/// Rectangle en pixels de l'image source (pleine résolution).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl PixelRect {
    /// Rectangle entier couvrant les deux points `a` et `b` (dans n'importe
    /// quel ordre, coordonnées image fractionnaires), borné à l'image `full`
    /// et d'au moins 1 × 1 pixel.
    pub fn between(a: (f32, f32), b: (f32, f32), full: (u32, u32)) -> PixelRect {
        let (fw, fh) = (full.0.max(1), full.1.max(1));
        let lo = |p: f32, q: f32, m: u32| (p.min(q).max(0.0).floor() as u32).min(m - 1);
        let hi = |p: f32, q: f32, m: u32| (p.max(q).min(m as f32).ceil() as u32).min(m);
        let (x, y) = (lo(a.0, b.0, fw), lo(a.1, b.1, fh));
        PixelRect {
            x,
            y,
            w: hi(a.0, b.0, fw).saturating_sub(x).max(1),
            h: hi(a.1, b.1, fh).saturating_sub(y).max(1),
        }
    }
}

/// Couleur RVBA 8 bits (alpha droit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub [u8; 4]);

/// Remplissage d'arrière-plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fill {
    Solid(Color),
    /// Dégradé linéaire ; angle en degrés (0 = de gauche à droite, 90 = de haut en bas).
    Linear {
        from: Color,
        to: Color,
        angle: f32,
    },
}

/// Paramètres de l'éditeur « Arrière-plan ».
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Background {
    pub fill: Fill,
    /// Marge autour du contenu, en fraction du plus grand côté du contenu (0,0 à 0,5).
    pub padding: f32,
    /// Rayon des coins du contenu, en fraction du plus petit côté (0,0 à 0,5).
    pub radius: f32,
    /// Ombre portée : intensité 0..1 (0 = aucune), flou et décalage vertical
    /// en fraction du plus grand côté du contenu.
    pub shadow: f32,
    pub shadow_blur: f32,
    pub shadow_offset: f32,
    /// Ratio du canevas final (largeur, hauteur) ; `None` = automatique.
    pub ratio: Option<(u32, u32)>,
}

impl Default for Background {
    fn default() -> Self {
        Background {
            fill: PRESETS[0].1,
            padding: 0.08,
            radius: 0.03,
            shadow: 0.35,
            shadow_blur: 0.03,
            shadow_offset: 0.012,
            ratio: None,
        }
    }
}

/// Fonds prédéfinis, sobres (aucun cyan fluo ni violet électrique).
pub const PRESETS: &[(&str, Fill)] = &[
    (
        "Sable",
        Fill::Linear {
            from: Color([0xF3, 0xE7, 0xD3, 255]),
            to: Color([0xE2, 0xC9, 0xA6, 255]),
            angle: 135.0,
        },
    ),
    (
        "Ardoise",
        Fill::Linear {
            from: Color([0x3A, 0x41, 0x4C, 255]),
            to: Color([0x1F, 0x24, 0x2B, 255]),
            angle: 135.0,
        },
    ),
    (
        "Sauge",
        Fill::Linear {
            from: Color([0xDC, 0xE5, 0xD8, 255]),
            to: Color([0xA9, 0xBE, 0xA4, 255]),
            angle: 135.0,
        },
    ),
    (
        "Brique",
        Fill::Linear {
            from: Color([0xE8, 0xB4, 0x9A, 255]),
            to: Color([0xB8, 0x6B, 0x52, 255]),
            angle: 135.0,
        },
    ),
    (
        "Encre",
        Fill::Linear {
            from: Color([0x2C, 0x3E, 0x5C, 255]),
            to: Color([0x14, 0x1C, 0x2B, 255]),
            angle: 160.0,
        },
    ),
    ("Papier", Fill::Solid(Color([0xF7, 0xF6, 0xF2, 255]))),
    ("Blanc", Fill::Solid(Color([255, 255, 255, 255]))),
    ("Noir", Fill::Solid(Color([0x11, 0x11, 0x11, 255]))),
];

/// Ratios proposés par les éditeurs.
pub const RATIOS: &[(&str, Option<(u32, u32)>)] = &[
    ("Libre", None),
    ("1:1", Some((1, 1))),
    ("16:9", Some((16, 9))),
    ("9:16", Some((9, 16))),
    ("4:3", Some((4, 3))),
    ("3:4", Some((3, 4))),
    ("4:5", Some((4, 5))),
];

/// Plus grand rectangle de ratio `r`, centré dans une image `w × h`.
pub fn centered_ratio(w: u32, h: u32, r: (u32, u32)) -> PixelRect {
    let (rw, rh) = (r.0.max(1) as u64, r.1.max(1) as u64);
    let (w64, h64) = (w as u64, h as u64);
    let (cw, ch) = if w64 * rh > h64 * rw {
        ((h64 * rw / rh) as u32, h)
    } else {
        (w, (w64 * rh / rw) as u32)
    };
    PixelRect {
        x: (w - cw) / 2,
        y: (h - ch) / 2,
        w: cw.max(1),
        h: ch.max(1),
    }
}

pub fn crop(img: &DynamicImage, r: PixelRect) -> Result<DynamicImage> {
    let (w, h) = img.dimensions();
    if r.w == 0 || r.h == 0 || r.x >= w || r.y >= h || r.x + r.w > w || r.y + r.h > h {
        return Err(Error("zone de recadrage hors de l'image".into()));
    }
    Ok(img.crop_imm(r.x, r.y, r.w, r.h))
}

/// Algorithmes de redimensionnement proposés.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// Pixels nets (captures d'écran, pixel art).
    Nearest,
    Bilinear,
    /// Meilleure qualité pour les photos (par défaut).
    Lanczos,
}

/// Nombre maximal de pixels d'une image produite (1 Gio en RVBA 8 bits).
pub const MAX_PIXELS: u64 = raster::MAX_ALLOC / 4;

/// Les dimensions `w × h` peuvent-elles être produites sans risque mémoire ?
pub fn size_ok(w: u32, h: u32) -> bool {
    w > 0
        && h > 0
        && w <= raster::MAX_SIDE
        && h <= raster::MAX_SIDE
        && w as u64 * h as u64 <= MAX_PIXELS
}

pub fn resize(img: &DynamicImage, w: u32, h: u32, f: Filter) -> Result<DynamicImage> {
    if !size_ok(w, h) {
        return Err(Error(
            "dimensions demandées invalides ou trop grandes".into(),
        ));
    }
    // Images 8 bits (le cas courant) : fast_image_resize, en entiers et SIMD,
    // tampon intermédiaire en 8 bits et alpha prémultiplié (pas de franges).
    // Autres profondeurs : crate `image` (intermédiaire en flottants).
    use fast_image_resize as fr;
    let (pt, data) = match img {
        DynamicImage::ImageLuma8(b) => (fr::PixelType::U8, b.as_raw()),
        DynamicImage::ImageLumaA8(b) => (fr::PixelType::U8x2, b.as_raw()),
        DynamicImage::ImageRgb8(b) => (fr::PixelType::U8x3, b.as_raw()),
        DynamicImage::ImageRgba8(b) => (fr::PixelType::U8x4, b.as_raw()),
        _ => {
            let ft = match f {
                Filter::Nearest => FilterType::Nearest,
                Filter::Bilinear => FilterType::Triangle,
                Filter::Lanczos => FilterType::Lanczos3,
            };
            return Ok(img.resize_exact(w, h, ft));
        }
    };
    let alg = match f {
        Filter::Nearest => fr::ResizeAlg::Nearest,
        Filter::Bilinear => fr::ResizeAlg::Convolution(fr::FilterType::Bilinear),
        Filter::Lanczos => fr::ResizeAlg::Convolution(fr::FilterType::Lanczos3),
    };
    let fail = |e: &dyn std::fmt::Display| Error(format!("redimensionnement impossible : {e}"));
    let src =
        fr::images::ImageRef::new(img.width(), img.height(), data, pt).map_err(|e| fail(&e))?;
    let mut dst = fr::images::Image::new(w, h, pt);
    fr::Resizer::new()
        .resize(&src, &mut dst, &fr::ResizeOptions::new().resize_alg(alg))
        .map_err(|e| fail(&e))?;
    let buf = dst.into_vec();
    let out = match pt {
        fr::PixelType::U8 => image::GrayImage::from_raw(w, h, buf).map(DynamicImage::ImageLuma8),
        fr::PixelType::U8x2 => {
            image::GrayAlphaImage::from_raw(w, h, buf).map(DynamicImage::ImageLumaA8)
        }
        fr::PixelType::U8x3 => image::RgbImage::from_raw(w, h, buf).map(DynamicImage::ImageRgb8),
        _ => RgbaImage::from_raw(w, h, buf).map(DynamicImage::ImageRgba8),
    };
    out.ok_or_else(|| Error("redimensionnement impossible : tampon incohérent".into()))
}

/// Rotation par quarts de tour (sens horaire) et symétries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Cw90,
    Cw180,
    Cw270,
    FlipH,
    FlipV,
}

pub fn turn(img: &DynamicImage, t: Turn) -> DynamicImage {
    match t {
        Turn::Cw90 => img.rotate90(),
        Turn::Cw180 => img.rotate180(),
        Turn::Cw270 => img.rotate270(),
        Turn::FlipH => img.fliph(),
        Turn::FlipV => img.flipv(),
    }
}

/// Réglages de l'éditeur rapide. Valeurs neutres = 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adjust {
    /// -1..1
    pub brightness: f32,
    /// -1..1
    pub contrast: f32,
    /// -1..1 (-1 = noir et blanc)
    pub saturation: f32,
    /// 0..1
    pub sharpen: f32,
}

pub fn adjust(img: &DynamicImage, a: Adjust) -> DynamicImage {
    let mut rgba = img.to_rgba8();
    let b = a.brightness.clamp(-1.0, 1.0) * 255.0 * 0.5;
    let c = 1.0 + a.contrast.clamp(-1.0, 1.0);
    let s = 1.0 + a.saturation.clamp(-1.0, 1.0);
    for p in rgba.pixels_mut() {
        let [r, g, bl, al] = p.0;
        let (r, g, bl) = (r as f32, g as f32, bl as f32);
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * bl;
        let f = |v: f32| -> u8 {
            let v = l + (v - l) * s; // saturation autour de la luminance
            let v = (v - 128.0) * c + 128.0 + b; // contraste puis luminosité
            v.round().clamp(0.0, 255.0) as u8
        };
        *p = Rgba([f(r), f(g), f(bl), al]);
    }
    let out = DynamicImage::ImageRgba8(rgba);
    if a.sharpen > 0.0 {
        DynamicImage::ImageRgba8(imageops::unsharpen(&out, 1.0 + 1.5 * a.sharpen, 2))
    } else {
        out
    }
}

/// Mode d'anonymisation. Le résultat est **irréversible** : les pixels
/// d'origine sont remplacés avant l'encodage, il n'existe aucun calque.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Redact {
    /// Masque opaque noir.
    Opaque,
    /// Pixellisation par blocs de `n` pixels.
    Pixelate(u32),
    /// Flou fort (rayon en pixels).
    Blur(u32),
}

/// Anonymise une copie de `img` (aperçu des éditeurs).
pub fn redact(img: &DynamicImage, zones: &[PixelRect], mode: Redact) -> DynamicImage {
    redact_owned(img.clone(), zones, mode)
}

/// Anonymise `img` sur place : aucune copie de l'image entière (export en
/// pleine résolution). RVB et RVBA sont traités dans leur format d'origine.
pub fn redact_owned(img: DynamicImage, zones: &[PixelRect], mode: Redact) -> DynamicImage {
    match img {
        DynamicImage::ImageRgb8(mut b) => {
            redact_buffer(&mut b, zones, mode);
            DynamicImage::ImageRgb8(b)
        }
        DynamicImage::ImageRgba8(mut b) => {
            redact_buffer(&mut b, zones, mode);
            DynamicImage::ImageRgba8(b)
        }
        other if other.color().has_alpha() => {
            redact_owned(DynamicImage::ImageRgba8(other.to_rgba8()), zones, mode)
        }
        other => redact_owned(DynamicImage::ImageRgb8(other.to_rgb8()), zones, mode),
    }
}

fn redact_buffer<P>(img: &mut ImageBuffer<P, Vec<u8>>, zones: &[PixelRect], mode: Redact)
where
    P: Pixel<Subpixel = u8> + 'static,
{
    let (w, h) = img.dimensions();
    for z in zones {
        let x1 = (z.x + z.w).min(w);
        let y1 = (z.y + z.h).min(h);
        if z.x >= x1 || z.y >= y1 {
            continue;
        }
        match mode {
            Redact::Opaque => {
                // Noir opaque, quel que soit le nombre de canaux.
                let mut black = *img.get_pixel(z.x, z.y);
                black.apply_with_alpha(|_| 0, |_| 255);
                for y in z.y..y1 {
                    for x in z.x..x1 {
                        img.put_pixel(x, y, black);
                    }
                }
            }
            Redact::Pixelate(n) => {
                let n = n.max(4);
                let ch = P::CHANNEL_COUNT as usize;
                let mut by = z.y;
                while by < y1 {
                    let mut bx = z.x;
                    let bh = n.min(y1 - by);
                    while bx < x1 {
                        let bw = n.min(x1 - bx);
                        let mut acc = [0u64; 4];
                        for y in by..by + bh {
                            for x in bx..bx + bw {
                                for (a, v) in acc.iter_mut().zip(img.get_pixel(x, y).channels()) {
                                    *a += *v as u64;
                                }
                            }
                        }
                        let cnt = (bw * bh) as u64;
                        let mut avg = *img.get_pixel(bx, by);
                        for (v, a) in avg.channels_mut().iter_mut().zip(acc).take(ch) {
                            *v = (a / cnt) as u8;
                        }
                        for y in by..by + bh {
                            for x in bx..bx + bw {
                                img.put_pixel(x, y, avg);
                            }
                        }
                        bx += bw;
                    }
                    by += bh;
                }
            }
            Redact::Blur(r) => {
                // Flou appliqué à une version très réduite puis agrandie : aucun
                // détail fin ne survit (un flou léger peut parfois être inversé).
                let sub = imageops::crop_imm(&*img, z.x, z.y, x1 - z.x, y1 - z.y).to_image();
                let k = (r.max(8)) as f32;
                let sw = ((sub.width() as f32 / k).ceil() as u32).max(1);
                let sh = ((sub.height() as f32 / k).ceil() as u32).max(1);
                let tiny = imageops::resize(&sub, sw, sh, FilterType::Triangle);
                let tiny = imageops::fast_blur(&tiny, 1.0);
                let back = imageops::resize(&tiny, sub.width(), sub.height(), FilterType::Triangle);
                imageops::replace(img, &back, z.x as i64, z.y as i64);
            }
        }
    }
}

// ---- Arrière-plan -------------------------------------------------------------

pub(crate) fn premultiply(img: &RgbaImage) -> Option<Pixmap> {
    let (w, h) = img.dimensions();
    let mut data = img.as_raw().clone();
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        for c in px.iter_mut().take(3) {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(w, h)?)
}

pub(crate) fn unpremultiply(p: Pixmap) -> RgbaImage {
    let (w, h) = (p.width(), p.height());
    let mut data = p.take();
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in px.iter_mut().take(3) {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    RgbaImage::from_raw(w, h, data).expect("taille cohérente")
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut pb = PathBuilder::new();
    if r < 0.5 {
        pb.push_rect(tiny_skia::Rect::from_xywh(x, y, w, h)?);
        return pb.finish();
    }
    // Arcs approchés par des cubiques (k = 0,5523).
    let k = 0.552_284_8 * r;
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn color(c: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(c.0[0], c.0[1], c.0[2], c.0[3])
}

/// Compose le contenu sur un arrière-plan (marges, coins arrondis, ombre).
pub fn compose_background(img: &DynamicImage, bg: &Background) -> Result<RgbaImage> {
    let content = img.to_rgba8();
    let (cw, ch) = content.dimensions();
    let long = cw.max(ch) as f32;
    let pad = (bg.padding.clamp(0.0, 0.5) * long).round();
    let mut w = cw as f32 + 2.0 * pad;
    let mut h = ch as f32 + 2.0 * pad;
    if let Some((rw, rh)) = bg.ratio {
        let target = rw.max(1) as f32 / rh.max(1) as f32;
        if w / h < target {
            w = (h * target).round();
        } else {
            h = (w / target).round();
        }
    }
    let (w, h) = (w as u32, h as u32);
    if w > raster::MAX_SIDE || h > raster::MAX_SIDE {
        return Err(Error("image finale trop grande".into()));
    }
    let mut canvas = Pixmap::new(w, h).ok_or_else(|| Error("dimensions invalides".into()))?;

    // 1. Fond.
    let mut paint = Paint {
        anti_alias: true,
        ..Default::default()
    };
    match bg.fill {
        Fill::Solid(c) => paint.set_color(color(c)),
        Fill::Linear { from, to, angle } => {
            let (s, c) = angle.to_radians().sin_cos();
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let half = 0.5 * ((w as f32 * c).abs() + (h as f32 * s).abs());
            let start = Point::from_xy(cx - c * half, cy - s * half);
            let end = Point::from_xy(cx + c * half, cy + s * half);
            paint.shader = LinearGradient::new(
                start,
                end,
                vec![
                    GradientStop::new(0.0, color(from)),
                    GradientStop::new(1.0, color(to)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            )
            .unwrap_or(Shader::SolidColor(color(from)));
        }
    }
    canvas.fill_rect(
        tiny_skia::Rect::from_xywh(0.0, 0.0, w as f32, h as f32).expect("non vide"),
        &paint,
        Transform::identity(),
        None,
    );

    let ox = ((w - cw) / 2) as f32;
    let oy = ((h - ch) / 2) as f32;
    let radius = bg.radius.clamp(0.0, 0.5) * cw.min(ch) as f32;
    let shape = rounded_rect(ox, oy, cw as f32, ch as f32, radius)
        .ok_or_else(|| Error("forme invalide".into()))?;

    // 2. Ombre portée : masque flouté à résolution réduite (rapide même en 8K).
    if bg.shadow > 0.0 {
        let blur = (bg.shadow_blur.max(0.0) * long).max(1.0);
        let offset = bg.shadow_offset * long;
        let mut m = Mask::new(w, h).ok_or_else(|| Error("dimensions invalides".into()))?;
        m.fill_path(
            &shape,
            FillRule::Winding,
            true,
            Transform::from_translate(0.0, offset),
        );
        let gray = GrayImage::from_raw(w, h, m.data().to_vec()).expect("taille cohérente");
        let k = (blur / 4.0).max(1.0);
        let (sw, sh) = (
            ((w as f32) / k).ceil().max(1.0) as u32,
            ((h as f32) / k).ceil().max(1.0) as u32,
        );
        let small = imageops::resize(&gray, sw, sh, FilterType::Triangle);
        let small = imageops::fast_blur(&small, (blur / k).max(0.5));
        let soft = imageops::resize(&small, w, h, FilterType::Triangle);
        let op = bg.shadow.clamp(0.0, 1.0);
        let mut sh_px = Pixmap::new(w, h).expect("dimensions vérifiées");
        for (dst, a) in sh_px.data_mut().chunks_exact_mut(4).zip(soft.as_raw()) {
            dst[3] = (*a as f32 * op).round() as u8; // noir prémultiplié : RVB = 0
        }
        canvas.draw_pixmap(
            0,
            0,
            sh_px.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    // 3. Contenu, coins arrondis anticrénelés.
    let src = premultiply(&content).ok_or_else(|| Error("image vide".into()))?;
    let mut mask = Mask::new(w, h).ok_or_else(|| Error("dimensions invalides".into()))?;
    mask.fill_path(&shape, FillRule::Winding, true, Transform::identity());
    canvas.draw_pixmap(
        ox as i32,
        oy as i32,
        src.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        Some(&mask),
    );

    Ok(unpremultiply(canvas))
}

// ---- Application d'une édition à un fichier -----------------------------------

/// Édition paramétrée, choisie dans un éditeur natif.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Crop(PixelRect),
    Background(Background),
    Resize { w: u32, h: u32, filter: Filter },
    Turn(Turn),
    Adjust(Adjust),
    Redact { zones: Vec<PixelRect>, mode: Redact },
    Annotate(Vec<Mark>),
}

impl Edit {
    /// Suffixe ajouté au nom (conventions du cahier des charges).
    pub fn suffix(&self) -> &'static str {
        match self {
            Edit::Crop(_) => "Cropped",
            Edit::Background(_) => "With Background",
            Edit::Resize { .. } => "Resized",
            Edit::Turn(_) => "Rotated",
            Edit::Adjust(_) => "Edited",
            Edit::Redact { .. } => "Redacted",
            Edit::Annotate(_) => "Annotated",
        }
    }
}

/// Applique `edit` à `input` (pleine résolution) et publie un nouveau fichier
/// dans le même dossier. L'arrière-plan est toujours exporté en PNG ; les
/// autres éditions gardent le format d'origine quand il est encodable.
pub fn apply(input: &Path, edit: &Edit) -> Result<PathBuf> {
    apply_with(input, edit, &crate::job::Output::default())
}

/// Comme [`apply`], avec les options d'écriture (qualité, dossier, nommage).
pub fn apply_with(input: &Path, edit: &Edit, o: &crate::job::Output) -> Result<PathBuf> {
    let src = Format::from_path(input).ok_or_else(|| Error("format non pris en charge".into()))?;
    let decoded = raster::load(input)?;
    let icc = decoded.icc;
    let img = decoded.image;
    // L'original est libéré dès que le résultat existe (avant l'encodage) :
    // le pic de mémoire ne cumule pas l'original, le résultat et l'encodeur.
    let out: DynamicImage = match edit {
        Edit::Crop(r) => crop(&img, *r)?,
        Edit::Background(bg) => DynamicImage::ImageRgba8(compose_background(&img, bg)?),
        Edit::Resize { w, h, filter } => resize(&img, *w, *h, *filter)?,
        Edit::Turn(t) => turn(&img, *t),
        Edit::Adjust(a) => adjust(&img, *a),
        Edit::Redact { zones, mode } => redact_owned(img, zones, *mode),
        Edit::Annotate(marks) => {
            if marks.is_empty() {
                return Err(Error("aucune annotation".into()));
            }
            // Polices chargées seulement s'il y a du texte, libérées à la fin.
            let fonts = if annotate::needs_fonts(marks) {
                annotate::Fonts::system()
            } else {
                annotate::Fonts::none()
            };
            DynamicImage::ImageRgba8(annotate::annotate(&img, marks, 1.0, &fonts))
        }
    };
    let dst = match edit {
        Edit::Background(_) => Format::Png,
        _ if src.is_raster_target() => src,
        _ => Format::Png,
    };
    let mut p = Pending::create(o.target(input, Some(edit.suffix()), None, dst.ext()))?;
    raster::save(&out, icc.as_deref(), dst, &o.encode(), p.writer())?;
    Ok(p.publish()?)
}

/// Aperçu réduit pour les éditeurs : l'image tient dans `max_w × max_h`.
/// Renvoie l'aperçu (RVBA) et le facteur aperçu → original.
pub fn preview(input: &Path, max_w: u32, max_h: u32) -> Result<(RgbaImage, f32, (u32, u32))> {
    let img = raster::load(input)?.image;
    let (w, h) = img.dimensions();
    let s = (max_w as f32 / w as f32)
        .min(max_h as f32 / h as f32)
        .min(1.0);
    let pv = if s < 1.0 {
        let small = resize(
            &img,
            ((w as f32 * s).round() as u32).max(1),
            ((h as f32 * s).round() as u32).max(1),
            Filter::Bilinear,
        )?;
        drop(img);
        small.into_rgba8()
    } else {
        img.into_rgba8()
    };
    let factor = w as f32 / pv.width() as f32;
    Ok((pv, factor, (w, h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_centre() {
        assert_eq!(
            centered_ratio(1920, 1080, (1, 1)),
            PixelRect {
                x: 420,
                y: 0,
                w: 1080,
                h: 1080
            }
        );
        assert_eq!(
            centered_ratio(1080, 1920, (16, 9)),
            PixelRect {
                x: 0,
                y: 656,
                w: 1080,
                h: 607
            }
        );
        let r = centered_ratio(1000, 1000, (4, 5));
        assert_eq!((r.w, r.h), (800, 1000));
    }

    #[test]
    fn redimensionnement_borne() {
        let img = DynamicImage::new_rgb8(40, 20);
        assert_eq!(
            resize(&img, 10, 5, Filter::Lanczos).unwrap().dimensions(),
            (10, 5)
        );
        assert!(resize(&img, 0, 5, Filter::Nearest).is_err());
        assert!(
            resize(&img, 30_000, 30_000, Filter::Nearest).is_err(),
            "3,6 Go refusés"
        );
        assert!(size_ok(16_000, 16_000) && !size_ok(20_000, 20_000));
    }

    #[test]
    fn zone_entre_deux_points() {
        let full = (100, 50);
        let r = |x, y, w, h| PixelRect { x, y, w, h };
        assert_eq!(
            PixelRect::between((10.4, 5.0), (20.2, 9.5), full),
            r(10, 5, 11, 5)
        );
        assert_eq!(
            PixelRect::between((20.2, 9.5), (10.4, 5.0), full),
            r(10, 5, 11, 5)
        );
        // Débordement : borné à l'image.
        assert_eq!(
            PixelRect::between((-30.0, -2.0), (500.0, 80.0), full),
            r(0, 0, 100, 50)
        );
        // Point unique ou hors image : au moins un pixel, toujours dans l'image.
        assert_eq!(
            PixelRect::between((7.0, 7.0), (7.0, 7.0), full),
            r(7, 7, 1, 1)
        );
        let z = PixelRect::between((150.0, 70.0), (160.0, 90.0), full);
        assert!(
            z.x + z.w <= 100 && z.y + z.h <= 50 && z.w >= 1 && z.h >= 1,
            "{z:?}"
        );
    }

    #[test]
    fn recadrage_borne() {
        let img = DynamicImage::new_rgb8(100, 50);
        assert_eq!(
            crop(
                &img,
                PixelRect {
                    x: 10,
                    y: 0,
                    w: 50,
                    h: 50
                }
            )
            .unwrap()
            .dimensions(),
            (50, 50)
        );
        assert!(crop(
            &img,
            PixelRect {
                x: 60,
                y: 0,
                w: 50,
                h: 50
            }
        )
        .is_err());
        assert!(crop(
            &img,
            PixelRect {
                x: 0,
                y: 0,
                w: 0,
                h: 10
            }
        )
        .is_err());
    }

    #[test]
    fn arriere_plan() {
        let img =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(400, 200, Rgba([200, 30, 30, 255])));
        let bg = Background {
            ratio: Some((1, 1)),
            fill: Fill::Solid(Color([10, 200, 10, 255])),
            ..Default::default()
        };
        let out = compose_background(&img, &bg).unwrap();
        let (w, h) = out.dimensions();
        assert_eq!(w, h, "ratio 1:1 respecté");
        assert_eq!(w, 400 + 2 * 32);
        assert_eq!(out.get_pixel(2, 2).0, [10, 200, 10, 255], "fond");
        assert_eq!(
            out.get_pixel(w / 2, h / 2).0,
            [200, 30, 30, 255],
            "contenu intact au centre"
        );
        // Coin du contenu arrondi : le pixel d'angle laisse voir le fond.
        let (ox, oy) = ((w - 400) / 2, (h - 200) / 2);
        let corner = out.get_pixel(ox, oy).0;
        assert!(corner[1] > 100, "coin arrondi, obtenu {corner:?}");
        // Ombre : sous le contenu, le fond est assombri.
        let below = out.get_pixel(w / 2, oy + 200 + 4).0;
        assert!(below[1] < 200, "ombre présente, obtenu {below:?}");
    }

    #[test]
    fn degrade() {
        let img = DynamicImage::new_rgba8(10, 10);
        let bg = Background {
            fill: Fill::Linear {
                from: Color([0, 0, 0, 255]),
                to: Color([255, 255, 255, 255]),
                angle: 0.0,
            },
            padding: 0.5,
            shadow: 0.0,
            ..Default::default()
        };
        let out = compose_background(&img, &bg).unwrap();
        assert!(out.get_pixel(0, 0)[0] < 40 && out.get_pixel(out.width() - 1, 0)[0] > 215);
    }

    #[test]
    fn anonymisation_irreversible() {
        let mut img = RgbaImage::new(64, 64);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = Rgba([(x * 4) as u8, (y * 4) as u8, ((x ^ y) * 4) as u8, 255]);
        }
        let img = DynamicImage::ImageRgba8(img);
        let z = PixelRect {
            x: 16,
            y: 16,
            w: 32,
            h: 32,
        };
        let o = redact(&img, &[z], Redact::Opaque).to_rgba8();
        assert_eq!(o.get_pixel(20, 20).0, [0, 0, 0, 255]);
        assert_eq!(
            o.get_pixel(5, 5),
            img.to_rgba8().get_pixel(5, 5),
            "hors zone intact"
        );
        let p = redact(&img, &[z], Redact::Pixelate(16)).to_rgba8();
        assert_eq!(p.get_pixel(16, 16), p.get_pixel(31, 31), "bloc uniforme");
        let b = redact(&img, &[z], Redact::Blur(16)).to_rgba8();
        let distinct: std::collections::HashSet<_> =
            (16..48).map(|x| b.get_pixel(x, 30).0).collect();
        assert!(distinct.len() < 32, "le détail ligne à ligne a disparu");
    }

    #[test]
    fn reglages_neutres_et_noir_blanc() {
        let img = DynamicImage::ImageRgba8(RgbaImage::from_pixel(4, 4, Rgba([200, 100, 50, 255])));
        assert_eq!(
            adjust(&img, Adjust::default()).to_rgba8().get_pixel(0, 0).0,
            [200, 100, 50, 255]
        );
        let g = adjust(
            &img,
            Adjust {
                saturation: -1.0,
                ..Default::default()
            },
        )
        .to_rgba8();
        let p = g.get_pixel(0, 0).0;
        assert!(p[0] == p[1] && p[1] == p[2], "{p:?}");
    }
}
