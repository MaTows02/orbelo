//! Éditeur « Redimensionner » : largeur et hauteur en pixels, proportions
//! liées, préréglages, qualité (lissé pour les photos, pixels nets pour les
//! captures d'écran et le pixel art).

use super::*;
use engines::edit::Filter;

/// Préréglage : facteur d'échelle, ou longueur du plus grand côté.
#[derive(Clone, Copy)]
pub(super) enum Size {
    Scale(f32),
    Long(u32),
}

pub(super) const PRESETS: &[(&str, Size)] = &[
    ("25 %", Size::Scale(0.25)),
    ("50 %", Size::Scale(0.5)),
    ("75 %", Size::Scale(0.75)),
    ("200 %", Size::Scale(2.0)),
    ("3840 px", Size::Long(3840)),
    ("1920 px", Size::Long(1920)),
    ("1280 px", Size::Long(1280)),
    ("800 px", Size::Long(800)),
];

pub(super) const QUALITY: &[(&str, Filter)] = &[
    ("Photo (lissé)", Filter::Lanczos),
    ("Pixels nets", Filter::Nearest),
];

pub(super) struct ResizeState {
    pub w: u32,
    pub h: u32,
    pub lock: bool,
    /// Indice dans `QUALITY`.
    pub quality: usize,
    /// Champ en cours de saisie (0 largeur, 1 hauteur) et son texte.
    pub focus: Option<u8>,
    pub text: String,
}

impl ResizeState {
    pub fn new() -> Self {
        ResizeState {
            w: 1,
            h: 1,
            lock: true,
            quality: 0,
            focus: None,
            text: String::new(),
        }
    }
}

impl Editor {
    pub(super) fn resize_reset(&mut self) {
        self.rs.w = self.full.0;
        self.rs.h = self.full.1;
        self.rs.focus = None;
    }

    pub(super) fn preset_size(&self, s: Size) -> (u32, u32) {
        let (fw, fh) = (self.full.0 as f64, self.full.1 as f64);
        let (w, h) = match s {
            Size::Scale(f) => (fw * f as f64, fh * f as f64),
            Size::Long(n) if fw >= fh => (n as f64, n as f64 * fh / fw),
            Size::Long(n) => (n as f64 * fw / fh, n as f64),
        };
        ((w.round() as u32).max(1), (h.round() as u32).max(1))
    }

    /// Fixe la largeur (0) ou la hauteur (1) ; l'autre suit si les proportions sont liées.
    pub(super) fn set_dim(&mut self, which: u8, v: u32) {
        let v = v.clamp(1, 99_999);
        let (fw, fh) = (self.full.0 as f64, self.full.1 as f64);
        if which == 0 {
            self.rs.w = v;
            if self.rs.lock {
                self.rs.h = ((v as f64 * fh / fw).round() as u32).max(1);
            }
        } else {
            self.rs.h = v;
            if self.rs.lock {
                self.rs.w = ((v as f64 * fw / fh).round() as u32).max(1);
            }
        }
    }

    /// Valide la saisie en cours (si elle est un nombre) et quitte le champ.
    pub(super) fn commit_field(&mut self) {
        if let Some(f) = self.rs.focus.take() {
            if let Ok(v) = self.rs.text.parse::<u32>() {
                if v > 0 {
                    self.set_dim(f, v);
                }
            }
        }
    }

    pub(super) fn focus_field(&mut self, f: u8) {
        self.commit_field();
        self.rs.focus = Some(f);
        self.rs.text = if f == 0 { self.rs.w } else { self.rs.h }.to_string();
    }

    /// Saisie clavier dans un champ : chiffres, retour arrière, tabulation.
    pub(super) fn resize_char(&mut self, ch: u16) -> Out {
        let Some(f) = self.rs.focus else {
            return Out::default();
        };
        match ch {
            0x08 => {
                self.rs.text.pop();
            }
            0x09 => self.focus_field(1 - f),
            c if (0x30..=0x39).contains(&c) && self.rs.text.len() < 5 => {
                self.rs.text.push(char::from(c as u8));
            }
            _ => return Out::default(),
        }
        // Mise à jour immédiate de l'autre dimension pendant la frappe.
        if let Ok(v) = self.rs.text.parse::<u32>() {
            if v > 0 {
                let text = std::mem::take(&mut self.rs.text);
                let focus = self.rs.focus;
                self.set_dim(f, v);
                self.rs.text = text;
                self.rs.focus = focus;
            }
        }
        Out::redraw()
    }

    pub(super) fn resize_valid(&self) -> bool {
        edit::size_ok(self.rs.w, self.rs.h)
    }

    pub(super) fn field_text(&self, f: u8) -> String {
        if self.rs.focus == Some(f) {
            format!("{}|", self.rs.text)
        } else {
            (if f == 0 { self.rs.w } else { self.rs.h }).to_string()
        }
    }

    pub(super) fn resize_layout(&self) -> Lay {
        let s = self.scale;
        let (w, h) = self.size;
        let pw = 300.0 * s;
        let chrome = R::new(w - pw, 0.0, w, h);
        let view = R::new(32.0 * s, 32.0 * s, chrome.l - 32.0 * s, h - 32.0 * s);
        let (x0, x1) = (chrome.l + 20.0 * s, w - 20.0 * s);
        let mut ctls = Vec::new();
        let mut labels = Vec::new();
        let mut y = 22.0 * s;
        if self.ready() {
            labels.push((
                crate::i18n::t("Dimensions (px)").to_string(),
                R::new(x0, y, x1, y + 22.0 * s),
                Tone::Title,
            ));
            y += 30.0 * s;
            let fw = (x1 - x0 - 28.0 * s) / 2.0;
            ctls.push((Ctl::Field(0), R::new(x0, y, x0 + fw, y + 34.0 * s)));
            labels.push((
                "×".to_string(),
                R::new(x0 + fw, y, x1 - fw, y + 34.0 * s),
                Tone::Note,
            ));
            ctls.push((Ctl::Field(1), R::new(x1 - fw, y, x1, y + 34.0 * s)));
            y += 34.0 * s + 10.0 * s;
            ctls.push((Ctl::Lock, R::xywh(x0, y, 170.0 * s, 30.0 * s)));
            y += 30.0 * s + 24.0 * s;

            labels.push((
                crate::i18n::t("Préréglages").to_string(),
                R::new(x0, y, x1, y + 22.0 * s),
                Tone::Title,
            ));
            y += 30.0 * s;
            let cw = (x1 - x0 - 3.0 * 6.0 * s) / 4.0;
            for i in 0..PRESETS.len() {
                let (col, row) = ((i % 4) as f32, (i / 4) as f32);
                ctls.push((
                    Ctl::Preset(i),
                    R::xywh(x0 + col * (cw + 6.0 * s), y + row * 38.0 * s, cw, 30.0 * s),
                ));
            }
            y += 2.0 * 38.0 * s + 16.0 * s;

            labels.push((
                crate::i18n::t("Qualité").to_string(),
                R::new(x0, y, x1, y + 22.0 * s),
                Tone::Title,
            ));
            y += 30.0 * s;
            let qw = (x1 - x0 - 6.0 * s) / 2.0;
            for i in 0..QUALITY.len() {
                ctls.push((
                    Ctl::Mode(i),
                    R::xywh(x0 + i as f32 * (qw + 6.0 * s), y, qw, 30.0 * s),
                ));
            }
            y += 30.0 * s + 24.0 * s;

            let (fw0, fh0) = self.full;
            labels.push((
                crate::i18n::tf("Original : {} × {} px", &[&fw0, &fh0]),
                R::new(x0, y, x1, y + 20.0 * s),
                Tone::Note,
            ));
            y += 22.0 * s;
            let note = if !self.resize_valid() {
                crate::i18n::t("Trop grand : 268 mégapixels au maximum").to_string()
            } else if self.rs.w > fw0 || self.rs.h > fh0 {
                crate::i18n::t("Agrandissement : l'image sera moins nette").to_string()
            } else {
                String::new()
            };
            if !note.is_empty() {
                labels.push((note, R::new(x0, y, x1, y + 20.0 * s), Tone::Note));
            }
        }
        let (bh, by) = (36.0 * s, h - 20.0 * s - 36.0 * s);
        if self.ready() {
            let mid = (x0 + x1) / 2.0;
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

    pub(super) fn resize_edit(&self) -> Option<Edit> {
        self.resize_valid().then_some(Edit::Resize {
            w: self.rs.w,
            h: self.rs.h,
            filter: QUALITY[self.rs.quality].1,
        })
    }
}
