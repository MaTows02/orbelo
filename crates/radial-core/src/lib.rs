//! Modèle et géométrie du menu radial.
//!
//! Cette crate ne dépend d'aucune API système : elle contient tout ce qui peut
//! être testé sur n'importe quelle plateforme (hit-test, placement à l'écran,
//! classification des fichiers, contenu des menus). Le code Windows (`orbelo`)
//! ne fait que l'appeler.
#![forbid(unsafe_code)]

pub mod crop;
pub mod icons;

use std::f32::consts::{PI, TAU};

/// Géométrie d'un menu radial, en pixels physiques (DPI déjà appliqué).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Rayon extérieur des segments.
    pub outer: f32,
    /// Rayon de la zone neutre centrale (aucune action).
    pub inner: f32,
    /// Nombre de segments (1..=MAX_SEGMENTS).
    pub segments: usize,
    /// Espace visuel entre deux segments, en pixels (mesuré sur l'arc extérieur).
    pub gap: f32,
    /// Tolérance au-delà du rayon extérieur pendant laquelle le segment reste
    /// sélectionné (évite de perdre la sélection sur un mouvement rapide).
    pub overshoot: f32,
}

pub const MAX_SEGMENTS: usize = 8;

/// Résultat du hit-test d'une position relative au centre du menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Zone centrale : relâcher ici annule.
    Neutral,
    /// Segment survolé.
    Segment(usize),
    /// En dehors du menu.
    Outside,
}

impl Layout {
    /// Gabarit par défaut à 100 % (96 DPI), mis à l'échelle par `scale`.
    pub fn scaled(segments: usize, scale: f32) -> Self {
        let s = scale.max(0.5);
        Self {
            outer: 162.0 * s,
            inner: 54.0 * s,
            segments: segments.clamp(1, MAX_SEGMENTS),
            gap: 6.0 * s,
            overshoot: 60.0 * s,
        }
    }

    /// Taille (côté) de la surface carrée nécessaire au rendu, marge d'ombre incluse.
    pub fn surface_size(&self) -> u32 {
        ((self.outer + 8.0) * 2.0).ceil() as u32
    }

    /// Angle (radians) occupé par un segment. Le segment 0 est centré en haut,
    /// les suivants dans le sens horaire.
    pub fn sweep(&self) -> f32 {
        TAU / self.segments as f32
    }

    /// Angles de début et de fin du segment `i`, en radians, repère écran
    /// (0 = droite, sens horaire car l'axe Y est orienté vers le bas).
    pub fn segment_angles(&self, i: usize) -> (f32, f32) {
        let sweep = self.sweep();
        let center = -PI / 2.0 + sweep * i as f32;
        (center - sweep / 2.0, center + sweep / 2.0)
    }

    /// Hit-test d'un point (dx, dy) relatif au centre. Les espaces entre
    /// segments ne sont pas des zones mortes : on retient le segment angulaire
    /// le plus proche pour suivre précisément les mouvements rapides.
    pub fn hit_test(&self, dx: f32, dy: f32) -> Hit {
        let d = (dx * dx + dy * dy).sqrt();
        if d < self.inner {
            return Hit::Neutral;
        }
        if d > self.outer + self.overshoot {
            return Hit::Outside;
        }
        let sweep = self.sweep();
        // Angle mesuré depuis le haut, sens horaire, décalé d'un demi-segment.
        let a = (dy.atan2(dx) + PI / 2.0 + sweep / 2.0).rem_euclid(TAU);
        let i = ((a / sweep) as usize).min(self.segments - 1);
        Hit::Segment(i)
    }
}

/// Rectangle entier en coordonnées écran (bornes droite/bas exclues).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Coin supérieur gauche de la surface carrée `size` centrée au plus près du
/// curseur, sans dépasser la zone de travail du moniteur.
/// Le centre ne bouge plus ensuite : seul l'appelant le recalcule à l'ouverture.
pub fn place(cursor: (i32, i32), size: i32, work: Rect) -> (i32, i32) {
    let half = size / 2;
    let clamp = |v: i32, lo: i32, hi: i32| if hi < lo { lo } else { v.clamp(lo, hi) };
    (
        clamp(cursor.0 - half, work.left, work.right - size),
        clamp(cursor.1 - half, work.top, work.bottom - size),
    )
}

/// Famille de fichiers, déduite de l'extension (le contenu sera vérifié par
/// les moteurs en phase 3 : l'extension sert seulement à composer le menu).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Image,
    Vector,
    Pdf,
    Document,
    Video,
    Audio,
    Archive,
    Folder,
    Other,
    Mixed,
}

impl FileKind {
    pub fn label(self) -> &'static str {
        match self {
            FileKind::Image => "Image",
            FileKind::Vector => "SVG",
            FileKind::Pdf => "PDF",
            FileKind::Document => "Document",
            FileKind::Video => "Vidéo",
            FileKind::Audio => "Audio",
            FileKind::Archive => "Archive",
            FileKind::Folder => "Dossier",
            FileKind::Other => "Fichier",
            FileKind::Mixed => "Mixte",
        }
    }
}

/// Classe un chemin d'après son extension (insensible à la casse).
pub fn classify(path: &str, is_dir: bool) -> FileKind {
    if is_dir {
        return FileKind::Folder;
    }
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let ext = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => return FileKind::Other,
    };
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "heic" | "heif" | "tif" | "tiff" | "avif" | "bmp"
        | "gif" | "ico" => FileKind::Image,
        "svg" => FileKind::Vector,
        "pdf" => FileKind::Pdf,
        "docx" | "txt" | "rtf" | "md" | "markdown" | "html" | "htm" => FileKind::Document,
        "mp4" | "mov" | "mkv" | "avi" | "webm" => FileKind::Video,
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "opus" => FileKind::Audio,
        "zip" | "7z" | "tar" | "gz" | "tgz" => FileKind::Archive,
        _ => FileKind::Other,
    }
}

/// Famille commune d'une sélection : identique pour tous, sinon `Mixed`.
pub fn common_kind<I: IntoIterator<Item = FileKind>>(kinds: I) -> FileKind {
    let mut it = kinds.into_iter();
    let Some(first) = it.next() else {
        return FileKind::Other;
    };
    if it.all(|k| k == first) {
        first
    } else {
        FileKind::Mixed
    }
}

/// Page affichée : conversion ou outils de modification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Convert,
    Edit,
}

impl Page {
    pub fn toggled(self) -> Self {
        match self {
            Page::Convert => Page::Edit,
            Page::Edit => Page::Convert,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Page::Convert => "Convertir",
            Page::Edit => "Modifier",
        }
    }
}

/// Entrée de menu affichée (l'action correspondante vient du registre des
/// moteurs, crate `engines`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: &'static str,
    pub label: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lay(n: usize) -> Layout {
        Layout::scaled(n, 1.0)
    }

    #[test]
    fn centre_est_neutre() {
        assert_eq!(lay(6).hit_test(0.0, 0.0), Hit::Neutral);
        assert_eq!(lay(6).hit_test(30.0, 30.0), Hit::Neutral);
    }

    #[test]
    fn segment_zero_en_haut_puis_sens_horaire() {
        let l = lay(4);
        assert_eq!(l.hit_test(0.0, -100.0), Hit::Segment(0)); // haut
        assert_eq!(l.hit_test(100.0, 0.0), Hit::Segment(1)); // droite
        assert_eq!(l.hit_test(0.0, 100.0), Hit::Segment(2)); // bas
        assert_eq!(l.hit_test(-100.0, 0.0), Hit::Segment(3)); // gauche
    }

    #[test]
    fn tolerance_exterieure_puis_dehors() {
        let l = lay(4);
        assert_eq!(l.hit_test(0.0, -(l.outer + 10.0)), Hit::Segment(0));
        assert_eq!(
            l.hit_test(0.0, -(l.outer + l.overshoot + 1.0)),
            Hit::Outside
        );
    }

    #[test]
    fn tous_les_angles_donnent_un_segment_valide() {
        for n in 1..=MAX_SEGMENTS {
            let l = lay(n);
            for k in 0..3600 {
                let a = k as f32 / 3600.0 * TAU;
                match l.hit_test(100.0 * a.cos(), 100.0 * a.sin()) {
                    Hit::Segment(i) => assert!(i < n),
                    h => panic!("{h:?} pour n={n} a={a}"),
                }
            }
        }
    }

    #[test]
    fn angles_coherents_avec_hit_test() {
        for n in 1..=MAX_SEGMENTS {
            let l = lay(n);
            for i in 0..n {
                let (a0, a1) = l.segment_angles(i);
                let m = (a0 + a1) / 2.0;
                assert_eq!(
                    l.hit_test(100.0 * m.cos(), 100.0 * m.sin()),
                    Hit::Segment(i)
                );
            }
        }
    }

    #[test]
    fn mise_a_l_echelle_dpi() {
        let a = Layout::scaled(6, 1.0);
        let b = Layout::scaled(6, 2.0);
        assert_eq!(b.outer, a.outer * 2.0);
        assert!(b.surface_size() > a.surface_size());
    }

    #[test]
    fn placement_borne_a_l_ecran() {
        let work = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(place((960, 500), 300, work), (810, 350));
        assert_eq!(place((5, 5), 300, work), (0, 0));
        assert_eq!(place((1919, 1039), 300, work), (1620, 740));
        // Second écran à gauche, coordonnées négatives.
        let left = Rect {
            left: -2560,
            top: 0,
            right: 0,
            bottom: 1400,
        };
        assert_eq!(place((-10, 700), 300, left), (-300, 550));
    }

    #[test]
    fn classification() {
        assert_eq!(classify(r"C:\a\Photo.JPG", false), FileKind::Image);
        assert_eq!(classify(r"C:\a\b.pdf", false), FileKind::Pdf);
        assert_eq!(classify(r"C:\a\été 2026.HEIC", false), FileKind::Image);
        assert_eq!(classify(r"C:\a\.gitignore", false), FileKind::Other);
        assert_eq!(classify(r"C:\a\sans_extension", false), FileKind::Other);
        assert_eq!(classify(r"C:\a\x.svg", false), FileKind::Vector);
        assert_eq!(classify(r"C:\a\dossier.pdf", true), FileKind::Folder);
        assert_eq!(
            classify(r"\\?\C:\très\long\chemin\vidéo.MKV", false),
            FileKind::Video
        );
    }

    #[test]
    fn selection_mixte() {
        use FileKind::*;
        assert_eq!(common_kind([Image, Image]), Image);
        assert_eq!(common_kind([Image, Pdf]), Mixed);
        assert_eq!(common_kind([]), Other);
    }
}
