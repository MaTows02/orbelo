//! Texte des documents bureautiques et des livres numériques.
//!
//! Extraction du **texte** seulement (paragraphes, tabulations, sauts de
//! ligne) : la mise en page, les images et les styles ne sont pas conservés.
//! Les formats ZIP + XML (DOCX, PPTX, ODT, ODP, EPUB, XPS) sont lus avec un
//! analyseur XML minimal et tolérant ; RTF, HTML et FB2 sont lus directement.

use crate::{Error, Result};
use std::io::{Read, Seek};
use std::path::Path;

/// Taille maximale d'une partie XML décompressée (protège des « bombes »).
const MAX_PART: u64 = 256 << 20;
/// Taille maximale d'un document lu en entier (RTF, HTML, FB2).
const MAX_FILE: u64 = 256 << 20;

/// Texte d'un document, d'après son extension.
pub fn extract(path: &Path) -> Result<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let text = match ext.as_str() {
        "docx" | "docm" | "dotx" | "dotm" => docx(&mut open_zip(path)?)?,
        "pptx" | "pptm" | "ppsx" | "ppsm" | "potx" | "potm" => pptx(&mut open_zip(path)?)?,
        "odt" | "ott" | "odp" | "otp" => odf(&mut open_zip(path)?)?,
        "epub" => epub(&mut open_zip(path)?)?,
        "xps" | "oxps" => xps(&mut open_zip(path)?)?,
        "rtf" => rtf(&read_limited(path)?),
        "html" | "htm" | "xhtml" => html(&crate::pdf::read_text(&read_limited(path)?)),
        "fb2" => fb2(&crate::pdf::read_text(&read_limited(path)?)),
        _ => return Err(Error("format de document non pris en charge".into())),
    };
    Ok(tidy(&text))
}

/// Document → blocs Markdown : structure gardée pour DOCX, HTML et EPUB
/// (titres, listes, gras, liens, tableaux) ; texte en paragraphes pour les
/// autres formats.
pub(crate) fn to_blocks(path: &Path) -> Result<Vec<crate::markdown::Block>> {
    use crate::markdown;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let blocks = match ext.as_str() {
        "docx" | "docm" | "dotx" | "dotm" => {
            let mut z = open_zip(path)?;
            let xml = part(&mut z, "word/document.xml")?.ok_or_else(|| {
                Error("document Word sans contenu (word/document.xml absent)".into())
            })?;
            let mut rels = std::collections::HashMap::new();
            if let Some(r) = part(&mut z, "word/_rels/document.xml.rels")? {
                for t in Tags::new(&r) {
                    if let Token::Open { name, attrs, .. } = t {
                        if local(name) == "Relationship" {
                            if let (Some(id), Some(target)) =
                                (attr(attrs, "Id"), attr(attrs, "Target"))
                            {
                                rels.insert(id.into_owned(), target.into_owned());
                            }
                        }
                    }
                }
            }
            let numbering = match part(&mut z, "word/numbering.xml")? {
                Some(x) => numbering_formats(&x),
                None => Default::default(),
            };
            markdown::from_docx(&xml, &rels, &numbering)
        }
        "html" | "htm" | "xhtml" => {
            markdown::from_html(&crate::pdf::read_text(&read_limited(path)?))
        }
        "epub" => {
            let mut out = Vec::new();
            for x in epub_chapters(&mut open_zip(path)?)? {
                out.extend(markdown::from_html(&x));
            }
            out
        }
        _ => markdown::from_plain(&extract(path)?),
    };
    Ok(blocks)
}

/// `word/numbering.xml` → pour chaque `numId`, niveau par niveau : `true`
/// si la liste est numérotée, `false` si elle est à puces.
fn numbering_formats(xml: &str) -> std::collections::HashMap<String, Vec<bool>> {
    use std::collections::HashMap;
    let mut abstracts: HashMap<String, Vec<bool>> = HashMap::new();
    let mut nums: HashMap<String, String> = HashMap::new();
    let mut cur_abs: Option<String> = None;
    let mut cur_lvl: Option<usize> = None;
    let mut cur_num: Option<String> = None;
    for t in Tags::new(xml) {
        match t {
            Token::Open { name, attrs, .. } => match local(name) {
                "abstractNum" => cur_abs = attr(attrs, "abstractNumId").map(|v| v.into_owned()),
                "lvl" => cur_lvl = attr(attrs, "ilvl").and_then(|v| v.parse().ok()),
                "numFmt" => {
                    if let (Some(a), Some(l)) = (&cur_abs, cur_lvl) {
                        let ordered =
                            attr(attrs, "val").is_some_and(|v| v != "bullet" && v != "none");
                        let levels = abstracts.entry(a.clone()).or_default();
                        if levels.len() <= l {
                            levels.resize(l + 1, false);
                        }
                        levels[l] = ordered;
                    }
                }
                "num" => cur_num = attr(attrs, "numId").map(|v| v.into_owned()),
                "abstractNumId" => {
                    if let (Some(n), Some(a)) = (&cur_num, attr(attrs, "val")) {
                        nums.insert(n.clone(), a.into_owned());
                    }
                }
                _ => {}
            },
            Token::Close(name) => match local(name) {
                "abstractNum" => cur_abs = None,
                "lvl" => cur_lvl = None,
                "num" => cur_num = None,
                _ => {}
            },
            _ => {}
        }
    }
    nums.into_iter()
        .filter_map(|(n, a)| abstracts.get(&a).map(|l| (n, l.clone())))
        .collect()
}

fn read_limited(path: &Path) -> Result<Vec<u8>> {
    let f = std::fs::File::open(path)?;
    let mut data = Vec::new();
    f.take(MAX_FILE + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_FILE {
        return Err(Error("document trop volumineux (256 Mo au plus)".into()));
    }
    Ok(data)
}

type Zip = zip::ZipArchive<std::io::BufReader<std::fs::File>>;

fn open_zip(path: &Path) -> Result<Zip> {
    let f = std::io::BufReader::new(std::fs::File::open(path)?);
    zip::ZipArchive::new(f).map_err(|_| {
        Error("document illisible : ce n'est pas un fichier Office/OpenDocument valide".into())
    })
}

/// Contenu texte d'une partie de l'archive (`None` si elle n'existe pas).
fn part<R: Read + Seek>(z: &mut zip::ZipArchive<R>, name: &str) -> Result<Option<String>> {
    let f = match z.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(Error(format!("document illisible : {e}"))),
    };
    let mut data = Vec::new();
    f.take(MAX_PART + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_PART {
        return Err(Error("document trop volumineux".into()));
    }
    Ok(Some(crate::pdf::read_text(&data)))
}

/// Noms des parties correspondant à `prefix…suffix`, triés par numéro
/// (slide2 avant slide10).
fn numbered<R: Read + Seek>(z: &zip::ZipArchive<R>, prefix: &str, suffix: &str) -> Vec<String> {
    let mut v: Vec<(u64, String)> = z
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .filter(|n| n.starts_with(prefix) && n.ends_with(suffix))
        .map(|n| {
            let mid = &n[prefix.len()..n.len() - suffix.len()];
            let num = mid
                .chars()
                .filter(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .unwrap_or(u64::MAX);
            (num, n.to_string())
        })
        .collect();
    v.sort();
    v.into_iter().map(|(_, n)| n).collect()
}

fn docx<R: Read + Seek>(z: &mut zip::ZipArchive<R>) -> Result<String> {
    let xml = part(z, "word/document.xml")?
        .ok_or_else(|| Error("document Word sans contenu (word/document.xml absent)".into()))?;
    let mut out = xml_text(&xml, &DOCX);
    for name in ["word/footnotes.xml", "word/endnotes.xml"] {
        if let Some(x) = part(z, name)? {
            let t = xml_text(&x, &DOCX);
            if !t.trim().is_empty() {
                out.push_str("\n\n");
                out.push_str(&t);
            }
        }
    }
    Ok(out)
}

fn pptx<R: Read + Seek>(z: &mut zip::ZipArchive<R>) -> Result<String> {
    let slides = numbered(z, "ppt/slides/slide", ".xml");
    if slides.is_empty() {
        return Err(Error("présentation sans diapositive".into()));
    }
    let mut out = String::new();
    for (i, name) in slides.iter().enumerate() {
        let xml = part(z, name)?.unwrap_or_default();
        if i > 0 {
            out.push_str("\n\n");
        }
        out.push_str(&format!("— {} —\n", i + 1));
        out.push_str(&xml_text(&xml, &DRAWINGML));
    }
    Ok(out)
}

fn odf<R: Read + Seek>(z: &mut zip::ZipArchive<R>) -> Result<String> {
    let xml = part(z, "content.xml")?
        .ok_or_else(|| Error("document OpenDocument sans contenu (content.xml absent)".into()))?;
    Ok(xml_text(&xml, &ODF))
}

fn xps<R: Read + Seek>(z: &mut zip::ZipArchive<R>) -> Result<String> {
    let mut pages: Vec<(u64, u64, String)> = z
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .filter(|n| n.to_ascii_lowercase().ends_with(".fpage"))
        .map(|n| {
            // « Documents/1/Pages/12.fpage » : numéro du document puis de la page.
            let nums: Vec<u64> = n
                .split(|c: char| !c.is_ascii_digit())
                .filter_map(|s| s.parse().ok())
                .collect();
            let doc = nums.first().copied().unwrap_or(0);
            let page = nums.last().copied().unwrap_or(0);
            (doc, page, n.to_string())
        })
        .collect();
    pages.sort();
    if pages.is_empty() {
        return Err(Error("document XPS sans page".into()));
    }
    let mut out = String::new();
    for (i, (_, _, name)) in pages.iter().enumerate() {
        let xml = part(z, name)?.unwrap_or_default();
        if i > 0 {
            out.push_str("\n\n");
        }
        for tag in Tags::new(&xml) {
            if let Token::Open { name, attrs, .. } = tag {
                if local(name) == "Glyphs" {
                    if let Some(s) = attr(attrs, "UnicodeString") {
                        // « {} » en tête échappe une chaîne commençant par « { ».
                        let s = s.strip_prefix("{}").unwrap_or(&s).to_string();
                        out.push_str(&s);
                        out.push('\n');
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Chapitres (XHTML) d'un EPUB, dans l'ordre de lecture.
fn epub_chapters<R: Read + Seek>(z: &mut zip::ZipArchive<R>) -> Result<Vec<String>> {
    // container.xml → paquet OPF → ordre de lecture (spine).
    let container = part(z, "META-INF/container.xml")?
        .ok_or_else(|| Error("livre EPUB invalide (container.xml absent)".into()))?;
    let opf_path = Tags::new(&container)
        .find_map(|t| match t {
            Token::Open { name, attrs, .. } if local(name) == "rootfile" => {
                attr(attrs, "full-path").map(|s| s.into_owned())
            }
            _ => None,
        })
        .ok_or_else(|| Error("livre EPUB invalide (paquet OPF introuvable)".into()))?;
    let opf = part(z, &opf_path)?
        .ok_or_else(|| Error("livre EPUB invalide (paquet OPF absent)".into()))?;
    let base = match opf_path.rfind('/') {
        Some(i) => &opf_path[..=i],
        None => "",
    };
    let mut manifest = std::collections::HashMap::new();
    let mut spine = Vec::new();
    for t in Tags::new(&opf) {
        if let Token::Open { name, attrs, .. } = t {
            match local(name) {
                "item" => {
                    if let (Some(id), Some(href)) = (attr(attrs, "id"), attr(attrs, "href")) {
                        manifest.insert(id.into_owned(), href.into_owned());
                    }
                }
                "itemref" => {
                    if let Some(id) = attr(attrs, "idref") {
                        spine.push(id.into_owned());
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for id in spine {
        let Some(href) = manifest.get(&id) else {
            continue;
        };
        let href = percent_decode(href.split('#').next().unwrap_or_default());
        let path = normalize(&format!("{base}{href}"));
        if let Some(x) = part(z, &path)? {
            out.push(x);
        }
    }
    Ok(out)
}

fn epub<R: Read + Seek>(z: &mut zip::ZipArchive<R>) -> Result<String> {
    let mut out = String::new();
    for x in epub_chapters(z)? {
        let t = html(&x);
        if !t.trim().is_empty() {
            out.push_str(&t);
            out.push_str("\n\n");
        }
    }
    if out.trim().is_empty() {
        return Err(Error("livre EPUB sans texte lisible".into()));
    }
    Ok(out)
}

/// Résout « a/b/../c » en « a/c ».
fn normalize(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for s in p.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn fb2(xml: &str) -> String {
    xml_text(xml, &FB2)
}

// ---------------------------------------------------------------------------
// Analyse XML minimale.

/// Règles d'extraction pour une famille de documents.
struct Rules {
    /// Éléments dont le texte est gardé ; vide : tout le texte.
    text_in: &'static [&'static str],
    /// Fin de paragraphe : saut de ligne.
    para: &'static [&'static str],
    tab: &'static [&'static str],
    brk: &'static [&'static str],
    /// Un espace (ODF : `text:s`).
    space: &'static [&'static str],
    /// Contenu ignoré.
    skip: &'static [&'static str],
}

const DOCX: Rules = Rules {
    text_in: &["t"],
    para: &["p"],
    tab: &["tab"],
    brk: &["br", "cr"],
    space: &[],
    skip: &["tabs", "instrText", "delText"],
};

const DRAWINGML: Rules = Rules {
    text_in: &["t"],
    para: &["p"],
    tab: &[],
    brk: &["br"],
    space: &[],
    skip: &[],
};

const ODF: Rules = Rules {
    text_in: &[],
    para: &["p", "h"],
    tab: &["tab"],
    brk: &["line-break"],
    space: &["s"],
    skip: &[
        "automatic-styles",
        "font-face-decls",
        "scripts",
        "annotation",
        "tracked-changes",
        "sequence-decls",
    ],
};

const FB2: Rules = Rules {
    text_in: &[],
    para: &["p", "v", "subtitle", "empty-line", "title", "text-author"],
    tab: &[],
    brk: &[],
    space: &[],
    skip: &["binary", "description", "stylesheet"],
};

pub(crate) enum Token<'a> {
    Open {
        name: &'a str,
        attrs: &'a str,
        empty: bool,
    },
    Close(&'a str),
    Text(&'a str),
    CData(&'a str),
}

/// Itérateur sur les balises et le texte d'un document XML (tolérant :
/// une erreur de syntaxe termine simplement la lecture).
pub(crate) struct Tags<'a> {
    s: &'a str,
    i: usize,
}

impl<'a> Tags<'a> {
    pub(crate) fn new(s: &'a str) -> Self {
        Tags { s, i: 0 }
    }
}

impl<'a> Iterator for Tags<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            let rest = &self.s[self.i..];
            if rest.is_empty() {
                return None;
            }
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                self.i += end;
                return Some(Token::Text(&rest[..end]));
            }
            if let Some(r) = rest.strip_prefix("<!--") {
                let end = r.find("-->").map(|e| e + 3).unwrap_or(r.len());
                self.i += 4 + end;
                continue;
            }
            if let Some(r) = rest.strip_prefix("<![CDATA[") {
                let end = r.find("]]>").unwrap_or(r.len());
                self.i += 9 + (end + 3).min(r.len());
                return Some(Token::CData(&r[..end]));
            }
            if rest.starts_with("<?") || rest.starts_with("<!") {
                let end = rest.find('>').map(|e| e + 1).unwrap_or(rest.len());
                self.i += end;
                continue;
            }
            // Fin de balise, sans tenir compte des « > » entre guillemets.
            let b = rest.as_bytes();
            let mut q = 0u8;
            let mut end = None;
            for (k, &c) in b.iter().enumerate().skip(1) {
                match c {
                    b'"' | b'\'' if q == 0 => q = c,
                    c if c == q => q = 0,
                    b'>' if q == 0 => {
                        end = Some(k);
                        break;
                    }
                    _ => {}
                }
            }
            let end = end?;
            self.i += end + 1;
            let inner = &rest[1..end];
            if let Some(name) = inner.strip_prefix('/') {
                return Some(Token::Close(name.trim()));
            }
            let (inner, empty) = match inner.strip_suffix('/') {
                Some(i) => (i, true),
                None => (inner, false),
            };
            let split = inner
                .find(|c: char| c.is_whitespace())
                .unwrap_or(inner.len());
            return Some(Token::Open {
                name: &inner[..split],
                attrs: &inner[split..],
                empty,
            });
        }
    }
}

/// Nom sans préfixe d'espace de noms (« w:t » → « t »).
pub(crate) fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Valeur d'un attribut (préfixe d'espace de noms ignoré), entités décodées.
pub(crate) fn attr<'a>(attrs: &'a str, key: &str) -> Option<std::borrow::Cow<'a, str>> {
    let b = attrs.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        let name = &attrs[start..i];
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            if i == start {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let q = b[i];
        if q != b'"' && q != b'\'' {
            continue;
        }
        let vstart = i + 1;
        let vend = attrs[vstart..].find(q as char).map(|e| vstart + e)?;
        i = vend + 1;
        if local(name) == key {
            return Some(unescape(&attrs[vstart..vend]));
        }
    }
    None
}

/// Décode les entités XML/HTML usuelles et numériques.
pub(crate) fn unescape(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains('&') {
        return std::borrow::Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let end = rest[1..].find(';').map(|e| e + 1).filter(|&e| e <= 12);
        let decoded = end.and_then(|e| entity(&rest[1..e]));
        match (end, decoded) {
            (Some(e), Some(c)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    std::borrow::Cow::Owned(out)
}

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let v = match n.strip_prefix(['x', 'X']) {
            Some(h) => u32::from_str_radix(h, 16).ok()?,
            None => n.parse().ok()?,
        };
        return char::from_u32(v);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "eacute" => 'é',
        "Eacute" => 'É',
        "egrave" => 'è',
        "Egrave" => 'È',
        "ecirc" => 'ê',
        "Ecirc" => 'Ê',
        "euml" => 'ë',
        "agrave" => 'à',
        "Agrave" => 'À',
        "acirc" => 'â',
        "Acirc" => 'Â',
        "auml" => 'ä',
        "ccedil" => 'ç',
        "Ccedil" => 'Ç',
        "icirc" => 'î',
        "iuml" => 'ï',
        "ocirc" => 'ô',
        "ouml" => 'ö',
        "ugrave" => 'ù',
        "ucirc" => 'û',
        "uuml" => 'ü',
        "oelig" => 'œ',
        "OElig" => 'Œ',
        "aelig" => 'æ',
        "szlig" => 'ß',
        "ntilde" => 'ñ',
        "aacute" => 'á',
        "iacute" => 'í',
        "oacute" => 'ó',
        "uacute" => 'ú',
        "laquo" => '«',
        "raquo" => '»',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "bull" => '•',
        "middot" => '·',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "euro" => '€',
        "pound" => '£',
        "deg" => '°',
        "times" => '×',
        "shy" => '\u{ad}',
        _ => return None,
    })
}

fn xml_text(xml: &str, r: &Rules) -> String {
    let mut out = String::new();
    let mut inside = 0usize; // profondeur dans un élément texte
    let mut skip = 0usize; // profondeur dans un élément ignoré
    for t in Tags::new(xml) {
        match t {
            Token::Open { name, attrs, empty } => {
                let n = local(name);
                if skip > 0 {
                    if !empty && r.skip.contains(&n) {
                        skip += 1;
                    }
                    continue;
                }
                if r.skip.contains(&n) {
                    if !empty {
                        skip = 1;
                    }
                    continue;
                }
                if r.tab.contains(&n) {
                    out.push('\t');
                } else if r.brk.contains(&n) {
                    out.push('\n');
                } else if r.space.contains(&n) {
                    let c: usize = attr(attrs, "c")
                        .and_then(|c| c.parse().ok())
                        .unwrap_or(1)
                        .min(1000);
                    out.extend(std::iter::repeat_n(' ', c));
                } else if empty && r.para.contains(&n) {
                    out.push('\n');
                } else if !empty && r.text_in.contains(&n) {
                    inside += 1;
                }
            }
            Token::Close(name) => {
                let n = local(name);
                if skip > 0 {
                    if r.skip.contains(&n) {
                        skip -= 1;
                    }
                    continue;
                }
                if r.text_in.contains(&n) {
                    inside = inside.saturating_sub(1);
                } else if r.para.contains(&n) {
                    out.push('\n');
                }
            }
            Token::Text(s) | Token::CData(s) => {
                if skip > 0 || (!r.text_in.is_empty() && inside == 0) {
                    continue;
                }
                // Mise en forme du fichier XML (indentation) : ignorée.
                if r.text_in.is_empty() && s.trim().is_empty() && s.contains('\n') {
                    continue;
                }
                if matches!(t, Token::CData(_)) {
                    out.push_str(s);
                } else {
                    out.push_str(&unescape(s));
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// HTML

/// Texte lisible d'une page HTML/XHTML (scripts, styles et en-tête ignorés).
pub(crate) fn html(src: &str) -> String {
    const BLOCK: &[&str] = &[
        "p",
        "div",
        "br",
        "li",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "tr",
        "section",
        "article",
        "header",
        "footer",
        "blockquote",
        "pre",
        "table",
        "ul",
        "ol",
        "dt",
        "dd",
        "hr",
        "title",
        "figcaption",
        "aside",
        "nav",
        "main",
    ];
    const SKIP: &[&str] = &["script", "style", "head", "noscript", "template", "svg"];
    let mut out = String::new();
    let mut skip: Option<String> = None;
    let mut pre = 0usize;
    for t in Tags::new(src) {
        match t {
            Token::Open { name, empty, .. } => {
                let n = local(name).to_ascii_lowercase();
                if skip.is_some() {
                    continue;
                }
                if SKIP.contains(&n.as_str()) && !empty {
                    skip = Some(n);
                    continue;
                }
                match n.as_str() {
                    "td" | "th" => out.push('\t'),
                    "li" => {
                        nl(&mut out);
                        out.push_str("• ");
                    }
                    "pre" if !empty => {
                        pre += 1;
                        nl(&mut out);
                    }
                    "br" => out.push('\n'),
                    n if BLOCK.contains(&n) => nl(&mut out),
                    _ => {}
                }
            }
            Token::Close(name) => {
                let n = local(name).to_ascii_lowercase();
                if let Some(s) = &skip {
                    if *s == n {
                        skip = None;
                    }
                    continue;
                }
                if n == "pre" {
                    pre = pre.saturating_sub(1);
                }
                if BLOCK.contains(&n.as_str()) {
                    nl(&mut out);
                }
            }
            Token::Text(s) | Token::CData(s) => {
                if skip.is_some() {
                    continue;
                }
                let s = unescape(s);
                if pre > 0 {
                    out.push_str(&s);
                } else {
                    // Les blancs HTML se réduisent à un espace.
                    let mut last_space = out.ends_with([' ', '\n', '\t']);
                    for c in s.chars() {
                        if c.is_whitespace() && c != '\u{a0}' {
                            if !last_space {
                                out.push(' ');
                                last_space = true;
                            }
                        } else {
                            out.push(c);
                            last_space = false;
                        }
                    }
                }
            }
        }
    }
    out
}

/// Passe à la ligne, sauf en début de texte ou de ligne.
fn nl(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

// ---------------------------------------------------------------------------
// RTF

/// Texte d'un document RTF (groupes de mise en forme, images et tables de
/// polices ignorés ; `\'hh` en Windows-1252, `\uN` en Unicode).
fn rtf(data: &[u8]) -> String {
    const SKIP_DEST: &[&str] = &[
        "fonttbl",
        "colortbl",
        "stylesheet",
        "info",
        "pict",
        "object",
        "header",
        "footer",
        "headerl",
        "headerr",
        "headerf",
        "footerl",
        "footerr",
        "footerf",
        "listtable",
        "listoverridetable",
        "rsidtbl",
        "generator",
        "xmlnstbl",
        "themedata",
        "colorschememapping",
        "latentstyles",
        "datastore",
        "fldinst",
        "filetbl",
        "revtbl",
        "pgdsctbl",
        "operator",
        "author",
    ];
    let mut out = String::new();
    // Pile : (groupe ignoré, nombre d'octets à sauter après \uN).
    let mut stack: Vec<(bool, usize)> = Vec::new();
    let mut skipping = false;
    let mut uc = 1usize;
    let mut pending_skip = 0usize;
    let mut i = 0;
    let n = data.len();
    let mut group_start = false;
    while i < n {
        let c = data[i];
        match c {
            b'{' => {
                stack.push((skipping, uc));
                group_start = true;
                i += 1;
                continue;
            }
            b'}' => {
                if let Some((s, u)) = stack.pop() {
                    skipping = s;
                    uc = u;
                }
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= n {
                    break;
                }
                let d = data[i];
                if d.is_ascii_alphabetic() {
                    let ws = i;
                    while i < n && data[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word = std::str::from_utf8(&data[ws..i]).unwrap_or("");
                    let ns = i;
                    if i < n && (data[i] == b'-' || data[i].is_ascii_digit()) {
                        i += 1;
                        while i < n && data[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    let param: Option<i32> = std::str::from_utf8(&data[ns..i])
                        .ok()
                        .and_then(|s| s.parse().ok());
                    if i < n && data[i] == b' ' {
                        i += 1;
                    }
                    if group_start && SKIP_DEST.contains(&word) {
                        skipping = true;
                    }
                    group_start = false;
                    if skipping {
                        continue;
                    }
                    match word {
                        "par" | "line" | "sect" | "page" | "row" => out.push('\n'),
                        "tab" | "cell" => out.push('\t'),
                        "emdash" => out.push('—'),
                        "endash" => out.push('–'),
                        "lquote" => out.push('‘'),
                        "rquote" => out.push('’'),
                        "ldblquote" => out.push('“'),
                        "rdblquote" => out.push('”'),
                        "bullet" => out.push('•'),
                        "uc" => uc = param.unwrap_or(1).max(0) as usize,
                        "u" => {
                            let v = param.unwrap_or(0);
                            let v = if v < 0 { v + 65536 } else { v } as u32;
                            if let Some(ch) = char::from_u32(v) {
                                out.push(ch);
                            }
                            pending_skip = uc;
                        }
                        _ => {}
                    }
                    continue;
                }
                group_start = false;
                match d {
                    b'*' => {
                        // Destination facultative inconnue : ignorée.
                        skipping = true;
                        i += 1;
                    }
                    b'\'' => {
                        let v = data
                            .get(i + 1..i + 3)
                            .and_then(|h| std::str::from_utf8(h).ok())
                            .and_then(|h| u8::from_str_radix(h, 16).ok());
                        i += 3;
                        if pending_skip > 0 {
                            pending_skip -= 1;
                            continue;
                        }
                        if let (Some(v), false) = (v, skipping) {
                            out.push(crate::pdf::cp1252(v));
                        }
                    }
                    b'~' => {
                        if !skipping {
                            out.push('\u{a0}');
                        }
                        i += 1;
                    }
                    b'\n' | b'\r' => {
                        if !skipping {
                            out.push('\n');
                        }
                        i += 1;
                    }
                    other => {
                        if !skipping && matches!(other, b'\\' | b'{' | b'}') {
                            out.push(other as char);
                        }
                        i += 1;
                    }
                }
                continue;
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                if pending_skip > 0 {
                    pending_skip -= 1;
                } else if !skipping {
                    out.push(crate::pdf::cp1252(c));
                }
                i += 1;
            }
        }
        group_start = false;
    }
    out
}

/// Nettoie le texte : fins de ligne, espaces en fin de ligne, au plus une
/// ligne vide consécutive.
fn tidy(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut blank = 0;
    for line in s.replace("\r\n", "\n").split(['\n', '\r']) {
        let line = line.trim_end();
        if line.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
            if out.is_empty() {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_docx() {
        let x = r#"<?xml version="1.0"?><w:document><w:body><w:p><w:pPr><w:tabs><w:tab w:val="left"/></w:tabs></w:pPr><w:r><w:t>Bonjour</w:t></w:r><w:r><w:tab/><w:t xml:space="preserve"> l&apos;été &amp; </w:t></w:r><w:r><w:instrText>PAGE</w:instrText></w:r></w:p><w:p><w:r><w:t>Fin</w:t><w:br/><w:t>&#233;</w:t></w:r></w:p></w:body></w:document>"#;
        assert_eq!(tidy(&xml_text(x, &DOCX)), "Bonjour\t l'été &\nFin\né");
    }

    #[test]
    fn xml_odf() {
        let x = "<office:document-content><office:automatic-styles><style:style>X</style:style></office:automatic-styles><office:body><office:text>\n  <text:h>Titre</text:h>\n  <text:p>a<text:s text:c=\"3\"/>b<text:tab/>c<text:line-break/>d</text:p></office:text></office:body></office:document-content>";
        assert_eq!(tidy(&xml_text(x, &ODF)), "Titre\na   b\tc\nd");
    }

    #[test]
    fn html_texte() {
        let h = "<html><head><title>T</title><style>p{}</style></head><body><h1>Titre</h1><p>Un   <b>deux</b>&nbsp;trois</p><script>alert(1)</script><ul><li>a</li><li>b</li></ul><table><tr><td>1</td><td>2</td></tr></table></body></html>";
        assert_eq!(
            tidy(&html(h)),
            "Titre\nUn deux\u{a0}trois\n• a\n• b\n\t1\t2"
        );
    }

    #[test]
    fn rtf_texte() {
        let r = br"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}}{\colortbl;\red0\green0\blue0;}{\*\generator X;}\pard Caf\'e9 cr\u232?me\par\b gras\b0\tab fin\par}";
        assert_eq!(tidy(&rtf(r)), "Café crème\ngras\tfin");
    }

    #[test]
    fn xps_pages_dans_l_ordre() {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            for (name, text) in [
                ("Documents/1/Pages/10.fpage", "Dixième"),
                ("Documents/1/Pages/2.fpage", "{}{Deuxième &amp; fin"),
            ] {
                z.start_file(name, o).unwrap();
                write!(
                    z,
                    r#"<FixedPage><Glyphs FontRenderingEmSize="12" UnicodeString="{text}"/></FixedPage>"#
                )
                .unwrap();
            }
            z.finish().unwrap();
        }
        buf.set_position(0);
        let mut z = zip::ZipArchive::new(buf).unwrap();
        assert_eq!(tidy(&xps(&mut z).unwrap()), "{Deuxième & fin\n\nDixième");
    }

    #[test]
    fn chemins_epub() {
        assert_eq!(normalize("OEBPS/../Text/ch1.xhtml"), "Text/ch1.xhtml");
        assert_eq!(percent_decode("ch%201.xhtml"), "ch 1.xhtml");
        assert_eq!(percent_decode("100%"), "100%");
    }
}
