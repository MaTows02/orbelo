# Orbelo — protocole de validation sur Windows (phases 2 à 5)

Ces tests ne peuvent être faits que sur un vrai Windows 10 ou 11 avec l'Explorateur.
L'application est compilée depuis Linux. Les versions 0.2 et 0.3 ont été essayées à la
main sur Windows sans remplir ce tableau (0.3 sur Windows 11 : menu radial et clic droit
classique fonctionnaient, les noms des actions manquaient dans le menu radial et Orbelo
n'était pas dans le menu court). La section M (version 0.4) n'a pas encore été essayée. Les moteurs de conversion et d'édition sont couverts par des tests
automatiques (`cargo test --release -p radial-core -p fileops -p engines -p settings -p install`),
dont `crates/engines/tests/formats.rs` qui convertit de vrais fichiers DOCX, ODT, RTF,
EPUB, PPTX, XLS, ODS, MP3, FLAC, M4A, OGG, AIFF, CAF, MP4, ZIP, 7z, TAR…
Remplissez la colonne « Résultat » et renvoyez le fichier avec le journal
`%LOCALAPPDATA%\Orbelo\orbelo.log`.

## Préparation

1. Copier `orbelo.exe` et le dossier `scripts\` dans un même dossier.
2. Lancer `orbelo.exe --verbose` (ou `orbelo.exe --console --verbose` depuis un terminal pour voir le journal en direct).
3. Une icône apparaît dans la zone de notification (clic gauche : paramètres ; clic droit :
   *Paramètres…*, *Fichiers récents* si l'historique est activé, *Ouvrir le journal*, *Quitter*).
   Les tests A à G utilisent les paramètres par défaut : supprimer
   `%LOCALAPPDATA%\Orbelo\settings.ini` avant de commencer.

Geste à utiliser : **commencer** le glisser d'un fichier, **puis** appuyer sur Maj tout en gardant le bouton enfoncé.
Le menu apparaît autour du curseur. Relâcher le bouton sur un segment pour choisir ; relâcher au centre pour annuler.

## A. Mécanisme principal

| # | Scénario | Attendu | Résultat |
|---|---|---|---|
| A1 | Glisser 1 PDF depuis l'Explorateur, puis Maj | Menu « JPG / PNG / Texte », centre « PDF » | |
| A2 | Idem depuis le **bureau** | Idem | |
| A3 | Glisser 5 images (sélection multiple) | Menu images, centre « 5 fichiers » ; page Modifier sans Recadrer ni Arrière-plan | |
| A4 | Sélection mixte (PDF + JPG) | Menu « JPG / PNG » seulement | |
| A5 | Dossier, ou fichier .heic | Menu avec « ZIP » seulement | |
| A6 | Survoler les segments lentement puis vite | Le segment survolé change instantanément, sans saut ni retard visible | |
| A7 | Pendant le menu, appuyer sur Ctrl | Bascule Convertir ⇄ Modifier | |
| A8 | Relâcher sur un segment | Menu disparaît ; l'action s'exécute (voir E) ; l'original n'est jamais modifié | |
| A9 | Relâcher au centre | Menu disparaît, aucune action, `annulé` dans le journal | |
| A10 | Échap pendant le menu | Le glisser est annulé, menu disparaît | |
| A11 | Sortir du menu en continuant à glisser, déposer dans un autre dossier | Le menu disparaît dès la sortie ; le dépôt normal (copie/déplacement) fonctionne comme d'habitude | |
| A12 | Relâcher Maj pendant que le menu est ouvert | Le menu reste ouvert (choix assumé) | |
| A13 | Nom de fichier Unicode (`été 2026 — 日本.pdf`) et chemin > 260 caractères | Fichier reconnu ; chemin exact dans le journal (`--verbose`) | |
| A14 | Glisser depuis un ZIP ouvert dans l'Explorateur, ou un téléphone | Pas de menu (limite connue : éléments virtuels sans CF_HDROP) | |

## B. Non-régression du comportement Windows

| # | Scénario | Attendu | Résultat |
|---|---|---|---|
| B1 | Glisser-déposer normal **sans** Maj entre deux dossiers | Aucun changement, aucun menu | |
| B2 | Maj + glisser vers un autre dossier du même disque, **sans** survoler le menu (appuyer Maj avant de commencer le glisser) | Déplacement natif Windows inchangé | |
| B3 | Après A8 : le fichier source est-il toujours à sa place ? | Oui (Orbelo renvoie COPIE, jamais DÉPLACEMENT) | |
| B4 | Maj + sélection de texte à la souris dans le Bloc-notes / un navigateur | Aucun menu visible, sélection normale | |
| B5 | Maj + clic dans une liste de l'Explorateur (sélection étendue) | Comportement normal, aucun menu | |
| B6 | Saisie de majuscules au clavier pendant 1 min | Aucun effet, aucun ralentissement | |
| B7 | Jeu ou vidéo en plein écran, Maj + clic maintenu | Aucun menu (`plein écran` dans le journal) | |
| B8 | Explorateur lancé en administrateur | À noter (UIPI peut bloquer le glisser vers Orbelo) | |

## C. Écrans et DPI

| # | Scénario | Attendu | Résultat |
|---|---|---|---|
| C1 | Écran à 100 %, 150 %, 200 % | Menu net, taille proportionnelle | |
| C2 | Deux écrans à DPI différents, ouvrir sur chacun | Bonne taille sur chaque écran | |
| C3 | Ouvrir près d'un bord / d'un coin | Menu repoussé dans l'écran, pas coupé | |
| C4 | Écran 120/144/240 Hz | Survol fluide | |
| C5 | Thème clair puis sombre | Couleurs adaptées, accent Windows utilisé | |

## E. Conversions et actions directes

Après chaque action : une notification annonce le résultat ; cliquer dessus ouvre
l'Explorateur avec le fichier sélectionné. Le dossier ne doit contenir **aucun**
fichier `.orbelo-*.tmp` résiduel.

| # | Scénario | Attendu | Résultat |
|---|---|---|---|
| E1 | PDF de 1 page → JPG | `Document.jpg` à côté, ~1240×1754 pour un A4 | |
| E2 | PDF de 12 pages → PNG | `Document - page 01.png` … `page 12.png`, infobulle de l'icône « traitement n/12 » pendant le travail | |
| E3 | PDF → Texte | `Document.txt` lisible dans le Bloc-notes (accents, €) | |
| E4 | 3 images → PDF | Un seul `Image1.pdf`, 3 pages dans l'ordre de la sélection | |
| E5 | PNG transparent → JPG | Fond blanc, pas de noir | |
| E6 | PNG → ICO | Icône multi-tailles visible dans l'Explorateur (affichage Grandes icônes) | |
| E7 | SVG → PNG | Rendu net, texte présent (polices système) | |
| E8 | Photo JPG → Compresser | `Photo Compressed.jpg` plus petit, gain affiché dans la notification ; rejouer sur ce fichier → « déjà optimisé », aucun fichier créé | |
| E9 | Photo de téléphone (portrait, GPS) → Sans métadonnées | `Photo No Metadata.jpg` : Propriétés > Détails sans GPS ni appareil ; photo toujours à l'endroit ; taille ≈ identique | |
| E10 | Photo → Pivoter | `Photo Rotated.jpg` tourné d'un quart de tour horaire | |
| E11 | Convertir deux fois de suite le même fichier | `Document.jpg` puis `Document (2).jpg`, rien d'écrasé | |
| E12 | Fichier renommé en .jpg mais corrompu | Notification « échec » lisible, l'application continue | |
| E13 | Grosse conversion (PDF 100 pages) puis icône > « Annuler les tâches en cours » | Arrêt rapide, notification « annulé », pas de temporaire | |
| E14 | Dossier en lecture seule (ex. `C:\Windows`) | Notification « accès refusé », rien de créé | |

## F. Éditeurs natifs (une seule image glissée, page Modifier)

| # | Scénario | Attendu | Résultat |
|---|---|---|---|
| F1 | Choisir « Recadrer » | Fenêtre « Recadrer — nom.jpg » ouverte au premier plan **et** active (noter dans le journal `premier plan accordé/refusé`) | |
| F2 | Si F1 indique « refusé » | La fenêtre est visible au-dessus des autres ; un clic l'active ; elle redevient une fenêtre normale ensuite | |
| F3 | Recadrage : tirer coins, bords, déplacer, tirer une nouvelle zone hors de la sélection | Suivi fluide, zone extérieure assombrie, dimensions en pixels exactes en bas | |
| F4 | Ratios 1:1, 16:9, 9:16, 4:3, 3:4, puis Libre ; Réinitialiser | Sélection maximale centrée au bon ratio ; coins gardent le ratio | |
| F5 | Flèches (Maj = ×10), Entrée, Échap | Déplacement au pixel ; Entrée valide ; Échap ferme sans rien créer | |
| F6 | Valider le recadrage | `nom Cropped.jpg` aux dimensions affichées ; notification | |
| F7 | Choisir « Arrière-plan » | Aperçu avec fond Sable, marges, coins arrondis, ombre | |
| F8 | Préréglages, « + » (sélecteur de couleur Windows), Dégradé, formats Auto/1:1/16:9/9:16/4:5, curseurs Marges/Coins/Ombre | Aperçu mis à jour à chaque changement sans saccade gênante ; dimensions finales affichées sous l'aperçu | |
| F9 | Exporter PNG | `nom With Background.png` aux dimensions annoncées | |
| F10 | Image de 6000×4000 ou plus | Fenêtre immédiate avec « Chargement… », aperçu en moins de 1 à 2 s (ligne `ÉDITEUR aperçu … décodé en … ms`) | |
| F11 | Fermer l'éditeur | Ligne `MÉMOIRE (éditeur fermé)` : la mémoire privée redescend près de la valeur de repos | |
| F12 | Écran 150 %/200 %, déplacer la fenêtre entre deux écrans à DPI différents | Texte et contrôles nets et proportionnés | |
| F13 | Thème sombre puis clair (relancer l'éditeur) | Barre de titre et panneau adaptés | |
| F14 | Choisir « Redimensionner » | Champs largeur × hauteur à la taille d'origine, « Proportions liées » actif | |
| F15 | Cliquer dans un champ, taper 800, Tab, Retour arrière, Entrée, Échap | L'autre dimension suit pendant la frappe ; Tab passe à l'autre champ ; Entrée valide le champ sans fermer | |
| F16 | Préréglages 25 %…200 %, 3840…800 px ; délier les proportions et changer la hauteur | Dimensions exactes ; l'aperçu montre la déformation ; avertissement « Agrandissement » au-delà de l'original | |
| F17 | Saisir 99999 × 99999 | « Trop grand : 268 mégapixels au maximum » ; Redimensionner ne fait rien | |
| F18 | Qualité « Pixels nets » sur une capture agrandie à 200 % ; valider | `nom Resized.png` aux dimensions demandées, pixels nets sans flou | |
| F19 | Choisir « Anonymiser » sur une capture contenant du texte | Curseur en croix sur l'image ; mode « Masque noir » sélectionné | |
| F20 | Tracer 3 zones ; cliquer une zone ; Suppr ; Ctrl+Z ; « Tout effacer » | Zones appliquées pour de vrai dans l'aperçu ; la zone cliquée est surlignée et Suppr la retire ; Ctrl+Z retire la dernière | |
| F21 | Modes Pixeliser et Flouter, puis Anonymiser | `nom Redacted.png` : zones illisibles ; aucune métadonnée EXIF (vérifier les propriétés du fichier : ni GPS, ni miniature) | |
| F22 | Choisir « Annoter » | Panneau Outil / Couleur / Épaisseur ; journal `ÉDITEUR aperçu … décodé en … ms` (polices comprises) | |
| F23 | Flèche, Cadre, Surligner, Crayon : tracer sur l'image | Esquisse pendant le tracé, rendu définitif au relâchement ; le surligneur laisse le texte noir lisible | |
| F24 | Texte : cliquer, taper « Étape 1 : Valider », Retour arrière, Entrée ; puis un second texte et Échap | Le texte suit la frappe avec un curseur ; Entrée le fixe sans fermer la fenêtre ; Échap abandonne le second | |
| F25 | Numéro : cliquer 3 fois ; Ctrl+Z ; cliquer encore | Pastilles 1, 2, 3 ; Ctrl+Z retire la 3 ; la suivante reprend à 3 | |
| F26 | Couleurs et épaisseurs, puis Enregistrer | `nom Annotated.jpg` : annotations identiques à l'aperçu (même police Segoe UI), à la même place | |

## G. Scénario de validation du cahier des charges

| # | Étape | Attendu | Résultat |
|---|---|---|---|
| G1 | Couper le réseau (mode avion) | — | |
| G2 | `Document.pdf` → JPG | `Document.jpg` | |
| G3 | `Document.jpg` → Recadrer → 1:1 → Recadrer | `Document Cropped.jpg` carré | |
| G4 | `Document Cropped.jpg` → Arrière-plan → couleur personnalisée, marges, coins, ombre → Exporter PNG | `Document Cropped With Background.png` | |
| G5 | Vérifier : originaux intacts, aucun temporaire, aucune connexion (`Get-NetTCPConnection -OwningProcess (Get-Process orbelo).Id`) | Vide | |

Ce même enchaînement (sans l'interface) est vérifié automatiquement par le test
`scenario_de_validation` de `crates/engines/tests/conversions.rs`.

## H. Identité, paramètres, notifications et langues (phase 5)

| # | Scénario | Attendu | Résultat |
|---|---|---|---|
| H1 | Explorateur : `orbelo.exe` en grandes icônes, puis Propriétés > Détails | Icône Orbelo nette ; description « Orbelo », version 0.1.0, « Licence MIT » | |
| H2 | Zone de notification avec barre des tâches sombre, puis claire (Paramètres Windows > Personnalisation > Couleurs) | L'icône change de variante sans redémarrer, lisible dans les deux cas | |
| H3 | Premier lancement (sans `settings.ini`) | Notification « Orbelo est prêt » avec le geste et un bouton Paramètres ; `settings.ini` créé | |
| H4 | Ouvrir un menu radial | Une icône au-dessus de chaque libellé, nette à 100 %, 150 % et 200 % | |
| H5 | Relancer `orbelo.exe` alors qu'il tourne | Pas de seconde instance ; la fenêtre des paramètres s'ouvre au premier plan | |
| H6 | Paramètres : Thème Sombre puis Clair, puis accent Corail | Fenêtre, menu radial, éditeurs et notifications suivent ; segment survolé corail | |
| H7 | Touche d'activation Alt ; glisser un fichier puis Alt | Le menu s'ouvre avec Alt, plus avec Maj ; « Changer de page » ne propose pas Alt | |
| H8 | Taille Grand puis Compact ; transparence Forte ; animation Aucune | Menu plus grand / plus petit ; fond plus transparent, texte opaque ; apparition sans fondu | |
| H9 | Actions : masquer PNG, étoile sur BMP ; glisser une photo | PNG absent ; BMP en premier segment de Convertir | |
| H10 | Fichiers : Qualité 75 ; dossier choisi (Choisir…) ; nommage français ; Compresser puis Pivoter une photo | Résultats dans le dossier choisi, `photo compressé.jpg`, `photo pivoté.jpg` | |
| H11 | Supprimer le dossier choisi, puis convertir | Résultat créé à côté de l'original | |
| H12 | Historique activé ; 3 conversions ; menu *Fichiers récents* ; Effacer ; désactiver | Les 3 fichiers listés, clic = Explorateur avec le fichier sélectionné ; `history.txt` supprimé | |
| H13 | Démarrer avec Windows : activé, fermer la session, la rouvrir | Orbelo tourne (icône présente), aucune fenêtre ; désactivé : ne démarre plus | |
| H14 | Langue English | Paramètres, menu radial, éditeurs, notifications et menu de l'icône en anglais ; Langue Système : suit Windows | |
| H15 | Convertir 30 images en PNG | Notification après ~300 ms : « Conversion en PNG », barre et « n / 30 » qui avancent, puis résultat avec Ouvrir / Afficher dans le dossier | |
| H16 | Pendant H15, bouton Annuler | Arrêt rapide ; notification « annulé » avec le nombre de fichiers déjà créés | |
| H17 | Conversion d'un seul petit fichier | Pas de notification de progression, seulement le résultat | |
| H18 | Fichier corrompu renommé en `.jpg` → PNG | Notification d'échec (pastille rouge), restée 12 s, message lisible | |
| H19 | Notifications « Erreurs seulement », puis « Aucune » | Seuls les échecs, puis rien | |
| H20 | Jeu ou vidéo en plein écran pendant une conversion lancée juste avant | Aucune notification par-dessus | |
| H21 | Mode faible impact, 30 images ; Gestionnaire des tâches > Détails | Un seul thread de travail, priorité basse ; pas de notification de progression | |
| H22 | Mode faible consommation ; Gestionnaire des tâches, colonne « Mode efficacité » | Threads de travail en EcoQoS pendant la tâche (colonne pouvant n'afficher que le processus) | |
| H23 | Accélération matérielle Désactivée puis Activée | Menu, éditeurs et fenêtres s'affichent dans les deux cas (journal : « rendu du menu : … ») | |
| H24 | Éditer `settings.ini` à la main avec une valeur invalide (`theme = violet`) puis relancer | Démarrage normal, thème Système | |

## I. Installateur, version portable, désinstallation

| # | Action | Attendu | Résultat |
|---|---|---|---|
| I1 | Lancer `Orbelo-Setup-<v>.exe` depuis un compte standard | Aucune demande d'élévation (UAC) ; fenêtre lisible à 100 %, 150 %, 200 % | |
| I2 | Installer avec les options par défaut | Fichiers dans `%LOCALAPPDATA%\Programs\Orbelo` ; raccourci menu Démarrer ; Orbelo lancé ; icône dans la zone de notification | |
| I3 | Paramètres > Applications | « Orbelo » présent, avec icône, version, éditeur, taille | |
| I4 | Relancer l'installateur pendant qu'Orbelo tourne | Orbelo fermé proprement, fichiers remplacés, relancé | |
| I5 | `Orbelo-Setup-<v>.exe /S --no-launch` en ligne de commande | Code de sortie 0, aucune fenêtre | |
| I6 | Installer dans un dossier choisi (« Parcourir… »), case « Bureau » cochée | Fichiers dans ce dossier, raccourci Bureau créé | |
| I7 | Désinstaller depuis Paramètres > Applications, répondre Non à « Supprimer aussi vos paramètres » | Raccourcis, clé Run, inscription et fichiers installés supprimés ; `%LOCALAPPDATA%\Orbelo` conservé ; aucune copie restante dans `%TEMP%` (`Orbelo-uninstall-*.exe`) | |
| I8 | Réinstaller puis désinstaller en répondant Oui | `%LOCALAPPDATA%\Orbelo` supprimé | |
| I9 | Désinstaller avec un fichier personnel ajouté dans le dossier d'installation | Ce fichier et le dossier sont conservés | |
| I10 | Décompresser `Orbelo-<v>-portable.zip`, lancer `orbelo.exe` | Paramètres et journal écrits dans `orbelo-data\`, rien dans `%LOCALAPPDATA%\Orbelo` | |
| I11 | Version portable : `orbelo.exe --uninstall` | Message « version portable », rien n'est supprimé | |
| I12 | Couper le réseau, installer et utiliser | Tout fonctionne ; aucune connexion (Moniteur de ressources > Réseau) | |

## J. Menu sur la sélection et clic droit (version 0.2)

| # | Action | Attendu | Résultat |
|---|---|---|---|
| J1 | Explorateur : sélectionner une photo, appuyer et relâcher Maj | Menu sous le curseur ; survol en surbrillance ; clic sur PNG : fichier créé | |
| J2 | Idem sur le Bureau, avec 3 fichiers sélectionnés | Menu « 3 fichiers » | |
| J3 | Maj + clic pour étendre une sélection | Aucun menu | |
| J4 | Taper une majuscule dans le champ de recherche ou en renommant | Aucun menu | |
| J5 | Menu ouvert au clic : Échap ; clic ailleurs ; clic droit sur le menu ; Ctrl | Fermé ; fermé ; page changée ; page changée | |
| J6 | Menu au clic, choisir Recadrer | L'éditeur s'ouvre au premier plan | |
| J7 | Windows 11 : clic droit sur une photo > Afficher plus d'options > Orbelo > Convertir en > PNG | PNG créé | |
| J8 | Clic droit sur 5 photos > Orbelo > Convertir en > PDF | **Un seul** PDF de 5 pages | |
| J9 | Clic droit avec Orbelo quitté | Orbelo démarre et exécute l'action | |
| J10 | Paramètres : désactiver « Clic droit de l'Explorateur » | Le sous-menu disparaît | |
| J11 | Masquer l'action BMP dans *Actions* | BMP absent du clic droit | |
| J12 | Maj tenue **avant** de commencer à glisser | Le menu s'ouvre au début du glisser | |
| J13 | Lancer Orbelo en administrateur | Notification « lancé en administrateur » | |
| J14 | Désinstaller | Sous-menu du clic droit retiré | |

## K. Nouveaux formats (version 0.3)

| # | Action | Attendu | Résultat |
|---|---|---|---|
| K1 | Document Word (.docx) > Convertir > PDF, puis Texte | PDF lisible et .txt avec le texte du document | |
| K2 | Classeur .xlsx à plusieurs feuilles > CSV | Un CSV par feuille (« Classeur - Feuille1.csv »), ouvert correctement par Excel | |
| K3 | Fichier .csv > XLSX | Classeur ouvert par Excel, nombres reconnus | |
| K4 | Musique .mp3 / .m4a > WAV | WAV lisible par le Lecteur multimédia, même durée | |
| K5 | Vidéo .mp4 de téléphone > WAV | Son de la vidéo | |
| K6 | Archive .zip ou .7z > Modifier > Extraire | Nouveau dossier à côté, contenu identique | |
| K7 | Dossier > ZIP ; 5 fichiers > ZIP | « Dossier.zip » ; un seul ZIP nommé d'après le dossier parent | |
| K8 | Photo .heic | Seul « ZIP » est proposé | |

## L. Clic droit sous Windows 11 (version 0.3)

| # | Action | Attendu | Résultat |
|---|---|---|---|
| L1 | Clic droit sur un dossier > Afficher plus d'options | Orbelo > Compresser en ZIP | |
| L2 | Clic droit sur un .exe (type sans conversion) | Orbelo > Compresser en ZIP | |
| L3 | Paramètres > Menu radial > activer « Menu complet de Windows 11 » | L'Explorateur redémarre ; le clic droit affiche directement le menu complet avec Orbelo | |
| L4 | Désactiver l'option | L'Explorateur redémarre ; menu court de Windows 11 rétabli | |
| L5 | Windows 10 | L'option n'est pas affichée | |

## M. Version 0.4

| # | Action | Attendu | Résultat |
|---|---|---|---|
| M1 | Glisser une photo + Maj | Chaque segment affiche son nom (PNG, PDF…) sous l'icône ; le centre affiche l'action survolée | |
| M2 | Idem en 125 %, 150 % et 200 % d'échelle | Noms lisibles, non coupés | |
| M3 | Windows 11 : installer avec la case « menu court » cochée | Une demande UAC ; après acceptation, clic droit sur une photo > **Orbelo** dans le menu court, avec ses sous-menus | |
| M4 | Clic droit > Orbelo > Convertir en > PNG | Nouveau fichier PNG à côté ; une seule notification pour plusieurs fichiers sélectionnés | |
| M5 | Clic droit sur un dossier, puis sur un .exe | Orbelo > Compresser en ZIP | |
| M6 | Afficher d'autres options | Orbelo n'y est plus (pas de doublon) | |
| M7 | Refuser l'UAC à l'installation | Installation terminée avec un avertissement ; Orbelo dans *Afficher d'autres options* | |
| M8 | Paramètres > décocher « Orbelo dans le menu court » | UAC ; Orbelo quitte le menu court et revient dans *Afficher d'autres options* | |
| M9 | Masquer une action dans Paramètres > Actions, puis clic droit | L'action n'est plus dans le menu court | |
| M10 | Désinstaller | Paquet retiré (`Get-AppxPackage Orbelo.ShellMenu` ne renvoie rien), plus d'Orbelo au clic droit | |
| M11 | Fichier .md > PDF, HTML, DOCX, Texte | PDF mis en page ; HTML ouvert dans le navigateur ; DOCX ouvert dans Word avec titres et listes | |
| M12 | .docx, .html, .csv, .xlsx, .pdf, .txt > Markdown | Fichier .md lisible, structure reprise (titres, listes, tableaux) | |

## D. Mesures (scripts)

| # | Mesure | Commande | Objectif | Résultat |
|---|---|---|---|---|
| D1 | CPU/RAM au repos, 10 min, sans toucher | `scripts\measure-idle.ps1 -Minutes 10` | CPU < 0,1 %, RAM privée 5–20 Mo, 0 socket | |
| D2 | Idem en tapant au clavier | idem | CPU < 0,1 % | |
| D3 | Latence d'apparition (faire 20 ouvertures) | `scripts\latency-report.ps1` | total < 50 ms | |
| D4 | Démarrage | ligne `DÉMARRAGE` du journal | < 1 s | |
| D5 | Trace ETW au repos (console admin) | `scripts\wpr-idle.ps1` | ~0 changement de contexte au repos strict | |
| D6 | Comparaison rendu logiciel / GPU | relancer avec `--gpu`, refaire D1 et D3 | choisir le meilleur | |
| D7 | RAM après 200 ouvertures | ligne `MÉMOIRE (repos)` | pas de croissance continue | |
| D8 | RAM après une conversion | ligne `MÉMOIRE (après tâche)` | retour proche du repos (aucun thread ni moteur résident) | |
| D9 | Temps des conversions | lignes `TÂCHE … en … ms` | à relever (PDF → JPG, photo → AVIF, compression) | |
| D10 | Taille de l'exécutable et démarrage | `DÉMARRAGE` | < 1 s malgré ~13 Mo d'exécutable | |
| D11 | RAM après ouverture puis fermeture des paramètres | lignes `MÉMOIRE (paramètres fermés)` | retour proche du repos | |
| D12 | CPU au repos avec les paramètres ouverts sans les toucher | Gestionnaire des tâches | ~0 % (dessin seulement sur événement) | |

Configuration de test (à remplir) : processeur, RAM, GPU, Windows (version/build), écrans (résolution, DPI, fréquence).
