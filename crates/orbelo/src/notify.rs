//! Notifications compactes d'Orbelo : une petite fenêtre native en bas à
//! droite de l'écran (Direct2D), sans prise de focus.
//!
//! - Pendant une tâche : opération, fichier ou nombre de fichiers, progression
//!   réelle (fichiers ou pages), tâches en attente, bouton Annuler. Elle
//!   n'apparaît qu'après 300 ms : une conversion rapide n'affiche que le résultat.
//! - À la fin : succès ou échec, boutons Ouvrir et Afficher dans le dossier ;
//!   disparition automatique (6 s, 12 s pour un échec), suspendue au survol.
//! - Paramètres : « Erreurs seulement » n'affiche que les échecs, « Aucune »
//!   rien ; le mode faible impact supprime la progression. Rien n'apparaît
//!   devant une application plein écran (jeu, présentation).
//! - Masquée, la fenêtre est détruite : aucune ressource, aucun timer au repos.

use crate::i18n::{t, tf};
use crate::ui::{self, Canvas, Palette, R};
use crate::{jobs, prefs, sys};
use settings::Notify;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Timer de la fenêtre cachée d'Orbelo : délai avant d'afficher la progression.
pub const TIMER_DELAY: usize = 30;
const DELAY_MS: u32 = 300;
/// Timer de la notification : disparition automatique.
const TIMER_HIDE: usize = 1;
const HIDE_OK_MS: u32 = 6_000;
const HIDE_FAIL_MS: u32 = 12_000;
const WIDTH: f32 = 364.0;

thread_local! {
    static TOAST: RefCell<Option<Toast>> = const { RefCell::new(None) };
    static CLASS: Cell<bool> = const { Cell::new(false) };
    static DELAY: Cell<bool> = const { Cell::new(false) };
    /// Échec survenu pendant que d'autres tâches tournaient : affiché à la fin.
    static PENDING: RefCell<Option<Content>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug)]
enum Content {
    /// Lit l'avancement des tâches à chaque dessin.
    Progress,
    Result {
        title: String,
        body: String,
        file: Option<PathBuf>,
        failed: bool,
    },
    Info {
        title: String,
        body: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Close,
    Cancel,
    Open,
    Reveal,
    Settings,
    /// Corps de la notification (révèle le fichier, comme une notification Windows).
    Body,
}

struct Gfx {
    target: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
}

struct Fonts {
    small: IDWriteTextFormat,
    title: IDWriteTextFormat,
    wrap: IDWriteTextFormat,
    button: IDWriteTextFormat,
    count: IDWriteTextFormat,
}

struct Toast {
    hwnd: HWND,
    sink: HWND,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    gfx: Option<Gfx>,
    fonts: Fonts,
    pal: Palette,
    scale: f32,
    size: (f32, f32),
    content: Content,
    hits: Vec<(R, Hit)>,
    hover: Option<Hit>,
    press: Option<Hit>,
    tracking: bool,
}

fn with_toast<T>(f: impl FnOnce(&mut Toast) -> T) -> Option<T> {
    TOAST.with(|t| t.try_borrow_mut().ok()?.as_mut().map(f))
}

fn visible_content() -> Option<Content> {
    with_toast(|t| t.content.clone())
}

// ---- Points d'entrée --------------------------------------------------------------

/// Une tâche a démarré ou avancé.
pub fn job_progress(sink: HWND) {
    match visible_content() {
        Some(Content::Progress) => {
            refresh();
        }
        // Rien d'affiché, ou le résultat d'une tâche précédente : la
        // progression de la nouvelle tâche le remplacera après le délai.
        _ => {
            let s = prefs::get();
            if s.notifications == Notify::All && !s.low_impact && !DELAY.with(|d| d.replace(true)) {
                // SAFETY: fenêtre cachée de ce thread.
                unsafe {
                    SetTimer(Some(sink), TIMER_DELAY, DELAY_MS, None);
                }
            }
        }
    }
}

/// Le délai d'affichage de la progression est écoulé.
pub fn delay_elapsed(sink: HWND) {
    // SAFETY: fenêtre cachée de ce thread.
    unsafe {
        let _ = KillTimer(Some(sink), TIMER_DELAY);
    }
    DELAY.with(|d| d.set(false));
    if jobs::busy() && !matches!(visible_content(), Some(Content::Progress)) {
        show(sink, Content::Progress);
    }
}

/// Une tâche est terminée.
pub fn job_done(sink: HWND, title: String, body: String, file: Option<PathBuf>, failed: bool) {
    let s = prefs::get();
    let wanted = match s.notifications {
        Notify::All => true,
        Notify::Errors => failed,
        Notify::Off => false,
    };
    if !wanted {
        if !jobs::busy() && matches!(visible_content(), Some(Content::Progress)) {
            hide();
        }
        return;
    }
    let result = Content::Result {
        title,
        body,
        file,
        failed,
    };
    if jobs::busy() {
        // D'autres tâches tournent : la progression reste affichée ; un échec
        // est gardé pour la fin (il n'est jamais remplacé par un succès).
        PENDING.with(|p| {
            let mut p = p.borrow_mut();
            let keep = matches!(&*p, Some(Content::Result { failed: true, .. })) && !failed;
            if !keep {
                *p = Some(result);
            }
        });
        refresh();
        return;
    }
    let shown = PENDING
        .with(|p| p.borrow_mut().take())
        .filter(|p| matches!(p, Content::Result { failed: true, .. }) && !failed)
        .unwrap_or(result);
    show(sink, shown);
}

/// Message d'information (premier lancement).
pub fn info(sink: HWND, title: &str, body: &str) {
    if prefs::get().notifications == Notify::Off {
        return;
    }
    show(
        sink,
        Content::Info {
            title: title.to_owned(),
            body: body.to_owned(),
        },
    );
}

fn refresh() {
    if let Some(h) = with_toast(|t| t.hwnd) {
        // SAFETY: fenêtre de ce thread.
        unsafe {
            let _ = InvalidateRect(Some(h), None, false);
        }
    }
}

fn hide() {
    let h = with_toast(|t| t.hwnd);
    if let Some(h) = h {
        // SAFETY: fenêtre de ce thread ; WM_DESTROY libère l'état.
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// Affiche (ou remplace) la notification.
fn show(sink: HWND, content: Content) {
    if sys::fullscreen_busy().is_some() {
        log!("notification non affichée : application plein écran au premier plan");
        return;
    }
    let timeout = match &content {
        Content::Progress => None,
        Content::Result { failed: true, .. } => Some(HIDE_FAIL_MS),
        _ => Some(HIDE_OK_MS),
    };
    let existing = with_toast(|t| {
        t.content = content.clone();
        t.hover = None;
        t.press = None;
        t.hwnd
    });
    let hwnd = match existing {
        Some(h) => h,
        None => match create(sink, content.clone()) {
            Ok(h) => h,
            Err(e) => {
                // Repli : notification native de l'icône de la zone de notification.
                log!("notification compacte impossible : {e}");
                if let Content::Result { title, body, .. } | Content::Info { title, body } =
                    &content
                {
                    crate::tray::notify(sink, title, body);
                }
                return;
            }
        },
    };
    place(hwnd);
    // SAFETY: fenêtre de ce thread.
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_HIDE);
        if let Some(ms) = timeout {
            SetTimer(Some(hwnd), TIMER_HIDE, ms, None);
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Place la fenêtre en bas à droite de l'écran du curseur, à sa hauteur utile.
fn place(hwnd: HWND) {
    let mut cur = POINT::default();
    // SAFETY: pointeur valide.
    unsafe {
        let _ = GetCursorPos(&mut cur);
    }
    let (work, scale) = sys::monitor_at(cur);
    let Some(h) = with_toast(|t| {
        if (t.scale - scale).abs() > 0.01 {
            t.scale = scale;
            if let Ok(f) = fonts(&t.dwrite, scale) {
                t.fonts = f;
            }
        }
        t.height()
    }) else {
        return;
    };
    let (w, h) = ((WIDTH * scale) as i32, h as i32);
    let margin = (12.0 * scale) as i32;
    // SAFETY: fenêtre de ce thread.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            work.right - w - margin,
            work.bottom - h - margin,
            w,
            h,
            SWP_NOACTIVATE,
        );
    }
}

fn fonts(dw: &IDWriteFactory, s: f32) -> Result<Fonts> {
    let lead = DWRITE_TEXT_ALIGNMENT_LEADING;
    let wrap = ui::text_format(dw, 12.5 * s, DWRITE_FONT_WEIGHT_NORMAL, lead)?;
    // SAFETY: format créé ci-dessus.
    unsafe {
        wrap.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        wrap.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
    }
    Ok(Fonts {
        small: ui::text_format(dw, 12.0 * s, DWRITE_FONT_WEIGHT_NORMAL, lead)?,
        title: ui::text_format(dw, 14.0 * s, DWRITE_FONT_WEIGHT_SEMI_BOLD, lead)?,
        wrap,
        button: ui::text_format(
            dw,
            12.5 * s,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_CENTER,
        )?,
        count: ui::text_format(
            dw,
            12.0 * s,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
        )?,
    })
}

fn create(sink: HWND, content: Content) -> Result<HWND> {
    // SAFETY: fabriques COM standard ; classe enregistrée une fois ; fenêtre
    // de ce thread, détruite quand la notification disparaît.
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let hinstance = GetModuleHandleW(None)?;
        if !CLASS.with(|c| c.replace(true)) {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc_),
                hInstance: hinstance.into(),
                lpszClassName: w!("Orbelo.Toast"),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            RegisterClassW(&wc);
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("Orbelo.Toast"),
            w!("Orbelo"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinstance.into()),
            None,
        )?;
        // Coins arrondis et ombre de Windows 11 (sans effet sur Windows 10).
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const _ as *const _,
            size_of_val(&round) as u32,
        );
        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let (_, scale) = sys::monitor_at(cur);
        let toast = Toast {
            hwnd,
            sink,
            fonts: fonts(&dwrite, scale)?,
            d2d,
            dwrite,
            gfx: None,
            pal: Palette::new(prefs::light()),
            scale,
            size: (1.0, 1.0),
            content,
            hits: Vec::new(),
            hover: None,
            press: None,
            tracking: false,
        };
        TOAST.with(|t| *t.borrow_mut() = Some(toast));
        Ok(hwnd)
    }
}

// ---- Contenu ----------------------------------------------------------------------

/// Texte d'une notification de progression.
struct ProgressView {
    title: String,
    detail: String,
    done: usize,
    total: usize,
}

fn progress_view() -> ProgressView {
    let (running, queued) = jobs::progress();
    let Some(p) = running.first() else {
        return ProgressView {
            title: t("Finalisation…").to_string(),
            detail: String::new(),
            done: 1,
            total: 1,
        };
    };
    let title = if p.convert {
        tf("Conversion en {}", &[&t(p.label)])
    } else {
        tf("{} : en cours", &[&t(p.label)])
    };
    let mut detail = p
        .file
        .clone()
        .unwrap_or_else(|| tf("{} fichiers", &[&p.files]));
    let others = running.len() - 1 + queued;
    if others > 0 {
        detail.push_str(" · ");
        detail.push_str(&tf("{} autre(s) tâche(s) en attente", &[&others]));
    }
    ProgressView {
        title,
        detail,
        done: p.done,
        total: p.total,
    }
}

impl Toast {
    fn texts(&self) -> (String, String) {
        match &self.content {
            Content::Progress => {
                let v = progress_view();
                (v.title, v.detail)
            }
            Content::Result { title, body, .. } | Content::Info { title, body } => {
                (title.clone(), body.clone())
            }
        }
    }

    fn body_height(&self, body: &str) -> f32 {
        let s = self.scale;
        let w: Vec<u16> = body.encode_utf16().collect();
        // SAFETY: tampon local, format valide.
        let h = unsafe {
            self.dwrite
                .CreateTextLayout(&w, &self.fonts.wrap, (WIDTH - 32.0) * s, 1000.0 * s)
                .ok()
                .and_then(|l| {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    l.GetMetrics(&mut m).ok().map(|_| m.height)
                })
                .unwrap_or(18.0 * s)
        };
        // Trois lignes au plus.
        h.min(54.0 * s)
    }

    /// Hauteur de la fenêtre en pixels.
    fn height(&self) -> f32 {
        let s = self.scale;
        let (_, body) = self.texts();
        let mut h = 58.0 * s + self.body_height(&body);
        if matches!(self.content, Content::Progress) {
            h += 16.0 * s;
        }
        h + 52.0 * s
    }

    fn buttons(&self) -> Vec<(&'static str, Hit)> {
        match &self.content {
            Content::Progress => vec![(t("Annuler"), Hit::Cancel)],
            Content::Result { file: Some(_), .. } => vec![
                (t("Ouvrir"), Hit::Open),
                (t("Afficher dans le dossier"), Hit::Reveal),
            ],
            Content::Result { file: None, .. } => vec![(t("Fermer"), Hit::Close)],
            Content::Info { .. } => vec![(t("Paramètres…"), Hit::Settings)],
        }
    }

    fn ensure_gfx(&mut self) -> Result<()> {
        if self.gfx.is_some() {
            return Ok(());
        }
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
        Ok(())
    }

    fn paint(&mut self) -> bool {
        if let Err(e) = self.ensure_gfx() {
            log!("notification : rendu impossible ({e})");
            return false;
        }
        let Some(g) = self.gfx.as_ref() else {
            return false;
        };
        let s = self.scale;
        let p = self.pal;
        let f = &self.fonts;
        let c = Canvas::new(&g.target, &g.brush);
        let (w, h) = self.size;
        let pad = 16.0 * s;
        let (title, body) = self.texts();
        let mut hits = Vec::new();
        let state = |hit: Hit| (self.hover == Some(hit), self.press == Some(hit));
        // SAFETY: rendu entre BeginDraw et EndDraw sur la cible de cette fenêtre.
        let r = unsafe {
            g.target.BeginDraw();
            g.target.Clear(Some(&p.panel));
            hits.push((R::new(0.0, 0.0, w, h), Hit::Body));
            // En-tête : marque, nom, fermer.
            let failed = matches!(self.content, Content::Result { failed: true, .. });
            let mark = if failed {
                ui::rgba(0.85, 0.26, 0.27, 1.0)
            } else {
                p.accent
            };
            c.circle((pad + 4.0 * s, 20.0 * s), 4.0 * s, mark);
            c.text(
                &f.small,
                "Orbelo",
                R::xywh(pad + 14.0 * s, 10.0 * s, 200.0 * s, 20.0 * s),
                p.subtle,
            );
            let close = R::xywh(w - 40.0 * s, 6.0 * s, 28.0 * s, 28.0 * s);
            let (hover, _) = state(Hit::Close);
            if hover {
                c.round_fill(close, 4.0 * s, p.hover);
            }
            let (cx, cy, k) = (
                (close.l + close.r) / 2.0,
                (close.t + close.b) / 2.0,
                4.5 * s,
            );
            c.line((cx - k, cy - k), (cx + k, cy + k), 1.2 * s, p.subtle);
            c.line((cx - k, cy + k), (cx + k, cy - k), 1.2 * s, p.subtle);
            hits.push((close, Hit::Close));
            // Titre et texte.
            c.text(
                &f.title,
                &title,
                R::xywh(pad, 32.0 * s, w - 2.0 * pad, 22.0 * s),
                p.text,
            );
            let bh = self.body_height(&body);
            c.text(
                &f.wrap,
                &body,
                R::xywh(pad, 56.0 * s, w - 2.0 * pad, bh + 2.0 * s),
                p.subtle,
            );
            let mut y = 58.0 * s + bh;
            if let Content::Progress = self.content {
                let v = progress_view();
                let total = v.total.max(1);
                let frac = (v.done.min(total)) as f32 / total as f32;
                let count = format!("{} / {}", v.done.min(total), total);
                let bar = R::new(pad, y + 8.0 * s, w - pad - 64.0 * s, y + 12.0 * s);
                c.round_fill(bar, 2.0 * s, p.surface);
                if frac > 0.0 {
                    c.round_fill(
                        R::new(bar.l, bar.t, bar.l + bar.w() * frac, bar.b),
                        2.0 * s,
                        p.accent,
                    );
                }
                c.text(
                    &f.count,
                    &count,
                    R::new(bar.r + 8.0 * s, y, w - pad, y + 20.0 * s),
                    p.subtle,
                );
                y += 16.0 * s;
            }
            // Boutons, alignés à droite.
            let by = y + 10.0 * s;
            let mut x = w - pad;
            for (label, hit) in self.buttons().into_iter().rev() {
                let lw: Vec<u16> = label.encode_utf16().collect();
                let tw = self
                    .dwrite
                    .CreateTextLayout(&lw, &f.button, 1000.0, 100.0)
                    .ok()
                    .and_then(|l| {
                        let mut m = DWRITE_TEXT_METRICS::default();
                        l.GetMetrics(&mut m).ok().map(|_| m.width)
                    })
                    .unwrap_or(label.chars().count() as f32 * 7.0 * s);
                let bw = tw + 28.0 * s;
                let r = R::new(x - bw, by, x, by + 30.0 * s);
                let (hover, press) = state(hit);
                let first = hit == self.buttons()[0].1;
                let bg = if first {
                    p.accent
                } else if press {
                    p.line
                } else if hover {
                    p.hover
                } else {
                    p.surface
                };
                c.round_fill(r, 5.0 * s, bg);
                if first && hover {
                    c.round_fill(r, 5.0 * s, ui::rgba(1.0, 1.0, 1.0, 0.12));
                }
                c.text(
                    &f.button,
                    label,
                    r,
                    if first { p.accent_text } else { p.text },
                );
                hits.push((r, hit));
                x -= bw + 8.0 * s;
            }
            c.stroke(R::new(0.5, 0.5, w - 0.5, h - 0.5), 1.0, p.line);
            g.target.EndDraw(None, None)
        };
        self.hits = hits;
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
            .find(|(r, _)| r.contains(p))
            .map(|(_, h)| *h)
    }
}

/// Exécute un clic (hors emprunt de l'état : ShellExecute peut pomper des messages).
fn activate(hit: Hit) {
    let Some((content, sink)) = with_toast(|t| (t.content.clone(), t.sink)) else {
        return;
    };
    let file = match &content {
        Content::Result { file, .. } => file.clone(),
        _ => None,
    };
    match hit {
        Hit::Close => hide(),
        Hit::Cancel => {
            jobs::cancel_all();
            refresh();
        }
        Hit::Open => {
            if let Some(f) = file {
                let path = HSTRING::from(f.as_os_str());
                // SAFETY: chaînes valides pendant l'appel.
                unsafe {
                    ShellExecuteW(
                        None,
                        w!("open"),
                        &path,
                        PCWSTR::null(),
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    );
                }
            }
            hide();
        }
        Hit::Reveal | Hit::Body => {
            if let Some(f) = file {
                crate::tray::reveal(&f);
                hide();
            }
        }
        Hit::Settings => {
            hide();
            crate::settings_ui::open(sink);
        }
    }
}

// ---- Procédure de fenêtre ---------------------------------------------------------

extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let redraw = || {
        // SAFETY: fenêtre de ce thread.
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    };
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => {
            let recreate = with_toast(|t| t.paint()).unwrap_or(false);
            // SAFETY: fenêtre de ce thread.
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
            if recreate {
                redraw();
            }
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => {
            let (w, h) = ((lp.0 & 0xFFFF) as u32, ((lp.0 >> 16) & 0xFFFF) as u32);
            with_toast(|t| {
                t.size = (w as f32, h as f32);
                if let Some(g) = t.gfx.as_ref() {
                    // SAFETY: cible liée à cette fenêtre.
                    let ok = unsafe {
                        g.target.Resize(&D2D_SIZE_U {
                            width: w.max(1),
                            height: h.max(1),
                        })
                    };
                    if ok.is_err() {
                        t.gfx = None;
                    }
                }
            });
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == TIMER_HIDE => {
            hide();
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let p = ui::xy(lp);
            let (changed, track) = with_toast(|t| {
                let h = t.hit_at(p);
                let changed = h != t.hover;
                t.hover = h;
                (changed, !std::mem::replace(&mut t.tracking, true))
            })
            .unwrap_or_default();
            if track {
                // Survol : la disparition automatique est suspendue.
                // SAFETY: fenêtre de ce thread ; structure complète.
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_HIDE);
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
            }
            if changed {
                redraw();
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            let restart = with_toast(|t| {
                t.tracking = false;
                t.hover = None;
                match &t.content {
                    Content::Progress => None,
                    Content::Result { failed: true, .. } => Some(HIDE_FAIL_MS),
                    _ => Some(HIDE_OK_MS),
                }
            })
            .flatten();
            if let Some(ms) = restart {
                // SAFETY: fenêtre de ce thread.
                unsafe {
                    SetTimer(Some(hwnd), TIMER_HIDE, ms, None);
                }
            }
            redraw();
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let p = ui::xy(lp);
            with_toast(|t| t.press = t.hit_at(p));
            redraw();
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let p = ui::xy(lp);
            let hit = with_toast(|t| {
                let pressed = t.press.take();
                pressed.filter(|h| Some(*h) == t.hit_at(p))
            })
            .flatten();
            if let Some(h) = hit {
                activate(h);
            }
            redraw();
            return LRESULT(0);
        }
        WM_DESTROY => {
            let gone = TOAST.with(|t| t.try_borrow_mut().ok().and_then(|mut g| g.take()));
            drop(gone);
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: traitement par défaut.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
