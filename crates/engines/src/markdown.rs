//! Markdown : lecture (CommonMark + tableaux, barré, cases à cocher, via
//! `pulldown-cmark`), écriture, et passage par un modèle commun de blocs.
//!
//! Le modèle ([`Block`], [`Span`]) sert dans les deux sens :
//! - Markdown → PDF (mise en page ci-dessous, module `mdpdf`), DOCX (module
//!   `mddocx`), HTML (rendu de `pulldown-cmark`) et texte ;
//! - HTML, EPUB, DOCX (titres, listes, gras, italique, liens, tableaux),
//!   texte, code, classeurs et autres documents → Markdown.

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// Morceau de texte avec sa mise en forme.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    /// Texte ; « \n » = retour à la ligne forcé.
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
    /// Image : `text` est son texte de remplacement, ceci sa source.
    pub image: Option<String>,
}

impl Span {
    pub fn plain(text: impl Into<String>) -> Span {
        Span {
            text: text.into(),
            ..Default::default()
        }
    }
}

/// Puce d'un élément de liste.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Marker {
    Bullet,
    Number(u64),
    Task(bool),
}

/// Bloc de texte.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// Titre de niveau 1 à 6.
    Heading(u8, Vec<Span>),
    Para(Vec<Span>),
    /// Élément de liste ; `depth` commence à 1. `marker` vaut `None` pour un
    /// paragraphe supplémentaire du même élément.
    Item {
        depth: u8,
        marker: Option<Marker>,
        spans: Vec<Span>,
    },
    Code {
        lang: String,
        text: String,
    },
    /// Paragraphe cité.
    Quote(Vec<Span>),
    Rule,
    Table {
        head: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
    },
}

/// Texte brut d'une suite de morceaux.
pub fn plain_text(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

// ---------------------------------------------------------------------------
// Construction commune (Markdown, HTML, DOCX)

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    spans: Vec<Span>,
    bold: u32,
    italic: u32,
    code: u32,
    strike: u32,
    links: Vec<Option<String>>,
    heading: Option<u8>,
    quote: u32,
    /// Listes ouvertes : prochain numéro (`None` : puces).
    lists: Vec<Option<u64>>,
    marker: Option<Marker>,
    /// Tableau en cours : lignes, ligne en cours, cellule en cours.
    table: Option<(Vec<Row>, Row, bool)>,
}

/// Ligne de tableau : une liste de morceaux par cellule.
type Row = Vec<Vec<Span>>;

impl Builder {
    fn text(&mut self, t: &str) {
        if t.is_empty() {
            return;
        }
        let span = Span {
            text: t.to_string(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            code: self.code > 0,
            strike: self.strike > 0,
            link: self.links.iter().rev().flatten().next().cloned(),
            image: None,
        };
        match self.spans.last_mut() {
            Some(last)
                if last.image.is_none()
                    && (last.bold, last.italic, last.code, last.strike, &last.link)
                        == (span.bold, span.italic, span.code, span.strike, &span.link) =>
            {
                last.text.push_str(t)
            }
            _ => self.spans.push(span),
        }
    }

    fn image(&mut self, alt: String, src: String) {
        self.spans.push(Span {
            text: alt,
            image: Some(src),
            link: self.links.iter().rev().flatten().next().cloned(),
            ..Default::default()
        });
    }

    fn start_item(&mut self) {
        self.flush();
        let m = match self.lists.last_mut() {
            Some(Some(n)) => {
                let m = Marker::Number(*n);
                *n += 1;
                m
            }
            _ => Marker::Bullet,
        };
        self.marker = Some(m);
    }

    /// Termine le bloc de texte en cours selon le contexte.
    fn flush(&mut self) {
        let mut spans = std::mem::take(&mut self.spans);
        // Blancs superflus en tête et en fin de bloc.
        if let Some(f) = spans.first_mut() {
            f.text = f.text.trim_start().to_string();
        }
        if let Some(l) = spans.last_mut() {
            l.text = l.text.trim_end().to_string();
        }
        spans.retain(|s| !s.text.is_empty() || s.image.is_some());
        if let Some((_, row, _)) = self.table.as_mut() {
            if let Some(cell) = row.last_mut() {
                if !cell.is_empty() && !spans.is_empty() {
                    cell.push(Span::plain(" "));
                }
                cell.extend(spans);
            }
            return;
        }
        if spans.is_empty() {
            return;
        }
        let block = if let Some(level) = self.heading {
            Block::Heading(level, spans)
        } else if !self.lists.is_empty() {
            Block::Item {
                depth: self.lists.len().min(9) as u8,
                marker: self.marker.take(),
                spans,
            }
        } else if self.quote > 0 {
            Block::Quote(spans)
        } else {
            Block::Para(spans)
        };
        self.blocks.push(block);
    }

    fn push(&mut self, b: Block) {
        self.flush();
        self.blocks.push(b);
    }

    fn table_start(&mut self) {
        self.flush();
        self.table = Some((Vec::new(), Vec::new(), false));
    }

    fn row_start(&mut self) {
        if let Some((_, row, _)) = self.table.as_mut() {
            row.clear();
        }
    }

    fn cell_start(&mut self) {
        self.flush();
        if let Some((_, row, _)) = self.table.as_mut() {
            row.push(Vec::new());
        }
    }

    fn row_end(&mut self) {
        self.flush();
        if let Some((rows, row, _)) = self.table.as_mut() {
            if !row.is_empty() {
                rows.push(std::mem::take(row));
            }
        }
    }

    fn table_end(&mut self) {
        self.flush();
        if let Some((mut rows, _, _)) = self.table.take() {
            if rows.is_empty() {
                return;
            }
            // La première ligne sert d'en-tête, comme en Markdown.
            let head = rows.remove(0);
            self.blocks.push(Block::Table { head, rows });
        }
    }

    fn finish(mut self) -> Vec<Block> {
        if self.table.is_some() {
            self.table_end();
        }
        self.flush();
        self.blocks
    }
}

// ---------------------------------------------------------------------------
// Markdown → blocs

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
}

fn level(l: HeadingLevel) -> u8 {
    match l {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// Lit du Markdown.
pub fn parse(md: &str) -> Vec<Block> {
    let mut b = Builder::default();
    let mut code: Option<(String, String)> = None;
    let mut image: Option<(String, String)> = None;
    let mut meta = false;
    for ev in Parser::new_ext(md, options()) {
        if let Some((_, alt)) = image.as_mut() {
            match ev {
                Event::End(TagEnd::Image) => {
                    let (src, alt) = image.take().unwrap_or_default();
                    b.image(alt, src);
                }
                Event::Text(t) | Event::Code(t) => alt.push_str(&t),
                _ => {}
            }
            continue;
        }
        if let Some((_, text)) = code.as_mut() {
            match ev {
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, mut text) = code.take().unwrap_or_default();
                    if text.ends_with('\n') {
                        text.pop();
                    }
                    b.push(Block::Code { lang, text });
                }
                Event::Text(t) => text.push_str(&t),
                _ => {}
            }
            continue;
        }
        match ev {
            Event::Start(Tag::MetadataBlock(_)) => meta = true,
            Event::End(TagEnd::MetadataBlock(_)) => meta = false,
            _ if meta => {}
            Event::Start(Tag::Paragraph) => {}
            Event::End(TagEnd::Paragraph) => b.flush(),
            Event::Start(Tag::Heading { level: l, .. }) => {
                b.flush();
                b.heading = Some(level(l));
            }
            Event::End(TagEnd::Heading(_)) => {
                b.flush();
                b.heading = None;
            }
            Event::Start(Tag::BlockQuote(_)) => {
                b.flush();
                b.quote += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                b.flush();
                b.quote = b.quote.saturating_sub(1);
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                b.flush();
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => {
                        l.split_whitespace().next().unwrap_or_default().to_string()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                code = Some((lang, String::new()));
            }
            Event::Start(Tag::List(first)) => {
                b.flush();
                b.lists.push(first);
            }
            Event::End(TagEnd::List(_)) => {
                b.flush();
                b.lists.pop();
            }
            Event::Start(Tag::Item) => b.start_item(),
            Event::End(TagEnd::Item) => b.flush(),
            Event::TaskListMarker(done) => b.marker = Some(Marker::Task(done)),
            Event::Start(Tag::Table(_)) => b.table_start(),
            Event::End(TagEnd::Table) => b.table_end(),
            Event::Start(Tag::TableHead) => {
                b.row_start();
            }
            Event::End(TagEnd::TableHead) => b.row_end(),
            Event::Start(Tag::TableRow) => b.row_start(),
            Event::End(TagEnd::TableRow) => b.row_end(),
            Event::Start(Tag::TableCell) => b.cell_start(),
            Event::End(TagEnd::TableCell) => b.flush(),
            Event::Start(Tag::Emphasis) => b.italic += 1,
            Event::End(TagEnd::Emphasis) => b.italic = b.italic.saturating_sub(1),
            Event::Start(Tag::Strong) => b.bold += 1,
            Event::End(TagEnd::Strong) => b.bold = b.bold.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => b.strike += 1,
            Event::End(TagEnd::Strikethrough) => b.strike = b.strike.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) => b.links.push(Some(dest_url.to_string())),
            Event::End(TagEnd::Link) => {
                b.links.pop();
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                image = Some((dest_url.to_string(), String::new()))
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                b.flush();
                b.text(&format!("[^{label}]: "));
            }
            Event::End(TagEnd::FootnoteDefinition) => b.flush(),
            Event::FootnoteReference(label) => b.text(&format!("[^{label}]")),
            Event::Text(t) => b.text(&t),
            Event::Code(t) => {
                b.code += 1;
                b.text(&t);
                b.code -= 1;
            }
            Event::InlineMath(t) | Event::DisplayMath(t) => b.text(&t),
            Event::SoftBreak => b.text(" "),
            Event::HardBreak => b.text("\n"),
            Event::Rule => b.push(Block::Rule),
            Event::Html(h) | Event::InlineHtml(h) => {
                // HTML brut : seul son texte est gardé.
                let t = crate::office::html(&h);
                b.text(t.trim_matches('\n'));
            }
            _ => {}
        }
    }
    b.finish()
}

// ---------------------------------------------------------------------------
// Blocs → Markdown

/// Échappe les caractères qui ont un sens en Markdown dans du texte courant.
fn escape(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Échappe un début de ligne qui serait lu comme un titre, une liste, une
/// citation ou un bloc de code.
fn escape_line_start(line: &str) -> String {
    let t = line.trim_start();
    let lead = &line[..line.len() - t.len()];
    let lead = if lead.len() >= 4 { "" } else { lead };
    let needs = t.starts_with('#')
        || t.starts_with("- ")
        || t.starts_with("+ ")
        || t.starts_with("* ")
        || t == "-"
        || t.starts_with("~~~")
        || t.starts_with("===")
        || t.starts_with("---")
        || {
            let digits = t.chars().take_while(char::is_ascii_digit).count();
            digits > 0 && (t[digits..].starts_with(". ") || t[digits..].starts_with(") "))
        };
    if !needs {
        return format!("{lead}{t}");
    }
    if let Some(d) = t.find(|c: char| !c.is_ascii_digit()).filter(|&d| d > 0) {
        return format!("{lead}{}\\{}", &t[..d], &t[d..]);
    }
    format!("{lead}\\{t}")
}

fn code_span(t: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in t.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat(longest + 1);
    let pad = if t.starts_with('`') || t.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{t}{pad}{fence}")
}

fn url(u: &str) -> String {
    if u.contains([' ', '(', ')']) {
        format!("<{}>", u.replace('>', "%3E"))
    } else {
        u.to_string()
    }
}

/// Morceaux → Markdown sur une ligne logique (« \n » : retour forcé).
fn inline(spans: &[Span]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < spans.len() {
        // Morceaux consécutifs du même lien : un seul lien.
        let link = spans[i].link.clone();
        let mut j = i + 1;
        if link.is_some() {
            while j < spans.len() && spans[j].link == link {
                j += 1;
            }
        }
        let mut inner = String::new();
        for s in &spans[i..j] {
            inner.push_str(&styled(s));
        }
        match link {
            Some(l) if spans[i..j].iter().all(|s| s.image.is_none()) || j > i => {
                let t = if inner.trim().is_empty() {
                    escape(&l)
                } else {
                    inner
                };
                out.push_str(&format!("[{t}]({})", url(&l)));
            }
            _ => out.push_str(&inner),
        }
        i = j;
    }
    out
}

fn styled(s: &Span) -> String {
    if let Some(src) = &s.image {
        return format!("![{}]({})", escape(&s.text), url(src));
    }
    let mut parts = Vec::new();
    for (k, line) in s.text.split('\n').enumerate() {
        if k > 0 {
            parts.push("\\\n".to_string());
        }
        let core = line.trim();
        if core.is_empty() {
            parts.push(line.to_string());
            continue;
        }
        let lead = &line[..line.len() - line.trim_start().len()];
        let trail = &line[line.trim_end().len()..];
        let mut t = if s.code {
            code_span(core)
        } else {
            escape(core)
        };
        if s.strike {
            t = format!("~~{t}~~");
        }
        if s.italic {
            t = format!("*{t}*");
        }
        if s.bold {
            t = format!("**{t}**");
        }
        parts.push(format!("{lead}{t}{trail}"));
    }
    parts.concat()
}

/// Paragraphe Markdown : échappe le début de chaque ligne.
fn para(spans: &[Span]) -> String {
    inline(spans)
        .split('\n')
        .map(escape_line_start)
        .collect::<Vec<_>>()
        .join("\n")
}

fn cell(spans: &[Span]) -> String {
    inline(spans).replace("\\\n", " ").replace('\n', " ")
}

/// Écrit des blocs en Markdown (CommonMark + tableaux GFM).
pub fn to_markdown(blocks: &[Block]) -> String {
    let mut out = String::new();
    let mut prev_item = false;
    // Profondeur de l'élément précédent : une liste ne peut s'ouvrir qu'un
    // niveau plus bas (sinon l'indentation ferait un bloc de code).
    let mut last_depth = 0u8;
    for b in blocks {
        let is_item = matches!(b, Block::Item { .. });
        if !out.is_empty() {
            out.push_str(if is_item && prev_item { "\n" } else { "\n\n" });
        }
        prev_item = is_item;
        if !is_item {
            last_depth = 0;
        }
        match b {
            Block::Heading(l, s) => {
                let text = cell(s);
                out.push_str(&format!("{} {}", "#".repeat(*l as usize), text.trim()));
            }
            Block::Para(s) => out.push_str(&para(s)),
            Block::Quote(s) => out.push_str(
                &para(s)
                    .split('\n')
                    .map(|l| format!("> {l}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            Block::Item {
                depth,
                marker,
                spans,
            } => {
                let depth = (*depth).clamp(1, last_depth + 1);
                last_depth = depth;
                let indent = "    ".repeat(depth.saturating_sub(1) as usize);
                let head = match marker {
                    Some(Marker::Bullet) => "- ".to_string(),
                    Some(Marker::Number(n)) => format!("{n}. "),
                    Some(Marker::Task(done)) => {
                        format!("- [{}] ", if *done { "x" } else { " " })
                    }
                    None => "  ".to_string(),
                };
                let body = inline(spans);
                let cont = format!("{indent}{}", " ".repeat(head.len()));
                let mut lines = body.split('\n');
                out.push_str(&format!(
                    "{indent}{head}{}",
                    lines.next().unwrap_or_default()
                ));
                for l in lines {
                    out.push('\n');
                    out.push_str(&cont);
                    out.push_str(l);
                }
            }
            Block::Code { lang, text } => {
                let mut fence = "```".to_string();
                while text.contains(&fence) {
                    fence.push('`');
                }
                out.push_str(&format!("{fence}{lang}\n{text}\n{fence}"));
            }
            Block::Rule => out.push_str("---"),
            Block::Table { head, rows } => {
                let cols = rows
                    .iter()
                    .map(Vec::len)
                    .chain(std::iter::once(head.len()))
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let line = |r: &[Vec<Span>]| {
                    let mut cells: Vec<String> = r.iter().map(|c| cell(c)).collect();
                    cells.resize(cols, String::new());
                    format!("| {} |", cells.join(" | "))
                };
                // L'en-tête est déjà mis en valeur : pas de gras en plus.
                let head: Vec<Vec<Span>> = head
                    .iter()
                    .map(|c| {
                        c.iter()
                            .map(|s| Span {
                                bold: false,
                                ..s.clone()
                            })
                            .collect()
                    })
                    .collect();
                out.push_str(&line(&head));
                out.push('\n');
                out.push_str(&format!("|{}", " --- |".repeat(cols)));
                for r in rows {
                    out.push('\n');
                    out.push_str(&line(r));
                }
            }
        }
    }
    out.push('\n');
    out
}

// ---------------------------------------------------------------------------
// Blocs → texte

/// Texte brut lisible (titres, puces et tableaux conservés en clair).
pub fn to_text(blocks: &[Block]) -> String {
    let mut out = String::new();
    let mut prev_item = false;
    for b in blocks {
        let is_item = matches!(b, Block::Item { .. });
        if !out.is_empty() {
            out.push_str(if is_item && prev_item { "\n" } else { "\n\n" });
        }
        prev_item = is_item;
        match b {
            Block::Heading(_, s) | Block::Para(s) => out.push_str(&with_links(s)),
            Block::Quote(s) => out.push_str(
                &with_links(s)
                    .lines()
                    .map(|l| format!("  « {l}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            Block::Item {
                depth,
                marker,
                spans,
            } => {
                let indent = "  ".repeat(depth.saturating_sub(1) as usize);
                let head = marker_text(*marker);
                out.push_str(&format!("{indent}{head}{}", with_links(spans)));
            }
            Block::Code { text, .. } => out.push_str(
                &text
                    .lines()
                    .map(|l| format!("    {l}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            Block::Rule => out.push_str("————————————————"),
            Block::Table { head, rows } => {
                let line = |r: &[Vec<Span>]| {
                    r.iter()
                        .map(|c| plain_text(c).replace('\n', " "))
                        .collect::<Vec<_>>()
                        .join("\t")
                };
                out.push_str(&line(head));
                for r in rows {
                    out.push('\n');
                    out.push_str(&line(r));
                }
            }
        }
    }
    out.push('\n');
    out
}

/// Puce affichée (texte, PDF, DOCX).
pub fn marker_text(m: Option<Marker>) -> String {
    match m {
        Some(Marker::Bullet) => "• ".into(),
        Some(Marker::Number(n)) => format!("{n}. "),
        Some(Marker::Task(true)) => "☑ ".into(),
        Some(Marker::Task(false)) => "☐ ".into(),
        None => "  ".into(),
    }
}

/// Texte des morceaux, avec l'adresse des liens entre parenthèses quand elle
/// diffère du texte affiché.
fn with_links(spans: &[Span]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < spans.len() {
        let link = spans[i].link.clone();
        let mut j = i + 1;
        while link.is_some() && j < spans.len() && spans[j].link == link {
            j += 1;
        }
        let text: String = spans[i..j]
            .iter()
            .map(|s| {
                if s.image.is_some() {
                    format!("[{}]", s.text)
                } else {
                    s.text.clone()
                }
            })
            .collect();
        out.push_str(&text);
        if let Some(l) = link {
            if text.trim() != l && !l.starts_with('#') {
                out.push_str(&format!(" ({l})"));
            }
        }
        i = j;
    }
    out
}

// ---------------------------------------------------------------------------
// Markdown → HTML

/// Page HTML autonome (styles intégrés, aucune ressource externe).
pub fn to_html(md: &str, fallback_title: &str) -> String {
    let mut body = String::new();
    pulldown_cmark::html::push_html(&mut body, Parser::new_ext(md, options()));
    let title = parse(md)
        .iter()
        .find_map(|b| match b {
            Block::Heading(_, s) => Some(plain_text(s)),
            _ => None,
        })
        .unwrap_or_else(|| fallback_title.to_string());
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>\n<style>\n{CSS}</style>\n</head>\n<body>\n<main>\n{body}</main>\n</body>\n</html>\n",
        html_escape(&title)
    )
}

const CSS: &str = "body{margin:0;background:#fff;color:#1f2328;font:16px/1.6 \"Segoe UI\",system-ui,sans-serif}\n\
main{max-width:46rem;margin:0 auto;padding:2rem 1.25rem}\n\
h1,h2{border-bottom:1px solid #d8dee4;padding-bottom:.3em}\n\
a{color:#0969da}\n\
code,pre{font-family:Consolas,\"Cascadia Mono\",monospace;font-size:.9em;background:#f3f4f6;border-radius:6px}\n\
code{padding:.15em .35em}\n\
pre{padding:1em;overflow:auto}\n\
pre code{padding:0;background:none}\n\
blockquote{margin:0;padding:0 1em;color:#59636e;border-left:.25em solid #d1d9e0}\n\
table{border-collapse:collapse}\n\
th,td{border:1px solid #d1d9e0;padding:.4em .8em}\n\
img{max-width:100%}\n\
@media (prefers-color-scheme:dark){body{background:#0d1117;color:#e6edf3}a{color:#4493f8}\
code,pre{background:#161b22}th,td{border-color:#30363d}h1,h2{border-color:#30363d}}\n";

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ---------------------------------------------------------------------------
// Autres sources → blocs

/// Texte brut : paragraphes séparés par une ligne vide, retours à la ligne
/// gardés à l'intérieur d'un paragraphe.
pub fn from_plain(text: &str) -> Vec<Block> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    let flush = |cur: &mut Vec<&str>, out: &mut Vec<Block>| {
        if !cur.is_empty() {
            out.push(Block::Para(vec![Span::plain(cur.join("\n"))]));
            cur.clear();
        }
    };
    for line in text.split('\n') {
        if line.trim().is_empty() {
            flush(&mut cur, &mut out);
        } else {
            cur.push(line.trim_end());
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// Langage d'un bloc de code d'après l'extension du fichier source (`None`
/// pour un texte rédigé, rendu en paragraphes).
pub fn code_language(ext: &str) -> Option<&'static str> {
    let e = ext.to_ascii_lowercase();
    Some(match e.as_str() {
        "txt" | "text" | "log" | "nfo" | "readme" | "rst" | "adoc" | "asciidoc" | "me" => {
            return None
        }
        "py" | "pyw" | "pyi" => "python",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "jsx",
        "tsx" => "tsx",
        "rs" => "rust",
        "go" => "go",
        "c" | "h" => "c",
        "cpp" | "cxx" | "cc" | "hpp" | "hxx" => "cpp",
        "cs" => "csharp",
        "fs" | "fsx" => "fsharp",
        "vb" => "vbnet",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "php" | "phtml" => "php",
        "rb" | "erb" => "ruby",
        "pl" | "pm" => "perl",
        "lua" => "lua",
        "r" => "r",
        "sh" | "bash" | "zsh" => "bash",
        "ps1" | "psm1" | "psd1" => "powershell",
        "bat" | "cmd" => "batch",
        "sql" => "sql",
        "json" | "jsonl" | "ndjson" | "ipynb" => "json",
        "xml" | "xsd" | "xsl" | "xslt" => "xml",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "ini" | "cfg" | "conf" => "ini",
        "css" => "css",
        "scss" => "scss",
        "sass" => "sass",
        "less" => "less",
        "tex" | "latex" => "latex",
        "html" | "htm" | "xhtml" => "html",
        "csv" | "tsv" => "csv",
        "diff" | "patch" => "diff",
        "dockerfile" => "dockerfile",
        "makefile" | "mk" => "makefile",
        _ => "",
    })
}

/// Fichier texte ou code → blocs (code : un seul bloc avec son langage).
pub fn from_text_file(text: &str, ext: &str) -> Vec<Block> {
    match code_language(ext) {
        None => from_plain(text),
        Some(lang) => vec![Block::Code {
            lang: lang.to_string(),
            text: text
                .replace("\r\n", "\n")
                .trim_end_matches('\n')
                .to_string(),
        }],
    }
}

/// Feuilles d'un classeur → un tableau par feuille (titré s'il y en a
/// plusieurs). La première ligne sert d'en-tête.
pub fn from_sheets(sheets: &[(String, Vec<Vec<String>>)]) -> Vec<Block> {
    let many = sheets.len() > 1;
    let mut out = Vec::new();
    for (name, rows) in sheets {
        let rows: Vec<&Vec<String>> = rows
            .iter()
            .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
            .collect();
        if many {
            out.push(Block::Heading(2, vec![Span::plain(name.clone())]));
        }
        let Some((head, rest)) = rows.split_first() else {
            if many {
                out.push(Block::Para(vec![Span::plain("(feuille vide)")]));
            }
            continue;
        };
        let cells = |r: &Vec<String>| -> Vec<Vec<Span>> {
            r.iter().map(|c| vec![Span::plain(c.clone())]).collect()
        };
        out.push(Block::Table {
            head: cells(head),
            rows: rest.iter().map(|r| cells(r)).collect(),
        });
    }
    out
}

// ---------------------------------------------------------------------------
// HTML → blocs

/// HTML (ou XHTML d'un EPUB) → blocs : titres, paragraphes, listes,
/// citations, code, tableaux, gras, italique, liens et images.
pub fn from_html(src: &str) -> Vec<Block> {
    use crate::office::{attr, local, unescape, Tags, Token};
    const SKIP: &[&str] = &[
        "script", "style", "head", "noscript", "template", "svg", "nav",
    ];
    const BLOCK: &[&str] = &[
        "p",
        "div",
        "section",
        "article",
        "header",
        "footer",
        "main",
        "aside",
        "figure",
        "figcaption",
        "dt",
        "dd",
        "address",
        "center",
        "body",
    ];
    let mut b = Builder::default();
    let mut skip: Option<String> = None;
    let mut pre: Option<String> = None;
    let mut pre_lang = String::new();
    // Balises de mise en forme ouvertes (pour refermer dans l'ordre).
    let mut lists_html: Vec<bool> = Vec::new();
    for t in Tags::new(src) {
        if let Some(code) = pre.as_mut() {
            match &t {
                Token::Close(n) if local(n).eq_ignore_ascii_case("pre") => {
                    let text = pre.take().unwrap_or_default();
                    b.push(Block::Code {
                        lang: std::mem::take(&mut pre_lang),
                        text: text.trim_matches('\n').to_string(),
                    });
                }
                Token::Text(s) | Token::CData(s) => code.push_str(&unescape(s)),
                Token::Open { name, .. } if local(name).eq_ignore_ascii_case("br") => {
                    code.push('\n')
                }
                Token::Open { name, attrs, .. } if local(name).eq_ignore_ascii_case("code") => {
                    if let Some(c) = attr(attrs, "class") {
                        if let Some(l) = c
                            .split_whitespace()
                            .find_map(|c| c.strip_prefix("language-").or(c.strip_prefix("lang-")))
                        {
                            pre_lang = l.to_string();
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        match t {
            Token::Open { name, attrs, empty } => {
                let n = local(name).to_ascii_lowercase();
                if skip.is_some() {
                    continue;
                }
                if SKIP.contains(&n.as_str()) && !empty {
                    skip = Some(n);
                    continue;
                }
                match n.as_str() {
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        b.flush();
                        b.heading = n[1..].parse().ok();
                    }
                    "title" => {
                        // Titre du document : ignoré (souvent répété en h1).
                        skip = Some(n);
                    }
                    "ul" | "ol" if !empty => {
                        b.flush();
                        let ordered = n == "ol";
                        lists_html.push(ordered);
                        let start = attr(attrs, "start").and_then(|s| s.trim().parse().ok());
                        b.lists.push(ordered.then(|| start.unwrap_or(1)));
                    }
                    "li" => b.start_item(),
                    "blockquote" => {
                        b.flush();
                        b.quote += 1;
                    }
                    "pre" if !empty => {
                        b.flush();
                        pre = Some(String::new());
                    }
                    "hr" => b.push(Block::Rule),
                    "br" => b.text("\n"),
                    "table" if !empty => b.table_start(),
                    "tr" => b.row_start(),
                    "td" | "th" => b.cell_start(),
                    "b" | "strong" => b.bold += 1,
                    "i" | "em" | "cite" | "dfn" => b.italic += 1,
                    "code" | "kbd" | "samp" | "tt" => b.code += 1,
                    "s" | "del" | "strike" => b.strike += 1,
                    "a" if !empty => b.links.push(attr(attrs, "href").map(|h| h.into_owned())),
                    "img" => {
                        let alt = attr(attrs, "alt")
                            .map(|a| a.into_owned())
                            .unwrap_or_default();
                        if let Some(src) = attr(attrs, "src") {
                            b.image(alt, src.into_owned());
                        }
                    }
                    n if BLOCK.contains(&n) => b.flush(),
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
                match n.as_str() {
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        b.flush();
                        b.heading = None;
                    }
                    "ul" | "ol" => {
                        if lists_html.pop().is_some() {
                            b.flush();
                            b.lists.pop();
                        }
                    }
                    "li" => b.flush(),
                    "blockquote" => {
                        b.flush();
                        b.quote = b.quote.saturating_sub(1);
                    }
                    "table" => b.table_end(),
                    "tr" => b.row_end(),
                    "td" | "th" => b.flush(),
                    "b" | "strong" => b.bold = b.bold.saturating_sub(1),
                    "i" | "em" | "cite" | "dfn" => b.italic = b.italic.saturating_sub(1),
                    "code" | "kbd" | "samp" | "tt" => b.code = b.code.saturating_sub(1),
                    "s" | "del" | "strike" => b.strike = b.strike.saturating_sub(1),
                    "a" => {
                        b.links.pop();
                    }
                    n if BLOCK.contains(&n) => b.flush(),
                    _ => {}
                }
            }
            Token::Text(s) | Token::CData(s) => {
                if skip.is_some() {
                    continue;
                }
                let s = unescape(s);
                // Blancs HTML réduits à un espace.
                let mut t = String::with_capacity(s.len());
                let mut space = b.spans.last().is_none_or(|l| l.text.ends_with([' ', '\n']));
                for c in s.chars() {
                    if c.is_whitespace() && c != '\u{a0}' {
                        if !space {
                            t.push(' ');
                            space = true;
                        }
                    } else {
                        t.push(c);
                        space = false;
                    }
                }
                b.text(&t);
            }
        }
    }
    b.finish()
}

// ---------------------------------------------------------------------------
// DOCX → blocs

/// `word/document.xml` (et ses liens) → blocs : styles de titre (Heading,
/// Titre, Title), listes numérotées ou à puces, gras, italique, barré,
/// liens et tableaux. `numbering` : pour chaque numérotation (`numId`),
/// niveau par niveau, `true` si elle est numérotée (sinon à puces).
pub fn from_docx(
    xml: &str,
    rels: &std::collections::HashMap<String, String>,
    numbering: &std::collections::HashMap<String, Vec<bool>>,
) -> Vec<Block> {
    use crate::office::{attr, local, unescape, Tags, Token};
    let mut b = Builder::default();
    let mut num_id = String::new();
    let mut counters: std::collections::HashMap<String, Vec<u64>> = Default::default();
    let mut in_t = false;
    let mut in_rpr = false;
    let mut in_ppr = false;
    let mut run = (false, false, false);
    let mut para_heading: Option<u8> = None;
    let mut para_list: Option<u8> = None;
    let mut para_style = String::new();
    let mut tables = 0u32;
    let on = |attrs: &str| !matches!(attr(attrs, "val").as_deref(), Some("0" | "false" | "none"));
    for t in Tags::new(xml) {
        match t {
            Token::Open { name, attrs, empty } => match local(name) {
                "p" if !empty => {
                    para_heading = None;
                    para_list = None;
                    para_style.clear();
                    num_id.clear();
                }
                "pPr" if !empty => in_ppr = true,
                "pStyle" if in_ppr => {
                    para_style = attr(attrs, "val")
                        .map(|s| s.into_owned())
                        .unwrap_or_default();
                    para_heading = heading_style(&para_style);
                    if para_style.to_ascii_lowercase().contains("quote")
                        || para_style.to_ascii_lowercase().contains("citation")
                    {
                        b.quote = 1;
                    }
                }
                "ilvl" if in_ppr => {
                    let lvl: u8 = attr(attrs, "val").and_then(|v| v.parse().ok()).unwrap_or(0);
                    para_list = Some(lvl.saturating_add(1).min(9));
                }
                "numPr" if in_ppr => {
                    para_list.get_or_insert(1);
                }
                "numId" if in_ppr => {
                    num_id = attr(attrs, "val")
                        .map(|v| v.into_owned())
                        .unwrap_or_default();
                    if num_id == "0" {
                        // numId 0 : numérotation retirée.
                        para_list = None;
                    }
                }
                "r" if !empty => run = (false, false, false),
                "rPr" if !empty => in_rpr = true,
                "b" if in_rpr => run.0 = on(attrs),
                "i" if in_rpr => run.1 = on(attrs),
                "strike" | "dstrike" if in_rpr => run.2 = on(attrs),
                "t" if !empty => {
                    in_t = true;
                    if b.spans.is_empty() && b.marker.is_none() && b.table.is_none() {
                        // Début du texte du paragraphe : contexte du bloc.
                        b.heading = para_heading;
                        if let Some(depth) = para_list.filter(|_| num_id != "0") {
                            b.lists = vec![None; depth as usize];
                            let lvl = depth as usize - 1;
                            let ordered = numbering
                                .get(&num_id)
                                .and_then(|l| l.get(lvl))
                                .copied()
                                .unwrap_or(false);
                            let c = counters.entry(num_id.clone()).or_default();
                            c.resize(lvl + 1, 0);
                            c[lvl] += 1;
                            b.marker = Some(if ordered {
                                Marker::Number(c[lvl])
                            } else {
                                Marker::Bullet
                            });
                        }
                    }
                }
                "tab" if !in_ppr => b.text("\t"),
                "br" | "cr" => b.text("\n"),
                "hyperlink" if !empty => {
                    // `attr` compare les noms sans préfixe : « r:id » → « id ».
                    let target = attr(attrs, "id")
                        .and_then(|id| rels.get(id.as_ref()).cloned())
                        .or_else(|| attr(attrs, "anchor").map(|a| format!("#{a}")));
                    b.links.push(target);
                }
                "tbl" if !empty => {
                    tables += 1;
                    if tables == 1 {
                        b.table_start();
                    }
                }
                "tr" if !empty && tables == 1 => b.row_start(),
                "tc" if !empty && tables == 1 => b.cell_start(),
                _ => {}
            },
            Token::Close(name) => match local(name) {
                "pPr" => in_ppr = false,
                "rPr" => {
                    in_rpr = false;
                }
                "t" => in_t = false,
                "p" => {
                    b.flush();
                    b.heading = None;
                    b.lists.clear();
                    b.marker = None;
                    b.quote = 0;
                }
                "hyperlink" => {
                    b.links.pop();
                }
                "tc" if tables == 1 => b.flush(),
                "tr" if tables == 1 => b.row_end(),
                "tbl" => {
                    if tables == 1 {
                        b.table_end();
                    }
                    tables = tables.saturating_sub(1);
                }
                _ => {}
            },
            Token::Text(s) if in_t => {
                let (bold, italic, strike) = run;
                b.bold = bold as u32;
                b.italic = italic as u32;
                b.strike = strike as u32;
                b.text(&unescape(s));
                b.bold = 0;
                b.italic = 0;
                b.strike = 0;
            }
            _ => {}
        }
    }
    b.finish()
}

/// Niveau de titre d'un style de paragraphe Word (« Heading2 », « Titre1 »,
/// « heading 3 », « Title »).
fn heading_style(style: &str) -> Option<u8> {
    let s = style.to_ascii_lowercase().replace([' ', '-', '_'], "");
    if s == "title" || s == "titre" {
        return Some(1);
    }
    for p in ["heading", "titre", "berschrift", "titolo", "ttulo", "kop"] {
        if let Some(rest) = s.strip_prefix(p) {
            return rest
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=9).contains(n))
                .map(|n| n.min(6));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const MD: &str = "---\ntitre: essai\n---\n\n# Titre *principal*\n\nUn **paragraphe** avec un [lien](https://exemple.fr) et du `code`.\nDeuxième ligne.\n\n- un\n- deux\n    1. a\n    2. b\n- [x] fait\n\n> Citation\n\n```rust\nfn main() {}\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n---\n\n![logo](img/logo.png)\n";

    #[test]
    fn lecture_markdown() {
        let b = parse(MD);
        assert_eq!(
            b[0],
            Block::Heading(
                1,
                vec![
                    Span::plain("Titre "),
                    Span {
                        text: "principal".into(),
                        italic: true,
                        ..Default::default()
                    }
                ]
            )
        );
        let Block::Para(p) = &b[1] else {
            panic!("{:?}", b[1])
        };
        assert!(p.iter().any(|s| s.bold && s.text == "paragraphe"));
        assert!(p
            .iter()
            .any(|s| s.link.as_deref() == Some("https://exemple.fr") && s.text == "lien"));
        assert!(p.iter().any(|s| s.code && s.text == "code"));
        let items: Vec<(u8, Option<Marker>, String)> = b
            .iter()
            .filter_map(|x| match x {
                Block::Item {
                    depth,
                    marker,
                    spans,
                } => Some((*depth, *marker, plain_text(spans))),
                _ => None,
            })
            .collect();
        assert_eq!(
            items,
            vec![
                (1, Some(Marker::Bullet), "un".into()),
                (1, Some(Marker::Bullet), "deux".into()),
                (2, Some(Marker::Number(1)), "a".into()),
                (2, Some(Marker::Number(2)), "b".into()),
                (1, Some(Marker::Task(true)), "fait".into()),
            ]
        );
        assert!(b.contains(&Block::Quote(vec![Span::plain("Citation")])));
        assert!(b.contains(&Block::Code {
            lang: "rust".into(),
            text: "fn main() {}".into()
        }));
        assert!(b.iter().any(|x| matches!(x, Block::Table { head, rows }
            if plain_text(&head[1]) == "B" && plain_text(&rows[0][0]) == "1")));
        assert!(b.contains(&Block::Rule));
        // Métadonnées YAML ignorées.
        assert!(!to_text(&b).contains("titre: essai"));
    }

    #[test]
    fn aller_retour_markdown() {
        let b = parse(MD);
        let md = to_markdown(&b);
        assert_eq!(parse(&md), b, "{md}");
        assert!(md.contains("[lien](https://exemple.fr)"));
        assert!(md.contains("![logo](img/logo.png)"));
        assert!(md.contains("- [x] fait"));
        assert!(md.contains("    1. a"));
    }

    #[test]
    fn texte_brut_echappe() {
        let src = "# pas un titre\n1. pas une liste\n*étoiles* et _soulignés_\n\nParagraphe 2";
        let md = to_markdown(&from_plain(src));
        let back = parse(&md);
        assert_eq!(back.len(), 2, "{md}");
        assert_eq!(to_text(&back).trim(), src.trim(), "{md}");
    }

    #[test]
    fn code_et_langage() {
        let b = from_text_file("print('x')\n", "py");
        assert_eq!(to_markdown(&b), "```python\nprint('x')\n```\n");
        assert!(matches!(
            from_text_file("a\n\nb", "txt")[..],
            [Block::Para(_), Block::Para(_)]
        ));
        // Un bloc de code contenant ``` reçoit une clôture plus longue.
        let b = vec![Block::Code {
            lang: String::new(),
            text: "```\nx\n```".into(),
        }];
        assert_eq!(parse(&to_markdown(&b)), b);
    }

    #[test]
    fn html_vers_blocs() {
        let html = "<html><head><title>T</title><style>p{}</style></head><body>\
            <h2>Section</h2><p>Du <b>gras</b>, de l'<em>italique</em> et un \
            <a href=\"https://a.fr/x\">lien</a>.<br>Ligne 2</p>\
            <ul><li>un</li><li>deux<ol><li>a</li></ol></li></ul>\
            <blockquote><p>cité</p></blockquote>\
            <pre><code class=\"language-js\">let a = 1 &lt; 2;\n</code></pre>\
            <table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>\
            <img src=\"i.png\" alt=\"image\"></body></html>";
        let b = from_html(html);
        let md = to_markdown(&b);
        assert!(md.starts_with("## Section\n\nDu **gras**, de l'*italique* et un [lien](https://a.fr/x).\\\nLigne 2"), "{md}");
        assert!(md.contains("- un\n- deux\n    1. a"), "{md}");
        assert!(md.contains("> cité"), "{md}");
        assert!(md.contains("```js\nlet a = 1 < 2;\n```"), "{md}");
        assert!(md.contains("| A | B |\n| --- | --- |\n| 1 | 2 |"), "{md}");
        assert!(md.contains("![image](i.png)"), "{md}");
        assert!(!md.contains("p{}") && !md.contains("\nT\n"), "{md}");
    }

    #[test]
    fn docx_vers_blocs() {
        let xml = r#"<w:document><w:body>
            <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Titre</w:t></w:r></w:p>
            <w:p><w:r><w:t xml:space="preserve">Du </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>gras</w:t></w:r>
              <w:r><w:rPr><w:i w:val="0"/></w:rPr><w:t xml:space="preserve"> et </w:t></w:r>
              <w:hyperlink r:id="rId5"><w:r><w:t>lien</w:t></w:r></w:hyperlink></w:p>
            <w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="2"/></w:numPr></w:pPr><w:r><w:t>point</w:t></w:r></w:p>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr>
              <w:tr><w:tc><w:p><w:r><w:t>1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            </w:body></w:document>"#;
        let rels = [("rId5".to_string(), "https://b.fr".to_string())]
            .into_iter()
            .collect();
        let md = to_markdown(&from_docx(xml, &rels, &Default::default()));
        assert_eq!(
            md,
            "# Titre\n\nDu **gras** et [lien](https://b.fr)\n\n- point\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n"
        );
        assert_eq!(heading_style("Titre2"), Some(2));
        assert_eq!(heading_style("heading 3"), Some(3));
        assert_eq!(heading_style("Normal"), None);
    }

    #[test]
    fn classeur_vers_tableau() {
        let sheets = vec![
            (
                "Ventes".to_string(),
                vec![
                    vec!["Mois".into(), "Total".into()],
                    vec!["Janvier".into(), "12|5".into()],
                ],
            ),
            ("Vide".to_string(), vec![]),
        ];
        let md = to_markdown(&from_sheets(&sheets));
        assert_eq!(
            md,
            "## Ventes\n\n| Mois | Total |\n| --- | --- |\n| Janvier | 12\\|5 |\n\n## Vide\n\n(feuille vide)\n"
        );
    }

    #[test]
    fn page_html() {
        let h = to_html("# Bonjour <toi>\n\nTexte", "secours");
        assert!(
            h.contains("<title>Bonjour</title>")
                || h.contains("<title>Bonjour &lt;toi&gt;</title>"),
            "{h}"
        );
        assert!(h.contains("<h1>"));
        assert!(h.contains("<meta charset=\"utf-8\">"));
        assert!(to_html("texte", "secours").contains("<title>secours</title>"));
    }
}
