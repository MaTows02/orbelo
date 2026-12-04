//! Paramètres d'Orbelo : modèle, fichier texte local « clé = valeur » et
//! historique facultatif.
//!
//! - Code portable, sans appel système : testé sur toutes les plateformes.
//! - Lecture tolérante : une clé inconnue, une valeur invalide ou un fichier
//!   abîmé ne bloquent jamais le démarrage ; la valeur par défaut s'applique.
//! - Écriture atomique (fichier temporaire puis renommage) : un arrêt brutal
//!   ne laisse jamais un fichier à moitié écrit.
//! - L'historique est désactivé par défaut, limité à [`HISTORY_MAX`] entrées
//!   et effaçable ; le désactiver efface le fichier (fait par l'application).
#![forbid(unsafe_code)]

pub mod i18n;

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Taille maximale lue pour le fichier de paramètres ou l'historique.
const MAX_FILE: u64 = 256 * 1024;
/// Nombre maximal d'identifiants dans une liste (favoris, actions masquées).
const MAX_IDS: usize = 64;

/// Énumération de choix avec sa clé dans le fichier.
macro_rules! choice {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $k:literal),+ $(,)? } default $d:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$vm])* $v),+
        }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),+];
            /// Clé écrite dans le fichier.
            pub fn key(self) -> &'static str {
                match self {
                    $($name::$v => $k),+
                }
            }
            pub fn from_key(s: &str) -> Option<Self> {
                match s {
                    $($k => Some($name::$v),)+
                    _ => None,
                }
            }
        }
        impl Default for $name {
            fn default() -> Self {
                $name::$d
            }
        }
    };
}

choice!(
    /// Thème de l'interface.
    Theme { System = "system", Light = "light", Dark = "dark" } default System
);

choice!(
    /// Langue de l'interface.
    Language { System = "system", French = "fr", English = "en" } default System
);

choice!(
    /// Touche de modification (activation du menu, changement de page).
    Key { Shift = "shift", Ctrl = "ctrl", Alt = "alt" } default Shift
);

choice!(
    /// Taille du menu radial.
    MenuSize { Compact = "compact", Normal = "normal", Large = "large" } default Normal
);

choice!(
    /// Apparition du menu (fondu).
    Animation { Off = "off", Fast = "fast", Normal = "normal" } default Normal
);

choice!(
    /// Transparence du fond du menu (le texte reste opaque).
    Transparency { None = "none", Low = "low", Medium = "medium", High = "high" } default Low
);

choice!(
    /// Couleur d'accent : celle de Windows ou une couleur sobre de la palette.
    Accent {
        System = "system",
        Jade = "jade",
        Blue = "blue",
        Amber = "amber",
        Coral = "coral",
        Graphite = "graphite",
    } default System
);

choice!(
    /// Dossier des fichiers créés.
    Destination { Original = "original", Folder = "folder" } default Original
);

choice!(
    /// Nom des fichiers créés : « Photo Compressed.jpg », « Photo compressé.jpg »
    /// ou « Photo (2).jpg ».
    Naming { English = "english", French = "french", Number = "number" } default English
);

choice!(
    /// Notifications de fin de tâche.
    Notify { All = "all", Errors = "errors", Off = "off" } default All
);

choice!(
    /// Accélération matérielle Direct2D.
    Gpu { Auto = "auto", On = "on", Off = "off" } default Auto
);

choice!(
    /// Nombre de traitements simultanés.
    Workers { Auto = "auto", One = "1", Two = "2", Four = "4" } default Auto
);

choice!(
    /// Compression PNG des conversions (« Compresser » utilise toujours la maximale).
    PngLevel { Fast = "fast", Balanced = "balanced", Max = "max" } default Balanced
);

choice!(
    /// Résolution des pages d'un PDF converties en images.
    PdfDpi { Low = "96", Medium = "150", High = "300" } default Medium
);

choice!(
    /// Plus grand côté des images converties (réduction seulement).
    MaxSide { Original = "original", Uhd = "3840", Qhd = "2560", Fhd = "1920", Hd = "1280" } default Original
);

impl PdfDpi {
    pub fn dpi(self) -> u16 {
        match self {
            PdfDpi::Low => 96,
            PdfDpi::Medium => 150,
            PdfDpi::High => 300,
        }
    }
}

impl MaxSide {
    /// Plus grand côté en pixels, `None` : taille d'origine.
    pub fn pixels(self) -> Option<u32> {
        match self {
            MaxSide::Original => None,
            MaxSide::Uhd => Some(3840),
            MaxSide::Qhd => Some(2560),
            MaxSide::Fhd => Some(1920),
            MaxSide::Hd => Some(1280),
        }
    }
}

impl MenuSize {
    /// Facteur appliqué aux dimensions du menu (en plus de l'échelle DPI).
    pub fn factor(self) -> f32 {
        match self {
            MenuSize::Compact => 0.85,
            MenuSize::Normal => 1.0,
            MenuSize::Large => 1.2,
        }
    }
}

impl Animation {
    /// Pas d'opacité par image de 16 ms (`None` : affichage immédiat).
    pub fn fade_step(self) -> Option<u8> {
        match self {
            Animation::Off => None,
            Animation::Fast => Some(85),
            Animation::Normal => Some(43),
        }
    }
}

impl Transparency {
    /// Opacité du fond des segments, de 0 à 1.
    pub fn opacity(self) -> f32 {
        match self {
            Transparency::None => 1.0,
            Transparency::Low => 0.90,
            Transparency::Medium => 0.78,
            Transparency::High => 0.64,
        }
    }
}

impl Accent {
    /// Couleur sRGB, ou `None` pour suivre la couleur d'accentuation de Windows.
    pub fn rgb(self) -> Option<(u8, u8, u8)> {
        match self {
            Accent::System => None,
            Accent::Jade => Some((0x2D, 0xB3, 0x86)),
            Accent::Blue => Some((0x2F, 0x6F, 0xD6)),
            Accent::Amber => Some((0xE0, 0x9A, 0x1F)),
            Accent::Coral => Some((0xE0, 0x5D, 0x4B)),
            Accent::Graphite => Some((0x5A, 0x63, 0x70)),
        }
    }
}

impl Workers {
    /// Nombre de threads de travail pour `cores` cœurs logiques.
    pub fn count(self, cores: usize) -> usize {
        match self {
            Workers::Auto => (cores / 2).clamp(1, 3),
            Workers::One => 1,
            Workers::Two => 2,
            Workers::Four => 4,
        }
    }
}

/// Qualités JPEG proposées dans la fenêtre des paramètres.
pub const QUALITIES: &[u8] = &[75, 85, 90, 95, 100];
const QUALITY_MIN: u8 = 50;
const DEFAULT_QUALITY: u8 = 90;
/// Qualités AVIF proposées.
pub const AVIF_QUALITIES: &[u8] = &[50, 65, 75, 85, 95];
const DEFAULT_AVIF_QUALITY: u8 = 75;

/// Tous les paramètres.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Theme,
    pub language: Language,
    pub accent: Accent,
    pub menu_size: MenuSize,
    pub transparency: Transparency,
    pub animation: Animation,
    /// Touche qui ouvre le menu pendant un glisser.
    pub activation: Key,
    /// Un appui seul sur la touche d'activation ouvre le menu sur les fichiers
    /// sélectionnés dans l'Explorateur (ou sur le Bureau).
    pub selection_menu: bool,
    /// Sous-menu « Orbelo » dans le clic droit de l'Explorateur.
    pub context_menu: bool,
    /// Windows 11 : menu complet du clic droit (avec Orbelo) au lieu du menu court.
    pub classic_menu: bool,
    /// Touche qui bascule Convertir / Modifier ; toujours différente de `activation`.
    pub switch_page: Key,
    /// Actions jamais proposées (identifiants du registre des moteurs).
    pub hidden: BTreeSet<String>,
    /// Actions placées en tête de leur page, dans cet ordre.
    pub favorites: Vec<String>,
    /// Qualité JPEG des conversions et des éditions (50 à 100).
    pub jpeg_quality: u8,
    pub png: PngLevel,
    /// Qualité AVIF (30 à 100).
    pub avif_quality: u8,
    pub pdf_dpi: PdfDpi,
    pub max_side: MaxSide,
    pub destination: Destination,
    /// Dossier choisi, conservé même quand `destination` revient à l'original.
    pub folder: Option<PathBuf>,
    pub naming: Naming,
    pub notifications: Notify,
    pub history: bool,
    pub gpu: Gpu,
    pub workers: Workers,
    /// Mode faible consommation : traitements en EcoQoS, menu sans animation.
    pub low_power: bool,
    /// Mode faible impact : un seul traitement à la fois, priorité d'arrière-plan.
    pub low_impact: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Theme::System,
            language: Language::System,
            accent: Accent::System,
            menu_size: MenuSize::Normal,
            transparency: Transparency::Low,
            animation: Animation::Normal,
            activation: Key::Shift,
            selection_menu: true,
            context_menu: true,
            classic_menu: false,
            switch_page: Key::Ctrl,
            hidden: BTreeSet::new(),
            favorites: Vec::new(),
            jpeg_quality: DEFAULT_QUALITY,
            png: PngLevel::Balanced,
            avif_quality: DEFAULT_AVIF_QUALITY,
            pdf_dpi: PdfDpi::Medium,
            max_side: MaxSide::Original,
            destination: Destination::Original,
            folder: None,
            naming: Naming::English,
            notifications: Notify::All,
            history: false,
            gpu: Gpu::Auto,
            workers: Workers::Auto,
            low_power: false,
            low_impact: false,
        }
    }
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" | "1" | "oui" => Some(true),
        "off" | "false" | "no" | "0" | "non" => Some(false),
        _ => None,
    }
}

fn on_off(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

/// Identifiant d'action plausible (« to.png », « edit.crop »).
fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

fn parse_ids(v: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in v.split(',').map(str::trim).filter(|s| valid_id(s)) {
        if !out.iter().any(|o| o == id) && out.len() < MAX_IDS {
            out.push(id.to_owned());
        }
    }
    out
}

impl Settings {
    /// Lit le texte d'un fichier de paramètres. Ne échoue jamais : ce qui est
    /// illisible garde sa valeur par défaut.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            let lower = v.to_ascii_lowercase();
            let v_key = lower.as_str();
            match k {
                "theme" => s.theme = Theme::from_key(v_key).unwrap_or(s.theme),
                "language" => s.language = Language::from_key(v_key).unwrap_or(s.language),
                "accent" => s.accent = Accent::from_key(v_key).unwrap_or(s.accent),
                "menu_size" => s.menu_size = MenuSize::from_key(v_key).unwrap_or(s.menu_size),
                "transparency" => {
                    s.transparency = Transparency::from_key(v_key).unwrap_or(s.transparency)
                }
                "animation" => s.animation = Animation::from_key(v_key).unwrap_or(s.animation),
                "activation" => s.activation = Key::from_key(v_key).unwrap_or(s.activation),
                "switch_page" => s.switch_page = Key::from_key(v_key).unwrap_or(s.switch_page),
                "hidden" => s.hidden = parse_ids(v).into_iter().collect(),
                "favorites" => s.favorites = parse_ids(v),
                "jpeg_quality" => {
                    if let Ok(q) = v.parse::<u32>() {
                        s.jpeg_quality = q.clamp(QUALITY_MIN as u32, 100) as u8;
                    }
                }
                "selection_menu" => s.selection_menu = parse_bool(v).unwrap_or(s.selection_menu),
                "context_menu" => s.context_menu = parse_bool(v).unwrap_or(s.context_menu),
                "classic_menu" => s.classic_menu = parse_bool(v).unwrap_or(s.classic_menu),
                "png_compression" => s.png = PngLevel::from_key(v_key).unwrap_or(s.png),
                "avif_quality" => {
                    if let Ok(q) = v.parse::<u32>() {
                        s.avif_quality = q.clamp(30, 100) as u8;
                    }
                }
                "pdf_dpi" => s.pdf_dpi = PdfDpi::from_key(v_key).unwrap_or(s.pdf_dpi),
                "max_side" => s.max_side = MaxSide::from_key(v_key).unwrap_or(s.max_side),
                "destination" => {
                    s.destination = Destination::from_key(v_key).unwrap_or(s.destination)
                }
                "folder" => s.folder = (!v.is_empty()).then(|| PathBuf::from(v)),
                "naming" => s.naming = Naming::from_key(v_key).unwrap_or(s.naming),
                "notifications" => {
                    s.notifications = Notify::from_key(v_key).unwrap_or(s.notifications)
                }
                "history" => s.history = parse_bool(v).unwrap_or(s.history),
                "gpu" => s.gpu = Gpu::from_key(v_key).unwrap_or(s.gpu),
                "workers" => s.workers = Workers::from_key(v_key).unwrap_or(s.workers),
                "low_power" => s.low_power = parse_bool(v).unwrap_or(s.low_power),
                "low_impact" => s.low_impact = parse_bool(v).unwrap_or(s.low_impact),
                _ => {}
            }
        }
        s.normalize();
        s
    }

    /// Rétablit les invariants (touches distinctes, favoris non masqués).
    fn normalize(&mut self) {
        if self.switch_page == self.activation {
            self.switch_page = Self::other_key(self.activation);
        }
        let hidden = &self.hidden;
        self.favorites.retain(|f| !hidden.contains(f));
        self.jpeg_quality = self.jpeg_quality.clamp(QUALITY_MIN, 100);
        self.avif_quality = self.avif_quality.clamp(30, 100);
    }

    fn other_key(k: Key) -> Key {
        [Key::Ctrl, Key::Shift, Key::Alt]
            .into_iter()
            .find(|&o| o != k)
            .unwrap_or(Key::Ctrl)
    }

    /// Change la touche d'activation ; si elle servait à changer de page,
    /// le changement de page prend une autre touche.
    pub fn set_activation(&mut self, k: Key) {
        self.activation = k;
        self.normalize();
    }

    /// Change la touche de changement de page (refusé si c'est la touche d'activation).
    pub fn set_switch_page(&mut self, k: Key) -> bool {
        if k == self.activation {
            return false;
        }
        self.switch_page = k;
        true
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden.contains(id)
    }

    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites.iter().any(|f| f == id)
    }

    /// Masque ou réaffiche une action. Une action masquée n'est plus favorite.
    pub fn toggle_hidden(&mut self, id: &str) {
        if !valid_id(id) {
            return;
        }
        if !self.hidden.remove(id) && self.hidden.len() < MAX_IDS {
            self.hidden.insert(id.to_owned());
            self.favorites.retain(|f| f != id);
        }
    }

    /// Ajoute ou retire une favorite (ajoutée en dernier). Une favorite est visible.
    pub fn toggle_favorite(&mut self, id: &str) {
        if !valid_id(id) {
            return;
        }
        if let Some(i) = self.favorites.iter().position(|f| f == id) {
            self.favorites.remove(i);
        } else if self.favorites.len() < MAX_IDS {
            self.favorites.push(id.to_owned());
            self.hidden.remove(id);
        }
    }

    /// Dossier de sortie effectif (`None` : à côté de l'original).
    pub fn output_folder(&self) -> Option<&Path> {
        match self.destination {
            Destination::Folder => self.folder.as_deref(),
            Destination::Original => None,
        }
    }

    /// Nombre de traitements simultanés effectif.
    pub fn worker_count(&self, cores: usize) -> usize {
        if self.low_impact {
            1
        } else {
            self.workers.count(cores)
        }
    }

    /// Pas du fondu effectif (le mode faible consommation le supprime).
    pub fn fade_step(&self) -> Option<u8> {
        if self.low_power {
            None
        } else {
            self.animation.fade_step()
        }
    }

    /// Texte du fichier, commenté, lisible et modifiable à la main.
    pub fn to_text(&self) -> String {
        let ids = |v: &mut dyn Iterator<Item = &String>| {
            v.map(String::as_str).collect::<Vec<_>>().join(", ")
        };
        let folder = self
            .folder
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!(
            "# Paramètres d'Orbelo. Fichier local, modifiable à la main ;\n\
             # une valeur invalide est ignorée et remplacée par sa valeur par défaut.\n\
             \n\
             # Apparence\n\
             theme = {}\n\
             language = {}\n\
             accent = {}\n\
             menu_size = {}\n\
             transparency = {}\n\
             animation = {}\n\
             \n\
             # Touches (shift, ctrl, alt), toujours différentes\n\
             activation = {}\n\
             switch_page = {}\n\
             \n\
             # Appui seul sur la touche d'activation dans l'Explorateur (on, off)\n\
             selection_menu = {}\n\
             # Sous-menu Orbelo du clic droit de l'Explorateur (on, off)\n\
             context_menu = {}\n\
             # Windows 11 : menu complet du clic droit, sans « Afficher plus d'options » (on, off)\n\
             classic_menu = {}\n\
             \n\
             # Actions (identifiants séparés par des virgules)\n\
             hidden = {}\n\
             favorites = {}\n\
             \n\
             # Fichiers\n\
             jpeg_quality = {}\n\
             # fast, balanced, max\n\
             png_compression = {}\n\
             avif_quality = {}\n\
             # 96, 150, 300\n\
             pdf_dpi = {}\n\
             # original, 3840, 2560, 1920, 1280\n\
             max_side = {}\n\
             destination = {}\n\
             folder = {}\n\
             naming = {}\n\
             notifications = {}\n\
             history = {}\n\
             \n\
             # Système\n\
             gpu = {}\n\
             workers = {}\n\
             low_power = {}\n\
             low_impact = {}\n",
            self.theme.key(),
            self.language.key(),
            self.accent.key(),
            self.menu_size.key(),
            self.transparency.key(),
            self.animation.key(),
            self.activation.key(),
            self.switch_page.key(),
            on_off(self.selection_menu),
            on_off(self.context_menu),
            on_off(self.classic_menu),
            ids(&mut self.hidden.iter()),
            ids(&mut self.favorites.iter()),
            self.jpeg_quality,
            self.png.key(),
            self.avif_quality,
            self.pdf_dpi.key(),
            self.max_side.key(),
            self.destination.key(),
            folder,
            self.naming.key(),
            self.notifications.key(),
            on_off(self.history),
            self.gpu.key(),
            self.workers.key(),
            on_off(self.low_power),
            on_off(self.low_impact),
        )
    }

    /// Charge le fichier ; absent ou illisible : paramètres par défaut.
    pub fn load(path: &Path) -> Settings {
        read_small(path)
            .map(|t| Settings::parse(&t))
            .unwrap_or_default()
    }

    /// Enregistre de façon atomique (crée le dossier si besoin).
    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_atomic(path, self.to_text().as_bytes())
    }
}

fn read_small(path: &Path) -> io::Result<String> {
    let meta = std::fs::metadata(path)?;
    if meta.len() > MAX_FILE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "fichier trop grand",
        ));
    }
    let bytes = std::fs::read(path)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

static TMP: AtomicU32 = AtomicU32::new(0);

/// Écrit `data` dans un temporaire du même dossier puis le renomme : le
/// fichier visible est toujours complet (ancienne ou nouvelle version).
fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let n = TMP.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".orbelo-{}-{n}.tmp", std::process::id()));
    let r = (|| {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

// ---- Historique -----------------------------------------------------------------

/// Nombre maximal d'entrées conservées.
pub const HISTORY_MAX: usize = 100;

/// Un fichier créé par Orbelo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Secondes depuis 1970 (UTC).
    pub time: u64,
    /// Identifiant de l'action (« to.png »).
    pub action: String,
    pub path: PathBuf,
}

impl Entry {
    fn line(&self) -> Option<String> {
        let p = self.path.to_str()?;
        let clean = |s: &str| !s.is_empty() && !s.contains(['\t', '\n', '\r']);
        (clean(p) && valid_id(&self.action))
            .then(|| format!("{}\t{}\t{}", self.time, self.action, p))
    }

    fn from_line(l: &str) -> Option<Entry> {
        let mut it = l.splitn(3, '\t');
        let time = it.next()?.parse().ok()?;
        let action = it.next().filter(|a| valid_id(a))?.to_owned();
        let path = it.next().filter(|p| !p.is_empty())?;
        Some(Entry {
            time,
            action,
            path: PathBuf::from(path),
        })
    }
}

/// Entrées de l'historique, de la plus ancienne à la plus récente.
pub fn history_read(path: &Path) -> Vec<Entry> {
    read_small(path)
        .map(|t| t.lines().filter_map(Entry::from_line).collect())
        .unwrap_or_default()
}

/// Ajoute des entrées et ne garde que les [`HISTORY_MAX`] plus récentes.
pub fn history_append(path: &Path, new: &[Entry]) -> io::Result<()> {
    let lines: Vec<String> = history_read(path)
        .iter()
        .chain(new)
        .filter_map(Entry::line)
        .collect();
    let skip = lines.len().saturating_sub(HISTORY_MAX);
    let text: String = lines[skip..].iter().map(|l| format!("{l}\n")).collect();
    write_atomic(path, text.as_bytes())
}

/// Efface l'historique (sans erreur s'il n'existe pas).
pub fn history_clear(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "orbelo-settings-{name}-{}-{}",
            std::process::id(),
            TMP.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn aller_retour() {
        let d = Settings::default();
        assert_eq!(Settings::parse(&d.to_text()), d);
        let mut s = Settings {
            theme: Theme::Dark,
            language: Language::English,
            accent: Accent::Coral,
            menu_size: MenuSize::Large,
            transparency: Transparency::High,
            animation: Animation::Off,
            jpeg_quality: 95,
            selection_menu: false,
            context_menu: false,
            classic_menu: true,
            png: PngLevel::Max,
            avif_quality: 85,
            pdf_dpi: PdfDpi::High,
            max_side: MaxSide::Fhd,
            destination: Destination::Folder,
            folder: Some(PathBuf::from(r"C:\Users\Moi\Images = sorties")),
            naming: Naming::French,
            notifications: Notify::Errors,
            history: true,
            gpu: Gpu::Off,
            workers: Workers::Two,
            low_power: true,
            low_impact: true,
            ..Settings::default()
        };
        s.set_activation(Key::Alt);
        s.set_switch_page(Key::Shift);
        s.toggle_hidden("to.bmp");
        s.toggle_favorite("to.png");
        s.toggle_favorite("edit.crop");
        let back = Settings::parse(&s.to_text());
        assert_eq!(back, s);
        assert_eq!(back.favorites, vec!["to.png", "edit.crop"]);
        assert_eq!(
            back.output_folder(),
            Some(Path::new(r"C:\Users\Moi\Images = sorties"))
        );
    }

    #[test]
    fn lecture_tolerante() {
        let s = Settings::parse(
            "\u{feff}# commentaire\r\n\
             ; autre commentaire\r\n\
             theme = DARK\r\n\
             accent = violet-electrique\r\n\
             inconnue = 3\r\n\
             ligne sans egal\r\n\
             jpeg_quality = 12\r\n\
             history = oui\r\n\
             workers = 16\r\n\
             hidden = to.gif, , ../../x, to.gif, edit.strip\r\n\
             favorites = edit.strip, to.png\r\n",
        );
        assert_eq!(s.theme, Theme::Dark);
        assert_eq!(s.accent, Accent::System, "valeur inconnue : défaut");
        assert_eq!(s.jpeg_quality, 50, "qualité bornée");
        assert!(s.history);
        assert_eq!(s.workers, Workers::Auto);
        assert_eq!(
            s.hidden.iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["edit.strip", "to.gif"],
            "doublons et identifiants invalides écartés"
        );
        assert_eq!(
            s.favorites,
            vec!["to.png"],
            "une action masquée n'est pas favorite"
        );
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("jpeg_quality = 400").jpeg_quality, 100);
    }

    #[test]
    fn touches_toujours_distinctes() {
        let s = Settings::parse("activation = ctrl\nswitch_page = ctrl\n");
        assert_eq!(s.activation, Key::Ctrl);
        assert_ne!(s.switch_page, Key::Ctrl);
        let mut s = Settings::default();
        assert!(!s.set_switch_page(Key::Shift), "Maj active déjà le menu");
        s.set_activation(Key::Ctrl);
        assert_eq!(s.switch_page, Key::Shift);
        assert!(s.set_switch_page(Key::Alt));
    }

    #[test]
    fn favoris_et_masquage() {
        let mut s = Settings::default();
        s.toggle_favorite("to.png");
        s.toggle_hidden("to.png");
        assert!(s.is_hidden("to.png") && !s.is_favorite("to.png"));
        s.toggle_favorite("to.png");
        assert!(!s.is_hidden("to.png") && s.is_favorite("to.png"));
        s.toggle_favorite("to.png");
        assert!(!s.is_favorite("to.png"));
        s.toggle_hidden("pas valide !");
        assert!(s.hidden.is_empty());
    }

    #[test]
    fn effectifs() {
        let mut s = Settings::default();
        assert_eq!(s.worker_count(8), 3);
        assert_eq!(s.worker_count(1), 1);
        s.low_impact = true;
        assert_eq!(s.worker_count(8), 1);
        assert_eq!(s.fade_step(), Some(43));
        s.low_power = true;
        assert_eq!(s.fade_step(), None);
        s.folder = Some(PathBuf::from("D:/sorties"));
        assert_eq!(
            s.output_folder(),
            None,
            "destination : à côté de l'original"
        );
        s.destination = Destination::Folder;
        assert_eq!(s.output_folder(), Some(Path::new("D:/sorties")));
    }

    #[test]
    fn enregistrement_atomique() {
        let dir = temp_dir("save");
        let path = dir.join("sous-dossier").join("settings.ini");
        assert_eq!(Settings::load(&path), Settings::default(), "fichier absent");
        let mut s = Settings {
            theme: Theme::Light,
            ..Settings::default()
        };
        s.save(&path).unwrap();
        s.theme = Theme::Dark;
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).theme, Theme::Dark, "remplacement");
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1, "aucun temporaire restant : {names:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn historique_limite_et_effacable() {
        let dir = temp_dir("history");
        let path = dir.join("history.txt");
        assert!(history_read(&path).is_empty());
        let e = |i: u64| Entry {
            time: 1_700_000_000 + i,
            action: "to.png".into(),
            path: PathBuf::from(format!(r"C:\Images\photo {i}.png")),
        };
        let batch: Vec<Entry> = (0..(HISTORY_MAX as u64 + 20)).map(e).collect();
        history_append(&path, &batch[..10]).unwrap();
        history_append(&path, &batch[10..]).unwrap();
        let read = history_read(&path);
        assert_eq!(read.len(), HISTORY_MAX);
        assert_eq!(read.last(), batch.last(), "les plus récentes sont gardées");
        assert_eq!(read[0], batch[20]);
        // Une entrée impossible à relire n'est pas écrite.
        let bad = Entry {
            path: PathBuf::from("a\tb"),
            ..e(0)
        };
        history_append(&path, &[bad]).unwrap();
        assert_eq!(history_read(&path).len(), HISTORY_MAX);
        history_clear(&path).unwrap();
        history_clear(&path).unwrap();
        assert!(history_read(&path).is_empty() && !path.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
