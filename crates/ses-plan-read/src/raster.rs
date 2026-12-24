//! Scanned sheets: a page that is one picture (a scan, a photo, a print to
//! PDF of a raster) is turned back into lines, and the lines into a
//! [`Sheet`] the plan reader already understands (ADR 0051).
//!
//! The steps are the ones a person does with a printed set and a scale:
//!
//! 1. **Pixels.** The page's largest picture is decoded (JPEG, Flate or
//!    LZW, CCITT fax G3/G4). JBIG2 and JPEG 2000 are refused with a note.
//! 2. **Ink.** A threshold between paper and ink (Otsu's: the split that
//!    best separates the two humps of the histogram).
//! 3. **Square it up.** A scan is rarely square to the glass. The angle
//!    that makes the ink pile up into the sharpest rows and columns is the
//!    skew; the ink is turned back by it.
//! 4. **Lines.** Plans are mostly drawn square, so lines are found as runs
//!    of ink along rows and columns. Runs on neighbouring rows that start
//!    and end together are one line; how many rows it covers is its weight.
//!    A thick band (a solid-filled wall) gives its two faces.
//! 5. **Kinds of line.** A long solid line may be a wall face (layer
//!    [`SOLID`]). A row of short dashes with even gaps is a hidden line: a
//!    footing under a slab, a beam, a joist (layer [`DASHED`]). Short
//!    marks (text, ticks, hatching) are kept for the picture only (layer
//!    [`MARK`]).
//!
//! Nothing here knows a wall from a dimension line; the plan reader and the
//! takeoff decide that, and every guess goes to a person to confirm.
//!
//! A text layer from the scanner's OCR, when the PDF has one, is kept, so
//! titles and scales are read the same way as on a CAD export.

use lopdf::{Document, Object};

use crate::pdf::{PlacedImage, Sheet, Stroke, read_doc_page};

/// Layer of long solid lines (wall faces, outlines, dimension lines).
pub const SOLID: &str = "SCAN-SOLID";
/// Layer of dashed lines (footings, beams, hidden lines).
pub const DASHED: &str = "SCAN-DASHED";
/// Layer of short marks: text, ticks, hatching. Shown, never read.
pub const MARK: &str = "SCAN-MARK";
/// Layer of the box a person drew round the building on a picture (ADR
/// 0178). A page with one says where its plan is even when no wall is read.
pub const FRAME: &str = "SCAN-FRAME";

/// A page is a scan when a picture covers most of it and it draws few
/// lines of its own.
const SCAN_COVER: f64 = 0.5;
const SCAN_MAX_STROKES: usize = 40;

/// A grey picture, row by row from the top, 0 = black.
#[derive(Debug, Clone, PartialEq)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub px: Vec<u8>,
}

/// What the scan reading found besides the lines.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct ScanInfo {
    /// Pixels per inch of paper, across and down.
    pub dpi: [f64; 2],
    /// The skew that was taken out, degrees (counter-clockwise positive).
    pub skew_deg: f64,
    pub notes: Vec<String>,
    /// A hand drawing, traced when it was handed in ([`crate::photo`]).
    pub sketch: bool,
}

/// Is this page a scan? (Its largest picture covers most of the page and
/// it draws almost nothing else.)
pub fn is_scan(sheet: &Sheet) -> bool {
    let page = (sheet.width * sheet.height).abs().max(1.0);
    let biggest = sheet.images.iter().map(PlacedImage::area_pt).fold(0.0, f64::max);
    biggest / page >= SCAN_COVER && sheet.strokes.len() <= SCAN_MAX_STROKES
}

/// Read page `page` (1-based). A CAD page comes back as it is drawn; a
/// scanned page comes back as the lines found in its picture, with what
/// the scan reading noticed.
pub fn read_page_any(bytes: &[u8], page: u32) -> Result<(Sheet, Option<ScanInfo>), String> {
    let doc = Document::load_mem(bytes).map_err(|e| format!("Not a PDF we can read: {e}"))?;
    read_doc_page_any(&doc, page)
}

/// Every page, as [`read_page_any`].
pub fn read_all_any(bytes: &[u8]) -> Result<Vec<(Sheet, Option<ScanInfo>)>, String> {
    let doc = Document::load_mem(bytes).map_err(|e| format!("Not a PDF we can read: {e}"))?;
    let n = doc.get_pages().len() as u32;
    (1..=n).map(|p| read_doc_page_any(&doc, p)).collect()
}

fn read_doc_page_any(doc: &Document, page: u32) -> Result<(Sheet, Option<ScanInfo>), String> {
    let mut sheet = read_doc_page(doc, page)?;
    // A sketch is traced when it is handed in; its page carries the lines.
    if sheet.strokes.iter().any(|s| s.layer == SOLID) {
        return Ok((sheet, Some(ScanInfo { sketch: true, ..Default::default() })));
    }
    if !is_scan(&sheet) {
        return Ok((sheet, None));
    }
    let img = sheet
        .images
        .iter()
        .max_by(|a, b| a.area_pt().total_cmp(&b.area_pt()))
        .cloned()
        .expect("a scan has a picture");
    let gray = decode(doc, &img)?;
    let (strokes, info) = vectorize(&gray, img.ctm);
    sheet.strokes.extend(strokes);
    Ok((sheet, Some(info)))
}

/// Decode a picture's pixels to grey.
pub fn decode(doc: &Document, img: &PlacedImage) -> Result<Gray, String> {
    let obj = doc.get_object(img.object).map_err(|e| e.to_string())?;
    let stream = obj.as_stream().map_err(|e| e.to_string())?;
    let dict = &stream.dict;
    let filters: Vec<Vec<u8>> = match dict.get(b"Filter").ok().map(|o| doc.dereference(o).map(|(_, o)| o.clone()).unwrap_or(o.clone())) {
        Some(Object::Name(n)) => vec![n],
        Some(Object::Array(a)) => a.iter().filter_map(|o| o.as_name().ok().map(<[u8]>::to_vec)).collect(),
        _ => vec![],
    };
    let int = |k: &[u8]| dict.get(k).ok().and_then(|o| o.as_i64().ok());
    let width = int(b"Width").unwrap_or(0).max(0) as usize;
    let height = int(b"Height").unwrap_or(0).max(0) as usize;
    if width == 0 || height == 0 {
        return Err("The page's picture has no size.".into());
    }
    let mask = dict.get(b"ImageMask").ok().and_then(|o| o.as_bool().ok()).unwrap_or(false);
    let bpc = if mask { 1 } else { int(b"BitsPerComponent").unwrap_or(8) as usize };
    let inverted = dict
        .get(b"Decode")
        .ok()
        .and_then(|o| o.as_array().ok())
        .and_then(|a| a.first().and_then(|o| o.as_i64().ok().or_else(|| o.as_float().ok().map(|f| f as i64))))
        == Some(1);
    let last = filters.last().map(Vec::as_slice);
    let mut gray = match last {
        Some(b"DCTDecode") => {
            let data = if filters.len() > 1 { stream.decompressed_content().unwrap_or_else(|_| stream.content.clone()) } else { stream.content.clone() };
            let im = image::load_from_memory_with_format(&data, image::ImageFormat::Jpeg).map_err(|e| format!("The scan's JPEG could not be read: {e}"))?;
            let l = im.to_luma8();
            Gray { width: l.width() as usize, height: l.height() as usize, px: l.into_raw() }
        }
        Some(b"CCITTFaxDecode") => {
            let parms = dict.get(b"DecodeParms").ok().and_then(|o| match o {
                Object::Array(a) => a.last().and_then(|o| o.as_dict().ok()),
                o => o.as_dict().ok(),
            });
            let k = parms.and_then(|p| p.get(b"K").ok()).and_then(|o| o.as_i64().ok()).unwrap_or(0);
            let cols = parms.and_then(|p| p.get(b"Columns").ok()).and_then(|o| o.as_i64().ok()).unwrap_or(1728) as usize;
            let black1 = parms.and_then(|p| p.get(b"BlackIs1").ok()).and_then(|o| o.as_bool().ok()).unwrap_or(false);
            fax_pixels(&stream.content, k, cols, height, black1)?
        }
        Some(b"JBIG2Decode") => return Err("This scan is stored as JBIG2, which SES cannot read yet. Print it to PDF again as JPEG or fax (CCITT) and try again.".into()),
        Some(b"JPXDecode") => return Err("This scan is stored as JPEG 2000, which SES cannot read yet. Print it to PDF again as JPEG and try again.".into()),
        _ => {
            let data = if filters.is_empty() { stream.content.clone() } else { stream.decompressed_content().map_err(|e| format!("The scan's pixels could not be unpacked: {e}"))? };
            let comps = if mask {
                1
            } else {
                match dict.get(b"ColorSpace").ok().map(|o| doc.dereference(o).map(|(_, o)| o.clone()).unwrap_or(o.clone())) {
                    Some(Object::Name(n)) if n == b"DeviceRGB" => 3,
                    Some(Object::Name(n)) if n == b"DeviceCMYK" => 4,
                    Some(Object::Array(a)) if a.first().and_then(|o| o.as_name().ok()) == Some(b"ICCBased") => {
                        a.get(1).and_then(|o| o.as_reference().ok()).and_then(|r| doc.get_object(r).ok()).and_then(|o| o.as_stream().ok()).and_then(|s| s.dict.get(b"N").ok()).and_then(|o| o.as_i64().ok()).unwrap_or(1) as usize
                    }
                    _ => 1,
                }
            };
            raw_pixels(&data, width, height, bpc, comps)?
        }
    };
    // A mask paints its 1 bits black unless Decode flips it; a fax page is
    // already black on white.
    let flip = if mask { !inverted } else { inverted };
    if flip && last != Some(b"CCITTFaxDecode") {
        for p in &mut gray.px {
            *p = 255 - *p;
        }
    }
    Ok(gray)
}

fn fax_pixels(data: &[u8], k: i64, cols: usize, rows: usize, black1: bool) -> Result<Gray, String> {
    let w = u16::try_from(cols).map_err(|_| "The fax page is too wide.")?;
    let mut px = Vec::with_capacity(cols * rows.max(1));
    let mut line = |t: &[u16]| {
        for c in fax::decoder::pels(t, w) {
            px.push(if c == fax::Color::Black { 0 } else { 255 });
        }
    };
    let ok = if k < 0 {
        fax::decoder::decode_g4(data.iter().copied(), w, u16::try_from(rows).ok(), &mut line)
    } else {
        fax::decoder::decode_g3(data.iter().copied(), &mut line)
    };
    if ok.is_none() && px.is_empty() {
        return Err("The scan's fax pixels could not be read.".into());
    }
    let _ = black1;
    let height = px.len() / cols;
    px.truncate(height * cols);
    Ok(Gray { width: cols, height, px })
}

fn raw_pixels(data: &[u8], w: usize, h: usize, bpc: usize, comps: usize) -> Result<Gray, String> {
    let mut px = vec![255u8; w * h];
    match bpc {
        8 => {
            let need = w * h * comps;
            if data.len() < need {
                return Err("The scan has fewer pixels than its size says.".into());
            }
            for (i, p) in px.iter_mut().enumerate() {
                let s = &data[i * comps..i * comps + comps];
                *p = match comps {
                    3 => ((s[0] as u32 * 299 + s[1] as u32 * 587 + s[2] as u32 * 114) / 1000) as u8,
                    4 => 255u8.saturating_sub(((s[0] as u32 + s[1] as u32 + s[2] as u32) / 3 + s[3] as u32).min(255) as u8),
                    _ => s[0],
                };
            }
        }
        1 if comps == 1 => {
            let stride = w.div_ceil(8);
            if data.len() < stride * h {
                return Err("The scan has fewer pixels than its size says.".into());
            }
            for y in 0..h {
                for x in 0..w {
                    let bit = data[y * stride + x / 8] >> (7 - (x % 8)) & 1;
                    px[y * w + x] = if bit == 1 { 255 } else { 0 };
                }
            }
        }
        _ => return Err(format!("Scans with {bpc} bits per colour are not read yet.")),
    }
    Ok(Gray { width: w, height: h, px })
}

/// The grey level between paper and ink (Otsu).
pub fn threshold(g: &Gray) -> u8 {
    let mut hist = [0u64; 256];
    for p in &g.px {
        hist[*p as usize] += 1;
    }
    let total: u64 = hist.iter().sum();
    let sum: f64 = hist.iter().enumerate().map(|(i, c)| i as f64 * *c as f64).sum();
    let (mut wb, mut sb, mut best, mut at) = (0f64, 0f64, 0f64, 128u8);
    for (t, c) in hist.iter().enumerate() {
        wb += *c as f64;
        if wb == 0.0 {
            continue;
        }
        let wf = total as f64 - wb;
        if wf == 0.0 {
            break;
        }
        sb += t as f64 * *c as f64;
        let (mb, mf) = (sb / wb, (sum - sb) / wf);
        let between = wb * wf * (mb - mf) * (mb - mf);
        if between > best {
            best = between;
            at = t as u8;
        }
    }
    at
}

/// Ink as a bitmap (true = ink).
#[derive(Debug, Clone)]
pub struct Ink {
    pub w: usize,
    pub h: usize,
    pub on: Vec<bool>,
}

impl Ink {
    pub fn from_gray(g: &Gray) -> Ink {
        let t = threshold(g);
        Ink { w: g.width, h: g.height, on: g.px.iter().map(|p| *p <= t).collect() }
    }

    fn at(&self, x: usize, y: usize) -> bool {
        self.on[y * self.w + x]
    }

    /// The skew, degrees: the turn that makes ink rows and columns sharpest.
    pub fn skew(&self) -> f64 {
        let mut pts: Vec<(f32, f32)> = Vec::new();
        let count = self.on.iter().filter(|b| **b).count().max(1);
        let step = (count / 250_000).max(1);
        let mut k = 0usize;
        for y in 0..self.h {
            for x in 0..self.w {
                if self.at(x, y) {
                    if k % step == 0 {
                        pts.push((x as f32, y as f32));
                    }
                    k += 1;
                }
            }
        }
        if pts.len() < 100 {
            return 0.0;
        }
        let score = |deg: f64| -> f64 {
            let (s, c) = (deg.to_radians().sin() as f32, deg.to_radians().cos() as f32);
            let n = self.w + self.h + 2;
            let mut rows = vec![0u32; 2 * n];
            let mut cols = vec![0u32; 2 * n];
            for (x, y) in &pts {
                let r = -x * s + y * c + n as f32;
                let q = x * c + y * s + n as f32;
                if r >= 0.0 && (r as usize) < rows.len() {
                    rows[r as usize] += 1;
                }
                if q >= 0.0 && (q as usize) < cols.len() {
                    cols[q as usize] += 1;
                }
            }
            rows.iter().chain(cols.iter()).map(|v| (*v as f64) * (*v as f64)).sum()
        };
        let mut best = (0.0, score(0.0));
        let mut deg = -3.0;
        while deg <= 3.0 + 1e-9 {
            let v = score(deg);
            if v > best.1 {
                best = (deg, v);
            }
            deg += 0.1;
        }
        let centre = best.0;
        let mut deg = centre - 0.1;
        while deg <= centre + 0.1 + 1e-9 {
            let v = score(deg);
            if v > best.1 {
                best = (deg, v);
            }
            deg += 0.01;
        }
        // The score's angle turns the ink square; the skew is the opposite.
        (best.0 * 100.0).round() / 100.0
    }

    /// The ink turned by `deg` about the picture's centre.
    pub fn turned(&self, deg: f64) -> Ink {
        let (s, c) = (deg.to_radians().sin(), deg.to_radians().cos());
        let (cx, cy) = (self.w as f64 / 2.0, self.h as f64 / 2.0);
        let mut on = vec![false; self.w * self.h];
        for y in 0..self.h {
            let dy = y as f64 + 0.5 - cy;
            for x in 0..self.w {
                let dx = x as f64 + 0.5 - cx;
                // Inverse map: where this output pixel came from.
                let sx = dx * c + dy * s + cx;
                let sy = -dx * s + dy * c + cy;
                if sx >= 0.0 && sy >= 0.0 && (sx as usize) < self.w && (sy as usize) < self.h {
                    on[y * self.w + x] = self.at(sx as usize, sy as usize);
                }
            }
        }
        Ink { w: self.w, h: self.h, on }
    }
}

/// A straight line found in the picture, in pixels: along `s0..s1` at
/// cross position `c` (row for a horizontal line, column for a vertical
/// one), `weight` pixels thick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PxLine {
    pub horizontal: bool,
    pub c: f64,
    pub s0: f64,
    pub s1: f64,
    pub weight: f64,
}

impl PxLine {
    pub fn len(&self) -> f64 {
        self.s1 - self.s0
    }
    pub fn is_empty(&self) -> bool {
        self.len() <= 0.0
    }
}

/// Lines along rows (`horizontal`) or columns, at least `min` pixels long.
pub fn lines(ink: &Ink, horizontal: bool, min: usize) -> Vec<PxLine> {
    let (n_lines, n_along) = if horizontal { (ink.h, ink.w) } else { (ink.w, ink.h) };
    let get = |l: usize, a: usize| if horizontal { ink.at(a, l) } else { ink.at(l, a) };
    // Bars still growing: (first row, last row, start, end of the last run,
    // widest start and end).
    struct Bar {
        r0: usize,
        r1: usize,
        a0: usize,
        a1: usize,
        sum0: usize,
        sum1: usize,
    }
    let mut open: Vec<Bar> = Vec::new();
    let mut done: Vec<Bar> = Vec::new();
    for l in 0..n_lines {
        let mut runs = Vec::new();
        let mut a = 0;
        while a < n_along {
            if get(l, a) {
                let s = a;
                while a < n_along && get(l, a) {
                    a += 1;
                }
                if a - s >= min {
                    runs.push((s, a));
                }
            } else {
                a += 1;
            }
        }
        let mut next: Vec<Bar> = Vec::new();
        let mut used = vec![false; open.len()];
        for (s, e) in runs {
            let tol = 3 + (e - s) / 50;
            let hit = open.iter().enumerate().position(|(i, b)| !used[i] && b.r1 + 1 == l && s.abs_diff(b.a0) <= tol && e.abs_diff(b.a1) <= tol);
            match hit {
                Some(i) => {
                    used[i] = true;
                    let b = &open[i];
                    next.push(Bar { r0: b.r0, r1: l, a0: s, a1: e, sum0: b.sum0 + s, sum1: b.sum1 + e });
                }
                None => next.push(Bar { r0: l, r1: l, a0: s, a1: e, sum0: s, sum1: e }),
            }
        }
        for (i, b) in open.into_iter().enumerate() {
            if !used[i] {
                done.push(b);
            }
        }
        open = next;
    }
    done.extend(open);
    let mut out: Vec<PxLine> = done
        .into_iter()
        .map(|b| {
            let rows = (b.r1 - b.r0 + 1) as f64;
            PxLine { horizontal, c: (b.r0 + b.r1) as f64 / 2.0 + 0.5, s0: b.sum0 as f64 / rows, s1: b.sum1 as f64 / rows, weight: rows }
        })
        .collect();
    out.sort_by(|a, b| a.c.total_cmp(&b.c).then(a.s0.total_cmp(&b.s0)));
    out
}

/// Join pieces of one line that noise broke apart.
fn mend(mut ls: Vec<PxLine>, gap: f64) -> Vec<PxLine> {
    ls.sort_by(|a, b| (a.c.round()).total_cmp(&b.c.round()).then(a.s0.total_cmp(&b.s0)));
    let mut out: Vec<PxLine> = Vec::new();
    for l in ls {
        if let Some(p) = out.iter_mut().rev().take(40).find(|p| (p.c - l.c).abs() <= 1.5 && (p.weight - l.weight).abs() <= 1.5 && l.s0 - p.s1 <= gap && l.s0 >= p.s0 - 1.0) {
            let (la, pa) = (l.len(), p.len());
            p.c = (p.c * pa + l.c * la) / (pa + la).max(1e-9);
            p.s1 = p.s1.max(l.s1);
            continue;
        }
        out.push(l);
    }
    out
}

/// Rows of short dashes with even gaps become one dashed line. Returns the
/// dashed lines and the pieces that were not dashes.
fn dashes(ls: Vec<PxLine>, dash: (f64, f64), gap: (f64, f64)) -> (Vec<PxLine>, Vec<PxLine>) {
    let mut short: Vec<PxLine> = ls.iter().copied().filter(|l| l.len() >= dash.0 && l.len() <= dash.1).collect();
    let mut rest: Vec<PxLine> = ls.into_iter().filter(|l| !(l.len() >= dash.0 && l.len() <= dash.1)).collect();
    short.sort_by(|a, b| (a.c.round()).total_cmp(&b.c.round()).then(a.s0.total_cmp(&b.s0)));
    let mut used = vec![false; short.len()];
    let mut dashed = Vec::new();
    for i in 0..short.len() {
        if used[i] {
            continue;
        }
        let mut run = vec![i];
        let mut last = i;
        for j in i + 1..short.len() {
            if used[j] || (short[j].c - short[i].c).abs() > 1.5 {
                continue;
            }
            let g = short[j].s0 - short[last].s1;
            if g < gap.0 {
                continue;
            }
            if g > gap.1 {
                break;
            }
            run.push(j);
            last = j;
        }
        if run.len() >= 3 {
            for r in &run {
                used[*r] = true;
            }
            let (a, b) = (short[run[0]], short[*run.last().unwrap()]);
            let w = run.iter().map(|r| short[*r].weight).sum::<f64>() / run.len() as f64;
            dashed.push(PxLine { horizontal: a.horizontal, c: a.c, s0: a.s0, s1: b.s1, weight: w });
        }
    }
    for (i, l) in short.into_iter().enumerate() {
        if !used[i] {
            rest.push(l);
        }
    }
    (dashed, rest)
}

/// Turn a picture into strokes on the page. `ctm` places the picture's
/// unit square on the page (y up).
pub fn vectorize(g: &Gray, ctm: [f64; 6]) -> (Vec<Stroke>, ScanInfo) {
    let mut info = ScanInfo::default();
    // Pixels per inch of paper.
    let pw = (ctm[0] * ctm[0] + ctm[1] * ctm[1]).sqrt() / 72.0;
    let ph = (ctm[2] * ctm[2] + ctm[3] * ctm[3]).sqrt() / 72.0;
    info.dpi = [g.width as f64 / pw.max(1e-9), g.height as f64 / ph.max(1e-9)];
    let dpi = (info.dpi[0] + info.dpi[1]) / 2.0;
    if dpi < 100.0 {
        info.notes.push(format!("The scan is {dpi:.0} dpi; 150 dpi or more reads walls far better."));
    }
    let mut ink = Ink::from_gray(g);
    let skew = ink.skew();
    if skew.abs() >= 0.03 {
        ink = ink.turned(-skew);
        info.notes.push(format!("The scan was turned {skew:.2} degrees; it was squared up before reading."));
    }
    info.skew_deg = skew;
    let inch = dpi;
    let min_run = (0.04 * inch).round().max(3.0) as usize;
    let thin = (0.035 * inch).max(3.0);
    let mut all: Vec<PxLine> = Vec::new();
    for horizontal in [true, false] {
        let raw = lines(&ink, horizontal, min_run);
        let mended = mend(raw, (0.012 * inch).max(2.0));
        let (dashed, rest) = dashes(mended, (0.04 * inch, 0.45 * inch), (0.015 * inch, 0.2 * inch));
        all.extend(dashed.into_iter().map(|mut d| {
            d.weight = -d.weight;
            d
        }));
        all.extend(rest);
    }
    // Pixel (column, row from the top) to page points.
    let to_page = |x: f64, y: f64| {
        let u = x / g.width as f64;
        let v = 1.0 - y / g.height as f64;
        [ctm[0] * u + ctm[2] * v + ctm[4], ctm[1] * u + ctm[3] * v + ctm[5]]
    };
    let seg = |horizontal: bool, c: f64, s0: f64, s1: f64| -> Vec<[f64; 2]> {
        if horizontal { vec![to_page(s0, c), to_page(s1, c)] } else { vec![to_page(c, s0), to_page(c, s1)] }
    };
    let pt_per_px = 72.0 / dpi;
    let solid_min = 0.25 * inch;
    // Borders, the title block's edge and the lines between views run most
    // of the way across the sheet; no plan line does.
    let frame = |l: &PxLine| l.len() > 0.6 * if l.horizontal { g.width as f64 } else { g.height as f64 };
    let mut strokes = Vec::new();
    for l in all {
        if frame(&l) {
            strokes.push(Stroke { layer: MARK.into(), width: l.weight.abs() * pt_per_px, pieces: vec![seg(l.horizontal, l.c, l.s0, l.s1)], filled: false, stroked: true });
            continue;
        }
        let dashed = l.weight < 0.0;
        let weight = l.weight.abs();
        let stroke = |layer: &str, pieces: Vec<Vec<[f64; 2]>>, w: f64| Stroke { layer: layer.into(), width: w * pt_per_px, pieces, filled: false, stroked: true };
        if dashed {
            strokes.push(stroke(DASHED, vec![seg(l.horizontal, l.c, l.s0, l.s1)], weight));
        } else if weight > thin && l.len() >= solid_min {
            // A filled band: its two faces.
            let half = weight / 2.0;
            strokes.push(stroke(SOLID, vec![seg(l.horizontal, l.c - half, l.s0, l.s1)], 1.0));
            strokes.push(stroke(SOLID, vec![seg(l.horizontal, l.c + half, l.s0, l.s1)], 1.0));
        } else if l.len() >= solid_min {
            strokes.push(stroke(SOLID, vec![seg(l.horizontal, l.c, l.s0, l.s1)], weight));
        } else {
            strokes.push(stroke(MARK, vec![seg(l.horizontal, l.c, l.s0, l.s1)], weight));
        }
    }
    (strokes, info)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A white page with black boxes drawn in.
    fn page(w: usize, h: usize, boxes: &[(usize, usize, usize, usize)]) -> Gray {
        let mut px = vec![245u8; w * h];
        for &(x0, y0, x1, y1) in boxes {
            for y in y0..y1 {
                for x in x0..x1 {
                    px[y * w + x] = 10;
                }
            }
        }
        Gray { width: w, height: h, px }
    }

    #[test]
    fn otsu_splits_paper_from_ink() {
        let g = page(50, 50, &[(10, 10, 40, 14)]);
        let t = threshold(&g);
        assert!((10..245).contains(&t), "{t}");
    }

    #[test]
    fn runs_on_neighbouring_rows_are_one_line_with_a_weight() {
        let g = page(400, 200, &[(20, 50, 380, 53), (100, 20, 102, 180)]);
        let ink = Ink::from_gray(&g);
        let h = lines(&ink, true, 10);
        assert_eq!(h.len(), 1, "{h:?}");
        assert_eq!(h[0].weight, 3.0);
        assert!((h[0].s0 - 20.0).abs() < 1.0 && (h[0].s1 - 380.0).abs() < 1.0);
        let v = lines(&ink, false, 10);
        assert_eq!(v.len(), 1, "{v:?}");
        assert!((v[0].c - 101.0).abs() < 0.6);
    }

    #[test]
    fn a_skewed_scan_is_squared_up() {
        // A 1 degree turn of long lines.
        let (w, h) = (800usize, 600usize);
        let mut px = vec![250u8; w * h];
        let t = 1.0f64.to_radians().tan();
        for row in [100.0, 300.0, 500.0] {
            for x in 0..w {
                let y = (row + x as f64 * t) as usize;
                for d in 0..2 {
                    if y + d < h {
                        px[(y + d) * w + x] = 0;
                    }
                }
            }
        }
        let ink = Ink::from_gray(&Gray { width: w, height: h, px });
        let s = ink.skew();
        assert!((s.abs() - 1.0).abs() < 0.06, "{s}");
        let straight = ink.turned(-s);
        let found = lines(&straight, true, 200);
        assert!(found.iter().filter(|l| l.len() > 700.0).count() >= 3, "{found:?}");
    }

    #[test]
    fn dashes_with_even_gaps_are_one_dashed_line() {
        let mut boxes = Vec::new();
        for i in 0..8 {
            boxes.push((20 + i * 30, 40, 40 + i * 30, 42));
        }
        boxes.push((20, 100, 300, 102));
        let ink = Ink::from_gray(&page(400, 200, &boxes));
        let (d, rest) = dashes(lines(&ink, true, 5), (10.0, 30.0), (5.0, 15.0));
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].len() > 200.0);
        assert_eq!(rest.len(), 1);
    }
}
