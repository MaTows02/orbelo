//! Exécution d'une action sur une sélection de fichiers.
//!
//! - Chaque fichier est traité indépendamment : l'échec (ou la panique d'un
//!   décodeur) sur un fichier n'empêche pas les autres et ne fait jamais
//!   tomber l'application.
//! - Les résultats sont écrits via `fileops::Pending` : nouveau fichier (dans le
//!   dossier de l'original ou le dossier choisi dans les paramètres), jamais
//!   d'écrasement, aucun fichier partiel visible.
//! - L'annulation est vérifiée entre chaque fichier et chaque page.

use crate::format::Format;
use crate::pdf::Document;
use crate::raster::{self, Encode, PngLevel, AVIF_QUALITY, JPEG_QUALITY};
use crate::registry::{Action, Op};
use crate::{svg, Error, Result};
use fileops::{desired_name, Pending};
use std::borrow::Cow;
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Contexte d'exécution fourni par l'appelant.
pub struct Ctx<'a> {
    pub cancel: &'a AtomicBool,
    /// (unités faites, unités totales) : fichiers, ou pages pour un PDF.
    pub progress: &'a (dyn Fn(usize, usize) + Sync),
    /// Où et comment écrire les résultats (paramètres de l'utilisateur).
    pub out: &'a Output,
}

/// Convention de nommage des fichiers créés.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Naming {
    /// « Photo Compressed.jpg »
    #[default]
    English,
    /// « Photo compressé.jpg »
    French,
    /// « Photo (2).jpg » : aucun suffixe, numéro seulement si le nom est pris.
    Number,
}

impl Naming {
    /// Suffixe à ajouter au nom pour un suffixe anglais de référence.
    pub fn suffix(self, english: &'static str) -> Option<&'static str> {
        match self {
            Naming::English => Some(english),
            Naming::Number => None,
            Naming::French => Some(match english {
                "Compressed" => "compressé",
                "Rotated" => "pivoté",
                "No Metadata" => "sans métadonnées",
                "Cropped" => "recadré",
                "With Background" => "avec arrière-plan",
                "Resized" => "redimensionné",
                "Edited" => "modifié",
                "Redacted" => "anonymisé",
                "Annotated" => "annoté",
                other => other,
            }),
        }
    }
}

/// Options d'écriture des résultats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// Qualité JPEG des conversions et des éditions (« Compresser » garde la sienne).
    pub jpeg_quality: u8,
    pub png: PngLevel,
    pub avif_quality: u8,
    /// Résolution des pages PDF converties en images.
    pub pdf_dpi: u16,
    /// Plus grand côté des images converties (réduction seulement).
    pub max_side: Option<u32>,
    /// Dossier de destination ; `None` : à côté de l'original.
    pub folder: Option<PathBuf>,
    pub naming: Naming,
}

impl Default for Output {
    fn default() -> Self {
        Output {
            jpeg_quality: JPEG_QUALITY,
            png: PngLevel::Balanced,
            avif_quality: AVIF_QUALITY,
            pdf_dpi: crate::pdf::RENDER_DPI as u16,
            max_side: None,
            folder: None,
            naming: Naming::English,
        }
    }
}

impl Output {
    /// Chemin souhaité du résultat (le nom définitif peut recevoir « (2) »).
    /// `page` (« - page 01 ») est gardé quelle que soit la convention.
    pub fn target(
        &self,
        input: &Path,
        suffix: Option<&'static str>,
        page: Option<&str>,
        ext: &str,
    ) -> PathBuf {
        let parts: Vec<&str> = suffix
            .and_then(|s| self.naming.suffix(s))
            .into_iter()
            .chain(page)
            .collect();
        let suffix: Option<Cow<str>> = match parts.len() {
            0 => None,
            1 => Some(Cow::Borrowed(parts[0])),
            _ => Some(Cow::Owned(parts.join(" "))),
        };
        let name = desired_name(input, suffix.as_deref(), ext);
        match &self.folder {
            Some(dir) => dir.join(name),
            None => input.with_file_name(name),
        }
    }

    /// Dossier où écrire le résultat produit à partir de `input`.
    pub fn dir_for(&self, input: &Path) -> PathBuf {
        match &self.folder {
            Some(dir) => dir.clone(),
            None => input
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from(".")),
        }
    }

    /// Réglages des encodeurs choisis par l'utilisateur.
    pub fn encode(&self) -> Encode {
        Encode {
            jpeg_quality: self.jpeg_quality.clamp(1, 100),
            png: self.png,
            avif_quality: self.avif_quality.clamp(1, 100),
        }
    }

    /// Réduit l'image si elle dépasse le plus grand côté choisi.
    fn fit(&self, img: image::DynamicImage) -> Result<image::DynamicImage> {
        use image::GenericImageView;
        let Some(max) = self.max_side else {
            return Ok(img);
        };
        let (w, h) = img.dimensions();
        let long = w.max(h);
        if long <= max {
            return Ok(img);
        }
        let k = max as f64 / long as f64;
        let nw = ((w as f64 * k).round() as u32).max(1);
        let nh = ((h as f64 * k).round() as u32).max(1);
        crate::edit::resize(&img, nw, nh, crate::edit::Filter::Lanczos)
    }
}

impl Ctx<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Bilan d'une tâche.
#[derive(Debug, Default)]
pub struct Report {
    pub outputs: Vec<PathBuf>,
    pub failures: Vec<(PathBuf, String)>,
    /// Fichiers ignorés volontairement (ex. compression sans gain).
    pub skipped: Vec<(PathBuf, String)>,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub cancelled: bool,
}

impl Report {
    /// Pourcentage gagné (compression), si pertinent.
    pub fn saved_percent(&self) -> Option<f64> {
        (self.bytes_in > 0 && self.bytes_out > 0)
            .then(|| 100.0 * (1.0 - self.bytes_out as f64 / self.bytes_in as f64))
    }
}

/// Exécute `action` sur `inputs`.
pub fn run(action: Action, inputs: &[PathBuf], ctx: &Ctx) -> Report {
    let mut report = Report::default();
    match action.op {
        Op::ImagesToPdf | Op::Zip => {
            // Une seule sortie pour toute la sélection.
            let first = inputs.first().cloned().unwrap_or_default();
            let r = guarded(|| match action.op {
                Op::Zip => zip_all(inputs, ctx),
                _ => images_to_pdf(inputs, ctx),
            });
            match r {
                Ok(out) => {
                    report.bytes_in = inputs.iter().map(|p| fileops::size_of(p)).sum();
                    report.bytes_out = fileops::size_of(&out);
                    report.outputs.push(out);
                }
                Err(e) if ctx.cancelled() => {
                    let _ = e;
                    report.cancelled = true;
                }
                Err(e) => report.failures.push((first, e.0)),
            }
        }
        _ => {
            let total = inputs.len();
            for (i, input) in inputs.iter().enumerate() {
                if ctx.cancelled() {
                    report.cancelled = true;
                    break;
                }
                let r = guarded(|| one(action.op, input, ctx));
                match r {
                    Ok(Outcome::Written(outs, bytes_in, bytes_out)) => {
                        report.outputs.extend(outs);
                        report.bytes_in += bytes_in;
                        report.bytes_out += bytes_out;
                    }
                    Ok(Outcome::Skipped(why)) => report.skipped.push((input.clone(), why)),
                    Err(_) if ctx.cancelled() => {
                        report.cancelled = true;
                        break;
                    }
                    Err(e) => report.failures.push((input.clone(), e.0)),
                }
                (ctx.progress)(i + 1, total);
            }
        }
    }
    report
}

/// Applique une édition choisie dans un éditeur natif (pleine résolution).
pub fn run_edit(input: &Path, edit: &crate::edit::Edit, out: &Output) -> Report {
    let mut report = Report {
        bytes_in: fileops::size_of(input),
        ..Default::default()
    };
    match guarded(|| crate::edit::apply_with(input, edit, out)) {
        Ok(out) => {
            report.bytes_out = fileops::size_of(&out);
            report.outputs.push(out);
        }
        Err(e) => report.failures.push((input.to_path_buf(), e.0)),
    }
    report
}

/// Isole un traitement : une panique (bogue d'un décodeur sur un fichier
/// malformé) devient une erreur ordinaire. Nécessite `panic = "unwind"`.
fn guarded<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(_) => Err(Error(
            "erreur interne du moteur sur ce fichier (fichier malformé ?)".into(),
        )),
    }
}

enum Outcome {
    Written(Vec<PathBuf>, u64, u64),
    Skipped(String),
}

/// Lit un fichier Markdown (50 Mo au plus).
fn read_markdown(input: &Path, size: u64) -> Result<String> {
    if size > 50 << 20 {
        return Err(Error(
            "fichier Markdown trop volumineux (50 Mo au plus)".into(),
        ));
    }
    let data = std::fs::read(input)?;
    if !crate::pdf::looks_like_text(&data) {
        return Err(Error("ce fichier ne contient pas du texte".into()));
    }
    Ok(crate::pdf::read_text(&data))
}

/// Écrit un seul fichier de sortie, de façon atomique.
fn write_one(input: &Path, ctx: &Ctx, ext: &str, bytes: &[u8], bytes_in: u64) -> Result<Outcome> {
    let mut p = Pending::create(ctx.out.target(input, None, None, ext))?;
    p.write_all(bytes)?;
    let n = p.written_len()?;
    Ok(Outcome::Written(vec![p.publish()?], bytes_in, n))
}

fn one(op: Op, input: &Path, ctx: &Ctx) -> Result<Outcome> {
    let src = Format::of(input);
    let bytes_in = fileops::size_of(input);
    match op {
        Op::ToImage(dst) => {
            if src == Format::Pdf {
                return pdf_to_images(input, dst, ctx).map(|o| Outcome::Written(o, bytes_in, 0));
            }
            let (img, icc) = if src == Format::Svg {
                (svg::render(input)?, None)
            } else {
                let d = raster::load(input)?;
                (d.image, d.icc)
            };
            let img = ctx.out.fit(img)?;
            let mut p = Pending::create(ctx.out.target(input, None, None, dst.ext()))?;
            raster::save(&img, icc.as_deref(), dst, &ctx.out.encode(), p.writer())?;
            let n = p.written_len()?;
            Ok(Outcome::Written(vec![p.publish()?], bytes_in, n))
        }
        Op::PdfToText => {
            let doc = Document::open(input)?;
            let text = doc.extract_text();
            if text.trim().is_empty() {
                return Ok(Outcome::Skipped(
                    "aucun texte (PDF numérisé ? l'OCR viendra plus tard)".into(),
                ));
            }
            let mut p = Pending::create(ctx.out.target(input, None, None, "txt"))?;
            // BOM UTF-8 : le Bloc-notes et les anciens logiciels détectent l'encodage.
            p.write_all(b"\xEF\xBB\xBF")?;
            p.write_all(text.replace('\n', "\r\n").as_bytes())?;
            let n = p.written_len()?;
            Ok(Outcome::Written(vec![p.publish()?], bytes_in, n))
        }
        Op::TextToPdf => {
            if bytes_in > 50 << 20 {
                return Err(Error(
                    "fichier texte trop volumineux (50 Mo au plus)".into(),
                ));
            }
            let data = std::fs::read(input)?;
            if !crate::pdf::looks_like_text(&data) {
                return Err(Error("ce fichier ne contient pas du texte".into()));
            }
            let text = crate::pdf::read_text(&data);
            let bytes = crate::pdf::text_to_pdf(&text);
            let mut p = Pending::create(ctx.out.target(input, None, None, "pdf"))?;
            p.write_all(&bytes)?;
            let n = p.written_len()?;
            Ok(Outcome::Written(vec![p.publish()?], bytes_in, n))
        }
        Op::DocToText | Op::DocToPdf if src == Format::Markdown => {
            let md = read_markdown(input, bytes_in)?;
            let blocks = crate::markdown::parse(&md);
            let (ext, bytes) = if op == Op::DocToPdf {
                ("pdf", crate::mdpdf::to_pdf(&blocks))
            } else {
                let mut b = b"\xEF\xBB\xBF".to_vec();
                b.extend(
                    crate::markdown::to_text(&blocks)
                        .replace('\n', "\r\n")
                        .as_bytes(),
                );
                ("txt", b)
            };
            write_one(input, ctx, ext, &bytes, bytes_in)
        }
        Op::MdToHtml => {
            let md = read_markdown(input, bytes_in)?;
            let stem = input
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let html = crate::markdown::to_html(&md, &stem);
            write_one(input, ctx, "html", html.as_bytes(), bytes_in)
        }
        Op::MdToDocx => {
            let md = read_markdown(input, bytes_in)?;
            let mut buf = std::io::Cursor::new(Vec::new());
            crate::mddocx::to_docx(&crate::markdown::parse(&md), &mut buf)?;
            write_one(input, ctx, "docx", &buf.into_inner(), bytes_in)
        }
        Op::ToMarkdown => {
            let blocks = match src {
                Format::Document => crate::office::to_blocks(input)?,
                Format::Txt => {
                    if bytes_in > 50 << 20 {
                        return Err(Error(
                            "fichier texte trop volumineux (50 Mo au plus)".into(),
                        ));
                    }
                    let data = std::fs::read(input)?;
                    if !crate::pdf::looks_like_text(&data) {
                        return Err(Error("ce fichier ne contient pas du texte".into()));
                    }
                    let ext = input
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or_default();
                    crate::markdown::from_text_file(&crate::pdf::read_text(&data), ext)
                }
                Format::Pdf => crate::markdown::from_plain(&Document::open(input)?.extract_text()),
                Format::Csv | Format::Xlsx | Format::Sheet => {
                    let sheets = if src == Format::Csv {
                        vec![crate::sheet::read_csv(input)?]
                    } else {
                        crate::sheet::read_workbook(input)?
                    };
                    let tables: Vec<(String, Vec<Vec<String>>)> = sheets
                        .iter()
                        .map(|sh| {
                            let rows = sh
                                .rows
                                .iter()
                                .map(|r| r.iter().map(crate::sheet::cell_text).collect())
                                .collect();
                            (sh.name.clone(), rows)
                        })
                        .collect();
                    crate::markdown::from_sheets(&tables)
                }
                _ => {
                    return Err(Error(
                        "conversion en Markdown impossible pour ce fichier".into(),
                    ))
                }
            };
            if blocks.is_empty() {
                return Ok(Outcome::Skipped("aucun texte dans ce fichier".into()));
            }
            let md = crate::markdown::to_markdown(&blocks);
            write_one(input, ctx, "md", md.as_bytes(), bytes_in)
        }
        Op::DocToText | Op::DocToPdf => {
            let text = crate::office::extract(input)?;
            if text.trim().is_empty() {
                return Ok(Outcome::Skipped("aucun texte dans ce document".into()));
            }
            let (ext, bytes) = if op == Op::DocToPdf {
                ("pdf", crate::pdf::text_to_pdf(&text))
            } else {
                let mut b = b"\xEF\xBB\xBF".to_vec();
                b.extend(text.replace('\n', "\r\n").as_bytes());
                ("txt", b)
            };
            let mut p = Pending::create(ctx.out.target(input, None, None, ext))?;
            p.write_all(&bytes)?;
            let n = p.written_len()?;
            Ok(Outcome::Written(vec![p.publish()?], bytes_in, n))
        }
        Op::SheetToCsv => {
            let sheets = crate::sheet::read_workbook(input)?;
            let many = sheets.len() > 1;
            let mut outs = Vec::new();
            let mut n = 0;
            for sh in &sheets {
                if ctx.cancelled() {
                    return Err(Error("annulé".into()));
                }
                if many && sh.rows.is_empty() {
                    continue;
                }
                // « Classeur - Feuille1.csv » quand il y a plusieurs feuilles.
                let suffix = many.then(|| format!("- {}", file_safe(&sh.name)));
                let mut p = Pending::create(ctx.out.target(input, None, suffix.as_deref(), "csv"))?;
                p.write_all(&crate::sheet::to_csv(sh))?;
                n += p.written_len()?;
                outs.push(p.publish()?);
            }
            if outs.is_empty() {
                return Ok(Outcome::Skipped("classeur vide".into()));
            }
            Ok(Outcome::Written(outs, bytes_in, n))
        }
        Op::ToXlsx => {
            let sheets = if src == Format::Csv {
                vec![crate::sheet::read_csv(input)?]
            } else {
                crate::sheet::read_workbook(input)?
            };
            let bytes = crate::sheet::to_xlsx(&sheets)?;
            let mut p = Pending::create(ctx.out.target(input, None, None, "xlsx"))?;
            p.write_all(&bytes)?;
            let n = p.written_len()?;
            Ok(Outcome::Written(vec![p.publish()?], bytes_in, n))
        }
        Op::ToWav => {
            let mut p = Pending::create(ctx.out.target(input, None, None, "wav"))?;
            crate::audio::to_wav(input, p.writer(), &|| ctx.cancelled())?;
            let n = p.written_len()?;
            Ok(Outcome::Written(vec![p.publish()?], bytes_in, n))
        }
        Op::Extract => {
            let dir = ctx.out.dir_for(input);
            let out = crate::archive::extract(input, &dir, &|| ctx.cancelled())?;
            Ok(Outcome::Written(vec![out], bytes_in, 0))
        }
        Op::Compress => {
            let d = raster::load(input)?;
            let mut p =
                Pending::create(ctx.out.target(input, Some("Compressed"), None, src.ext()))?;
            raster::save(
                &d.image,
                d.icc.as_deref(),
                src,
                &Encode::compress(),
                p.writer(),
            )?;
            let n = p.written_len()?;
            if n >= bytes_in {
                // `p` est abandonné : le temporaire est supprimé.
                return Ok(Outcome::Skipped(
                    "déjà optimisé : aucun gain possible".into(),
                ));
            }
            Ok(Outcome::Written(vec![p.publish()?], bytes_in, n))
        }
        Op::Rotate => {
            let d = raster::load(input)?;
            let out = crate::edit::turn(&d.image, crate::edit::Turn::Cw90);
            drop(d.image); // libère l'original avant l'encodage
            let mut p = Pending::create(ctx.out.target(input, Some("Rotated"), None, src.ext()))?;
            raster::save(&out, d.icc.as_deref(), src, &ctx.out.encode(), p.writer())?;
            let n = p.written_len()?;
            Ok(Outcome::Written(vec![p.publish()?], bytes_in, n))
        }
        Op::StripMetadata => {
            let data = std::fs::read(input)?;
            let clean = crate::meta::strip(&data, src)?;
            if clean == data {
                return Ok(Outcome::Skipped("aucune métadonnée à retirer".into()));
            }
            let mut p =
                Pending::create(ctx.out.target(input, Some("No Metadata"), None, src.ext()))?;
            p.write_all(&clean)?;
            let n = p.written_len()?;
            Ok(Outcome::Written(vec![p.publish()?], bytes_in, n))
        }
        Op::Editor(_) => Err(Error(
            "action interactive : elle s'exécute depuis son éditeur".into(),
        )),
        Op::ImagesToPdf | Op::Zip => unreachable!("traité par run()"),
    }
}

fn pdf_to_images(input: &Path, dst: Format, ctx: &Ctx) -> Result<Vec<PathBuf>> {
    let doc = Document::open(input)?;
    let total = doc.page_count();
    let digits = total.to_string().len();
    let mut outs = Vec::new();
    doc.render_pages(ctx.out.pdf_dpi as f32, |i, img| {
        if ctx.cancelled() {
            return Err(Error("annulé".into()));
        }
        let suffix = (total > 1).then(|| format!("- page {:0digits$}", i + 1));
        let mut p = Pending::create(ctx.out.target(input, None, suffix.as_deref(), dst.ext()))?;
        raster::save(&img, None, dst, &ctx.out.encode(), p.writer())?;
        outs.push(p.publish()?);
        (ctx.progress)(i + 1, total);
        Ok(true)
    })?;
    Ok(outs)
}

fn images_to_pdf(inputs: &[PathBuf], ctx: &Ctx) -> Result<PathBuf> {
    let first = inputs
        .first()
        .ok_or_else(|| Error("aucun fichier".into()))?;
    let refs: Vec<&Path> = inputs.iter().map(|p| p.as_path()).collect();
    let total = inputs.len();
    let bytes = crate::pdf::images_to_pdf(&refs, &|| ctx.cancelled(), &|done| {
        (ctx.progress)(done, total)
    })?;
    let mut p = Pending::create(ctx.out.target(first, None, None, "pdf"))?;
    p.write_all(&bytes)?;
    Ok(p.publish()?)
}

/// Nom utilisable dans un nom de fichier Windows.
fn file_safe(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .take(60)
        .collect();
    t.trim_end_matches(['.', ' ']).to_string()
}

/// Met toute la sélection dans un seul ZIP : « Photo.zip » pour un élément,
/// sinon le nom du dossier qui les contient.
fn zip_all(inputs: &[PathBuf], ctx: &Ctx) -> Result<PathBuf> {
    let first = inputs
        .first()
        .ok_or_else(|| Error("aucun fichier".into()))?;
    let name = if inputs.len() == 1 {
        let n = if first.is_dir() {
            first.file_name()
        } else {
            first.file_stem()
        };
        n.map(|n| n.to_string_lossy().into_owned())
    } else {
        first
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
    }
    .filter(|n| !n.is_empty())
    .unwrap_or_else(|| "Archive".into());
    let target = ctx.out.dir_for(first).join(format!("{name}.zip"));
    let mut p = Pending::create(target)?;
    let tmp = p.tmp_path().to_path_buf();
    {
        let w = p.writer();
        // Le ZIP en cours d'écriture ne s'inclut jamais lui-même.
        crate::archive::create_zip(inputs, &mut *w, &|| ctx.cancelled(), &|path| path == tmp)?;
    }
    Ok(p.publish()?)
}
