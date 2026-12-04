//! Langues de l'interface : le français est la langue source (les textes du
//! code servent de clés), l'anglais est une table de traduction.
//!
//! Un test parcourt les sources de l'application et vérifie que chaque texte
//! passé à `t(…)` ou `tf(…)` a sa traduction : aucun texte ne peut rester en
//! français dans l'interface anglaise sans faire échouer les tests.

use crate::Language;
use std::fmt::Display;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    French,
    English,
}

impl Lang {
    /// Langue d'interface Windows (LANGID) : français si la langue principale
    /// est le français (LANG_FRENCH = 0x0C), anglais sinon.
    pub fn from_langid(id: u16) -> Lang {
        if id & 0x3FF == 0x0C {
            Lang::French
        } else {
            Lang::English
        }
    }

    /// Langue effective selon le paramètre et la langue du système.
    pub fn resolve(setting: Language, system_langid: u16) -> Lang {
        match setting {
            Language::French => Lang::French,
            Language::English => Lang::English,
            Language::System => Lang::from_langid(system_langid),
        }
    }

    /// Étiquette de langue pour DirectWrite.
    pub fn locale(self) -> &'static str {
        match self {
            Lang::French => "fr-fr",
            Lang::English => "en-us",
        }
    }
}

/// Texte dans la langue demandée (le texte français s'il manque une traduction).
pub fn tr(lang: Lang, fr: &'static str) -> &'static str {
    match lang {
        Lang::French => fr,
        Lang::English => english(fr).unwrap_or(fr),
    }
}

/// Remplace chaque `{}` du modèle par l'argument suivant.
pub fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut args = args.iter();
    let mut rest = template;
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        match args.next() {
            Some(a) => out.push_str(&a.to_string()),
            None => out.push_str("{}"),
        }
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

/// Message d'erreur d'un moteur : texte exact, ou « préfixe : détail » dont
/// seul le préfixe est traduit (le détail vient d'une bibliothèque).
pub fn tr_error(lang: Lang, msg: &str) -> String {
    if lang == Lang::French {
        return msg.to_owned();
    }
    if let Some(en) = english(msg) {
        return en.to_owned();
    }
    if let Some((head, detail)) = msg.split_once(" : ") {
        if let Some(en) = english(head) {
            return format!("{en}: {detail}");
        }
    }
    msg.to_owned()
}

/// Table français → anglais.
pub fn english(fr: &str) -> Option<&'static str> {
    Some(match fr {
        // ---- Général ----
        "Maj" => "Shift",
        "Orbelo — glisser un fichier puis Maj" => "Orbelo — drag a file, then press Shift",
        "Orbelo — glisser un fichier puis {}" => "Orbelo — drag a file, then press {}",
        "Orbelo — traitement {}/{}…" => "Orbelo — processing {}/{}…",
        "Convertir" => "Convert",
        "Modifier" => "Edit",
        "{} fichiers" => "{} files",
        "Vidéo" => "Video",
        "Dossier" => "Folder",
        "Fichier" => "File",
        "Mixte" => "Mixed",
        // ---- Menu de la zone de notification ----
        "Paramètres…" => "Settings…",
        "Fichiers récents" => "Recent files",
        "Annuler les tâches en cours" => "Cancel running tasks",
        "Ouvrir le journal" => "Open log",
        "Quitter" => "Quit",
        // ---- Actions (registre des moteurs) ----
        "Texte" => "Text",
        "Recadrer" => "Crop",
        "Arrière-plan" => "Background",
        "Annoter" => "Annotate",
        "Redimensionner" => "Resize",
        "Anonymiser" => "Redact",
        "Compresser" => "Compress",
        "Pivoter" => "Rotate",
        "Sans métadonnées" => "Strip metadata",
        // ---- Notifications ----
        "Orbelo — annulé" => "Orbelo — cancelled",
        "{} fichier(s) créé(s) avant l'annulation." => "{} file(s) created before cancelling.",
        "Orbelo — échec" => "Orbelo — failed",
        " (et {} autre(s) échec(s))" => " (and {} other failure(s))",
        "{} fichier(s) créé(s)." => "{} file(s) created.",
        "Orbelo — rien à faire" => "Orbelo — nothing to do",
        "aucun résultat" => "no result",
        "Orbelo — compressé" => "Orbelo — compressed",
        "Orbelo — image recadrée" => "Orbelo — image cropped",
        "Orbelo — arrière-plan ajouté" => "Orbelo — background added",
        "Orbelo — image pivotée" => "Orbelo — image rotated",
        "Orbelo — métadonnées retirées" => "Orbelo — metadata removed",
        "Orbelo — image annotée" => "Orbelo — image annotated",
        "Orbelo — image redimensionnée" => "Orbelo — image resized",
        "Orbelo — image anonymisée" => "Orbelo — image redacted",
        "Orbelo — {} créé" => "Orbelo — {} created",
        "{} fichiers créés" => "{} files created",
        "{} ignoré(s) : déjà optimisé(s)" => "{} skipped: already optimized",
        "octets" => "bytes",
        "Ko" => "KB",
        "Mo" => "MB",
        "Go" => "GB",
        "Orbelo est prêt" => "Orbelo is ready",
        "Glissez un fichier, appuyez sur {} sans lâcher, puis relâchez sur une action." => {
            "Drag a file, press {} while holding it, then release on an action."
        }
        // ---- Fenêtre des paramètres ----
        "Paramètres d'Orbelo" => "Orbelo Settings",
        "Paramètres" => "Settings",
        "Général" => "General",
        "Menu radial" => "Radial menu",
        "Actions" => "Actions",
        "Fichiers" => "Files",
        "Performances" => "Performance",
        "Système" => "System",
        "Clair" => "Light",
        "Sombre" => "Dark",
        "Jade" => "Jade",
        "Bleu" => "Blue",
        "Ambre" => "Amber",
        "Corail" => "Coral",
        "Graphite" => "Graphite",
        "Compact" => "Compact",
        "Normal" => "Normal",
        "Grand" => "Large",
        "Aucune" => "None",
        "Légère" => "Light",
        "Moyenne" => "Medium",
        "Forte" => "Strong",
        "Rapide" => "Fast",
        "Équilibrée" => "Balanced",
        "Maximale" => "Maximum",
        "Originale" => "Original",
        "Orbelo est lancé en administrateur" => "Orbelo is running as administrator",
        "Windows bloque alors le glisser-déposer depuis l'Explorateur. Quittez Orbelo puis relancez-le normalement (menu Démarrer)." => {
            "Windows then blocks drag and drop from File Explorer. Quit Orbelo and start it again normally (Start menu)."
        }
        "Menu sur la sélection" => "Menu on selection",
        "Clic droit de l'Explorateur" => "File Explorer right-click",
        "Ajoute un sous-menu « Orbelo » avec toutes les actions. Sous Windows 11, sans l'option ci-dessous, il se trouve dans « Afficher d'autres options » (ou Maj + clic droit)." => {
            "Adds an “Orbelo” submenu with every action. On Windows 11, without the option below, it is under “Show more options” (or Shift + right-click)."
        }
        "Orbelo dans le menu court de Windows 11" => "Orbelo in the Windows 11 compact menu",
        "Orbelo dans le menu court du clic droit (accord administrateur)" => {
            "Orbelo in the compact right-click menu (administrator approval)"
        }
        "Ajout au menu du clic droit de Windows 11 : acceptez la demande de Windows…" => {
            "Adding to the Windows 11 right-click menu: accept the Windows prompt…"
        }
        "Menu court de Windows 11 non ajouté (accord refusé) : activez-le plus tard dans les paramètres d'Orbelo." => {
            "Windows 11 compact menu not added (approval declined): turn it on later in Orbelo's settings."
        }
        "Menu court de Windows 11 non ajouté : {}. Orbelo reste dans « Afficher d'autres options »." => {
            "Windows 11 compact menu not added: {}. Orbelo stays under “Show more options”."
        }
        "Ajoute Orbelo directement au menu du clic droit de Windows 11, sans passer par « Afficher d'autres options ». Windows demande une fois l'accord administrateur." => {
            "Adds Orbelo straight to the Windows 11 right-click menu, without going through “Show more options”. Windows asks once for administrator approval."
        }
        "En cours… Windows demande l'accord administrateur." => "In progress… Windows is asking for administrator approval.",
        "Orbelo est dans le menu du clic droit" => "Orbelo is in the right-click menu",
        "Faites un clic droit sur un fichier : Orbelo apparaît directement dans le menu de Windows 11." => {
            "Right-click a file: Orbelo now appears directly in the Windows 11 menu."
        }
        "Orbelo est retiré du menu court" => "Orbelo removed from the compact menu",
        "Le sous-menu Orbelo reste disponible dans « Afficher d'autres options »." => {
            "The Orbelo submenu is still available under “Show more options”."
        }
        "Menu court de Windows 11 inchangé" => "Windows 11 compact menu unchanged",
        "L'accord administrateur a été refusé. Vous pouvez réessayer depuis les paramètres d'Orbelo." => {
            "Administrator approval was declined. You can try again from Orbelo's settings."
        }
        "Menu court de Windows 11 : échec" => "Windows 11 compact menu: failed",
        "Windows a refusé l'opération. Le détail est dans le journal d'Orbelo ; le sous-menu reste disponible dans « Afficher d'autres options »." => {
            "Windows refused the operation. Details are in Orbelo's log; the submenu is still available under “Show more options”."
        }
        "Compression PNG" => "PNG compression",
        "Maximale : fichiers plus petits, conversion plus lente. « Compresser » utilise toujours la maximale." => {
            "Maximum: smaller files, slower conversion. “Compress” always uses maximum."
        }
        "Qualité AVIF" => "AVIF quality",
        "Plus la valeur est basse, plus le fichier est léger." => "The lower the value, the smaller the file.",
        "Résolution des pages PDF" => "PDF page resolution",
        "PDF converti en JPG ou PNG : 150 ppp pour l'écran, 300 ppp pour l'impression." => {
            "PDF converted to JPG or PNG: 150 dpi for screens, 300 dpi for printing."
        }
        "Taille maximale des images converties" => "Maximum size of converted images",
        "Réduit les images plus grandes (le plus grand côté) ; une image plus petite n'est jamais agrandie." => {
            "Shrinks larger images (longest side); a smaller image is never enlarged."
        }
        "Sélectionnez des fichiers dans l'Explorateur ou sur le Bureau, puis appuyez sur {} seul : le menu s'ouvre et l'action se choisit d'un clic." => {
            "Select files in File Explorer or on the desktop, then press {} on its own: the menu opens and you pick the action with a click."
        }
        "Convertir en" => "Convert to",
        "Rien à proposer pour ce fichier" => "Nothing to offer for this file",
        "Aucune action commune à tous ces fichiers. Essayez avec moins de fichiers ou un seul type." => {
            "No action is common to all these files. Try fewer files or a single type."
        }
        "Format non pris en charge : {}. Orbelo traite les images (JPG, PNG, WebP, TIFF, BMP, GIF, ICO), le SVG, le PDF et le TXT." => {
            "Unsupported format: {}. Orbelo handles images (JPG, PNG, WebP, TIFF, BMP, GIF, ICO), SVG, PDF and TXT."
        }
        "Cette action n'est pas possible pour tous les fichiers sélectionnés." => {
            "This action is not possible for all the selected files."
        }
        "Normale" => "Normal",
        "À côté de l'original" => "Next to the original",
        "Dossier choisi" => "Chosen folder",
        "Toutes" => "All",
        "Erreurs seulement" => "Errors only",
        "Activée" => "On",
        "Désactivée" => "Off",
        "Activé" => "On",
        "Désactivé" => "Off",
        "Version {}" => "Version {}",
        "100 % hors ligne" => "100% offline",
        "Aucune donnée envoyée" => "No data sent",
        "Langue" => "Language",
        "« Système » suit la langue d'affichage de Windows." => {
            "“System” follows the Windows display language."
        }
        "Thème" => "Theme",
        "Menu radial, éditeurs et fenêtres d'Orbelo." => "Radial menu, editors and Orbelo windows.",
        "Couleur d'accent" => "Accent color",
        "Segment survolé, boutons et sélections." => "Hovered segment, buttons and selections.",
        "Démarrer avec Windows" => "Start with Windows",
        "Orbelo se lance à l'ouverture de session, sans fenêtre." => {
            "Orbelo starts when you sign in, without any window."
        }
        "Touche d'activation" => "Activation key",
        "Pendant le glisser d'un fichier, appuyer sur {} ouvre le menu sous le curseur." => {
            "While dragging a file, pressing {} opens the menu under the pointer."
        }
        "Changer de page" => "Switch page",
        "Bascule entre Convertir et Modifier, menu ouvert." => {
            "Switches between Convert and Edit while the menu is open."
        }
        "Taille du menu" => "Menu size",
        "Transparence du fond" => "Background transparency",
        "Le texte et les icônes restent opaques." => "Text and icons stay opaque.",
        "Animation d'ouverture" => "Opening animation",
        "Fondu d'apparition du menu. Désactivée en mode faible consommation." => {
            "Menu fade-in. Turned off in low power mode."
        }
        "Qualité JPEG" => "JPEG quality",
        "Conversions et éditions en JPEG. « Compresser » garde sa propre qualité (80)." => {
            "JPEG conversions and edits. “Compress” keeps its own quality (80)."
        }
        "Aucun dossier choisi" => "No folder chosen",
        "Dossier de destination" => "Destination folder",
        "Un dossier choisi qui n'existe plus est ignoré." => {
            "A chosen folder that no longer exists is ignored."
        }
        "Choisir…" => "Choose…",
        "Dossier des fichiers créés" => "Folder for created files",
        "Nom des fichiers créés" => "Name of created files",
        "Un fichier existant n'est jamais remplacé : « (2) » est ajouté si le nom est pris." => {
            "An existing file is never replaced: “(2)” is added if the name is taken."
        }
        "Notifications" => "Notifications",
        "Fin de conversion ou d'édition." => "When a conversion or edit finishes.",
        "Historique vide." => "History is empty.",
        "{} fichier(s) dans l'historique." => "{} file(s) in history.",
        "Historique" => "History",
        "Garde les 100 derniers fichiers créés (menu « Fichiers récents »). Le désactiver l'efface." => {
            "Keeps the last 100 created files (“Recent files” menu). Turning it off erases it."
        }
        "Effacer" => "Clear",
        "Accélération matérielle" => "Hardware acceleration",
        "Auto : menu en rendu logiciel, éditeurs sur le GPU. Désactivée : tout en logiciel." => {
            "Auto: software-rendered menu, editors on the GPU. Off: everything in software."
        }
        "Traitements simultanés" => "Simultaneous tasks",
        "Auto : la moitié des cœurs du processeur, de 1 à 3." => {
            "Auto: half of the processor cores, from 1 to 3."
        }
        "Mode faible consommation" => "Low power mode",
        "Traitements en mode économie d'énergie (EcoQoS), menu sans animation." => {
            "Tasks in power-saving mode (EcoQoS), menu without animation."
        }
        "Mode faible impact" => "Low impact mode",
        "Un traitement à la fois, en priorité d'arrière-plan (processeur et disque)." => {
            "One task at a time, at background priority (processor and disk)."
        }
        "Données locales" => "Local data",
        "Paramètres, historique et journal, dans {}. Rien n'est envoyé sur Internet." => {
            "Settings, history and log, in {}. Nothing is sent over the Internet."
        }
        "Ouvrir le dossier" => "Open folder",
        "Rétablir" => "Reset",
        "Étoile : action placée en tête de sa page. Interrupteur : action proposée ou masquée. Une page affiche au plus 8 actions." => {
            "Star: action placed first on its page. Switch: action offered or hidden. A page shows at most 8 actions."
        }
        // ---- Éditeurs ----
        "Libre" => "Free",
        "Tout effacer" => "Clear all",
        "Réinitialiser" => "Reset",
        "Annuler" => "Cancel",
        "Fermer" => "Close",
        "Exporter PNG" => "Export PNG",
        "Enregistrer" => "Save",
        "Dégradé" => "Gradient",
        "Proportions liées" => "Keep proportions",
        "Marges" => "Padding",
        "Coins arrondis" => "Rounded corners",
        "Ombre" => "Shadow",
        "Fond" => "Background",
        "Format" => "Format",
        "erreur interne du décodeur (fichier malformé ?)" => {
            "internal decoder error (malformed file?)"
        }
        "impossible de démarrer le chargement" => "unable to start loading",
        "Chargement de l'aperçu…" => "Loading preview…",
        "Impossible d'ouvrir l'image : {}" => "Unable to open the image: {}",
        "Flèche" => "Arrow",
        "Cadre" => "Frame",
        "Surligner" => "Highlight",
        "Crayon" => "Pen",
        "Numéro" => "Number",
        "Fin" => "Thin",
        "Moyen" => "Medium",
        "Épais" => "Thick",
        "Outil" => "Tool",
        "Couleur" => "Color",
        "Épaisseur" => "Thickness",
        "Entrée pour finir, Échap pour annuler" => "Enter to finish, Esc to cancel",
        "Cliquez sur l'image puis tapez" => "Click the image, then type",
        "Cliquez pour placer le n° {}" => "Click to place no. {}",
        "Tracez sur l'image" => "Draw on the image",
        "1 annotation · Ctrl+Z pour annuler" => "1 annotation · Ctrl+Z to undo",
        "{} annotations · Ctrl+Z pour annuler" => "{} annotations · Ctrl+Z to undo",
        "Masque noir" => "Black box",
        "Pixeliser" => "Pixelate",
        "Flouter" => "Blur",
        "Tracez les zones à masquer" => "Draw the areas to hide",
        "1 zone · Suppr pour retirer" => "1 area · Delete to remove",
        "{} zones · Suppr pour retirer" => "{} areas · Delete to remove",
        "Photo (lissé)" => "Photo (smooth)",
        "Pixels nets" => "Sharp pixels",
        "Dimensions (px)" => "Size (px)",
        "Préréglages" => "Presets",
        "Qualité" => "Quality",
        "Original : {} × {} px" => "Original: {} × {} px",
        "Trop grand : 268 mégapixels au maximum" => "Too large: 268 megapixels at most",
        "Agrandissement : l'image sera moins nette" => "Enlarging: the image will be less sharp",
        // ---- Notifications compactes ----
        "Finalisation…" => "Finishing…",
        "Conversion en {}" => "Converting to {}",
        "{} : en cours" => "{}: in progress",
        "{} autre(s) tâche(s) en attente" => "{} other task(s) waiting",
        "Ouvrir" => "Open",
        "Afficher dans le dossier" => "Show in folder",
        // ---- Erreurs des moteurs ----
        "fichier introuvable" => "file not found",
        "accès refusé (fichier verrouillé ou dossier protégé)" => {
            "access denied (file locked or protected folder)"
        }
        "espace disque insuffisant" => "not enough disk space",
        "erreur d'entrée/sortie" => "input/output error",
        "image trop grande pour être traitée en sécurité" => {
            "image too large to be processed safely"
        }
        "format non pris en charge" => "unsupported format",
        "image illisible ou corrompue" => "unreadable or corrupted image",
        "échec de l'encodage" => "encoding failed",
        "erreur interne du moteur sur ce fichier (fichier malformé ?)" => {
            "internal engine error on this file (malformed file?)"
        }
        "format source non pris en charge" => "unsupported source format",
        "aucun texte (PDF numérisé ? l'OCR viendra plus tard)" => {
            "no text (scanned PDF? OCR will come later)"
        }
        "déjà optimisé : aucun gain possible" => "already optimized: no possible gain",
        "aucune métadonnée à retirer" => "no metadata to remove",
        "action interactive : elle s'exécute depuis son éditeur" => {
            "interactive action: it runs from its editor"
        }
        "aucun fichier" => "no file",
        "annulé" => "cancelled",
        "aucune annotation" => "no annotation",
        "PDF trop volumineux" => "PDF too large",
        "SVG trop volumineux" => "SVG too large",
        "dimensions SVG invalides" => "invalid SVG dimensions",
        "dimensions invalides" => "invalid dimensions",
        "forme invalide" => "invalid shape",
        "image finale trop grande" => "resulting image too large",
        "image vide" => "empty image",
        "le PDF ne contient aucune page lisible" => "the PDF contains no readable page",
        "rendu de page incohérent" => "inconsistent page rendering",
        "tampon SVG incohérent" => "inconsistent SVG buffer",
        "zone de recadrage hors de l'image" => "crop area outside the image",
        "SVG illisible" => "unreadable SVG",
        "JPEG malformé ou tronqué" => "malformed or truncated JPEG",
        "PNG malformé ou tronqué" => "malformed or truncated PNG",
        "WebP malformé ou tronqué" => "malformed or truncated WebP",
        "dimensions demandées invalides ou trop grandes" => "requested size invalid or too large",
        "contenu non reconnu comme une image prise en charge" => {
            "content not recognized as a supported image"
        }
        "retrait des métadonnées non pris en charge pour ce format" => {
            "metadata removal not supported for this format"
        }
        "PDF protégé par mot de passe : non pris en charge" => {
            "password-protected PDF: not supported"
        }
        "PDF illisible ou corrompu" => "unreadable or corrupted PDF",
        "ce fichier ne contient pas du texte" => "this file does not contain text",
        "aucun texte dans ce document" => "no text in this document",
        "aucun texte dans ce fichier" => "no text in this file",
        "fichier Markdown trop volumineux (50 Mo au plus)" => "Markdown file too large (50 MB max)",
        "conversion en Markdown impossible pour ce fichier" => "this file cannot be converted to Markdown",
        "Markdown" => "Markdown",
        "document illisible" => "unreadable document",
        "document illisible : ce n'est pas un fichier Office/OpenDocument valide" => {
            "unreadable document: not a valid Office/OpenDocument file"
        }
        "document trop volumineux" => "document too large",
        "document trop volumineux (256 Mo au plus)" => "document too large (256 MB at most)",
        "document Word sans contenu (word/document.xml absent)" => {
            "Word document without content (word/document.xml missing)"
        }
        "présentation sans diapositive" => "presentation without slides",
        "document OpenDocument sans contenu (content.xml absent)" => {
            "OpenDocument file without content (content.xml missing)"
        }
        "document XPS sans page" => "XPS document without pages",
        "livre EPUB invalide (container.xml absent)" => "invalid EPUB book (container.xml missing)",
        "livre EPUB invalide (paquet OPF introuvable)" => "invalid EPUB book (OPF package not found)",
        "livre EPUB invalide (paquet OPF absent)" => "invalid EPUB book (OPF package missing)",
        "livre EPUB sans texte lisible" => "EPUB book without readable text",
        "format de document non pris en charge" => "unsupported document format",
        "classeur illisible" => "unreadable workbook",
        "feuille illisible" => "unreadable sheet",
        "classeur sans feuille" => "workbook without sheets",
        "classeur vide" => "empty workbook",
        "fichier CSV trop volumineux (200 Mo au plus)" => "CSV file too large (200 MB at most)",
        "trop de lignes ou de colonnes pour un classeur Excel" => {
            "too many rows or columns for an Excel workbook"
        }
        "échec de l'écriture XLSX" => "failed to write XLSX",
        "archive trop grande (trop d'entrées)" => "archive too large (too many entries)",
        "archive corrompue" => "corrupted archive",
        "archive trop volumineuse une fois décompressée (64 Go au plus)" => {
            "archive too large once extracted (64 GB at most)"
        }
        "archive LZMA illisible" => "unreadable LZMA archive",
        "type d'archive non pris en charge" => "unsupported archive type",
        "archive vide" => "empty archive",
        "archive ZIP illisible" => "unreadable ZIP archive",
        "archive protégée par mot de passe : non prise en charge" => {
            "password-protected archive: not supported"
        }
        "méthode de compression non prise en charge" => "unsupported compression method",
        "archive TAR illisible" => "unreadable TAR archive",
        "archive 7z illisible" => "unreadable 7z archive",
        "élément sans nom" => "item without a name",
        "échec de l'écriture du ZIP" => "failed to write the ZIP file",
        "son illisible" => "unreadable audio",
        "aucune piste son dans ce fichier" => "no audio track in this file",
        "codec son non pris en charge" => "unsupported audio codec",
        "le format du son change en cours de fichier : non pris en charge" => {
            "the audio format changes within the file: not supported"
        }
        "son trop long pour un fichier WAV (4 Go au plus)" => "audio too long for a WAV file (4 GB at most)",
        "aucun son décodé" => "no audio decoded",
        "Extraire" => "Extract",
        "Compresser en ZIP" => "Compress to ZIP",
        "Menu complet de Windows 11" => "Full Windows 11 menu",
        "Affiche directement le menu complet du clic droit, avec Orbelo, sans passer par « Afficher plus d'options ». L'Explorateur redémarre aussitôt (les fenêtres de dossiers se ferment)." => {
            "Shows the full right-click menu, with Orbelo, without going through “Show more options”. Explorer restarts right away (folder windows close)."
        }
        // Installateur et désinstallation
        "Installation d'Orbelo" => "Orbelo setup",
        "Installation d'Orbelo {}" => "Orbelo {} setup",
        "Installer Orbelo {}" => "Install Orbelo {}",
        "Réinstaller Orbelo {}" => "Reinstall Orbelo {}",
        "Mettre à jour Orbelo {} vers {}" => "Update Orbelo {} to {}",
        "Installer" => "Install",
        "Mettre à jour" => "Update",
        "Terminer" => "Finish",
        "Terminé." => "Done.",
        "Parcourir…" => "Browse…",
        "Dossier d'installation" => "Installation folder",
        "Convertir et modifier des fichiers depuis le curseur" => {
            "Convert and edit files right from the cursor"
        }
        "Convertir et modifier des fichiers depuis le curseur. 100 % hors ligne, aucune télémétrie." => {
            "Convert and edit files right from the cursor. 100% offline, no telemetry."
        }
        "Pour votre compte uniquement, sans droits administrateur. Rien n'est téléchargé : tout est dans ce fichier." => {
            "For your account only, no administrator rights. Nothing is downloaded: everything is in this file."
        }
        "Démarrer Orbelo avec Windows" => "Start Orbelo with Windows",
        "Créer un raccourci sur le Bureau" => "Create a desktop shortcut",
        "Lancer Orbelo à la fin de l'installation" => "Launch Orbelo when setup finishes",
        "Fermeture d'Orbelo s'il est ouvert…" => "Closing Orbelo if it is running…",
        "Décompression…" => "Unpacking…",
        "Copie des fichiers…" => "Copying files…",
        "Création des raccourcis…" => "Creating shortcuts…",
        "Inscription dans Windows…" => "Registering with Windows…",
        "Impossible d'écrire dans {} : {}" => "Cannot write to {}: {}",
        "Raccourci impossible à créer : {}" => "Cannot create the shortcut: {}",
        "Inscription dans Windows impossible : {}" => "Cannot register with Windows: {}",
        "Option inconnue ou invalide : {}" => "Unknown or invalid option: {}",
        "Ce programme d'installation a été compilé sans l'application : utilisez celui produit par « cargo xtask dist »." => {
            "This setup program was built without the application: use the one produced by \"cargo xtask dist\"."
        }
        "Le programme d'installation est endommagé : téléchargez-le à nouveau." => {
            "The setup program is damaged: download it again."
        }
        "Indiquez un dossier complet, par exemple C:\\Users\\vous\\AppData\\Local\\Programs\\Orbelo." => {
            "Enter a full folder path, for example C:\\Users\\you\\AppData\\Local\\Programs\\Orbelo."
        }
        "Orbelo est installé et lancé : glissez un fichier, appuyez sur Maj sans lâcher, puis relâchez sur une action." => {
            "Orbelo is installed and running: drag a file, press Shift while holding it, then release on an action."
        }
        "Orbelo est installé. Lancez-le depuis le menu Démarrer." => {
            "Orbelo is installed. Launch it from the Start menu."
        }
        "Orbelo est encore ouvert et n'a pas pu être fermé. Quittez-le depuis son icône (clic droit, Quitter), puis réessayez." => {
            "Orbelo is still running and could not be closed. Quit it from its icon (right-click, Quit), then try again."
        }
        "Désinstallation d'Orbelo" => "Uninstall Orbelo",
        "Désinstaller Orbelo ?\n\nL'application, ses raccourcis et son inscription dans Windows seront supprimés. Les fichiers que vous avez créés avec Orbelo ne sont pas touchés." => {
            "Uninstall Orbelo?\n\nThe application, its shortcuts and its Windows registration will be removed. Files you created with Orbelo are not touched."
        }
        "Supprimer aussi vos paramètres, l'historique et le journal ?\n\n{}\n\nChoisissez Non pour les retrouver après une réinstallation." => {
            "Also delete your settings, history and log?\n\n{}\n\nChoose No to keep them for a later reinstall."
        }
        "Orbelo a été désinstallé." => "Orbelo has been uninstalled.",
        "redimensionnement impossible : tampon incohérent" => "resize failed: inconsistent buffer",
        "fichier texte trop volumineux (50 Mo au plus)" => "text file too large (50 MB maximum)",
        "Orbelo a été désinstallé, mais certains fichiers n'ont pas pu être supprimés ({}). Vous pouvez supprimer le dossier {} vous-même." => {
            "Orbelo has been uninstalled, but some files could not be deleted ({}). You can delete the folder {} yourself."
        }
        "Orbelo a été retiré de Windows, mais ses fichiers n'ont pas pu être supprimés ({}). Vous pouvez supprimer le dossier {} vous-même." => {
            "Orbelo has been removed from Windows, but its files could not be deleted ({}). You can delete the folder {} yourself."
        }
        "Cette copie d'Orbelo n'est pas installée (version portable) : il suffit de supprimer son dossier, après avoir désactivé « Démarrer avec Windows » dans ses paramètres." => {
            "This copy of Orbelo is not installed (portable version): just delete its folder, after turning off \"Start with Windows\" in its settings."
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn langue_du_systeme() {
        assert_eq!(Lang::from_langid(0x040C), Lang::French, "fr-FR");
        assert_eq!(Lang::from_langid(0x0C0C), Lang::French, "fr-CA");
        assert_eq!(Lang::from_langid(0x100C), Lang::French, "fr-CH");
        assert_eq!(Lang::from_langid(0x0409), Lang::English, "en-US");
        assert_eq!(Lang::from_langid(0x0407), Lang::English, "de-DE : anglais");
        assert_eq!(Lang::resolve(Language::French, 0x0409), Lang::French);
        assert_eq!(Lang::resolve(Language::English, 0x040C), Lang::English);
    }

    #[test]
    fn modeles_et_erreurs() {
        assert_eq!(fill("{} fichiers", &[&3]), "3 fichiers");
        assert_eq!(fill("{}/{}", &[&1]), "1/{}");
        assert_eq!(tr(Lang::English, "Recadrer"), "Crop");
        assert_eq!(tr(Lang::French, "Recadrer"), "Recadrer");
        assert_eq!(tr(Lang::English, "pas dans la table"), "pas dans la table");
        assert_eq!(
            tr_error(Lang::English, "image illisible ou corrompue : bad marker"),
            "unreadable or corrupted image: bad marker"
        );
        assert_eq!(tr_error(Lang::English, "annulé"), "cancelled");
        assert_eq!(tr_error(Lang::French, "annulé"), "annulé");
    }

    /// Textes littéraux passés à `t("…")` ou `tf("…", …)` dans un source
    /// (le littéral peut commencer à la ligne suivante).
    fn keys(src: &str) -> Vec<String> {
        let mut out = Vec::new();
        for pat in ["t(", "tf("] {
            let mut rest = src;
            while let Some(i) = rest.find(pat) {
                let before = rest[..i].chars().last();
                rest = &rest[i + pat.len()..];
                // `t(` isolé (pas la fin d'un autre identifiant comme `format(`).
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let Some(lit) = rest.trim_start().strip_prefix('"') else {
                    continue;
                };
                let mut key = String::new();
                let mut chars = lit.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => key.push('\n'),
                            Some(o) => key.push(o),
                            None => break,
                        },
                        c => key.push(c),
                    }
                }
                out.push(key);
            }
        }
        out
    }

    #[test]
    fn toutes_les_cles_de_l_interface_sont_traduites() {
        let sources = [
            ("app.rs", include_str!("../../orbelo/src/app.rs")),
            (
                "shell_menu.rs",
                include_str!("../../orbelo/src/shell_menu.rs"),
            ),
            ("prefs.rs", include_str!("../../orbelo/src/prefs.rs")),
            ("tray.rs", include_str!("../../orbelo/src/tray.rs")),
            (
                "settings_ui.rs",
                include_str!("../../orbelo/src/settings_ui.rs"),
            ),
            ("editor.rs", include_str!("../../orbelo/src/editor.rs")),
            (
                "annotate.rs",
                include_str!("../../orbelo/src/editor/annotate.rs"),
            ),
            (
                "redact.rs",
                include_str!("../../orbelo/src/editor/redact.rs"),
            ),
            (
                "resize.rs",
                include_str!("../../orbelo/src/editor/resize.rs"),
            ),
            (
                "uninstall.rs",
                include_str!("../../orbelo/src/uninstall.rs"),
            ),
            ("setup", include_str!("../../setup/src/win.rs")),
        ];
        let mut missing = Vec::new();
        let mut total = 0;
        for (name, src) in sources {
            for k in keys(src) {
                total += 1;
                if english(&k).is_none() {
                    missing.push(format!("{name} : {k:?}"));
                }
            }
        }
        assert!(total > 0);
        assert!(
            missing.is_empty(),
            "sans traduction :\n{}",
            missing.join("\n")
        );
    }

    #[test]
    fn libelles_des_tables_des_editeurs_traduits() {
        // Ratios, outils, épaisseurs, modes et curseurs : traduits à l'affichage
        // (`label_of`), donc absents des appels `t("…")` vérifiés plus haut.
        let editor = include_str!("../../orbelo/src/editor.rs");
        let tables = [
            include_str!("../../orbelo/src/editor/annotate.rs"),
            include_str!("../../orbelo/src/editor/redact.rs"),
            include_str!("../../orbelo/src/editor/resize.rs"),
        ];
        for k in [
            "Libre",
            "Marges",
            "Coins arrondis",
            "Ombre",
            "Flèche",
            "Cadre",
            "Surligner",
            "Crayon",
            "Texte",
            "Numéro",
            "Fin",
            "Moyen",
            "Épais",
            "Masque noir",
            "Pixeliser",
            "Flouter",
            "Photo (lissé)",
            "Pixels nets",
            "Tout effacer",
            "Réinitialiser",
            "Annuler",
            "Fermer",
            "Exporter PNG",
            "Enregistrer",
            "Dégradé",
            "Proportions liées",
        ] {
            let quoted = format!("\"{k}\"");
            assert!(
                editor.contains(&quoted) || tables.iter().any(|t| t.contains(&quoted)),
                "{k} n'est plus utilisé : retirer de la liste"
            );
            assert!(english(k).is_some(), "{k}");
        }
    }

    /// Messages d'erreur des moteurs : chaque littéral passé à `Error(…)`,
    /// `Skipped(…)` ou `.into()` dans les sources des moteurs a sa traduction.
    #[test]
    fn erreurs_des_moteurs_traduites() {
        let sources = [
            include_str!("../../engines/src/lib.rs"),
            include_str!("../../engines/src/job.rs"),
            include_str!("../../engines/src/edit.rs"),
            include_str!("../../engines/src/raster.rs"),
            include_str!("../../engines/src/pdf.rs"),
            include_str!("../../engines/src/svg.rs"),
            include_str!("../../engines/src/meta.rs"),
            include_str!("../../engines/src/annotate.rs"),
            include_str!("../../engines/src/office.rs"),
            include_str!("../../engines/src/sheet.rs"),
            include_str!("../../engines/src/archive.rs"),
            include_str!("../../engines/src/audio.rs"),
            include_str!("../../engines/src/mddocx.rs"),
        ];
        let mut missing = Vec::new();
        for src in sources {
            // Les modules de test ne produisent pas de messages pour l'utilisateur.
            let code = src.split("#[cfg(test)]").next().unwrap_or(src);
            for line in code.lines() {
                let l = line.trim();
                if l.starts_with("//") || l.contains("log!") || l.contains("assert") {
                    continue;
                }
                let Some(start) = l.find('"') else { continue };
                let rest = &l[start + 1..];
                let Some(end) = rest.find('"') else { continue };
                let lit = &rest[..end];
                let error_like = l.contains("Error(")
                    || l.contains("Skipped(")
                    || l.ends_with(".into(),")
                    || l.ends_with(".into()")
                    || l.contains(".into()))");
                // Texte français d'une erreur : au moins un espace, pas un format.
                if !error_like || !lit.contains(' ') || lit.contains('{') {
                    continue;
                }
                if english(lit).is_none() {
                    missing.push(lit.to_string());
                }
            }
        }
        assert!(missing.is_empty(), "erreurs sans traduction : {missing:#?}");
    }

    #[test]
    fn libelles_des_actions_traduits() {
        // Les noms de format (« PNG ») sont identiques dans les deux langues.
        for a in engines::registry::ALL {
            let is_format = a.label.chars().all(|c| c.is_ascii_uppercase());
            assert!(is_format || english(a.label).is_some(), "{}", a.label);
        }
    }
}
