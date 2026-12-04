//! Journal local minimal : `orbelo.log` dans le dossier des données,
//! tronqué à chaque démarrage et plafonné à 1 Mo. Rien n'est écrit au repos :
//! seules les interactions produisent des lignes. Les chemins de fichiers ne
//! sont écrits qu'avec `--verbose` (données personnelles).

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

const MAX_BYTES: u64 = 1 << 20;

thread_local! {
    static SINK: RefCell<Option<(File, u64)>> = const { RefCell::new(None) };
    static CONSOLE: Cell<bool> = const { Cell::new(false) };
    static START: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub fn path() -> PathBuf {
    crate::prefs::dir().join("orbelo.log")
}

pub fn init(console: bool) {
    START.with(|s| s.set(Some(Instant::now())));
    CONSOLE.with(|c| c.set(console));
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(f) = File::create(&p) {
        SINK.with(|s| *s.borrow_mut() = Some((f, 0)));
    }
}

pub fn line(args: std::fmt::Arguments) {
    let t = START
        .with(|s| s.get())
        .map(|s| s.elapsed().as_secs_f64())
        .unwrap_or(0.0);
    let text = format!("[{t:10.3}] {args}\n");
    if CONSOLE.with(|c| c.get()) {
        eprint!("{text}");
    }
    SINK.with(|s| {
        if let Ok(mut guard) = s.try_borrow_mut() {
            if let Some((f, written)) = guard.as_mut() {
                if *written < MAX_BYTES {
                    *written += text.len() as u64;
                    let _ = f.write_all(text.as_bytes());
                }
            }
        }
    });
}

macro_rules! log {
    ($($t:tt)*) => { $crate::log::line(format_args!($($t)*)) };
}
