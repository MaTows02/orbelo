//! Langue de l'interface (français ou anglais), choisie dans les paramètres
//! ou détectée depuis la langue d'affichage de Windows. Les textes et la
//! table de traduction sont dans `settings::i18n` (code portable et testé).

use settings::i18n::{self, Lang};
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Globalization::GetUserDefaultUILanguage;

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Applique le paramètre de langue.
pub fn apply(setting: settings::Language) {
    // SAFETY: fonction sans paramètre.
    let id = unsafe { GetUserDefaultUILanguage() };
    let lang = Lang::resolve(setting, id);
    ENGLISH.store(lang == Lang::English, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if ENGLISH.load(Ordering::Relaxed) {
        Lang::English
    } else {
        Lang::French
    }
}

/// Texte traduit.
pub fn t(fr: &'static str) -> &'static str {
    i18n::tr(lang(), fr)
}

/// Texte traduit dont chaque `{}` reçoit l'argument suivant.
pub fn tf(fr: &'static str, args: &[&dyn Display]) -> String {
    i18n::fill(t(fr), args)
}

/// Message d'erreur d'un moteur, traduit.
pub fn err(msg: &str) -> String {
    i18n::tr_error(lang(), msg)
}

/// Nombre décimal à une décimale (virgule en français).
pub fn decimal(v: f64) -> String {
    let s = format!("{v:.1}");
    match lang() {
        Lang::French => s.replace('.', ","),
        Lang::English => s,
    }
}
