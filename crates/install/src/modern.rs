//! Menu court du clic droit de Windows 11.
//!
//! Windows 11 n'affiche dans son menu court que les commandes d'applications
//! dotées d'une identité de paquet. Orbelo en obtient une sans Microsoft Store
//! ni certificat : un **paquet clairsemé non signé** (« sparse package »,
//! éditeur marqué de l'OID réservé aux paquets non signés), dont le contenu
//! reste le dossier d'installation (`ExternalLocation`). Ce paquet déclare :
//! - `orbelo_shell.dll`, petite extension `IExplorerCommand` chargée dans un
//!   processus de substitution (`dllhost.exe`), jamais dans l'Explorateur ;
//! - le verbe « Orbelo » pour tous les fichiers (`*`) et les dossiers.
//!
//! Windows n'inscrit un paquet non signé contenant du code qu'avec les droits
//! administrateur : l'activation demande une fois l'accord de l'utilisateur
//! (UAC). Sans ce paquet, ou sous Windows 10, le sous-menu classique reste en
//! place.
//!
//! La DLL ne connaît pas les moteurs : `orbelo.exe` écrit à côté d'elle le
//! fichier [`MENU_FILE`] (sous-menus déjà traduits, actions masquées exclues),
//! que la DLL relit quand il change.

use crate::{MenuNode, FOLDER_MENU, PRODUCT, RUN_ARG};
use std::collections::HashMap;
use std::path::Path;

/// Nom du paquet.
pub const PACKAGE_NAME: &str = "Orbelo.ShellMenu";
/// Éditeur : l'OID 2.25.311729368913984317654407730594956997722 = 1 marque un
/// paquet non signé (exigé par Windows pour l'inscrire sans signature).
pub const PUBLISHER: &str = "CN=Orbelo, OID.2.25.311729368913984317654407730594956997722=1";
/// CLSID de la commande « Orbelo » (extension `IExplorerCommand`).
pub const CLSID: &str = "ea35cbf4-e86f-4358-a025-30c6b1e241f6";
/// Valeur numérique de [`CLSID`].
pub const CLSID_U128: u128 = 0xea35cbf4_e86f_4358_a025_30c6b1e241f6;
/// Nom de la DLL, dans le dossier d'`orbelo.exe`.
pub const DLL: &str = "orbelo_shell.dll";
/// Fichier des sous-menus, dans le dossier d'`orbelo.exe`.
pub const MENU_FILE: &str = "orbelo-menu.txt";
/// Fichier du paquet, dans le dossier des données.
pub const MSIX_FILE: &str = "Orbelo.ShellMenu.msix";
/// Révision du manifeste : à incrémenter quand [`manifest`] change, pour que
/// le paquet soit réinscrit lors d'une mise à jour.
pub const MANIFEST_REVISION: u32 = 1;
/// Premier numéro de version (build) de Windows 11.
pub const WINDOWS_11_BUILD: u32 = 22000;
const MAGIC: &str = "ORBELO-MENU 1";

/// Clé de sous-menu d'un élément sélectionné : extension en minuscules, ou
/// [`FOLDER_MENU`] pour un dossier.
pub fn menu_key(path: &Path, is_dir: bool) -> String {
    if is_dir {
        return FOLDER_MENU.to_string();
    }
    path.extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Texte de [`MENU_FILE`]. Les extensions qui ont le même sous-menu le
/// partagent (une soixantaine de sous-menus distincts pour 600 extensions).
pub fn menu_file_text(menus: &[(String, Vec<MenuNode>)]) -> String {
    fn nodes(items: &[MenuNode], depth: usize, out: &mut String) {
        for n in items {
            match n {
                MenuNode::Item {
                    label,
                    action,
                    separator_before,
                } => out.push_str(&format!(
                    "N\t{depth}\t{}\t{}\t{}\n",
                    u8::from(*separator_before),
                    clean(action),
                    clean(label)
                )),
                MenuNode::Sub {
                    label,
                    items,
                    separator_before,
                } => {
                    out.push_str(&format!(
                        "N\t{depth}\t{}\t\t{}\n",
                        u8::from(*separator_before),
                        clean(label)
                    ));
                    nodes(items, depth + 1, out);
                }
            }
        }
    }
    let mut distinct: Vec<&Vec<MenuNode>> = Vec::new();
    let mut keys: Vec<Vec<&str>> = Vec::new();
    for (key, items) in menus {
        if items.is_empty() {
            continue;
        }
        let i = match distinct.iter().position(|d| *d == items) {
            Some(i) => i,
            None => {
                distinct.push(items);
                keys.push(Vec::new());
                distinct.len() - 1
            }
        };
        keys[i].push(key);
    }
    let mut out = format!("{MAGIC}\n");
    for (items, keys) in distinct.iter().zip(&keys) {
        out.push_str("M\n");
        nodes(items, 0, &mut out);
        out.push_str(&format!("K\t{}\n", keys.join("\t")));
    }
    out
}

/// Contenu de [`MENU_FILE`] relu par la DLL.
#[derive(Debug, Default, PartialEq)]
pub struct MenuFile {
    menus: Vec<Vec<MenuNode>>,
    by_key: HashMap<String, usize>,
}

impl MenuFile {
    /// Lit le texte de [`menu_file_text`] ; `None` s'il est illisible.
    pub fn parse(text: &str) -> Option<MenuFile> {
        let mut lines = text.lines();
        if lines.next()?.trim_start_matches('\u{feff}') != MAGIC {
            return None;
        }
        let mut file = MenuFile::default();
        // Pile des listes en cours : [racine, sous-menu, sous-sous-menu…].
        let mut stack: Vec<Vec<MenuNode>> = Vec::new();
        // Libellé et séparateur des sous-menus ouverts (stack[1..]).
        let mut open: Vec<(String, bool)> = Vec::new();
        fn close(stack: &mut Vec<Vec<MenuNode>>, open: &mut Vec<(String, bool)>, depth: usize) {
            while stack.len() > depth + 1 {
                let items = stack.pop().unwrap_or_default();
                let (label, separator_before) = open.pop().unwrap_or_default();
                if let Some(parent) = stack.last_mut() {
                    parent.push(MenuNode::Sub {
                        label,
                        items,
                        separator_before,
                    });
                }
            }
        }
        for line in lines {
            let f: Vec<&str> = line.split('\t').collect();
            match f[0] {
                "M" => {
                    stack = vec![Vec::new()];
                    open.clear();
                }
                "N" if f.len() == 5 && !stack.is_empty() => {
                    let depth: usize = f[1].parse().ok()?;
                    if depth >= stack.len() {
                        return None;
                    }
                    close(&mut stack, &mut open, depth);
                    let sep = f[2] == "1";
                    if f[3].is_empty() {
                        open.push((f[4].to_string(), sep));
                        stack.push(Vec::new());
                    } else {
                        stack.last_mut()?.push(MenuNode::Item {
                            label: f[4].to_string(),
                            action: f[3].to_string(),
                            separator_before: sep,
                        });
                    }
                }
                "K" if !stack.is_empty() => {
                    close(&mut stack, &mut open, 0);
                    let idx = file.menus.len();
                    file.menus.push(stack.pop().unwrap_or_default());
                    for k in &f[1..] {
                        file.by_key.insert(k.to_string(), idx);
                    }
                    stack.clear();
                }
                "" => {}
                _ => return None,
            }
        }
        Some(file)
    }

    /// Sous-menu d'une sélection (clés de [`menu_key`]) : celui de la clé
    /// commune, sinon les seules commandes communes à toutes les clés (comme
    /// le menu radial : en pratique « Compresser en ZIP »). Vide si une clé
    /// est inconnue.
    pub fn menu_for(&self, keys: &[String]) -> Vec<MenuNode> {
        let mut idx: Vec<usize> = Vec::new();
        for k in keys {
            match self.by_key.get(k) {
                Some(&i) => {
                    if !idx.contains(&i) {
                        idx.push(i)
                    }
                }
                None => return Vec::new(),
            }
        }
        let Some((&first, rest)) = idx.split_first() else {
            return Vec::new();
        };
        if rest.is_empty() {
            return self.menus[first].clone();
        }
        fn actions(items: &[MenuNode], out: &mut Vec<String>) {
            for n in items {
                match n {
                    MenuNode::Item { action, .. } => out.push(action.clone()),
                    MenuNode::Sub { items, .. } => actions(items, out),
                }
            }
        }
        let common: Vec<String> = rest.iter().fold(
            {
                let mut a = Vec::new();
                actions(&self.menus[first], &mut a);
                a
            },
            |acc, &i| {
                let mut a = Vec::new();
                actions(&self.menus[i], &mut a);
                acc.into_iter().filter(|x| a.contains(x)).collect()
            },
        );
        fn keep(items: &[MenuNode], common: &[String]) -> Vec<MenuNode> {
            let mut out: Vec<MenuNode> = Vec::new();
            for n in items {
                match n {
                    MenuNode::Item { action, .. } if common.contains(action) => out.push(n.clone()),
                    MenuNode::Sub {
                        label,
                        items,
                        separator_before,
                    } => {
                        let items = keep(items, common);
                        if !items.is_empty() {
                            out.push(MenuNode::Sub {
                                label: label.clone(),
                                items,
                                separator_before: *separator_before,
                            });
                        }
                    }
                    _ => {}
                }
            }
            // Pas de séparateur en tête de liste.
            if let Some(
                MenuNode::Item {
                    separator_before, ..
                }
                | MenuNode::Sub {
                    separator_before, ..
                },
            ) = out.first_mut()
            {
                *separator_before = false;
            }
            out
        }
        keep(&self.menus[first], &common)
    }
}

/// Arguments `--run <action> "<fichier>"…` pour `files`, découpés pour que
/// chaque ligne de commande (avec `exe`) reste sous la limite de Windows
/// (32 767 caractères) ; l'instance en cours regroupe les envois.
pub fn run_arguments(exe: &Path, action: &str, files: &[String]) -> Vec<String> {
    const LIMIT: usize = 30_000;
    let base = exe.as_os_str().len() + 3;
    let head = format!("{RUN_ARG} {action}");
    let mut out = Vec::new();
    let mut cur = head.clone();
    let mut n = 0;
    for f in files {
        // Une barre oblique inverse finale (« C:\ ») échapperait le guillemet.
        let tail = f.len() - f.trim_end_matches('\\').len();
        let arg = format!(" \"{f}{}\"", "\\".repeat(tail));
        if n > 0 && base + cur.len() + arg.len() > LIMIT {
            out.push(std::mem::replace(&mut cur, head.clone()));
            n = 0;
        }
        cur.push_str(&arg);
        n += 1;
    }
    if n > 0 {
        out.push(cur);
    }
    out
}

/// Version de paquet (4 nombres) pour la version du produit `x.y.z`.
pub fn package_version(version: &str) -> String {
    let mut parts: Vec<u32> = version
        .split(['.', '-'])
        .take(3)
        .map(|p| p.parse().unwrap_or(0))
        .collect();
    parts.resize(3, 0);
    format!("{}.{}.{}.{MANIFEST_REVISION}", parts[0], parts[1], parts[2])
}

/// Manifeste `AppxManifest.xml` du paquet clairsemé.
pub fn manifest(version: &str) -> String {
    let clsid = CLSID;
    let v = package_version(version);
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10"
  xmlns:desktop4="http://schemas.microsoft.com/appx/manifest/desktop/windows10/4"
  xmlns:desktop5="http://schemas.microsoft.com/appx/manifest/desktop/windows10/5"
  xmlns:com="http://schemas.microsoft.com/appx/manifest/com/windows10"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap uap10 desktop4 desktop5 com rescap">
  <Identity Name="{PACKAGE_NAME}" Publisher="{PUBLISHER}" Version="{v}" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>{PRODUCT}</DisplayName>
    <PublisherDisplayName>{PRODUCT}</PublisherDisplayName>
    <Logo>Assets\Logo50.png</Logo>
    <uap10:AllowExternalContent>true</uap10:AllowExternalContent>
  </Properties>
  <Resources>
    <Resource Language="fr-fr" />
    <Resource Language="en-us" />
  </Resources>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.{WINDOWS_11_BUILD}.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Capabilities>
    <rescap:Capability Name="runFullTrust" />
    <rescap:Capability Name="unvirtualizedResources" />
  </Capabilities>
  <Applications>
    <Application Id="Orbelo" Executable="orbelo.exe" uap10:TrustLevel="mediumIL" uap10:RuntimeBehavior="win32App">
      <uap:VisualElements DisplayName="{PRODUCT}" Description="{PRODUCT}" BackgroundColor="transparent"
        Square150x150Logo="Assets\Logo150.png" Square44x44Logo="Assets\Logo44.png" AppListEntry="none" />
      <Extensions>
        <desktop4:Extension Category="windows.fileExplorerContextMenus">
          <desktop4:FileExplorerContextMenus>
            <desktop5:ItemType Type="*">
              <desktop5:Verb Id="Orbelo" Clsid="{clsid}" />
            </desktop5:ItemType>
            <desktop5:ItemType Type="Directory">
              <desktop5:Verb Id="Orbelo" Clsid="{clsid}" />
            </desktop5:ItemType>
          </desktop4:FileExplorerContextMenus>
        </desktop4:Extension>
        <com:Extension Category="windows.comServer">
          <com:ComServer>
            <com:SurrogateServer DisplayName="{PRODUCT}">
              <com:Class Id="{clsid}" Path="{DLL}" ThreadingModel="STA" />
            </com:SurrogateServer>
          </com:ComServer>
        </com:Extension>
      </Extensions>
    </Application>
  </Applications>
</Package>
"#
    )
}

/// Chaîne PowerShell entre apostrophes.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Script PowerShell (exécuté avec les droits administrateur) qui inscrit le
/// paquet, après avoir retiré une éventuelle version précédente. Écrit
/// l'erreur éventuelle dans `log` ; code de sortie 0 en cas de succès.
pub fn register_script(msix: &Path, external: &Path, log: &Path) -> String {
    format!(
        "$ErrorActionPreference='Stop'; try {{ \
         Get-AppxPackage -Name {name} | Remove-AppxPackage; \
         Add-AppxPackage -Path {msix} -ExternalLocation {ext} -AllowUnsigned; exit 0 }} \
         catch {{ $_ | Out-String | Set-Content -Encoding UTF8 -Path {log}; exit 1 }}",
        name = ps_quote(PACKAGE_NAME),
        msix = ps_quote(&msix.display().to_string()),
        ext = ps_quote(&external.display().to_string()),
        log = ps_quote(&log.display().to_string()),
    )
}

/// Script PowerShell qui retire le paquet (code 0 si absent ou retiré).
pub fn unregister_script() -> String {
    format!(
        "$ErrorActionPreference='Stop'; try {{ Get-AppxPackage -Name {} | Remove-AppxPackage; exit 0 }} catch {{ exit 1 }}",
        ps_quote(PACKAGE_NAME)
    )
}

/// Script PowerShell : code 0 si le paquet est inscrit pour l'utilisateur,
/// 1 sinon.
pub fn status_script() -> String {
    format!(
        "if (Get-AppxPackage -Name {}) {{ exit 0 }} else {{ exit 1 }}",
        ps_quote(PACKAGE_NAME)
    )
}

/// Encodage attendu par `powershell -EncodedCommand` (UTF-16LE en base64).
pub fn encode_command(script: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, action: &str, sep: bool) -> MenuNode {
        MenuNode::Item {
            label: label.into(),
            action: action.into(),
            separator_before: sep,
        }
    }

    fn sample() -> Vec<(String, Vec<MenuNode>)> {
        let png = vec![
            MenuNode::Sub {
                label: "Convertir en".into(),
                items: vec![item("JPG", "to.jpg", false), item("PDF", "to.pdf", false)],
                separator_before: false,
            },
            item("Recadrer…", "edit.crop", true),
            item("Compresser en ZIP", "to.zip", true),
        ];
        let txt = vec![
            MenuNode::Sub {
                label: "Convertir en".into(),
                items: vec![item("PDF", "to.pdf", false)],
                separator_before: false,
            },
            item("Compresser en ZIP", "to.zip", true),
        ];
        vec![
            ("png".into(), png.clone()),
            ("jpg".into(), png),
            ("txt".into(), txt),
            ("vide".into(), Vec::new()),
            (
                FOLDER_MENU.into(),
                vec![item("Compresser en ZIP", "to.zip", false)],
            ),
        ]
    }

    #[test]
    fn fichier_des_menus_aller_retour() {
        let menus = sample();
        let text = menu_file_text(&menus);
        // png et jpg partagent un seul sous-menu.
        assert_eq!(text.matches("\nM\n").count(), 3);
        let f = MenuFile::parse(&text).unwrap();
        for (k, items) in &menus {
            if items.is_empty() {
                assert!(f.menu_for(std::slice::from_ref(k)).is_empty());
            } else {
                assert_eq!(&f.menu_for(std::slice::from_ref(k)), items, "{k}");
            }
        }
        assert!(MenuFile::parse("autre chose").is_none());
    }

    #[test]
    fn selection_mixte_garde_les_actions_communes() {
        let f = MenuFile::parse(&menu_file_text(&sample())).unwrap();
        let m = f.menu_for(&["png".into(), "txt".into()]);
        assert_eq!(
            m,
            vec![
                MenuNode::Sub {
                    label: "Convertir en".into(),
                    items: vec![item("PDF", "to.pdf", false)],
                    separator_before: false,
                },
                item("Compresser en ZIP", "to.zip", true),
            ]
        );
        let m = f.menu_for(&["png".into(), FOLDER_MENU.into()]);
        assert_eq!(m, vec![item("Compresser en ZIP", "to.zip", false)]);
        assert!(f.menu_for(&["png".into(), "inconnue".into()]).is_empty());
        assert!(f.menu_for(&[]).is_empty());
    }

    #[test]
    fn cles_de_menu() {
        assert_eq!(menu_key(Path::new(r"C:\a\Photo.JPG"), false), "jpg");
        assert_eq!(menu_key(Path::new(r"C:\a\dossier.d"), true), FOLDER_MENU);
        assert_eq!(menu_key(Path::new(r"C:\a\sans"), false), "");
    }

    #[test]
    fn lignes_de_commande() {
        let exe = Path::new(r"C:\Orbelo\orbelo.exe");
        let l = run_arguments(exe, "to.png", &["a b.jpg".into(), r"C:\".into()]);
        assert_eq!(l, vec![r#"--run to.png "a b.jpg" "C:\\""#.to_string()]);
        let many: Vec<String> = (0..2000)
            .map(|i| format!(r"C:\dossier\fichier-{i:04}.jpg"))
            .collect();
        let l = run_arguments(exe, "to.png", &many);
        assert!(l.len() > 1);
        assert!(l.iter().all(|c| c.len() + 25 <= 30_000));
        assert_eq!(
            l.iter().map(|c| c.matches(".jpg\"").count()).sum::<usize>(),
            2000
        );
        assert!(run_arguments(exe, "to.png", &[]).is_empty());
    }

    #[test]
    fn manifeste() {
        assert_eq!(
            package_version("0.4.0"),
            format!("0.4.0.{MANIFEST_REVISION}")
        );
        assert_eq!(package_version("1.2"), format!("1.2.0.{MANIFEST_REVISION}"));
        let m = manifest("0.4.0");
        assert!(m.contains(r#"Name="Orbelo.ShellMenu""#));
        assert!(m.contains("OID.2.25.311729368913984317654407730594956997722=1"));
        assert_eq!(m.matches(CLSID).count(), 3);
        assert!(m.contains(r#"Path="orbelo_shell.dll""#));
        assert_eq!(
            format!("{CLSID_U128:032x}"),
            CLSID.replace('-', ""),
            "CLSID et CLSID_U128 doivent correspondre"
        );
        // Bien formé : balises ouvrantes et fermantes appariées.
        let open = m.matches('<').count();
        assert_eq!(open, m.matches('>').count());
    }

    #[test]
    fn scripts_powershell() {
        assert_eq!(ps_quote("C:\\l'été"), "'C:\\l''été'");
        let s = register_script(
            Path::new(r"C:\Users\a\AppData\Local\Orbelo\Orbelo.ShellMenu.msix"),
            Path::new(r"C:\Users\a\AppData\Local\Programs\Orbelo"),
            Path::new(r"C:\t\log.txt"),
        );
        assert!(s.contains("-AllowUnsigned"));
        assert!(s.contains(r"-ExternalLocation 'C:\Users\a\AppData\Local\Programs\Orbelo'"));
        // Base64 de l'UTF-16LE (vecteur calculé à part : "ab" → YQBiAA==).
        assert_eq!(encode_command("ab"), "YQBiAA==");
        assert_eq!(encode_command("abc"), "YQBiAGMA");
    }
}
