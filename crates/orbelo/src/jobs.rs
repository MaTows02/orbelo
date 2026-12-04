//! File d'attente des conversions, exécutées hors du thread de l'interface.
//!
//! - Aucun thread permanent : un thread de travail est créé quand une tâche
//!   arrive et se termine dès que la file est vide.
//! - Concurrence bornée (paramètre ; par défaut moitié des cœurs logiques,
//!   1 à 3) pour ne jamais saturer la machine ; priorité « inférieure à la
//!   normale » pour que les jeux et applications au premier plan gardent la main.
//! - Mode faible impact : un seul traitement, en mode d'arrière-plan Windows
//!   (priorités processeur, disque et mémoire abaissées).
//! - Mode faible consommation : threads en EcoQoS (Windows 11 les place sur
//!   les cœurs efficaces et à fréquence réduite).
//! - Options d'écriture (qualité, dossier, nommage) lues au début de chaque
//!   tâche ; historique facultatif mis à jour depuis le thread de travail.
//! - Les résultats reviennent au thread de l'interface par PostMessage.

use engines::edit::Edit;
use engines::{Action, Ctx, Report};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadInformation, SetThreadPriority, ThreadPowerThrottling,
    THREAD_MODE_BACKGROUND_BEGIN, THREAD_POWER_THROTTLING_CURRENT_VERSION,
    THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE,
    THREAD_PRIORITY_BELOW_NORMAL,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Une tâche terminée attend d'être lue (wparam/lparam inutilisés).
pub const WM_JOB_DONE: u32 = WM_APP + 3;
/// Une tâche a démarré ou avancé : lire [`progress`].
pub const WM_JOB_PROGRESS: u32 = WM_APP + 4;

/// Avancement d'une tâche en cours (pour la notification compacte).
#[derive(Clone, Debug)]
pub struct Progress {
    pub key: u64,
    pub label: &'static str,
    pub convert: bool,
    /// Nom du fichier traité s'il est seul, sinon `None`.
    pub file: Option<String>,
    pub files: usize,
    /// Unités faites / totales : fichiers, ou pages d'un PDF.
    pub done: usize,
    pub total: usize,
}

static RUNNING: Mutex<Vec<Progress>> = Mutex::new(Vec::new());
static NEXT_KEY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Tâches en cours (dans l'ordre de démarrage) et tâches en attente.
pub fn progress() -> (Vec<Progress>, usize) {
    let running = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let queued = STATE.lock().unwrap_or_else(|e| e.into_inner()).queue.len();
    (running, queued)
}

fn set_progress(key: u64, done: usize, total: usize) {
    let mut r = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = r.iter_mut().find(|p| p.key == key) {
        p.done = done;
        p.total = total.max(1);
    }
}

pub enum Job {
    /// Action du menu radial sur la sélection.
    Run { action: Action, files: Vec<PathBuf> },
    /// Édition validée dans un éditeur natif (appliquée en pleine résolution).
    Edit {
        id: &'static str,
        label: &'static str,
        path: PathBuf,
        edit: Edit,
    },
}

pub struct Done {
    pub id: &'static str,
    pub label: &'static str,
    pub inputs: usize,
    pub report: Report,
    pub ms: f64,
}

struct State {
    queue: VecDeque<Job>,
    running: usize,
}

static STATE: Mutex<State> = Mutex::new(State {
    queue: VecDeque::new(),
    running: 0,
});
static DONE: Mutex<Vec<Done>> = Mutex::new(Vec::new());
static CANCEL: AtomicBool = AtomicBool::new(false);
static SINK: AtomicIsize = AtomicIsize::new(0);

fn max_workers() -> usize {
    let n = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2);
    crate::prefs::get().worker_count(n)
}

/// Priorité et qualité de service du thread de travail courant.
fn set_thread_mode() {
    let s = crate::prefs::get();
    // SAFETY: pseudo-handle du thread courant ; structure complète et taille exacte.
    unsafe {
        let me = GetCurrentThread();
        if s.low_impact {
            let _ = SetThreadPriority(me, THREAD_MODE_BACKGROUND_BEGIN);
        } else {
            let _ = SetThreadPriority(me, THREAD_PRIORITY_BELOW_NORMAL);
        }
        if s.low_power {
            let eco = THREAD_POWER_THROTTLING_STATE {
                Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            };
            let _ = SetThreadInformation(
                me,
                ThreadPowerThrottling,
                &eco as *const _ as *const _,
                size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
            );
        }
    }
}

/// Ajoute les fichiers créés à l'historique, s'il est activé.
fn record(id: &str, report: &Report) {
    if report.outputs.is_empty() || !crate::prefs::get().history {
        return;
    }
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let entries: Vec<settings::Entry> = report
        .outputs
        .iter()
        .map(|p| settings::Entry {
            time,
            action: id.to_owned(),
            path: p.clone(),
        })
        .collect();
    // Plusieurs threads peuvent finir en même temps : écriture sérialisée.
    static HISTORY: Mutex<()> = Mutex::new(());
    let _g = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    let _ = settings::history_append(&crate::prefs::history_file(), &entries);
}

fn post(msg: u32, w: usize, l: isize) {
    let hwnd = HWND(SINK.load(Ordering::Relaxed) as *mut _);
    // SAFETY: fenêtre du thread de l'interface, vivante pendant toute la vie du processus.
    unsafe {
        let _ = PostMessageW(Some(hwnd), msg, WPARAM(w), LPARAM(l));
    }
}

/// Ajoute une tâche et démarre un thread de travail si la limite le permet.
pub fn submit(sink: HWND, job: Job) {
    SINK.store(sink.0 as isize, Ordering::Relaxed);
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if st.running == 0 && st.queue.is_empty() {
        CANCEL.store(false, Ordering::Relaxed);
    }
    st.queue.push_back(job);
    if st.running < max_workers() {
        st.running += 1;
        let spawned = std::thread::Builder::new()
            .name("orbelo-tache".into())
            .spawn(worker);
        if spawned.is_err() {
            st.running -= 1;
            log!("impossible de créer un thread de travail");
        }
    }
}

/// Demande l'annulation de toutes les tâches en cours et en attente.
pub fn cancel_all() {
    CANCEL.store(true, Ordering::Relaxed);
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let dropped = st.queue.len();
    st.queue.clear();
    log!("ANNULATION demandée ({dropped} tâche(s) en attente retirée(s))");
}

pub fn busy() -> bool {
    let st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    st.running > 0 || !st.queue.is_empty()
}

/// Récupère les tâches terminées (appelé sur WM_JOB_DONE).
pub fn take_done() -> Vec<Done> {
    std::mem::take(&mut *DONE.lock().unwrap_or_else(|e| e.into_inner()))
}

fn worker() {
    set_thread_mode();
    loop {
        let job = {
            let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
            match st.queue.pop_front() {
                Some(j) => j,
                None => {
                    // Décrément sous le même verrou que le test : aucune tâche
                    // ne peut rester orpheline dans la file.
                    st.running -= 1;
                    return;
                }
            }
        };
        let t = Instant::now();
        let key = NEXT_KEY.fetch_add(1, Ordering::Relaxed);
        let (label, convert, files): (&'static str, bool, &[PathBuf]) = match &job {
            Job::Run { action, files } => (
                action.label,
                action.category == engines::Category::Convert,
                files,
            ),
            Job::Edit { label, path, .. } => (*label, false, std::slice::from_ref(path)),
        };
        let file = (files.len() == 1)
            .then(|| {
                files[0]
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .flatten();
        RUNNING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Progress {
                key,
                label,
                convert,
                file,
                files: files.len(),
                done: 0,
                total: files.len().max(1),
            });
        post(WM_JOB_PROGRESS, 0, 0);
        let progress = |done: usize, total: usize| {
            set_progress(key, done, total);
            post(WM_JOB_PROGRESS, 0, 0);
        };
        let out = crate::prefs::output();
        let ctx = Ctx {
            cancel: &CANCEL,
            progress: &progress,
            out: &out,
        };
        let (id, label, inputs, report) = match job {
            Job::Run { action, files } => (
                action.id,
                action.label,
                files.len(),
                engines::run(action, &files, &ctx),
            ),
            Job::Edit {
                id,
                label,
                path,
                edit,
            } => (id, label, 1, engines::run_edit(&path, &edit, &out)),
        };
        record(id, &report);
        RUNNING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|p| p.key != key);
        let done = Done {
            id,
            label,
            inputs,
            report,
            ms: t.elapsed().as_secs_f64() * 1000.0,
        };
        DONE.lock().unwrap_or_else(|e| e.into_inner()).push(done);
        post(WM_JOB_DONE, 0, 0);
    }
}
