//! Fenêtre des paramètres : native (Win32 + Direct2D + DirectWrite), ouverte
//! depuis le menu de la zone de notification, par un double-clic sur l'icône
//! ou en relançant Orbelo.
//!
//! - Chaque changement s'applique et s'enregistre immédiatement (pas de bouton
//!   « Appliquer ») ; le thread de l'interface est prévenu par un message.
//! - Interface en mode immédiat : la mise en page et les zones cliquables sont
//!   recalculées à chaque dessin, uniquement sur événement (aucune boucle).
//! - Fermée, la fenêtre ne garde rien : cible de rendu, polices et géométries
//!   sont libérées avec elle.

use crate::i18n::{t, tf};
use crate::ui::{self, rgba, Canvas, Palette, R};
use crate::{prefs, sys};
use engines::registry::ALL;
use engines::Category;
use radial_core::icons;
use settings::{
    Accent, Animation, Destination, Gpu, Key, Language, MaxSide, MenuSize, Naming, Notify, PdfDpi,
    PngLevel, Settings, Theme, Transparency, Workers, QUALITIES,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    D2DERR_RECREATE_TARGET, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_SIZE_U};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1PathGeometry,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_CAP_STYLE_ROUND,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_STROKE_STYLE_PROPERTIES,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, ShellExecuteW,
    FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

/// Les paramètres ont changé : le thread de l'interface relit `prefs`.
pub const WM_SETTINGS_CHANGED: u32 = WM_APP + 21;

/// Taille de la zone cliente, en pixels indépendants de la résolution.
const WIDTH: f32 = 880.0;
const HEIGHT: f32 = 640.0;
const NAV_W: f32 = 216.0;

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
    static CLASS: Cell<bool> = const { Cell::new(false) };
}

// ---- Modèle de l'interface --------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    General,
    Menu,
    Actions,
    Files,
    Performance,
}

const SECTIONS: [Section; 5] = [
    Section::General,
    Section::Menu,
    Section::Actions,
    Section::Files,
    Section::Performance,
];

impl Section {
    fn name(self) -> &'static str {
        match self {
            Section::General => t("Général"),
            Section::Menu => t("Menu radial"),
            Section::Actions => t("Actions"),
            Section::Files => t("Fichiers"),
            Section::Performance => t("Performances"),
        }
    }
}

/// Paramètre à choix multiple ou interrupteur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Language,
    Theme,
    Accent,
    Autostart,
    Activation,
    Switch,
    Size,
    Transparency,
    Animation,
    Quality,
    Destination,
    Naming,
    Notify,
    History,
    Gpu,
    Workers,
    LowPower,
    LowImpact,
    SelectionMenu,
    ContextMenu,
    ClassicMenu,
    ModernMenu,
    Png,
    Avif,
    PdfDpi,
    MaxSide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Btn {
    PickFolder,
    ClearHistory,
    OpenData,
    ResetActions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Nav(usize),
    Choice(Field, usize),
    Toggle(Field),
    Star(&'static str),
    Show(&'static str),
    Button(Btn),
}

/// Ordre d'affichage des touches.
const KEYS: [Key; 3] = [Key::Shift, Key::Ctrl, Key::Alt];

/// Libellés des choix d'un paramètre, avec une pastille de couleur éventuelle.
fn options(f: Field) -> Vec<(String, Option<D2D1_COLOR_F>)> {
    let plain = |v: &[&str]| v.iter().map(|s| (s.to_string(), None)).collect();
    match f {
        Field::Language => plain(&[t("Système"), "Français", "English"]),
        Field::Theme => plain(&[t("Système"), t("Clair"), t("Sombre")]),
        Field::Accent => Accent::ALL
            .iter()
            .map(|&a| {
                let (r, g, b) = prefs::accent_of(a);
                let name = match a {
                    Accent::System => "Windows",
                    Accent::Jade => t("Jade"),
                    Accent::Blue => t("Bleu"),
                    Accent::Amber => t("Ambre"),
                    Accent::Coral => t("Corail"),
                    Accent::Graphite => t("Graphite"),
                };
                (name.to_string(), Some(rgba(r, g, b, 1.0)))
            })
            .collect(),
        Field::Activation | Field::Switch => KEYS
            .iter()
            .map(|&k| (prefs::key_name(k).to_string(), None))
            .collect(),
        Field::Size => plain(&[t("Compact"), t("Normal"), t("Grand")]),
        Field::Transparency => plain(&[t("Aucune"), t("Légère"), t("Moyenne"), t("Forte")]),
        Field::Animation => plain(&[t("Aucune"), t("Rapide"), t("Normale")]),
        Field::Quality => QUALITIES.iter().map(|q| (q.to_string(), None)).collect(),
        Field::Destination => plain(&[t("À côté de l'original"), t("Dossier choisi")]),
        // Exemples réels de chaque convention (non traduits : ce sont des noms).
        Field::Naming => plain(&[
            "Photo Compressed.jpg",
            "Photo compressé.jpg",
            "Photo (2).jpg",
        ]),
        Field::Notify => plain(&[t("Toutes"), t("Erreurs seulement"), t("Aucune")]),
        Field::Gpu => plain(&["Auto", t("Activée"), t("Désactivée")]),
        Field::Workers => plain(&["Auto", "1", "2", "4"]),
        Field::Png => plain(&[t("Rapide"), t("Équilibrée"), t("Maximale")]),
        Field::Avif => settings::AVIF_QUALITIES
            .iter()
            .map(|q| (q.to_string(), None))
            .collect(),
        Field::PdfDpi => plain(&["96 ppp", "150 ppp", "300 ppp"]),
        Field::MaxSide => plain(&[t("Originale"), "3840 px", "2560 px", "1920 px", "1280 px"]),
        Field::Autostart
        | Field::History
        | Field::LowPower
        | Field::LowImpact
        | Field::SelectionMenu
        | Field::ContextMenu
        | Field::ClassicMenu
        | Field::ModernMenu => Vec::new(),
    }
}

fn index_of<T: PartialEq>(all: &[T], v: T) -> usize {
    all.iter().position(|x| *x == v).unwrap_or(usize::MAX)
}

/// Choix actuel (`usize::MAX` si la valeur du fichier n'est pas proposée).
fn selected(s: &Settings, f: Field) -> usize {
    match f {
        Field::Language => index_of(Language::ALL, s.language),
        Field::Theme => index_of(Theme::ALL, s.theme),
        Field::Accent => index_of(Accent::ALL, s.accent),
        Field::Activation => index_of(&KEYS, s.activation),
        Field::Switch => index_of(&KEYS, s.switch_page),
        Field::Size => index_of(MenuSize::ALL, s.menu_size),
        Field::Transparency => index_of(Transparency::ALL, s.transparency),
        Field::Animation => index_of(Animation::ALL, s.animation),
        Field::Quality => index_of(QUALITIES, s.jpeg_quality),
        Field::Destination => index_of(Destination::ALL, s.destination),
        Field::Naming => index_of(Naming::ALL, s.naming),
        Field::Notify => index_of(Notify::ALL, s.notifications),
        Field::Gpu => index_of(Gpu::ALL, s.gpu),
        Field::Workers => index_of(Workers::ALL, s.workers),
        Field::Png => index_of(PngLevel::ALL, s.png),
        Field::Avif => index_of(settings::AVIF_QUALITIES, s.avif_quality),
        Field::PdfDpi => index_of(PdfDpi::ALL, s.pdf_dpi),
        Field::MaxSide => index_of(MaxSide::ALL, s.max_side),
        _ => usize::MAX,
    }
}

fn set_choice(s: &mut Settings, f: Field, i: usize) {
    fn pick<T: Copy>(all: &[T], i: usize, dst: &mut T) {
        if let Some(v) = all.get(i) {
            *dst = *v;
        }
    }
    match f {
        Field::Language => pick(Language::ALL, i, &mut s.language),
        Field::Theme => pick(Theme::ALL, i, &mut s.theme),
        Field::Accent => pick(Accent::ALL, i, &mut s.accent),
        Field::Activation => {
            if let Some(&k) = KEYS.get(i) {
                s.set_activation(k);
            }
        }
        Field::Switch => {
            if let Some(&k) = KEYS.get(i) {
                s.set_switch_page(k);
            }
        }
        Field::Size => pick(MenuSize::ALL, i, &mut s.menu_size),
        Field::Transparency => pick(Transparency::ALL, i, &mut s.transparency),
        Field::Animation => pick(Animation::ALL, i, &mut s.animation),
        Field::Quality => pick(QUALITIES, i, &mut s.jpeg_quality),
        Field::Destination => pick(Destination::ALL, i, &mut s.destination),
        Field::Naming => pick(Naming::ALL, i, &mut s.naming),
        Field::Notify => pick(Notify::ALL, i, &mut s.notifications),
        Field::Gpu => pick(Gpu::ALL, i, &mut s.gpu),
        Field::Workers => pick(Workers::ALL, i, &mut s.workers),
        Field::Png => pick(PngLevel::ALL, i, &mut s.png),
        Field::Avif => pick(settings::AVIF_QUALITIES, i, &mut s.avif_quality),
        Field::PdfDpi => pick(PdfDpi::ALL, i, &mut s.pdf_dpi),
        Field::MaxSide => pick(MaxSide::ALL, i, &mut s.max_side),
        _ => {}
    }
}

// ---- Fenêtre ---------------------------------------------------------------------

struct Gfx {
    target: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
}

struct Fonts {
    scale: f32,
    english: bool,
    brand: IDWriteTextFormat,
    title: IDWriteTextFormat,
    nav: IDWriteTextFormat,
    label: IDWriteTextFormat,
    chip: IDWriteTextFormat,
    small: IDWriteTextFormat,
    /// Texte sur plusieurs lignes (descriptions).
    wrap: IDWriteTextFormat,
}

struct Win {
    hwnd: HWND,
    sink: HWND,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    gfx: Option<Gfx>,
    fonts: Option<Fonts>,
    round: ID2D1StrokeStyle,
    icons: HashMap<&'static str, ID2D1PathGeometry>,
    pal: Palette,
    scale: f32,
    size: (f32, f32),
    section: usize,
    scroll: f32,
    /// Zones cliquables du dernier dessin : rectangle, cible, limitée à la zone de contenu.
    hits: Vec<(R, Hit, bool)>,
    clip: R,
    hover: Option<Hit>,
    press: Option<Hit>,
    tracking: bool,
    autostart: bool,
    history_len: usize,
}

fn with_win<T>(f: impl FnOnce(&mut Win) -> T) -> Option<T> {
    WIN.with(|w| w.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Ouvre la fenêtre (ou la ramène au premier plan si elle est déjà ouverte).
pub fn open(sink: HWND) {
    if let Some(h) = with_win(|w| w.hwnd) {
        // SAFETY: fenêtre de ce thread.
        unsafe {
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
        }
        return;
    }
    if let Err(e) = create(sink) {
        log!("PARAMÈTRES : ouverture impossible ({e})");
    }
}

/// Redessine la fenêtre si elle est ouverte (état changé hors de la fenêtre).
pub fn refresh() {
    if let Some(h) = with_win(|w| w.hwnd) {
        // SAFETY: fenêtre de ce thread.
        unsafe {
            let _ = InvalidateRect(Some(h), None, false);
        }
    }
}

/// Le thème de Windows a changé : la fenêtre suit s'il est en mode « Système ».
pub fn system_theme_changed() {
    let h = with_win(|w| {
        w.refresh();
        w.hwnd
    });
    if let Some(h) = h {
        // SAFETY: fenêtre de ce thread.
        unsafe {
            let _ = InvalidateRect(Some(h), None, false);
        }
    }
}

fn create(sink: HWND) -> Result<()> {
    // SAFETY: fabriques COM standard ; classe enregistrée une fois avec une
    // procédure 'static ; fenêtre créée et utilisée sur ce thread.
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let round = d2d.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            },
            None,
        )?;
        let mut icon_map = HashMap::new();
        for a in ALL {
            if let Some(g) = icons::path(a.id)
                .and_then(icons::parse)
                .and_then(|segs| ui::path_geometry(&d2d, &segs).ok())
            {
                icon_map.insert(a.id, g);
            }
        }
        let hinstance = GetModuleHandleW(None)?;
        if !CLASS.with(|c| c.replace(true)) {
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc_),
                hInstance: hinstance.into(),
                lpszClassName: w!("Orbelo.Settings"),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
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
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: (WIDTH * scale) as i32,
            bottom: (HEIGHT * scale) as i32,
        };
        let _ = AdjustWindowRectExForDpi(
            &mut rc,
            style,
            false,
            WINDOW_EX_STYLE(0),
            (scale * 96.0) as u32,
        );
        let (ww, wh) = (work.right - work.left, work.bottom - work.top);
        let (w, h) = ((rc.right - rc.left).min(ww), (rc.bottom - rc.top).min(wh));
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("Orbelo.Settings"),
            &HSTRING::from(t("Paramètres d'Orbelo")),
            style,
            work.left + (ww - w) / 2,
            work.top + (wh - h) / 2,
            w,
            h,
            None,
            None,
            Some(hinstance.into()),
            None,
        )?;
        let light = prefs::light();
        ui::title_bar_theme(hwnd, light);
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        let win = Win {
            hwnd,
            sink,
            d2d,
            dwrite,
            gfx: None,
            fonts: None,
            round,
            icons: icon_map,
            pal: Palette::new(light),
            scale,
            size: (client.right as f32, client.bottom as f32),
            section: 0,
            scroll: 0.0,
            hits: Vec::new(),
            clip: R::default(),
            hover: None,
            press: None,
            tracking: false,
            autostart: sys::autostart(),
            history_len: settings::history_read(&prefs::history_file()).len(),
        };
        WIN.with(|w| *w.borrow_mut() = Some(win));
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
    log!("PARAMÈTRES ouverts");
    Ok(())
}

impl Win {
    /// Relit ce qui dépend des paramètres ou du système.
    fn refresh(&mut self) {
        let light = prefs::light();
        self.pal = Palette::new(light);
        ui::title_bar_theme(self.hwnd, light);
        self.autostart = sys::autostart();
        self.history_len = settings::history_read(&prefs::history_file()).len();
        let english = crate::i18n::lang() == settings::i18n::Lang::English;
        if self.fonts.as_ref().is_some_and(|f| f.english != english) {
            self.fonts = None;
            // SAFETY: fenêtre de ce thread.
            unsafe {
                let _ = SetWindowTextW(self.hwnd, &HSTRING::from(t("Paramètres d'Orbelo")));
            }
        }
    }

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
                self.gfx = Some(Gfx { target, brush });
            }
        }
        if self.fonts.as_ref().map(|f| f.scale) != Some(self.scale) {
            let s = self.scale;
            let dw = &self.dwrite;
            let lead = DWRITE_TEXT_ALIGNMENT_LEADING;
            let wrap = ui::text_format(dw, 12.0 * s, DWRITE_FONT_WEIGHT_NORMAL, lead)?;
            // SAFETY: format créé ci-dessus, propriétés documentées.
            unsafe {
                wrap.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                wrap.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            }
            self.fonts = Some(Fonts {
                scale: s,
                english: crate::i18n::lang() == settings::i18n::Lang::English,
                brand: ui::text_format(dw, 20.0 * s, DWRITE_FONT_WEIGHT_SEMI_BOLD, lead)?,
                title: ui::text_format(dw, 24.0 * s, DWRITE_FONT_WEIGHT_SEMI_BOLD, lead)?,
                nav: ui::text_format(dw, 14.0 * s, DWRITE_FONT_WEIGHT_NORMAL, lead)?,
                label: ui::text_format(dw, 14.0 * s, DWRITE_FONT_WEIGHT_NORMAL, lead)?,
                chip: ui::text_format(
                    dw,
                    13.0 * s,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                )?,
                small: ui::text_format(dw, 12.0 * s, DWRITE_FONT_WEIGHT_NORMAL, lead)?,
                wrap,
            });
        }
        Ok(())
    }

    /// Dessine la fenêtre ; renvoie `true` si la cible doit être recréée.
    fn paint(&mut self) -> bool {
        if let Err(e) = self.ensure_gfx() {
            log!("PARAMÈTRES rendu impossible : {e}");
            return false;
        }
        let (Some(g), Some(f)) = (self.gfx.as_ref(), self.fonts.as_ref()) else {
            return false;
        };
        let s = self.scale;
        let clip = R::new(NAV_W * s, 0.0, self.size.0, self.size.1);
        let mut u = Ui {
            c: Canvas::new(&g.target, &g.brush),
            dw: &self.dwrite,
            f,
            pal: self.pal,
            s,
            dy: 0.0,
            clip,
            hits: Vec::new(),
            hover: self.hover,
            press: self.press,
            icons: &self.icons,
            round: &self.round,
        };
        let settings = prefs::get();
        // SAFETY: rendu entre BeginDraw et EndDraw sur la cible de cette fenêtre.
        let r = unsafe {
            g.target.BeginDraw();
            g.target.Clear(Some(&self.pal.bg));
            u.nav(self.section, self.size.1);
            g.target
                .PushAxisAlignedClip(&clip.d2d(), D2D1_ANTIALIAS_MODE_ALIASED);
            u.dy = self.scroll;
            let bottom = u.section(
                SECTIONS[self.section],
                &settings,
                self.autostart,
                self.history_len,
                self.size.0,
            );
            g.target.PopAxisAlignedClip();
            // Défilement borné à la hauteur du contenu.
            let max = (bottom - self.size.1).max(0.0);
            if self.scroll > max {
                self.scroll = max;
            }
            g.target.EndDraw(None, None)
        };
        self.hits = u.hits;
        self.clip = clip;
        match r {
            Err(e) if e.code() == D2DERR_RECREATE_TARGET => {
                self.gfx = None;
                true
            }
            _ => false,
        }
    }

    fn hit_at(&self, p: (f32, f32)) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _, clipped)| r.contains(p) && (!clipped || self.clip.contains(p)))
            .map(|(_, h, _)| *h)
    }
}

// ---- Dessin en mode immédiat ----------------------------------------------------

struct Ui<'a> {
    c: Canvas<'a>,
    dw: &'a IDWriteFactory,
    f: &'a Fonts,
    pal: Palette,
    s: f32,
    /// Défilement du contenu (les coordonnées de contenu sont décalées de `dy`).
    dy: f32,
    clip: R,
    hits: Vec<(R, Hit, bool)>,
    hover: Option<Hit>,
    press: Option<Hit>,
    icons: &'a HashMap<&'static str, ID2D1PathGeometry>,
    round: &'a ID2D1StrokeStyle,
}

/// Contrôle placé dans une carte.
enum Ctl {
    Chips {
        field: Field,
        opts: Vec<(String, Option<D2D1_COLOR_F>)>,
        sel: usize,
        disabled: Option<usize>,
    },
    Toggle(Field, bool),
    Button(&'static str, Btn),
}

/// Seconde ligne facultative d'une carte : texte et bouton.
struct Extra {
    text: String,
    button: Option<(&'static str, Btn)>,
}

impl Ui<'_> {
    /// Contenu → fenêtre.
    fn at(&self, r: R) -> R {
        R::new(r.l, r.t - self.dy, r.r, r.b - self.dy)
    }

    fn hit(&mut self, r: R, h: Hit) {
        let w = self.at(r);
        self.hits.push((w, h, true));
    }

    fn state(&self, h: Hit) -> (bool, bool) {
        (self.hover == Some(h), self.press == Some(h))
    }

    fn measure(&self, fmt: &IDWriteTextFormat, text: &str, max_w: f32) -> (f32, f32) {
        let w: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: tampon local, format valide ; la mise en page est libérée aussitôt.
        unsafe {
            let Ok(l) = self.dw.CreateTextLayout(&w, fmt, max_w.max(1.0), 10_000.0) else {
                return (text.chars().count() as f32 * 7.0 * self.s, 18.0 * self.s);
            };
            let mut m = DWRITE_TEXT_METRICS::default();
            if l.GetMetrics(&mut m).is_err() {
                return (text.chars().count() as f32 * 7.0 * self.s, 18.0 * self.s);
            }
            (m.widthIncludingTrailingWhitespace, m.height)
        }
    }

    /// Paragraphe sur plusieurs lignes à (x, y) en coordonnées de contenu ;
    /// renvoie sa hauteur.
    fn para(&self, text: &str, x: f32, y: f32, w: f32, c: D2D1_COLOR_F) -> f32 {
        let (_, h) = self.measure(&self.f.wrap, text, w);
        self.c
            .text(&self.f.wrap, text, self.at(R::xywh(x, y, w, h + 2.0)), c);
        h
    }

    fn text(&self, fmt: &IDWriteTextFormat, s: &str, r: R, c: D2D1_COLOR_F) {
        self.c.text(fmt, s, self.at(r), c);
    }

    // ---- Navigation ----

    fn nav(&mut self, current: usize, height: f32) {
        let s = self.s;
        let p = self.pal;
        self.c.text(
            &self.f.brand,
            "Orbelo",
            R::xywh(24.0 * s, 22.0 * s, 160.0 * s, 28.0 * s),
            p.text,
        );
        self.c.text(
            &self.f.small,
            t("Paramètres"),
            R::xywh(24.0 * s, 50.0 * s, 160.0 * s, 18.0 * s),
            p.subtle,
        );
        let mut y = 92.0 * s;
        for (i, sec) in SECTIONS.iter().enumerate() {
            let r = R::xywh(10.0 * s, y, (NAV_W - 20.0) * s, 38.0 * s);
            let h = Hit::Nav(i);
            let (hover, _) = self.state(h);
            if i == current {
                self.c.round_fill(r, 5.0 * s, p.surface);
                self.c.round_fill(
                    R::xywh(r.l, r.t + 11.0 * s, 3.0 * s, 16.0 * s),
                    1.5 * s,
                    p.accent,
                );
            } else if hover {
                self.c.round_fill(r, 5.0 * s, p.hover);
            }
            self.c.text(
                &self.f.nav,
                sec.name(),
                R::new(r.l + 16.0 * s, r.t, r.r - 8.0 * s, r.b),
                p.text,
            );
            self.hits.push((r, h, false));
            y += 42.0 * s;
        }
        // Trois lignes courtes : rien n'est coupé, quelle que soit la langue.
        let foot = [
            tf("Version {}", &[&env!("CARGO_PKG_VERSION")]),
            t("100 % hors ligne").to_string(),
            t("Aucune donnée envoyée").to_string(),
        ];
        for (i, line) in foot.iter().enumerate() {
            self.c.text(
                &self.f.small,
                line,
                R::xywh(
                    24.0 * s,
                    height - (72.0 - 20.0 * i as f32) * s,
                    (NAV_W - 30.0) * s,
                    18.0 * s,
                ),
                p.subtle,
            );
        }
    }

    // ---- Contrôles ----

    fn chips_width(&self, opts: &[(String, Option<D2D1_COLOR_F>)]) -> f32 {
        let s = self.s;
        opts.iter()
            .map(|(l, dot)| {
                self.measure(&self.f.chip, l, 1000.0).0
                    + 26.0 * s
                    + if dot.is_some() { 16.0 * s } else { 0.0 }
            })
            .sum::<f32>()
            + 4.0 * s * opts.len().saturating_sub(1) as f32
    }

    fn chips(
        &mut self,
        x: f32,
        y: f32,
        field: Field,
        opts: &[(String, Option<D2D1_COLOR_F>)],
        sel: usize,
        disabled: Option<usize>,
    ) {
        let s = self.s;
        let p = self.pal;
        let mut cx = x;
        for (i, (label, dot)) in opts.iter().enumerate() {
            let tw = self.measure(&self.f.chip, label, 1000.0).0;
            let w = tw + 26.0 * s + if dot.is_some() { 16.0 * s } else { 0.0 };
            let r = R::xywh(cx, y, w, 32.0 * s);
            let h = Hit::Choice(field, i);
            let off = disabled == Some(i);
            let (hover, press) = self.state(h);
            let on = i == sel;
            let bg = if on {
                p.accent
            } else if press && !off {
                p.line
            } else if hover && !off {
                p.hover
            } else {
                p.surface
            };
            self.c.round_fill(self.at(r), 5.0 * s, bg);
            let fg = if on {
                p.accent_text
            } else if off {
                D2D1_COLOR_F {
                    a: p.subtle.a * 0.5,
                    ..p.subtle
                }
            } else {
                p.text
            };
            let mut text_r = R::new(r.l, r.t, r.r, r.b);
            if let Some(c) = dot {
                let cy = r.t + 16.0 * s;
                let ring = if on { p.accent_text } else { p.line };
                let at = self.at(R::xywh(r.l + 13.0 * s, cy - 6.0 * s, 12.0 * s, 12.0 * s));
                let center = ((at.l + at.r) / 2.0, (at.t + at.b) / 2.0);
                self.c.circle(center, 6.0 * s, *c);
                self.c.circle_stroke(center, 6.0 * s, 1.0 * s, ring);
                text_r.l += 16.0 * s;
            }
            self.text(&self.f.chip, label, text_r, fg);
            if !off {
                self.hit(r, h);
            }
            cx += w + 4.0 * s;
        }
    }

    fn toggle_width(&self) -> f32 {
        let s = self.s;
        let w = self
            .measure(&self.f.label, t("Activé"), 1000.0)
            .0
            .max(self.measure(&self.f.label, t("Désactivé"), 1000.0).0);
        w + 12.0 * s + 40.0 * s
    }

    fn toggle(&mut self, x: f32, y: f32, field: Field, on: bool) {
        let s = self.s;
        let p = self.pal;
        let w = self.toggle_width();
        let h = Hit::Toggle(field);
        let (hover, _) = self.state(h);
        let sw = R::xywh(x + w - 40.0 * s, y + 6.0 * s, 40.0 * s, 20.0 * s);
        let label = if on { t("Activé") } else { t("Désactivé") };
        self.text(
            &self.f.label,
            label,
            R::new(x, y, sw.l - 12.0 * s, y + 32.0 * s),
            p.text,
        );
        let a = self.at(sw);
        let knob_y = (a.t + a.b) / 2.0;
        if on {
            self.c.round_fill(a, 10.0 * s, p.accent);
            self.c
                .circle((a.r - 10.0 * s, knob_y), 6.0 * s, p.accent_text);
        } else {
            if hover {
                self.c.round_fill(a, 10.0 * s, p.hover);
            }
            self.c.round_stroke(a, 10.0 * s, 1.2 * s, p.subtle);
            self.c.circle((a.l + 10.0 * s, knob_y), 5.0 * s, p.subtle);
        }
        self.hit(R::xywh(x, y, w, 32.0 * s), h);
    }

    fn button_width(&self, text: &str) -> f32 {
        self.measure(&self.f.chip, text, 1000.0).0 + 32.0 * self.s
    }

    fn button(&mut self, x: f32, y: f32, text: &str, b: Btn) {
        let s = self.s;
        let p = self.pal;
        let r = R::xywh(x, y, self.button_width(text), 32.0 * s);
        let h = Hit::Button(b);
        let (hover, press) = self.state(h);
        let bg = if press {
            p.line
        } else if hover {
            p.hover
        } else {
            p.surface
        };
        let a = self.at(r);
        self.c.round_fill(a, 5.0 * s, bg);
        self.c.round_stroke(a, 5.0 * s, 1.0, p.line);
        self.text(&self.f.chip, text, r, p.text);
        self.hit(r, h);
    }

    fn ctl_size(&self, ctl: &Ctl) -> f32 {
        match ctl {
            Ctl::Chips { opts, .. } => self.chips_width(opts),
            Ctl::Toggle(..) => self.toggle_width(),
            Ctl::Button(text, _) => self.button_width(text),
        }
    }

    /// Carte « libellé + description + contrôle ». Le contrôle est à droite
    /// s'il tient, sinon sous la description. Renvoie le bas de la carte.
    fn card(
        &mut self,
        y: f32,
        (x0, x1): (f32, f32),
        label: &str,
        desc: &str,
        ctl: Ctl,
        extra: Option<Extra>,
    ) -> f32 {
        let s = self.s;
        let p = self.pal;
        let pad = 16.0 * s;
        let iw = x1 - x0 - 2.0 * pad;
        let cw = self.ctl_size(&ctl);
        let right = cw <= iw * 0.58;
        let tw = if right { iw - cw - 20.0 * s } else { iw };
        let desc_h = if desc.is_empty() {
            0.0
        } else {
            self.measure(&self.f.wrap, desc, tw).1 + 2.0 * s
        };
        let text_h = 20.0 * s + desc_h;
        let ctl_h = 32.0 * s;
        let main_h = if right {
            text_h.max(ctl_h)
        } else {
            text_h + 10.0 * s + ctl_h
        };
        let extra_h = if extra.is_some() { 42.0 * s } else { 0.0 };
        let card_h = main_h + extra_h + 2.0 * 14.0 * s;
        let card = R::new(x0, y, x1, y + card_h);
        let a = self.at(card);
        if a.b >= self.clip.t && a.t <= self.clip.b {
            self.c.round_fill(a, 6.0 * s, p.panel);
            self.c.round_stroke(a, 6.0 * s, 1.0, p.line);
        }
        let top = y + 14.0 * s;
        let text_top = if right {
            top + (main_h - text_h) / 2.0
        } else {
            top
        };
        self.text(
            &self.f.label,
            label,
            R::xywh(x0 + pad, text_top, tw, 20.0 * s),
            p.text,
        );
        if !desc.is_empty() {
            self.para(desc, x0 + pad, text_top + 21.0 * s, tw, p.subtle);
        }
        let (cx, cy) = if right {
            (x1 - pad - cw, top + (main_h - ctl_h) / 2.0)
        } else {
            (x0 + pad, top + text_h + 10.0 * s)
        };
        match ctl {
            Ctl::Chips {
                field,
                opts,
                sel,
                disabled,
            } => self.chips(cx, cy, field, &opts, sel, disabled),
            Ctl::Toggle(field, on) => self.toggle(cx, cy, field, on),
            Ctl::Button(text, b) => self.button(cx, cy, text, b),
        }
        if let Some(e) = extra {
            let ey = top + main_h + 10.0 * s;
            let bw = e
                .button
                .map(|(text, _)| self.button_width(text) + 12.0 * s)
                .unwrap_or(0.0);
            self.c.line(
                (a.l + 1.0, self.at(R::xywh(0.0, ey - 5.0 * s, 0.0, 0.0)).t),
                (a.r - 1.0, self.at(R::xywh(0.0, ey - 5.0 * s, 0.0, 0.0)).t),
                1.0,
                p.line,
            );
            self.text(
                &self.f.small,
                &e.text,
                R::xywh(x0 + pad, ey, iw - bw, 32.0 * s),
                p.subtle,
            );
            if let Some((text, b)) = e.button {
                let x = x1 - pad - self.button_width(text);
                self.button(x, ey, text, b);
            }
        }
        y + card_h
    }

    fn choice_card(
        &mut self,
        y: f32,
        x0: f32,
        x1: f32,
        st: &Settings,
        (label, desc, field): (&str, &str, Field),
    ) -> f32 {
        let disabled = (field == Field::Switch).then(|| index_of(&KEYS, st.activation));
        let ctl = Ctl::Chips {
            field,
            opts: options(field),
            sel: selected(st, field),
            disabled,
        };
        self.card(y, (x0, x1), label, desc, ctl, None) + 6.0 * self.s
    }

    // ---- Sections ----

    /// Dessine une section ; renvoie le bas du contenu (coordonnées de contenu).
    fn section(
        &mut self,
        sec: Section,
        st: &Settings,
        autostart: bool,
        history_len: usize,
        width: f32,
    ) -> f32 {
        let s = self.s;
        let p = self.pal;
        let x0 = (NAV_W + 12.0) * s;
        let x1 = width - 28.0 * s;
        self.text(
            &self.f.title,
            sec.name(),
            R::xywh(x0, 20.0 * s, x1 - x0, 36.0 * s),
            p.text,
        );
        let mut y = 72.0 * s;
        match sec {
            Section::General => {
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Langue"),
                        t("« Système » suit la langue d'affichage de Windows."),
                        Field::Language,
                    ),
                );
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Thème"),
                        t("Menu radial, éditeurs et fenêtres d'Orbelo."),
                        Field::Theme,
                    ),
                );
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Couleur d'accent"),
                        t("Segment survolé, boutons et sélections."),
                        Field::Accent,
                    ),
                );
                y = self.card(
                    y,
                    (x0, x1),
                    t("Démarrer avec Windows"),
                    t("Orbelo se lance à l'ouverture de session, sans fenêtre."),
                    Ctl::Toggle(Field::Autostart, autostart),
                    None,
                ) + 6.0 * s;
            }
            Section::Menu => {
                let key = prefs::key_name(st.activation);
                let activation_desc = tf(
                    "Pendant le glisser d'un fichier, appuyer sur {} ouvre le menu sous le curseur.",
                    &[&key],
                );
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Touche d'activation"),
                        &activation_desc,
                        Field::Activation,
                    ),
                );
                let selection_desc = tf(
                    "Sélectionnez des fichiers dans l'Explorateur ou sur le Bureau, puis appuyez sur {} seul : le menu s'ouvre et l'action se choisit d'un clic.",
                    &[&key],
                );
                y = self.card(
                    y,
                    (x0, x1),
                    t("Menu sur la sélection"),
                    &selection_desc,
                    Ctl::Toggle(Field::SelectionMenu, st.selection_menu),
                    None,
                ) + 6.0 * s;
                y = self.card(
                    y,
                    (x0, x1),
                    t("Clic droit de l'Explorateur"),
                    t("Ajoute un sous-menu « Orbelo » avec toutes les actions. Sous Windows 11, sans l'option ci-dessous, il se trouve dans « Afficher d'autres options » (ou Maj + clic droit)."),
                    Ctl::Toggle(Field::ContextMenu, st.context_menu),
                    None,
                ) + 6.0 * s;
                if sys::is_windows_11() {
                    let modern = crate::shell_menu::modern();
                    let modern_desc = if modern == crate::shell_menu::Modern::Busy {
                        t("En cours… Windows demande l'accord administrateur.")
                    } else {
                        t("Ajoute Orbelo directement au menu du clic droit de Windows 11, sans passer par « Afficher d'autres options ». Windows demande une fois l'accord administrateur.")
                    };
                    y = self.card(
                        y,
                        (x0, x1),
                        t("Orbelo dans le menu court de Windows 11"),
                        modern_desc,
                        Ctl::Toggle(
                            Field::ModernMenu,
                            matches!(
                                modern,
                                crate::shell_menu::Modern::On | crate::shell_menu::Modern::Busy
                            ),
                        ),
                        None,
                    ) + 6.0 * s;
                    y = self.card(
                        y,
                        (x0, x1),
                        t("Menu complet de Windows 11"),
                        t("Affiche directement le menu complet du clic droit, avec Orbelo, sans passer par « Afficher plus d'options ». L'Explorateur redémarre aussitôt (les fenêtres de dossiers se ferment)."),
                        Ctl::Toggle(Field::ClassicMenu, st.classic_menu),
                        None,
                    ) + 6.0 * s;
                }
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Changer de page"),
                        t("Bascule entre Convertir et Modifier, menu ouvert."),
                        Field::Switch,
                    ),
                );
                y = self.choice_card(y, x0, x1, st, (t("Taille du menu"), "", Field::Size));
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Transparence du fond"),
                        t("Le texte et les icônes restent opaques."),
                        Field::Transparency,
                    ),
                );
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Animation d'ouverture"),
                        t("Fondu d'apparition du menu. Désactivée en mode faible consommation."),
                        Field::Animation,
                    ),
                );
            }
            Section::Actions => {
                y = self.actions(y, x0, x1, st);
            }
            Section::Files => {
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Qualité JPEG"),
                        t("Conversions et éditions en JPEG. « Compresser » garde sa propre qualité (80)."),
                        Field::Quality,
                    ),
                );
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Compression PNG"),
                        t("Maximale : fichiers plus petits, conversion plus lente. « Compresser » utilise toujours la maximale."),
                        Field::Png,
                    ),
                );
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Qualité AVIF"),
                        t("Plus la valeur est basse, plus le fichier est léger."),
                        Field::Avif,
                    ),
                );
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Résolution des pages PDF"),
                        t("PDF converti en JPG ou PNG : 150 ppp pour l'écran, 300 ppp pour l'impression."),
                        Field::PdfDpi,
                    ),
                );
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Taille maximale des images converties"),
                        t("Réduit les images plus grandes (le plus grand côté) ; une image plus petite n'est jamais agrandie."),
                        Field::MaxSide,
                    ),
                );
                let folder = st
                    .folder
                    .as_ref()
                    .map(|f| f.display().to_string())
                    .unwrap_or_else(|| t("Aucun dossier choisi").to_string());
                y = self.card(
                    y,
                    (x0, x1),
                    t("Dossier de destination"),
                    t("Un dossier choisi qui n'existe plus est ignoré."),
                    Ctl::Chips {
                        field: Field::Destination,
                        opts: options(Field::Destination),
                        sel: selected(st, Field::Destination),
                        disabled: None,
                    },
                    Some(Extra {
                        text: folder,
                        button: Some((t("Choisir…"), Btn::PickFolder)),
                    }),
                ) + 6.0 * s;
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Nom des fichiers créés"),
                        t("Un fichier existant n'est jamais remplacé : « (2) » est ajouté si le nom est pris."),
                        Field::Naming,
                    ),
                );
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Notifications"),
                        t("Fin de conversion ou d'édition."),
                        Field::Notify,
                    ),
                );
                let count = if history_len == 0 {
                    t("Historique vide.").to_string()
                } else {
                    tf("{} fichier(s) dans l'historique.", &[&history_len])
                };
                y = self.card(
                    y,
                    (x0, x1),
                    t("Historique"),
                    t("Garde les 100 derniers fichiers créés (menu « Fichiers récents »). Le désactiver l'efface."),
                    Ctl::Toggle(Field::History, st.history),
                    (history_len > 0).then_some(Extra {
                        text: count,
                        button: Some((t("Effacer"), Btn::ClearHistory)),
                    }),
                ) + 6.0 * s;
            }
            Section::Performance => {
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Accélération matérielle"),
                        t("Auto : menu en rendu logiciel, éditeurs sur le GPU. Désactivée : tout en logiciel."),
                        Field::Gpu,
                    ),
                );
                y = self.choice_card(
                    y,
                    x0,
                    x1,
                    st,
                    (
                        t("Traitements simultanés"),
                        t("Auto : la moitié des cœurs du processeur, de 1 à 3."),
                        Field::Workers,
                    ),
                );
                y = self.card(
                    y,
                    (x0, x1),
                    t("Mode faible consommation"),
                    t("Traitements en mode économie d'énergie (EcoQoS), menu sans animation."),
                    Ctl::Toggle(Field::LowPower, st.low_power),
                    None,
                ) + 6.0 * s;
                y = self.card(
                    y,
                    (x0, x1),
                    t("Mode faible impact"),
                    t("Un traitement à la fois, en priorité d'arrière-plan (processeur et disque)."),
                    Ctl::Toggle(Field::LowImpact, st.low_impact),
                    None,
                ) + 6.0 * s;
                let dir = prefs::dir().display().to_string();
                y = self.card(
                    y,
                    (x0, x1),
                    t("Données locales"),
                    &tf(
                        "Paramètres, historique et journal, dans {}. Rien n'est envoyé sur Internet.",
                        &[&dir],
                    ),
                    Ctl::Button(t("Ouvrir le dossier"), Btn::OpenData),
                    None,
                ) + 6.0 * s;
            }
        }
        y + 20.0 * s
    }

    /// Liste des actions : favorites (étoile) et visibles (interrupteur).
    fn actions(&mut self, y: f32, x0: f32, x1: f32, st: &Settings) -> f32 {
        let s = self.s;
        let p = self.pal;
        let reset = t("Rétablir");
        let bw = self.button_width(reset);
        let intro = t("Étoile : action placée en tête de sa page. Interrupteur : action proposée ou masquée. Une page affiche au plus 8 actions.");
        let h = self.para(intro, x0, y, x1 - x0 - bw - 20.0 * s, p.subtle);
        self.button(x1 - bw, y, reset, Btn::ResetActions);
        let mut bottom = y + h.max(32.0 * s) + 14.0 * s;
        let col_w = (x1 - x0 - 12.0 * s) / 2.0;
        let top = bottom;
        for (k, cat) in [Category::Convert, Category::Edit].into_iter().enumerate() {
            let cx0 = x0 + k as f32 * (col_w + 12.0 * s);
            let cx1 = cx0 + col_w;
            let mut cy = top;
            let name = if cat == Category::Convert {
                t("Convertir")
            } else {
                t("Modifier")
            };
            self.text(
                &self.f.label,
                name,
                R::xywh(cx0 + 4.0 * s, cy, col_w, 24.0 * s),
                p.subtle,
            );
            cy += 30.0 * s;
            let items: Vec<_> = ALL.iter().filter(|a| a.category == cat).collect();
            let card = R::new(cx0, cy, cx1, cy + items.len() as f32 * 44.0 * s);
            let a = self.at(card);
            self.c.round_fill(a, 6.0 * s, p.panel);
            self.c.round_stroke(a, 6.0 * s, 1.0, p.line);
            for (i, act) in items.into_iter().enumerate() {
                let ry = cy + i as f32 * 44.0 * s;
                if i > 0 {
                    let ly = self.at(R::xywh(0.0, ry, 0.0, 0.0)).t;
                    self.c
                        .line((a.l + 12.0 * s, ly), (a.r - 12.0 * s, ly), 1.0, p.line);
                }
                let shown = !st.is_hidden(act.id);
                let fav = st.is_favorite(act.id);
                let fg = if shown {
                    p.text
                } else {
                    D2D1_COLOR_F {
                        a: p.subtle.a * 0.7,
                        ..p.subtle
                    }
                };
                // Icône (grille 24 → 20 px).
                if let Some(g) = self.icons.get(act.id) {
                    let px = 20.0 * s;
                    let k = px / icons::GRID;
                    let o = self.at(R::xywh(cx0 + 14.0 * s, ry + 12.0 * s, px, px));
                    // SAFETY: rendu entre BeginDraw et EndDraw ; transformation rétablie.
                    unsafe {
                        self.c.target.SetTransform(&Matrix3x2 {
                            M11: k,
                            M12: 0.0,
                            M21: 0.0,
                            M22: k,
                            M31: o.l,
                            M32: o.t,
                        });
                        self.c
                            .target
                            .DrawGeometry(g, self.c.brush(fg), icons::STROKE, self.round);
                        self.c.target.SetTransform(&Matrix3x2::identity());
                    }
                }
                self.text(
                    &self.f.label,
                    t(act.label),
                    R::new(cx0 + 44.0 * s, ry, cx1 - 100.0 * s, ry + 44.0 * s),
                    fg,
                );
                // Étoile (favorite).
                let star = R::xywh(cx1 - 96.0 * s, ry + 8.0 * s, 28.0 * s, 28.0 * s);
                let hs = Hit::Star(act.id);
                let (hover, _) = self.state(hs);
                if hover {
                    self.c.round_fill(self.at(star), 5.0 * s, p.hover);
                }
                let sa = self.at(star);
                let center = ((sa.l + sa.r) / 2.0, (sa.t + sa.b) / 2.0 + 0.5 * s);
                let color = if fav {
                    p.accent
                } else {
                    D2D1_COLOR_F {
                        a: p.subtle.a * 0.45,
                        ..p.subtle
                    }
                };
                self.star(center, 8.5 * s, color);
                self.hit(star, hs);
                // Interrupteur (visible).
                let sw = R::xywh(cx1 - 56.0 * s, ry + 12.0 * s, 40.0 * s, 20.0 * s);
                let hv = Hit::Show(act.id);
                let (hover, _) = self.state(hv);
                let swa = self.at(sw);
                let ky = (swa.t + swa.b) / 2.0;
                if shown {
                    self.c.round_fill(swa, 10.0 * s, p.accent);
                    self.c
                        .circle((swa.r - 10.0 * s, ky), 6.0 * s, p.accent_text);
                } else {
                    if hover {
                        self.c.round_fill(swa, 10.0 * s, p.hover);
                    }
                    self.c.round_stroke(swa, 10.0 * s, 1.2 * s, p.subtle);
                    self.c.circle((swa.l + 10.0 * s, ky), 5.0 * s, p.subtle);
                }
                self.hit(sw.inflate(4.0 * s), hv);
            }
            bottom = bottom.max(card.b);
        }
        bottom
    }

    /// Étoile à cinq branches pleine.
    fn star(&self, c: (f32, f32), r: f32, color: D2D1_COLOR_F) {
        let pts: Vec<(f32, f32)> = (0..10)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let rr = if i % 2 == 0 { r } else { r * 0.45 };
                (c.0 + rr * a.cos(), c.1 + rr * a.sin())
            })
            .collect();
        // SAFETY: la fabrique de la cible courante sert à créer la géométrie.
        if let Ok(f) = unsafe { self.c.target.GetFactory() } {
            self.c.polygon(&f, &pts, color);
        }
    }
}

// ---- Actions --------------------------------------------------------------------

/// Applique une modification, l'enregistre et prévient le thread de l'interface.
fn change(sink: HWND, f: impl FnOnce(&mut Settings)) {
    let before = (*prefs::get()).clone();
    let after = prefs::update(f);
    if *after != before {
        log!("PARAMÈTRES modifiés");
        // La langue s'applique tout de suite à cette fenêtre (le reste de
        // l'application suit à la réception du message).
        crate::i18n::apply(after.language);
        // SAFETY: fenêtre cachée de ce même processus.
        unsafe {
            let _ = PostMessageW(Some(sink), WM_SETTINGS_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

/// Exécute un clic. Appelé hors de tout emprunt de l'état de la fenêtre :
/// le sélecteur de dossier est modal et fait tourner la boucle de messages.
fn activate(hwnd: HWND, sink: HWND, h: Hit) {
    match h {
        Hit::Nav(i) => {
            with_win(|w| {
                w.section = i;
                w.scroll = 0.0;
            });
        }
        Hit::Choice(Field::Destination, 1) if prefs::get().folder.is_none() => {
            if let Some(dir) = pick_folder(hwnd, None) {
                change(sink, |s| {
                    s.folder = Some(dir);
                    s.destination = Destination::Folder;
                });
            }
        }
        Hit::Choice(f, i) => change(sink, |s| set_choice(s, f, i)),
        Hit::Toggle(Field::Autostart) => {
            let on = !sys::autostart();
            match sys::set_autostart(on) {
                Ok(()) => log!(
                    "démarrage avec Windows : {}",
                    if on { "oui" } else { "non" }
                ),
                Err(e) => log!("démarrage avec Windows : modification impossible ({e})"),
            }
        }
        Hit::Toggle(Field::ModernMenu) => {
            crate::shell_menu::toggle_modern(sink);
            refresh();
        }
        Hit::Toggle(Field::ClassicMenu) => {
            let on = !prefs::get().classic_menu;
            change(sink, |s| s.classic_menu = on);
            match install::set_classic_menu(on) {
                Ok(true) => {
                    log!(
                        "menu complet de Windows 11 : {}",
                        if on { "oui" } else { "non" }
                    );
                    // Redémarrage hors du thread de l'interface (attente incluse).
                    std::thread::spawn(|| {
                        if let Err(e) = install::restart_explorer() {
                            log!("redémarrage de l'Explorateur impossible ({e})");
                        }
                    });
                }
                Ok(false) => {}
                Err(e) => log!("menu complet de Windows 11 : modification impossible ({e})"),
            }
        }
        Hit::Toggle(f) => change(sink, |s| match f {
            Field::History => s.history = !s.history,
            Field::LowPower => s.low_power = !s.low_power,
            Field::LowImpact => s.low_impact = !s.low_impact,
            Field::SelectionMenu => s.selection_menu = !s.selection_menu,
            Field::ContextMenu => s.context_menu = !s.context_menu,
            _ => {}
        }),
        Hit::Star(id) => change(sink, |s| s.toggle_favorite(id)),
        Hit::Show(id) => change(sink, |s| s.toggle_hidden(id)),
        Hit::Button(Btn::PickFolder) => {
            let current = prefs::get().folder.clone();
            if let Some(dir) = pick_folder(hwnd, current) {
                change(sink, |s| {
                    s.folder = Some(dir);
                    s.destination = Destination::Folder;
                });
            }
        }
        Hit::Button(Btn::ClearHistory) => {
            if let Err(e) = settings::history_clear(&prefs::history_file()) {
                log!("historique : effacement impossible ({e})");
            }
        }
        Hit::Button(Btn::OpenData) => {
            let dir = HSTRING::from(prefs::dir().as_os_str());
            // SAFETY: chaînes valides pendant l'appel.
            unsafe {
                ShellExecuteW(
                    Some(hwnd),
                    w!("open"),
                    &dir,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
            }
        }
        Hit::Button(Btn::ResetActions) => change(sink, |s| {
            s.hidden.clear();
            s.favorites.clear();
        }),
    }
    with_win(|w| w.refresh());
    // SAFETY: fenêtre de ce thread.
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Sélecteur de dossier natif de Windows (IFileOpenDialog, hors ligne).
fn pick_folder(owner: HWND, start: Option<PathBuf>) -> Option<PathBuf> {
    // SAFETY: objet COM in-process du Shell sur ce thread STA ; la chaîne
    // renvoyée par GetDisplayName est libérée par CoTaskMemFree.
    unsafe {
        let dlg: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
            .ok()?;
        let _ = dlg.SetTitle(&HSTRING::from(t("Dossier des fichiers créés")));
        if let Some(dir) = start.filter(|d| d.is_dir()) {
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                &HSTRING::from(dir.as_os_str()),
                None,
            ) {
                let _ = dlg.SetFolder(&item);
            }
        }
        dlg.Show(Some(owner)).ok()?;
        let item = dlg.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

// ---- Procédure de fenêtre ---------------------------------------------------------

extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let redraw = |hwnd: HWND| {
        // SAFETY: fenêtre de ce thread.
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    };
    match msg {
        WM_PAINT => {
            let recreate = with_win(|w| w.paint()).unwrap_or(false);
            // SAFETY: fenêtre de ce thread.
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
            if recreate {
                redraw(hwnd);
            }
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => {
            let (w, h) = ((lp.0 & 0xFFFF) as u32, ((lp.0 >> 16) & 0xFFFF) as u32);
            with_win(|win| {
                win.size = (w as f32, h as f32);
                if let Some(g) = win.gfx.as_ref() {
                    // SAFETY: cible liée à cette fenêtre.
                    let ok = unsafe {
                        g.target.Resize(&D2D_SIZE_U {
                            width: w.max(1),
                            height: h.max(1),
                        })
                    };
                    if ok.is_err() {
                        win.gfx = None;
                    }
                }
            });
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let dpi = (wp.0 & 0xFFFF) as f32;
            with_win(|w| {
                w.scale = dpi.max(96.0) / 96.0;
                w.fonts = None;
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
            }
            redraw(hwnd);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let p = ui::xy(lp);
            let (changed, track) = with_win(|w| {
                let h = w.hit_at(p);
                let changed = h != w.hover;
                w.hover = h;
                (changed, !std::mem::replace(&mut w.tracking, true))
            })
            .unwrap_or_default();
            if track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: structure complète.
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            if changed {
                redraw(hwnd);
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            with_win(|w| {
                w.tracking = false;
                w.hover = None;
            });
            redraw(hwnd);
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let p = ui::xy(lp);
            if with_win(|w| {
                w.press = w.hit_at(p);
                w.press.is_some()
            })
            .unwrap_or(false)
            {
                // SAFETY: fenêtre de ce thread.
                unsafe {
                    SetCapture(hwnd);
                }
                redraw(hwnd);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let p = ui::xy(lp);
            let done = with_win(|w| {
                let pressed = w.press.take();
                let here = w.hit_at(p);
                (pressed.filter(|h| Some(*h) == here), w.sink)
            });
            // SAFETY: capture prise par ce thread (sans effet sinon).
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some((Some(h), sink)) = done {
                activate(hwnd, sink, h);
            }
            redraw(hwnd);
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
            with_win(|w| {
                w.scroll = (w.scroll - delta / 120.0 * 56.0 * w.scale).max(0.0);
                w.hover = None;
            });
            redraw(hwnd);
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_ESCAPE.0 => {
            // SAFETY: fenêtre de ce thread.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            // Libère cible de rendu, polices et géométries hors de l'emprunt.
            let gone = WIN.with(|w| w.try_borrow_mut().ok().and_then(|mut g| g.take()));
            drop(gone);
            log!("PARAMÈTRES fermés");
            crate::app::log_memory("paramètres fermés");
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: traitement par défaut.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
