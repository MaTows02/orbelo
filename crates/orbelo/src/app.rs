//! État et logique de l'interaction. Tout s'exécute sur un unique thread STA,
//! endormi dans GetMessageW tant qu'aucun événement n'arrive.
//!
//! Machine à états :
//!   Repos ──activation↓ (Maj par défaut) + bouton souris enfoncé──▶ Armé
//!         (fenêtre invisible sous le curseur)
//!   Armé ──DragEnter avec CF_HDROP──▶ Ouvert (menu rendu et visible)
//!   Armé ──activation↑ / bouton relâché / pas de fichiers──▶ Repos
//!   Ouvert ──DragOver──▶ survol mis à jour (re-rendu seulement si le segment change)
//!   Ouvert ──touche de page↓ (Ctrl par défaut)──▶ bascule Convertir / Modifier
//!   Ouvert ──Drop sur un segment──▶ action journalisée + notification ──▶ Repos
//!   Ouvert ──DragLeave (Échap, sortie du menu)──▶ Repos
//!
//! Menu au clic (sans glisser) :
//!   Repos ──appui seul sur la touche d'activation dans l'Explorateur, avec
//!         des fichiers sélectionnés──▶ Ouvert (au clic)
//!   Ouvert (au clic) ──clic sur un segment──▶ action ──▶ Repos
//!   Ouvert (au clic) ──clic ailleurs, Échap, autre touche──▶ Repos

use crate::drop_target::DropTarget;
use crate::i18n::{t, tf};
use crate::input::Event;
use crate::jobs;
use crate::render::{Frame, Renderer, Theme};
use crate::{i18n, input, prefs, selection, shell_menu, sys, tray};
use engines::{Action, Category, Op};
use radial_core::{classify, common_kind, place, FileKind, Hit, Item, Layout, Page};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, FILETIME, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Com::{CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    IDropTarget, OleInitialize, OleUninitialize, RegisterDragDrop, RevokeDragDrop, DROPEFFECT,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::SystemServices::{MK_CONTROL, MODIFIERKEYS_FLAGS};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_SHIFT,
};
use windows::Win32::UI::Shell::{CLSID_DragDropHelper, IDropTargetHelper};
use windows::Win32::UI::WindowsAndMessaging::*;

const TIMER_ARM: usize = 1;
const TIMER_FADE: usize = 2;
/// Pendant l'état Armé uniquement : vérifie toutes les 100 ms que Maj et le
/// bouton sont toujours enfoncés. Aucun timer n'existe au repos.
const ARM_CHECK_MS: u32 = 100;
const ARM_MAX_MS: f64 = 10_000.0;
const FADE_START: u8 = 170;
/// Durée maximale d'un « appui seul » sur la touche d'activation.
const TAP_MAX_MS: f64 = 600.0;
/// Une seconde instance demande l'ouverture des paramètres.
pub const WM_OPEN_SETTINGS: u32 = WM_APP + 20;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
/// Message enregistré « Orbelo.Quit » : l'installateur ou la désinstallation
/// demande à l'instance en cours de se fermer proprement.
static QUIT_REQUEST: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Idle,
    Armed { t_shift: i64 },
    Open,
}

#[derive(Default)]
struct Stats {
    arms: u32,
    opens: u32,
    actions: u32,
    cancels: u32,
}

struct App {
    overlay: HWND,
    sink: HWND,
    renderer: Renderer,
    /// Rendu matériel actuel du menu, et option `--gpu` de la ligne de commande.
    gpu: bool,
    gpu_forced: bool,
    verbose: bool,
    phase: Phase,
    origin: (i32, i32),
    layout: Layout,
    scale: f32,
    theme: Option<Theme>,
    files: Vec<PathBuf>,
    kind: FileKind,
    /// Actions réellement exécutables pour la sélection, par page.
    actions: [Vec<Action>; 2],
    menus: [Vec<Item>; 2],
    page: Page,
    hover: Option<usize>,
    /// Touche de changement de page (paramètre) et son état au dernier DragOver.
    switch: MODIFIERKEYS_FLAGS,
    switch_hint: &'static str,
    ctrl: bool,
    summary: String,
    /// Menu ouvert au clic (sélection de l'Explorateur) plutôt que pendant un glisser.
    click: bool,
    /// Suivi de la sortie du curseur demandé (TrackMouseEvent).
    tracking: bool,
    alpha: u8,
    fade_step: u8,
    stats: Stats,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static HELPER: RefCell<Option<IDropTargetHelper>> = const { RefCell::new(None) };
    static HELPER_ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// Touche d'activation enfoncée (Raw Input) et son code de touche virtuelle.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static ACTIVATION_VK: Cell<u16> = const { Cell::new(VK_SHIFT.0) };
    /// Début d'un appui seul possible sur la touche d'activation (Explorateur).
    static TAP: Cell<Option<i64>> = const { Cell::new(None) };
    /// Armement déjà tenté pendant cet appui (répétition automatique de la touche).
    static REPEAT_ARMED: Cell<bool> = const { Cell::new(false) };
    /// Touche de changement de page enfoncée (menu au clic).
    static SWITCH_DOWN: Cell<bool> = const { Cell::new(false) };
    /// Boutons de souris écoutés (Raw Input).
    static MOUSE_WATCH: Cell<bool> = const { Cell::new(false) };
}

/// Écoute des boutons de souris : seulement pendant un appui possible ou
/// pendant que le menu au clic est ouvert.
fn set_mouse_watch(sink: HWND, on: bool) {
    if MOUSE_WATCH.with(|m| m.replace(on)) != on {
        input::watch_mouse(sink, on);
    }
}

/// Accès exclusif à l'état. En cas de réentrance (message pompé pendant un
/// appel COM), l'événement est ignoré plutôt que de paniquer.
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => {
            log!("réentrance : événement ignoré");
            None
        }
    })
}

fn page_index(page: Page) -> usize {
    match page {
        Page::Convert => 0,
        Page::Edit => 1,
    }
}

impl App {
    fn items(&self, page: Page) -> &[Item] {
        &self.menus[page_index(page)]
    }

    fn center(&self) -> (i32, i32) {
        let half = self.layout.surface_size() as i32 / 2;
        (self.origin.0 + half, self.origin.1 + half)
    }

    fn hit(&self, p: POINT) -> Hit {
        let (cx, cy) = self.center();
        self.layout.hit_test((p.x - cx) as f32, (p.y - cy) as f32)
    }

    fn hover_at(&self, p: POINT) -> Option<usize> {
        match self.hit(p) {
            Hit::Segment(i) if i < self.items(self.page).len() => Some(i),
            _ => None,
        }
    }

    /// Place le menu sous le curseur ; renvoie la position du curseur.
    fn place_at_cursor(&mut self) -> Option<POINT> {
        let mut cur = POINT::default();
        // SAFETY: pointeur valide.
        if unsafe { GetCursorPos(&mut cur) }.is_err() {
            return None;
        }
        let (work, scale) = sys::monitor_at(cur);
        // Échelle DPI du moniteur × taille du menu choisie dans les paramètres.
        let scale = scale * prefs::get().menu_size.factor();
        self.scale = scale;
        self.layout = Layout::scaled(radial_core::MAX_SEGMENTS, scale);
        let size = self.layout.surface_size();
        self.origin = place((cur.x, cur.y), size as i32, work);
        Some(cur)
    }

    fn show_overlay(&self) {
        // SAFETY: fenêtre créée par ce thread.
        unsafe {
            let _ = ShowWindow(self.overlay, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                self.overlay,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    fn arm(&mut self) {
        let t = sys::now();
        let Some(cur) = self.place_at_cursor() else {
            return;
        };
        let (size, scale) = (self.layout.surface_size(), self.scale);
        if let Err(e) = self.renderer.draw_armed(size, scale) {
            log!("rendu armé impossible : {e}");
            return;
        }
        let _ = self.renderer.present(self.overlay, self.origin, 255);
        self.show_overlay();
        // SAFETY: fenêtre créée par ce thread.
        unsafe {
            SetTimer(Some(self.overlay), TIMER_ARM, ARM_CHECK_MS, None);
        }
        self.phase = Phase::Armed { t_shift: t };
        self.stats.arms += 1;
        log!(
            "ARMÉ à ({}, {}) échelle={scale:.2} armement={:.2} ms",
            cur.x,
            cur.y,
            sys::ms(t, sys::now())
        );
    }

    fn hide(&mut self, reason: &str) {
        // SAFETY: fenêtre créée par ce thread ; KillTimer sur un timer absent est sans effet.
        unsafe {
            let _ = KillTimer(Some(self.overlay), TIMER_ARM);
            let _ = KillTimer(Some(self.overlay), TIMER_FADE);
            let _ = ShowWindow(self.overlay, SW_HIDE);
        }
        if self.phase != Phase::Idle {
            log!("MASQUÉ : {reason}");
        }
        self.phase = Phase::Idle;
        self.files = Vec::new();
        self.actions = [Vec::new(), Vec::new()];
        self.menus = [Vec::new(), Vec::new()];
        self.hover = None;
        self.theme = None;
        self.tracking = false;
        if std::mem::take(&mut self.click) && TAP.with(|t| t.get()).is_none() {
            set_mouse_watch(self.sink, false);
        }
        // Libère la DIB (0,4 Mo à 100 %, 1,6 Mo à 200 %) : la recréer coûte
        // moins d'une milliseconde à la prochaine ouverture.
        self.renderer.release_surface();
        log_memory("repos");
    }

    fn redraw(&mut self, alpha: u8) -> Result<f64> {
        let t0 = sys::now();
        let theme = *self.theme.get_or_insert_with(Theme::current);
        let frame = Frame {
            layout: self.layout,
            items: &self.menus[page_index(self.page)],
            hover: self.hover,
            page: self.page,
            other_page_available: !self.items(self.page.toggled()).is_empty(),
            switch_hint: self.switch_hint,
            summary: &self.summary,
            theme,
        };
        self.renderer.draw_menu(&frame)?;
        self.renderer.present(self.overlay, self.origin, alpha)?;
        Ok(sys::ms(t0, sys::now()))
    }

    fn enter(
        &mut self,
        files: Option<Vec<PathBuf>>,
        keys: MODIFIERKEYS_FLAGS,
        p: POINT,
        t_enter: i64,
    ) -> bool {
        let Phase::Armed { t_shift } = self.phase else {
            return false;
        };
        let files = match files {
            Some(f) if !f.is_empty() => f,
            _ => {
                self.hide("DragEnter sans fichiers (CF_HDROP absent)");
                return false;
            }
        };
        self.show_menu(files, keys, p, t_shift, t_enter)
    }

    /// Menu au clic sur les fichiers sélectionnés dans l'Explorateur.
    fn open_click(&mut self, files: Vec<PathBuf>, t_key: i64) -> bool {
        if self.phase != Phase::Idle {
            return false;
        }
        let t_files = sys::now();
        let Some(cur) = self.place_at_cursor() else {
            return false;
        };
        self.click = true;
        self.phase = Phase::Armed { t_shift: t_key };
        self.show_menu(files, MODIFIERKEYS_FLAGS(0), cur, t_key, t_files);
        if self.phase != Phase::Open {
            return false;
        }
        self.show_overlay();
        true
    }

    fn show_menu(
        &mut self,
        files: Vec<PathBuf>,
        keys: MODIFIERKEYS_FLAGS,
        p: POINT,
        t_shift: i64,
        t_enter: i64,
    ) -> bool {
        self.kind = common_kind(
            files
                .iter()
                .map(|f| classify(&f.to_string_lossy(), f.is_dir())),
        );
        // Registre des moteurs : seules les actions réellement exécutables,
        // favorites en tête, actions masquées retirées.
        let s = prefs::get();
        let hidden: Vec<&str> = s.hidden.iter().map(String::as_str).collect();
        let favorites: Vec<&str> = s.favorites.iter().map(String::as_str).collect();
        let all = engines::actions_with(
            &files,
            engines::Prefs {
                hidden: &hidden,
                favorites: &favorites,
            },
        );
        for (i, cat) in [Category::Convert, Category::Edit].into_iter().enumerate() {
            self.actions[i] = all.iter().copied().filter(|a| a.category == cat).collect();
            self.menus[i] = self.actions[i]
                .iter()
                .map(|a| Item {
                    id: a.id,
                    label: t(a.label),
                })
                .collect();
        }
        self.page = if self.items(Page::Convert).is_empty() {
            Page::Edit
        } else {
            Page::Convert
        };
        let n = self.items(self.page).len();
        if n == 0 {
            self.hide("aucune action pour cette sélection");
            // Dire pourquoi rien ne s'ouvre, plutôt que de rester muet.
            let kinds: Vec<String> = files
                .iter()
                .filter(|f| engines::actions_for(std::slice::from_ref(*f)).is_empty())
                .map(|f| {
                    f.extension()
                        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
                        .unwrap_or_else(|| file_name(f))
                })
                .take(3)
                .collect();
            let body = if kinds.is_empty() {
                t("Aucune action commune à tous ces fichiers. Essayez avec moins de fichiers ou un seul type.").to_string()
            } else {
                tf(
                    "Format non pris en charge : {}. Orbelo traite les images (JPG, PNG, WebP, TIFF, BMP, GIF, ICO), le SVG, le PDF et le TXT.",
                    &[&kinds.join(", ")],
                )
            };
            crate::notify::info(self.sink, t("Rien à proposer pour ce fichier"), &body);
            return false;
        }
        self.layout = Layout::scaled(n, self.scale);
        self.summary = if files.len() == 1 && files[0].is_dir() {
            t(self.kind.label()).to_owned()
        } else if files.len() == 1 {
            files[0]
                .extension()
                .map(|e| e.to_string_lossy().to_uppercase())
                .unwrap_or_else(|| t(self.kind.label()).to_owned())
        } else {
            tf("{} fichiers", &[&files.len()])
        };
        self.files = files;
        self.switch = prefs::mk(s.switch_page);
        self.switch_hint = prefs::key_name(s.switch_page);
        self.ctrl = keys.0 & self.switch.0 != 0;
        self.hover = self.hover_at(p);
        // Fondu d'apparition, ou affichage immédiat (sans animation, faible consommation).
        let fade = s.fade_step();
        self.fade_step = fade.unwrap_or(255);
        self.alpha = if fade.is_some() { FADE_START } else { 255 };
        let render_ms = match self.redraw(self.alpha) {
            Ok(ms) => ms,
            Err(e) => {
                self.hide(&format!("rendu impossible : {e}"));
                return false;
            }
        };
        let t_vis = sys::now();
        // SAFETY: fenêtre créée par ce thread.
        unsafe {
            let _ = KillTimer(Some(self.overlay), TIMER_ARM);
            if self.alpha < 255 {
                SetTimer(Some(self.overlay), TIMER_FADE, 16, None);
            }
        }
        self.phase = Phase::Open;
        self.stats.opens += 1;
        log!(
            "LAT{} maj→fichiers={:.2} ms fichiers→visible={:.2} ms total={:.2} ms rendu={:.2} ms fichiers={} type={:?}",
            if self.click { " (au clic)" } else { "" },
            sys::ms(t_shift, t_enter),
            sys::ms(t_enter, t_vis),
            sys::ms(t_shift, t_vis),
            render_ms,
            self.files.len(),
            self.kind
        );
        if self.verbose {
            for f in self.files.iter().take(20) {
                log!("  fichier : {}", f.display());
            }
        }
        log_memory("menu ouvert");
        self.hover.is_some()
    }

    fn over(&mut self, keys: MODIFIERKEYS_FLAGS, p: POINT) -> bool {
        if self.phase != Phase::Open {
            return false;
        }
        let mut dirty = false;
        let ctrl = keys.0 & self.switch.0 != 0;
        if ctrl && !self.ctrl {
            let next = self.page.toggled();
            let n = self.items(next).len();
            if n > 0 {
                self.page = next;
                self.layout = Layout::scaled(n, self.scale);
                dirty = true;
                log!("PAGE {}", next.label());
            }
        }
        self.ctrl = ctrl;
        let hover = self.hover_at(p);
        if hover != self.hover {
            self.hover = hover;
            dirty = true;
        }
        if dirty {
            match self.redraw(self.alpha) {
                Ok(ms) if self.verbose => log!("survol {:?} rendu={ms:.2} ms", self.hover),
                Ok(_) => {}
                Err(e) => log!("rendu impossible : {e}"),
            }
        }
        self.hover.is_some()
    }

    fn drop_at(&mut self, p: POINT) -> bool {
        if self.phase != Phase::Open {
            self.hide("Drop hors état ouvert");
            return false;
        }
        let hover = self.hover_at(p);
        let chosen = hover.and_then(|i| self.actions[page_index(self.page)].get(i).copied());
        match chosen {
            Some(action) => {
                self.stats.actions += 1;
                log!(
                    "ACTION {} ({}) sur {} fichier(s) de type {:?}",
                    action.id,
                    action.label,
                    self.files.len(),
                    self.kind
                );
                // Le travail part sur un thread de fond : Drop rend la main à
                // l'Explorateur immédiatement.
                let files = std::mem::take(&mut self.files);
                if let Op::Editor(kind) = action.op {
                    // L'éditeur s'ouvre après le retour de Drop, pour ne pas
                    // retenir la boucle de glisser-déposer de l'Explorateur.
                    if let Some(path) = files.into_iter().next() {
                        crate::editor::request(self.sink, kind, path);
                    }
                } else {
                    jobs::submit(self.sink, jobs::Job::Run { action, files });
                }
                self.hide("dépôt sur un segment");
                true
            }
            None => {
                self.stats.cancels += 1;
                self.hide("dépôt dans la zone neutre (annulé)");
                false
            }
        }
    }

    /// Survol au clic : position du curseur à l'écran.
    fn hover_click(&mut self, p: POINT) {
        if self.phase != Phase::Open || !self.click {
            return;
        }
        let hover = self.hover_at(p);
        if hover != self.hover {
            self.hover = hover;
            if let Err(e) = self.redraw(self.alpha) {
                log!("rendu impossible : {e}");
            }
        }
    }

    /// Bascule Convertir / Modifier (menu au clic).
    fn toggle_page(&mut self) {
        if self.phase != Phase::Open {
            return;
        }
        let next = self.page.toggled();
        let n = self.items(next).len();
        if n == 0 {
            return;
        }
        self.page = next;
        self.layout = Layout::scaled(n, self.scale);
        let mut cur = POINT::default();
        // SAFETY: pointeur valide.
        if unsafe { GetCursorPos(&mut cur) }.is_ok() {
            self.hover = self.hover_at(cur);
        }
        log!("PAGE {}", next.label());
        if let Err(e) = self.redraw(self.alpha) {
            log!("rendu impossible : {e}");
        }
    }

    /// Le curseur est-il sur la surface du menu ?
    fn cursor_inside(&self) -> bool {
        let mut cur = POINT::default();
        // SAFETY: pointeur valide.
        if unsafe { GetCursorPos(&mut cur) }.is_err() {
            return false;
        }
        let size = self.layout.surface_size() as i32;
        cur.x >= self.origin.0
            && cur.y >= self.origin.1
            && cur.x < self.origin.0 + size
            && cur.y < self.origin.1 + size
    }

    fn arm_tick(&mut self) {
        let Phase::Armed { t_shift } = self.phase else {
            // SAFETY: fenêtre créée par ce thread.
            unsafe {
                let _ = KillTimer(Some(self.overlay), TIMER_ARM);
            }
            return;
        };
        if !ACTIVE.with(|s| s.get()) {
            self.hide("touche d'activation relâchée avant DragEnter");
        } else if !sys::mouse_button_down() {
            self.hide("bouton relâché sans glisser-déposer OLE");
        } else if sys::ms(t_shift, sys::now()) > ARM_MAX_MS {
            self.hide("délai maximal d'armement");
        }
    }

    fn fade_tick(&mut self) {
        self.alpha = self.alpha.saturating_add(self.fade_step);
        let _ = Renderer::set_alpha(self.overlay, self.alpha);
        if self.alpha == 255 {
            // SAFETY: fenêtre créée par ce thread.
            unsafe {
                let _ = KillTimer(Some(self.overlay), TIMER_FADE);
            }
        }
    }
}

// ---- Points d'entrée appelés par la cible de dépôt -------------------------

pub fn on_drag_enter(
    files: Option<Vec<PathBuf>>,
    keys: MODIFIERKEYS_FLAGS,
    p: POINT,
    t_enter: i64,
) -> bool {
    with(|a| a.enter(files, keys, p, t_enter)).unwrap_or(false)
}

pub fn on_drag_over(keys: MODIFIERKEYS_FLAGS, p: POINT) -> bool {
    with(|a| a.over(keys, p)).unwrap_or(false)
}

pub fn on_drag_leave() {
    with(|a| {
        if a.phase != Phase::Idle {
            a.stats.cancels += 1;
            a.hide("DragLeave (Échap ou sortie du menu)");
        }
    });
}

pub fn on_drop(_keys: MODIFIERKEYS_FLAGS, p: POINT) -> bool {
    with(|a| a.drop_at(p)).unwrap_or(false)
}

fn is_open() -> bool {
    APP.with(|a| {
        a.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|a| a.phase == Phase::Open))
    })
    .unwrap_or(false)
}

fn overlay_hwnd() -> Option<HWND> {
    APP.with(|a| {
        a.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|a| a.overlay))
    })
}

fn helper() -> Option<IDropTargetHelper> {
    HELPER.with(|h| h.borrow().clone())
}

// L'assistant d'image de glisser (IDropTargetHelper) conserve l'image fantôme
// de l'Explorateur au-dessus de notre fenêtre. Il lit l'IDataObject (appel
// sortant) : il est donc appelé hors emprunt de l'état.

pub fn helper_enter(obj: &IDataObject, p: POINT, effect: DROPEFFECT) {
    if !is_open() {
        return;
    }
    if let (Some(h), Some(hwnd)) = (helper(), overlay_hwnd()) {
        // SAFETY: objets COM valides pendant l'appel.
        if unsafe { h.DragEnter(hwnd, obj, &p, effect) }.is_ok() {
            HELPER_ACTIVE.with(|a| a.set(true));
        }
    }
}

pub fn helper_over(p: POINT, effect: DROPEFFECT) {
    if HELPER_ACTIVE.with(|a| a.get()) {
        if let Some(h) = helper() {
            // SAFETY: assistant entré par helper_enter.
            let _ = unsafe { h.DragOver(&p, effect) };
        }
    }
}

pub fn helper_leave() {
    if HELPER_ACTIVE.with(|a| a.replace(false)) {
        if let Some(h) = helper() {
            // SAFETY: assistant entré par helper_enter.
            let _ = unsafe { h.DragLeave() };
        }
    }
}

pub fn helper_drop(obj: &IDataObject, p: POINT, effect: DROPEFFECT) {
    if HELPER_ACTIVE.with(|a| a.replace(false)) {
        if let Some(h) = helper() {
            // SAFETY: assistant entré par helper_enter.
            let _ = unsafe { h.Drop(obj, &p, effect) };
        }
    }
}

// ---- Clavier ---------------------------------------------------------------

fn on_activation(sink: HWND, down: bool) {
    let was = ACTIVE.with(|s| s.replace(down));
    if down {
        let first = !was;
        if first {
            REPEAT_ARMED.with(|r| r.set(false));
        }
        // Premier appui, ou répétition automatique de la touche tenue avant
        // de commencer à glisser (une seule tentative par appui).
        let retry = !first && !REPEAT_ARMED.with(|r| r.get());
        if (first || retry) && sys::mouse_button_down() {
            with(|a| {
                if a.phase == Phase::Idle {
                    match sys::fullscreen_busy() {
                        Some(why) if first => log!("activation ignorée : {why}"),
                        Some(_) => {}
                        None => {
                            REPEAT_ARMED.with(|r| r.set(true));
                            a.arm();
                        }
                    }
                }
            });
        }
        // Appui seul possible : Explorateur au premier plan, aucun bouton enfoncé.
        if first
            && !sys::mouse_button_down()
            && prefs::get().selection_menu
            && with(|a| a.phase == Phase::Idle).unwrap_or(false)
            && selection::target().is_some()
        {
            TAP.with(|t| t.set(Some(sys::now())));
            set_mouse_watch(sink, true);
        }
    } else if was {
        with(|a| {
            if matches!(a.phase, Phase::Armed { .. }) && !a.click {
                a.hide("touche d'activation relâchée avant DragEnter");
            }
        });
        if let Some(t0) = TAP.with(|t| t.take()) {
            set_mouse_watch(sink, false);
            if sys::ms(t0, sys::now()) <= TAP_MAX_MS {
                open_selection(sink, t0);
            }
        }
    }
}

/// Appui seul sur la touche d'activation : menu sur la sélection de l'Explorateur.
fn open_selection(sink: HWND, t0: i64) {
    let Some(target) = selection::target() else {
        return;
    };
    // Appel COM vers l'Explorateur, hors de tout emprunt de l'état.
    let files = match selection::selected_files(target) {
        Ok(f) => f,
        Err(e) => {
            log!("sélection de l'Explorateur illisible : {e}");
            return;
        }
    };
    if files.is_empty() {
        return;
    }
    if with(|a| a.open_click(files, t0)).unwrap_or(false) {
        set_mouse_watch(sink, true);
    }
}

/// Annule un appui seul en cours (autre touche, clic).
fn cancel_tap(sink: HWND) {
    if TAP.with(|t| t.take()).is_some() {
        let click_open = with(|a| a.click && a.phase == Phase::Open).unwrap_or(false);
        if !click_open {
            set_mouse_watch(sink, false);
        }
    }
}

fn on_input(sink: HWND, ev: Event) {
    let activation = ACTIVATION_VK.with(|v| v.get());
    let switch = prefs::vk(prefs::get().switch_page);
    let click_open = || with(|a| a.click && a.phase == Phase::Open).unwrap_or(false);
    match ev {
        Event::Key(vk, down) if vk == activation => on_activation(sink, down),
        Event::Key(vk, down) if vk == switch => {
            let was = SWITCH_DOWN.with(|s| s.replace(down));
            if down && !was {
                cancel_tap(sink);
                if click_open() {
                    with(|a| a.toggle_page());
                }
            }
        }
        Event::Key(vk, true) if vk == VK_ESCAPE.0 => {
            cancel_tap(sink);
            if click_open() {
                with(|a| a.hide("Échap (menu au clic)"));
            }
        }
        Event::Key(_, true) | Event::OtherKey => {
            cancel_tap(sink);
            if click_open() {
                with(|a| a.hide("touche pressée (menu au clic)"));
            }
        }
        Event::Key(_, false) => {}
        Event::MouseDown => {
            cancel_tap(sink);
            with(|a| {
                if a.click && a.phase == Phase::Open && !a.cursor_inside() {
                    a.hide("clic hors du menu");
                }
            });
        }
    }
}

// ---- Fenêtres --------------------------------------------------------------

extern "system" fn sink_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_INPUT => {
            if let Some(ev) = input::event(lp) {
                on_input(hwnd, ev);
            }
        }
        WM_COPYDATA => {
            return LRESULT(shell_menu::on_copydata(hwnd, lp) as isize);
        }
        WM_TIMER if wp.0 == shell_menu::TIMER_BATCH => {
            shell_menu::flush(hwnd);
            return LRESULT(0);
        }
        tray::WM_TRAY => {
            let ev = (lp.0 as u32) & 0xFFFF;
            if ev == WM_LBUTTONUP {
                // Clic gauche : la fenêtre principale d'Orbelo, ses paramètres.
                crate::settings_ui::open(hwnd);
            } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                let recent = recent_files();
                match tray::menu(hwnd, jobs::busy(), &recent) {
                    tray::CMD_QUIT => {
                        jobs::cancel_all();
                        // SAFETY: appel trivial sur le thread de la boucle.
                        unsafe { PostQuitMessage(0) };
                    }
                    tray::CMD_LOG => tray::open_log(),
                    tray::CMD_CANCEL => jobs::cancel_all(),
                    tray::CMD_SETTINGS => crate::settings_ui::open(hwnd),
                    c if c >= tray::CMD_RECENT => {
                        if let Some(p) = recent.get(c - tray::CMD_RECENT) {
                            tray::reveal(p);
                        }
                    }
                    _ => {}
                }
            } else if ev == tray::NIN_BALLOONUSERCLICK {
                // Clic sur la notification : ouvre le dossier, résultat sélectionné.
                if let Some(p) = LAST_OUTPUT.with(|l| l.borrow().clone()) {
                    tray::reveal(&p);
                }
            }
            return LRESULT(0);
        }
        crate::editor::WM_OPEN_EDITOR => {
            crate::editor::open_pending();
            return LRESULT(0);
        }
        WM_OPEN_SETTINGS => {
            crate::settings_ui::open(hwnd);
            return LRESULT(0);
        }
        crate::settings_ui::WM_SETTINGS_CHANGED => {
            settings_changed(hwnd);
            return LRESULT(0);
        }
        shell_menu::WM_MODERN_MENU => {
            shell_menu::on_modern_result(hwnd, wp);
            return LRESULT(0);
        }
        jobs::WM_JOB_PROGRESS => {
            let (running, _) = jobs::progress();
            if let Some(p) = running.first() {
                tray::set_tip(
                    hwnd,
                    &tf("Orbelo — traitement {}/{}…", &[&p.done, &p.total]),
                );
            }
            crate::notify::job_progress(hwnd);
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == crate::notify::TIMER_DELAY => {
            crate::notify::delay_elapsed(hwnd);
            return LRESULT(0);
        }
        jobs::WM_JOB_DONE => {
            for d in jobs::take_done() {
                let (title, body, reveal) = describe(&d);
                log!(
                    "TÂCHE {} : {} entrée(s) → {} créé(s), {} échec(s), {} ignoré(s){} en {:.0} ms",
                    d.id,
                    d.inputs,
                    d.report.outputs.len(),
                    d.report.failures.len(),
                    d.report.skipped.len(),
                    if d.report.cancelled { ", annulée" } else { "" },
                    d.ms
                );
                for (f, e) in &d.report.failures {
                    log!("  échec {} : {e}", file_name(f));
                }
                LAST_OUTPUT.with(|l| *l.borrow_mut() = reveal.clone());
                let failed = !d.report.failures.is_empty();
                crate::notify::job_done(hwnd, title, body, reveal, failed);
            }
            if !jobs::busy() {
                tray::set_tip(hwnd, &tray::idle_tip());
                log_memory("après tâche");
            }
            return LRESULT(0);
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            tray::add(hwnd);
            return LRESULT(0);
        }
        m if m != 0 && m == QUIT_REQUEST.load(Ordering::Relaxed) => {
            log!("ARRÊT demandé par l'installateur ou la désinstallation");
            jobs::cancel_all();
            // SAFETY: appel trivial sur le thread de la boucle.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        WM_SETTINGCHANGE if lp.0 != 0 => {
            // lParam : zone modifiée ; « ImmersiveColorSet » = thème clair/sombre.
            // SAFETY: chaîne terminée par zéro fournie par le système pendant l'appel.
            let area = unsafe { PCWSTR(lp.0 as *const u16).to_string() }.unwrap_or_default();
            if area == "ImmersiveColorSet" {
                tray::refresh_icon(hwnd);
                crate::settings_ui::system_theme_changed();
            }
        }
        _ => {}
    }
    // SAFETY: traitement par défaut (obligatoire pour WM_INPUT).
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE | WM_LBUTTONUP | WM_RBUTTONUP | WM_MOUSELEAVE => {
            on_overlay_mouse(hwnd, msg, lp);
            return LRESULT(0);
        }
        WM_TIMER => {
            match wp.0 {
                TIMER_ARM => {
                    with(|a| a.arm_tick());
                }
                TIMER_FADE => {
                    with(|a| a.fade_tick());
                }
                _ => {}
            }
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: traitement par défaut.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// Souris sur le menu ouvert au clic (le menu ouvert pendant un glisser ne
/// reçoit que les événements OLE).
fn on_overlay_mouse(hwnd: HWND, msg: u32, lp: LPARAM) {
    let open = with(|a| a.click && a.phase == Phase::Open).unwrap_or(false);
    if !open {
        return;
    }
    let p = with(|a| POINT {
        x: a.origin.0 + (lp.0 as i16) as i32,
        y: a.origin.1 + ((lp.0 >> 16) as i16) as i32,
    })
    .unwrap_or_default();
    match msg {
        WM_MOUSEMOVE => {
            with(|a| {
                if !a.tracking {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    // SAFETY: structure locale valide, fenêtre de ce thread.
                    a.tracking = unsafe { TrackMouseEvent(&mut tme) }.is_ok();
                }
                a.hover_click(p);
            });
        }
        WM_MOUSELEAVE => {
            with(|a| {
                a.tracking = false;
                if a.hover.take().is_some() {
                    let _ = a.redraw(a.alpha);
                }
            });
        }
        WM_LBUTTONUP => {
            with(|a| a.drop_at(p));
        }
        WM_RBUTTONUP => {
            with(|a| a.toggle_page());
        }
        _ => {}
    }
}

// ---- Notifications de fin de tâche ----------------------------------------

thread_local! {
    static LAST_OUTPUT: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Taille lisible (« 1,2 Mo », « 1.2 MB »).
pub(crate) fn human(bytes: u64) -> String {
    let (v, unit) = match bytes {
        b if b >= 1 << 30 => (b as f64 / (1u64 << 30) as f64, t("Go")),
        b if b >= 1 << 20 => (b as f64 / (1u64 << 20) as f64, t("Mo")),
        b if b >= 1 << 10 => (b as f64 / 1024.0, t("Ko")),
        b => return format!("{b} {}", t("octets")),
    };
    format!("{} {unit}", i18n::decimal(v))
}

/// Fichiers récents de l'historique (s'il est activé), du plus récent au plus
/// ancien, sans les fichiers supprimés depuis.
fn recent_files() -> Vec<PathBuf> {
    if !prefs::get().history {
        return Vec::new();
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for e in settings::history_read(&prefs::history_file())
        .into_iter()
        .rev()
    {
        if out.len() >= tray::MAX_RECENT {
            break;
        }
        if e.path.exists() && !out.contains(&e.path) {
            out.push(e.path);
        }
    }
    out
}

/// Paramètres modifiés : touches, langue, icône, rendu du menu.
fn settings_changed(sink: HWND) {
    let s = prefs::get();
    ACTIVATION_VK.with(|v| v.set(prefs::vk(s.activation)));
    ACTIVE.with(|a| a.set(false));
    i18n::apply(s.language);
    tray::set_tip(sink, &tray::idle_tip());
    shell_menu::sync();
    with(|a| {
        let gpu = prefs::menu_gpu(a.gpu_forced);
        if gpu != a.gpu {
            match Renderer::new(gpu) {
                Ok(r) => {
                    a.renderer = r;
                    a.gpu = gpu;
                    log!(
                        "rendu du menu : {}",
                        if gpu { "matériel" } else { "logiciel" }
                    );
                }
                Err(e) => log!("changement de rendu impossible : {e}"),
            }
        }
    });
}

/// Titre, texte et fichier à révéler pour une tâche terminée.
fn describe(d: &jobs::Done) -> (String, String, Option<PathBuf>) {
    let r = &d.report;
    let reveal = r.outputs.first().cloned();
    if r.cancelled {
        return (
            t("Orbelo — annulé").into(),
            tf(
                "{} fichier(s) créé(s) avant l'annulation.",
                &[&r.outputs.len()],
            ),
            reveal,
        );
    }
    if !r.failures.is_empty() {
        let (f, e) = &r.failures[0];
        let more = if r.failures.len() > 1 {
            tf(" (et {} autre(s) échec(s))", &[&(r.failures.len() - 1)])
        } else {
            String::new()
        };
        let ok = if r.outputs.is_empty() {
            String::new()
        } else {
            format!("\n{}", tf("{} fichier(s) créé(s).", &[&r.outputs.len()]))
        };
        return (
            t("Orbelo — échec").into(),
            format!("{} : {}{more}{ok}", file_name(f), i18n::err(e)),
            reveal,
        );
    }
    if r.outputs.is_empty() {
        let why = r
            .skipped
            .first()
            .map(|(_, w)| i18n::err(w))
            .unwrap_or_else(|| t("aucun résultat").into());
        return (t("Orbelo — rien à faire").into(), why, None);
    }
    let title = match d.id {
        "edit.compress" => t("Orbelo — compressé").to_string(),
        "edit.crop" => t("Orbelo — image recadrée").to_string(),
        "edit.background" => t("Orbelo — arrière-plan ajouté").to_string(),
        "edit.rotate" => t("Orbelo — image pivotée").to_string(),
        "edit.strip" => t("Orbelo — métadonnées retirées").to_string(),
        "edit.annotate" => t("Orbelo — image annotée").to_string(),
        "edit.resize" => t("Orbelo — image redimensionnée").to_string(),
        "edit.redact" => t("Orbelo — image anonymisée").to_string(),
        _ => tf("Orbelo — {} créé", &[&t(d.label)]),
    };
    let mut body = if r.outputs.len() == 1 {
        file_name(&r.outputs[0])
    } else {
        tf("{} fichiers créés", &[&r.outputs.len()])
    };
    if d.id == "edit.compress" {
        if let Some(p) = r.saved_percent() {
            body.push_str(&format!(
                "\n{} → {} (−{:.0} %)",
                human(r.bytes_in),
                human(r.bytes_out),
                p
            ));
        }
    }
    if !r.skipped.is_empty() {
        body.push('\n');
        body.push_str(&tf("{} ignoré(s) : déjà optimisé(s)", &[&r.skipped.len()]));
    }
    (title, body, reveal)
}

// ---- Mesures ---------------------------------------------------------------

pub(crate) fn log_memory(when: &str) {
    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
    // SAFETY: structure EX passée avec sa taille réelle (cast documenté).
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
    };
    if ok.is_ok() {
        log!(
            "MÉMOIRE ({when}) privée={:.1} Mo jeu de travail={:.1} Mo",
            c.PrivateUsage as f64 / 1048576.0,
            c.WorkingSetSize as f64 / 1048576.0
        );
    }
}

/// Durée depuis la création du processus (inclut le chargement des DLL).
fn since_process_start_ms() -> f64 {
    let (mut created, mut a, mut b, mut c) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: pointeurs valides vers des FILETIME locaux.
    unsafe {
        if GetProcessTimes(GetCurrentProcess(), &mut created, &mut a, &mut b, &mut c).is_err() {
            return f64::NAN;
        }
        let now = GetSystemTimePreciseAsFileTime();
        let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        (ft(now).saturating_sub(ft(created))) as f64 / 10_000.0
    }
}

// ---- Démarrage -------------------------------------------------------------

fn create_window(class: PCWSTR, ex: WINDOW_EX_STYLE, proc_: WNDPROC) -> Result<HWND> {
    // SAFETY: classe enregistrée avec une procédure 'static ; fenêtres
    // détruites à la fin du processus.
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let wc = WNDCLASSW {
            lpfnWndProc: proc_,
            hInstance: hinstance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            ex,
            class,
            w!("Orbelo"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
    }
}

pub fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let (console, verbose, gpu) = (has("--console"), has("--verbose"), has("--gpu"));
    // Commande du clic droit de l'Explorateur (`--run <action> <fichier>`).
    let run_request = install::parse_run(&args);
    if console {
        // SAFETY: rattache la console du terminal parent s'il y en a une.
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    // SAFETY: appels d'initialisation de processus, effectués une seule fois
    // sur le thread principal avant toute création de fenêtre.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _mutex = CreateMutexW(None, true, w!("Local\\Orbelo.SingleInstance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Some((action, files)) = &run_request {
                shell_menu::send(action, files);
                return Ok(());
            }
            // Relancer Orbelo (menu Démarrer, raccourci) ouvre les paramètres
            // de l'instance en cours. Le journal de celle-ci n'est pas touché.
            let sink = FindWindowW(w!("Orbelo.Sink"), PCWSTR::null()).unwrap_or_default();
            if !sink.is_invalid() {
                let mut pid = 0u32;
                GetWindowThreadProcessId(sink, Some(&mut pid));
                // Ce processus vient d'être lancé par l'utilisateur : il peut
                // céder le premier plan à l'instance en cours.
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(sink), WM_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        crate::log::init(console);
        OleInitialize(None)?;
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );
        QUIT_REQUEST.store(
            RegisterWindowMessageW(&windows::core::HSTRING::from(install::QUIT_MESSAGE)),
            Ordering::Relaxed,
        );
    }
    let first_run = prefs::init();
    let s = prefs::get();
    i18n::apply(s.language);
    ACTIVATION_VK.with(|v| v.set(prefs::vk(s.activation)));

    let sink = create_window(w!("Orbelo.Sink"), WS_EX_TOOLWINDOW, Some(sink_proc))?;
    let overlay = create_window(
        w!("Orbelo.Menu"),
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        Some(overlay_proc),
    )?;
    input::register(sink)?;
    let menu_gpu = prefs::menu_gpu(gpu);
    let renderer = Renderer::new(menu_gpu)?;
    // SAFETY: objet COM in-process standard de Windows.
    let helper: Option<IDropTargetHelper> =
        unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok();
    HELPER.with(|h| *h.borrow_mut() = helper);
    let target: IDropTarget = DropTarget.into();
    // SAFETY: fenêtre de ce thread, OLE initialisé.
    unsafe { RegisterDragDrop(overlay, &target)? };
    tray::add(sink);

    APP.with(|a| {
        *a.borrow_mut() = Some(App {
            overlay,
            sink,
            renderer,
            gpu: menu_gpu,
            gpu_forced: gpu,
            verbose,
            phase: Phase::Idle,
            origin: (0, 0),
            layout: Layout::scaled(radial_core::MAX_SEGMENTS, 1.0),
            scale: 1.0,
            theme: None,
            files: Vec::new(),
            kind: FileKind::Other,
            actions: [Vec::new(), Vec::new()],
            menus: [Vec::new(), Vec::new()],
            page: Page::Convert,
            hover: None,
            switch: MK_CONTROL,
            switch_hint: "Ctrl",
            ctrl: false,
            summary: String::new(),
            click: false,
            tracking: false,
            alpha: 255,
            fade_step: 255,
            stats: Stats::default(),
        })
    });
    log!(
        "DÉMARRAGE prêt en {:.1} ms depuis la création du processus (rendu {}, version {}, {})",
        since_process_start_ms(),
        if menu_gpu {
            "Direct2D matériel"
        } else {
            "Direct2D logiciel"
        },
        env!("CARGO_PKG_VERSION"),
        if prefs::portable() {
            "version portable".to_string()
        } else {
            install::describe()
        }
    );
    log_memory("après démarrage");
    if install::shell::is_elevated() {
        // Windows bloque le glisser-déposer d'une application normale (l'Explorateur)
        // vers une application lancée en administrateur.
        log!("ATTENTION : Orbelo tourne en administrateur, le glisser depuis l'Explorateur sera bloqué par Windows");
        crate::notify::info(
            sink,
            t("Orbelo est lancé en administrateur"),
            t("Windows bloque alors le glisser-déposer depuis l'Explorateur. Quittez Orbelo puis relancez-le normalement (menu Démarrer)."),
        );
    }
    shell_menu::sync();
    if let Some((action, files)) = run_request {
        shell_menu::queue(sink, action, files);
    }
    if first_run {
        // Premier lancement : rien n'est visible au repos, on explique le geste.
        crate::notify::info(
            sink,
            t("Orbelo est prêt"),
            &tf(
                "Glissez un fichier, appuyez sur {} sans lâcher, puis relâchez sur une action.",
                &[&prefs::key_name(s.activation)],
            ),
        );
    }

    // Boucle de messages : le thread dort dans GetMessageW (0 % CPU) tant
    // qu'aucun événement n'arrive.
    let mut msg = MSG::default();
    // SAFETY: boucle de messages standard du thread propriétaire des fenêtres.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = RevokeDragDrop(overlay);
    }
    tray::remove(sink);
    if let Some(s) = APP.with(|a| a.borrow_mut().take()).map(|a| a.stats) {
        log!(
            "ARRÊT : armements={} menus ouverts={} actions={} annulations={}",
            s.arms,
            s.opens,
            s.actions,
            s.cancels
        );
    }
    HELPER.with(|h| h.borrow_mut().take());
    // SAFETY: plus aucun objet OLE n'est utilisé après ce point.
    unsafe { OleUninitialize() };
    Ok(())
}
