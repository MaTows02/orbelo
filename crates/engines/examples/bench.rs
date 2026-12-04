//! Banc d'essai reproductible des moteurs (temps, mémoire, allocations, fuites).
//!
//! `cargo run --release -p engines --example bench [-- --runs 5] [-- --md resultats.md]`
//!
//! Les fichiers d'entrée sont générés de façon déterministe (même graine, mêmes
//! octets à chaque lancement) dans un dossier temporaire, puis supprimés.
//! Pour chaque charge : une exécution d'échauffement, puis `runs` exécutions.
//! On mesure :
//! - le temps médian (horloge murale) ;
//! - le pic de mémoire allouée par la charge (au-dessus de l'état de départ),
//!   compté par un allocateur global : c'est le code Rust lui-même, identique
//!   sous Windows ;
//! - le nombre d'allocations par exécution ;
//! - les octets restés alloués après l'exécution (fuite si > 0 de façon répétée) ;
//! - la taille des fichiers produits.

use engines::edit::{self, Background, Edit, Filter, PixelRect, Redact};
use engines::image::{Rgb, RgbImage, Rgba, RgbaImage};
use engines::registry::by_id;
use engines::{run, Ctx, Output};
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static COUNT: AtomicUsize = AtomicUsize::new(0);

// SAFETY: délègue à l'allocateur système ; les compteurs n'influent pas sur
// les blocs rendus.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = System.alloc(l);
        if !p.is_null() {
            let now = LIVE.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(now, Relaxed);
            COUNT.fetch_add(1, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l);
        LIVE.fetch_sub(l.size(), Relaxed);
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = System.alloc_zeroed(l);
        if !p.is_null() {
            let now = LIVE.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(now, Relaxed);
            COUNT.fetch_add(1, Relaxed);
        }
        p
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let q = System.realloc(p, l, new);
        if !q.is_null() {
            if new >= l.size() {
                let now = LIVE.fetch_add(new - l.size(), Relaxed) + (new - l.size());
                PEAK.fetch_max(now, Relaxed);
            } else {
                LIVE.fetch_sub(l.size() - new, Relaxed);
            }
            COUNT.fetch_add(1, Relaxed);
        }
        q
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const MB: f64 = 1024.0 * 1024.0;

/// Générateur pseudo-aléatoire déterministe (xorshift32).
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
}

/// « Photo » synthétique : dégradés doux + grain, pour que les encodeurs
/// travaillent comme sur une vraie photo (pas d'aplats trivialement compressibles).
fn photo(w: u32, h: u32) -> RgbImage {
    let mut rng = Rng(0x0BE1_0000 ^ w ^ (h << 16));
    RgbImage::from_fn(w, h, |x, y| {
        let n = (rng.next() >> 27) as i32 - 16;
        let fx = x as f32 / w as f32;
        let fy = y as f32 / h as f32;
        let c = |v: f32| (v * 255.0) as i32;
        let r = c(0.5 + 0.4 * (fx * 6.0).sin() * fy) + n;
        let g = c(0.4 + 0.3 * (fy * 4.0 + fx).cos()) + n;
        let b = c(0.3 + 0.5 * fx * fy) + n;
        Rgb([
            r.clamp(0, 255) as u8,
            g.clamp(0, 255) as u8,
            b.clamp(0, 255) as u8,
        ])
    })
}

/// « Capture d'écran » : aplats, bordures et texte simulé, avec transparence.
fn screenshot(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let panel = (x / 240 + y / 160) % 3;
        let text = y % 24 < 12 && (x / 7 + y / 24) % 5 != 0 && x % 240 > 20 && x % 240 < 200;
        let base = match panel {
            0 => [245, 246, 248],
            1 => [232, 236, 241],
            _ => [255, 255, 255],
        };
        let c = if text { [40, 44, 52] } else { base };
        Rgba([c[0], c[1], c[2], if x < 8 { 0 } else { 255 }])
    })
}

/// Ajoute un segment EXIF (orientation, description) et un commentaire à un JPEG.
fn with_exif(jpeg: &[u8]) -> Vec<u8> {
    let mut tiff = b"II\x2A\0\x08\0\0\0".to_vec();
    tiff.extend_from_slice(&[1, 0]);
    tiff.extend_from_slice(&[0x0E, 0x01, 2, 0, 16, 0, 0, 0, 26, 0, 0, 0]);
    tiff.extend_from_slice(&[0, 0, 0, 0]);
    tiff.extend_from_slice(b"GPS 48.85 2.35\0\0");
    let mut app1 = vec![0xFF, 0xE1];
    app1.extend_from_slice(&((2 + 6 + tiff.len()) as u16).to_be_bytes());
    app1.extend_from_slice(b"Exif\0\0");
    app1.extend_from_slice(&tiff);
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&app1);
    out.extend_from_slice(&jpeg[2..]);
    out
}

/// PDF de `pages` pages A4 de texte (police standard Helvetica, non intégrée :
/// le moteur utilise sa police de remplacement intégrée).
fn text_pdf(pages: usize) -> Vec<u8> {
    use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};
    let mut pdf = Pdf::new();
    let catalog = Ref::new(1);
    let tree = Ref::new(2);
    let font = Ref::new(3);
    let mut next = 4;
    let mut kids = Vec::new();
    for p in 0..pages {
        let page = Ref::new(next);
        let content = Ref::new(next + 1);
        next += 2;
        kids.push(page);
        let mut c = Content::new();
        c.begin_text();
        c.set_font(Name(b"F1"), 10.0);
        c.set_leading(13.0);
        c.next_line(56.0, 790.0);
        for l in 0..56 {
            let line = format!(
                "Page {} ligne {:02} : Orbelo convertit et modifie des fichiers depuis le curseur.",
                p + 1,
                l + 1
            );
            c.show(Str(line.as_bytes()));
            c.next_line_using_leading();
        }
        c.end_text();
        pdf.stream(content, &c.finish());
        let mut pg = pdf.page(page);
        pg.media_box(Rect::new(0.0, 0.0, 595.0, 842.0));
        pg.parent(tree);
        pg.contents(content);
        pg.resources().fonts().pair(Name(b"F1"), font);
        pg.finish();
    }
    pdf.type1_font(font).base_font(Name(b"Helvetica"));
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids(kids.iter().copied())
        .count(pages as i32);
    pdf.finish()
}

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="1200" viewBox="0 0 160 120">
<defs><linearGradient id="g" x1="0" x2="1"><stop offset="0" stop-color="#2DB386"/><stop offset="1" stop-color="#2F6FD6"/></linearGradient>
<filter id="f"><feGaussianBlur stdDeviation="1.5"/></filter></defs>
<rect width="160" height="120" fill="url(#g)"/>
<g fill="none" stroke="#fff" stroke-width="1.2">
<circle cx="80" cy="60" r="40"/><circle cx="80" cy="60" r="28"/><path d="M20 100 C 50 20, 110 20, 140 100"/></g>
<rect x="30" y="80" width="100" height="24" rx="6" fill="#000" opacity=".3" filter="url(#f)"/>
<text x="80" y="64" font-family="sans-serif" font-size="12" text-anchor="middle" fill="#fff">Orbelo</text>
</svg>"##;

/// JPEG qualité 95, comme une photo d'appareil (« Compresser » a de la marge).
fn save_jpeg(img: &RgbImage, p: &Path) {
    let mut f = std::io::BufWriter::new(std::fs::File::create(p).unwrap());
    engines::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 95)
        .encode_image(img)
        .unwrap();
}

struct Inputs {
    dir: PathBuf,
    photo_jpg: PathBuf,
    photo_png: PathBuf,
    small_jpgs: Vec<PathBuf>,
    shot_png: PathBuf,
    exif_jpg: PathBuf,
    svg: PathBuf,
    pdf: PathBuf,
}

fn inputs() -> Inputs {
    let dir = std::env::temp_dir().join(format!("orbelo-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let big = photo(4000, 3000);
    let photo_jpg = dir.join("photo.jpg");
    let photo_png = dir.join("photo.png");
    save_jpeg(&big, &photo_jpg);
    big.save(&photo_png).unwrap();
    drop(big);
    let small = photo(2000, 1500);
    let small_jpgs: Vec<PathBuf> = (1..=3)
        .map(|i| {
            let p = dir.join(format!("petite {i}.jpg"));
            save_jpeg(&small, &p);
            p
        })
        .collect();
    let shot_png = dir.join("capture.png");
    screenshot(1920, 1080).save(&shot_png).unwrap();
    let exif_jpg = dir.join("exif.jpg");
    let data = std::fs::read(&photo_jpg).unwrap();
    std::fs::write(&exif_jpg, with_exif(&data)).unwrap();
    let svg = dir.join("dessin.svg");
    std::fs::write(&svg, SVG).unwrap();
    let pdf = dir.join("document.pdf");
    std::fs::write(&pdf, text_pdf(3)).unwrap();
    Inputs {
        dir,
        photo_jpg,
        photo_png,
        small_jpgs,
        shot_png,
        exif_jpg,
        svg,
        pdf,
    }
}

enum Work {
    Action(&'static str, Vec<PathBuf>),
    Edit(PathBuf, Edit),
    /// Aperçu calculé à l'ouverture d'un éditeur (taille maximale en pixels).
    Preview(PathBuf, u32),
}

struct Load {
    name: &'static str,
    input: &'static str,
    work: Work,
}

fn loads(i: &Inputs) -> Vec<Load> {
    let a = |name, input, id, files: &[&PathBuf]| Load {
        name,
        input,
        work: Work::Action(id, files.iter().map(|p| (*p).clone()).collect()),
    };
    let e = |name, input, file: &PathBuf, edit| Load {
        name,
        input,
        work: Work::Edit(file.clone(), edit),
    };
    let s = &i.small_jpgs;
    vec![
        a("JPG → PNG", "photo 12 Mpx", "to.png", &[&i.photo_jpg]),
        a("PNG → JPG", "photo 12 Mpx", "to.jpg", &[&i.photo_png]),
        a("JPG → WebP", "photo 12 Mpx", "to.webp", &[&i.photo_jpg]),
        a("JPG → TIFF", "photo 12 Mpx", "to.tiff", &[&i.photo_jpg]),
        a("JPG → BMP", "photo 12 Mpx", "to.bmp", &[&i.photo_jpg]),
        a("JPG → GIF", "photo 3 Mpx", "to.gif", &[&s[0]]),
        a("JPG → AVIF", "photo 3 Mpx", "to.avif", &[&s[0]]),
        a("JPG → ICO", "photo 3 Mpx", "to.ico", &[&s[0]]),
        a("PNG → WebP", "capture 1920×1080", "to.webp", &[&i.shot_png]),
        a("SVG → PNG", "SVG 1600×1200", "to.png", &[&i.svg]),
        a("PDF → JPG", "PDF texte, 3 pages", "to.jpg", &[&i.pdf]),
        a("PDF → Texte", "PDF texte, 3 pages", "to.txt", &[&i.pdf]),
        a(
            "Images → PDF",
            "3 photos 3 Mpx",
            "to.pdf",
            &[&s[0], &s[1], &s[2]],
        ),
        a(
            "Compresser",
            "photo 12 Mpx",
            "edit.compress",
            &[&i.photo_jpg],
        ),
        a("Pivoter", "photo 12 Mpx", "edit.rotate", &[&i.photo_jpg]),
        a(
            "Sans métadonnées",
            "photo 12 Mpx",
            "edit.strip",
            &[&i.exif_jpg],
        ),
        Load {
            name: "Aperçu d'éditeur",
            input: "photo 12 Mpx → 1600 px",
            work: Work::Preview(i.photo_jpg.clone(), 1600),
        },
        e(
            "Recadrer (carré)",
            "photo 12 Mpx",
            &i.photo_jpg,
            Edit::Crop(edit::centered_ratio(4000, 3000, (1, 1))),
        ),
        e(
            "Redimensionner 50 %",
            "photo 12 Mpx",
            &i.photo_jpg,
            Edit::Resize {
                w: 2000,
                h: 1500,
                filter: Filter::Lanczos,
            },
        ),
        e(
            "Arrière-plan",
            "photo 3 Mpx",
            &s[0],
            Edit::Background(Background::default()),
        ),
        e(
            "Anonymiser (flou)",
            "photo 12 Mpx",
            &i.photo_jpg,
            Edit::Redact {
                zones: vec![
                    PixelRect {
                        x: 100,
                        y: 100,
                        w: 800,
                        h: 200,
                    },
                    PixelRect {
                        x: 2000,
                        y: 1500,
                        w: 1200,
                        h: 600,
                    },
                ],
                mode: Redact::Blur(24),
            },
        ),
    ]
}

/// Exécute la charge, supprime ses sorties et renvoie leur taille totale.
fn execute(w: &Work) -> u64 {
    let outs = match w {
        Work::Action(id, files) => {
            let cancel = AtomicBool::new(false);
            let out = Output::default();
            let ctx = Ctx {
                cancel: &cancel,
                progress: &|_, _| {},
                out: &out,
            };
            let r = run(by_id(id).expect("action connue"), files, &ctx);
            assert!(
                r.failures.is_empty() && r.skipped.is_empty(),
                "{id} : {:?} {:?}",
                r.failures,
                r.skipped
            );
            r.outputs
        }
        Work::Edit(file, e) => vec![edit::apply(file, e).expect("édition")],
        Work::Preview(file, max) => {
            let (pv, _, _) = edit::preview(file, *max, *max).expect("aperçu");
            return pv.as_raw().len() as u64;
        }
    };
    let mut bytes = 0;
    for o in outs {
        bytes += std::fs::metadata(&o).map_or(0, |m| m.len());
        std::fs::remove_file(o).unwrap();
    }
    bytes
}

struct Row {
    name: &'static str,
    input: &'static str,
    median_ms: f64,
    min_ms: f64,
    peak_mb: f64,
    allocs: usize,
    leaked: isize,
    out_bytes: u64,
}

fn measure(l: &Load, runs: usize) -> Row {
    let _ = execute(&l.work); // échauffement (caches disque, initialisations paresseuses)
    let mut times = Vec::with_capacity(runs);
    let (mut peak, mut allocs, mut leaked, mut out_bytes) = (0usize, 0usize, 0isize, 0u64);
    for _ in 0..runs {
        let before = LIVE.load(Relaxed);
        PEAK.store(before, Relaxed);
        let c0 = COUNT.load(Relaxed);
        let t = Instant::now();
        out_bytes = execute(&l.work);
        times.push(t.elapsed().as_secs_f64() * 1000.0);
        peak = peak.max(PEAK.load(Relaxed) - before);
        allocs = COUNT.load(Relaxed) - c0;
        leaked = leaked.max(LIVE.load(Relaxed) as isize - before as isize);
    }
    times.sort_by(f64::total_cmp);
    Row {
        name: l.name,
        input: l.input,
        median_ms: times[times.len() / 2],
        min_ms: times[0],
        peak_mb: peak as f64 / MB,
        allocs,
        leaked,
        out_bytes,
    }
}

fn main() {
    let mut runs = 5usize;
    let mut md: Option<PathBuf> = None;
    let mut only: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--runs" => runs = args.next().and_then(|v| v.parse().ok()).unwrap_or(5).max(1),
            "--md" => md = args.next().map(PathBuf::from),
            "--only" => only = args.next(),
            _ => {
                eprintln!("usage : bench [--runs N] [--md fichier.md] [--only texte]");
                std::process::exit(2);
            }
        }
    }
    let t = Instant::now();
    let inp = inputs();
    eprintln!(
        "entrées générées en {:.1} s dans {}",
        t.elapsed().as_secs_f64(),
        inp.dir.display()
    );
    let mut rows = Vec::new();
    for l in loads(&inp) {
        if only.as_deref().is_some_and(|o| !l.name.contains(o)) {
            continue;
        }
        let r = measure(&l, runs);
        eprintln!(
            "{:<22} {:>8.0} ms  pic {:>7.1} Mo  {:>7} allocations  reste {} o",
            r.name, r.median_ms, r.peak_mb, r.allocs, r.leaked
        );
        rows.push(r);
    }
    let _ = std::fs::remove_dir_all(&inp.dir);
    let table = render(&rows, runs);
    println!("{table}");
    if let Some(p) = md {
        write(&p, &table);
    }
}

fn render(rows: &[Row], runs: usize) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "Système : {} {}, {} cœurs logiques ; {} exécutions par charge après échauffement.\n\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::thread::available_parallelism().map_or(1, |n| n.get()),
        runs
    ));
    s.push_str("| Charge | Entrée | Temps médian | Temps min. | Pic alloué | Allocations | Reste après | Résultat |\n");
    s.push_str("|---|---|---:|---:|---:|---:|---:|---:|\n");
    for r in rows {
        s.push_str(&format!(
            "| {} | {} | {:.0} ms | {:.0} ms | {:.1} Mo | {} | {} o | {:.2} Mo |\n",
            r.name,
            r.input,
            r.median_ms,
            r.min_ms,
            r.peak_mb,
            r.allocs,
            r.leaked,
            r.out_bytes as f64 / MB
        ));
    }
    s
}

fn write(p: &Path, s: &str) {
    std::fs::write(p, s).unwrap_or_else(|e| panic!("{} : {e}", p.display()));
}
