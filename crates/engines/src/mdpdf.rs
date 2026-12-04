//! Blocs Markdown → PDF A4 mis en page : titres, paragraphes justifiés à
//! gauche, gras, italique, code, liens (en bleu), listes, citations, blocs de
//! code, tableaux et filets.
//!
//! Polices standard du PDF (Helvetica, Courier : aucune police intégrée,
//! fichier léger) en codage WinAnsi ; les caractères hors de ce jeu
//! s'affichent « ? ». Les largeurs d'Helvetica (métriques Adobe) servent au
//! renvoi à la ligne.

use crate::markdown::{marker_text, Block, Marker, Span};
use pdf_writer::{Content, Finish, Name, Pdf as PdfWriter, Rect as PdfRect, Ref, Str};

const W: f32 = 595.0;
const H: f32 = 842.0;
const MARGIN: f32 = 56.0;
const BODY: f32 = 10.5;

/// Largeurs Helvetica (1/1000 em), caractères 32 à 126.
const HELV: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// Largeurs Helvetica-Bold, caractères 32 à 126.
const HELV_BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];

/// Police d'un morceau de texte.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Font {
    Regular,
    Bold,
    Italic,
    BoldItalic,
    Mono,
}

impl Font {
    fn name(self) -> &'static [u8] {
        match self {
            Font::Regular => b"F1",
            Font::Bold => b"F2",
            Font::Italic => b"F3",
            Font::BoldItalic => b"F4",
            Font::Mono => b"F5",
        }
    }

    fn of(s: &Span, bold: bool) -> Font {
        match (s.code, s.bold || bold, s.italic || s.image.is_some()) {
            (true, _, _) => Font::Mono,
            (_, true, true) => Font::BoldItalic,
            (_, true, false) => Font::Bold,
            (_, false, true) => Font::Italic,
            _ => Font::Regular,
        }
    }

    /// Largeur d'un octet WinAnsi, en 1/1000 em.
    fn width(self, b: u8) -> f32 {
        if self == Font::Mono {
            return 600.0;
        }
        let bold = matches!(self, Font::Bold | Font::BoldItalic);
        let base = match b {
            32..=126 => b,
            // Lettres accentuées : largeur de la lettre de base (approchée).
            0xC0..=0xC5 => b'A',
            0xC7 => b'C',
            0xC8..=0xCB => b'E',
            0xCC..=0xCF => b'I',
            0xD1 => b'N',
            0xD2..=0xD6 | 0xD8 => b'O',
            0xD9..=0xDC => b'U',
            0xDD => b'Y',
            0xE0..=0xE5 => b'a',
            0xE7 => b'c',
            0xE8..=0xEB => b'e',
            0xEC..=0xEF => b'i',
            0xF1 => b'n',
            0xF2..=0xF6 | 0xF8 => b'o',
            0xF9..=0xFC => b'u',
            0xFD | 0xFF => b'y',
            0x85 => return 1000.0, // …
            0x97 => return 1000.0, // —
            0x8C | 0xC6 => return 1000.0,
            0x9C | 0xE6 => return 944.0,
            _ => return 556.0,
        };
        let i = (base - 32) as usize;
        if bold {
            HELV_BOLD[i] as f32
        } else {
            HELV[i] as f32
        }
    }
}

/// Mot (ou espace) prêt à placer.
#[derive(Clone)]
struct Piece {
    bytes: Vec<u8>,
    font: Font,
    link: bool,
    width: f32,
    space: bool,
    newline: bool,
}

fn win_ansi_bytes(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| match c {
            '\t' => b' ',
            '☑' => b'x',
            '☐' => b'-',
            '−' => b'-',
            '‐' | '‑' | '‒' => b'-',
            '′' => b'\'',
            '″' => b'"',
            '→' => b'>',
            '←' => b'<',
            '×' => 0xD7,
            '\u{2009}' | '\u{202F}' | '\u{2007}' => 0xA0,
            c if c.is_control() => b' ',
            c => crate::pdf::win_ansi(c),
        })
        .collect()
}

/// Découpe les morceaux en mots et espaces mesurés pour `size`.
fn pieces(spans: &[Span], size: f32, bold: bool) -> Vec<Piece> {
    let mut out = Vec::new();
    for s in spans {
        let font = Font::of(s, bold);
        let text = if s.image.is_some() {
            format!("[{}]", if s.text.is_empty() { "image" } else { &s.text })
        } else {
            s.text.clone()
        };
        for (k, line) in text.split('\n').enumerate() {
            if k > 0 {
                out.push(Piece {
                    bytes: Vec::new(),
                    font,
                    link: false,
                    width: 0.0,
                    space: false,
                    newline: true,
                });
            }
            let mut word = String::new();
            let push_word = |w: &mut String, out: &mut Vec<Piece>| {
                if w.is_empty() {
                    return;
                }
                let bytes = win_ansi_bytes(w);
                let width = bytes.iter().map(|&b| font.width(b)).sum::<f32>() * size / 1000.0;
                out.push(Piece {
                    bytes,
                    font,
                    link: s.link.is_some(),
                    width,
                    space: false,
                    newline: false,
                });
                w.clear();
            };
            for c in line.chars() {
                if c == ' ' || c == '\t' {
                    push_word(&mut word, &mut out);
                    out.push(Piece {
                        bytes: vec![b' '],
                        font,
                        link: s.link.is_some(),
                        width: font.width(b' ') * size / 1000.0,
                        space: true,
                        newline: false,
                    });
                } else {
                    word.push(c);
                }
            }
            push_word(&mut word, &mut out);
        }
    }
    out
}

/// Renvoie les morceaux à la ligne dans `max_w` (un mot trop long est coupé).
fn wrap(pieces: Vec<Piece>, max_w: f32, size: f32) -> Vec<Vec<Piece>> {
    let mut lines: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut x = 0.0;
    for p in pieces {
        if p.newline {
            lines.push(Vec::new());
            x = 0.0;
            continue;
        }
        if p.space {
            if x > 0.0 {
                x += p.width;
                lines.last_mut().unwrap().push(p);
            }
            continue;
        }
        if x + p.width > max_w && x > 0.0 {
            // Espaces de fin de ligne retirées.
            let line = lines.last_mut().unwrap();
            while line.last().is_some_and(|l| l.space) {
                line.pop();
            }
            lines.push(Vec::new());
            x = 0.0;
        }
        if p.width > max_w {
            // Mot plus long que la ligne : coupé par caractères.
            let mut cur = Vec::new();
            let mut w = 0.0;
            for &b in &p.bytes {
                let cw = p.font.width(b) * size / 1000.0;
                if w + cw > max_w && !cur.is_empty() {
                    lines.last_mut().unwrap().push(Piece {
                        bytes: std::mem::take(&mut cur),
                        width: w,
                        ..p.clone()
                    });
                    lines.push(Vec::new());
                    w = 0.0;
                }
                cur.push(b);
                w += cw;
            }
            x = w;
            lines.last_mut().unwrap().push(Piece {
                bytes: cur,
                width: w,
                ..p
            });
            continue;
        }
        x += p.width;
        lines.last_mut().unwrap().push(p);
    }
    for l in &mut lines {
        while l.last().is_some_and(|p| p.space) {
            l.pop();
        }
    }
    lines
}

/// Élément de page déjà placé.
enum Draw {
    Text {
        x: f32,
        y: f32,
        size: f32,
        pieces: Vec<Piece>,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        gray: f32,
    },
    Line {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        width: f32,
        gray: f32,
    },
}

struct Layout {
    pages: Vec<Vec<Draw>>,
    /// Position verticale (du haut) dans la page en cours.
    y: f32,
}

impl Layout {
    fn new() -> Layout {
        Layout {
            pages: vec![Vec::new()],
            y: MARGIN,
        }
    }

    /// Réserve `h` points ; nouvelle page si nécessaire.
    fn room(&mut self, h: f32) {
        if self.y + h > H - MARGIN && self.y > MARGIN + 0.5 {
            self.pages.push(Vec::new());
            self.y = MARGIN;
        }
    }

    fn draw(&mut self, d: Draw) {
        self.pages.last_mut().unwrap().push(d);
    }

    fn space(&mut self, h: f32) {
        if self.y > MARGIN + 0.5 {
            self.y += h;
        }
    }

    /// Lignes de texte à partir de `x`, avec un fond ou un filet facultatif.
    fn lines(&mut self, lines: Vec<Vec<Piece>>, x: f32, size: f32, lead: f32, deco: Deco) {
        for l in lines {
            self.room(lead);
            let top = self.y;
            match deco {
                Deco::None => {}
                Deco::Shade(w) => self.draw(Draw::Rect {
                    x: x - 6.0,
                    y: top,
                    w,
                    h: lead,
                    gray: 0.95,
                }),
                Deco::Bar => self.draw(Draw::Line {
                    x0: x - 10.0,
                    y0: top,
                    x1: x - 10.0,
                    y1: top + lead,
                    width: 2.0,
                    gray: 0.75,
                }),
            }
            let baseline = top + lead * 0.5 + size * 0.35;
            if !l.is_empty() {
                self.draw(Draw::Text {
                    x,
                    y: baseline,
                    size,
                    pieces: l,
                });
            }
            self.y += lead;
        }
    }
}

#[derive(Clone, Copy)]
enum Deco {
    None,
    Shade(f32),
    Bar,
}

/// Met les blocs en page et écrit le PDF.
pub fn to_pdf(blocks: &[Block]) -> Vec<u8> {
    let text_w = W - 2.0 * MARGIN;
    let mut lay = Layout::new();
    let mut prev_item = false;
    for b in blocks {
        let is_item = matches!(b, Block::Item { .. });
        if !(is_item && prev_item) {
            lay.space(BODY * 0.7);
        }
        prev_item = is_item;
        match b {
            Block::Heading(level, spans) => {
                let size = match level {
                    1 => 22.0,
                    2 => 17.0,
                    3 => 14.0,
                    4 => 12.0,
                    _ => BODY,
                };
                lay.space(size * 0.5);
                let lines = wrap(pieces(spans, size, true), text_w, size);
                // Un titre ne reste pas seul en bas de page.
                lay.room(size * 1.25 * lines.len() as f32 + BODY * 3.0);
                lay.lines(lines, MARGIN, size, size * 1.25, Deco::None);
                if *level <= 2 {
                    let y = lay.y + 2.0;
                    lay.draw(Draw::Line {
                        x0: MARGIN,
                        y0: y,
                        x1: W - MARGIN,
                        y1: y,
                        width: 0.6,
                        gray: 0.8,
                    });
                    lay.y += 4.0;
                }
            }
            Block::Para(spans) => {
                let lines = wrap(pieces(spans, BODY, false), text_w, BODY);
                lay.lines(lines, MARGIN, BODY, BODY * 1.45, Deco::None);
            }
            Block::Quote(spans) => {
                let x = MARGIN + 16.0;
                let lines = wrap(pieces(spans, BODY, false), W - MARGIN - x, BODY);
                lay.lines(lines, x, BODY, BODY * 1.45, Deco::Bar);
            }
            Block::Item {
                depth,
                marker,
                spans,
            } => {
                let indent = MARGIN + 18.0 * (*depth as f32 - 1.0);
                let x = indent + 16.0;
                let mut lines = wrap(pieces(spans, BODY, false), W - MARGIN - x, BODY);
                if lines.is_empty() {
                    lines.push(Vec::new());
                }
                let lead = BODY * 1.45;
                lay.room(lead);
                if let Some(Marker::Task(done)) = marker {
                    // Case à cocher dessinée : les polices standard du PDF
                    // n'ont pas ☐ ni ☑.
                    let base = lay.y + lead * 0.5 + BODY * 0.35;
                    let (x0, y0, s) = (indent + 2.0, base - 7.5, 8.0);
                    let edges = [
                        (x0, y0, x0 + s, y0),
                        (x0 + s, y0, x0 + s, y0 + s),
                        (x0 + s, y0 + s, x0, y0 + s),
                        (x0, y0 + s, x0, y0),
                    ];
                    for (a, b, c, d) in edges {
                        lay.draw(Draw::Line {
                            x0: a,
                            y0: b,
                            x1: c,
                            y1: d,
                            width: 0.7,
                            gray: 0.25,
                        });
                    }
                    if *done {
                        for (a, b, c, d) in [
                            (x0 + 1.6, y0 + 4.2, x0 + 3.4, y0 + 6.2),
                            (x0 + 3.4, y0 + 6.2, x0 + 6.6, y0 + 1.6),
                        ] {
                            lay.draw(Draw::Line {
                                x0: a,
                                y0: b,
                                x1: c,
                                y1: d,
                                width: 1.1,
                                gray: 0.1,
                            });
                        }
                    }
                } else if marker.is_some() {
                    let m = marker_text(*marker);
                    let p = pieces(&[Span::plain(m.trim_end())], BODY, false);
                    let top = lay.y;
                    lay.draw(Draw::Text {
                        x: indent + 2.0,
                        y: top + lead * 0.5 + BODY * 0.35,
                        size: BODY,
                        pieces: p,
                    });
                }
                lay.lines(lines, x, BODY, lead, Deco::None);
            }
            Block::Code { text, .. } => {
                let size = 9.0;
                let x = MARGIN + 8.0;
                let max_w = W - MARGIN - 8.0 - x;
                let mut lines = Vec::new();
                for l in text.split('\n') {
                    let p = pieces(
                        &[Span {
                            text: l.replace('\t', "    "),
                            code: true,
                            ..Default::default()
                        }],
                        size,
                        false,
                    );
                    // Les espaces de tête comptent dans le code.
                    let mut wrapped = wrap_code(p, max_w);
                    if wrapped.is_empty() {
                        wrapped.push(Vec::new());
                    }
                    lines.extend(wrapped);
                }
                lay.lines(lines, x, size, size * 1.4, Deco::Shade(W - 2.0 * MARGIN));
            }
            Block::Rule => {
                lay.room(10.0);
                let y = lay.y + 4.0;
                lay.draw(Draw::Line {
                    x0: MARGIN,
                    y0: y,
                    x1: W - MARGIN,
                    y1: y,
                    width: 0.8,
                    gray: 0.7,
                });
                lay.y += 8.0;
            }
            Block::Table { head, rows } => {
                let cols = rows
                    .iter()
                    .map(Vec::len)
                    .chain(std::iter::once(head.len()))
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let col_w = text_w / cols as f32;
                let size = 9.5;
                let lead = size * 1.35;
                for (r, row) in std::iter::once(head).chain(rows).enumerate() {
                    let bold = r == 0;
                    let cells: Vec<Vec<Vec<Piece>>> = (0..cols)
                        .map(|c| {
                            let spans = row.get(c).cloned().unwrap_or_default();
                            wrap(pieces(&spans, size, bold), col_w - 8.0, size)
                        })
                        .collect();
                    let n = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
                    let h = n as f32 * lead + 4.0;
                    lay.room(h);
                    let top = lay.y;
                    if bold {
                        lay.draw(Draw::Rect {
                            x: MARGIN,
                            y: top,
                            w: text_w,
                            h,
                            gray: 0.93,
                        });
                    }
                    for (c, lines) in cells.into_iter().enumerate() {
                        let x = MARGIN + c as f32 * col_w + 4.0;
                        for (i, l) in lines.into_iter().enumerate() {
                            if l.is_empty() {
                                continue;
                            }
                            lay.draw(Draw::Text {
                                x,
                                y: top + 2.0 + i as f32 * lead + lead * 0.5 + size * 0.35,
                                size,
                                pieces: l,
                            });
                        }
                    }
                    lay.draw(Draw::Line {
                        x0: MARGIN,
                        y0: top + h,
                        x1: W - MARGIN,
                        y1: top + h,
                        width: 0.5,
                        gray: 0.75,
                    });
                    lay.y = top + h;
                }
            }
        }
    }
    write(lay.pages)
}

/// Lignes de code : coupées au caractère, espaces conservées.
fn wrap_code(pieces: Vec<Piece>, max_w: f32) -> Vec<Vec<Piece>> {
    let bytes: Vec<u8> = pieces.iter().flat_map(|p| p.bytes.clone()).collect();
    if bytes.is_empty() {
        return Vec::new();
    }
    let per = ((max_w / (0.6 * 9.0)).floor() as usize).max(1);
    bytes
        .chunks(per)
        .map(|c| {
            vec![Piece {
                bytes: c.to_vec(),
                font: Font::Mono,
                link: false,
                width: c.len() as f32 * 0.6 * 9.0,
                space: false,
                newline: false,
            }]
        })
        .collect()
}

fn write(pages: Vec<Vec<Draw>>) -> Vec<u8> {
    let mut pdf = PdfWriter::new();
    let catalog = Ref::new(1);
    let tree = Ref::new(2);
    let fonts: [(Font, &[u8]); 5] = [
        (Font::Regular, b"Helvetica"),
        (Font::Bold, b"Helvetica-Bold"),
        (Font::Italic, b"Helvetica-Oblique"),
        (Font::BoldItalic, b"Helvetica-BoldOblique"),
        (Font::Mono, b"Courier"),
    ];
    let mut font_refs = Vec::new();
    for (i, (f, base)) in fonts.iter().enumerate() {
        let r = Ref::new(3 + i as i32);
        pdf.type1_font(r)
            .base_font(Name(base))
            .encoding_predefined(Name(b"WinAnsiEncoding"));
        font_refs.push((*f, r));
    }
    let mut next = 3 + fonts.len() as i32;
    let mut page_ids = Vec::new();
    for page in &pages {
        let (page_id, content_id) = (Ref::new(next), Ref::new(next + 1));
        next += 2;
        let mut c = Content::new();
        for d in page {
            match d {
                Draw::Rect { x, y, w, h, gray } => {
                    c.set_fill_gray(*gray);
                    c.rect(*x, H - y - h, *w, *h);
                    c.fill_nonzero();
                }
                Draw::Line {
                    x0,
                    y0,
                    x1,
                    y1,
                    width,
                    gray,
                } => {
                    c.set_stroke_gray(*gray);
                    c.set_line_width(*width);
                    c.move_to(*x0, H - y0);
                    c.line_to(*x1, H - y1);
                    c.stroke();
                }
                Draw::Text { x, y, size, pieces } => {
                    let mut cx = *x;
                    c.begin_text();
                    let mut cur: Option<(Font, bool)> = None;
                    for p in pieces {
                        if cur != Some((p.font, p.link)) {
                            c.set_font(Name(p.font.name()), *size);
                            if p.link {
                                c.set_fill_rgb(0.02, 0.36, 0.78);
                            } else {
                                c.set_fill_gray(0.1);
                            }
                            cur = Some((p.font, p.link));
                        }
                        c.set_text_matrix([1.0, 0.0, 0.0, 1.0, cx, H - y]);
                        c.show(Str(&p.bytes));
                        cx += p.width;
                    }
                    c.end_text();
                }
            }
        }
        let raw = c.finish();
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
        pdf.stream(content_id, &packed)
            .filter(pdf_writer::Filter::FlateDecode);
        let mut pg = pdf.page(page_id);
        pg.media_box(PdfRect::new(0.0, 0.0, W, H));
        pg.parent(tree);
        pg.contents(content_id);
        let mut res = pg.resources();
        let mut fs = res.fonts();
        for (f, r) in &font_refs {
            fs.pair(Name(f.name()), *r);
        }
        fs.finish();
        res.finish();
        pg.finish();
        page_ids.push(page_id);
    }
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);
    pdf.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parse;

    #[test]
    fn markdown_vers_pdf_lisible() {
        let mut md =
            String::from("# Rapport été\n\nUn **paragraphe** avec un [lien](https://x.fr).\n\n");
        for i in 0..120 {
            md.push_str(&format!("- élément {i}\n"));
        }
        md.push_str(
            "\n```\nfn main() { println!(\"bonjour\"); }\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
        );
        let bytes = to_pdf(&parse(&md));
        let doc = crate::pdf::Document::open_bytes(bytes).unwrap();
        assert!(doc.page_count() >= 2, "120 éléments : plusieurs pages");
        let text = doc.extract_text();
        for want in [
            "Rapport",
            "paragraphe",
            "lien",
            "élément 0",
            "élément 119",
            "println",
            "A",
        ] {
            assert!(text.contains(want), "{want} absent de : {text}");
        }
    }

    #[test]
    fn mot_trop_long_coupe() {
        let p = pieces(&[Span::plain("a".repeat(500))], BODY, false);
        let lines = wrap(p, 100.0, BODY);
        assert!(lines.len() > 5);
        for l in &lines {
            let w: f32 = l.iter().map(|p| p.width).sum();
            assert!(w <= 100.0 + 0.01, "{w}");
        }
    }
}
