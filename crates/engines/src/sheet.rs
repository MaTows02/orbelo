//! Tableurs : classeurs (XLSX, XLS, XLSB, ODS) et fichiers CSV/TSV.
//!
//! Seules les **valeurs** des cellules sont converties (les formules sont
//! remplacées par leur dernier résultat enregistré ; mise en forme, graphiques
//! et images ne sont pas repris).

use crate::{Error, Result};
use calamine::{Data, Reader};
use std::path::Path;

/// Taille maximale d'un CSV converti en XLSX (le classeur est construit en mémoire).
const MAX_CSV: u64 = 200 << 20;
const MAX_ROWS: usize = 1_048_576;
const MAX_COLS: usize = 16_384;

/// Une feuille : nom et lignes de cellules.
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    Number(f64),
    Bool(bool),
    /// Date/heure Excel (numéro de série, calendrier 1900).
    Date(f64),
}

/// Lit toutes les feuilles d'un classeur.
pub fn read_workbook(path: &Path) -> Result<Vec<Sheet>> {
    let mut wb = calamine::open_workbook_auto(path)
        .map_err(|e| Error(format!("classeur illisible : {}", short(&e.to_string()))))?;
    let names = wb.sheet_names().to_vec();
    let mut out = Vec::new();
    for name in names {
        let range = wb
            .worksheet_range(&name)
            .map_err(|e| Error(format!("feuille illisible : {}", short(&e.to_string()))))?;
        // Les cellules commencent à `start` : les lignes et colonnes vides en
        // tête sont rétablies pour garder les coordonnées d'origine.
        let (r0, c0) = range
            .start()
            .map(|(r, c)| (r as usize, c as usize))
            .unwrap_or((0, 0));
        let mut rows: Vec<Vec<Cell>> = vec![Vec::new(); r0];
        for row in range.rows() {
            let mut cells = vec![Cell::Empty; c0];
            cells.extend(row.iter().map(cell));
            while cells.last() == Some(&Cell::Empty) {
                cells.pop();
            }
            rows.push(cells);
        }
        while rows.last().is_some_and(|r| r.is_empty()) {
            rows.pop();
        }
        out.push(Sheet { name, rows });
    }
    if out.is_empty() {
        return Err(Error("classeur sans feuille".into()));
    }
    Ok(out)
}

fn short(s: &str) -> String {
    s.chars().take(120).collect()
}

fn cell(d: &Data) -> Cell {
    match d {
        Data::Empty => Cell::Empty,
        Data::Int(i) => Cell::Number(*i as f64),
        Data::Float(f) => Cell::Number(*f),
        Data::String(s) => Cell::Text(s.clone()),
        Data::Bool(b) => Cell::Bool(*b),
        Data::DateTime(dt) if dt.is_datetime() => {
            // Calendrier 1904 (anciens classeurs Mac) ramené au calendrier 1900.
            let v = dt.as_f64();
            Cell::Date(if is_1904(dt) { v + 1462.0 } else { v })
        }
        Data::DateTime(dt) => Cell::Number(dt.as_f64()),
        Data::DateTimeIso(s) | Data::DurationIso(s) => Cell::Text(s.clone()),
        Data::Error(e) => Cell::Text(format!("#{e:?}")),
    }
}

fn is_1904(dt: &calamine::ExcelDateTime) -> bool {
    // Pas d'accesseur public : le format de débogage expose le drapeau.
    format!("{dt:?}").contains("is_1904: true")
}

/// Date ISO (AAAA-MM-JJ, avec l'heure si elle n'est pas minuit) d'un numéro
/// de série Excel.
pub fn excel_date(serial: f64) -> String {
    // Excel compte le 29/02/1900 (inexistant) : décalage à partir du 01/03/1900.
    let days = serial.floor() as i64;
    let mut secs = ((serial - serial.floor()) * 86_400.0).round() as i64;
    let days = if days < 61 { days + 1 } else { days };
    let (mut d, mut s) = (days, secs);
    if s >= 86_400 {
        d += 1;
        s -= 86_400;
    }
    secs = s;
    // 1899-12-30 = jour 0 (après correction), soit -25 569 jours depuis 1970.
    let (y, m, day) = civil(d - 25_569);
    if secs == 0 {
        format!("{y:04}-{m:02}-{day:02}")
    } else {
        format!(
            "{y:04}-{m:02}-{day:02} {:02}:{:02}:{:02}",
            secs / 3600,
            secs / 60 % 60,
            secs % 60
        )
    }
}

/// Jours depuis le 01/01/1970 → (année, mois, jour), calendrier grégorien.
pub fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn number(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 {
        format!("{}", f as i64)
    } else {
        format!("{f}")
    }
}

/// Feuille → CSV (UTF-8 avec BOM, séparateur virgule, fins de ligne CRLF).
/// Valeur affichée d'une cellule (nombres sans zéros inutiles, dates ISO).
pub fn cell_text(c: &Cell) -> String {
    match c {
        Cell::Empty => String::new(),
        Cell::Text(s) => s.clone(),
        Cell::Number(f) => number(*f),
        Cell::Bool(b) => (if *b { "TRUE" } else { "FALSE" }).into(),
        Cell::Date(d) => excel_date(*d),
    }
}

pub fn to_csv(sheet: &Sheet) -> Vec<u8> {
    let mut out = String::from("\u{feff}");
    for row in &sheet.rows {
        for (i, c) in row.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let v = cell_text(c);
            if v.contains([',', '"', '\n', '\r']) {
                out.push('"');
                out.push_str(&v.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(&v);
            }
        }
        out.push_str("\r\n");
    }
    out.into_bytes()
}

/// Lit un CSV/TSV : encodage détecté comme pour un texte, séparateur deviné
/// (tabulation, point-virgule ou virgule) d'après les premières lignes.
pub fn read_csv(path: &Path) -> Result<Sheet> {
    if fileops::size_of(path) > MAX_CSV {
        return Err(Error("fichier CSV trop volumineux (200 Mo au plus)".into()));
    }
    let data = std::fs::read(path)?;
    if !crate::pdf::looks_like_text(&data) {
        return Err(Error("ce fichier ne contient pas du texte".into()));
    }
    let text = crate::pdf::read_text(&data);
    let tsv = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("tsv"));
    let sep = if tsv { '\t' } else { guess_sep(&text) };
    let rows = parse_csv(&text, sep);
    if rows.len() > MAX_ROWS || rows.iter().any(|r| r.len() > MAX_COLS) {
        return Err(Error(
            "trop de lignes ou de colonnes pour un classeur Excel".into(),
        ));
    }
    let rows = rows
        .into_iter()
        .map(|r| {
            r.into_iter()
                .map(|v| {
                    if v.is_empty() {
                        Cell::Empty
                    } else if let Some(n) = parse_number(&v, sep) {
                        Cell::Number(n)
                    } else {
                        Cell::Text(v)
                    }
                })
                .collect()
        })
        .collect();
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Feuille1".into());
    Ok(Sheet { name, rows })
}

fn guess_sep(text: &str) -> char {
    let head: String = text.lines().take(20).collect::<Vec<_>>().join("\n");
    let count = |c: char| head.matches(c).count();
    [('\t', count('\t')), (';', count(';')), (',', count(','))]
        .into_iter()
        .max_by_key(|&(_, n)| n)
        .filter(|&(_, n)| n > 0)
        .map(|(c, _)| c)
        .unwrap_or(',')
}

/// Nombre écrit simplement (« 12 », « -3.5 », et « 3,5 » si le séparateur
/// n'est pas la virgule). Les codes à zéros initiaux (« 007 ») restent du texte.
fn parse_number(v: &str, sep: char) -> Option<f64> {
    let t = v.trim();
    if t.is_empty() || t.len() > 30 {
        return None;
    }
    let digits = t.trim_start_matches(['-', '+']);
    if digits.len() > 1
        && digits.starts_with('0')
        && !digits.starts_with("0.")
        && !digits.starts_with("0,")
    {
        return None;
    }
    if !t
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | ',' | 'e' | 'E'))
    {
        return None;
    }
    let s = if sep != ',' && t.matches(',').count() == 1 && !t.contains('.') {
        t.replace(',', ".")
    } else {
        t.to_string()
    };
    s.parse::<f64>().ok().filter(|f| f.is_finite())
}

/// Analyse CSV (RFC 4180 : champs entre guillemets, guillemets doublés,
/// retours à la ligne dans un champ).
pub fn parse_csv(text: &str, sep: char) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            c if c == sep => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                any = false;
            }
            c => field.push(c),
        }
    }
    if any {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Écrit des feuilles dans un classeur XLSX (valeurs seulement).
pub fn to_xlsx(sheets: &[Sheet]) -> Result<Vec<u8>> {
    use rust_xlsxwriter::{Format as XFormat, Workbook};
    let mut wb = Workbook::new();
    let date = XFormat::new().set_num_format("yyyy-mm-dd");
    let datetime = XFormat::new().set_num_format("yyyy-mm-dd hh:mm:ss");
    let err = |e: rust_xlsxwriter::XlsxError| Error(format!("échec de l'écriture XLSX : {e}"));
    let mut used = Vec::<String>::new();
    for sheet in sheets {
        if sheet.rows.len() > MAX_ROWS || sheet.rows.iter().any(|r| r.len() > MAX_COLS) {
            return Err(Error(
                "trop de lignes ou de colonnes pour un classeur Excel".into(),
            ));
        }
        let ws = wb.add_worksheet();
        let name = sheet_name(&sheet.name, &used);
        ws.set_name(&name).map_err(err)?;
        used.push(name.to_lowercase());
        for (r, row) in sheet.rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                let (r, c) = (r as u32, c as u16);
                match v {
                    Cell::Empty => {}
                    Cell::Text(s) => {
                        // Limite d'Excel : 32 767 caractères par cellule.
                        let s: String = s.chars().take(32_767).collect();
                        ws.write_string(r, c, s).map_err(err)?;
                    }
                    Cell::Number(f) => {
                        ws.write_number(r, c, *f).map_err(err)?;
                    }
                    Cell::Bool(b) => {
                        ws.write_boolean(r, c, *b).map_err(err)?;
                    }
                    Cell::Date(d) => {
                        let f = if d.fract() == 0.0 { &date } else { &datetime };
                        ws.write_number_with_format(r, c, *d, f).map_err(err)?;
                    }
                }
            }
        }
    }
    wb.save_to_buffer().map_err(err)
}

/// Nom de feuille valide pour Excel (31 caractères, sans `[]:*?/\`), unique.
fn sheet_name(name: &str, used: &[String]) -> String {
    let clean: String = name
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
        .collect();
    let clean = clean.trim_matches('\'').trim();
    let base: String = if clean.is_empty() {
        "Feuille".into()
    } else {
        clean.chars().take(31).collect()
    };
    let mut n = 1;
    let mut out = base.clone();
    while used.contains(&out.to_lowercase()) {
        n += 1;
        let tail = format!(" ({n})");
        out = base
            .chars()
            .take(31 - tail.chars().count())
            .collect::<String>()
            + &tail;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_excel() {
        assert_eq!(excel_date(45943.5), "2025-10-13 12:00:00");
        assert_eq!(excel_date(1.0), "1900-01-01");
        assert_eq!(excel_date(61.0), "1900-03-01");
        assert_eq!(excel_date(44197.0), "2021-01-01");
    }

    #[test]
    fn csv_analyse() {
        let rows = parse_csv("a;\"b;c\"\r\n\"dit \"\"oui\"\"\";2\n", ';');
        assert_eq!(rows, vec![vec!["a", "b;c"], vec!["dit \"oui\"", "2"]]);
        assert_eq!(guess_sep("a;b;c\n1;2;3"), ';');
        assert_eq!(guess_sep("a,b\n1,2"), ',');
        assert_eq!(parse_number("3,5", ';'), Some(3.5));
        assert_eq!(parse_number("007", ','), None);
        assert_eq!(parse_number("-12", ','), Some(-12.0));
        assert_eq!(parse_number("1.2.3", ','), None);
    }

    #[test]
    fn noms_de_feuille() {
        assert_eq!(sheet_name("a/b", &[]), "ab");
        assert_eq!(sheet_name("A", &["a".into()]), "A (2)");
        assert_eq!(sheet_name(&"x".repeat(40), &[]).chars().count(), 31);
    }
}
