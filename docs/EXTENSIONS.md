# Extensions prises en compte

<!-- Fichier généré par `cargo run -p engines --example extensions` ; un test vérifie qu'il reste à jour. -->

Le sous-menu « Orbelo » du clic droit est inscrit pour **614 extensions** (le répertoire d'extensions du projet), et pour les dossiers.

- **248** extensions ont de vraies conversions ou modifications ;
- **366** extensions n'ont que *Compresser en ZIP* : aucun décodeur hors ligne en Rust pur ne sait les lire (voir la fin de ce document).

Tout fichier ou dossier, quel que soit son type, peut être mis dans un ZIP (un seul ZIP pour toute la sélection). Le type est déduit de l'extension pour composer le menu, puis le **contenu** est vérifié au moment de la conversion.

## Conversions et modifications

| Famille | Extensions | Convertir en | Modifier |
|---|---|---|---|
| Image | `.jpg` `.jpeg` `.jpe` `.jfif` | PNG, PDF, WEBP, AVIF, ICO, TIFF, GIF, BMP, ZIP | Recadrer\*, Arrière-plan\*, Annoter\*, Redimensionner\*, Anonymiser\*, Compresser, Pivoter, Sans métadonnées |
| Image | `.png` `.apng` | JPG, PDF, WEBP, AVIF, ICO, TIFF, GIF, BMP, ZIP | Recadrer\*, Arrière-plan\*, Annoter\*, Redimensionner\*, Anonymiser\*, Compresser, Pivoter, Sans métadonnées |
| Image | `.gif` | JPG, PNG, PDF, WEBP, AVIF, ICO, TIFF, BMP, ZIP | Recadrer\*, Arrière-plan\*, Annoter\*, Redimensionner\*, Anonymiser\*, Pivoter |
| Image | `.webp` | JPG, PNG, PDF, AVIF, ICO, TIFF, GIF, BMP, ZIP | Recadrer\*, Arrière-plan\*, Annoter\*, Redimensionner\*, Anonymiser\*, Pivoter, Sans métadonnées |
| Image | `.bmp` `.dib` | JPG, PNG, PDF, WEBP, AVIF, ICO, TIFF, GIF, ZIP | Recadrer\*, Arrière-plan\*, Annoter\*, Redimensionner\*, Anonymiser\*, Pivoter |
| Image | `.tiff` `.tif` | JPG, PNG, PDF, WEBP, AVIF, ICO, GIF, BMP, ZIP | Recadrer\*, Arrière-plan\*, Annoter\*, Redimensionner\*, Anonymiser\*, Pivoter |
| Image | `.ico` `.cur` | JPG, PNG, PDF, WEBP, AVIF, TIFF, GIF, BMP, ZIP | Recadrer\*, Arrière-plan\*, Annoter\*, Redimensionner\*, Anonymiser\*, Pivoter |
| Image | `.jxl` `.tga` `.ppm` `.pgm` `.pbm` `.pnm` `.pam` `.qoi` `.hdr` `.exr` `.dds` | JPG, PNG, PDF, WEBP, AVIF, ICO, TIFF, GIF, BMP, ZIP | Recadrer\*, Arrière-plan\*, Annoter\*, Redimensionner\*, Anonymiser\* |
| Image vectorielle | `.svg` | JPG, PNG, WEBP, AVIF, ICO, TIFF, GIF, BMP, ZIP | — |
| Vidéo | `.mp4` `.m4v` `.mov` `.qt` | WAV, ZIP | — |
| Son | `.mp3` `.flac` `.m4a` `.aac` `.alac` `.ogg` `.oga` `.aif` `.aiff` `.aifc` `.caf` | WAV, ZIP | — |
| Texte et code | `.srt` `.vtt` `.ass` `.ssa` `.m3u` `.m3u8` `.pls` `.xspf` `.txt` `.text` `.rst` `.adoc` `.asciidoc` `.tex` `.latex` `.bib` `.log` `.nfo` `.readme` `.eml` `.vcf` `.vcard` `.ics` `.ifb` `.json` `.jsonl` `.ndjson` `.xml` `.xsd` `.xsl` `.xslt` `.yaml` `.yml` `.toml` `.ini` `.cfg` `.conf` `.bat` `.cmd` `.ps1` `.psm1` `.psd1` `.sh` `.bash` `.zsh` `.fish` `.inf` `.reg` `.desktop` `.py` `.pyw` `.pyi` `.ipynb` `.js` `.mjs` `.cjs` `.jsx` `.tsx` `.rs` `.go` `.zig` `.nim` `.c` `.h` `.cpp` `.cxx` `.cc` `.hpp` `.hxx` `.cs` `.fs` `.fsx` `.vb` `.java` `.kt` `.kts` `.scala` `.groovy` `.swift` `.m` `.mm` `.php` `.phtml` `.rb` `.erb` `.pl` `.pm` `.lua` `.r` `.jl` `.dart` `.ex` `.exs` `.erl` `.hrl` `.hs` `.lhs` `.clj` `.cljs` `.asm` `.s` `.nasm` `.vhdl` `.sv` `.css` `.scss` `.sass` `.less` `.vue` `.svelte` `.astro` `.jsp` `.asp` `.aspx` `.cshtml` `.env` `.properties` `.service` `.timer` `.sln` `.csproj` `.vcxproj` `.fsproj` `.gradle` `.lockfile` `.patch` `.diff` `.sql` `.pem` `.csr` `.asc` `.ovpn` `.gcode` `.scad` `.geojson` `.kml` `.gpx` `.fasta` `.fa` `.fastq` `.fq` `.sam` `.godot` `.tscn` `.tres` | PDF, Markdown, ZIP | — |
| PDF | `.pdf` | JPG, PNG, Texte, Markdown, ZIP | — |
| Document | `.xps` `.oxps` `.docx` `.docm` `.dotx` `.dotm` `.odt` `.ott` `.rtf` `.pptx` `.pptm` `.ppsx` `.ppsm` `.potx` `.potm` `.odp` `.otp` `.epub` `.fb2` `.html` `.htm` `.xhtml` | PDF, Texte, Markdown, ZIP | — |
| Markdown | `.md` `.markdown` `.mdown` `.mkd` `.mkdn` `.mdwn` `.mdtxt` `.mdtext` `.rmd` | PDF, Texte, HTML, DOCX, ZIP | — |
| Classeur | `.xls` `.xlsb` `.xlt` `.ods` `.ots` | CSV, XLSX, Markdown, ZIP | — |
| Classeur | `.xlsx` `.xlsm` `.xltx` `.xltm` | CSV, Markdown, ZIP | — |
| Tableau texte | `.csv` `.tsv` | PDF, XLSX, Markdown, ZIP | — |
| Archive | `.cbz` `.cb7` `.zip` `.7z` `.tar` `.gz` `.tgz` `.bz2` `.tbz2` `.tbz` `.xz` `.txz` `.lzma` `.apk` `.jar` `.war` `.ear` `.aab` `.ipa` | —, ZIP | Extraire |

\* une seule image à la fois : ouvre une fenêtre d'édition.

« Texte » extrait le texte seul (sans mise en page ni images). Les classeurs convertis gardent les valeurs des cellules (une formule devient son résultat). « WAV » produit un son PCM 16 bits ; pour une vidéo, c'est sa piste son. « Extraire » crée un nouveau dossier à côté de l'archive.

## ZIP seulement

`.avif` `.heic` `.heif` `.hif` `.icns` `.jp2` `.j2k` `.jpf` `.jpx` `.pcx` `.xbm` `.xpm` `.raw` `.dng` `.cr2` `.cr3` `.crw` `.nef` `.nrw` `.arw` `.srf` `.sr2` `.raf` `.orf` `.rw2` `.pef` `.srw` `.rwl` `.3fr` `.fff` `.iiq` `.x3f` `.pfm` `.svgz` `.eps` `.ps` `.ai` `.cdr` `.afdesign` `.psd` `.psb` `.xcf` `.kra` `.ora` `.afphoto` `.clip` `.sai` `.sai2` `.fig` `.sketch` `.xd` `.ase` `.aseprite` `.abr` `.pat` `.indd` `.idml` `.afpub` `.sla` `.mkv` `.avi` `.wmv` `.asf` `.webm` `.flv` `.f4v` `.mpeg` `.mpg` `.m2v` `.mpv` `.ts` `.mts` `.m2ts` `.vob` `.3gp` `.3g2` `.ogv` `.rm` `.rmvb` `.divx` `.xvid` `.mxf` `.braw` `.r3d` `.h264` `.h265` `.hevc` `.av1` `.wav` `.wave` `.opus` `.wma` `.amr` `.ac3` `.eac3` `.dts` `.mka` `.ape` `.wv` `.tta` `.au` `.snd` `.pcm` `.mid` `.midi` `.kar` `.flp` `.als` `.logicx` `.band` `.rpp` `.aup` `.aup3` `.sesx` `.cpr` `.prproj` `.aep` `.drp` `.fcpxml` `.sub` `.idx` `.sup` `.doc` `.dot` `.wpd` `.wps` `.pages` `.numbers` `.dif` `.slk` `.ppt` `.pps` `.pot` `.key` `.vsd` `.vsdx` `.vss` `.vssx` `.vst` `.vstx` `.mpp` `.mpt` `.mobi` `.azw` `.azw3` `.kfx` `.cbr` `.djvu` `.djv` `.emlx` `.msg` `.mbox` `.pst` `.ost` `.parquet` `.avro` `.orc` `.arrow` `.feather` `.zipx` `.rar` `.zst` `.tzst` `.lz` `.lzo` `.z` `.cab` `.arj` `.lzh` `.lha` `.ace` `.sit` `.sitx` `.cpio` `.ar` `.deb` `.rpm` `.001` `.r00` `.r01` `.iso` `.img` `.bin` `.cue` `.nrg` `.mdf` `.mds` `.dmg` `.sparseimage` `.sparsebundle` `.vhd` `.vhdx` `.vmdk` `.vdi` `.qcow` `.qcow2` `.ova` `.ovf` `.vmx` `.vbox` `.wim` `.esd` `.swm` `.exe` `.msi` `.msix` `.msixbundle` `.appx` `.appxbundle` `.com` `.app` `.pkg` `.appimage` `.flatpak` `.snap` `.elf` `.so` `.dylib` `.dll` `.ocx` `.sys` `.drv` `.cat` `.kext` `.lnk` `.url` `.bak` `.old` `.tmp` `.temp` `.dmp` `.core` `.lock` `.pid` `.dat` `.cache` `.pyc` `.class` `.v` `.wasm` `.plist` `.map` `.db` `.sqlite` `.sqlite3` `.db3` `.mdb` `.accdb` `.dbf` `.fdb` `.bson` `.dump` `.rdb` `.pcap` `.pcapng` `.cap` `.crt` `.cer` `.der` `.pfx` `.p12` `.p7b` `.p7c` `.pub` `.gpg` `.pgp` `.sig` `.rdp` `.ppk` `.obj` `.stl` `.fbx` `.dae` `.3ds` `.ply` `.gltf` `.glb` `.usd` `.usda` `.usdc` `.usdz` `.blend` `.max` `.ma` `.mb` `.c4d` `.lwo` `.lws` `.dwg` `.dxf` `.dwt` `.step` `.stp` `.iges` `.igs` `.sldprt` `.sldasm` `.slddrw` `.f3d` `.fcstd` `.3mf` `.amf` `.ifc` `.rvt` `.rfa` `.skp` `.ttf` `.otf` `.woff` `.woff2` `.eot` `.ttc` `.shp` `.shx` `.kmz` `.gpkg` `.las` `.laz` `.fits` `.fit` `.dcm` `.dicom` `.nii` `.h5` `.hdf` `.hdf5` `.nc` `.mat` `.sav` `.sps` `.dta` `.sas7bdat` `.bam` `.nes` `.sfc` `.smc` `.gb` `.gbc` `.gba` `.nds` `.n64` `.z64` `.v64` `.gcm` `.wbfs` `.xci` `.nsp` `.cia` `.pak` `.wad` `.pck` `.bsa` `.ba2` `.vpk` `.unity` `.unitypackage` `.uasset` `.umap` `.mcworld` `.mcpack` `.mcaddon` `.schem` `.schematic` `.rom` `.srm` `.state`

Ces formats demanderaient un décodeur absent en Rust pur (HEIC/HEIF, AVIF, JPEG 2000, RAW des appareils photo, PSD, Opus, WMA, RAR…), un format propriétaire fermé (DOC, PPT, Pages, Keynote…), ou ne sont pas des documents à convertir (programmes, bases de données, images disque, modèles 3D, polices…). Orbelo ne télécharge jamais rien : il ne les propose donc pas.
