//! Ressources Windows d'un exécutable : icônes (Explorateur, barre des tâches,
//! fenêtres), informations de version (Propriétés > Détails) et manifeste
//! (DPI par écran, chemins longs, contrôles communs v6, exécution sans
//! élévation).
//!
//! Utilisé par les scripts `build.rs` d'Orbelo et de son installateur. Le
//! fichier `.res` est écrit en Rust (format documenté, aucun outil ni
//! dépendance) ; l'éditeur de liens MSVC l'accepte tel quel, et avec la chaîne
//! GNU, `windres` le convertit en objet COFF.

use std::path::{Path, PathBuf};
use std::process::Command;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;
const LANG: u16 = 0x0409;

/// Description des ressources d'un exécutable.
pub struct Resources<'a> {
    /// Groupes d'icônes (numéro, fichier .ico) ; le plus petit numéro devient
    /// l'icône de l'exécutable dans l'Explorateur.
    pub icons: &'a [(u16, PathBuf)],
    pub version: &'a str,
    pub description: &'a str,
    pub internal_name: &'a str,
    pub original_filename: &'a str,
    pub comments: &'a str,
    /// Nom de l'assembly dans le manifeste.
    pub assembly_name: &'a str,
}

/// À appeler depuis `build.rs` : écrit le `.res` dans `OUT_DIR` et le fait lier
/// aux binaires du paquet. Ne fait rien si la cible n'est pas Windows.
pub fn embed(r: &Resources) {
    for (_, f) in r.icons {
        println!("cargo:rerun-if-changed={}", f.display());
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let res_path = out.join("resources.res");
    std::fs::write(&res_path, resources(r)).expect("écriture du .res");

    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
        return;
    }
    let obj = out.join("resources.o");
    let candidates = std::env::var("WINDRES")
        .map(|w| vec![w])
        .unwrap_or_else(|_| vec!["x86_64-w64-mingw32-windres".into(), "windres".into()]);
    for w in candidates {
        let ok = Command::new(&w)
            .args(["-J", "res", "-O", "coff", "-i"])
            .arg(&res_path)
            .arg("-o")
            .arg(&obj)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            println!("cargo:rustc-link-arg-bins={}", obj.display());
            return;
        }
    }
    println!(
        "cargo:warning=windres introuvable : exécutable sans icône ni informations de version"
    );
}

fn resources(r: &Resources) -> Vec<u8> {
    let mut out = Vec::new();
    entry(&mut out, 0, 0, 0, &[]); // entrée vide obligatoire en tête de fichier
    let mut next_id = 1u16;
    for (group_id, file) in r.icons {
        let ico = read(file);
        icon_group(&mut out, *group_id, &ico, &mut next_id);
    }
    entry(&mut out, RT_VERSION, 1, 0x0030, &version_info(r));
    entry(&mut out, RT_MANIFEST, 1, 0x0030, manifest(r).as_bytes());
    out
}

fn read(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap_or_else(|e| panic!("{} : {e}", p.display()))
}

// ---- Format .res ---------------------------------------------------------------

fn pad4(v: &mut Vec<u8>) {
    while v.len() & 3 != 0 {
        v.push(0);
    }
}

fn u16le(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn u32le(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// Une entrée : en-tête (type et nom ordinaux) puis données alignées sur 4 octets.
fn entry(out: &mut Vec<u8>, ty: u16, id: u16, flags: u16, data: &[u8]) {
    u32le(out, data.len() as u32);
    u32le(out, 32); // taille de l'en-tête
    u16le(out, 0xFFFF);
    u16le(out, ty);
    u16le(out, 0xFFFF);
    u16le(out, id);
    u32le(out, 0); // DataVersion
    u16le(out, flags);
    u16le(out, if ty == 0 { 0 } else { LANG });
    u32le(out, 0); // Version
    u32le(out, 0); // Characteristics
    out.extend_from_slice(data);
    pad4(out);
}

/// Chaque image du .ico devient un RT_ICON, son répertoire un RT_GROUP_ICON.
fn icon_group(out: &mut Vec<u8>, group_id: u16, ico: &[u8], next_id: &mut u16) {
    let rd16 = |o: usize| u16::from_le_bytes([ico[o], ico[o + 1]]);
    let rd32 = |o: usize| u32::from_le_bytes([ico[o], ico[o + 1], ico[o + 2], ico[o + 3]]);
    assert!(
        ico.len() > 6 && rd16(0) == 0 && rd16(2) == 1,
        "ICO invalide"
    );
    let n = rd16(4) as usize;
    let mut group = Vec::new();
    u16le(&mut group, 0);
    u16le(&mut group, 1);
    u16le(&mut group, n as u16);
    for i in 0..n {
        let e = 6 + 16 * i;
        let (size, offset) = (rd32(e + 8) as usize, rd32(e + 12) as usize);
        let id = *next_id;
        *next_id += 1;
        entry(out, RT_ICON, id, 0x1010, &ico[offset..offset + size]);
        group.extend_from_slice(&ico[e..e + 4]); // largeur, hauteur, couleurs, réservé
        u16le(&mut group, 1); // plans (souvent 0 dans les .ico, 1 attendu ici)
        group.extend_from_slice(&ico[e + 6..e + 12]); // bits par pixel, taille
        u16le(&mut group, id);
    }
    entry(out, RT_GROUP_ICON, group_id, 0x1030, &group);
}

// ---- VS_VERSIONINFO -------------------------------------------------------------

fn wide(s: &str) -> Vec<u8> {
    let mut v = Vec::new();
    for u in s.encode_utf16().chain(std::iter::once(0)) {
        u16le(&mut v, u);
    }
    v
}

/// Bloc générique : wLength, wValueLength, wType, clé, valeur, enfants (tous alignés).
fn block(key: &str, value: &[u8], value_len: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0, 0];
    u16le(&mut v, value_len);
    u16le(&mut v, text as u16);
    v.extend_from_slice(&wide(key));
    pad4(&mut v);
    v.extend_from_slice(value);
    for c in children {
        pad4(&mut v);
        v.extend_from_slice(c);
    }
    let len = v.len() as u16;
    v[..2].copy_from_slice(&len.to_le_bytes());
    v
}

fn string(key: &str, value: &str) -> Vec<u8> {
    let w = wide(value);
    block(key, &w, (w.len() / 2) as u16, true, &[])
}

fn version_info(r: &Resources) -> Vec<u8> {
    let version = r.version;
    let mut p = version.split('.').map(|x| x.parse::<u16>().unwrap_or(0));
    let (a, b, c) = (
        p.next().unwrap_or(0),
        p.next().unwrap_or(0),
        p.next().unwrap_or(0),
    );
    let ms = (a as u32) << 16 | b as u32;
    let ls = (c as u32) << 16;
    let mut fixed = Vec::new();
    for x in [
        0xFEEF04BD, // signature
        0x0001_0000,
        ms,
        ls,
        ms,
        ls,
        0x3F,        // masque des indicateurs
        0,           // indicateurs
        0x0004_0004, // VOS_NT_WINDOWS32
        1,           // VFT_APP
        0,
        0,
        0,
    ] {
        u32le(&mut fixed, x);
    }
    let v = format!("{a}.{b}.{c}");
    let table = block(
        "040904B0",
        &[],
        0,
        true,
        &[
            string("FileDescription", r.description),
            string("ProductName", "Orbelo"),
            string("FileVersion", &v),
            string("ProductVersion", &v),
            string("InternalName", r.internal_name),
            string("OriginalFilename", r.original_filename),
            string("LegalCopyright", "Licence MIT"),
            string("Comments", r.comments),
        ],
    );
    let strings = block("StringFileInfo", &[], 0, true, &[table]);
    let mut tr = Vec::new();
    u16le(&mut tr, LANG);
    u16le(&mut tr, 1200); // Unicode
    let var = block("Translation", &tr, 4, false, &[]);
    let vars = block("VarFileInfo", &[], 0, true, &[var]);
    block(
        "VS_VERSION_INFO",
        &fixed,
        fixed.len() as u16,
        false,
        &[strings, vars],
    )
}

// ---- Manifeste ----------------------------------------------------------------

fn manifest(r: &Resources) -> String {
    let (version, name) = (r.version, r.assembly_name);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="{name}" version="{version}.0" processorArchitecture="amd64"/>
  <description>{name}</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#
    )
}
