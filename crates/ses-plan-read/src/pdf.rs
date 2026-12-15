//! What a PDF page draws: stroked and filled paths with their layer and
//! line weight, and the text, all in page points (1/72 in, y up). Layers
//! are the PDF's optional content groups, which CAD exports name after the
//! drawing's layers (A-WALL, A-DOOR, A-FLOR-STAR).

use std::collections::BTreeMap;

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::Serialize;

/// One path as drawn: its pieces (subpaths) as polylines. Curves are kept
/// as their end points only; walls are drawn with straight lines.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stroke {
    pub layer: String,
    /// Line weight, pt.
    pub width: f64,
    pub pieces: Vec<Vec<[f64; 2]>>,
    pub filled: bool,
    pub stroked: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Text {
    pub layer: String,
    pub at: [f64; 2],
    /// Height, pt.
    pub size: f64,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Sheet {
    pub page: u32,
    pub width: f64,
    pub height: f64,
    pub strokes: Vec<Stroke>,
    pub texts: Vec<Text>,
    /// Pictures drawn on the page (a scanned sheet is one picture).
    pub images: Vec<PlacedImage>,
    /// Notes a reviewer typed onto the PDF (free-text and callout
    /// annotations), not part of the drawing.
    pub markups: Vec<Markup>,
    /// Every curve drawn (a Bezier piece), pt: a door's swing is a quarter
    /// circle, which a plan of windows never has.
    pub arcs: Vec<Curve>,
}

/// One Bezier piece as drawn: its ends and control points, pt.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Curve {
    pub layer: String,
    pub a: [f64; 2],
    pub c1: [f64; 2],
    pub c2: [f64; 2],
    pub b: [f64; 2],
}

/// A typed note on the PDF: its text, the middle of its box, and where its
/// callout arrow points, pt.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Markup {
    pub text: String,
    pub at: [f64; 2],
    pub points_to: Option<[f64; 2]>,
}

/// A picture on the page: where it is and which object holds its pixels.
/// `ctm` maps the picture's unit square (0..1, y up) to page points.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlacedImage {
    pub ctm: [f64; 6],
    pub object: (u32, u16),
    pub width: u32,
    pub height: u32,
}

impl PlacedImage {
    /// Its size on the page, pt.
    pub fn area_pt(&self) -> f64 {
        let m = self.ctm;
        (m[0] * m[3] - m[1] * m[2]).abs()
    }
}

impl Sheet {
    /// Every straight segment on layers matching `pick`.
    pub fn segments<'a>(&'a self, pick: impl Fn(&str) -> bool + 'a) -> impl Iterator<Item = ([f64; 2], [f64; 2], &'a Stroke)> + 'a {
        self.strokes
            .iter()
            .filter(move |s| pick(&s.layer))
            .flat_map(|s| s.pieces.iter().flat_map(move |p| p.windows(2).map(move |w| (w[0], w[1], s))))
    }

    /// The sheet number in the title block ("A-1", "S1.2"): the largest
    /// text shaped like one.
    pub fn number(&self) -> Option<String> {
        let shaped = |t: &str| {
            let t = t.trim();
            let letters = t.chars().take_while(|c| c.is_ascii_uppercase()).count();
            let rest = t[letters..].trim_start_matches(['-', '.']);
            (1..=2).contains(&letters) && !rest.is_empty() && rest.len() <= 5 && rest.chars().all(|c| c.is_ascii_digit() || c == '.') && rest.starts_with(|c: char| c.is_ascii_digit())
        };
        self.texts.iter().filter(|t| shaped(&t.text)).max_by(|a, b| a.size.total_cmp(&b.size)).map(|t| t.text.trim().to_string())
    }

    /// The sheet with each layer split by line weight (`0~0.36pt`). A set
    /// printed through a print driver or flattened has lost its CAD layers,
    /// so every line sits on one layer; the pen weights survive, and an
    /// office draws its walls in their own (usually the heaviest common)
    /// weight, so the walls come apart from dimensions, furniture and
    /// hatching again.
    pub fn split_by_weight(&self) -> Sheet {
        let mut out = self.clone();
        for s in &mut out.strokes {
            s.layer = format!("{}~{:.2}pt", s.layer, s.width);
        }
        out
    }

    /// The line weight a split layer stands for, pt.
    pub fn weight_of(layer: &str) -> Option<f64> {
        layer.rsplit_once('~')?.1.strip_suffix("pt")?.parse().ok()
    }

    pub fn layers(&self) -> Vec<String> {
        let mut l: Vec<String> = self.strokes.iter().map(|s| s.layer.clone()).chain(self.texts.iter().map(|t| t.layer.clone())).collect();
        l.sort();
        l.dedup();
        l
    }
}

pub fn page_count(bytes: &[u8]) -> Result<u32, String> {
    let doc = Document::load_mem(bytes).map_err(|e| format!("Not a PDF we can read: {e}"))?;
    Ok(doc.get_pages().len() as u32)
}

/// Read page `page` (1-based).
pub fn read_page(bytes: &[u8], page: u32) -> Result<Sheet, String> {
    let doc = Document::load_mem(bytes).map_err(|e| format!("Not a PDF we can read: {e}"))?;
    read_doc_page(&doc, page)
}

pub fn read_all(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    let doc = Document::load_mem(bytes).map_err(|e| format!("Not a PDF we can read: {e}"))?;
    let n = doc.get_pages().len() as u32;
    (1..=n).map(|p| read_doc_page(&doc, p)).collect()
}

pub(crate) fn read_doc_page(doc: &Document, page: u32) -> Result<Sheet, String> {
    let pages = doc.get_pages();
    let id = *pages.get(&page).ok_or_else(|| format!("No page {page}."))?;
    let dict = doc.get_dictionary(id).map_err(|e| e.to_string())?;
    let mb = inherited(doc, dict, b"MediaBox").and_then(|o| o.as_array().ok().cloned()).unwrap_or_default();
    let num = |i: usize| mb.get(i).and_then(|o| float(doc, o)).unwrap_or(0.0);
    let mut sheet = Sheet { page, width: num(2) - num(0), height: num(3) - num(1), ..Default::default() };
    let content = page_content(doc, dict);
    let resources = inherited(doc, dict, b"Resources").and_then(|o| deref(doc, o).as_dict().ok().cloned()).unwrap_or_default();
    let mut st = State { ctm: IDENTITY, ..Default::default() };
    run(doc, &content, &resources, &mut st, &mut sheet, 0)?;
    sheet.markups = markups(doc, dict);
    Ok(sheet)
}

/// Free-text and text annotations on a page.
fn markups(doc: &Document, page: &Dictionary) -> Vec<Markup> {
    let Some(annots) = page.get(b"Annots").ok().map(|o| deref(doc, o)).and_then(|o| o.as_array().ok()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for a in annots {
        let Ok(d) = deref(doc, a).as_dict() else { continue };
        let sub = d.get(b"Subtype").ok().and_then(|o| o.as_name().ok()).unwrap_or_default();
        if sub != b"FreeText" && sub != b"Text" {
            continue;
        }
        let Some(text) = d.get(b"Contents").ok().map(|o| deref(doc, o)).and_then(|o| o.as_str().ok()).map(pdf_text) else { continue };
        let text = text.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            continue;
        }
        let nums = |key: &[u8]| -> Vec<f64> { d.get(key).ok().map(|o| deref(doc, o)).and_then(|o| o.as_array().ok()).map(|a| a.iter().filter_map(|o| float(doc, o)).collect()).unwrap_or_default() };
        let r = nums(b"Rect");
        let at = if r.len() == 4 { [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0] } else { [0.0, 0.0] };
        let cl = nums(b"CL");
        let points_to = (cl.len() >= 4).then(|| [cl[0], cl[1]]);
        out.push(Markup { text, at, points_to });
    }
    out
}

/// A PDF text string: UTF-16 with a byte-order mark, else PDFDocEncoding
/// (taken as Latin-1).
fn pdf_text(b: &[u8]) -> String {
    if b.starts_with(&[0xFE, 0xFF]) {
        let u: Vec<u16> = b[2..].chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    } else {
        b.iter().map(|&c| c as char).collect()
    }
}

fn inherited<'a>(doc: &'a Document, mut dict: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    for _ in 0..16 {
        if let Ok(o) = dict.get(key) {
            return Some(o);
        }
        let parent = dict.get(b"Parent").ok()?.as_reference().ok()?;
        dict = doc.get_dictionary(parent).ok()?;
    }
    None
}

/// A page's drawing: its content stream, or its streams joined. The
/// streams may be listed in an array the page points to (`/Contents 2 0 R`
/// with `2 0 obj [3 0 R 4 0 R]`, as AutoCAD LT writes them), which
/// `lopdf`'s own page reader takes for an empty page.
fn page_content(doc: &Document, page: &Dictionary) -> Vec<u8> {
    let Ok(c) = page.get(b"Contents") else { return Vec::new() };
    let one = |o: &Object| -> Vec<u8> {
        match deref(doc, o) {
            Object::Stream(s) => s.decompressed_content().unwrap_or_else(|_| s.content.clone()),
            _ => Vec::new(),
        }
    };
    match deref(doc, c) {
        Object::Array(parts) => {
            let mut out = Vec::new();
            for part in parts {
                out.extend(one(part));
                // Streams split anywhere between tokens; keep them apart.
                out.push(b'\n');
            }
            out
        }
        _ => one(c),
    }
}

fn deref<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    doc.dereference(o).map(|(_, o)| o).unwrap_or(o)
}

fn float(doc: &Document, o: &Object) -> Option<f64> {
    match deref(doc, o) {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r as f64),
        _ => None,
    }
}

type M = [f64; 6];
const IDENTITY: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `a` then `b` (PDF row-vector convention: p' = p·a·b).
fn mul(a: M, b: M) -> M {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn apply(m: M, x: f64, y: f64) -> [f64; 2] {
    [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]
}

/// How much `m` scales lengths (geometric mean of its axes).
fn scale_of(m: M) -> f64 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}

#[derive(Clone, Default)]
struct Gfx {
    ctm: M,
    width: f64,
}

#[derive(Default)]
struct State {
    ctm: M,
    width: f64,
    stack: Vec<Gfx>,
    layers: Vec<String>,
    path: Vec<Vec<[f64; 2]>>,
    font: Option<Vec<u8>>,
    size: f64,
    tm: M,
    tlm: M,
    leading: f64,
}

impl State {
    fn layer(&self) -> String {
        self.layers.iter().rev().find(|l| !l.is_empty()).cloned().unwrap_or_default()
    }
}

fn run(doc: &Document, content: &[u8], res: &Dictionary, st: &mut State, sheet: &mut Sheet, depth: u32) -> Result<(), String> {
    if depth > 8 {
        return Ok(());
    }
    let ops = Content::decode(content).map_err(|e| format!("Unreadable page content: {e}"))?;
    let props = res.get(b"Properties").ok().and_then(|o| deref(doc, o).as_dict().ok());
    let fonts = res.get(b"Font").ok().and_then(|o| deref(doc, o).as_dict().ok());
    let mut cmaps: BTreeMap<Vec<u8>, Option<ToUnicode>> = BTreeMap::new();
    for op in ops.operations {
        let n = |i: usize| op.operands.get(i).and_then(|o| float(doc, o)).unwrap_or(0.0);
        match op.operator.as_str() {
            "q" => st.stack.push(Gfx { ctm: st.ctm, width: st.width }),
            "Q" => {
                if let Some(g) = st.stack.pop() {
                    st.ctm = g.ctm;
                    st.width = g.width;
                }
            }
            "cm" => st.ctm = mul([n(0), n(1), n(2), n(3), n(4), n(5)], st.ctm),
            "w" => st.width = n(0),
            "BDC" | "BMC" => {
                let name = match (op.operands.first(), op.operands.get(1)) {
                    (Some(Object::Name(tag)), Some(Object::Name(key))) if tag == b"OC" => props
                        .and_then(|p| p.get(key).ok())
                        .and_then(|o| deref(doc, o).as_dict().ok())
                        .and_then(|d| d.get(b"Name").ok())
                        .and_then(|o| deref(doc, o).as_str().ok())
                        .map(|s| String::from_utf8_lossy(s).into_owned())
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                st.layers.push(name);
            }
            "EMC" => {
                st.layers.pop();
            }
            "m" => st.path.push(vec![apply(st.ctm, n(0), n(1))]),
            "l" => {
                let p = apply(st.ctm, n(0), n(1));
                match st.path.last_mut() {
                    Some(sp) => sp.push(p),
                    None => st.path.push(vec![p]),
                }
            }
            "c" | "v" | "y" => {
                let k = op.operands.len();
                let p = apply(st.ctm, n(k.saturating_sub(2)), n(k.saturating_sub(1)));
                let from = st.path.last().and_then(|sp| sp.last().copied());
                if let Some(a) = from {
                    let (c1, c2) = match op.operator.as_str() {
                        "c" => (apply(st.ctm, n(0), n(1)), apply(st.ctm, n(2), n(3))),
                        "v" => (a, apply(st.ctm, n(0), n(1))),
                        _ => (apply(st.ctm, n(0), n(1)), p),
                    };
                    sheet.arcs.push(Curve { layer: st.layer(), a, c1, c2, b: p });
                }
                if let Some(sp) = st.path.last_mut() {
                    sp.push(p);
                }
            }
            "h" => {
                if let Some(sp) = st.path.last_mut()
                    && let Some(first) = sp.first().copied()
                {
                    sp.push(first);
                }
            }
            "re" => {
                let (x, y, w, h) = (n(0), n(1), n(2), n(3));
                st.path.push(vec![apply(st.ctm, x, y), apply(st.ctm, x + w, y), apply(st.ctm, x + w, y + h), apply(st.ctm, x, y + h), apply(st.ctm, x, y)]);
            }
            "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                let o = op.operator.as_str();
                let closes = matches!(o, "s" | "b" | "b*" | "f" | "F" | "f*");
                let mut pieces = std::mem::take(&mut st.path);
                if closes {
                    for sp in &mut pieces {
                        if let (Some(a), Some(b)) = (sp.first().copied(), sp.last().copied())
                            && a != b
                        {
                            sp.push(a);
                        }
                    }
                }
                pieces.retain(|p| p.len() > 1);
                if !pieces.is_empty() {
                    sheet.strokes.push(Stroke {
                        layer: st.layer(),
                        width: st.width * scale_of(st.ctm),
                        pieces,
                        filled: !matches!(o, "S" | "s"),
                        stroked: !matches!(o, "f" | "F" | "f*"),
                    });
                }
            }
            "n" => st.path.clear(),
            "BT" => {
                st.tm = IDENTITY;
                st.tlm = IDENTITY;
            }
            "Tf" => {
                st.font = op.operands.first().and_then(|o| o.as_name().ok()).map(|n| n.to_vec());
                st.size = n(1);
            }
            "TL" => st.leading = n(0),
            "Tm" => {
                st.tm = [n(0), n(1), n(2), n(3), n(4), n(5)];
                st.tlm = st.tm;
            }
            "Td" | "TD" => {
                if op.operator == "TD" {
                    st.leading = -n(1);
                }
                st.tlm = mul([1.0, 0.0, 0.0, 1.0, n(0), n(1)], st.tlm);
                st.tm = st.tlm;
            }
            "T*" => {
                st.tlm = mul([1.0, 0.0, 0.0, 1.0, 0.0, -st.leading], st.tlm);
                st.tm = st.tlm;
            }
            "Tj" | "TJ" | "'" | "\"" => {
                if matches!(op.operator.as_str(), "'" | "\"") {
                    st.tlm = mul([1.0, 0.0, 0.0, 1.0, 0.0, -st.leading], st.tlm);
                    st.tm = st.tlm;
                }
                let mut raw: Vec<u8> = Vec::new();
                for o in &op.operands {
                    match o {
                        Object::String(s, _) => raw.extend_from_slice(s),
                        Object::Array(a) => {
                            for x in a {
                                if let Object::String(s, _) = x {
                                    raw.extend_from_slice(s);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                let font = st.font.clone().unwrap_or_default();
                let fdict = fonts.and_then(|f| f.get(&font).ok()).and_then(|o| deref(doc, o).as_dict().ok());
                let cmap = cmaps.entry(font).or_insert_with(|| fdict.and_then(|d| ToUnicode::of(doc, d)));
                let text = match cmap {
                    Some(c) => c.decode(&raw),
                    None => raw.iter().map(|b| *b as char).collect(),
                };
                let m = mul(st.tm, st.ctm);
                let at = apply(m, 0.0, 0.0);
                let size = st.size * scale_of(m);
                if !text.trim().is_empty() {
                    sheet.texts.push(Text { layer: st.layer(), at, size, text });
                }
            }
            "Do" => {
                let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) else { continue };
                let Some(xo) = res.get(b"XObject").ok().and_then(|o| deref(doc, o).as_dict().ok()).and_then(|x| x.get(name).ok()) else { continue };
                let Ok(stream) = deref(doc, xo).as_stream() else { continue };
                let subtype = stream.dict.get(b"Subtype").ok().and_then(|o| o.as_name().ok());
                if subtype == Some(b"Image") {
                    if let Ok(object) = xo.as_reference() {
                        let int = |k: &[u8]| stream.dict.get(k).ok().and_then(|o| float(doc, o)).unwrap_or(0.0) as u32;
                        sheet.images.push(PlacedImage { ctm: st.ctm, object, width: int(b"Width"), height: int(b"Height") });
                    }
                    continue;
                }
                if subtype != Some(b"Form") {
                    continue;
                }
                let m = stream
                    .dict
                    .get(b"Matrix")
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .map(|a| {
                        let v: Vec<f64> = a.iter().filter_map(|o| float(doc, o)).collect();
                        if v.len() == 6 { [v[0], v[1], v[2], v[3], v[4], v[5]] } else { IDENTITY }
                    })
                    .unwrap_or(IDENTITY);
                let sub_res = stream.dict.get(b"Resources").ok().and_then(|o| deref(doc, o).as_dict().ok()).cloned().unwrap_or_else(|| res.clone());
                let data = stream.decompressed_content().unwrap_or_else(|_| stream.content.clone());
                let saved = st.ctm;
                st.ctm = mul(m, st.ctm);
                run(doc, &data, &sub_res, st, sheet, depth + 1)?;
                st.ctm = saved;
            }
            _ => {}
        }
    }
    Ok(())
}

/// A font's ToUnicode map (bfchar and bfrange entries).
struct ToUnicode {
    bytes: usize,
    map: BTreeMap<u32, String>,
}

impl ToUnicode {
    fn of(doc: &Document, font: &Dictionary) -> Option<Self> {
        let id: ObjectId = font.get(b"ToUnicode").ok()?.as_reference().ok()?;
        let s = doc.get_object(id).ok()?.as_stream().ok()?;
        let data = s.decompressed_content().unwrap_or_else(|_| s.content.clone());
        Some(Self::parse(&String::from_utf8_lossy(&data)))
    }

    fn parse(src: &str) -> Self {
        let hex = |s: &str| u32::from_str_radix(s.trim_matches(|c| c == '<' || c == '>'), 16).ok();
        let uni = |s: &str| {
            let h = s.trim_matches(|c| c == '<' || c == '>');
            let units: Vec<u16> = (0..h.len() / 4).filter_map(|i| u16::from_str_radix(&h[i * 4..i * 4 + 4], 16).ok()).collect();
            String::from_utf16_lossy(&units)
        };
        let mut map = BTreeMap::new();
        let mut bytes = 1;
        let toks: Vec<&str> = src.split(|c: char| c.is_whitespace()).filter(|t| !t.is_empty()).collect();
        let mut i = 0;
        let mut mode = "";
        while i < toks.len() {
            let t = toks[i];
            match t {
                "begincodespacerange" => {
                    if let Some(lo) = toks.get(i + 1) {
                        bytes = (lo.trim_matches(|c| c == '<' || c == '>').len() / 2).max(1);
                    }
                }
                "beginbfchar" | "beginbfrange" => mode = t,
                "endbfchar" | "endbfrange" => mode = "",
                _ if mode == "beginbfchar" && t.starts_with('<') => {
                    if let (Some(k), Some(v)) = (hex(t), toks.get(i + 1)) {
                        map.insert(k, uni(v));
                        i += 1;
                    }
                }
                _ if mode == "beginbfrange" && t.starts_with('<') => {
                    if let (Some(lo), Some(hi), Some(v)) = (hex(t), toks.get(i + 1).and_then(|s| hex(s)), toks.get(i + 2)) {
                        if v.starts_with('<') {
                            let base = uni(v).chars().next().map(|c| c as u32).unwrap_or(0);
                            for (k, code) in (lo..=hi.min(lo + 0xFFFF)).enumerate() {
                                if let Some(c) = char::from_u32(base + k as u32) {
                                    map.insert(code, c.to_string());
                                }
                            }
                            i += 2;
                        } else {
                            // An array of destinations.
                            let mut j = i + 2;
                            let mut code = lo;
                            while j < toks.len() && !toks[j].starts_with(']') {
                                let d = toks[j].trim_start_matches('[').trim_end_matches(']');
                                if d.starts_with('<') {
                                    map.insert(code, uni(d));
                                    code += 1;
                                }
                                if toks[j].ends_with(']') {
                                    break;
                                }
                                j += 1;
                            }
                            i = j;
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        Self { bytes, map }
    }

    fn decode(&self, raw: &[u8]) -> String {
        raw.chunks(self.bytes)
            .map(|c| {
                let code = c.iter().fold(0u32, |a, b| (a << 8) | *b as u32);
                self.map.get(&code).cloned().unwrap_or_else(|| char::from_u32(code).map(String::from).unwrap_or_default())
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_unicode_maps_chars_and_ranges() {
        let c = ToUnicode::parse("1 begincodespacerange <0000> <FFFF> endcodespacerange 2 beginbfchar <0030> <004d> <0003> <0020> endbfchar 1 beginbfrange <0013> <001c> <0030> endbfrange");
        assert_eq!(c.decode(&[0, 0x30, 0, 3, 0, 0x14]), "M 1");
    }

    #[test]
    fn matrices_compose_like_pdf() {
        let m = mul([2.0, 0.0, 0.0, 2.0, 10.0, 0.0], [1.0, 0.0, 0.0, 1.0, 0.0, 5.0]);
        assert_eq!(apply(m, 1.0, 1.0), [12.0, 7.0]);
    }
}
