//! Éditeurs natifs de la phase 4 : « Recadrer », « Arrière-plan »,
//! « Annoter » (`annotate.rs`), « Redimensionner » (`resize.rs`) et
//! « Anonymiser » (`redact.rs`).
//!
//! - Une fenêtre Win32 ordinaire par éditeur, dessinée en Direct2D et
//!   DirectWrite : aucun contrôle commun, aucun moteur d'interface.
//! - L'image est décodée sur un thread de fond (aperçu réduit) ; la fenêtre
//!   s'affiche aussitôt avec « Chargement… ».
//! - Rendu uniquement sur événement (souris, clavier, taille) : aucun timer,
//!   aucune boucle d'animation. Fenêtre fermée = tout est libéré (cible de
//!   rendu, bitmaps, image décodée).
//! - L'édition validée est appliquée en pleine résolution par la file de
//!   tâches (`jobs`), puis notifiée comme une conversion.
//!
//! Réentrance : une fenêtre Win32 peut recevoir des messages pendant un appel
//! (DestroyWindow, SetCapture, boîte de dialogue des couleurs). Ces appels sont
//! donc faits **hors** de l'emprunt de l'état, via la structure [`Out`].

use crate::i18n;
use crate::ui::{self, rgba, Palette, R};
use crate::{jobs, prefs, sys};
use engines::edit::{self, Background, Color, Edit, Fill, PixelRect, PRESETS};
use engines::image::{DynamicImage, RgbaImage};
use engines::Editor as Kind;
use radial_core::crop::{CropBox, Grip};

mod annotate;
mod redact;
mod resize;
use annotate::AnnotState;
use redact::RedactState;
use resize::ResizeState;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, D2DERR_RECREATE_TARGET, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    D2D1_BITMAP_PROPERTIES, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    ChooseColorW, CC_ANYCOLOR, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_CONTROL, VK_DELETE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Vector2;

/// Demande d'ouverture (postée au puits par le dépôt sur le menu radial).
pub const WM_OPEN_EDITOR: u32 = WM_APP + 10;
/// Aperçu décodé prêt (posté par le thread de chargement à l'éditeur).
const WM_PREVIEW_READY: u32 = WM_APP + 11;

/// Côté maximal de l'aperçu : net pour le recadrage, léger pour l'arrière-plan
/// (recomposé à chaque réglage).
const CROP_PREVIEW: u32 = 2048;
const BG_PREVIEW: u32 = 720;
const RESIZE_PREVIEW: u32 = 1600;

/// Ratios du recadrage (cahier des charges : Libre, 1:1, 16:9, 9:16, 4:3, 3:4).
const CROP_RATIOS: &[(&str, Option<(u32, u32)>)] = &[
    ("Libre", None),
    ("1:1", Some((1, 1))),
    ("16:9", Some((16, 9))),
    ("9:16", Some((9, 16))),
    ("4:3", Some((4, 3))),
    ("3:4", Some((3, 4))),
];
/// Formats du canevas d'arrière-plan.
const BG_RATIOS: &[(&str, Option<(u32, u32)>)] = &[
    ("Auto", None),
    ("1:1", Some((1, 1))),
    ("16:9", Some((16, 9))),
    ("9:16", Some((9, 16))),
    ("4:5", Some((4, 5))),
];

// ---- Ouverture ----------------------------------------------------------------

thread_local! {
    static PENDING: RefCell<Vec<(HWND, Kind, PathBuf)>> = const { RefCell::new(Vec::new()) };
    static EDITORS: RefCell<Vec<Editor>> = const { RefCell::new(Vec::new()) };
    static CLASS: Cell<bool> = const { Cell::new(false) };
    static CUSTOM_COLORS: Cell<[COLORREF; 16]> = const { Cell::new([COLORREF(0xFFFFFF); 16]) };
}

struct Loaded {
    preview: RgbaImage,
    /// Polices du système (éditeur « Annoter » seulement).
    fonts: Option<engines::annotate::Fonts>,
    full: (u32, u32),
    ms: f64,
}

/// Résultats des threads de chargement, par fenêtre destinataire.
static LOADED: Mutex<Vec<(isize, std::result::Result<Loaded, String>)>> = Mutex::new(Vec::new());

/// Demande l'ouverture d'un éditeur. Appelé pendant `Drop` : la fenêtre est
/// créée plus tard, une fois la boucle de glisser-déposer terminée.
pub fn request(sink: HWND, kind: Kind, path: PathBuf) {
    PENDING.with(|p| p.borrow_mut().push((sink, kind, path)));
    // SAFETY: fenêtre puits du thread de l'interface, vivante.
    unsafe {
        let _ = PostMessageW(Some(sink), WM_OPEN_EDITOR, WPARAM(0), LPARAM(0));
    }
}

pub fn open_pending() {
    for (sink, kind, path) in PENDING.with(|p| std::mem::take(&mut *p.borrow_mut())) {
        if let Err(e) = open(sink, kind, path) {
            log!("ÉDITEUR impossible à ouvrir : {e}");
        }
    }
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Crop => i18n::t("Recadrer"),
        Kind::Background => i18n::t("Arrière-plan"),
        Kind::Resize => i18n::t("Redimensionner"),
        Kind::Redact => i18n::t("Anonymiser"),
        Kind::Annotate => i18n::t("Annoter"),
    }
}

fn open(sink: HWND, kind: Kind, path: PathBuf) -> Result<()> {
    let t0 = Instant::now();
    // SAFETY: enregistrement de classe et création de fenêtre sur le thread
    // de l'interface ; la procédure est 'static.
    let hwnd = unsafe {
        let hinstance = GetModuleHandleW(None)?;
        if !CLASS.with(|c| c.replace(true)) {
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc_),
                hInstance: hinstance.into(),
                lpszClassName: w!("Orbelo.Editor"),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                // Icône d'application (groupe 1 des ressources, voir build.rs).
                hIcon: LoadIconW(
                    Some(hinstance.into()),
                    PCWSTR(std::ptr::without_provenance(1)),
                )
                .unwrap_or_default(),
                ..Default::default()
            };
            RegisterClassW(&wc);
        }
        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let (work, scale) = sys::monitor_at(cur);
        let (ww, wh) = (work.right - work.left, work.bottom - work.top);
        let w = ((ww as f32 * 0.72) as i32)
            .max((780.0 * scale) as i32)
            .min(ww);
        let h = ((wh as f32 * 0.80) as i32)
            .max((540.0 * scale) as i32)
            .min(wh);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = HSTRING::from(format!("{} — {name}", kind_name(kind)));
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("Orbelo.Editor"),
            &title,
            WS_OVERLAPPEDWINDOW,
            work.left + (ww - w) / 2,
            work.top + (wh - h) / 2,
            w,
            h,
            None,
            None,
            Some(hinstance.into()),
            None,
        )?
    };
    let light = prefs::light();
    ui::title_bar_theme(hwnd, light);
    let ed = Editor::new(hwnd, sink, kind, path.clone(), light)?;
    EDITORS.with(|l| l.borrow_mut().push(ed));

    // Décodage hors du thread de l'interface.
    let target = hwnd.0 as isize;
    let max = match kind {
        Kind::Crop | Kind::Redact => CROP_PREVIEW,
        Kind::Background => BG_PREVIEW,
        Kind::Resize | Kind::Annotate => RESIZE_PREVIEW,
    };
    let spawned = std::thread::Builder::new()
        .name("orbelo-apercu".into())
        .spawn(move || {
            let t = Instant::now();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                edit::preview(&path, max, max)
            }));
            let r = match r {
                Ok(Ok((preview, _, full))) => Ok(Loaded {
                    preview,
                    fonts: (kind == Kind::Annotate).then(engines::annotate::Fonts::system),
                    full,
                    ms: t.elapsed().as_secs_f64() * 1000.0,
                }),
                Ok(Err(e)) => Err(e.0),
                Err(_) => Err(i18n::t("erreur interne du décodeur (fichier malformé ?)").into()),
            };
            LOADED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((target, r));
            // SAFETY: si la fenêtre a disparu entre-temps, le message est refusé
            // et le résultat est purgé à la prochaine fermeture d'éditeur.
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(target as *mut _)),
                    WM_PREVIEW_READY,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    if spawned.is_err() {
        with_editor(hwnd, |e| {
            e.status = Status::Failed(i18n::t("impossible de démarrer le chargement").into())
        });
    }

    // Premier plan : Windows ne l'accorde qu'au processus qui a reçu la
    // dernière entrée ; après un dépôt c'est l'Explorateur. À défaut, la
    // fenêtre reste au-dessus des autres jusqu'à sa première activation.
    // SAFETY: fenêtre créée ci-dessus par ce thread.
    let fg = unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let fg = SetForegroundWindow(hwnd).as_bool();
        if !fg {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            with_editor(hwnd, |e| e.topmost = true);
        }
        fg
    };
    log!(
        "ÉDITEUR {} ouvert en {:.1} ms (premier plan {})",
        kind_name(kind),
        t0.elapsed().as_secs_f64() * 1000.0,
        if fg {
            "accordé"
        } else {
            "refusé : fenêtre maintenue au-dessus"
        }
    );
    Ok(())
}

fn with_editor<R>(hwnd: HWND, f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    EDITORS.with(|l| {
        let mut g = l.try_borrow_mut().ok()?;
        let e = g.iter_mut().find(|e| e.hwnd == hwnd)?;
        Some(f(e))
    })
}

// ---- Géométrie ----------------------------------------------------------------

// ---- État ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Knob {
    Padding,
    Radius,
    Shadow,
}

impl Knob {
    const ALL: [Knob; 3] = [Knob::Padding, Knob::Radius, Knob::Shadow];
    fn label(self) -> &'static str {
        match self {
            Knob::Padding => "Marges",
            Knob::Radius => "Coins arrondis",
            Knob::Shadow => "Ombre",
        }
    }
    /// Valeur maximale du paramètre (0 = minimum).
    fn max(self) -> f32 {
        match self {
            Knob::Padding => 0.25,
            Knob::Radius => 0.20,
            Knob::Shadow => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ctl {
    Ratio(usize),
    Reset,
    Cancel,
    Apply,
    Preset(usize),
    Custom,
    Gradient,
    Slider(Knob),
    /// Champ numérique (0 largeur, 1 hauteur).
    Field(u8),
    /// Proportions liées.
    Lock,
    /// Choix exclusif propre à l'éditeur (qualité, mode d'anonymisation).
    Mode(usize),
}

/// Style d'un libellé du panneau.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tone {
    /// Titre de section (gras, aligné à gauche).
    Title,
    /// Valeur d'un curseur (discrète, alignée à droite).
    Value,
    /// Note centrée, discrète.
    Note,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    Press(Ctl),
    Slider(Knob, R),
    Crop {
        grip: Grip,
        start: [f32; 4],
        anchor: (f32, f32),
    },
    /// Tracé depuis `anchor` (coordonnées image) : zone à anonymiser ou annotation.
    Zone {
        anchor: (f32, f32),
    },
}

enum Status {
    Loading,
    Failed(String),
    Ready,
}

struct Gfx {
    target: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    bitmap: Option<(ID2D1Bitmap, (u32, u32))>,
}

struct Fonts {
    scale: f32,
    center: IDWriteTextFormat,
    right: IDWriteTextFormat,
    title: IDWriteTextFormat,
}

struct CropState {
    sel: CropBox,
    /// Indice dans `CROP_RATIOS`.
    ratio: usize,
}

struct BgState {
    params: Background,
    /// `None` : couleur personnalisée.
    preset: Option<usize>,
    custom: Color,
    gradient: bool,
    ratio: usize,
}

struct Editor {
    hwnd: HWND,
    sink: HWND,
    kind: Kind,
    path: PathBuf,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    gfx: Option<Gfx>,
    fonts: Option<Fonts>,
    pal: Palette,
    scale: f32,
    size: (f32, f32),
    status: Status,
    image: Option<DynamicImage>,
    full: (u32, u32),
    bitmap_dirty: bool,
    crop: CropState,
    bg: BgState,
    rs: ResizeState,
    rd: RedactState,
    an: AnnotState,
    hover: Option<Ctl>,
    drag: Option<Drag>,
    mouse: (f32, f32),
    tracking: bool,
    topmost: bool,
}

/// Effets à appliquer **après** l'emprunt de l'état (voir l'en-tête du module).
#[derive(Default)]
struct Out {
    redraw: bool,
    close: bool,
    capture: Option<bool>,
    pick_color: bool,
    submit: Option<jobs::Job>,
}

impl Out {
    fn redraw() -> Self {
        Out {
            redraw: true,
            ..Default::default()
        }
    }
}

struct Lay {
    /// Zone de l'image (avant ajustement aux proportions).
    view: R,
    ctls: Vec<(Ctl, R)>,
    /// Barre du bas (recadrage) ou panneau de droite (arrière-plan).
    chrome: R,
    labels: Vec<(String, R, Tone)>,
}

impl Lay {
    fn hit(&self, p: (f32, f32)) -> Option<Ctl> {
        self.ctls
            .iter()
            .find(|(_, r)| r.contains(p))
            .map(|(c, _)| *c)
    }
}

fn color_of(c: Color) -> D2D1_COLOR_F {
    rgba(
        c.0[0] as f32 / 255.0,
        c.0[1] as f32 / 255.0,
        c.0[2] as f32 / 255.0,
        c.0[3] as f32 / 255.0,
    )
}

fn first_color(f: Fill) -> Color {
    match f {
        Fill::Solid(c) => c,
        Fill::Linear { from, .. } => from,
    }
}

fn custom_fill(c: Color, gradient: bool) -> Fill {
    if gradient {
        let d = |v: u8| (v as f32 * 0.72).round() as u8;
        Fill::Linear {
            from: c,
            to: Color([d(c.0[0]), d(c.0[1]), d(c.0[2]), c.0[3]]),
            angle: 135.0,
        }
    } else {
        Fill::Solid(c)
    }
}

/// RVBA alpha droit → BGRA prémultiplié (format natif Direct2D).
fn bgra(img: &RgbaImage) -> Vec<u8> {
    let mut v = Vec::with_capacity(img.as_raw().len());
    for p in img.pixels() {
        let [r, g, b, a] = p.0;
        let m = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
        v.extend_from_slice(&[m(b), m(g), m(r), a]);
    }
    v
}

impl Editor {
    fn new(hwnd: HWND, sink: HWND, kind: Kind, path: PathBuf, light: bool) -> Result<Self> {
        // SAFETY: fabriques COM standard ; GetDpiForWindow/GetClientRect sur une fenêtre valide.
        let (d2d, dwrite, scale, size) = unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            (
                d2d,
                dwrite,
                scale,
                ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32),
            )
        };
        Ok(Editor {
            hwnd,
            sink,
            kind,
            path,
            d2d,
            dwrite,
            gfx: None,
            fonts: None,
            pal: Palette::new(light),
            scale,
            size,
            status: Status::Loading,
            image: None,
            full: (1, 1),
            bitmap_dirty: false,
            crop: CropState {
                sel: CropBox::new((1, 1)),
                ratio: 0,
            },
            bg: BgState {
                params: Background::default(),
                preset: Some(0),
                custom: Color([0x2F, 0x6F, 0x5E, 255]),
                gradient: true,
                ratio: 0,
            },
            rs: ResizeState::new(),
            rd: RedactState::new(),
            an: AnnotState::new(),
            hover: None,
            drag: None,
            mouse: (-1.0, -1.0),
            tracking: false,
            topmost: false,
        })
    }

    fn ready(&self) -> bool {
        matches!(self.status, Status::Ready)
    }

    fn loaded(&mut self, r: std::result::Result<Loaded, String>) {
        match r {
            Ok(l) => {
                log!(
                    "ÉDITEUR aperçu {}×{} (original {}×{}) décodé en {:.0} ms",
                    l.preview.width(),
                    l.preview.height(),
                    l.full.0,
                    l.full.1,
                    l.ms
                );
                self.full = l.full;
                self.crop.sel = CropBox::new(l.full);
                self.resize_reset();
                self.an.fonts = l.fonts;
                self.image = Some(DynamicImage::ImageRgba8(l.preview));
                self.status = Status::Ready;
                self.bitmap_dirty = true;
            }
            Err(e) => {
                log!("ÉDITEUR échec du chargement : {e}");
                self.status = Status::Failed(e);
            }
        }
    }

    // ---- Mise en page ----

    fn layout(&self) -> Lay {
        match self.kind {
            Kind::Crop => self.crop_layout(),
            Kind::Background => self.bg_layout(),
            Kind::Resize => self.resize_layout(),
            Kind::Redact => self.redact_layout(),
            Kind::Annotate => self.annot_layout(),
        }
    }

    fn crop_layout(&self) -> Lay {
        let s = self.scale;
        let (w, h) = self.size;
        let chrome = R::new(0.0, h - 64.0 * s, w, h);
        let view = R::new(24.0 * s, 24.0 * s, w - 24.0 * s, chrome.t - 12.0 * s);
        let mut ctls = Vec::new();
        let ready = self.ready();
        let (ch, cy) = (32.0 * s, chrome.t + 16.0 * s);
        let mut x = 20.0 * s;
        if ready {
            for i in 0..CROP_RATIOS.len() {
                let cw = if i == 0 { 64.0 * s } else { 54.0 * s };
                ctls.push((Ctl::Ratio(i), R::xywh(x, cy, cw, ch)));
                x += cw + 6.0 * s;
            }
        }
        let (bh, by) = (36.0 * s, chrome.t + 14.0 * s);
        let mut rx = w - 20.0 * s;
        let mut buttons = vec![(Ctl::Cancel, 100.0 * s)];
        if ready {
            buttons.insert(0, (Ctl::Apply, 116.0 * s));
            buttons.push((Ctl::Reset, 124.0 * s));
        }
        for (c, bw) in buttons {
            ctls.push((c, R::xywh(rx - bw, by, bw, bh)));
            rx -= bw + 8.0 * s;
        }
        let mut labels = Vec::new();
        if ready {
            let p = self.crop_pixels();
            labels.push((
                format!("{} × {} px", p.w, p.h),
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

    fn bg_layout(&self) -> Lay {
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
                i18n::t("Fond").to_string(),
                R::new(x0, y, x1, y + 22.0 * s),
                Tone::Title,
            ));
            y += 30.0 * s;
            let sw = 38.0 * s;
            let gap = ((x1 - x0) - 5.0 * sw) / 4.0;
            for i in 0..=PRESETS.len() {
                let (col, row) = ((i % 5) as f32, (i / 5) as f32);
                let r = R::xywh(x0 + col * (sw + gap), y + row * (sw + 10.0 * s), sw, sw);
                ctls.push((
                    if i < PRESETS.len() {
                        Ctl::Preset(i)
                    } else {
                        Ctl::Custom
                    },
                    r,
                ));
            }
            y += 2.0 * sw + 10.0 * s + 14.0 * s;
            ctls.push((Ctl::Gradient, R::xywh(x0, y, 120.0 * s, 30.0 * s)));
            y += 30.0 * s + 24.0 * s;

            labels.push((
                i18n::t("Format").to_string(),
                R::new(x0, y, x1, y + 22.0 * s),
                Tone::Title,
            ));
            y += 30.0 * s;
            let n = BG_RATIOS.len() as f32;
            let cw = ((x1 - x0) - (n - 1.0) * 6.0 * s) / n;
            for i in 0..BG_RATIOS.len() {
                ctls.push((
                    Ctl::Ratio(i),
                    R::xywh(x0 + i as f32 * (cw + 6.0 * s), y, cw, 30.0 * s),
                ));
            }
            y += 30.0 * s + 24.0 * s;

            for k in Knob::ALL {
                let v = self.knob(k) / k.max();
                labels.push((
                    i18n::t(k.label()).to_string(),
                    R::new(x0, y, x1, y + 20.0 * s),
                    Tone::Title,
                ));
                labels.push((
                    format!("{:.0} %", v * 100.0),
                    R::new(x0, y, x1, y + 20.0 * s),
                    Tone::Value,
                ));
                y += 22.0 * s;
                ctls.push((Ctl::Slider(k), R::new(x0, y, x1, y + 26.0 * s)));
                y += 26.0 * s + 16.0 * s;
            }
        }
        let (bh, by) = (36.0 * s, h - 20.0 * s - 36.0 * s);
        if ready {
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

    fn knob(&self, k: Knob) -> f32 {
        match k {
            Knob::Padding => self.bg.params.padding,
            Knob::Radius => self.bg.params.radius,
            Knob::Shadow => self.bg.params.shadow,
        }
    }

    fn set_knob(&mut self, k: Knob, x: f32, track: R) {
        let pad = 9.0 * self.scale;
        let v = ((x - track.l - pad) / (track.w() - 2.0 * pad)).clamp(0.0, 1.0) * k.max();
        match k {
            Knob::Padding => self.bg.params.padding = v,
            Knob::Radius => self.bg.params.radius = v,
            Knob::Shadow => self.bg.params.shadow = v,
        }
        self.bitmap_dirty = true;
    }

    fn label_of(&self, c: Ctl) -> &'static str {
        // Libellés des tables (ratios, outils, modes…) traduits à l'affichage.
        i18n::t(match c {
            Ctl::Ratio(i) => match self.kind {
                Kind::Crop => CROP_RATIOS[i].0,
                Kind::Background => BG_RATIOS[i].0,
                Kind::Annotate => annotate::WIDTHS[i].0,
                Kind::Resize | Kind::Redact => "",
            },
            Ctl::Reset if matches!(self.kind, Kind::Redact | Kind::Annotate) => "Tout effacer",
            Ctl::Reset => "Réinitialiser",
            Ctl::Cancel => {
                if self.ready() {
                    "Annuler"
                } else {
                    "Fermer"
                }
            }
            Ctl::Apply => match self.kind {
                Kind::Crop => "Recadrer",
                Kind::Background => "Exporter PNG",
                Kind::Resize => "Redimensionner",
                Kind::Redact => "Anonymiser",
                Kind::Annotate => "Enregistrer",
            },
            Ctl::Gradient => "Dégradé",
            Ctl::Custom => "+",
            Ctl::Lock => "Proportions liées",
            Ctl::Preset(i) if self.kind == Kind::Resize => resize::PRESETS[i].0,
            Ctl::Mode(i) if self.kind == Kind::Resize => resize::QUALITY[i].0,
            Ctl::Mode(i) if self.kind == Kind::Annotate => annotate::TOOLS[i].0,
            Ctl::Mode(i) => redact::MODES[i],
            Ctl::Preset(_) | Ctl::Slider(_) | Ctl::Field(_) => "",
        })
    }

    fn selected(&self, c: Ctl) -> bool {
        match (self.kind, c) {
            (Kind::Crop, Ctl::Ratio(i)) => self.crop.ratio == i,
            (Kind::Background, Ctl::Ratio(i)) => self.bg.ratio == i,
            (Kind::Background, Ctl::Preset(i)) => self.bg.preset == Some(i),
            (Kind::Resize, Ctl::Preset(i)) => {
                self.preset_size(resize::PRESETS[i].1) == (self.rs.w, self.rs.h)
            }
            (Kind::Resize, Ctl::Mode(i)) => self.rs.quality == i,
            (Kind::Redact, Ctl::Mode(i)) => self.rd.mode == i,
            (Kind::Annotate, Ctl::Mode(i)) => self.an.tool == i,
            (Kind::Annotate, Ctl::Preset(i)) => self.an.color == i,
            (Kind::Annotate, Ctl::Ratio(i)) => self.an.width == i,
            (_, Ctl::Lock) => self.rs.lock,
            (_, Ctl::Custom) => self.bg.preset.is_none(),
            (_, Ctl::Gradient) => matches!(self.bg.params.fill, Fill::Linear { .. }),
            _ => false,
        }
    }

    // ---- Recadrage ----

    /// Zone d'affichage de l'image entière.
    fn image_rect(&self, lay: &Lay) -> R {
        lay.view.fit(self.full.0 as f32, self.full.1 as f32, 4.0)
    }

    fn crop_pixels(&self) -> PixelRect {
        let (x, y, w, h) = self.crop.sel.pixels();
        PixelRect { x, y, w, h }
    }

    fn to_screen(&self, d: R) -> R {
        let (sx, sy) = (d.w() / self.full.0 as f32, d.h() / self.full.1 as f32);
        let r = self.crop.sel.r;
        R::new(
            d.l + r[0] * sx,
            d.t + r[1] * sy,
            d.l + r[2] * sx,
            d.t + r[3] * sy,
        )
    }

    fn to_image(&self, d: R, p: (f32, f32)) -> (f32, f32) {
        let (fw, fh) = (self.full.0 as f32, self.full.1 as f32);
        (
            ((p.0 - d.l) / d.w() * fw).clamp(0.0, fw),
            ((p.1 - d.t) / d.h() * fh).clamp(0.0, fh),
        )
    }

    fn grip_at(&self, p: (f32, f32), d: R) -> Option<Grip> {
        let c = self.to_screen(d);
        let tol = 12.0 * self.scale;
        let near = |a: f32, b: f32| (a - b).abs() <= tol;
        let corners = [(c.l, c.t), (c.r, c.t), (c.r, c.b), (c.l, c.b)];
        if let Some(i) = corners
            .iter()
            .position(|&(x, y)| near(p.0, x) && near(p.1, y))
        {
            return Some(Grip::Corner(i as u8));
        }
        let in_x = p.0 > c.l && p.0 < c.r;
        let in_y = p.1 > c.t && p.1 < c.b;
        if in_x && near(p.1, c.t) {
            return Some(Grip::Edge(0));
        }
        if in_y && near(p.0, c.r) {
            return Some(Grip::Edge(1));
        }
        if in_x && near(p.1, c.b) {
            return Some(Grip::Edge(2));
        }
        if in_y && near(p.0, c.l) {
            return Some(Grip::Edge(3));
        }
        if c.contains(p) {
            return Some(Grip::Move);
        }
        d.contains(p).then_some(Grip::New)
    }

    fn set_ratio(&mut self, i: usize) {
        match self.kind {
            Kind::Crop => {
                self.crop.ratio = i;
                self.crop.sel.set_ratio(CROP_RATIOS[i].1);
            }
            Kind::Background => {
                self.bg.ratio = i;
                self.bg.params.ratio = BG_RATIOS[i].1;
                self.bitmap_dirty = true;
            }
            Kind::Annotate => self.an.width = i,
            Kind::Resize | Kind::Redact => {}
        }
    }

    // ---- Événements ----

    fn activate(&mut self, c: Ctl) -> Out {
        if !matches!(c, Ctl::Field(_)) {
            self.commit_field();
        }
        self.commit_text();
        match c {
            Ctl::Ratio(i) => self.set_ratio(i),
            Ctl::Reset => match self.kind {
                Kind::Redact => {
                    self.rd.zones.clear();
                    self.rd.selected = None;
                    self.bitmap_dirty = true;
                }
                Kind::Resize => self.resize_reset(),
                Kind::Annotate => {
                    self.an.marks.clear();
                    self.an.typing = None;
                    self.bitmap_dirty = true;
                }
                _ => {
                    self.crop.ratio = 0;
                    self.crop.sel.reset();
                }
            },
            Ctl::Cancel => {
                log!("ÉDITEUR {} annulé", kind_name(self.kind));
                return Out {
                    close: true,
                    ..Default::default()
                };
            }
            Ctl::Apply => return self.apply(),
            Ctl::Preset(i) if self.kind == Kind::Resize => {
                (self.rs.w, self.rs.h) = self.preset_size(resize::PRESETS[i].1);
            }
            Ctl::Preset(i) if self.kind == Kind::Annotate => self.an.color = i,
            Ctl::Mode(i) => match self.kind {
                Kind::Resize => self.rs.quality = i,
                Kind::Annotate => self.an.tool = i,
                _ => {
                    self.rd.mode = i;
                    self.bitmap_dirty = true;
                }
            },
            Ctl::Lock => {
                self.rs.lock = !self.rs.lock;
                if self.rs.lock {
                    self.set_dim(0, self.rs.w);
                }
            }
            Ctl::Field(f) => self.focus_field(f),
            Ctl::Preset(i) => {
                self.bg.preset = Some(i);
                self.bg.params.fill = PRESETS[i].1;
                self.bitmap_dirty = true;
            }
            Ctl::Custom => {
                return Out {
                    pick_color: true,
                    ..Default::default()
                }
            }
            Ctl::Gradient => {
                if let Some(i) = self.bg.preset.take() {
                    self.bg.custom = first_color(PRESETS[i].1);
                }
                self.bg.gradient = !matches!(self.bg.params.fill, Fill::Linear { .. });
                self.bg.params.fill = custom_fill(self.bg.custom, self.bg.gradient);
                self.bitmap_dirty = true;
            }
            Ctl::Slider(_) => {}
        }
        Out::redraw()
    }

    fn apply(&mut self) -> Out {
        if !self.ready() {
            return Out::default();
        }
        self.commit_field();
        let (id, label, edit) = match self.kind {
            Kind::Crop => (
                "edit.crop",
                "Recadrer",
                Some(Edit::Crop(self.crop_pixels())),
            ),
            Kind::Background => (
                "edit.background",
                "Arrière-plan",
                Some(Edit::Background(self.bg.params)),
            ),
            Kind::Resize => ("edit.resize", "Redimensionner", self.resize_edit()),
            Kind::Redact => ("edit.redact", "Anonymiser", self.redact_edit()),
            Kind::Annotate => ("edit.annotate", "Annoter", self.annot_edit()),
        };
        // Rien à appliquer (taille invalide, aucune zone) : la fenêtre reste ouverte.
        let Some(edit) = edit else {
            return Out::redraw();
        };
        log!("ÉDITEUR {} validé : {edit:?}", kind_name(self.kind));
        let job = jobs::Job::Edit {
            id,
            label,
            path: self.path.clone(),
            edit,
        };
        Out {
            submit: Some(job),
            close: true,
            ..Default::default()
        }
    }

    fn set_custom(&mut self, c: Color) {
        self.bg.custom = c;
        self.bg.preset = None;
        self.bg.params.fill = custom_fill(c, self.bg.gradient);
        self.bitmap_dirty = true;
    }

    fn mouse_down(&mut self, p: (f32, f32)) -> Out {
        self.mouse = p;
        let lay = self.layout();
        if self.rs.focus.is_some() && !matches!(lay.hit(p), Some(Ctl::Field(_))) {
            self.commit_field();
        }
        let capture = Out {
            redraw: true,
            capture: Some(true),
            ..Default::default()
        };
        if let Some(c) = lay.hit(p) {
            if let Ctl::Slider(k) = c {
                let track = lay
                    .ctls
                    .iter()
                    .find(|(x, _)| *x == c)
                    .map(|(_, r)| *r)
                    .unwrap_or_default();
                self.set_knob(k, p.0, track);
                self.drag = Some(Drag::Slider(k, track));
            } else {
                self.drag = Some(Drag::Press(c));
            }
            return capture;
        }
        if self.kind == Kind::Crop && self.ready() {
            let d = self.image_rect(&lay);
            if let Some(grip) = self.grip_at(p, d) {
                let m = self.to_image(d, p);
                self.drag = Some(Drag::Crop {
                    grip,
                    start: self.crop.sel.r,
                    anchor: m,
                });
                return capture;
            }
        }
        if self.kind == Kind::Redact && self.ready() {
            let d = self.image_rect(&lay);
            if d.contains(p) {
                self.drag = Some(Drag::Zone {
                    anchor: self.to_image(d, p),
                });
                return capture;
            }
        }
        if self.kind == Kind::Annotate && self.ready() {
            let d = self.image_rect(&lay);
            if d.contains(p) {
                if self.annot_press(d, p) {
                    self.drag = Some(Drag::Zone {
                        anchor: self.to_image(d, p),
                    });
                    return capture;
                }
            } else {
                self.commit_text();
            }
        }
        Out::redraw()
    }

    fn mouse_move(&mut self, p: (f32, f32)) -> Out {
        self.mouse = p;
        match self.drag {
            Some(Drag::Slider(k, track)) => {
                self.set_knob(k, p.0, track);
                Out::redraw()
            }
            Some(Drag::Crop {
                grip,
                start,
                anchor,
            }) => {
                let d = self.image_rect(&self.layout());
                let m = self.to_image(d, p);
                // Nouvelle sélection : un simple clic (ou un tremblement de
                // quelques pixels) ne remplace pas la sélection existante.
                let (sx, sy) = (d.w() / self.full.0 as f32, d.h() / self.full.1 as f32);
                let tiny = ((m.0 - anchor.0) * sx).abs() < 6.0 * self.scale
                    && ((m.1 - anchor.1) * sy).abs() < 6.0 * self.scale;
                if grip == Grip::New && tiny {
                    self.crop.sel.r = start;
                } else {
                    self.crop.sel.drag(grip, start, anchor, m);
                }
                Out::redraw()
            }
            Some(Drag::Zone { .. }) => {
                if self.kind == Kind::Annotate {
                    let d = self.image_rect(&self.layout());
                    self.annot_move(d, p);
                }
                Out::redraw()
            }
            _ => {
                let h = self.layout().hit(p);
                if h != self.hover {
                    self.hover = h;
                    Out::redraw()
                } else {
                    Out::default()
                }
            }
        }
    }

    fn mouse_up(&mut self, p: (f32, f32)) -> Out {
        let drag = self.drag.take();
        let mut out = Out {
            redraw: true,
            capture: Some(false),
            ..Default::default()
        };
        match drag {
            Some(Drag::Press(c)) if self.layout().hit(p) == Some(c) => {
                let a = self.activate(c);
                out.close = a.close;
                out.pick_color = a.pick_color;
                out.submit = a.submit;
            }
            Some(Drag::Zone { anchor }) => {
                let d = self.image_rect(&self.layout());
                if self.kind == Kind::Annotate {
                    self.annot_release(d, anchor, p);
                } else {
                    self.finish_zone(d, anchor, p);
                }
            }
            _ => {}
        }
        out
    }

    fn key(&mut self, vk: u16) -> Out {
        // SAFETY: lecture d'état clavier du thread courant.
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let step = if shift { 10.0 } else { 1.0 };
        // Champ en cours de saisie : Entrée valide le champ, Échap le quitte.
        if self.rs.focus.is_some() {
            if vk == VK_RETURN.0 {
                self.commit_field();
                return Out::redraw();
            }
            if vk == VK_ESCAPE.0 {
                self.rs.focus = None;
                return Out::redraw();
            }
        }
        // Texte d'annotation en saisie : toutes les touches passent par WM_CHAR.
        if self.an.typing.is_some() {
            return Out::default();
        }
        if matches!(self.kind, Kind::Redact | Kind::Annotate) && self.ready() {
            // SAFETY: idem.
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            if vk == VK_DELETE.0 || vk == VK_BACK.0 || (ctrl && vk == u16::from(b'Z')) {
                return if self.kind == Kind::Redact {
                    self.remove_zone()
                } else {
                    self.annot_undo()
                };
            }
        }
        let (dx, dy) = match vk {
            v if v == VK_RETURN.0 => return self.apply(),
            v if v == VK_ESCAPE.0 => return self.activate(Ctl::Cancel),
            v if v == VK_LEFT.0 => (-step, 0.0),
            v if v == VK_RIGHT.0 => (step, 0.0),
            v if v == VK_UP.0 => (0.0, -step),
            v if v == VK_DOWN.0 => (0.0, step),
            _ => return Out::default(),
        };
        if self.kind != Kind::Crop || !self.ready() {
            return Out::default();
        }
        self.crop.sel.nudge(dx, dy);
        Out::redraw()
    }

    /// Caractère saisi (WM_CHAR, UTF-16).
    fn char(&mut self, ch: u16) -> Out {
        match self.kind {
            Kind::Resize if self.ready() => self.resize_char(ch),
            Kind::Annotate if self.ready() => self.annot_char(ch),
            _ => Out::default(),
        }
    }

    fn cursor(&self) -> PCWSTR {
        let grip = match self.drag {
            Some(Drag::Crop { grip, .. }) => Some(grip),
            Some(Drag::Zone { .. }) => return IDC_CROSS,
            Some(_) => return IDC_HAND,
            None => {
                let lay = self.layout();
                match lay.hit(self.mouse) {
                    Some(Ctl::Field(_)) => return IDC_IBEAM,
                    Some(_) => return IDC_HAND,
                    None => {}
                }
                if matches!(self.kind, Kind::Redact | Kind::Annotate)
                    && self.ready()
                    && self.image_rect(&lay).contains(self.mouse)
                {
                    let text = self.kind == Kind::Annotate
                        && annotate::TOOLS[self.an.tool].1 == annotate::Tool::Text;
                    return if text { IDC_IBEAM } else { IDC_CROSS };
                }
                if self.kind == Kind::Crop && self.ready() {
                    self.grip_at(self.mouse, self.image_rect(&lay))
                } else {
                    None
                }
            }
        };
        match grip {
            Some(Grip::Corner(0 | 2)) => IDC_SIZENWSE,
            Some(Grip::Corner(_)) => IDC_SIZENESW,
            Some(Grip::Edge(0 | 2)) => IDC_SIZENS,
            Some(Grip::Edge(_)) => IDC_SIZEWE,
            Some(Grip::Move) => IDC_SIZEALL,
            Some(Grip::New) => IDC_CROSS,
            None => IDC_ARROW,
        }
    }

    // ---- Rendu ----

    fn ensure_gfx(&mut self) -> Result<()> {
        if self.gfx.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: if prefs::editor_gpu() {
                    D2D1_RENDER_TARGET_TYPE_DEFAULT
                } else {
                    D2D1_RENDER_TARGET_TYPE_SOFTWARE
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: D2D_SIZE_U {
                    width: self.size.0.max(1.0) as u32,
                    height: self.size.1.max(1.0) as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            // SAFETY: fenêtre valide de ce thread, structures complètes.
            unsafe {
                let target = self.d2d.CreateHwndRenderTarget(&props, &hprops)?;
                let brush = target.CreateSolidColorBrush(&self.pal.text, None)?;
                self.gfx = Some(Gfx {
                    target,
                    brush,
                    bitmap: None,
                });
            }
            self.bitmap_dirty = true;
        }
        if self.fonts.as_ref().map(|f| f.scale) != Some(self.scale) {
            let s = self.scale;
            self.fonts = Some(Fonts {
                scale: s,
                center: self.format(
                    13.0 * s,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                )?,
                right: self.format(
                    12.0 * s,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                )?,
                title: self.format(
                    14.0 * s,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
            });
        }
        if self.bitmap_dirty {
            self.bitmap_dirty = false;
            self.upload()?;
        }
        Ok(())
    }

    fn format(
        &self,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        align: DWRITE_TEXT_ALIGNMENT,
    ) -> Result<IDWriteTextFormat> {
        ui::text_format(&self.dwrite, size, weight, align)
    }

    /// (Re)crée le bitmap affiché : l'aperçu (recadrage) ou la composition
    /// d'arrière-plan recalculée sur l'aperçu réduit.
    fn upload(&mut self) -> Result<()> {
        let Some(g) = self.gfx.as_mut() else {
            return Ok(());
        };
        g.bitmap = None;
        let Some(img) = self.image.as_ref() else {
            return Ok(());
        };
        let composed;
        let src: &RgbaImage = match self.kind {
            Kind::Redact => {
                composed = self.redact_preview(img);
                &composed
            }
            Kind::Annotate => {
                composed = self.annot_preview(img);
                &composed
            }
            Kind::Crop | Kind::Resize => match img.as_rgba8() {
                Some(i) => i,
                None => return Ok(()),
            },
            Kind::Background => match edit::compose_background(img, &self.bg.params) {
                Ok(c) => {
                    composed = c;
                    &composed
                }
                Err(e) => {
                    log!("ÉDITEUR composition impossible : {e}");
                    return Ok(());
                }
            },
        };
        let (w, h) = src.dimensions();
        let data = bgra(src);
        let Some(g) = self.gfx.as_mut() else {
            return Ok(());
        };
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        // SAFETY: `data` contient h lignes de 4·w octets et vit pendant l'appel.
        let bmp = unsafe {
            g.target.CreateBitmap(
                D2D_SIZE_U {
                    width: w,
                    height: h,
                },
                Some(data.as_ptr() as *const _),
                4 * w,
                &props,
            )?
        };
        g.bitmap = Some((bmp, (w, h)));
        Ok(())
    }

    /// Dessine la fenêtre ; renvoie `true` si la cible doit être recréée.
    fn paint(&mut self) -> bool {
        if let Err(e) = self.ensure_gfx() {
            log!("ÉDITEUR rendu impossible : {e}");
            return false;
        }
        let lay = self.layout();
        let (Some(g), Some(f)) = (self.gfx.as_ref(), self.fonts.as_ref()) else {
            return false;
        };
        let p = Painter {
            c: ui::Canvas::new(&g.target, &g.brush),
            g,
            f,
            s: self.scale,
        };
        // SAFETY: rendu entre BeginDraw et EndDraw sur la cible de cette fenêtre.
        let r = unsafe {
            g.target.BeginDraw();
            g.target.Clear(Some(&self.pal.bg));
            self.draw_content(&p, &lay);
            p.fill(lay.chrome, self.pal.panel);
            let line = match self.kind {
                Kind::Crop | Kind::Redact => {
                    R::new(lay.chrome.l, lay.chrome.t, lay.chrome.r, lay.chrome.t + 1.0)
                }
                Kind::Background | Kind::Resize | Kind::Annotate => {
                    R::new(lay.chrome.l, lay.chrome.t, lay.chrome.l + 1.0, lay.chrome.b)
                }
            };
            p.fill(line, self.pal.line);
            for (text, r, tone) in &lay.labels {
                match tone {
                    Tone::Title => p.text(&f.title, text, *r, self.pal.text),
                    Tone::Value => p.text(&f.right, text, *r, self.pal.subtle),
                    Tone::Note => p.text(&f.center, text, *r, self.pal.subtle),
                }
            }
            for &(c, r) in &lay.ctls {
                self.draw_ctl(&p, c, r);
            }
            g.target.EndDraw(None, None)
        };
        match r {
            Err(e) if e.code() == D2DERR_RECREATE_TARGET => {
                self.gfx = None;
                true
            }
            Err(e) => {
                log!("ÉDITEUR EndDraw : {e}");
                false
            }
            Ok(()) => false,
        }
    }

    /// # Safety
    /// Entre BeginDraw et EndDraw.
    unsafe fn draw_content(&self, p: &Painter, lay: &Lay) {
        let msg = match &self.status {
            Status::Loading => Some(i18n::t("Chargement de l'aperçu…").to_string()),
            Status::Failed(e) => Some(i18n::tf(
                "Impossible d'ouvrir l'image : {}",
                &[&i18n::err(e)],
            )),
            Status::Ready => None,
        };
        if let Some(m) = msg {
            p.text(&p.f.center, &m, lay.view, self.pal.subtle);
            return;
        }
        let Some((bmp, (bw, bh))) = p.g.bitmap.as_ref() else {
            return;
        };
        match self.kind {
            Kind::Crop => {
                let d = self.image_rect(lay);
                let mode = if d.w() > *bw as f32 * 1.5 {
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                } else {
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR
                };
                // SAFETY: cf. contrat de la fonction.
                unsafe {
                    p.g.target.DrawBitmap(bmp, Some(&d.d2d()), 1.0, mode, None);
                }
                let c = self.to_screen(d);
                let dim = rgba(0.0, 0.0, 0.0, 0.58);
                p.fill(R::new(d.l, d.t, d.r, c.t), dim);
                p.fill(R::new(d.l, c.b, d.r, d.b), dim);
                p.fill(R::new(d.l, c.t, c.l, c.b), dim);
                p.fill(R::new(c.r, c.t, d.r, c.b), dim);
                let white = rgba(1.0, 1.0, 1.0, 1.0);
                let faint = rgba(1.0, 1.0, 1.0, if self.drag.is_some() { 0.55 } else { 0.28 });
                for k in 1..3 {
                    let fx = c.l + c.w() * k as f32 / 3.0;
                    let fy = c.t + c.h() * k as f32 / 3.0;
                    p.line((fx, c.t), (fx, c.b), 1.0, faint);
                    p.line((c.l, fy), (c.r, fy), 1.0, faint);
                }
                p.stroke(c, 1.5 * p.s, white);
                // Poignées : équerres aux coins, barrettes au milieu des côtés.
                let (t, l) = (4.0 * p.s, (18.0 * p.s).min(c.w() / 3.0).min(c.h() / 3.0));
                for (x, y, sx, sy) in [
                    (c.l, c.t, 1.0, 1.0),
                    (c.r, c.t, -1.0, 1.0),
                    (c.r, c.b, -1.0, -1.0),
                    (c.l, c.b, 1.0, -1.0),
                ] {
                    p.fill(
                        R::new(
                            x.min(x + sx * l),
                            y - sy * t / 2.0,
                            x.max(x + sx * l),
                            y + sy * t / 2.0,
                        )
                        .norm(),
                        white,
                    );
                    p.fill(
                        R::new(
                            x - sx * t / 2.0,
                            y.min(y + sy * l),
                            x + sx * t / 2.0,
                            y.max(y + sy * l),
                        )
                        .norm(),
                        white,
                    );
                }
                let (mx, my) = ((c.l + c.r) / 2.0, (c.t + c.b) / 2.0);
                for r in [
                    R::new(mx - l / 2.0, c.t - t / 2.0, mx + l / 2.0, c.t + t / 2.0),
                    R::new(mx - l / 2.0, c.b - t / 2.0, mx + l / 2.0, c.b + t / 2.0),
                    R::new(c.l - t / 2.0, my - l / 2.0, c.l + t / 2.0, my + l / 2.0),
                    R::new(c.r - t / 2.0, my - l / 2.0, c.r + t / 2.0, my + l / 2.0),
                ] {
                    p.fill(r, white);
                }
            }
            Kind::Background => {
                let d = lay.view.fit(*bw as f32, *bh as f32, 2.0);
                // SAFETY: cf. contrat de la fonction.
                unsafe {
                    p.g.target.DrawBitmap(
                        bmp,
                        Some(&d.d2d()),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                }
                p.stroke(d.inflate(0.5), 1.0, self.pal.line);
                let (fw, fh) = self.final_size();
                p.text(
                    &p.f.center,
                    &format!("{fw} × {fh} px · PNG"),
                    R::new(d.l, d.b + 4.0 * p.s, d.r, d.b + 26.0 * p.s),
                    self.pal.subtle,
                );
            }
            Kind::Resize => {
                // Proportions du résultat (déformation visible si elles sont
                // déliées), jamais affiché plus grand que sa taille réelle.
                let (tw, th) = (self.rs.w as f32, self.rs.h as f32);
                let d = lay.view.inflate(-14.0 * p.s).fit(tw, th, 1.0);
                let nearest = matches!(resize::QUALITY[self.rs.quality].1, edit::Filter::Nearest);
                let mode = if nearest {
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                } else {
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR
                };
                // SAFETY: cf. contrat de la fonction.
                unsafe {
                    p.g.target.DrawBitmap(bmp, Some(&d.d2d()), 1.0, mode, None);
                }
                p.stroke(d.inflate(0.5), 1.0, self.pal.line);
                let (fw, fh) = self.full;
                p.text(
                    &p.f.center,
                    &format!("{fw} × {fh} → {} × {} px", self.rs.w, self.rs.h),
                    R::new(lay.view.l, d.b + 4.0 * p.s, lay.view.r, d.b + 26.0 * p.s),
                    self.pal.subtle,
                );
            }
            Kind::Redact => {
                let d = self.image_rect(lay);
                let mode = if d.w() > *bw as f32 * 1.5 {
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                } else {
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR
                };
                // SAFETY: cf. contrat de la fonction.
                unsafe {
                    p.g.target.DrawBitmap(bmp, Some(&d.d2d()), 1.0, mode, None);
                }
                let outline = rgba(1.0, 1.0, 1.0, 0.75);
                for (i, z) in self.rd.zones.iter().enumerate() {
                    let r = self.zone_screen(d, *z);
                    if self.rd.selected == Some(i) {
                        p.stroke(r.inflate(1.0), 2.0 * p.s, self.pal.accent);
                    } else {
                        p.stroke(r, 1.0, outline);
                    }
                }
                if let Some(Drag::Zone { anchor }) = self.drag {
                    let m = self.to_image(d, self.mouse);
                    let r = self.zone_screen(d, redact::zone_from(anchor, m, self.full));
                    p.fill(
                        r,
                        D2D1_COLOR_F {
                            a: 0.28,
                            ..self.pal.accent
                        },
                    );
                    p.stroke(r, 1.5 * p.s, self.pal.accent);
                }
            }
            Kind::Annotate => {
                let d = self.image_rect(lay);
                let mode = if d.w() > *bw as f32 * 1.5 {
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                } else {
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR
                };
                // SAFETY: cf. contrat de la fonction.
                unsafe {
                    p.g.target.DrawBitmap(bmp, Some(&d.d2d()), 1.0, mode, None);
                    self.draw_annot_overlay(p, d);
                }
            }
        }
    }

    /// Dimensions du PNG final (mêmes règles que `edit::compose_background`).
    fn final_size(&self) -> (u32, u32) {
        let (cw, ch) = self.full;
        let pad = (self.bg.params.padding.clamp(0.0, 0.5) * cw.max(ch) as f32).round();
        let (mut w, mut h) = (cw as f32 + 2.0 * pad, ch as f32 + 2.0 * pad);
        if let Some((rw, rh)) = self.bg.params.ratio {
            let t = rw.max(1) as f32 / rh.max(1) as f32;
            if w / h < t {
                w = (h * t).round();
            } else {
                h = (w / t).round();
            }
        }
        (w as u32, h as u32)
    }

    /// # Safety
    /// Entre BeginDraw et EndDraw.
    unsafe fn draw_ctl(&self, p: &Painter, c: Ctl, r: R) {
        let pal = self.pal;
        let hovered = self.hover == Some(c) || matches!(self.drag, Some(Drag::Press(x)) if x == c);
        let selected = self.selected(c);
        match c {
            Ctl::Preset(i) if self.kind == Kind::Annotate => {
                let (cx, cy) = ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0);
                let rad = r.w() / 2.0 - 4.0 * p.s;
                if selected {
                    p.circle_stroke((cx, cy), r.w() / 2.0, 2.0 * p.s, pal.accent);
                } else if hovered {
                    p.circle_stroke((cx, cy), r.w() / 2.0, 2.0 * p.s, pal.hover);
                }
                p.circle((cx, cy), rad, color_of(annotate::COLORS[i]));
                p.circle_stroke((cx, cy), rad, 1.0, pal.line);
            }
            Ctl::Preset(_) | Ctl::Custom if self.kind == Kind::Background => {
                let fill = match c {
                    Ctl::Preset(i) => PRESETS[i].1,
                    _ => custom_fill(self.bg.custom, self.bg.gradient),
                };
                if selected {
                    p.round_stroke(r.inflate(3.5 * p.s), 10.0 * p.s, 2.0 * p.s, pal.accent);
                } else if hovered {
                    p.round_stroke(r.inflate(3.5 * p.s), 10.0 * p.s, 2.0 * p.s, pal.hover);
                }
                p.swatch(r, 8.0 * p.s, fill);
                p.round_stroke(r, 8.0 * p.s, 1.0, pal.line);
                if c == Ctl::Custom {
                    let col = first_color(fill).0;
                    let lum =
                        0.2126 * col[0] as f32 + 0.7152 * col[1] as f32 + 0.0722 * col[2] as f32;
                    let ink = if lum > 140.0 {
                        rgba(0.0, 0.0, 0.0, 0.75)
                    } else {
                        rgba(1.0, 1.0, 1.0, 0.9)
                    };
                    p.text(&p.f.center, "+", r, ink);
                }
            }
            Ctl::Slider(k) => {
                let pad = 9.0 * p.s;
                let (cy, x0, x1) = ((r.t + r.b) / 2.0, r.l + pad, r.r - pad);
                let v = self.knob(k) / k.max();
                let xv = x0 + (x1 - x0) * v;
                let th = 4.0 * p.s;
                p.round_fill(
                    R::new(x0, cy - th / 2.0, x1, cy + th / 2.0),
                    th / 2.0,
                    pal.surface,
                );
                p.round_fill(
                    R::new(x0, cy - th / 2.0, xv, cy + th / 2.0),
                    th / 2.0,
                    pal.accent,
                );
                let kr = if hovered { 9.0 } else { 8.0 } * p.s;
                p.circle((xv, cy), kr, rgba(1.0, 1.0, 1.0, 1.0));
                p.circle_stroke((xv, cy), kr, 1.0, pal.line);
            }
            Ctl::Field(f) => {
                let focused = self.rs.focus == Some(f);
                let bg = if hovered && !focused {
                    pal.hover
                } else {
                    pal.surface
                };
                p.round_fill(r, 6.0 * p.s, bg);
                if focused {
                    p.round_stroke(r, 6.0 * p.s, 2.0 * p.s, pal.accent);
                } else {
                    p.round_stroke(r, 6.0 * p.s, 1.0, pal.line);
                }
                p.text(&p.f.center, &self.field_text(f), r, pal.text);
            }
            _ => {
                let primary = c == Ctl::Apply;
                let bg = if primary || selected {
                    pal.accent
                } else if hovered {
                    pal.hover
                } else {
                    pal.surface
                };
                p.round_fill(r, 6.0 * p.s, bg);
                if primary && hovered {
                    p.round_fill(r, 6.0 * p.s, rgba(1.0, 1.0, 1.0, 0.12));
                }
                let ink = if primary || selected {
                    pal.accent_text
                } else {
                    pal.text
                };
                p.text(&p.f.center, self.label_of(c), r, ink);
            }
        }
    }
}

/// Primitives du canevas partagé ([`ui::Canvas`]) et accès aux polices et à
/// la cible de l'éditeur. Toutes les méthodes supposent un BeginDraw actif.
struct Painter<'a> {
    c: ui::Canvas<'a>,
    g: &'a Gfx,
    f: &'a Fonts,
    s: f32,
}

impl<'a> std::ops::Deref for Painter<'a> {
    type Target = ui::Canvas<'a>;
    fn deref(&self) -> &ui::Canvas<'a> {
        &self.c
    }
}

impl Painter<'_> {
    /// Pastille remplie par un fond (uni ou dégradé), comme dans le résultat.
    fn swatch(&self, r: R, radius: f32, fill: Fill) {
        match fill {
            Fill::Solid(c) => self.round_fill(r, radius, color_of(c)),
            Fill::Linear { from, to, angle } => {
                let (sn, cs) = angle.to_radians().sin_cos();
                let (cx, cy) = ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0);
                let half = 0.5 * ((r.w() * cs).abs() + (r.h() * sn).abs());
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: color_of(from),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: color_of(to),
                    },
                ];
                // SAFETY: appelé entre BeginDraw et EndDraw ; ressources de la même cible.
                unsafe {
                    let Ok(coll) = self.g.target.CreateGradientStopCollection(
                        &stops,
                        D2D1_GAMMA_2_2,
                        D2D1_EXTEND_MODE_CLAMP,
                    ) else {
                        return self.round_fill(r, radius, color_of(from));
                    };
                    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: Vector2 {
                            X: cx - cs * half,
                            Y: cy - sn * half,
                        },
                        endPoint: Vector2 {
                            X: cx + cs * half,
                            Y: cy + sn * half,
                        },
                    };
                    if let Ok(b) = self.g.target.CreateLinearGradientBrush(&props, None, &coll) {
                        self.g
                            .target
                            .FillRoundedRectangle(&ui::Canvas::rr(r, radius), &b);
                    }
                }
            }
        }
    }
}

// ---- Procédure de fenêtre -----------------------------------------------------

fn after(hwnd: HWND, o: Out) {
    // SAFETY: appels sur une fenêtre de ce thread, hors de tout emprunt.
    unsafe {
        match o.capture {
            Some(true) => {
                SetCapture(hwnd);
            }
            Some(false) => {
                let _ = ReleaseCapture();
            }
            None => {}
        }
        if o.pick_color {
            pick_color(hwnd);
        }
        if let Some(job) = o.submit {
            if let Some(sink) = with_editor(hwnd, |e| e.sink) {
                jobs::submit(sink, job);
            }
        }
        if o.close {
            let _ = DestroyWindow(hwnd);
        } else if o.redraw {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

/// Boîte de dialogue native de choix de couleur (comdlg32, hors ligne).
fn pick_color(hwnd: HWND) {
    let Some(init) = with_editor(hwnd, |e| e.bg.custom) else {
        return;
    };
    let mut custom = CUSTOM_COLORS.with(|c| c.get());
    let mut cc = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: hwnd,
        rgbResult: COLORREF(init.0[0] as u32 | (init.0[1] as u32) << 8 | (init.0[2] as u32) << 16),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT | CC_ANYCOLOR,
        ..Default::default()
    };
    // SAFETY: structure complète ; `custom` (16 COLORREF) vit pendant l'appel modal.
    let ok = unsafe { ChooseColorW(&mut cc) }.as_bool();
    CUSTOM_COLORS.with(|c| c.set(custom));
    if ok {
        let v = cc.rgbResult.0;
        let c = Color([
            (v & 0xFF) as u8,
            ((v >> 8) & 0xFF) as u8,
            ((v >> 16) & 0xFF) as u8,
            255,
        ]);
        with_editor(hwnd, |e| e.set_custom(c));
        // SAFETY: fenêtre de ce thread.
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let recreate = with_editor(hwnd, |e| e.paint()).unwrap_or(false);
            // SAFETY: fenêtre de ce thread.
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
                if recreate {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => {
            let (w, h) = ((lp.0 & 0xFFFF) as u32, ((lp.0 >> 16) & 0xFFFF) as u32);
            with_editor(hwnd, |e| {
                e.size = (w as f32, h as f32);
                if let Some(g) = e.gfx.as_ref() {
                    // SAFETY: cible liée à cette fenêtre.
                    if unsafe {
                        g.target.Resize(&D2D_SIZE_U {
                            width: w.max(1),
                            height: h.max(1),
                        })
                    }
                    .is_err()
                    {
                        e.gfx = None;
                    }
                }
            });
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let dpi = (wp.0 & 0xFFFF) as f32;
            with_editor(hwnd, |e| {
                e.scale = dpi.max(96.0) / 96.0;
                e.fonts = None;
            });
            // SAFETY: lp pointe vers le RECT suggéré par Windows pendant ce message.
            unsafe {
                let r = *(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            return LRESULT(0);
        }
        WM_GETMINMAXINFO => {
            // SAFETY: lp pointe vers un MINMAXINFO valide pendant ce message.
            unsafe {
                let s = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
                let mm = &mut *(lp.0 as *mut MINMAXINFO);
                mm.ptMinTrackSize = POINT {
                    x: (720.0 * s) as i32,
                    y: (520.0 * s) as i32,
                };
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let p = ui::xy(lp);
            let (o, track) = with_editor(hwnd, |e| {
                (e.mouse_move(p), !std::mem::replace(&mut e.tracking, true))
            })
            .unwrap_or_default();
            if track {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: structure complète.
                unsafe {
                    let _ = TrackMouseEvent(&mut t);
                }
            }
            after(hwnd, o);
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            let o = with_editor(hwnd, |e| {
                e.tracking = false;
                e.mouse = (-1.0, -1.0);
                if e.hover.take().is_some() {
                    Out::redraw()
                } else {
                    Out::default()
                }
            });
            after(hwnd, o.unwrap_or_default());
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let o = with_editor(hwnd, |e| e.mouse_down(ui::xy(lp))).unwrap_or_default();
            after(hwnd, o);
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let o = with_editor(hwnd, |e| e.mouse_up(ui::xy(lp))).unwrap_or_default();
            after(hwnd, o);
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            if HWND(lp.0 as *mut _) != hwnd {
                let o = with_editor(hwnd, |e| {
                    if e.drag.take().is_some() {
                        Out::redraw()
                    } else {
                        Out::default()
                    }
                });
                after(hwnd, o.unwrap_or_default());
            }
            return LRESULT(0);
        }
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
            if let Some(id) = with_editor(hwnd, |e| e.cursor()) {
                // SAFETY: curseurs système partagés.
                unsafe {
                    if let Ok(c) = LoadCursorW(None, id) {
                        SetCursor(Some(c));
                    }
                }
                return LRESULT(1);
            }
        }
        WM_KEYDOWN => {
            let o = with_editor(hwnd, |e| e.key(wp.0 as u16)).unwrap_or_default();
            after(hwnd, o);
            return LRESULT(0);
        }
        WM_CHAR => {
            let o = with_editor(hwnd, |e| e.char(wp.0 as u16)).unwrap_or_default();
            after(hwnd, o);
            return LRESULT(0);
        }
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 != WA_INACTIVE => {
            if with_editor(hwnd, |e| std::mem::take(&mut e.topmost)).unwrap_or(false) {
                // SAFETY: fenêtre de ce thread ; activée par l'utilisateur, elle
                // n'a plus besoin de rester au-dessus des autres.
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_NOTOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
        WM_PREVIEW_READY => {
            let mine = {
                let mut l = LOADED.lock().unwrap_or_else(|e| e.into_inner());
                l.iter()
                    .position(|(h, _)| *h == hwnd.0 as isize)
                    .map(|i| l.remove(i).1)
            };
            if let Some(r) = mine {
                with_editor(hwnd, |e| e.loaded(r));
                // SAFETY: fenêtre de ce thread.
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            let gone = EDITORS.with(|l| {
                let mut l = l.try_borrow_mut().ok()?;
                l.iter().position(|e| e.hwnd == hwnd).map(|i| l.remove(i))
            });
            drop(gone); // libère cible de rendu, bitmaps et image hors emprunt
                        // Résultats orphelins (fenêtre fermée avant la fin du chargement).
                        // SAFETY: IsWindow accepte n'importe quelle valeur de handle.
            LOADED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|(h, _)| {
                    *h != hwnd.0 as isize && unsafe { IsWindow(Some(HWND(*h as *mut _))) }.as_bool()
                });
            crate::app::log_memory("éditeur fermé");
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: traitement par défaut.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
