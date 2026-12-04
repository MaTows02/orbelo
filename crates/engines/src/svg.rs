//! SVG → image matricielle (resvg, Rust pur). Il s'agit d'une **rastérisation**
//! d'un dessin vectoriel, à ne pas confondre avec la vectorisation d'une photo.

use crate::{Error, Result};
use image::{DynamicImage, RgbaImage};
use resvg::{tiny_skia, usvg};
use std::path::Path;

/// Taille maximale d'un SVG source (les SVG sont du texte ; au-delà, refus).
const MAX_SVG_BYTES: u64 = 64 << 20;
/// Le plus grand côté rendu vise au moins cette taille (les SVG déclarent
/// souvent 24 ou 48 px, inutilisables tels quels).
const MIN_LONG_SIDE: f32 = 1024.0;
const MAX_LONG_SIDE: f32 = 8192.0;

pub fn render(path: &Path) -> Result<DynamicImage> {
    if std::fs::metadata(path)?.len() > MAX_SVG_BYTES {
        return Err(Error("SVG trop volumineux".into()));
    }
    let data = std::fs::read(path)?;
    let mut opt = usvg::Options {
        resources_dir: path.parent().map(|p| p.to_path_buf()),
        ..Default::default()
    };
    // Les polices ne sont chargées que pour cette tâche, puis libérées.
    opt.fontdb_mut().load_system_fonts();
    let tree =
        usvg::Tree::from_data(&data, &opt).map_err(|e| Error(format!("SVG illisible : {e}")))?;
    let size = tree.size();
    let long = size.width().max(size.height()).max(1.0);
    let scale = (MIN_LONG_SIDE.max(long).min(MAX_LONG_SIDE)) / long;
    let w = (size.width() * scale).round().max(1.0) as u32;
    let h = (size.height() * scale).round().max(1.0) as u32;
    let mut pixmap =
        tiny_skia::Pixmap::new(w, h).ok_or_else(|| Error("dimensions SVG invalides".into()))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia travaille en alpha prémultiplié : on revient à l'alpha droit.
    let mut raw = Vec::with_capacity((w * h * 4) as usize);
    for p in pixmap.pixels() {
        let c = p.demultiply();
        raw.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    let img =
        RgbaImage::from_raw(w, h, raw).ok_or_else(|| Error("tampon SVG incohérent".into()))?;
    Ok(DynamicImage::ImageRgba8(img))
}
