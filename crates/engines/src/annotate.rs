//! Annotations (phase 4) : flèches, cadres, surligneur, crayon, texte et
//! pastilles numérotées, dessinés en vectoriel directement dans les pixels de
//! l'image (tiny-skia ; texte mis en forme par usvg avec les polices du système).
//!
//! Les coordonnées sont celles de l'original. L'éditeur affiche un aperçu
//! réduit produit par la **même** fonction avec un facteur d'échelle : ce qui
//! est vu est ce qui sera écrit.

use crate::edit::{premultiply, unpremultiply, Color};
use image::{DynamicImage, RgbaImage};
use resvg::tiny_skia::{
    self, BlendMode, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};
use resvg::usvg;
use std::fmt::Write as _;
use std::sync::Arc;

/// Point en pixels de l'original.
pub type Pt = (f32, f32);

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Arrow {
        from: Pt,
        to: Pt,
    },
    Frame {
        a: Pt,
        b: Pt,
    },
    /// Surligneur : la couleur est multipliée avec l'image (le texte sombre reste lisible).
    Highlight {
        a: Pt,
        b: Pt,
    },
    Pen {
        points: Vec<Pt>,
    },
    /// Une ligne de texte ; `at` est le coin haut-gauche de la ligne.
    Text {
        at: Pt,
        text: String,
    },
    /// Pastille numérotée centrée sur `at`.
    Step {
        at: Pt,
        n: u32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub shape: Shape,
    pub color: Color,
    /// Épaisseur du trait en pixels de l'original ; fixe aussi la taille du
    /// texte et des pastilles.
    pub width: f32,
}

/// Bornes défensives (une édition vient de l'interface, mais reste une entrée).
pub const MAX_MARKS: usize = 1000;
pub const MAX_TEXT: usize = 300;
pub const MAX_POINTS: usize = 20_000;

/// Mise en page du texte, partagée avec l'aperçu DirectWrite : hauteur de
/// ligne et distance haut de ligne → ligne de base, en multiples de la taille.
pub const LINE_HEIGHT: f32 = 1.3;
pub const BASELINE: f32 = 1.0;
/// Pastille : taille du numéro (× rayon) et ligne de base sous le centre
/// (× taille du numéro).
pub const STEP_FONT: f32 = 1.1;
pub const STEP_BASELINE: f32 = 0.36;
/// Familles demandées, dans l'ordre (Windows d'abord).
pub const FONT_FAMILY: &str = "Segoe UI";

impl Mark {
    pub fn font_size(&self) -> f32 {
        (self.width * 6.0).max(8.0)
    }
    pub fn step_radius(&self) -> f32 {
        (self.width * 3.6).max(8.0)
    }
}

/// Taille du numéro d'une pastille de rayon `r` (plus petit à partir de 10).
pub fn step_font(r: f32, n: u32) -> f32 {
    r * STEP_FONT * if n >= 10 { 0.78 } else { 1.0 }
}

/// Géométrie d'une flèche : la hampe s'arrête dans la pointe (pas de jour
/// entre les deux), la pointe raccourcit pour les flèches très courtes.
pub struct ArrowGeom {
    pub shaft: (Pt, Pt),
    pub head: [Pt; 3],
}

pub fn arrow(from: Pt, to: Pt, width: f32) -> Option<ArrowGeom> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = (dx * dx + dy * dy).sqrt();
    // NaN compris : seule une longueur finie d'au moins 1 px est acceptée.
    if !len.is_finite() || len < 1.0 || !width.is_finite() {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    let l = (width.max(0.5) * 4.0 + 6.0).min(len * 0.6);
    let half = l * 0.55;
    let base = (to.0 - ux * l, to.1 - uy * l);
    let (nx, ny) = (-uy, ux);
    Some(ArrowGeom {
        shaft: (from, (base.0 + ux * l * 0.3, base.1 + uy * l * 0.3)),
        head: [
            to,
            (base.0 + nx * half, base.1 + ny * half),
            (base.0 - nx * half, base.1 - ny * half),
        ],
    })
}

/// Couleur qui se détache de `c` : liseré du texte, numéro des pastilles.
pub fn contrast(c: Color) -> Color {
    let l = 0.2126 * c.0[0] as f32 + 0.7152 * c.0[1] as f32 + 0.0722 * c.0[2] as f32;
    if l > 160.0 {
        Color([0, 0, 0, 255])
    } else {
        Color([255, 255, 255, 255])
    }
}

/// Polices du système, chargées une fois par éditeur ou par tâche (index des
/// fichiers seulement : le contenu est projeté en mémoire à la demande).
#[derive(Clone)]
pub struct Fonts(Arc<usvg::fontdb::Database>);

impl Fonts {
    pub fn system() -> Fonts {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Fonts(Arc::new(db))
    }
    /// Aucune police : le texte et les numéros ne sont pas dessinés.
    pub fn none() -> Fonts {
        Fonts(Arc::new(usvg::fontdb::Database::new()))
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Fonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Fonts({} faces)", self.0.len())
    }
}

/// Les marques nécessitent-elles des polices ?
pub fn needs_fonts(marks: &[Mark]) -> bool {
    marks
        .iter()
        .any(|m| matches!(m.shape, Shape::Text { .. } | Shape::Step { .. }))
}

/// Dessine `marks` (coordonnées de l'original) sur `img`, à l'échelle `scale`
/// (1 pour l'original, moins pour un aperçu réduit).
pub fn annotate(img: &DynamicImage, marks: &[Mark], scale: f32, fonts: &Fonts) -> RgbaImage {
    let rgba = img.to_rgba8();
    let Some(mut pm) = premultiply(&rgba) else {
        return rgba;
    };
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    for m in marks.iter().take(MAX_MARKS) {
        draw(&mut pm, m, s, fonts);
    }
    unpremultiply(pm)
}

fn finite(p: Pt) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.0[0], c.0[1], c.0[2], c.0[3]);
    p.anti_alias = true;
    p
}

fn stroke(w: f32) -> Stroke {
    Stroke {
        width: w.max(0.5),
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }
}

fn rect(a: Pt, b: Pt) -> Option<tiny_skia::Rect> {
    tiny_skia::Rect::from_ltrb(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
}

fn draw(pm: &mut Pixmap, m: &Mark, s: f32, fonts: &Fonts) {
    if !m.width.is_finite() || m.width <= 0.0 {
        return;
    }
    let p = |q: Pt| (q.0 * s, q.1 * s);
    let w = m.width * s;
    let id = Transform::identity();
    let col = paint(m.color);
    match &m.shape {
        Shape::Arrow { from, to } if finite(*from) && finite(*to) => {
            let Some(g) = arrow(p(*from), p(*to), w) else {
                return;
            };
            let mut pb = PathBuilder::new();
            pb.move_to(g.shaft.0 .0, g.shaft.0 .1);
            pb.line_to(g.shaft.1 .0, g.shaft.1 .1);
            if let Some(path) = pb.finish() {
                pm.stroke_path(&path, &col, &stroke(w), id, None);
            }
            let mut pb = PathBuilder::new();
            let [t, l, r] = g.head;
            pb.move_to(t.0, t.1);
            pb.line_to(l.0, l.1);
            pb.line_to(r.0, r.1);
            pb.close();
            if let Some(path) = pb.finish() {
                pm.fill_path(&path, &col, FillRule::Winding, id, None);
                // Coins de la pointe légèrement arrondis, comme la hampe.
                pm.stroke_path(&path, &col, &stroke(w * 0.5), id, None);
            }
        }
        Shape::Frame { a, b } if finite(*a) && finite(*b) => {
            if let Some(path) = rect(p(*a), p(*b)).map(PathBuilder::from_rect) {
                pm.stroke_path(&path, &col, &stroke(w), id, None);
            }
        }
        Shape::Highlight { a, b } if finite(*a) && finite(*b) => {
            if let Some(r) = rect(p(*a), p(*b)) {
                let mut hl = col.clone();
                hl.blend_mode = BlendMode::Multiply;
                pm.fill_rect(r, &hl, id, None);
            }
        }
        Shape::Pen { points } => {
            let pts: Vec<Pt> = points
                .iter()
                .take(MAX_POINTS)
                .copied()
                .filter(|q| finite(*q))
                .map(p)
                .collect();
            match pts.as_slice() {
                [] => {}
                [only] => {
                    if let Some(c) = PathBuilder::from_circle(only.0, only.1, w / 2.0) {
                        pm.fill_path(&c, &col, FillRule::Winding, id, None);
                    }
                }
                [first, rest @ ..] => {
                    let mut pb = PathBuilder::new();
                    pb.move_to(first.0, first.1);
                    for q in rest {
                        pb.line_to(q.0, q.1);
                    }
                    if let Some(path) = pb.finish() {
                        pm.stroke_path(&path, &col, &stroke(w), id, None);
                    }
                }
            }
        }
        Shape::Text { at, text } if finite(*at) => {
            let fs = m.font_size() * s;
            let (x, y) = p(*at);
            let halo = contrast(m.color);
            text_svg(
                pm,
                fonts,
                (x, y + BASELINE * fs),
                fs,
                text,
                m.color,
                Some((halo, fs * 0.14)),
                false,
            );
        }
        Shape::Step { at, n } if finite(*at) => {
            let r = m.step_radius() * s;
            let (cx, cy) = p(*at);
            let ink = contrast(m.color);
            if let Some(c) = PathBuilder::from_circle(cx, cy, r) {
                pm.fill_path(&c, &col, FillRule::Winding, id, None);
                pm.stroke_path(&c, &paint(ink), &stroke((r * 0.1).max(1.0)), id, None);
            }
            let fs = step_font(r, *n);
            text_svg(
                pm,
                fonts,
                (cx, cy + STEP_BASELINE * fs),
                fs,
                &n.to_string(),
                ink,
                None,
                true,
            );
        }
        _ => {}
    }
}

fn hex(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0[0], c.0[1], c.0[2])
}

/// Une ligne de texte (ligne de base en `at`) mise en forme par usvg.
#[allow(clippy::too_many_arguments)]
fn text_svg(
    pm: &mut Pixmap,
    fonts: &Fonts,
    at: Pt,
    size: f32,
    text: &str,
    fill: Color,
    halo: Option<(Color, f32)>,
    centered: bool,
) {
    if fonts.is_empty() || text.trim().is_empty() || !size.is_finite() || size <= 0.0 {
        return;
    }
    let mut esc = String::with_capacity(text.len());
    for ch in text.chars().take(MAX_TEXT) {
        match ch {
            '&' => esc.push_str("&amp;"),
            '<' => esc.push_str("&lt;"),
            '>' => esc.push_str("&gt;"),
            c if c.is_control() => esc.push(' '),
            c => esc.push(c),
        }
    }
    let mut attrs = format!(
        r#"x="{}" y="{}" font-size="{size}" fill="{}" font-weight="600""#,
        at.0,
        at.1,
        hex(fill)
    );
    if centered {
        attrs.push_str(r#" text-anchor="middle""#);
    }
    if let Some((c, w)) = halo {
        let _ = write!(
            attrs,
            r#" stroke="{}" stroke-width="{w}" stroke-linejoin="round" paint-order="stroke""#,
            hex(c)
        );
    }
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}"><text {attrs} font-family="'{FONT_FAMILY}', 'Segoe UI Variable Text', Arial, 'DejaVu Sans', sans-serif" xml:space="preserve">{esc}</text></svg>"#,
        pm.width(),
        pm.height()
    );
    let opt = usvg::Options {
        fontdb: fonts.0.clone(),
        ..Default::default()
    };
    if let Ok(tree) = usvg::Tree::from_str(&svg, &opt) {
        resvg::render(&tree, Transform::identity(), &mut pm.as_mut());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    const RED: Color = Color([220, 30, 40, 255]);
    const YELLOW: Color = Color([255, 220, 0, 255]);

    fn white(w: u32, h: u32) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255])))
    }

    fn mark(shape: Shape, color: Color, width: f32) -> Mark {
        Mark {
            shape,
            color,
            width,
        }
    }

    #[test]
    fn fleche() {
        let g = arrow((0.0, 0.0), (100.0, 0.0), 4.0).unwrap();
        assert_eq!(g.head[0], (100.0, 0.0), "la pointe est au point visé");
        assert!(g.shaft.1 .0 > g.head[1].0, "la hampe entre dans la pointe");
        assert!(arrow((5.0, 5.0), (5.0, 5.0), 4.0).is_none());
        assert!(arrow((0.0, 0.0), (f32::NAN, 1.0), 4.0).is_none());
        // Flèche courte : pointe réduite, jamais plus longue que la flèche.
        let c = arrow((0.0, 0.0), (10.0, 0.0), 8.0).unwrap();
        assert!(c.head[1].0 >= 3.9);
    }

    #[test]
    fn cadre_et_echelle() {
        let m = mark(
            Shape::Frame {
                a: (20.0, 20.0),
                b: (180.0, 80.0),
            },
            RED,
            4.0,
        );
        let out = annotate(
            &white(200, 100),
            std::slice::from_ref(&m),
            1.0,
            &Fonts::none(),
        );
        assert_eq!(
            out.get_pixel(100, 20).0,
            [220, 30, 40, 255],
            "bord du cadre"
        );
        assert_eq!(
            out.get_pixel(100, 50).0,
            [255, 255, 255, 255],
            "intérieur intact"
        );
        // Même marque sur un aperçu deux fois plus petit.
        let half = annotate(&white(100, 50), &[m], 0.5, &Fonts::none());
        assert_eq!(half.get_pixel(50, 10).0, [220, 30, 40, 255]);
        assert_eq!(half.get_pixel(50, 25).0, [255, 255, 255, 255]);
    }

    #[test]
    fn surligneur_multiplie() {
        let mut img = RgbaImage::from_pixel(100, 20, Rgba([255, 255, 255, 255]));
        for y in 0..20 {
            for x in 0..50 {
                img.put_pixel(x, y, Rgba([0, 0, 0, 255]));
            }
        }
        let m = mark(
            Shape::Highlight {
                a: (0.0, 0.0),
                b: (100.0, 20.0),
            },
            YELLOW,
            4.0,
        );
        let out = annotate(&DynamicImage::ImageRgba8(img), &[m], 1.0, &Fonts::none());
        assert_eq!(
            out.get_pixel(10, 10).0,
            [0, 0, 0, 255],
            "le noir reste noir"
        );
        assert_eq!(
            out.get_pixel(80, 10).0,
            [255, 220, 0, 255],
            "le blanc devient jaune"
        );
    }

    #[test]
    fn crayon_et_valeurs_absurdes() {
        let marks = [
            mark(
                Shape::Pen {
                    points: vec![(10.0, 10.0), (90.0, 10.0)],
                },
                RED,
                6.0,
            ),
            mark(
                Shape::Frame {
                    a: (f32::NAN, 0.0),
                    b: (5.0, 5.0),
                },
                RED,
                4.0,
            ),
            mark(
                Shape::Arrow {
                    from: (0.0, 0.0),
                    to: (1e30, 1e30),
                },
                RED,
                f32::INFINITY,
            ),
            mark(Shape::Pen { points: vec![] }, RED, 4.0),
        ];
        let out = annotate(&white(100, 40), &marks, 1.0, &Fonts::none());
        assert_eq!(out.get_pixel(50, 10).0, [220, 30, 40, 255]);
        assert_eq!(out.get_pixel(50, 30).0, [255, 255, 255, 255]);
    }

    #[test]
    fn texte_et_pastille() {
        let fonts = Fonts::system();
        if fonts.is_empty() {
            eprintln!("aucune police système : test du texte ignoré");
            return;
        }
        let marks = [
            mark(
                Shape::Text {
                    at: (10.0, 10.0),
                    text: "Orbelo <&> 123".into(),
                },
                Color([0, 0, 0, 255]),
                4.0,
            ),
            mark(
                Shape::Step {
                    at: (250.0, 50.0),
                    n: 7,
                },
                RED,
                5.0,
            ),
        ];
        let out = annotate(&white(320, 100), &marks, 1.0, &fonts);
        // Texte : des pixels sombres dans la ligne (taille 24, ligne de base y = 34).
        let dark = (10..200)
            .flat_map(|x| (12..36).map(move |y| (x, y)))
            .filter(|&(x, y)| out.get_pixel(x, y).0[0] < 80)
            .count();
        assert!(dark > 150, "texte dessiné ({dark} pixels sombres)");
        // Rien au-dessus de la ligne.
        assert!((0..320).all(|x| out.get_pixel(x, 2).0 == [255, 255, 255, 255]));
        // Pastille : rouge sur le côté, numéro blanc au centre.
        assert_eq!(out.get_pixel(250 - 13, 50).0, [220, 30, 40, 255]);
        let light = (240..260)
            .flat_map(|x| (40..60).map(move |y| (x, y)))
            .filter(|&(x, y)| out.get_pixel(x, y).0[1] > 200)
            .count();
        assert!(light > 10, "numéro dessiné ({light} pixels clairs)");
    }
}
