# Orbelo — guide d'utilisation

Orbelo convertit et modifie vos fichiers directement depuis le curseur, sans
ouvrir de logiciel. Tout se passe sur votre ordinateur : aucune connexion
Internet, aucun compte, aucune télémétrie.

## Le geste

1. Commencez à **glisser** un ou plusieurs fichiers (depuis l'Explorateur ou le
   Bureau), bouton de la souris enfoncé.
2. **Sans lâcher**, appuyez sur **Maj** (touche modifiable dans les paramètres).
3. Un menu circulaire apparaît autour du curseur. Survolez une action et
   **relâchez le bouton** dessus.
4. Le résultat est un **nouveau fichier** à côté de l'original (ou dans le dossier
   choisi dans les paramètres). L'original n'est jamais modifié ni déplacé.

Pour annuler : relâchez au centre du menu, appuyez sur Échap, ou sortez du menu en
continuant à glisser (le glisser-déposer reprend alors normalement).

**Ctrl** (modifiable) bascule entre les deux pages du menu : *Convertir* et
*Modifier*. Chaque action porte son nom sous son icône ; le centre du menu
rappelle le fichier glissé (ou le nombre de fichiers) et l'action survolée.

Le menu ne propose que ce qui est possible pour **tous** les fichiers glissés :
deux PDF et une photo n'afficheront que les conversions communes.

## Sans glisser : sélectionner puis appuyer sur Maj

1. Dans l'Explorateur ou sur le Bureau, **sélectionnez** un ou plusieurs fichiers.
2. Appuyez sur **Maj** puis relâchez-la, sans rien faire d'autre (pas de clic, pas
   d'autre touche).
3. Le menu s'ouvre sous le curseur : **cliquez** sur l'action. Clic droit sur le
   menu (ou Ctrl) : changer de page. Clic ailleurs ou Échap : fermer.

Un Maj+clic ou une majuscule tapée n'ouvre rien. Désactivable dans *Paramètres >
Menu radial > Menu sur la sélection*.

## Clic droit de l'Explorateur

Clic droit sur un ou plusieurs fichiers (ou un dossier), puis **Orbelo** :
*Convertir en* (JPG, PNG, PDF…), les modifications, et *Compresser en ZIP*. Le
sous-menu est inscrit pour toutes les extensions du répertoire du projet (plus de
600) ; pour un type qu'aucun moteur ne sait lire, seul *Compresser en ZIP* est
proposé.

Sous Windows 10, il apparaît directement.

Sous Windows 11, le menu court du clic droit n'accepte que les applications
déclarées par un paquet Windows. L'installateur propose donc (case cochée par
défaut) d'enregistrer un petit paquet Orbelo, sans signature : Windows demande
**une fois** une autorisation administrateur (UAC). Orbelo apparaît ensuite
directement dans le menu court, avec les mêmes sous-menus. Ce réglage se change
à tout moment dans *Paramètres > Menu radial > Orbelo dans le menu court de
Windows 11* (une demande UAC à chaque ajout ou retrait).

- La commande est une petite DLL (`orbelo_shell.dll`) que Windows charge dans un
  processus séparé (`dllhost.exe`), pas dans l'Explorateur. Elle ne convertit
  rien : elle lit la liste des actions écrite par Orbelo (`orbelo-menu.txt`) et
  lance `orbelo.exe` au clic.
- Tant que ce paquet est présent, Orbelo n'est plus dans *Afficher d'autres
  options*, pour ne pas apparaître deux fois.
- Si vous refusez l'UAC, rien n'est cassé : le sous-menu reste dans **Afficher
  d'autres options** (ou Maj + clic droit, ou Maj + F10).

Autre possibilité : *Paramètres > Menu radial > Menu complet de Windows 11* fait
afficher à Windows toujours le menu complet (celui de Windows 10), pour toutes
les applications. L'Explorateur redémarre aussitôt pour l'appliquer ; désactiver
l'option rétablit le menu court. Ce réglage ne concerne que votre compte
Windows.

Désactivable dans *Paramètres > Menu radial > Clic droit de l'Explorateur* (le
sous-menu est alors retiré).

## Ce que propose le menu

| Fichiers | Convertir | Modifier |
|---|---|---|
| Images (JPG, PNG, WebP, TIFF, BMP, GIF, ICO) | JPG, PNG, PDF, WebP, AVIF, ICO, TIFF, GIF, BMP | Recadrer, Arrière-plan, Annoter, Redimensionner, Anonymiser (une image à la fois), Compresser (JPG, PNG), Pivoter, Sans métadonnées (JPG, PNG, WebP) |
| Images lues seulement (TGA, PPM/PGM/PBM/PAM, QOI, HDR, EXR, DDS, JPEG XL, CUR, APNG) | JPG, PNG, PDF, WebP, AVIF, ICO, TIFF, GIF, BMP | Recadrer, Arrière-plan, Annoter, Redimensionner, Anonymiser (résultat en PNG) |
| SVG | JPG, PNG, WebP, AVIF, ICO, TIFF, GIF, BMP | — |
| PDF | JPG, PNG (une image par page), Texte, Markdown (texte seul) | — |
| Texte et code (TXT, JSON, XML, YAML, INI, LOG, SRT, PY, JS, RS, C, HTML source… ) | PDF (A4, police à chasse fixe), Markdown (le code est placé dans un bloc de code) | — |
| Markdown (MD, MARKDOWN, MDOWN, MKD, RMD…) | PDF mis en page, HTML (page autonome), DOCX (Word), Texte | — |
| Documents (DOCX, DOTX, ODT, RTF, EPUB, FB2, HTML, PPTX, PPSX, ODP, XPS) | PDF, Texte (texte seul : la mise en page, les images et les styles ne sont pas repris), Markdown | — |
| Classeurs Excel récents (XLSX, XLSM, XLTX) | CSV (un fichier par feuille), Markdown (un tableau par feuille) | — |
| Autres classeurs (XLS, XLSB, ODS, OTS) | CSV, XLSX (valeurs seulement : les formules sont remplacées par leur résultat), Markdown | — |
| CSV, TSV | PDF, XLSX, Markdown (tableau) | — |
| Son (MP3, FLAC, M4A/AAC/ALAC, OGG Vorbis, AIFF, CAF) | WAV (PCM 16 bits) | — |
| Vidéo MP4, M4V, MOV | WAV (piste son de la vidéo) | — |
| Archives (ZIP, 7Z, TAR, TAR.GZ/TGZ, TAR.XZ, TAR.BZ2, GZ, XZ, BZ2, LZMA, CBZ, CB7, JAR, APK…) | — | Extraire (dans un nouveau dossier à côté de l'archive) |
| Tout fichier ou dossier, quel qu'il soit | ZIP | — |

**Markdown en détail.** Depuis un fichier Markdown (CommonMark, avec tableaux,
texte barré, cases à cocher et notes de bas de page) :

- **PDF** : A4, titres, gras, italique, liens cliquables, listes à puces et
  numérotées imbriquées, cases à cocher, citations, blocs de code, tableaux,
  séparateurs. Les images ne sont pas incluses (leur texte de remplacement est
  affiché entre crochets).
- **HTML** : une page autonome (style intégré, thème clair ou sombre selon le
  système), sans rien charger d'Internet.
- **DOCX** : styles Word (Titre 1 à 6, Citation, Code), vraies listes
  numérotées, liens, tableaux. Le document s'ouvre dans Word et LibreOffice.
- **Texte** : le texte seul, listes et tableaux conservés en clair.

Vers Markdown, Orbelo reprend la structure quand elle existe dans le fichier :
titres, gras, italique, liens, listes et tableaux pour DOCX, HTML et EPUB ; un
tableau par feuille pour les classeurs et CSV ; le texte seul pour les autres
documents et les PDF. Les caractères qui auraient un sens en Markdown (`#`, `*`,
`_`…) sont protégés, pour que le texte reste identique une fois affiché.

Ce qu'Orbelo **ne sait pas** convertir, faute de décodeur hors ligne en Rust pur
(et sans rien télécharger) : HEIC/HEIF (photos d'iPhone), AVIF en entrée, JPEG
2000, fichiers RAW d'appareils photo, PSD, vidéo vers vidéo, Opus, WMA, anciens
documents Word/PowerPoint (DOC, PPT), RAR et archives protégées par mot de passe.
Pour ces fichiers, seul *Compresser en ZIP* est proposé. Conseil iPhone :
*Réglages > Appareil photo > Formats > Le plus compatible* enregistre en JPG.

Noms des fichiers créés : `Document.pdf` donne `Document.jpg` ; une modification
ajoute un suffixe (`Photo Cropped.jpg`, ou `Photo recadré.jpg` en nommage
français) ; si le nom existe déjà, Orbelo ajoute un numéro (`Photo (2).jpg`).
Rien n'est jamais écrasé.

Plusieurs images vers PDF : un seul PDF, une page par image, dans l'ordre de la
sélection. Plusieurs éléments vers ZIP : un seul ZIP, nommé d'après le dossier
qui les contient. Une extraction crée toujours un nouveau dossier (`Photos`,
puis `Photos (2)`…) ; les chemins piégés (`..`, chemins absolus) et les liens
sont ignorés.

## Les éditeurs

*Recadrer*, *Arrière-plan*, *Annoter*, *Redimensionner* et *Anonymiser* ouvrent
une petite fenêtre avec un aperçu. Le fichier n'est créé qu'en cliquant sur le
bouton d'enregistrement ; fermer la fenêtre (ou Échap) annule.

- **Recadrer** : tirez les poignées ou dessinez une nouvelle zone ; ratios libres,
  1:1, 16:9, 9:16, 4:3, 3:4 ; flèches du clavier pour ajuster au pixel ; Entrée
  pour enregistrer.
- **Arrière-plan** : place l'image sur un fond (couleurs prédéfinies, couleur
  personnalisée, dégradé), avec marges, coins arrondis, ombre et format (Auto,
  1:1, 16:9, 9:16). Résultat en PNG.
- **Annoter** : flèches, cadres, surligneur, crayon, texte et pastilles
  numérotées ; Ctrl+Z annule le dernier ajout.
- **Redimensionner** : largeur et hauteur (proportions liées ou non), préréglages
  en pourcentage ou en pixels, qualité « photo » (lissée) ou « pixels nets »
  (captures d'écran, pixel art).
- **Anonymiser** : tracez des zones à masquer. Le **masque noir** est proposé par
  défaut : c'est le seul mode sûr pour du texte (une pixellisation ou un flou
  peuvent parfois être inversés). Les métadonnées EXIF ne sont pas recopiées.

## Notifications

Pendant une conversion de plus de 300 ms, une petite fenêtre apparaît en bas à
droite : opération, progression réelle (fichiers ou pages), tâches en attente et
bouton *Annuler*. À la fin : *Ouvrir* ou *Afficher dans le dossier*. Elle ne
prend jamais le focus, disparaît seule et ne s'affiche jamais par-dessus un jeu
ou une vidéo en plein écran.

## Paramètres

Clic gauche sur l'icône d'Orbelo dans la zone de notification (près de l'horloge),
ou relancez Orbelo depuis le menu Démarrer. Chaque changement s'applique
immédiatement.

- **Général** : langue, thème, couleur d'accent, démarrer avec Windows.
- **Menu radial** : touche d'activation (Maj, Ctrl ou Alt), menu sur la
  sélection, sous-menu du clic droit, Orbelo dans le menu court de Windows 11,
  menu complet de Windows 11, touche de
  changement de page, taille, transparence, animation.
- **Actions** : étoile = favorite (placée en tête de sa page) ; œil barré = action
  masquée.
- **Fichiers** : qualité JPEG, compression PNG (rapide, équilibrée, maximale),
  qualité AVIF, résolution des pages PDF converties (96, 150 ou 300 ppp), taille
  maximale des images converties (réduction seulement), dossier de destination,
  nommage des fichiers créés, notifications, historique des fichiers créés
  (désactivé par défaut).
- **Performances** : accélération matérielle, nombre de traitements simultanés,
  mode faible consommation (portable sur batterie), mode faible impact (un seul
  traitement à la fois, en priorité basse : idéal pendant un jeu).

Clic droit sur l'icône : *Paramètres…*, *Fichiers récents* (si l'historique est
activé), *Ouvrir le journal*, *Annuler les tâches* et *Quitter*.

## Questions fréquentes

**Le menu n'apparaît pas.** Vérifiez qu'Orbelo tourne (icône près de l'horloge).
Pendant un glisser, la touche d'activation peut être enfoncée avant ou après le
début du glisser, bouton toujours enfoncé. Orbelo ne s'active pas quand un jeu ou
une vidéo plein écran est au premier plan, ni pour des éléments qui ne sont pas
de vrais fichiers (contenu d'un ZIP ouvert dans l'Explorateur, téléphone
connecté). Si Orbelo ou l'Explorateur est lancé en administrateur, Windows bloque
le glisser entre les deux (Orbelo l'indique par une notification) : utilisez
alors la sélection + Maj ou le clic droit, qui ne dépendent pas du glisser. Le
journal (*Ouvrir le journal*) indique chaque tentative (`ARMÉ`, `MASQUÉ : raison`).

**Orbelo ralentit-il mon ordinateur ?** Au repos, Orbelo attend les événements de
Windows sans rien calculer : pas de timer, pas de rendu, pas de réseau. Les
conversions utilisent des threads créés pour l'occasion et libérés à la fin. Le
Gestionnaire des tâches permet de le vérifier (processeur à 0 % au repos).

**Une conversion a échoué.** La notification donne la raison (fichier corrompu,
format protégé…). Le journal (clic droit sur l'icône, *Ouvrir le journal*)
contient le détail. Aucun fichier partiel n'est laissé.

**Formats non pris en charge** : voir la fin de la section « Ce que propose le menu ».
