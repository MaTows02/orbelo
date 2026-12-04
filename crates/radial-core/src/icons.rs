//! Icônes vectorielles du menu radial : tracés dessinés pour Orbelo sur une
//! grille de 24 × 24, en traits arrondis (épaisseur [`STROKE`]), et un petit
//! lecteur de la syntaxe des chemins SVG (`M L H V C A Z`, absolus et relatifs)
//! qui les convertit en segments absolus pour Direct2D.

/// Côté de la grille des icônes.
pub const GRID: f32 = 24.0;
/// Épaisseur du trait, en unités de la grille.
pub const STROKE: f32 = 1.75;

const PICTURE: &str = "M4 6.5A2.5 2.5 0 0 1 6.5 4h11A2.5 2.5 0 0 1 20 6.5v11a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 4 17.5z M4.5 16.5l4.5-4.5 3.5 3.5 2.5-2.5 4.5 4.5 M16.5 8.5a1.5 1.5 0 1 0-3 0 1.5 1.5 0 1 0 3 0z";
const DOCUMENT: &str = "M6.5 3.5h7l4 4v11a2 2 0 0 1-2 2h-9a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2z M13.5 3.5v4h4 M8.5 13h7 M8.5 16.5h5";
const TEXT: &str = "M5 6h14 M5 10h14 M5 14h10 M5 18h7";
const TILE: &str = "M5 7.5A2.5 2.5 0 0 1 7.5 5h9A2.5 2.5 0 0 1 19 7.5v9a2.5 2.5 0 0 1-2.5 2.5h-9A2.5 2.5 0 0 1 5 16.5z M9.5 12a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0z";
const CROP: &str = "M7 3v12.5A1.5 1.5 0 0 0 8.5 17H21 M3 7h12.5A1.5 1.5 0 0 1 17 8.5V21";
const BACKGROUND: &str = "M3.5 6A2.5 2.5 0 0 1 6 3.5h12A2.5 2.5 0 0 1 20.5 6v12a2.5 2.5 0 0 1-2.5 2.5H6A2.5 2.5 0 0 1 3.5 18z M8 9.5A1.5 1.5 0 0 1 9.5 8h5A1.5 1.5 0 0 1 16 9.5v5a1.5 1.5 0 0 1-1.5 1.5h-5A1.5 1.5 0 0 1 8 14.5z";
const PENCIL: &str = "M4 20l1-4L15.5 5.5a2.1 2.1 0 0 1 3 3L8 19z M13.5 7.5l3 3";
const RESIZE: &str = "M14 4h6v6 M20 4l-7 7 M10 20H4v-6 M4 20l7-7";
const REDACT: &str = "M3.5 7A2.5 2.5 0 0 1 6 4.5h12A2.5 2.5 0 0 1 20.5 7v10a2.5 2.5 0 0 1-2.5 2.5H6A2.5 2.5 0 0 1 3.5 17z M7.5 10h9v1H7.5z M7.5 13.5h5v1h-5z";
const COMPRESS: &str = "M12 3v6 M9 6l3 3 3-3 M12 21v-6 M9 18l3-3 3 3 M5 12h14";
const ROTATE: &str = "M19.5 12a7.5 7.5 0 1 1-2.2-5.3 M19.5 4.5v4h-4";
const TABLE: &str = "M4 6.5A2.5 2.5 0 0 1 6.5 4h11A2.5 2.5 0 0 1 20 6.5v11a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 4 17.5z M4 9.5h16 M4 14.5h16 M10 9.5V20";
const AUDIO: &str = "M9 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0z M9 18V5.5l11-2v12 M20 15.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0z M9 9.5l11-2";
const ARCHIVE: &str = "M4 5.5A1.5 1.5 0 0 1 5.5 4h13A1.5 1.5 0 0 1 20 5.5V8H4z M5 8v10.5A1.5 1.5 0 0 0 6.5 20h11a1.5 1.5 0 0 0 1.5-1.5V8 M10 12h4";
const EXTRACT: &str = "M4 13v5.5A1.5 1.5 0 0 0 5.5 20h13a1.5 1.5 0 0 0 1.5-1.5V13 M4 13h4.5l1 2h5l1-2H20 M12 3v8 M8.5 7.5L12 11l3.5-3.5";
const MARKDOWN: &str = "M3 6.5A2.5 2.5 0 0 1 5.5 4h13A2.5 2.5 0 0 1 21 6.5v11a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 17.5z M6.5 15V9l2.5 3 2.5-3v6 M16.5 9v6 M14.5 13l2 2 2-2";
const CODE: &str = "M8.5 7L3.5 12l5 5 M15.5 7l5 5-5 5 M13.5 5l-3 14";
const STRIP: &str = "M3.5 4.5h5.7l6.3 6.3a1.6 1.6 0 0 1 0 2.3l-3.4 3.4a1.6 1.6 0 0 1-2.3 0l-6.3-6.3z M7 8h.01 M17.5 17.5l3.5 3.5 M21 17.5l-3.5 3.5";

/// Tracé de l'icône d'une action (identifiant du registre des moteurs).
pub fn path(id: &str) -> Option<&'static str> {
    Some(match id {
        "to.pdf" | "text.pdf" | "doc.pdf" | "md.docx" => DOCUMENT,
        "to.md" => MARKDOWN,
        "md.html" => CODE,
        "to.txt" | "doc.txt" => TEXT,
        "sheet.csv" | "to.xlsx" => TABLE,
        "audio.wav" => AUDIO,
        "to.zip" => ARCHIVE,
        "archive.extract" => EXTRACT,
        "to.ico" => TILE,
        s if s.starts_with("to.") => PICTURE,
        "edit.crop" => CROP,
        "edit.background" => BACKGROUND,
        "edit.annotate" => PENCIL,
        "edit.resize" => RESIZE,
        "edit.redact" => REDACT,
        "edit.compress" => COMPRESS,
        "edit.rotate" => ROTATE,
        "edit.strip" => STRIP,
        _ => return None,
    })
}

/// Segment absolu d'un tracé.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Cubic([f32; 6]),
    /// Arc elliptique SVG : rayons, rotation (degrés), grand arc, sens horaire, arrivée.
    Arc {
        r: (f32, f32),
        rot: f32,
        large: bool,
        sweep: bool,
        to: (f32, f32),
    },
    Close,
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len()
            && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',')
        {
            self.i += 1;
        }
    }
    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }
    fn at_number(&mut self) -> bool {
        self.skip();
        matches!(self.s.get(self.i), Some(&c) if c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.'))
    }
    fn number(&mut self) -> Option<f32> {
        self.skip();
        let start = self.i;
        let mut seen_dot = false;
        let mut seen_exp = false;
        if matches!(self.s.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        while let Some(&c) = self.s.get(self.i) {
            match c {
                b'0'..=b'9' => {}
                b'.' if !seen_dot && !seen_exp => seen_dot = true,
                b'e' | b'E' if !seen_exp => {
                    seen_exp = true;
                    if matches!(self.s.get(self.i + 1), Some(b'-' | b'+')) {
                        self.i += 1;
                    }
                }
                _ => break,
            }
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i])
            .ok()?
            .parse()
            .ok()
    }
    /// Drapeau d'arc : un seul caractère 0 ou 1 (peut être collé au suivant).
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let c = *self.s.get(self.i)?;
        self.i += 1;
        match c {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }
}

/// Lit un chemin SVG ; `None` si la syntaxe est invalide.
pub fn parse(d: &str) -> Option<Vec<Seg>> {
    let mut lx = Lexer {
        s: d.as_bytes(),
        i: 0,
    };
    let mut out = Vec::new();
    let (mut cur, mut start) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
    let mut cmd = lx.command()?;
    loop {
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { cur } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            b'M' => {
                let p = (base.0 + lx.number()?, base.1 + lx.number()?);
                out.push(Seg::Move(p.0, p.1));
                cur = p;
                start = p;
                // Coordonnées suivantes implicites : des lignes.
                cmd = if rel { b'l' } else { b'L' };
                if !lx.at_number() {
                    cmd = match lx.command() {
                        Some(c) => c,
                        None => break,
                    };
                }
                continue;
            }
            b'L' => {
                let p = (base.0 + lx.number()?, base.1 + lx.number()?);
                out.push(Seg::Line(p.0, p.1));
                cur = p;
            }
            b'H' => {
                let x = base.0 + lx.number()?;
                out.push(Seg::Line(x, cur.1));
                cur.0 = x;
            }
            b'V' => {
                let y = base.1 + lx.number()?;
                out.push(Seg::Line(cur.0, y));
                cur.1 = y;
            }
            b'C' => {
                let mut v = [0.0; 6];
                for k in 0..3 {
                    v[2 * k] = base.0 + lx.number()?;
                    v[2 * k + 1] = base.1 + lx.number()?;
                }
                out.push(Seg::Cubic(v));
                cur = (v[4], v[5]);
            }
            b'A' => {
                let r = (lx.number()?.abs(), lx.number()?.abs());
                let rot = lx.number()?;
                let large = lx.flag()?;
                let sweep = lx.flag()?;
                let to = (base.0 + lx.number()?, base.1 + lx.number()?);
                out.push(Seg::Arc {
                    r,
                    rot,
                    large,
                    sweep,
                    to,
                });
                cur = to;
            }
            b'Z' => {
                out.push(Seg::Close);
                cur = start;
                cmd = match lx.command() {
                    Some(c) => c,
                    None => {
                        lx.skip();
                        if lx.i < lx.s.len() {
                            return None;
                        }
                        break;
                    }
                };
                continue;
            }
            _ => return None,
        }
        if !lx.at_number() {
            cmd = match lx.command() {
                Some(c) => c,
                None => {
                    lx.skip();
                    if lx.i < lx.s.len() {
                        return None;
                    }
                    break;
                }
            };
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syntaxe() {
        let s = parse("M1 2h3v4l-1-1z m2 0 1 1").unwrap();
        assert_eq!(
            s,
            vec![
                Seg::Move(1.0, 2.0),
                Seg::Line(4.0, 2.0),
                Seg::Line(4.0, 6.0),
                Seg::Line(3.0, 5.0),
                Seg::Close,
                // Relatif après Z : depuis le début du sous-chemin, puis ligne implicite.
                Seg::Move(3.0, 2.0),
                Seg::Line(4.0, 3.0),
            ]
        );
        // Drapeaux d'arc collés et nombres sans séparateur (.5.5).
        let a = parse("M0 0a2 2 0 011.5.5").unwrap();
        assert_eq!(
            a[1],
            Seg::Arc {
                r: (2.0, 2.0),
                rot: 0.0,
                large: false,
                sweep: true,
                to: (1.5, 0.5)
            }
        );
        assert!(
            parse("M0 0 Q1 1 2 2").is_none(),
            "commande non prise en charge"
        );
        assert!(parse("M0").is_none());
        assert!(parse("").is_none());
    }

    #[test]
    fn toutes_les_icones_sont_valides_et_dans_la_grille() {
        let ids = [
            "to.md",
            "md.html",
            "md.docx",
            "to.jpg",
            "to.pdf",
            "text.pdf",
            "to.txt",
            "to.ico",
            "edit.crop",
            "edit.background",
            "edit.annotate",
            "edit.resize",
            "edit.redact",
            "edit.compress",
            "edit.rotate",
            "edit.strip",
            "doc.pdf",
            "doc.txt",
            "sheet.csv",
            "to.xlsx",
            "audio.wav",
            "to.zip",
            "archive.extract",
        ];
        for id in ids {
            let segs = parse(path(id).unwrap()).unwrap_or_else(|| panic!("{id} illisible"));
            assert!(matches!(segs[0], Seg::Move(..)), "{id}");
            for s in segs {
                let pts: Vec<(f32, f32)> = match s {
                    Seg::Move(x, y) | Seg::Line(x, y) => vec![(x, y)],
                    Seg::Cubic(v) => vec![(v[0], v[1]), (v[2], v[3]), (v[4], v[5])],
                    Seg::Arc { to, .. } => vec![to],
                    Seg::Close => vec![],
                };
                for (x, y) in pts {
                    assert!(
                        (0.0..=GRID).contains(&x) && (0.0..=GRID).contains(&y),
                        "{id} : {x},{y}"
                    );
                }
            }
        }
        assert!(path("inconnu").is_none());
    }
}
