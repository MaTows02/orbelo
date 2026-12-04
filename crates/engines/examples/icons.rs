//! Génère les icônes d'Orbelo à partir des SVG de `assets/` (rendu vectoriel à
//! chaque taille, pas de réduction d'une grande image) :
//! `cargo run --release -p engines --example icons -- assets`.

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::{ExtendedColorType, RgbaImage};
use resvg::{tiny_skia, usvg};
use std::path::Path;

fn render(svg: &Path, size: u32) -> RgbaImage {
    let data = std::fs::read(svg).expect("SVG lisible");
    let tree = usvg::Tree::from_data(&data, &usvg::Options::default()).expect("SVG valide");
    let mut pm = tiny_skia::Pixmap::new(size, size).expect("taille valide");
    let k = size as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(k, k),
        &mut pm.as_mut(),
    );
    let mut raw = Vec::with_capacity((size * size * 4) as usize);
    for p in pm.pixels() {
        let c = p.demultiply();
        raw.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    RgbaImage::from_raw(size, size, raw).expect("tampon cohérent")
}

fn ico(svg: &Path, sizes: &[u32], out: &Path) {
    let frames: Vec<IcoFrame> = sizes
        .iter()
        .map(|&s| {
            let img = render(svg, s);
            IcoFrame::as_png(img.as_raw(), s, s, ExtendedColorType::Rgba8).expect("PNG")
        })
        .collect();
    let f = std::fs::File::create(out).expect("ICO inscriptible");
    IcoEncoder::new(f).encode_images(&frames).expect("ICO");
    println!("{} ({sizes:?})", out.display());
}

fn png(svg: &Path, size: u32, out: &Path) {
    render(svg, size).save(out).expect("PNG");
    println!("{}", out.display());
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "assets".into());
    let d = Path::new(&dir);
    let app = d.join("orbelo-app.svg");
    ico(
        &app,
        &[16, 20, 24, 32, 40, 48, 64, 96, 128, 256],
        &d.join("orbelo.ico"),
    );
    png(&app, 1024, &d.join("orbelo-app-1024.png"));
    png(
        &d.join("orbelo-light.svg"),
        1024,
        &d.join("orbelo-light-1024.png"),
    );
    png(
        &d.join("orbelo-dark.svg"),
        1024,
        &d.join("orbelo-dark-1024.png"),
    );
    for t in ["tray-light", "tray-dark"] {
        ico(
            &d.join(format!("{t}.svg")),
            &[16, 20, 24, 32, 40, 48, 64],
            &d.join(format!("{t}.ico")),
        );
    }
}
