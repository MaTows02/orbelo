# Orbelo

Convertir et modifier des fichiers sans ouvrir de logiciel, sous Windows 10 et 11 :
un menu circulaire apparaît sous le curseur, on choisit l'action, un nouveau fichier est
créé à côté de l'original. 100 % Rust natif, 100 % hors ligne, aucune télémétrie, aucun
téléchargement après l'installation.

## Installer

Téléchargez `Orbelo-Setup-<version>.exe` dans les
[versions publiées](../../releases) (page *Releases*).

- **Installateur** : installation pour l'utilisateur courant, sans droits administrateur,
  dans `%LOCALAPPDATA%\Programs\Orbelo` (modifiable). Crée un raccourci dans le menu
  Démarrer (et sur le Bureau si coché), propose « Démarrer avec Windows ». Tout est dans le
  fichier. Désinstallation depuis *Paramètres > Applications > Orbelo*.
  Installation silencieuse : `Orbelo-Setup-<version>.exe /S` (options `--dir <dossier>`,
  `--no-autostart`, `--desktop`, `--no-launch`, `--modern-menu`).
  Sous Windows 11, la case *Ajouter Orbelo au menu court du clic droit* (cochée par
  défaut) demande une seule autorisation administrateur (UAC) : voir plus bas.
- **Version portable** : `Orbelo-<version>-portable.zip`. Décompressez, lancez
  `orbelo.exe`. Paramètres, historique et journal restent dans le dossier `orbelo-data`
  à côté de l'exécutable. Pour la retirer : quitter Orbelo, supprimer le dossier.

L'exécutable n'est pas signé : au premier lancement, Windows SmartScreen peut afficher
« Windows a protégé votre ordinateur » ; cliquez sur *Informations complémentaires* puis
*Exécuter quand même*.

## Deux façons de convertir

### 1. Le menu radial : glisser, puis Maj

![Menu radial d'Orbelo : un fichier JPG glissé, le menu circulaire propose PNG, PDF, WEBP, AVIF, ICO, TIFF, GIF et BMP](docs/images/radial.png)

1. Commencez à **glisser** un ou plusieurs fichiers (Explorateur ou Bureau).
2. Appuyez sur **Maj** sans lâcher le bouton : le menu s'ouvre autour du curseur.
3. **Relâchez** sur l'action. Relâcher au centre annule ; **Ctrl** passe de la page
   *Convertir* à la page *Modifier*.

Variante sans glisser : **sélectionnez** les fichiers puis appuyez sur **Maj seule** ; le
menu s'ouvre et se choisit au clic (clic droit sur le menu ou Ctrl : changer de page,
Échap : fermer).

### 2. Le clic droit de l'Explorateur

![Clic droit sur une photo : sous-menu Orbelo avec Convertir en, les modifications et Compresser en ZIP](docs/images/clic-droit.png)

Clic droit sur un ou plusieurs fichiers, ou un dossier, puis **Orbelo**. Toutes les
actions y sont, sans limite de nombre.

**Windows 11.** Le menu court du clic droit n'accepte que les applications déclarées par
un paquet Windows. Orbelo en enregistre un petit, sans signature, au moment de
l'installation (ou plus tard avec *Paramètres > Menu radial > Orbelo dans le menu court de
Windows 11*) :

- Windows demande **une fois** une autorisation administrateur (UAC), parce qu'un paquet
  non signé ne peut être ajouté qu'avec ces droits ;
- le paquet déclare `orbelo_shell.dll`, que Windows charge dans un processus séparé
  (`dllhost.exe`), jamais dans l'Explorateur ; elle se contente de lire la liste des
  actions écrite par Orbelo et de lancer `orbelo.exe` au clic ;
- tant que le paquet est présent, Orbelo n'est plus dans *Afficher d'autres options*
  (pour ne pas apparaître deux fois) ; décocher l'option le retire et remet ce menu ;
- refuser l'UAC ne casse rien : Orbelo reste dans *Afficher d'autres options*
  (ou Maj + clic droit).

L'option *Menu complet de Windows 11* affiche directement l'ancien menu complet à la place
du menu court, pour toutes les applications.

*Les deux images ci-dessus sont des illustrations fidèles de l'interface (mêmes
dimensions, icônes et textes), pas des captures d'écran.*

## Fonctionnalités

Le menu ne propose que ce que les moteurs savent **réellement** faire pour **tous** les
fichiers sélectionnés. La liste complète, extension par extension, est dans
[docs/EXTENSIONS.md](docs/EXTENSIONS.md) (614 extensions, dont 248 convertibles).

### Convertir

| Source | Convertir en |
|---|---|
| Images JPG, PNG, WebP, TIFF, BMP, GIF, ICO | JPG, PNG, PDF (une page par image), WebP (sans perte), AVIF, ICO (multi-tailles), TIFF, GIF, BMP |
| Images TGA, PPM/PGM/PBM/PAM, QOI, HDR, EXR, DDS, JPEG XL, CUR | les mêmes formats |
| SVG | JPG, PNG, WebP, AVIF, ICO, TIFF, GIF, BMP |
| PDF | JPG ou PNG (une image par page, 96, 150 ou 300 ppp), Texte, Markdown (texte seul) |
| Texte et code (TXT, JSON, XML, YAML, INI, LOG, SRT, PY, JS, RS, C…) | PDF (A4, police à chasse fixe), Markdown (code dans un bloc de code) |
| Markdown (MD, MARKDOWN, RMD…) | PDF mis en page (titres, gras, italique, liens, listes, cases à cocher, citations, code, tableaux), HTML (page autonome, thème clair et sombre), DOCX (styles Word : titres, listes numérotées, liens, tableaux), Texte |
| Documents DOCX, ODT, RTF, EPUB, FB2, HTML, PPTX, ODP, XPS | PDF ou Texte (texte seul : sans mise en page ni images), Markdown (titres, gras, italique, liens, listes et tableaux pour DOCX, HTML et EPUB ; texte seul pour les autres) |
| Classeurs XLSX, XLS, XLSB, ODS | CSV (un fichier par feuille) ; XLSX pour les anciens formats (valeurs) ; Markdown (un tableau par feuille) |
| CSV, TSV | XLSX (nombres reconnus), PDF, Markdown (tableau) |
| Son MP3, FLAC, M4A (AAC, ALAC), OGG Vorbis, AIFF, CAF | WAV (PCM 16 bits) |
| Vidéo MP4, M4V, MOV | WAV (piste son) |
| Tout fichier ou dossier | ZIP (un seul ZIP pour toute la sélection) |

### Modifier

| Action | Ce qu'elle fait |
|---|---|
| **Recadrer**\* | Cadre libre ou proportions fixes (1:1, 16:9, 9:16, 4:3, 3:4), poignées, aperçu. |
| **Arrière-plan**\* | Place l'image sur un fond (couleur unie ou dégradé, couleurs prêtes ou personnalisée), avec marge et format au choix : idéal pour les captures d'écran. Résultat en PNG. |
| **Annoter**\* | Flèches, cadres, surligneur, crayon, texte et pastilles numérotées, dessinés dans les pixels. |
| **Redimensionner**\* | Largeur et hauteur en pixels, proportions liées ou non, raccourcis (25 %, 50 %, 75 %, 200 %, 3840 / 1920 / 1280 / 800 px), qualité « photo (lissé) » ou « pixels nets ». |
| **Anonymiser**\* | Masque des zones tracées à la souris : masque noir (par défaut, le seul sûr pour du texte), pixellisation ou flou. L'EXIF n'est pas recopié. |
| **Compresser** | Réencode un JPG (qualité 80) ou un PNG (compression maximale) ; le résultat n'est gardé que s'il est plus petit. |
| **Pivoter** | Quart de tour dans le sens horaire, même format. |
| **Sans métadonnées** | Retire EXIF (GPS, appareil, dates), XMP, IPTC et commentaires d'un JPG, PNG ou WebP **sans le réencoder** (aucune perte) ; l'orientation est conservée. |
| **Extraire** | Archives ZIP, 7z, TAR (.gz, .xz, .bz2), GZ, XZ, BZ2, LZMA, CBZ, JAR, APK… dans un nouveau dossier à côté. Les chemins piégés (`..`, chemins absolus), les liens et les « bombes » de décompression sont refusés. |

\* une seule image à la fois : ouvre une fenêtre d'édition.

### Règles communes

- Le résultat est **toujours un nouveau fichier**, à côté de l'original ou dans le dossier
  choisi : `Document.pdf → Document.jpg`, `Photo Cropped.jpg`, `Photo (2).jpg` si le nom
  existe déjà. Rien n'est jamais écrasé.
- Écriture dans un fichier temporaire caché, puis publication d'un coup : un résultat
  incomplet n'apparaît jamais ; le temporaire est supprimé en cas d'échec ou d'annulation.
- Le type est deviné par l'extension pour composer le menu, puis le **contenu** est vérifié
  : un fichier binaire renommé en `.txt` est refusé proprement.
- Limites de sécurité : 30 000 px de côté et 1 Gio d'allocation par image, 64 Go et
  500 000 entrées par archive ; une panique d'un décodeur sur un fichier malformé devient
  une erreur ordinaire.

### Ce qu'Orbelo ne sait pas faire

Faute de décodeur hors ligne en Rust pur, et parce qu'Orbelo ne télécharge jamais rien :
HEIC/HEIF (photos d'iPhone), AVIF en entrée, JPEG 2000, RAW d'appareils photo, PSD,
DOC/PPT (anciens formats Office), Opus, WMA, RAR, vidéo vers vidéo, PDF ou archives
protégés par mot de passe, OCR. Pour ces fichiers, seule la mise en ZIP est proposée.

> **État.** L'application est compilée depuis Linux. La version 0.3 a été essayée à la main
> sur Windows 11 (menu radial, clic droit classique). Les nouveautés de la 0.4 (libellés du
> menu radial, menu court de Windows 11, Markdown) n'ont pas encore été essayées sur
> Windows. Aucune mesure de performance Windows n'existe encore. Les moteurs (toutes les
> conversions, sur de vrais fichiers), les paramètres, les traductions et l'installateur
> sont testés automatiquement sous Linux ; les fichiers Markdown → DOCX ont aussi été relus
> avec LibreOffice et Pandoc. Voir [docs/TESTS.md](docs/TESTS.md) et le
> [guide d'utilisation](docs/GUIDE.md).

## Paramètres

Clic gauche sur l'icône de la zone de notification, menu *Paramètres…*, ou relancer
Orbelo (menu Démarrer, raccourci) : la fenêtre des paramètres s'ouvre. Chaque changement
s'applique et s'enregistre immédiatement dans `%LOCALAPPDATA%\Orbelo\settings.ini`
(fichier texte commenté, modifiable à la main ; une valeur invalide reprend sa valeur par
défaut).

| Section | Réglages |
|---|---|
| Général | langue (système, français, English), thème (système, clair, sombre), couleur d'accent (Windows ou 5 couleurs sobres), démarrer avec Windows (clé `Run` de l'utilisateur, sans droits administrateur) |
| Menu radial | touche d'activation (Maj, Ctrl, Alt), menu sur la sélection, clic droit de l'Explorateur, Orbelo dans le menu court de Windows 11, menu complet de Windows 11, touche de changement de page (toujours différente), taille (compact, normal, grand), transparence du fond, animation d'ouverture |
| Actions | favorites (placées en tête de leur page, avant la limite de 8) et actions masquées (jamais proposées) |
| Fichiers | qualité JPEG (75 à 100), dossier de destination (à côté de l'original ou dossier choisi), nom des fichiers créés (`Photo Compressed.jpg`, `Photo compressé.jpg` ou `Photo (2).jpg`), notifications (toutes, erreurs seulement, aucune), historique |
| Performances | accélération matérielle (auto, activée, désactivée), traitements simultanés (auto, 1, 2, 4), mode faible consommation (EcoQoS, menu sans animation), mode faible impact (un traitement à la fois, priorité d'arrière-plan processeur et disque) |

L'historique est **désactivé par défaut**. Activé, il garde les 100 derniers fichiers créés
(`history.txt`, menu *Fichiers récents* de l'icône) ; le bouton *Effacer* ou sa
désactivation le suppriment.

## Notifications

Une petite fenêtre native en bas à droite, sans prendre le focus : opération, fichier ou
nombre de fichiers, **progression réelle** (fichiers, ou pages d'un PDF), tâches en
attente et bouton *Annuler* ; puis le résultat avec *Ouvrir* et *Afficher dans le dossier*.
Elle n'apparaît qu'après 300 ms (une conversion rapide n'affiche que le résultat), disparaît
seule (6 s, 12 s pour un échec, suspendu au survol) et jamais devant une application plein
écran. Masquée, elle est détruite : aucun timer au repos.

## Langues

Français et anglais, choisis selon la langue d'affichage de Windows (ou dans les
paramètres). Un test parcourt les sources de l'interface et échoue si un texte n'a pas sa
traduction anglaise.

## Comment ça marche (sans hook ni injection)

1. La touche d'activation (**Maj** par défaut) est détectée par *Raw Input*
   (`RIDEV_INPUTSINK`) sur une fenêtre cachée. Orbelo n'est pas inséré dans la chaîne
   clavier (contrairement à `WH_KEYBOARD_LL`) ; seules Maj, Ctrl et Alt sont prises en
   compte, toute autre touche est ignorée sans être lue.
2. Si un bouton de souris est enfoncé et qu'aucune application plein écran n'est active,
   une fenêtre en couches **quasi transparente** (alpha 2/255) est placée sous le curseur.
3. La boucle `DoDragDrop` de l'Explorateur la trouve sous le curseur et appelle notre
   `IDropTarget::DragEnter` : on lit la vraie liste de fichiers (`CF_HDROP`).
   Si ce n'est pas un glisser de fichiers, la fenêtre disparaît sans s'être jamais montrée.
4. Le menu est rendu une fois (Direct2D + DirectWrite → `UpdateLayeredWindow`), puis
   seulement quand le segment survolé change. `DragOver` fournit la position du curseur.
5. `Drop` sur un segment → action. Orbelo répond toujours *copie*, jamais *déplacement* :
   l'Explorateur ne touche donc jamais aux originaux.

Au repos, le thread unique dort dans `GetMessageW` : aucun timer, aucun polling, aucun réseau.

## Compiler

Sous Windows (MSVC) :

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build.ps1
```

Depuis Linux (binaire GNU autonome, sans runtime externe) :

```sh
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
cargo xtask dist --target x86_64-pc-windows-gnu   # ou scripts/build.sh
```

`cargo xtask dist` produit dans `dist/` : `orbelo.exe`, `orbelo_shell.dll`, `Orbelo-Setup-<version>.exe`,
`Orbelo-<version>-portable.zip` et `SHA256SUMS.txt`.

Tests (moteurs, opérations d'édition, géométrie du menu, du recadrage et des icônes,
paramètres, historique, traductions) :

```sh
cargo test --release -p radial-core -p fileops -p engines -p settings -p install -p setup -p xtask
```

Icônes (`assets/`) : les SVG sont les sources ; ICO et PNG sont régénérés par
`cargo run --release -p engines --example icons -- assets`. L'exécutable embarque
l'icône, les informations de version et le manifeste (DPI par écran, chemins longs) via
`crates/orbelo/build.rs`, sans outil externe avec MSVC (`windres` avec la chaîne GNU).

Conversion en ligne de commande (sans interface, utile pour essayer les moteurs) :
`cargo run --release -p engines --example convert -- to.jpg Document.pdf`.

## Lancer

`orbelo.exe [--console] [--verbose] [--gpu]`

- `--console` : affiche le journal dans le terminal parent ;
- `--verbose` : journalise les chemins des fichiers et chaque re-rendu ;
- `--gpu` : rendu Direct2D matériel du menu (équivaut à *Accélération matérielle :
  activée*).

Une seule instance tourne : relancer Orbelo ouvre les paramètres de l'instance en cours.
Au premier lancement, une notification explique le geste.

Journal : `%LOCALAPPDATA%\Orbelo\orbelo.log` (version portable : `orbelo-data\orbelo.log`) (tronqué à chaque démarrage, 1 Mo max).

## Structure

```text
crates/radial-core   géométrie du menu et du recadrage, placement, classification (sans unsafe)
crates/fileops       noms de sortie, fichiers temporaires, publication sans écrasement
crates/engines       moteurs en Rust pur : image, jxl-oxide, resvg (SVG), hayro (PDF), pdf-writer,
                     documents (zip + XML, RTF, HTML), calamine / rust_xlsxwriter (tableurs),
                     symphonia (son), zip, tar, 7z, gz/xz/bz2 (archives),
                     pulldown-cmark (Markdown),
                     registre des actions (favorites, masquées), éditions, métadonnées,
                     options de sortie (qualité, dossier, nommage)
crates/install       inscription : registre de l'utilisateur, désinstallation, paquet du
                     menu court de Windows 11
crates/shell-ext     orbelo_shell.dll : commande « Orbelo » du menu court de Windows 11
crates/setup         installateur (Orbelo-Setup-<version>.exe)
crates/settings      paramètres (fichier texte), historique, traductions (portable, testé)
crates/orbelo        application Windows : app.rs (états), drop_target.rs (OLE),
                     input.rs (Raw Input), render.rs (menu Direct2D), editor.rs (éditeurs),
                     settings_ui.rs (paramètres), notify.rs (notifications), jobs.rs (file
                     de tâches), tray.rs (icône), prefs.rs, i18n.rs, ui.rs, sys.rs, log.rs
assets/              logo et icônes (SVG sources, ICO multi-résolution, PNG 1024 px)
scripts/             build.ps1, measure-idle.ps1, latency-report.ps1, wpr-idle.ps1
docs/GUIDE.md        guide d'utilisation
docs/TESTS.md        protocole de validation sur Windows
```

## Licence

MIT.
