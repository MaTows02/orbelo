//! Rendu du menu radial : Direct2D + DirectWrite dans une DIB 32 bits
//! prémultipliée, publiée par UpdateLayeredWindow.
//!
//! Choix (à confirmer par les mesures du README) : pour une surface d'environ
//! 300 × 300 px à 100 % (600 × 600 à 200 %), le rendu logiciel Direct2D coûte
//! de l'ordre de la milliseconde et n'exige ni périphérique D3D ni mémoire GPU
//! permanente. DWM compose ensuite la fenêtre sur le GPU. Le paramètre
//! « Accélération matérielle : activée » (ou l'option `--gpu`) sélectionne le
//! rendu matériel Direct2D.
//! Le rendu n'a lieu que lorsque l'état visuel change (ouverture, changement
//! de segment survolé, changement de page) : aucune boucle de rendu.

use radial_core::icons;
use radial_core::{Item, Layout, Page};
use std::collections::HashMap;
use windows::core::{w, Result};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D1_PIXEL_FORMAT, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND;
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1PathGeometry, ID2D1SolidColorBrush,
    ID2D1StrokeStyle, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WHOLE_WORD,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};
use windows_numerics::{Matrix3x2, Vector2};

/// Palette d'un thème (couleurs en alpha droit, D2D prémultiplie).
#[derive(Clone, Copy)]
pub struct Theme {
    pub segment: D2D1_COLOR_F,
    pub hairline: D2D1_COLOR_F,
    pub center: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub subtle: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_text: D2D1_COLOR_F,
}

/// Noir à 2/255 : invisible à l'œil, mais testable par WindowFromPoint.
const HIT_TESTABLE: D2D1_COLOR_F = rgba(0.0, 0.0, 0.0, 2.0 / 255.0);

const fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

impl Theme {
    /// Palette selon les paramètres (thème, accent, transparence du fond).
    pub fn current() -> Self {
        let (r, g, b) = crate::prefs::accent();
        let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let accent_text = if lum > 0.55 {
            rgba(0.06, 0.06, 0.06, 1.0)
        } else {
            rgba(1.0, 1.0, 1.0, 1.0)
        };
        let opacity = crate::prefs::get().transparency.opacity();
        let center = (opacity + 0.05).min(1.0);
        if crate::prefs::light() {
            Theme {
                segment: rgba(0.976, 0.976, 0.976, opacity),
                hairline: rgba(0.0, 0.0, 0.0, 0.10),
                center: rgba(1.0, 1.0, 1.0, center),
                text: rgba(0.10, 0.10, 0.10, 1.0),
                subtle: rgba(0.0, 0.0, 0.0, 0.55),
                accent: rgba(r, g, b, 0.95),
                accent_text,
            }
        } else {
            Theme {
                segment: rgba(0.125, 0.125, 0.13, opacity),
                hairline: rgba(1.0, 1.0, 1.0, 0.09),
                center: rgba(0.09, 0.09, 0.095, center),
                text: rgba(1.0, 1.0, 1.0, 0.95),
                subtle: rgba(1.0, 1.0, 1.0, 0.60),
                accent: rgba(r, g, b, 0.95),
                accent_text,
            }
        }
    }
}

/// Ce qu'il faut dessiner.
pub struct Frame<'a> {
    pub layout: Layout,
    pub items: &'a [Item],
    pub hover: Option<usize>,
    pub page: Page,
    pub other_page_available: bool,
    /// Nom de la touche de changement de page (« Ctrl »).
    pub switch_hint: &'a str,
    pub summary: &'a str,
    pub theme: Theme,
}

struct Fonts {
    scale: f32,
    label: IDWriteTextFormat,
    center: IDWriteTextFormat,
    small: IDWriteTextFormat,
}

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    size: u32,
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: objets GDI créés par `Surface::new` et possédés exclusivement ici.
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Surface {
    fn new(size: u32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32), // ligne 0 en haut
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: BITMAPINFO complet ; le DC mémoire est détruit par Drop.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let previous = SelectObject(dc, bitmap.into());
            Ok(Surface {
                dc,
                bitmap,
                previous,
                size,
            })
        }
    }
}

pub struct Renderer {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle,
    /// Traits arrondis (extrémités et jonctions) des icônes.
    icon_stroke: ID2D1StrokeStyle,
    /// Icônes déjà converties en géométries (unités de la grille 24 × 24).
    icons: HashMap<&'static str, Option<ID2D1PathGeometry>>,
    fonts: Option<Fonts>,
    surface: Option<Surface>,
}

impl Renderer {
    pub fn new(gpu: bool) -> Result<Self> {
        // SAFETY: appels de fabrique COM standard, paramètres valides.
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: if gpu {
                    D2D1_RENDER_TARGET_TYPE_DEFAULT
                } else {
                    D2D1_RENDER_TARGET_TYPE_SOFTWARE
                },
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let target = factory.CreateDCRenderTarget(&props)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 1.0), None)?;
            let round = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            let icon_stroke = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Renderer {
                factory,
                dwrite,
                target,
                brush,
                round,
                icon_stroke,
                icons: HashMap::new(),
                fonts: None,
                surface: None,
            })
        }
    }

    fn format(&self, size: f32, weight: DWRITE_FONT_WEIGHT) -> Result<IDWriteTextFormat> {
        // SAFETY: chaînes statiques terminées par zéro (w!), taille positive.
        unsafe {
            let f = self.dwrite.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("fr-fr"),
            )?;
            f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            Ok(f)
        }
    }

    fn ensure(&mut self, size: u32, scale: f32) -> Result<()> {
        if self.surface.as_ref().map(|s| s.size) != Some(size) {
            self.surface = None; // libère l'ancienne DIB avant d'allouer la nouvelle
            self.surface = Some(Surface::new(size)?);
        }
        if self.fonts.as_ref().map(|f| f.scale) != Some(scale) {
            self.fonts = Some(Fonts {
                scale,
                label: self.format(13.0 * scale, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
                center: self.format(14.0 * scale, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
                small: self.format(11.0 * scale, DWRITE_FONT_WEIGHT_NORMAL)?,
            });
        }
        Ok(())
    }

    /// Libère la DIB quand le menu est masqué.
    pub fn release_surface(&mut self) {
        self.surface = None;
    }

    fn begin(&mut self, size: u32, scale: f32) -> Result<()> {
        self.ensure(size, scale)?;
        let dc = self.surface.as_ref().map(|s| s.dc).unwrap_or_default();
        let rect = RECT {
            left: 0,
            top: 0,
            right: size as i32,
            bottom: size as i32,
        };
        // SAFETY: DC mémoire valide sélectionnant une DIB de `size` × `size`.
        unsafe {
            self.target.BindDC(dc, &rect)?;
            self.target.BeginDraw();
            // Fond quasi invisible sur toute la surface : une fenêtre en couches
            // n'est « touchable » que là où alpha > 0. Sans ce fond, passer entre
            // deux segments ferait sortir le curseur de notre fenêtre aux yeux
            // d'OLE (DragLeave) et fermerait le menu.
            self.target.Clear(Some(&HIT_TESTABLE));
        }
        Ok(())
    }

    fn end(&self) -> Result<()> {
        // SAFETY: BeginDraw a été appelé par `begin`.
        unsafe { self.target.EndDraw(None, None) }
    }

    /// Surface « armée » : quasi invisible (alpha 2/255) mais testable par
    /// WindowFromPoint, pour que la boucle OLE de l'Explorateur nous adresse
    /// DragEnter. Rien n'est visible tant que DragEnter n'a pas confirmé un
    /// glisser-déposer de fichiers.
    pub fn draw_armed(&mut self, size: u32, scale: f32) -> Result<()> {
        self.begin(size, scale)?;
        self.end()
    }

    /// Géométrie (grille 24 × 24) de l'icône d'une action, créée une fois.
    fn icon(&mut self, id: &str) -> Option<ID2D1PathGeometry> {
        let d = icons::path(id)?;
        if let Some(g) = self.icons.get(d) {
            return g.clone();
        }
        let g =
            icons::parse(d).and_then(|segs| crate::ui::path_geometry(&self.factory, &segs).ok());
        self.icons.insert(d, g.clone());
        g
    }

    pub fn draw_menu(&mut self, f: &Frame) -> Result<()> {
        let l = f.layout;
        let size = l.surface_size();
        let scale = l.inner / 52.0;
        let glyphs: Vec<Option<ID2D1PathGeometry>> = f
            .items
            .iter()
            .take(l.segments)
            .map(|it| self.icon(it.id))
            .collect();
        self.begin(size, scale)?;
        let c = size as f32 / 2.0;
        let t = &f.theme;
        let ring_inner = l.inner + 4.0 * scale;
        // Contour arrondi de la même couleur = coins légèrement arrondis.
        let stroke = 3.0 * scale;
        // SAFETY: rendu entre BeginDraw et EndDraw ; toutes les ressources
        // proviennent de la même fabrique.
        unsafe {
            let fonts = self.fonts.as_ref().expect("polices créées par ensure");
            for i in 0..f.items.len().min(l.segments) {
                let geom =
                    self.sector(c, l, i, ring_inner + stroke / 2.0, l.outer - stroke / 2.0)?;
                let hovered = f.hover == Some(i);
                self.brush
                    .SetColor(if hovered { &t.accent } else { &t.segment });
                self.target.FillGeometry(&geom, &self.brush, None);
                self.target
                    .DrawGeometry(&geom, &self.brush, stroke, &self.round);
                if !hovered {
                    self.brush.SetColor(&t.hairline);
                    self.target
                        .DrawGeometry(&geom, &self.brush, 1.0, &self.round);
                }
                let (a0, a1) = l.segment_angles(i);
                let m = (a0 + a1) / 2.0;
                let r = (ring_inner + l.outer) / 2.0;
                let (x, y) = (c + r * m.cos(), c + r * m.sin());
                // Largeur réellement disponible dans le segment : corde au rayon
                // du libellé et profondeur de l'anneau, moins une marge.
                let chord = 2.0 * r * (l.sweep() / 2.0).sin() - l.gap;
                let depth = l.outer - ring_inner;
                let max_w = chord.min(depth).min(120.0 * scale) - 10.0 * scale;
                self.brush
                    .SetColor(if hovered { &t.accent_text } else { &t.text });
                // Icône au-dessus du libellé.
                let y = if let Some(Some(g)) = glyphs.get(i) {
                    let px = 22.0 * scale;
                    let k = px / icons::GRID;
                    let (ix, iy) = (x - px / 2.0, y - 11.0 * scale - px / 2.0);
                    self.target.SetTransform(&Matrix3x2 {
                        M11: k,
                        M12: 0.0,
                        M21: 0.0,
                        M22: k,
                        M31: ix,
                        M32: iy,
                    });
                    self.target
                        .DrawGeometry(g, &self.brush, icons::STROKE, &self.icon_stroke);
                    self.target.SetTransform(&Matrix3x2::identity());
                    y + 12.0 * scale
                } else {
                    y
                };
                // Jamais coupé : renvoi à la ligne entre les mots, puis réduction.
                let (layout, m) =
                    self.fit(f.items[i].label, &fonts.label, 13.0 * scale, max_w, 2)?;
                let line = m.height / m.lineCount.max(1) as f32;
                self.target.DrawTextLayout(
                    Vector2 {
                        X: x - max_w / 2.0,
                        Y: y - line / 2.0,
                    },
                    &layout,
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }

            // Zone centrale neutre : action survolée ou résumé de la sélection.
            let rc = l.inner - 2.0 * scale;
            let center = D2D1_ELLIPSE {
                point: Vector2 { X: c, Y: c },
                radiusX: rc,
                radiusY: rc,
            };
            self.brush.SetColor(&t.center);
            self.target.FillEllipse(&center, &self.brush);
            self.brush.SetColor(&t.hairline);
            self.target.DrawEllipse(&center, &self.brush, 1.0, None);

            let main = match f.hover {
                Some(i) if i < f.items.len() => f.items[i].label,
                _ => f.summary,
            };
            self.brush.SetColor(&t.text);
            let center_w = 2.0 * rc - 12.0 * scale;
            let (layout, m) = self.fit(main, &fonts.center, 14.0 * scale, center_w, 1)?;
            self.target.DrawTextLayout(
                Vector2 {
                    X: c - center_w / 2.0,
                    Y: c - 6.0 * scale - m.height / 2.0,
                },
                &layout,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
            let page = crate::i18n::t(f.page.label());
            let sub = if f.other_page_available {
                format!("{page} · {}", f.switch_hint)
            } else {
                page.to_owned()
            };
            self.brush.SetColor(&t.subtle);
            let (layout, m) = self.fit(&sub, &fonts.small, 11.0 * scale, center_w, 1)?;
            self.target.DrawTextLayout(
                Vector2 {
                    X: c - center_w / 2.0,
                    Y: c + 12.0 * scale - m.height / 2.0,
                },
                &layout,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        self.end()
    }

    /// Met `text` en page pour qu'il tienne dans `max_w` sur `max_lines`
    /// lignes au plus : renvoi à la ligne entre les mots, puis taille réduite
    /// (jusqu'à 60 %) tant qu'il dépasse.
    fn fit(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        base: f32,
        max_w: f32,
        max_lines: u32,
    ) -> Result<(IDWriteTextLayout, DWRITE_TEXT_METRICS)> {
        let w: Vec<u16> = text.encode_utf16().collect();
        let max_w = max_w.max(10.0);
        // SAFETY: tampon UTF-16 et format valides pendant les appels.
        unsafe {
            let layout = self.dwrite.CreateTextLayout(&w, fmt, max_w, 10_000.0)?;
            // La boîte fait 10 000 px de haut : centré verticalement (réglage
            // du format), le texte serait dessiné à 5 000 px, hors de la
            // surface. On l'aligne en haut ; l'appelant le place avec m.height.
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            if max_lines > 1 {
                layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WHOLE_WORD)?;
            }
            let range = DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: w.len() as u32,
            };
            let mut size = base;
            let mut m = DWRITE_TEXT_METRICS::default();
            loop {
                layout.SetFontSize(size, range)?;
                layout.GetMetrics(&mut m)?;
                let fits =
                    m.widthIncludingTrailingWhitespace <= max_w + 0.5 && m.lineCount <= max_lines;
                if fits || size <= base * 0.6 {
                    break;
                }
                size -= base * 0.04;
            }
            Ok((layout, m))
        }
    }

    /// Secteur annulaire du segment `i`, avec un espace constant en pixels
    /// entre segments (angle d'espacement différent sur chaque rayon).
    fn sector(
        &self,
        c: f32,
        l: Layout,
        i: usize,
        r_in: f32,
        r_out: f32,
    ) -> Result<ID2D1PathGeometry> {
        let (a0, a1) = l.segment_angles(i);
        let half_gap = if l.segments > 1 { l.gap / 2.0 } else { 0.0 };
        let (o0, o1) = (a0 + half_gap / r_out, a1 - half_gap / r_out);
        let (i0, i1) = (a0 + half_gap / r_in, a1 - half_gap / r_in);
        // Un seul segment : anneau presque complet (un arc ne peut pas boucler sur lui-même).
        let (o1, i1) = if l.segments == 1 {
            (o1 - 0.001, i1 - 0.001)
        } else {
            (o1, i1)
        };
        let p = |a: f32, r: f32| Vector2 {
            X: c + r * a.cos(),
            Y: c + r * a.sin(),
        };
        let large = |s: f32| {
            if s > std::f32::consts::PI {
                D2D1_ARC_SIZE_LARGE
            } else {
                D2D1_ARC_SIZE_SMALL
            }
        };
        // SAFETY: géométrie créée et fermée localement.
        unsafe {
            let geom = self.factory.CreatePathGeometry()?;
            let sink = geom.Open()?;
            sink.BeginFigure(p(o0, r_out), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p(o1, r_out),
                size: D2D_SIZE_F {
                    width: r_out,
                    height: r_out,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: large(o1 - o0),
            });
            sink.AddLine(p(i1, r_in));
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p(i0, r_in),
                size: D2D_SIZE_F {
                    width: r_in,
                    height: r_in,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: large(i1 - i0),
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            Ok(geom)
        }
    }

    /// Publie la surface sur la fenêtre en couches, à `origin` (coordonnées
    /// écran physiques), avec l'opacité globale `alpha`.
    pub fn present(&self, hwnd: HWND, origin: (i32, i32), alpha: u8) -> Result<()> {
        let Some(s) = self.surface.as_ref() else {
            return Ok(());
        };
        let pos = POINT {
            x: origin.0,
            y: origin.1,
        };
        let size = SIZE {
            cx: s.size as i32,
            cy: s.size as i32,
        };
        let src = POINT { x: 0, y: 0 };
        let blend = blend(alpha);
        // SAFETY: fenêtre WS_EX_LAYERED, DC source contenant une DIB 32 bpp
        // prémultipliée de la taille annoncée.
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&pos),
                Some(&size),
                Some(s.dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }

    /// Change seulement l'opacité globale (animation d'apparition sans re-rendu).
    pub fn set_alpha(hwnd: HWND, alpha: u8) -> Result<()> {
        let blend = blend(alpha);
        // SAFETY: autorisé par la documentation lorsque forme et contenu ne changent pas.
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                None,
                None,
                None,
                None,
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}

fn blend(alpha: u8) -> BLENDFUNCTION {
    BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: alpha,
        AlphaFormat: AC_SRC_ALPHA as u8,
    }
}
