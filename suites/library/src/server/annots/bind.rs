//! A new PDF of pages taken from others, behind a cover sheet that lists
//! them (ADR 0228).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

use super::write::{glyphs, text};
use super::{inherited, rows, seen, width};

const PAPER: [f64; 2] = [612.0, 792.0];
const MARGIN: f64 = 54.0;
const SIZE: f64 = 9.0;
const LINE: f64 = 12.0;

/// A line of the cover's list.
pub(crate) struct Entry {
    pub product: String,
    pub used: String,
    pub source: String,
    /// Which of the bound pages it is on, from 0.
    pub pages: Vec<usize>,
}

pub(crate) struct Cover {
    pub title: String,
    /// Under the title, a line each.
    pub about: Vec<String>,
    pub entries: Vec<Entry>,
}

pub(crate) struct Binder {
    out: Document,
    root: ObjectId,
    pages: Vec<ObjectId>,
    /// Layers of the pages taken, and those of them that are off.
    layers: Vec<Object>,
    off: Vec<Object>,
}

impl Binder {
    pub(crate) fn new() -> Self {
        let mut out = Document::with_version("1.7");
        let root = out.new_object_id();
        Self { out, root, pages: Vec::new(), layers: Vec::new(), off: Vec::new() }
    }

    /// Take pages, counted from 1, and answer where each now is. One the PDF
    /// does not have is an error.
    pub(crate) fn take(&mut self, from: &Document, pages: &[u32]) -> Result<Vec<usize>, String> {
        let ids = from.get_pages();
        let mut copier = Copier { from, to: &mut self.out, done: BTreeMap::new(), next: Vec::new() };
        let mut at = Vec::new();
        for n in pages {
            let id = *ids.get(n).ok_or_else(|| format!("The PDF has no page {n}."))?;
            let page = from.get_dictionary(id).map_err(|e| e.to_string())?;
            let mut new = Dictionary::new();
            for (key, value) in page.iter() {
                // The first three lead to the rest of the document. A link
                // would lead to a page that is not here.
                if !matches!(key.as_slice(), b"Parent" | b"StructParents" | b"B" | b"Annots" | b"AA" | b"Metadata" | b"PieceInfo") {
                    let value = copier.copy(value);
                    new.set(key.clone(), value);
                }
            }
            // What the page has from the ones above it.
            for key in ["Resources", "MediaBox", "CropBox", "Rotate"] {
                if !new.has(key.as_bytes())
                    && let Some(value) = inherited(from, page, key.as_bytes())
                {
                    let value = copier.copy(value);
                    new.set(key, value);
                }
            }
            if let Ok(all) = page.get(b"Annots").map(|a| seen(from, a)).and_then(Object::as_array) {
                let link = |o: &&Object| seen(from, o).as_dict().is_ok_and(|d| d.get(b"Subtype").and_then(Object::as_name).is_ok_and(|s| s == b"Link"));
                let kept: Vec<Object> = all.iter().filter(|o| !link(o)).map(|o| copier.copy(o)).collect();
                new.set("Annots", kept);
            }
            new.set("Parent", self.root);
            at.push(self.pages.len());
            self.pages.push(copier.to.add_object(new));
        }
        copier.finish();
        let done = copier.done;
        self.take_layers(from, &done);
        Ok(at)
    }

    /// A layer that is off in the original stays off.
    fn take_layers(&mut self, from: &Document, done: &BTreeMap<ObjectId, ObjectId>) {
        let Some(all) = from.catalog().ok().and_then(|c| c.get(b"OCProperties").ok()).and_then(|o| seen(from, o).as_dict().ok()) else { return };
        let usual = all.get(b"D").ok().and_then(|d| seen(from, d).as_dict().ok());
        let ids = |d: Option<&Dictionary>, key: &[u8]| -> Vec<ObjectId> {
            let list = d.and_then(|d| d.get(key).ok()).and_then(|o| seen(from, o).as_array().ok());
            list.into_iter().flatten().filter_map(|o| o.as_reference().ok()).collect()
        };
        let (on, off) = (ids(usual, b"ON"), ids(usual, b"OFF"));
        let none = usual.and_then(|d| d.get(b"BaseState").ok()).and_then(|o| o.as_name().ok()).is_some_and(|n| n == b"OFF");
        for layer in ids(Some(all), b"OCGs") {
            if let Some(new) = done.get(&layer) {
                self.layers.push((*new).into());
                if off.contains(&layer) || none && !on.contains(&layer) {
                    self.off.push((*new).into());
                }
            }
        }
    }

    /// The whole PDF, the cover first.
    pub(crate) fn finish(mut self, cover: &Cover) -> Result<Vec<u8>, String> {
        let plain = self.font("Helvetica");
        let bold = self.font("Helvetica-Bold");
        let sheets = lay_out(cover);
        let mut kids: Vec<Object> = Vec::new();
        for sheet in sheets {
            let mut links: Vec<Object> = Vec::new();
            for (rect, page) in sheet.links {
                let Some(to) = self.pages.get(page) else { continue };
                let link = dictionary! {
                    "Type" => "Annot", "Subtype" => "Link", "Border" => vec![0.into(), 0.into(), 0.into()],
                    "Rect" => rect.map(|v| Object::Real(v as f32)).to_vec(),
                    "Dest" => vec![(*to).into(), "Fit".into()]
                };
                links.push(self.out.add_object(link).into());
            }
            let content = self.out.add_object(Stream::new(Dictionary::new(), sheet.content.into_bytes()));
            let page = self.out.add_object(dictionary! {
                "Type" => "Page", "Parent" => self.root, "Contents" => content, "Annots" => links,
                "MediaBox" => vec![0.into(), 0.into(), (PAPER[0] as i64).into(), (PAPER[1] as i64).into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => plain, "F2" => bold } }
            });
            kids.push(page.into());
        }
        kids.extend(self.pages.iter().map(|id| Object::from(*id)));
        let count = kids.len() as i64;
        self.out.objects.insert(self.root, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into());
        let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => self.root };
        if let Some(marks) = self.bookmarks(cover) {
            catalog.set("Outlines", marks);
            catalog.set("PageMode", "UseOutlines");
        }
        if !self.layers.is_empty() {
            let shown = dictionary! { "OFF" => self.off, "Order" => self.layers.clone() };
            catalog.set("OCProperties", dictionary! { "OCGs" => self.layers, "D" => shown });
        }
        let catalog = self.out.add_object(catalog);
        self.out.trailer.set("Root", catalog);
        let info = self.out.add_object(dictionary! { "Title" => text(&cover.title), "Producer" => text("SES2027") });
        self.out.trailer.set("Info", info);
        let mut done = Vec::new();
        self.out.save_to(&mut done).map_err(|e| format!("The PDF could not be written: {e}"))?;
        Ok(done)
    }

    fn font(&mut self, name: &str) -> ObjectId {
        self.out.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => name, "Encoding" => "WinAnsiEncoding" })
    }

    /// One bookmark for each line of the list.
    fn bookmarks(&mut self, cover: &Cover) -> Option<ObjectId> {
        let all: Vec<(&Entry, ObjectId)> = cover.entries.iter().filter_map(|e| Some((e, *self.pages.get(*e.pages.first()?)?))).collect();
        let root = self.out.new_object_id();
        let ids: Vec<ObjectId> = all.iter().map(|_| self.out.new_object_id()).collect();
        let (first, last) = (*ids.first()?, *ids.last()?);
        for (n, (entry, page)) in all.iter().enumerate() {
            let mut mark = dictionary! { "Title" => text(&entry.product), "Parent" => root, "Dest" => vec![(*page).into(), "Fit".into()] };
            if n > 0 {
                mark.set("Prev", ids[n - 1]);
            }
            if let Some(next) = ids.get(n + 1) {
                mark.set("Next", *next);
            }
            self.out.objects.insert(ids[n], mark.into());
        }
        self.out.objects.insert(root, dictionary! { "Type" => "Outlines", "First" => first, "Last" => last, "Count" => ids.len() as i64 }.into());
        Some(root)
    }
}

/// Copies objects with all they lead to, each once. Lists what is left to
/// copy, as a chain in a PDF can be longer than the stack is deep.
struct Copier<'a> {
    from: &'a Document,
    to: &'a mut Document,
    done: BTreeMap<ObjectId, ObjectId>,
    next: Vec<ObjectId>,
}

impl Copier<'_> {
    fn copy(&mut self, o: &Object) -> Object {
        match o {
            Object::Reference(id) => self.new_id(*id).map_or(Object::Null, Object::Reference),
            Object::Array(all) => all.iter().map(|o| self.copy(o)).collect::<Vec<_>>().into(),
            Object::Dictionary(d) => self.dict(d).into(),
            Object::Stream(s) => {
                let mut new = s.clone();
                new.dict = self.dict(&s.dict);
                new.dict.set("Length", s.content.len() as i64);
                new.into()
            }
            other => other.clone(),
        }
    }

    fn dict(&mut self, d: &Dictionary) -> Dictionary {
        let mut new = Dictionary::new();
        for (key, value) in d.iter().filter(|(key, _)| !matches!(key.as_slice(), b"StructParent" | b"StructParents")) {
            let value = self.copy(value);
            new.set(key.clone(), value);
        }
        new
    }

    /// `None` for a page, which would bring its whole document along.
    fn new_id(&mut self, id: ObjectId) -> Option<ObjectId> {
        if let Some(new) = self.done.get(&id) {
            return Some(*new);
        }
        let there = self.from.get_object(id).ok()?;
        let page = there.as_dict().ok().and_then(|d| d.get(b"Type").ok()).and_then(|t| t.as_name().ok()).is_some_and(|t| matches!(t, b"Page" | b"Pages" | b"Catalog"));
        if page {
            return None;
        }
        let new = self.to.new_object_id();
        self.done.insert(id, new);
        self.next.push(id);
        Some(new)
    }

    fn finish(&mut self) {
        while let Some(id) = self.next.pop() {
            let from = self.from;
            if let (Ok(o), Some(new)) = (from.get_object(id), self.done.get(&id).copied()) {
                let copy = self.copy(o);
                self.to.objects.insert(new, copy);
            }
        }
    }
}

#[derive(Default)]
struct Sheet {
    content: String,
    /// Where a page number is, and the bound page it leads to.
    links: Vec<([f64; 4], usize)>,
}

impl Sheet {
    fn say(&mut self, font: &str, size: f64, x: f64, y: f64, words: &str) {
        let _ = writeln!(self.content, "BT /{font} {size} Tf {x:.2} {y:.2} Td <{}> Tj ET", glyphs(words));
    }

    fn rule(&mut self, y: f64, gray: f64) {
        let _ = writeln!(self.content, "{gray} G 0.75 w {MARGIN} {y:.2} m {:.2} {y:.2} l S", PAPER[0] - MARGIN);
    }
}

/// Where each column starts and how wide it is.
const COLUMNS: [(&str, f64, f64); 4] = [("Product", 54.0, 116.0), ("Used in", 178.0, 146.0), ("Source", 332.0, 168.0), ("Page", 508.0, 50.0)];

/// The cover, on as many sheets as the list needs. Its page numbers count
/// these sheets too.
fn lay_out(cover: &Cover) -> Vec<Sheet> {
    let ahead = lay_out_behind(cover, 0).len();
    lay_out_behind(cover, ahead)
}

fn lay_out_behind(cover: &Cover, ahead: usize) -> Vec<Sheet> {
    let wide = PAPER[0] - 2.0 * MARGIN;
    let mut sheet = Sheet::default();
    let mut y = PAPER[1] - MARGIN - 18.0;
    for row in rows(&cover.title, 20.0, wide) {
        sheet.say("F2", 20.0, MARGIN, y, &row);
        y -= 24.0;
    }
    for line in &cover.about {
        for row in rows(line, 11.0, wide) {
            sheet.say("F1", 11.0, MARGIN, y, &row);
            y -= 15.0;
        }
    }
    y -= 14.0;
    let head = |sheet: &mut Sheet, y: &mut f64| {
        for (name, x, _) in COLUMNS {
            sheet.say("F2", SIZE, x, *y, name);
        }
        sheet.rule(*y - 5.0, 0.2);
        *y -= 5.0 + LINE + 2.0;
    };
    head(&mut sheet, &mut y);
    let mut done = Vec::new();
    for entry in &cover.entries {
        let cells = [&entry.product, &entry.used, &entry.source].iter().zip(COLUMNS).map(|(words, (_, _, wide))| fitted(words, wide)).collect::<Vec<_>>();
        let numbers = runs(&entry.pages);
        let tall = cells.iter().map(Vec::len).max().unwrap_or(1).max(numbers.len()).max(1);
        if y - (tall - 1) as f64 * LINE < MARGIN + 16.0 {
            done.push(std::mem::take(&mut sheet));
            y = PAPER[1] - MARGIN - SIZE;
            head(&mut sheet, &mut y);
        }
        for (n, (cell, (_, x, _))) in cells.iter().zip(COLUMNS).enumerate() {
            for (row, words) in cell.iter().enumerate() {
                sheet.say(if n == 0 { "F2" } else { "F1" }, SIZE, x, y - row as f64 * LINE, words);
            }
        }
        for (n, (from, to)) in numbers.into_iter().enumerate() {
            let (x, y) = (COLUMNS[3].1, y - n as f64 * LINE);
            let (first, last) = (ahead + from + 1, ahead + to + 1);
            let words = if first == last { first.to_string() } else { format!("{first}-{last}") };
            sheet.content.push_str("0.1 0.3 0.7 rg\n");
            sheet.say("F1", SIZE, x, y, &words);
            sheet.content.push_str("0 g\n");
            sheet.links.push(([x - 2.0, y - 3.0, x + width(&words, SIZE) + 2.0, y + SIZE], from));
        }
        y -= (tall - 1) as f64 * LINE;
        sheet.rule(y - 5.0, 0.85);
        y -= 5.0 + LINE + 1.0;
    }
    done.push(sheet);
    done
}

/// Pages that follow each other, as first and last.
fn runs(pages: &[usize]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for n in pages {
        match out.last_mut() {
            Some((_, to)) if *to + 1 == *n => *to = *n,
            _ => out.push((*n, *n)),
        }
    }
    out
}

/// Rows that fit a column. A word wider than it is broken.
fn fitted(words: &str, wide: f64) -> Vec<String> {
    let mut out = Vec::new();
    for row in rows(words, SIZE, wide) {
        let mut left = String::new();
        for c in row.chars() {
            left.push(c);
            if width(&left, SIZE) > wide {
                left.pop();
                out.push(std::mem::take(&mut left));
                left.push(c);
            }
        }
        out.push(left);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_list_takes_more_sheets_and_counts_them() {
        let entries = (0..90).map(|n| Entry { product: format!("LUS{n}"), used: "Porch hanger ".repeat(1 + n % 4), source: "C-C-2026".into(), pages: vec![n, n + 1, n + 5] });
        let cover = Cover { title: "Product submittal".into(), about: vec!["25-001".into()], entries: entries.collect() };
        let sheets = lay_out(&cover);
        assert!(sheets.len() > 2);
        assert_eq!(sheets.iter().map(|s| s.links.len()).sum::<usize>(), 180);
        let first = format!("<{}> Tj", glyphs(&format!("{}-{}", sheets.len() + 1, sheets.len() + 2)));
        assert!(sheets[0].content.contains(&first));
        assert!(sheets.iter().flat_map(|s| &s.links).all(|(at, _)| at[1] >= MARGIN - 3.0));
    }

    #[test]
    fn a_word_wider_than_its_column_is_broken() {
        let rows = fitted("CC-VERY-LONG-MODEL-NUMBER-WITHOUT-A-SPACE", 60.0);
        assert!(rows.len() > 1 && rows.iter().all(|r| width(r, SIZE) <= 60.0));
    }
}
