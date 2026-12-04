//! Éditeur « Anonymiser » : on trace des zones sur l'image ; elles sont
//! masquées, pixellisées ou floutées. Le résultat est irréversible : les
//! pixels d'origine sont remplacés avant l'encodage, il n'existe aucun calque.

use super::*;
use engines::edit::Redact;

pub(super) const MODES: &[&str] = &["Masque noir", "Pixeliser", "Flouter"];

pub(super) struct RedactState {
    /// Zones en pixels de l'original.
    pub zones: Vec<PixelRect>,
    /// Indice dans `MODES` ; le masque noir par défaut, seul sûr pour du texte
    /// (une pixellisation ou un flou peuvent parfois être inversés).
    pub mode: usize,
    pub selected: Option<usize>,
}

impl RedactState {
    pub fn new() -> Self {
        RedactState {
            zones: Vec::new(),
            mode: 0,
            selected: None,
        }
    }
}

/// Paramètre du mode, proportionnel à la taille de l'image traitée, pour que
/// l'aperçu réduit et le résultat en pleine résolution se ressemblent.
pub(super) fn redact_mode(mode: usize, w: u32, h: u32) -> Redact {
    let k = (w.max(h) / 90).max(4);
    match mode {
        0 => Redact::Opaque,
        1 => Redact::Pixelate(k),
        _ => Redact::Blur(k),
    }
}

/// Rectangle entier délimité par deux points (coordonnées image), borné à l'image.
pub(super) fn zone_from(a: (f32, f32), b: (f32, f32), full: (u32, u32)) -> PixelRect {
    PixelRect::between(a, b, full)
}

impl Editor {
    pub(super) fn redact_layout(&self) -> Lay {
        let s = self.scale;
        let (w, h) = self.size;
        let chrome = R::new(0.0, h - 64.0 * s, w, h);
        let view = R::new(24.0 * s, 24.0 * s, w - 24.0 * s, chrome.t - 12.0 * s);
        let mut ctls = Vec::new();
        let ready = self.ready();
        let mut x = 20.0 * s;
        if ready {
            for i in 0..MODES.len() {
                let cw = 108.0 * s;
                ctls.push((Ctl::Mode(i), R::xywh(x, chrome.t + 16.0 * s, cw, 32.0 * s)));
                x += cw + 6.0 * s;
            }
        }
        let (bh, by) = (36.0 * s, chrome.t + 14.0 * s);
        let mut rx = w - 20.0 * s;
        let mut buttons = vec![(Ctl::Cancel, 100.0 * s)];
        if ready {
            buttons.insert(0, (Ctl::Apply, 124.0 * s));
            buttons.push((Ctl::Reset, 116.0 * s));
        }
        for (c, bw) in buttons {
            ctls.push((c, R::xywh(rx - bw, by, bw, bh)));
            rx -= bw + 8.0 * s;
        }
        let mut labels = Vec::new();
        if ready {
            let n = self.rd.zones.len();
            let text = match n {
                0 => crate::i18n::t("Tracez les zones à masquer").to_string(),
                1 => crate::i18n::t("1 zone · Suppr pour retirer").to_string(),
                n => crate::i18n::tf("{} zones · Suppr pour retirer", &[&n]),
            };
            labels.push((
                text,
                R::new(x + 8.0 * s, chrome.t, rx - 4.0 * s, chrome.b),
                Tone::Note,
            ));
        }
        Lay {
            view,
            ctls,
            chrome,
            labels,
        }
    }

    /// Zone d'origine sous le point écran `p`, la plus récente d'abord.
    pub(super) fn zone_at(&self, d: R, p: (f32, f32)) -> Option<usize> {
        let (sx, sy) = (d.w() / self.full.0 as f32, d.h() / self.full.1 as f32);
        self.rd.zones.iter().rposition(|z| {
            R::new(
                d.l + z.x as f32 * sx,
                d.t + z.y as f32 * sy,
                d.l + (z.x + z.w) as f32 * sx,
                d.t + (z.y + z.h) as f32 * sy,
            )
            .contains(p)
        })
    }

    pub(super) fn zone_screen(&self, d: R, z: PixelRect) -> R {
        let (sx, sy) = (d.w() / self.full.0 as f32, d.h() / self.full.1 as f32);
        R::new(
            d.l + z.x as f32 * sx,
            d.t + z.y as f32 * sy,
            d.l + (z.x + z.w) as f32 * sx,
            d.t + (z.y + z.h) as f32 * sy,
        )
    }

    /// Fin d'un tracé : ajoute la zone, ou sélectionne celle cliquée.
    pub(super) fn finish_zone(&mut self, d: R, anchor: (f32, f32), p: (f32, f32)) {
        let m = self.to_image(d, p);
        let (sx, sy) = (d.w() / self.full.0 as f32, d.h() / self.full.1 as f32);
        let tiny = ((m.0 - anchor.0) * sx).abs() < 4.0 * self.scale
            || ((m.1 - anchor.1) * sy).abs() < 4.0 * self.scale;
        if tiny {
            self.rd.selected = self.zone_at(d, p);
            return;
        }
        self.rd.zones.push(zone_from(anchor, m, self.full));
        self.rd.selected = Some(self.rd.zones.len() - 1);
        self.bitmap_dirty = true;
    }

    /// Retire la zone sélectionnée, ou la dernière tracée.
    pub(super) fn remove_zone(&mut self) -> Out {
        let i = match self.rd.selected.take() {
            Some(i) if i < self.rd.zones.len() => i,
            _ if !self.rd.zones.is_empty() => self.rd.zones.len() - 1,
            _ => return Out::default(),
        };
        self.rd.zones.remove(i);
        self.bitmap_dirty = true;
        Out::redraw()
    }

    /// Aperçu : les zones (converties à l'échelle de l'aperçu) appliquées pour de vrai.
    pub(super) fn redact_preview(&self, img: &DynamicImage) -> RgbaImage {
        let (pw, ph) = (img.width(), img.height());
        let (fx, fy) = (
            pw as f32 / self.full.0 as f32,
            ph as f32 / self.full.1 as f32,
        );
        let zones: Vec<PixelRect> = self
            .rd
            .zones
            .iter()
            .map(|z| {
                zone_from(
                    (z.x as f32 * fx, z.y as f32 * fy),
                    ((z.x + z.w) as f32 * fx, (z.y + z.h) as f32 * fy),
                    (pw, ph),
                )
            })
            .collect();
        edit::redact(img, &zones, redact_mode(self.rd.mode, pw, ph)).to_rgba8()
    }

    pub(super) fn redact_edit(&self) -> Option<Edit> {
        (!self.rd.zones.is_empty()).then(|| Edit::Redact {
            zones: self.rd.zones.clone(),
            mode: redact_mode(self.rd.mode, self.full.0, self.full.1),
        })
    }
}
