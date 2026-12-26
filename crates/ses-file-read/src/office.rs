//! Words out of Word, PowerPoint and Excel files. The newer kinds are zip
//! files that hold XML.

use std::io::{Cursor, Read};

use calamine::Reader as _;
use quick_xml::events::Event;
use zip::ZipArchive;

/// The most one file in a zip may unfold to, bytes.
const MOST: u64 = 256 << 20;

type Zip<'a> = ZipArchive<Cursor<&'a [u8]>>;

fn open(bytes: &[u8]) -> Result<Zip<'_>, String> {
    ZipArchive::new(Cursor::new(bytes)).map_err(|_| "The file could not be opened.".to_string())
}

fn entry(zip: &mut Zip<'_>, name: &str) -> Result<String, String> {
    let why = |_| format!("The file is damaged: {name} in it could not be read.");
    let file = zip.by_name(name).map_err(|e| why(e.to_string()))?;
    let mut out = Vec::new();
    file.take(MOST).read_to_end(&mut out).map_err(|e| why(e.to_string()))?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// The text of `<w:t>` or `<a:t>`, with paragraphs, rows and tabs apart.
fn text(xml: &str) -> Result<String, String> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let (mut out, mut inside) = (String::new(), false);
    loop {
        match reader.read_event().map_err(|_| "The file is damaged part way.".to_string())? {
            Event::Start(e) if e.local_name().as_ref() == "t" => inside = true,
            Event::End(e) => match e.local_name().as_ref() {
                "t" => inside = false,
                "p" | "tr" => out.push('\n'),
                _ => {}
            },
            Event::Empty(e) if matches!(e.local_name().as_ref(), "tab" | "br" | "cr") => out.push(' '),
            Event::Text(e) if inside => out.push_str(&e),
            // `&amp;` and the like come by themselves.
            Event::GeneralRef(e) if inside => {
                match e.resolve_char_ref() {
                    Ok(Some(c)) => out.push(c),
                    _ => out.push_str(quick_xml::escape::resolve_predefined_entity(&e).unwrap_or(" ")),
                }
            }
            Event::Eof => return Ok(out),
            _ => {}
        }
    }
}

/// A Word file: its text, then headers, footers and notes.
pub(crate) fn document(bytes: &[u8]) -> Result<String, String> {
    let mut zip = open(bytes)?;
    let mut out = text(&entry(&mut zip, "word/document.xml")?)?;
    let mut beside: Vec<String> = zip
        .file_names()
        .flatten()
        .filter(|n| n.ends_with(".xml") && ["word/header", "word/footer", "word/footnotes", "word/endnotes"].iter().any(|p| n.starts_with(p)))
        .map(Into::into)
        .collect();
    beside.sort();
    for name in beside {
        out.push('\n');
        out.push_str(&text(&entry(&mut zip, &name)?)?);
    }
    Ok(out)
}

/// A PowerPoint file, slide by slide.
pub(crate) fn slides(bytes: &[u8], mut slide: impl FnMut(String)) -> Result<(), String> {
    let mut zip = open(bytes)?;
    let number = |name: &str| name.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse::<u32>().ok();
    let mut all: Vec<(u32, String)> = zip.file_names().flatten().filter_map(|n| Some((number(&n)?, n.to_string()))).collect();
    all.sort();
    for (_, name) in all {
        slide(text(&entry(&mut zip, &name)?)?);
    }
    Ok(())
}

/// An Excel file, sheet by sheet, a line for each row.
pub(crate) fn workbook(bytes: &[u8], sheet: impl FnMut(String, String)) -> Result<(), String> {
    fn why(e: impl std::fmt::Display) -> String {
        format!("The workbook could not be read: {e}")
    }
    let from = Cursor::new(bytes);
    if bytes.starts_with(b"PK") {
        cells(calamine::Xlsx::new(from).map_err(why)?, sheet);
    } else {
        cells(calamine::Xls::new(from).map_err(why)?, sheet);
    }
    Ok(())
}

fn cells<'a, R: calamine::Reader<Cursor<&'a [u8]>>>(mut book: R, mut sheet: impl FnMut(String, String)) {
    for name in book.sheet_names() {
        // A sheet that is only a chart has no cells.
        let Ok(cells) = book.worksheet_range(&name) else { continue };
        let mut out = String::new();
        let mut row = 0;
        for (at, _, cell) in cells.used_cells() {
            if !out.is_empty() {
                out.push(if at == row { ' ' } else { '\n' });
            }
            row = at;
            out.push_str(&cell.to_string());
        }
        sheet(name, out);
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;

    use super::*;

    fn zipped(files: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_word_file_keeps_its_words_whole_and_its_lines_apart() {
        let body = r#"<w:document xmlns:w="w"><w:p><w:r><w:t>Hold</w:t></w:r><w:r><w:t>down &amp; strap</w:t></w:r></w:p><w:p><w:r><w:t>A</w:t><w:tab/><w:t>B</w:t></w:r></w:p></w:document>"#;
        let foot = r#"<w:ftr xmlns:w="w"><w:p><w:r><w:t>Sheet notes</w:t></w:r></w:p></w:ftr>"#;
        let file = zipped(&[("word/document.xml", body), ("word/footer1.xml", foot), ("word/styles.xml", "<x><t>no</t></x>")]);
        assert_eq!(document(&file).unwrap(), "Holddown & strap\nA B\n\nSheet notes\n");
    }

    #[test]
    fn slides_come_in_the_order_they_are_numbered() {
        let slide = |t: &str| format!(r#"<p:sld xmlns:a="a"><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:sld>"#);
        let (two, ten) = (slide("two"), slide("ten"));
        let file = zipped(&[("ppt/slides/slide10.xml", &ten), ("ppt/slides/slide2.xml", &two)]);
        let mut all = Vec::new();
        slides(&file, |t| all.push(t.trim().to_string())).unwrap();
        assert_eq!(all, ["two", "ten"]);
    }

    #[test]
    fn a_workbook_is_read_by_sheet_and_row() {
        let file = zipped(&[
            ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#),
            ("_rels/.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
            ("xl/workbook.xml", r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Loads" sheetId="1" r:id="r1"/></sheets></workbook>"#),
            ("xl/_rels/workbook.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#),
            ("xl/worksheets/sheet1.xml", r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Snow</t></is></c><c r="B1"><v>43</v></c></row><row r="3"><c r="A3" t="inlineStr"><is><t>Wind</t></is></c></row></sheetData></worksheet>"#),
        ]);
        let mut all = Vec::new();
        workbook(&file, |name, text| all.push((name, text))).unwrap();
        assert_eq!(all, [("Loads".to_string(), "Snow 43\nWind".to_string())]);
    }
}
