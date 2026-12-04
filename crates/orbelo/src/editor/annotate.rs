//! Éditeur « Annoter » : flèches, cadres, surligneur, crayon, texte et
//! pastilles numérotées. Les annotations validées sont dessinées sur l'aperçu
//! par le moteur lui-même (`engines::annotate`, à l'échelle de l'aperçu) ; seul
//! le tracé en cours et le texte en cours de saisie sont esquissés en Direct2D.

use super::*;
use engines::annotate::{self, Fonts, Mark, Pt, Shape};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Tool {
    Arrow,
    Frame,
    Highlight,
    Pen,
    Text,
    Step,
}

pub(super) const TOOLS: &[(&str, Tool)] = &[
    ("Flèche", Tool::Arrow),
    ("Cadre", Tool::Frame),
    ("Surligner", Tool::Highlight),
    ("Crayon", Tool::Pen),
    ("Texte", Tool::Text),
    ("Numéro", Tool::Step),
];

pub(super) const COLORS: &[Color] = &[
    Color([229, 72, 77, 255]),
    Color([255, 214, 10, 255]),
    Color([48, 164, 108, 255]),
    Color([0, 144, 255, 255]),
    Color([17, 17, 17, 255]),
    Color([255, 255, 255, 255]),
];

/// Épaisseurs, en multiples de l'unité de l'image (voir `unit`).
pub(super) const WIDTHS: &[(&str, f32)] = &[("Fin", 0.6), ("Moyen", 1.0), ("Épais", 1.7)];

pub(super) struct AnnotState {
    pub marks: Vec<Mark>,
    /// Indices dans `TOOLS`, `COLORS`, `WIDTHS`.
    pub tool: usize,
    pub color: usize,
    pub width: usize,
    /// Texte en cours de saisie : coin haut-gauche (image) et contenu.
    pub typing: Option<(Pt, String)>,
    /// Points du tracé au crayon en cours (image).
    pub pen: Vec<Pt>,
    /// Polices du système, chargées avec l'aperçu.
    pub fonts: Option<Fonts>,
}

impl AnnotState {
    pub fn new() -> Self {
        AnnotState {
            marks: Vec::new(),
            tool: 0,
            color: 0,
            width: 1,
            typing: None,
            pen: Vec::new(),
            fonts: None,
        }
    }
}

impl Editor {
    fn tool(&self) -> Tool {
        TOOLS[self.an.tool].1
    }

    /// Épaisseur choisie en pixels de l'original : proportionnelle à l'image
    /// pour qu'un trait « Moyen » ait la même allure sur une capture et une photo.
    fn mark_width(&self) -> f32 {
        let unit = (self.full.0.max(self.full.1) as f32 / 384.0).max(2.5);
        unit * WIDTHS[self.an.width].1
    }

    fn new_mark(&self, shape: Shape) -> Mark {
        Mark {
            shape,
            color: COLORS[self.an.color],
            width: self.mark_width(),
        }
    }

    fn push_mark(&mut self, m: Mark) {
        if self.an.marks.len() < annotate::MAX_MARKS {
            self.an.marks.push(m);
            self.bitmap_dirty = true;
        }
    }

    fn next_step(&self) -> u32 {
        1 + self
            .an
            .marks
            .iter()
            .filter(|m| matches!(m.shape, Shape::Step { .. }))
            .count() as u32
    }

    /// Termine la saisie du texte en cours (ignorée si vide).
    pub(super) fn commit_text(&mut self) {
        if let Some((at, text)) = self.an.typing.take() {
            if !text.trim().is_empty() {
                let m = self.new_mark(Shape::Text { at, text });
                self.push_mark(m);
            }
        }
    }

    pub(super) fn annot_layout(&self) -> Lay {
        let s = self.scale;
        let (w, h) = self.size;
        let pw = 300.0 * s;
        let chrome = R::new(w - pw, 0.0, w, h);
        let view = R::new(32.0 * s, 32.0 * s, chrome.l - 32.0 * s, h - 32.0 * s);
        let (x0, x1) = (chrome.l + 20.0 * s, w - 20.0 * s);
        let mut ctls = Vec::new();
        let mut labels = Vec::new();
        let mut y = 22.0 * s;
        let ready = self.ready();
        if ready {
            labels.push((
                crate::i18n::t("Outil").to_string(),
                R::new(x0, y, x1, y + 22.0 * s),
                Tone::Title,
            ));
            y += 30.0 * s;
            let cw = (x1 - x0 - 2.0 * 6.0 * s) / 3.0;
            for i in 0..TOOLS.len() {
                let (col, row) = ((i % 3) as f32, (i / 3) as f32);
                ctls.push((
                    Ctl::Mode(i),
                    R::xywh(x0 + col * (cw + 6.0 * s), y + row * 38.0 * s, cw, 30.0 * s),
                ));
            }
            y += 2.0 * 38.0 * s + 16.0 * s;

            labels.push((
                crate::i18n::t("Couleur").to_string(),
                R::new(x0, y, x1, y + 22.0 * s),
                Tone::Title,
            ));
            y += 30.0 * s;
            let sw = 32.0 * s;
            let n = COLORS.len() as f32;
            let gap = ((x1 - x0) - n * sw) / (n - 1.0);
            for i in 0..COLORS.len() {
                ctls.push((
                    Ctl::Preset(i),
                    R::xywh(x0 + i as f32 * (sw + gap), y, sw, sw),
                ));
            }
            y += sw + 24.0 * s;

            labels.push((
                crate::i18n::t("Épaisseur").to_string(),
                R::new(x0, y, x1, y + 22.0 * s),
                Tone::Title,
            ));
            y += 30.0 * s;
            let ww = (x1 - x0 - 2.0 * 6.0 * s) / 3.0;
            for i in 0..WIDTHS.len() {
                ctls.push((
                    Ctl::Ratio(i),
                    R::xywh(x0 + i as f32 * (ww + 6.0 * s), y, ww, 30.0 * s),
                ));
            }
            y += 30.0 * s + 24.0 * s;

            let hint = match self.tool() {
                Tool::Text if self.an.typing.is_some() => {
                    crate::i18n::t("Entrée pour finir, Échap pour annuler").to_string()
                }
                Tool::Text => crate::i18n::t("Cliquez sur l'image puis tapez").to_string(),
                Tool::Step => crate::i18n::tf("Cliquez pour placer le n° {}", &[&self.next_step()]),
                _ => crate::i18n::t("Tracez sur l'image").to_string(),
            };
            labels.push((hint, R::new(x0, y, x1, y + 20.0 * s), Tone::Note));
            y += 22.0 * s;
            let count = match self.an.marks.len() {
                0 => String::new(),
                1 => crate::i18n::t("1 annotation · Ctrl+Z pour annuler").to_string(),
                n => crate::i18n::tf("{} annotations · Ctrl+Z pour annuler", &[&n]),
            };
            if !count.is_empty() {
                labels.push((count, R::new(x0, y, x1, y + 20.0 * s), Tone::Note));
            }
        }
        let (bh, by) = (36.0 * s, h - 20.0 * s - 36.0 * s);
        if ready {
            let mid = (x0 + x1) / 2.0;
            ctls.push((Ctl::Reset, R::new(x0, by - bh - 8.0 * s, x1, by - 8.0 * s)));
            ctls.push((Ctl::Cancel, R::new(x0, by, mid - 4.0 * s, by + bh)));
            ctls.push((Ctl::Apply, R::new(mid + 4.0 * s, by, x1, by + bh)));
        } else {
            ctls.push((Ctl::Cancel, R::new(x0, by, x1, by + bh)));
        }
        Lay {
            view,
            ctls,
            chrome,
            labels,
        }
    }

    /// Clic sur l'image (`d` : son rectangle à l'écran). Renvoie `true` si un
    /// tracé commence (flèche, cadre, surligneur, crayon).
    pub(super) fn annot_press(&mut self, d: R, p: (f32, f32)) -> bool {
        self.commit_text();
        let m = self.to_image(d, p);
        match self.tool() {
            Tool::Step => {
                let mk = self.new_mark(Shape::Step {
                    at: m,
                    n: self.next_step(),
                });
                self.push_mark(mk);
                false
            }
            Tool::Text => {
                self.an.typing = Some((m, String::new()));
                false
            }
            Tool::Pen => {
                self.an.pen = vec![m];
                true
            }
            _ => true,
        }
    }

    pub(super) fn annot_move(&mut self, d: R, p: (f32, f32)) {
        if self.tool() != Tool::Pen || self.an.pen.len() >= annotate::MAX_POINTS {
            return;
        }
        let m = self.to_image(d, p);
        let k = d.w() / self.full.0 as f32;
        let far = self
            .an
            .pen
            .last()
            .is_none_or(|q| ((q.0 - m.0) * k).hypot((q.1 - m.1) * k) >= 1.5 * self.scale);
        if far {
            self.an.pen.push(m);
        }
    }

    /// Fin d'un tracé commencé en `anchor` (coordonnées image).
    pub(super) fn annot_release(&mut self, d: R, anchor: Pt, p: (f32, f32)) {
        let m = self.to_image(d, p);
        let k = d.w() / self.full.0 as f32;
        let tiny = ((m.0 - anchor.0) * k).hypot((m.1 - anchor.1) * k) < 4.0 * self.scale;
        let shape = match self.tool() {
            Tool::Pen => Shape::Pen {
                points: std::mem::take(&mut self.an.pen),
            },
            _ if tiny => return,
            Tool::Arrow => Shape::Arrow {
                from: anchor,
                to: m,
            },
            Tool::Frame => Shape::Frame { a: anchor, b: m },
            Tool::Highlight => Shape::Highlight { a: anchor, b: m },
            Tool::Text | Tool::Step => return,
        };
        let mk = self.new_mark(shape);
        self.push_mark(mk);
    }

    /// Ctrl+Z, Suppr, Retour arrière : retire la dernière annotation.
    pub(super) fn annot_undo(&mut self) -> Out {
        if self.an.marks.pop().is_some() {
            self.bitmap_dirty = true;
            Out::redraw()
        } else {
            Out::default()
        }
    }

    /// Saisie du texte (WM_CHAR).
    pub(super) fn annot_char(&mut self, ch: u16) -> Out {
        let Some((_, text)) = self.an.typing.as_mut() else {
            return Out::default();
        };
        match ch {
            0x08 => {
                text.pop();
            }
            0x0D => self.commit_text(),
            0x1B => self.an.typing = None,
            c if c >= 0x20 && text.chars().count() < annotate::MAX_TEXT => {
                // Caractères du plan multilingue de base (pas de paires de substitution).
                if let Some(c) = char::from_u32(c as u32) {
                    text.push(c);
                }
            }
            _ => return Out::default(),
        }
        Out::redraw()
    }

    /// Aperçu : les annotations validées, dessinées par le moteur à l'échelle de l'aperçu.
    pub(super) fn annot_preview(&self, img: &DynamicImage) -> RgbaImage {
        let scale = img.width() as f32 / self.full.0.max(1) as f32;
        let none;
        let fonts = match self.an.fonts.as_ref() {
            Some(f) => f,
            None => {
                none = Fonts::none();
                &none
            }
        };
        annotate::annotate(img, &self.an.marks, scale, fonts)
    }

    pub(super) fn annot_edit(&mut self) -> Option<Edit> {
        self.commit_text();
        (!self.an.marks.is_empty()).then(|| Edit::Annotate(self.an.marks.clone()))
    }

    /// Esquisse du tracé en cours et du texte en saisie, au-dessus de l'aperçu.
    ///
    /// # Safety
    /// Entre BeginDraw et EndDraw.
    pub(super) unsafe fn draw_annot_overlay(&self, p: &Painter, d: R) {
        let k = d.w() / self.full.0 as f32;
        let sc = |q: Pt| (d.l + q.0 * k, d.t + q.1 * k);
        let c = color_of(COLORS[self.an.color]);
        let w = (self.mark_width() * k).max(1.0);
        if let Some(Drag::Zone { anchor }) = self.drag {
            let m = self.to_image(d, self.mouse);
            let (a, b) = (sc(anchor), sc(m));
            let r = R::new(a.0, a.1, b.0, b.1).norm();
            match self.tool() {
                Tool::Arrow => {
                    if let Some(g) = annotate::arrow(a, b, w) {
                        p.line(g.shaft.0, g.shaft.1, w, c);
                        p.polygon(&self.d2d, &g.head, c);
                    }
                }
                Tool::Frame => p.stroke(r, w, c),
                Tool::Highlight => p.fill(r, D2D1_COLOR_F { a: 0.45, ..c }),
                Tool::Pen => {
                    let pts: Vec<_> = self.an.pen.iter().map(|q| sc(*q)).collect();
                    for pair in pts.windows(2) {
                        p.line(pair[0], pair[1], w, c);
                    }
                    for q in &pts {
                        p.circle(*q, w / 2.0, c);
                    }
                }
                Tool::Text | Tool::Step => {}
            }
        }
        if let Some((at, text)) = &self.an.typing {
            let probe = self.new_mark(Shape::Text {
                at: *at,
                text: String::new(),
            });
            let fs = probe.font_size() * k;
            let (x, y) = sc(*at);
            let Ok(fmt) = self.mark_format(fs) else {
                return;
            };
            let r = R::new(x, y, d.r.max(x + 1.0), y + annotate::LINE_HEIGHT * fs);
            let shown = format!("{text}|");
            let halo = color_of(annotate::contrast(COLORS[self.an.color]));
            let o = (fs * 0.07).max(1.0);
            for (dx, dy) in [
                (-o, 0.0),
                (o, 0.0),
                (0.0, -o),
                (0.0, o),
                (-o, -o),
                (o, o),
                (-o, o),
                (o, -o),
            ] {
                p.text(
                    &fmt,
                    &shown,
                    R::new(r.l + dx, r.t + dy, r.r + dx, r.b + dy),
                    halo,
                );
            }
            p.text(&fmt, &shown, r, c);
        }
    }

    /// Format DirectWrite du texte des annotations : même police, même graisse
    /// et même ligne de base que le rendu final.
    fn mark_format(&self, size: f32) -> Result<IDWriteTextFormat> {
        let size = size.max(1.0);
        // SAFETY: chaînes statiques terminées par zéro, taille positive.
        unsafe {
            let f = self.dwrite.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("fr-fr"),
            )?;
            f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetLineSpacing(
                DWRITE_LINE_SPACING_METHOD_UNIFORM,
                annotate::LINE_HEIGHT * size,
                annotate::BASELINE * size,
            )?;
            Ok(f)
        }
    }
}
