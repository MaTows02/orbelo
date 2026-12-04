//! Blocs Markdown → document Word (DOCX) : styles de titre de Word (le plan
//! et la table des matières fonctionnent), gras, italique, barré, code,
//! liens cliquables, listes, citations, blocs de code et tableaux.

use crate::markdown::{marker_text, Block, Marker, Span};
use std::io::Write;

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Caractères interdits en XML 1.0.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// Relations des liens (rId → adresse).
struct Links(Vec<String>);

impl Links {
    fn id(&mut self, url: &str) -> String {
        let i = match self.0.iter().position(|u| u == url) {
            Some(i) => i,
            None => {
                self.0.push(url.to_string());
                self.0.len() - 1
            }
        };
        // rId1 : styles.
        format!("rId{}", i + 10)
    }
}

fn run(s: &Span, extra_bold: bool) -> String {
    let mut props = String::new();
    if s.code {
        props.push_str("<w:rStyle w:val=\"CodeChar\"/>");
    }
    if s.link.is_some() {
        props.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
    }
    if s.bold || extra_bold {
        props.push_str("<w:b/>");
    }
    if s.italic || s.image.is_some() {
        props.push_str("<w:i/>");
    }
    if s.strike {
        props.push_str("<w:strike/>");
    }
    let text = if s.image.is_some() {
        format!("[{}]", if s.text.is_empty() { "image" } else { &s.text })
    } else {
        s.text.clone()
    };
    let mut out = String::new();
    for (k, line) in text.split('\n').enumerate() {
        if k > 0 {
            out.push_str(&format!("<w:r><w:rPr>{props}</w:rPr><w:br/></w:r>"));
        }
        for (j, part) in line.split('\t').enumerate() {
            if j > 0 {
                out.push_str(&format!("<w:r><w:rPr>{props}</w:rPr><w:tab/></w:r>"));
            }
            if !part.is_empty() {
                out.push_str(&format!(
                    "<w:r><w:rPr>{props}</w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>",
                    esc(part)
                ));
            }
        }
    }
    out
}

fn runs(spans: &[Span], links: &mut Links, bold: bool) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < spans.len() {
        let link = spans[i].link.clone();
        let mut j = i + 1;
        while link.is_some() && j < spans.len() && spans[j].link == link {
            j += 1;
        }
        let inner: String = spans[i..j].iter().map(|s| run(s, bold)).collect();
        match link {
            Some(l) if l.starts_with('#') => out.push_str(&format!(
                "<w:hyperlink w:anchor=\"{}\">{inner}</w:hyperlink>",
                esc(&l[1..])
            )),
            Some(l) => out.push_str(&format!(
                "<w:hyperlink r:id=\"{}\">{inner}</w:hyperlink>",
                links.id(&l)
            )),
            None => out.push_str(&inner),
        }
        i = j;
    }
    out
}

fn para(style: &str, extra: &str, body: &str) -> String {
    let style = if style.is_empty() {
        String::new()
    } else {
        format!("<w:pStyle w:val=\"{style}\"/>")
    };
    format!("<w:p><w:pPr>{style}{extra}</w:pPr>{body}</w:p>")
}

/// Corps du document (`word/document.xml`), adresses des liens et numéro de
/// départ de chaque liste numérotée.
fn document(blocks: &[Block]) -> (String, Vec<String>, Vec<u64>) {
    let mut links = Links(Vec::new());
    let mut body = String::new();
    // Listes numérotées : une numérotation Word par liste (numéro de départ).
    let mut starts: Vec<u64> = Vec::new();
    let mut ordered: Option<u32> = None;
    for b in blocks {
        if !matches!(b, Block::Item { .. }) {
            ordered = None;
        }
        match b {
            Block::Heading(l, s) => body.push_str(&para(
                &format!("Heading{}", (*l).clamp(1, 6)),
                "",
                &runs(s, &mut links, false),
            )),
            Block::Para(s) => body.push_str(&para("", "", &runs(s, &mut links, false))),
            Block::Quote(s) => body.push_str(&para("Quote", "", &runs(s, &mut links, false))),
            Block::Item {
                depth,
                marker,
                spans,
            } => {
                let lvl = depth.saturating_sub(1).min(8) as u32;
                let left = 720 * (lvl + 1);
                let num = match marker {
                    Some(Marker::Bullet) => Some(1),
                    Some(Marker::Number(n)) => Some(*ordered.get_or_insert_with(|| {
                        starts.push(if lvl == 0 { *n } else { 1 });
                        starts.len() as u32 + 1
                    })),
                    _ => None,
                };
                let mut r = String::new();
                let ppr = match num {
                    Some(id) => format!(
                        "<w:numPr><w:ilvl w:val=\"{lvl}\"/><w:numId w:val=\"{id}\"/></w:numPr>"
                    ),
                    None => {
                        // Case à cocher (☐/☑) ou paragraphe suivant d'un élément.
                        if marker.is_some() {
                            r.push_str(&run(&Span::plain(marker_text(*marker)), false));
                        }
                        format!("<w:ind w:left=\"{left}\"/>")
                    }
                };
                r.push_str(&runs(spans, &mut links, false));
                body.push_str(&para("ListParagraph", &ppr, &r));
            }
            Block::Code { text, .. } => {
                for line in text.split('\n') {
                    let r = run(
                        &Span {
                            text: line.replace('\t', "    "),
                            ..Default::default()
                        },
                        false,
                    );
                    body.push_str(&para("Code", "", &r));
                }
            }
            Block::Rule => body.push_str(&para(
                "",
                "<w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"BBBBBB\"/></w:pBdr>",
                "",
            )),
            Block::Table { head, rows } => {
                let cols = rows
                    .iter()
                    .map(Vec::len)
                    .chain(std::iter::once(head.len()))
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let w = 9000 / cols;
                body.push_str("<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"5000\" w:type=\"pct\"/></w:tblPr><w:tblGrid>");
                for _ in 0..cols {
                    body.push_str(&format!("<w:gridCol w:w=\"{w}\"/>"));
                }
                body.push_str("</w:tblGrid>");
                for (r, row) in std::iter::once(head).chain(rows).enumerate() {
                    body.push_str("<w:tr>");
                    if r == 0 {
                        body.push_str("<w:trPr><w:tblHeader/></w:trPr>");
                    }
                    for c in 0..cols {
                        let spans = row.get(c).cloned().unwrap_or_default();
                        let shade = if r == 0 {
                            "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"EEEEEE\"/>"
                        } else {
                            ""
                        };
                        body.push_str(&format!(
                            "<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/>{shade}</w:tcPr>{}</w:tc>",
                            para("", "<w:spacing w:after=\"0\"/>", &runs(&spans, &mut links, r == 0))
                        ));
                    }
                    body.push_str("</w:tr>");
                }
                body.push_str("</w:tbl>");
                body.push_str(&para("", "", ""));
            }
        }
    }
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/>\
<w:pgMar w:top=\"1417\" w:right=\"1417\" w:bottom=\"1417\" w:left=\"1417\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/>\
</w:sectPr></w:body></w:document>"
    );
    (xml, links.0, starts)
}

fn levels(ordered: bool) -> String {
    let mut out = String::new();
    for l in 0..9u32 {
        let (fmt, text) = if ordered {
            ("decimal", format!("%{}.", l + 1))
        } else {
            ("bullet", ["•", "◦", "▪"][l as usize % 3].to_string())
        };
        out.push_str(&format!(
            "<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/>\
<w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/>\
<w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>",
            720 * (l + 1)
        ));
    }
    out
}

/// `word/numbering.xml` : puces (numId 1) et une numérotation par liste
/// numérotée (numId 2…), chacune avec son numéro de départ.
fn numbering(starts: &[u64]) -> String {
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:abstractNum w:abstractNumId=\"0\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{}</w:abstractNum>\
<w:abstractNum w:abstractNumId=\"1\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{}</w:abstractNum>\
<w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>",
        levels(false),
        levels(true)
    );
    for (i, start) in starts.iter().enumerate() {
        s.push_str(&format!(
            "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"1\"/>",
            i + 2
        ));
        for l in 0..9 {
            let v = if l == 0 { *start } else { 1 };
            s.push_str(&format!(
                "<w:lvlOverride w:ilvl=\"{l}\"><w:startOverride w:val=\"{v}\"/></w:lvlOverride>"
            ));
        }
        s.push_str("</w:num>");
    }
    s.push_str("</w:numbering>");
    s
}

const CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
<Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\
<Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/>\
</Types>";

const ROOT_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>";

fn heading_style(n: u8, size: u32) -> String {
    format!(
        "<w:style w:type=\"paragraph\" w:styleId=\"Heading{n}\"><w:name w:val=\"heading {n}\"/>\
<w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/><w:qFormat/>\
<w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before=\"{}\" w:after=\"120\"/><w:outlineLvl w:val=\"{}\"/></w:pPr>\
<w:rPr><w:b/><w:color w:val=\"1F3864\"/><w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/></w:rPr></w:style>",
        if n <= 2 { 360 } else { 240 },
        n - 1
    )
}

fn styles() -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:eastAsia=\"Calibri\" w:cs=\"Calibri\"/>\
<w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/><w:lang w:val=\"fr-FR\"/></w:rPr></w:rPrDefault>\
<w:pPrDefault><w:pPr><w:spacing w:after=\"160\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>",
    );
    for (n, size) in [(1u8, 36u32), (2, 30), (3, 26), (4, 24), (5, 22), (6, 22)] {
        s.push_str(&heading_style(n, size));
    }
    s.push_str(
        "<w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/>\
<w:basedOn w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"40\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Normal\"/>\
<w:pPr><w:pBdr><w:left w:val=\"single\" w:sz=\"18\" w:space=\"8\" w:color=\"BFBFBF\"/></w:pBdr><w:ind w:left=\"360\"/></w:pPr>\
<w:rPr><w:i/><w:color w:val=\"595959\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Code\"><w:name w:val=\"Code\"/><w:basedOn w:val=\"Normal\"/>\
<w:pPr><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F3F4F6\"/><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr>\
<w:rPr><w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/><w:sz w:val=\"19\"/></w:rPr></w:style>\
<w:style w:type=\"character\" w:styleId=\"CodeChar\"><w:name w:val=\"Code Char\"/>\
<w:rPr><w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F3F4F6\"/></w:rPr></w:style>\
<w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/>\
<w:rPr><w:color w:val=\"0563C1\"/><w:u w:val=\"single\"/></w:rPr></w:style>\
<w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/><w:tblPr><w:tblBorders>\
<w:top w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/><w:left w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/>\
<w:bottom w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/><w:right w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/>\
<w:insideH w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/><w:insideV w:val=\"single\" w:sz=\"4\" w:color=\"BFBFBF\"/>\
</w:tblBorders><w:tblCellMar><w:left w:w=\"108\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>\
</w:styles>",
    );
    s
}

/// Écrit le document Word complet.
pub fn to_docx<W: Write + std::io::Seek>(blocks: &[Block], w: W) -> crate::Result<()> {
    use zip::write::SimpleFileOptions;
    let (doc, links, starts) = document(blocks);
    let mut rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>",
    );
    for (i, url) in links.iter().enumerate() {
        rels.push_str(&format!(
            "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
            i + 10,
            esc(url)
        ));
    }
    rels.push_str("</Relationships>");
    let mut z = zip::ZipWriter::new(w);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let parts: [(&str, &str); 6] = [
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", ROOT_RELS),
        ("word/document.xml", &doc),
        ("word/styles.xml", &styles()),
        ("word/numbering.xml", &numbering(&starts)),
        ("word/_rels/document.xml.rels", &rels),
    ];
    let err = |e: zip::result::ZipError| crate::Error(format!("écriture du DOCX : {e}"));
    for (name, data) in parts {
        z.start_file(name, opts).map_err(err)?;
        z.write_all(data.as_bytes())?;
    }
    z.finish().map_err(err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{parse, to_markdown};

    #[test]
    fn markdown_docx_markdown() {
        let md = "# Titre\n\nDu **gras**, de l'*italique* & un [lien](https://x.fr/?a=1&b=2).\n\n## Partie\n\n- un\n- deux\n    1. trois\n    2. quatre\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n";
        let mut buf = std::io::Cursor::new(Vec::new());
        to_docx(&parse(md), &mut buf).unwrap();
        let dir = std::env::temp_dir().join(format!("orbelo-mddocx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.docx");
        std::fs::write(&p, buf.into_inner()).unwrap();
        // Relu par notre propre lecteur DOCX : structure conservée.
        let back = to_markdown(&crate::office::to_blocks(&p).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            back.starts_with(
                "# Titre\n\nDu **gras**, de l'*italique* & un [lien](https://x.fr/?a=1&b=2)."
            ),
            "{back}"
        );
        assert!(back.contains("## Partie"), "{back}");
        assert!(
            back.contains("| A | B |\n| --- | --- |\n| 1 | 2 |"),
            "{back}"
        );
        assert!(
            back.contains("- un\n- deux\n    1. trois\n    2. quatre"),
            "{back}"
        );
    }
}
