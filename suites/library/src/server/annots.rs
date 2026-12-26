//! Marks inside a PDF (ADR 0226): those another program left there, read as
//! SES's own, and SES's written so that other programs can change them.
//!
//! The filed PDF is never changed. What is made here is a copy with a new
//! end: every byte of the original comes first.

mod bind;
mod read;
mod write;

use lopdf::{Dictionary, Document, IncrementalDocument, Object, ObjectId};

pub(super) use bind::{Binder, Cover, Entry};
pub(super) use read::{Found, OnPage, Said, read};
pub(super) use write::{Mark, Note, group};

/// SES's own record of a mark it wrote, so that it can read the mark back
/// with a symbol's values.
const OWN: &str = "SESMark";
/// What SES calls a status that PDFs have no name for.
const OWN_STATUS: &str = "SESStatus";

pub(super) fn open(bytes: &[u8]) -> Result<Document, String> {
    let doc = Document::load_mem(bytes).map_err(|_| "The PDF could not be opened.".to_string())?;
    if doc.is_encrypted() {
        return Err("The PDF is locked, so SES cannot read what is in it.".into());
    }
    Ok(doc)
}

/// The PDF without the annotations SES has read, and with `more` on each
/// page. `only` says which pages lose theirs.
pub(super) fn rewrite(bytes: Vec<u8>, doc: Document, pages: &[OnPage], only: impl Fn(u32) -> bool, more: Vec<(u32, Vec<write::Group>)>) -> Result<Vec<u8>, String> {
    let ids = doc.get_pages();
    let mut kept: Vec<(ObjectId, Vec<Object>, bool)> = Vec::new();
    for p in pages {
        let Some(id) = ids.get(&p.page) else { continue };
        let all = read::list(&doc, *id);
        let drop = only(p.page) && !p.read.is_empty();
        let left = all.into_iter().enumerate().filter(|(i, _)| !drop || !p.read.contains(i)).map(|(_, o)| o).collect();
        kept.push((*id, left, drop));
    }
    let mut out = IncrementalDocument::create_from(bytes, doc);
    let fonts = (!more.is_empty()).then(|| write::fonts(&mut out.new_document));
    for (p, (id, mut annots, drop)) in pages.iter().zip(kept) {
        let new = more.iter().filter(|(n, _)| *n == p.page).flat_map(|(_, g)| g);
        let before = annots.len();
        for group in new {
            annots.extend(write::add(&mut out.new_document, id, group, fonts.unwrap_or((0, 0))));
        }
        if !drop && annots.len() == before {
            continue;
        }
        out.opt_clone_object_to_new_document(id).map_err(|e| e.to_string())?;
        let page = out.new_document.get_object_mut(id).and_then(Object::as_dict_mut).map_err(|e| e.to_string())?;
        page.set("Annots", annots);
    }
    let mut done = Vec::new();
    out.save_to(&mut done).map_err(|e| format!("The PDF could not be written: {e}"))?;
    Ok(done)
}

/// How a page is shown: its crop box and its quarter turns. PDFs count from
/// the bottom left of the paper, SES from the top left of what is shown.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    /// Left, bottom, right, top.
    crop: [f64; 4],
    /// Clockwise: 0, 90, 180 or 270.
    pub(super) turn: i64,
}

impl Frame {
    pub(super) fn of(doc: &Document, page: ObjectId) -> Option<Self> {
        let page = doc.get_dictionary(page).ok()?;
        let of = |key: &[u8]| inherited(doc, page, key);
        let rect = |key: &[u8]| of(key).and_then(|o| corners(&numbers(doc, o)));
        let media = rect(b"MediaBox").unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let c = rect(b"CropBox").unwrap_or(media);
        let crop = [c[0].max(media[0]), c[1].max(media[1]), c[2].min(media[2]), c[3].min(media[3])];
        let turn = of(b"Rotate").and_then(|o| number(doc, o)).unwrap_or(0.0) as i64;
        (crop[2] > crop[0] && crop[3] > crop[1]).then_some(Self { crop, turn: turn.rem_euclid(360) / 90 * 90 })
    }

    pub(super) fn shown(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [l, b, r, t] = self.crop;
        match self.turn {
            90 => [y - b, x - l],
            180 => [r - x, y - b],
            270 => [t - y, r - x],
            _ => [x - l, t - y],
        }
    }

    pub(super) fn on_paper(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [l, b, r, t] = self.crop;
        match self.turn {
            90 => [l + y, b + x],
            180 => [r - x, b + y],
            270 => [r - y, t - x],
            _ => [l + x, t - y],
        }
    }

    /// Width and height as shown.
    pub(super) fn size(&self) -> [f64; 2] {
        let [w, h] = [self.crop[2] - self.crop[0], self.crop[3] - self.crop[1]];
        if self.turn % 180 == 0 { [w, h] } else { [h, w] }
    }
}

fn inherited<'a>(doc: &'a Document, mut dict: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    for _ in 0..16 {
        if let Ok(o) = dict.get(key) {
            return Some(o);
        }
        dict = doc.get_dictionary(dict.get(b"Parent").ok()?.as_reference().ok()?).ok()?;
    }
    None
}

fn seen<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    doc.dereference(o).map_or(o, |(_, o)| o)
}

fn number(doc: &Document, o: &Object) -> Option<f64> {
    match seen(doc, o) {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(f64::from(*r)),
        _ => None,
    }
    .filter(|v| v.is_finite())
}

fn numbers(doc: &Document, o: &Object) -> Vec<f64> {
    seen(doc, o).as_array().map(|a| a.iter().filter_map(|o| number(doc, o)).collect()).unwrap_or_default()
}

/// Left, bottom, right, top, however the PDF gave the two corners.
fn corners(v: &[f64]) -> Option<[f64; 4]> {
    let [a, b, c, d] = v.try_into().ok()?;
    Some([f64::min(a, c), f64::min(b, d), f64::max(a, c), f64::max(b, d)])
}

/// Helvetica's own widths, thousandths of the height, from the space on.
const WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556,
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556,
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

fn width(text: &str, size: f64) -> f64 {
    text.chars().map(|c| f64::from(*WIDTHS.get((c as usize).wrapping_sub(32)).unwrap_or(&556))).sum::<f64>() * size / 1000.0
}

/// The rows words take, as `sheet.js` breaks them: at `wide` points, or at
/// 48 letters when that is zero.
fn rows(text: &str, size: f64, wide: f64) -> Vec<String> {
    let fits = |s: &str| if wide > 0.0 { width(s.trim_end(), size) <= wide } else { s.trim_end().chars().count() <= 48 };
    let mut out = Vec::new();
    for line in text.split('\n') {
        let mut row = String::new();
        for word in line.split_inclusive(' ') {
            if !row.is_empty() && !fits(&format!("{row}{word}")) {
                out.push(std::mem::take(&mut row));
            }
            row.push_str(word);
        }
        out.push(row);
    }
    out.iter().map(|r| r.trim_end().to_string()).collect()
}

/// Height of so many rows.
fn tall(rows: usize, size: f64) -> f64 {
    size * (rows as f64 * 1.25 + 0.15)
}
