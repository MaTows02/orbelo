//! Éléments d'interface partagés par les fenêtres natives (éditeurs,
//! paramètres, notifications) : géométrie, palette selon le thème et l'accent
//! choisis, primitives de dessin Direct2D, formats de texte DirectWrite.

use radial_core::icons::Seg;
use windows::core::{w, Result, BOOL, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory, ID2D1RenderTarget, ID2D1SolidColorBrush, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1PathGeometry, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_numerics::Vector2;

// ---- Géométrie ----------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct R {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl R {
    pub fn new(l: f32, t: f32, r: f32, b: f32) -> Self {
        R { l, t, r, b }
    }
    pub fn xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        R {
            l: x,
            t: y,
            r: x + w,
            b: y + h,
        }
    }
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.b - self.t
    }
    pub fn contains(&self, p: (f32, f32)) -> bool {
        p.0 >= self.l && p.0 < self.r && p.1 >= self.t && p.1 < self.b
    }
    pub fn inflate(&self, d: f32) -> Self {
        R::new(self.l - d, self.t - d, self.r + d, self.b + d)
    }
    pub fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.l,
            top: self.t,
            right: self.r,
            bottom: self.b,
        }
    }
    /// Rectangle de proportions `w × h` centré dans `self`, agrandi au plus de `max`.
    pub fn fit(&self, w: f32, h: f32, max: f32) -> R {
        let s = (self.w() / w).min(self.h() / h).min(max).max(0.0001);
        let (dw, dh) = ((w * s).round(), (h * s).round());
        let (x, y) = (
            (self.l + (self.w() - dw) / 2.0).round(),
            (self.t + (self.h() - dh) / 2.0).round(),
        );
        R::xywh(x, y, dw, dh)
    }
}

impl R {
    pub fn norm(self) -> R {
        R::new(
            self.l.min(self.r),
            self.t.min(self.b),
            self.l.max(self.r),
            self.t.max(self.b),
        )
    }
}

// ---- Couleurs -------------------------------------------------------------------

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    pub bg: D2D1_COLOR_F,
    pub panel: D2D1_COLOR_F,
    pub surface: D2D1_COLOR_F,
    pub hover: D2D1_COLOR_F,
    pub line: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub subtle: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_text: D2D1_COLOR_F,
}

pub(crate) const fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

impl Palette {
    pub fn new(light: bool) -> Self {
        let (r, g, b) = crate::prefs::accent();
        let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let accent_text = if lum > 0.55 {
            rgba(0.06, 0.06, 0.06, 1.0)
        } else {
            rgba(1.0, 1.0, 1.0, 1.0)
        };
        if light {
            Palette {
                bg: rgba(0.93, 0.93, 0.935, 1.0),
                panel: rgba(0.975, 0.975, 0.975, 1.0),
                surface: rgba(0.0, 0.0, 0.0, 0.06),
                hover: rgba(0.0, 0.0, 0.0, 0.11),
                line: rgba(0.0, 0.0, 0.0, 0.10),
                text: rgba(0.10, 0.10, 0.10, 1.0),
                subtle: rgba(0.0, 0.0, 0.0, 0.55),
                accent: rgba(r, g, b, 1.0),
                accent_text,
            }
        } else {
            Palette {
                bg: rgba(0.085, 0.085, 0.09, 1.0),
                panel: rgba(0.13, 0.13, 0.135, 1.0),
                surface: rgba(1.0, 1.0, 1.0, 0.07),
                hover: rgba(1.0, 1.0, 1.0, 0.13),
                line: rgba(1.0, 1.0, 1.0, 0.09),
                text: rgba(1.0, 1.0, 1.0, 0.95),
                subtle: rgba(1.0, 1.0, 1.0, 0.60),
                accent: rgba(r, g, b, 1.0),
                accent_text,
            }
        }
    }
}

// ---- Dessin ----------------------------------------------------------------------

/// Petites primitives de dessin sur une cible Direct2D. Toutes les méthodes
/// supposent un BeginDraw actif.
pub(crate) struct Canvas<'a> {
    pub target: &'a ID2D1RenderTarget,
    brush: &'a ID2D1SolidColorBrush,
}

impl<'a> Canvas<'a> {
    pub fn new(target: &'a ID2D1RenderTarget, brush: &'a ID2D1SolidColorBrush) -> Self {
        Canvas { target, brush }
    }
    pub fn brush(&self, c: D2D1_COLOR_F) -> &ID2D1SolidColorBrush {
        // SAFETY: pinceau de la cible courante.
        unsafe { self.brush.SetColor(&c) };
        self.brush
    }
    pub fn fill(&self, r: R, c: D2D1_COLOR_F) {
        // SAFETY: appelé entre BeginDraw et EndDraw.
        unsafe { self.target.FillRectangle(&r.d2d(), self.brush(c)) }
    }
    pub fn stroke(&self, r: R, w: f32, c: D2D1_COLOR_F) {
        // SAFETY: appelé entre BeginDraw et EndDraw.
        unsafe { self.target.DrawRectangle(&r.d2d(), self.brush(c), w, None) }
    }
    pub fn rr(r: R, radius: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT {
            rect: r.d2d(),
            radiusX: radius,
            radiusY: radius,
        }
    }
    pub fn round_fill(&self, r: R, radius: f32, c: D2D1_COLOR_F) {
        // SAFETY: appelé entre BeginDraw et EndDraw.
        unsafe {
            self.target
                .FillRoundedRectangle(&Self::rr(r, radius), self.brush(c))
        }
    }
    pub fn round_stroke(&self, r: R, radius: f32, w: f32, c: D2D1_COLOR_F) {
        // SAFETY: appelé entre BeginDraw et EndDraw.
        unsafe {
            self.target
                .DrawRoundedRectangle(&Self::rr(r, radius), self.brush(c), w, None)
        }
    }
    pub fn line(&self, a: (f32, f32), b: (f32, f32), w: f32, c: D2D1_COLOR_F) {
        // SAFETY: appelé entre BeginDraw et EndDraw.
        unsafe {
            self.target.DrawLine(
                Vector2 { X: a.0, Y: a.1 },
                Vector2 { X: b.0, Y: b.1 },
                self.brush(c),
                w,
                None,
            )
        }
    }
    pub fn ellipse(p: (f32, f32), r: f32) -> D2D1_ELLIPSE {
        D2D1_ELLIPSE {
            point: Vector2 { X: p.0, Y: p.1 },
            radiusX: r,
            radiusY: r,
        }
    }
    pub fn circle(&self, p: (f32, f32), r: f32, c: D2D1_COLOR_F) {
        // SAFETY: appelé entre BeginDraw et EndDraw.
        unsafe { self.target.FillEllipse(&Self::ellipse(p, r), self.brush(c)) }
    }
    /// Polygone plein (pointe de flèche).
    pub fn polygon(&self, factory: &ID2D1Factory, pts: &[(f32, f32)], c: D2D1_COLOR_F) {
        let Some((first, rest)) = pts.split_first() else {
            return;
        };
        let v = |q: &(f32, f32)| Vector2 { X: q.0, Y: q.1 };
        let rest: Vec<Vector2> = rest.iter().map(v).collect();
        // SAFETY: géométrie construite puis remplie entre BeginDraw et EndDraw.
        unsafe {
            let Ok(geo) = factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = geo.Open() else {
                return;
            };
            sink.BeginFigure(v(first), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&rest);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                self.target.FillGeometry(&geo, self.brush(c), None);
            }
        }
    }
    pub fn circle_stroke(&self, p: (f32, f32), r: f32, w: f32, c: D2D1_COLOR_F) {
        // SAFETY: appelé entre BeginDraw et EndDraw.
        unsafe {
            self.target
                .DrawEllipse(&Self::ellipse(p, r), self.brush(c), w, None)
        }
    }
    pub fn text(&self, fmt: &IDWriteTextFormat, s: &str, r: R, c: D2D1_COLOR_F) {
        let s: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: appelé entre BeginDraw et EndDraw ; tampon UTF-16 local.
        unsafe {
            self.target.DrawText(
                &s,
                fmt,
                &r.d2d(),
                self.brush(c),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            )
        }
    }
}

// ---- Icônes ----------------------------------------------------------------------

/// Géométrie Direct2D d'un tracé d'icône (grille 24 × 24, voir `radial_core::icons`).
pub(crate) fn path_geometry(factory: &ID2D1Factory, segs: &[Seg]) -> Result<ID2D1PathGeometry> {
    let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
    // SAFETY: géométrie créée et fermée localement.
    unsafe {
        let geom = factory.CreatePathGeometry()?;
        let sink = geom.Open()?;
        let mut open = false;
        for s in segs {
            match *s {
                Seg::Move(x, y) => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    sink.BeginFigure(v(x, y), D2D1_FIGURE_BEGIN_HOLLOW);
                    open = true;
                }
                Seg::Line(x, y) => sink.AddLine(v(x, y)),
                Seg::Cubic(c) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: v(c[0], c[1]),
                    point2: v(c[2], c[3]),
                    point3: v(c[4], c[5]),
                }),
                Seg::Arc {
                    r,
                    rot,
                    large,
                    sweep,
                    to,
                } => sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: v(to.0, to.1),
                    size: D2D_SIZE_F {
                        width: r.0,
                        height: r.1,
                    },
                    rotationAngle: rot,
                    sweepDirection: if sweep {
                        D2D1_SWEEP_DIRECTION_CLOCKWISE
                    } else {
                        D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                    },
                    arcSize: if large {
                        D2D1_ARC_SIZE_LARGE
                    } else {
                        D2D1_ARC_SIZE_SMALL
                    },
                }),
                Seg::Close => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        open = false;
                    }
                }
            }
        }
        if open {
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        sink.Close()?;
        Ok(geom)
    }
}

// ---- Fenêtres -------------------------------------------------------------------

/// Coordonnées client d'un message souris.
pub(crate) fn xy(lp: LPARAM) -> (f32, f32) {
    (
        (lp.0 & 0xFFFF) as i16 as f32,
        ((lp.0 >> 16) & 0xFFFF) as i16 as f32,
    )
}

/// Barre de titre sombre ou claire (Windows 11 / 10 20H1+).
pub(crate) fn title_bar_theme(hwnd: HWND, light: bool) {
    let on = BOOL(!light as i32);
    // SAFETY: attribut documenté, BOOL de 4 octets.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &on as *const BOOL as *const _,
            4,
        );
    }
}

/// Format de texte sur une ligne, centré verticalement, dans la langue de l'interface.
pub(crate) fn text_format(
    dwrite: &IDWriteFactory,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
) -> Result<IDWriteTextFormat> {
    let locale = HSTRING::from(crate::i18n::lang().locale());
    // SAFETY: chaînes terminées par zéro valides pendant l'appel, taille positive.
    unsafe {
        let f = dwrite.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &locale,
        )?;
        f.SetTextAlignment(align)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(f)
    }
}
