//! Géométrie de la sélection de recadrage, indépendante de Windows (testée sur
//! toutes les plateformes). Coordonnées en pixels de l'image **originale** ;
//! l'éditeur ne fait que convertir depuis et vers l'écran.
//!
//! Aucune fonction ne panique, quelles que soient les entrées : elles sont
//! appelées depuis une procédure de fenêtre, où une panique ferait tomber le
//! processus.

/// Partie de la sélection saisie à la souris.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// Déplacement de toute la sélection.
    Move,
    /// 0 haut-gauche, 1 haut-droite, 2 bas-droite, 3 bas-gauche.
    Corner(u8),
    /// 0 haut, 1 droite, 2 bas, 3 gauche.
    Edge(u8),
    /// Nouvelle sélection tirée depuis le point cliqué.
    New,
}

/// Taille minimale d'une sélection, en pixels de l'original.
const MIN: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropBox {
    pub full: (u32, u32),
    /// Ratio imposé (largeur, hauteur) ou libre.
    pub ratio: Option<(u32, u32)>,
    /// x0, y0, x1, y1.
    pub r: [f32; 4],
}

/// Plus grand rectangle (x, y, w, h) de ratio `r` centré dans `w × h`.
pub fn centered(w: u32, h: u32, r: (u32, u32)) -> (u32, u32, u32, u32) {
    let (rw, rh) = (r.0.max(1) as u64, r.1.max(1) as u64);
    let (w64, h64) = (w as u64, h as u64);
    let (cw, ch) = if w64 * rh > h64 * rw {
        ((h64 * rw / rh) as u32, h)
    } else {
        (w, (w64 * rh / rw) as u32)
    };
    ((w - cw) / 2, (h - ch) / 2, cw.max(1), ch.max(1))
}

fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    v.max(lo).min(hi.max(lo))
}

impl CropBox {
    /// Sélection couvrant toute l'image, ratio libre.
    pub fn new(full: (u32, u32)) -> Self {
        let full = (full.0.max(1), full.1.max(1));
        CropBox {
            full,
            ratio: None,
            r: [0.0, 0.0, full.0 as f32, full.1 as f32],
        }
    }

    pub fn reset(&mut self) {
        *self = CropBox::new(self.full);
    }

    /// Impose un ratio : la sélection devient le plus grand rectangle centré.
    pub fn set_ratio(&mut self, ratio: Option<(u32, u32)>) {
        self.ratio = ratio;
        if let Some(r) = ratio {
            let (x, y, w, h) = centered(self.full.0, self.full.1, r);
            self.r = [x as f32, y as f32, (x + w) as f32, (y + h) as f32];
        }
    }

    fn k(&self) -> Option<f32> {
        self.ratio.map(|(a, b)| a.max(1) as f32 / b.max(1) as f32)
    }

    fn size(&self) -> (f32, f32) {
        (self.full.0 as f32, self.full.1 as f32)
    }

    /// Ramène un point dans l'image.
    pub fn clamp_point(&self, p: (f32, f32)) -> (f32, f32) {
        let (fw, fh) = self.size();
        (clamp(p.0, 0.0, fw), clamp(p.1, 0.0, fh))
    }

    /// Rectangle tiré du point fixe `a` vers `m`, ratio respecté, dans l'image.
    fn rect_from(&self, a: (f32, f32), m: (f32, f32)) -> [f32; 4] {
        let (fw, fh) = self.size();
        let (sx, sy) = (m.0 >= a.0, m.1 >= a.1);
        let max_w = if sx { fw - a.0 } else { a.0 }.max(0.0);
        let max_h = if sy { fh - a.1 } else { a.1 }.max(0.0);
        let (mut w, mut h) = ((m.0 - a.0).abs(), (m.1 - a.1).abs());
        match self.k() {
            Some(k) => {
                if w / k > h {
                    h = w / k;
                } else {
                    w = h * k;
                }
                if w < MIN {
                    w = MIN;
                    h = w / k;
                }
                if w > max_w {
                    w = max_w;
                    h = w / k;
                }
                if h > max_h {
                    h = max_h;
                    w = h * k;
                }
            }
            None => {
                w = clamp(w, MIN.min(max_w), max_w);
                h = clamp(h, MIN.min(max_h), max_h);
            }
        }
        let (x0, x1) = if sx { (a.0, a.0 + w) } else { (a.0 - w, a.0) };
        let (y0, y1) = if sy { (a.1, a.1 + h) } else { (a.1 - h, a.1) };
        [x0, y0, x1, y1]
    }

    /// Applique un glisser : `start` est la sélection au clic, `anchor` le
    /// point cliqué et `m` le point courant (coordonnées image).
    pub fn drag(&mut self, grip: Grip, start: [f32; 4], anchor: (f32, f32), m: (f32, f32)) {
        let (fw, fh) = self.size();
        let m = self.clamp_point(m);
        self.r = match grip {
            Grip::Move => {
                let (w, h) = (start[2] - start[0], start[3] - start[1]);
                let x = clamp(start[0] + m.0 - anchor.0, 0.0, fw - w);
                let y = clamp(start[1] + m.1 - anchor.1, 0.0, fh - h);
                [x, y, x + w, y + h]
            }
            Grip::New => self.rect_from(self.clamp_point(anchor), m),
            Grip::Corner(i) => {
                let opposite = [
                    (start[2], start[3]),
                    (start[0], start[3]),
                    (start[0], start[1]),
                    (start[2], start[1]),
                ];
                self.rect_from(opposite[(i % 4) as usize], m)
            }
            Grip::Edge(e) => match self.k() {
                None => {
                    let mut r = start;
                    match e % 4 {
                        0 => r[1] = m.1.min(r[3] - MIN).max(0.0),
                        1 => r[2] = m.0.max(r[0] + MIN).min(fw),
                        2 => r[3] = m.1.max(r[1] + MIN).min(fh),
                        _ => r[0] = m.0.min(r[2] - MIN).max(0.0),
                    }
                    r
                }
                Some(k) => {
                    // Le côté opposé reste fixe ; l'autre dimension suit le
                    // ratio, centrée sur la sélection de départ.
                    let (cx, cy) = ((start[0] + start[2]) / 2.0, (start[1] + start[3]) / 2.0);
                    if e % 2 == 0 {
                        let fixed = if e == 0 { start[3] } else { start[1] };
                        let avail = if e == 0 { fixed } else { fh - fixed };
                        let mut h = clamp((m.1 - fixed).abs(), MIN.min(avail), avail);
                        let mut w = h * k;
                        let max_w = 2.0 * cx.min(fw - cx).max(0.0);
                        if w > max_w {
                            w = max_w;
                            h = w / k;
                        }
                        let y0 = if e == 0 { fixed - h } else { fixed };
                        [cx - w / 2.0, y0, cx + w / 2.0, y0 + h]
                    } else {
                        let fixed = if e == 3 { start[2] } else { start[0] };
                        let avail = if e == 3 { fixed } else { fw - fixed };
                        let mut w = clamp((m.0 - fixed).abs(), MIN.min(avail), avail);
                        let mut h = w / k;
                        let max_h = 2.0 * cy.min(fh - cy).max(0.0);
                        if h > max_h {
                            h = max_h;
                            w = h * k;
                        }
                        let x0 = if e == 3 { fixed - w } else { fixed };
                        [x0, cy - h / 2.0, x0 + w, cy + h / 2.0]
                    }
                }
            },
        };
    }

    /// Décale la sélection (flèches du clavier), sans sortir de l'image.
    pub fn nudge(&mut self, dx: f32, dy: f32) {
        let (fw, fh) = self.size();
        let [x0, y0, x1, y1] = self.r;
        let x = clamp(x0 + dx, 0.0, fw - (x1 - x0));
        let y = clamp(y0 + dy, 0.0, fh - (y1 - y0));
        self.r = [x, y, x + (x1 - x0), y + (y1 - y0)];
    }

    /// Sélection finale en pixels entiers (x, y, w, h), toujours dans l'image,
    /// au ratio exact quand il est imposé (à l'arrondi près).
    pub fn pixels(&self) -> (u32, u32, u32, u32) {
        let (fw, fh) = self.full;
        let r = self.r;
        let x = (r[0].round().max(0.0) as u32).min(fw - 1);
        let y = (r[1].round().max(0.0) as u32).min(fh - 1);
        let w = ((r[2] - r[0]).round().max(1.0) as u32).min(fw - x);
        let h = match self.ratio {
            Some((a, b)) => (w as f64 * b.max(1) as f64 / a.max(1) as f64).round() as u32,
            None => (r[3] - r[1]).round().max(1.0) as u32,
        };
        (x, y, w, h.clamp(1, fh - y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(c: &CropBox) {
        let [x0, y0, x1, y1] = c.r;
        let (fw, fh) = (c.full.0 as f32, c.full.1 as f32);
        assert!(
            x0 >= -0.01 && y0 >= -0.01 && x1 <= fw + 0.01 && y1 <= fh + 0.01 && x0 < x1 && y0 < y1,
            "{c:?}"
        );
    }

    #[test]
    fn ratio_centre_et_pixels_exacts() {
        let mut c = CropBox::new((1240, 1754));
        c.set_ratio(Some((1, 1)));
        assert_eq!(c.pixels(), (0, 257, 1240, 1240));
        c.set_ratio(Some((16, 9)));
        let (_, _, w, h) = c.pixels();
        assert_eq!((w, h), (1240, 698));
        c.reset();
        assert_eq!(c.pixels(), (0, 0, 1240, 1754));
    }

    #[test]
    fn coin_avec_ratio_reste_carre_et_dans_l_image() {
        let mut c = CropBox::new((800, 600));
        c.set_ratio(Some((1, 1)));
        let start = c.r;
        // Coin bas-droite tiré très loin hors de l'image.
        c.drag(
            Grip::Corner(2),
            start,
            (start[2], start[3]),
            (5000.0, 100.0),
        );
        inside(&c);
        let (_, _, w, h) = c.pixels();
        assert_eq!(w, h);
        // Coin haut-gauche ramené vers le centre.
        let start = c.r;
        c.drag(Grip::Corner(0), start, (start[0], start[1]), (400.0, 300.0));
        inside(&c);
        let (_, _, w, h) = c.pixels();
        assert_eq!(w, h);
    }

    #[test]
    fn deplacement_borne() {
        let mut c = CropBox::new((100, 100));
        c.r = [10.0, 10.0, 50.0, 50.0];
        c.drag(Grip::Move, c.r, (20.0, 20.0), (500.0, -500.0));
        assert_eq!(c.r, [60.0, 0.0, 100.0, 40.0]);
        c.nudge(-1.0, 10.0);
        assert_eq!(c.r, [59.0, 10.0, 99.0, 50.0]);
        c.nudge(1e6, 1e6);
        assert_eq!(c.r, [60.0, 60.0, 100.0, 100.0]);
    }

    #[test]
    fn bords_libres_et_ratio() {
        let mut c = CropBox::new((400, 300));
        let start = c.r;
        c.drag(Grip::Edge(1), start, (400.0, 150.0), (250.0, 150.0));
        assert_eq!(c.r, [0.0, 0.0, 250.0, 300.0]);
        // Bord gauche tiré au-delà du droit : taille minimale, jamais inversé.
        let start = c.r;
        c.drag(Grip::Edge(3), start, (0.0, 150.0), (399.0, 150.0));
        inside(&c);
        // Avec ratio 4:3, bord du bas collé au bord de l'image (aucune place).
        c.set_ratio(Some((4, 3)));
        let start = c.r;
        for e in 0..4 {
            c.drag(Grip::Edge(e), start, (0.0, 0.0), (-1e6, 1e6));
            inside(&c);
            c.drag(Grip::Edge(e), start, (0.0, 0.0), (f32::NAN, 0.0));
        }
    }

    #[test]
    fn nouvelle_selection_et_entrees_extremes() {
        let mut c = CropBox::new((300, 200));
        c.drag(Grip::New, c.r, (290.0, 190.0), (10.0, 10.0));
        assert_eq!(c.r, [10.0, 10.0, 290.0, 190.0]);
        c.set_ratio(Some((9, 16)));
        c.drag(Grip::New, c.r, (299.0, 199.0), (299.5, 199.5));
        inside(&c);
        let mut tiny = CropBox::new((1, 1));
        tiny.set_ratio(Some((16, 9)));
        tiny.drag(Grip::Corner(2), tiny.r, (1.0, 1.0), (1e9, 1e9));
        assert_eq!(tiny.pixels(), (0, 0, 1, 1));
        let mut zero = CropBox::new((0, 0));
        assert_eq!(zero.pixels(), (0, 0, 1, 1));
        zero.drag(Grip::Edge(2), zero.r, (0.0, 0.0), (3.0, 3.0));
        let _ = zero.pixels();
    }
}
