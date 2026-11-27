//! Reading a spreadsheet into a grid of text, without Dioxus, so it can be
//! tested on its own.
//!
//! Excel (`.xlsx`, `.xlsm`, `.xls`, `.xlsb`) and OpenDocument (`.ods`) files
//! go through `calamine`; `.csv`, `.tsv` and text pasted straight from Excel
//! go through `csv`. Everything comes out as one `Vec<Vec<String>>` per
//! sheet, so the mapping step never cares where the rows came from.

use std::io::Cursor;

use calamine::{Data, Reader, open_workbook_auto_from_rs};
use suite_project::contacts::{ContactField, ContactFields, guess_mapping};

/// One sheet of a workbook, as text.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
}

/// The sheets in a file. Excel and OpenDocument files by their bytes; any
/// other name is read as delimited text.
pub fn read_file(file_name: &str, bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    let lower = file_name.to_ascii_lowercase();
    let text_like = [".csv", ".tsv", ".txt", ".tab"]
        .iter()
        .any(|ext| lower.ends_with(ext));
    if text_like {
        let text = decode_text(bytes);
        return Ok(vec![Sheet {
            name: file_name.to_string(),
            rows: read_delimited(&text),
        }]);
    }
    read_workbook(bytes)
}

fn read_workbook(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    let mut book = open_workbook_auto_from_rs(Cursor::new(bytes.to_vec())).map_err(|_| {
        "That file is not a spreadsheet this app can read. Save it as .xlsx or .csv and try again."
            .to_string()
    })?;
    let mut out = Vec::new();
    for name in book.sheet_names() {
        let range = match book.worksheet_range(&name) {
            Ok(range) => range,
            // A chart sheet or a sheet calamine cannot parse: leave it out.
            Err(_) => continue,
        };
        let rows: Vec<Vec<String>> = range
            .rows()
            .map(|r| r.iter().map(cell_text).collect())
            .collect();
        out.push(Sheet {
            name,
            rows: trim_grid(rows),
        });
    }
    if out.iter().all(|s| s.rows.is_empty()) {
        return Err("The workbook has no rows to import.".into());
    }
    Ok(out)
}

/// A cell as the person sees it: `84314` not `84314.0`, dates as
/// `2026-01-05`, errors (`#VALUE!`) as blank.
pub fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty | Data::Error(_) => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => float_text(*f),
        Data::Bool(b) => if *b { "yes" } else { "no" }.to_string(),
        Data::DateTime(dt) => {
            if dt.is_datetime() {
                excel_date(dt.as_f64())
            } else {
                float_text(dt.as_f64())
            }
        }
        Data::DateTimeIso(s) => s.split('T').next().unwrap_or(s).to_string(),
        Data::DurationIso(s) => s.clone(),
    }
}

fn float_text(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 {
        format!("{}", f as i64)
    } else {
        f.to_string()
    }
}

/// Excel's day number (1900 system) to `YYYY-MM-DD`.
fn excel_date(serial: f64) -> String {
    // Day 0 is 1899-12-30 once Excel's fake 1900-02-29 is accounted for.
    let days = serial.floor() as i64 - 25569; // days since 1970-01-01
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Howard Hinnant's days-to-civil algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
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

/// UTF-8, or Windows-1252 for files Excel saved as "CSV" on Windows.
fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// Rows of delimited text. Tabs win when the first line has one (that is
/// what Excel puts on the clipboard); otherwise commas, or semicolons for
/// European exports.
pub fn read_delimited(text: &str) -> Vec<Vec<String>> {
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let delimiter = if first.contains('\t') {
        b'\t'
    } else if first.matches(';').count() > first.matches(',').count() {
        b';'
    } else {
        b','
    };
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let rows = reader
        .records()
        .filter_map(Result::ok)
        .map(|r| r.iter().map(|c| c.trim().to_string()).collect())
        .collect();
    trim_grid(rows)
}

/// Drop blank rows at the end and blank columns at the right, so a sheet
/// formatted down to row 10,000 does not import 9,600 empty contacts.
fn trim_grid(mut rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    while rows.last().is_some_and(|r| r.iter().all(|c| c.is_empty())) {
        rows.pop();
    }
    let width = rows
        .iter()
        .map(|r| r.iter().rposition(|c| !c.is_empty()).map_or(0, |i| i + 1))
        .max()
        .unwrap_or(0);
    for r in rows.iter_mut() {
        r.resize(width, String::new());
    }
    rows
}

/// The row that holds the column titles: the first of the top ten rows whose
/// cells best match known contact headers, or simply the first row with two
/// or more filled cells.
pub fn header_row(rows: &[Vec<String>]) -> usize {
    let mut best = (0usize, None::<usize>);
    for (i, row) in rows.iter().enumerate().take(10) {
        let mapped = guess_mapping(row)
            .iter()
            .filter(|(_, col)| col.is_some())
            .count();
        if mapped > best.0 {
            best = (mapped, Some(i));
        }
    }
    match best {
        (n, Some(i)) if n >= 2 => i,
        _ => rows
            .iter()
            .position(|r| r.iter().filter(|c| !c.is_empty()).count() >= 2)
            .unwrap_or(0),
    }
}

/// Which column feeds each contact field.
pub type Mapping = Vec<(ContactField, Option<usize>)>;

/// The rows under the header turned into contacts using `mapping`. Rows with
/// nothing in any mapped column are left out; each kept row carries its line
/// number in the sheet (1-based, as Excel shows it).
pub fn rows_to_contacts(
    rows: &[Vec<String>],
    header: usize,
    mapping: &Mapping,
) -> Vec<(usize, ContactFields)> {
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate().skip(header + 1) {
        let mut c = ContactFields::default();
        let mut any = false;
        for (field, col) in mapping {
            let Some(col) = col else { continue };
            let value = row.get(*col).map(String::as_str).unwrap_or("").trim();
            if !value.is_empty() {
                any = true;
                field.set(&mut c, value);
            }
        }
        if any {
            out.push((i + 1, c));
        }
    }
    out
}

/// A few example values from column `col`, for the mapping screen.
pub fn samples(rows: &[Vec<String>], header: usize, col: usize, n: usize) -> Vec<String> {
    rows.iter()
        .skip(header + 1)
        .filter_map(|r| r.get(col))
        .filter(|v| !v.is_empty())
        .take(n)
        .cloned()
        .collect()
}

/// The column titles, with `Column C` for blank ones.
pub fn headers(rows: &[Vec<String>], header: usize) -> Vec<String> {
    let width = rows.first().map_or(0, Vec::len);
    (0..width)
        .map(|i| {
            let title = rows
                .get(header)
                .and_then(|r| r.get(i))
                .map(|s| s.trim())
                .unwrap_or("");
            if title.is_empty() {
                format!("Column {}", column_letter(i))
            } else {
                title.to_string()
            }
        })
        .collect()
}

/// `0` -> `A`, `27` -> `AB`.
pub fn column_letter(mut i: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push((b'A' + (i % 26) as u8) as char);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    s.iter().rev().collect()
}

/// Contacts as CSV with the import's own headers: a template to fill in, or
/// an export of the address book.
pub fn contacts_csv<'a>(contacts: impl IntoIterator<Item = &'a ContactFields>) -> String {
    let mut w = csv::Writer::from_writer(Vec::new());
    let _ = w.write_record(ContactField::ALL.iter().map(|f| f.label()));
    for c in contacts {
        let _ = w.write_record(ContactField::ALL.iter().map(|f| f.get(c)));
    }
    String::from_utf8(w.into_inner().unwrap_or_default()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_pasted_from_excel() {
        let pasted = "Business Name\t Individual contact \tPhone number\r\n\
                      Harris Architecture\tBruce Mackay\t801-377-6303\r\n\
                      \t\t\r\n";
        let rows = read_delimited(pasted);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[1],
            vec!["Harris Architecture", "Bruce Mackay", "801-377-6303"]
        );
    }

    #[test]
    fn reads_quoted_csv() {
        let text = "name,address\n\"Kore Investments\",\"PO Box 711336, SLC\"\n";
        let rows = read_delimited(text);
        assert_eq!(rows[1][1], "PO Box 711336, SLC");
    }

    #[test]
    fn finds_a_header_below_a_title_row() {
        let rows: Vec<Vec<String>> = vec![
            vec!["Customer list 2026".into(), "".into(), "".into()],
            vec!["".into(), "".into(), "".into()],
            vec!["Company".into(), "Email".into(), "City".into()],
            vec!["Acme".into(), "a@acme.test".into(), "Provo".into()],
        ];
        assert_eq!(header_row(&rows), 2);
        let mapping = guess_mapping(&rows[2]);
        let contacts = rows_to_contacts(&rows, 2, &mapping);
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].0, 4);
        assert_eq!(contacts[0].1.name, "Acme");
        assert_eq!(contacts[0].1.city, "Provo");
    }

    #[test]
    fn cells_read_like_excel_shows_them() {
        assert_eq!(cell_text(&Data::Float(84314.0)), "84314");
        assert_eq!(cell_text(&Data::Float(2.5)), "2.5");
        assert_eq!(cell_text(&Data::Int(8013776303)), "8013776303");
        assert_eq!(cell_text(&Data::String("  x ".into())), "x");
        // 46027 is 2026-01-05 in Excel.
        assert_eq!(excel_date(46027.0), "2026-01-05");
    }

    #[test]
    fn column_letters() {
        assert_eq!(column_letter(0), "A");
        assert_eq!(column_letter(25), "Z");
        assert_eq!(column_letter(26), "AA");
        assert_eq!(column_letter(27), "AB");
    }

    #[test]
    fn template_round_trips_through_the_reader() {
        let c = ContactFields {
            name: "Acme, Inc".into(),
            email: "a@acme.test".into(),
            ..Default::default()
        };
        let text = contacts_csv([&c]);
        let rows = read_delimited(&text);
        let header = header_row(&rows);
        let mapping = guess_mapping(&rows[header]);
        let back = rows_to_contacts(&rows, header, &mapping);
        assert_eq!(back[0].1.name, "Acme, Inc");
        assert_eq!(back[0].1.email, "a@acme.test");
    }

    /// The office's real contact list, when it is on this machine.
    #[test]
    fn reads_the_office_contacts_workbook_if_present() {
        let path = std::env::var("SES_CONTACTS_XLSX").unwrap_or_default();
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        let sheets = read_file(&path, &bytes).unwrap();
        let sheet = &sheets[0];
        let header = header_row(&sheet.rows);
        let mapping = guess_mapping(&sheet.rows[header]);
        let contacts = rows_to_contacts(&sheet.rows, header, &mapping);
        eprintln!(
            "office workbook: {} contacts from sheet {}",
            contacts.len(),
            sheet.name
        );
        assert!(contacts.len() > 400, "only {} rows", contacts.len());
    }
}
