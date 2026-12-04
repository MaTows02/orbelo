//! Retrait des métadonnées **sans réencodage** : les données d'image sont
//! recopiées octet pour octet, il n'y a donc aucune perte de qualité.
//!
//! Approche par liste blanche : seuls les blocs nécessaires à l'affichage
//! (profil ICC, transparence, gamma, animation…) sont conservés ; EXIF (GPS,
//! appareil, dates), XMP, IPTC, commentaires et blocs inconnus sont retirés.
//! Pour un JPEG, l'orientation EXIF est réécrite seule, sinon une photo prise
//! en portrait s'afficherait couchée.

use crate::format::Format;
use crate::{Error, Result};

pub fn strip(data: &[u8], fmt: Format) -> Result<Vec<u8>> {
    match fmt {
        Format::Jpeg => strip_jpeg(data),
        Format::Png => strip_png(data),
        Format::Webp => strip_webp(data),
        _ => Err(Error(
            "retrait des métadonnées non pris en charge pour ce format".into(),
        )),
    }
}

fn malformed(what: &str) -> Error {
    Error(format!("{what} malformé ou tronqué"))
}

// ---- JPEG ---------------------------------------------------------------------

fn strip_jpeg(d: &[u8]) -> Result<Vec<u8>> {
    let bad = || malformed("JPEG");
    if d.len() < 4 || d[0] != 0xFF || d[1] != 0xD8 {
        return Err(bad());
    }
    let mut out = Vec::with_capacity(d.len());
    out.extend_from_slice(&[0xFF, 0xD8]);
    let mut orientation = None;
    let mut after_app0 = 2;
    let mut i = 2;
    loop {
        if i + 1 >= d.len() || d[i] != 0xFF {
            return Err(bad());
        }
        // Octets de remplissage 0xFF autorisés avant un marqueur.
        while i + 1 < d.len() && d[i + 1] == 0xFF {
            i += 1;
        }
        let m = *d.get(i + 1).ok_or_else(bad)?;
        match m {
            0xD9 => {
                out.extend_from_slice(&[0xFF, 0xD9]);
                break; // Données après EOI (vignettes MPF, traces) : ignorées.
            }
            0xD0..=0xD7 | 0x01 => {
                out.extend_from_slice(&d[i..i + 2]);
                i += 2;
                continue;
            }
            _ => {}
        }
        if i + 4 > d.len() {
            return Err(bad());
        }
        let len = u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize;
        if len < 2 || i + 2 + len > d.len() {
            return Err(bad());
        }
        let payload = &d[i + 4..i + 2 + len];
        let keep = match m {
            0xE0 => payload.starts_with(b"JFIF\0") || payload.starts_with(b"JFXX\0"),
            0xE1 => {
                if let Some(tiff) = payload.strip_prefix(b"Exif\0\0") {
                    orientation = orientation.or_else(|| exif_orientation(tiff));
                }
                false
            }
            0xE2 => payload.starts_with(b"ICC_PROFILE\0"),
            // Adobe : indique la transformation de couleurs (CMJN/YCC), indispensable.
            0xEE => payload.starts_with(b"Adobe"),
            0xE3..=0xED | 0xEF | 0xFE => false,
            _ => true,
        };
        if keep {
            out.extend_from_slice(&d[i..i + 2 + len]);
            if m == 0xE0 {
                after_app0 = out.len();
            }
        }
        i += 2 + len;
        if m == 0xDA {
            // Données entropiques : jusqu'au prochain marqueur qui n'est ni un
            // octet bourré (FF 00) ni un marqueur de resynchronisation.
            let start = i;
            while i + 1 < d.len()
                && !(d[i] == 0xFF && d[i + 1] != 0x00 && !(0xD0..=0xD7).contains(&d[i + 1]))
            {
                i += 1;
            }
            if i + 1 >= d.len() {
                return Err(bad());
            }
            out.extend_from_slice(&d[start..i]);
        }
    }
    if let Some(o) = orientation.filter(|&o| (2..=8).contains(&o)) {
        out.splice(after_app0..after_app0, orientation_app1(o));
    }
    Ok(out)
}

/// Lit le tag Orientation (0x0112) de l'IFD0 d'un bloc TIFF/EXIF.
pub(crate) fn exif_orientation(t: &[u8]) -> Option<u16> {
    let le = match t.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |o: usize| -> Option<u16> {
        let b = [*t.get(o)?, *t.get(o + 1)?];
        Some(if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |o: usize| -> Option<u32> {
        let b: [u8; 4] = t.get(o..o + 4)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let ifd = u32_at(4)? as usize;
    let n = u16_at(ifd)? as usize;
    (0..n.min(512)).find_map(|k| {
        let e = ifd + 2 + 12 * k;
        (u16_at(e)? == 0x0112 && u16_at(e + 2)? == 3)
            .then(|| u16_at(e + 8))
            .flatten()
    })
}

/// Segment APP1 EXIF minimal ne contenant que l'orientation.
fn orientation_app1(o: u16) -> Vec<u8> {
    let mut s = vec![0xFF, 0xE1, 0, 34];
    s.extend_from_slice(b"Exif\0\0MM\0\x2A\0\0\0\x08"); // en-tête TIFF, IFD0 à l'octet 8
    s.extend_from_slice(&[0, 1]); // une entrée
    s.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1]); // Orientation, SHORT, 1 valeur
    s.extend_from_slice(&o.to_be_bytes());
    s.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // remplissage + IFD suivant = 0
    debug_assert_eq!(s.len(), 2 + 34);
    s
}

// ---- PNG ----------------------------------------------------------------------

const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Blocs utiles à l'affichage ; tout le reste (tEXt, zTXt, iTXt, eXIf, tIME,
/// blocs privés) est retiré.
const PNG_KEEP: &[&[u8; 4]] = &[
    b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"iCCP", b"sBIT",
    b"pHYs", b"bKGD", b"cICP", b"mDCv", b"cLLi", b"acTL", b"fcTL", b"fdAT",
];

fn strip_png(d: &[u8]) -> Result<Vec<u8>> {
    let bad = || malformed("PNG");
    if !d.starts_with(PNG_SIG) {
        return Err(bad());
    }
    let mut out = Vec::with_capacity(d.len());
    out.extend_from_slice(PNG_SIG);
    let mut i = 8;
    loop {
        let head = d.get(i..i + 8).ok_or_else(bad)?;
        let len = u32::from_be_bytes(head[..4].try_into().expect("4 octets")) as usize;
        let end = i
            .checked_add(12)
            .and_then(|v| v.checked_add(len))
            .filter(|&e| e <= d.len())
            .ok_or_else(bad)?;
        let kind = &head[4..8];
        if PNG_KEEP.iter().any(|k| &k[..] == kind) {
            out.extend_from_slice(&d[i..end]);
        }
        i = end;
        if kind == b"IEND" {
            return Ok(out);
        }
    }
}

// ---- WebP ---------------------------------------------------------------------

fn strip_webp(d: &[u8]) -> Result<Vec<u8>> {
    let bad = || malformed("WebP");
    if d.len() < 12 || &d[..4] != b"RIFF" || &d[8..12] != b"WEBP" {
        return Err(bad());
    }
    let riff_end = (u32::from_le_bytes(d[4..8].try_into().expect("4 octets")) as usize)
        .saturating_add(8)
        .min(d.len());
    let mut out = Vec::with_capacity(d.len());
    out.extend_from_slice(&d[..12]);
    let mut i = 12;
    while i + 8 <= riff_end {
        let kind = &d[i..i + 4];
        let len = u32::from_le_bytes(d[i + 4..i + 8].try_into().expect("4 octets")) as usize;
        if i + 8 + len > riff_end {
            return Err(bad());
        }
        // Les blocs de taille impaire sont suivis d'un octet de bourrage.
        let end = (i + 8 + len + (len & 1)).min(riff_end);
        match kind {
            b"EXIF" | b"XMP " => {}
            b"VP8X" => {
                let at = out.len() + 8;
                out.extend_from_slice(&d[i..end]);
                if let Some(flags) = out.get_mut(at) {
                    *flags &= !(0x08 | 0x04); // drapeaux EXIF et XMP
                }
            }
            _ => out.extend_from_slice(&d[i..end]),
        }
        i = end;
    }
    let size = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_minimale_relue() {
        let seg = orientation_app1(6);
        assert_eq!(exif_orientation(&seg[10..]), Some(6));
    }

    #[test]
    fn jpeg_invalide() {
        assert!(strip_jpeg(b"not a jpeg").is_err());
        assert!(strip_jpeg(&[0xFF, 0xD8, 0xFF, 0xE1, 0xFF, 0xFF]).is_err());
        assert!(strip_png(b"\x89PNG\r\n\x1a\n\0\0").is_err());
        assert!(
            strip_webp(b"RIFF\0\0\0\0WEBP")
                .map(|v| v.len())
                .unwrap_or(0)
                == 12
        );
    }
}
