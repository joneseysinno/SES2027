//! A picture of a drawing (a phone photo, a PNG, a sketch on paper) made
//! into a one page PDF the scan reader already understands (ADR 0178).
//!
//! 1. **Way up.** The camera's own note of how it was held is applied.
//! 2. **Flat paper.** A sheet photographed at an angle is a four sided shape
//!    on a darker table. Its corners are found and pulled out square.
//! 3. **Even light.** Each spot is judged against the paper round it, so a
//!    shadow over half the sheet does not read as ink.
//! 4. **True size.** A picture has no scale. The reader takes a drawing with
//!    none at 1/4" = 1'-0", so the *page* is made the size at which that is
//!    true: a person types how wide the building is, and the page is resized
//!    until the plan read off it is that wide. A typed depth settles what a
//!    leaning camera leaves unsure.
//!
//! The picture stays as it was taken, squared and evened out, under the
//! finds a person checks. What a person said about it (which floor it is, the
//! box round the building) and a sketch's traced lines ([`crate::sketch`])
//! lie on the page unseen, so the kept page reads the same every time.

use image::{DynamicImage, GrayImage, ImageDecoder, ImageReader};
use lopdf::{Document, Object, Stream, dictionary};

/// The longest side kept, pixels: a D size sheet at about 110 dpi, a tabloid
/// at 235. More only slows the reading.
const LONG_SIDE: u32 = 4000;
/// A picture bigger than this is refused before it is unpacked.
const MAX_PIXELS: u64 = 120_000_000;
/// The page's long side when nothing says how big the building is, in.
const PAGE_IN: f64 = 17.0;
/// A phone's main lens: its focal length over half the picture's diagonal
/// (26 mm on a 36 x 24 frame).
const PHONE_LENS: f64 = 1.2;
/// Page sizes tried (long side, in) when a width was typed.
const TRY_IN: [f64; 5] = [11.0, 17.0, 24.0, 34.0, 48.0];

/// A picture ready for the reader.
#[derive(Debug, Clone, PartialEq)]
pub struct Pictured {
    pub pdf: Vec<u8>,
    /// What was done to it, and what it still needs, in words.
    pub notes: Vec<String>,
}

/// A JPEG or a PNG, by its first bytes.
pub fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF]) || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

/// What a person says about a picture.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct About {
    /// The plan's title ("MAIN FLOOR PLAN").
    pub title: Option<String>,
    /// Drawn by hand: its lines waver. Needs `frame` and a width.
    pub sketch: bool,
    /// Quarter turns clockwise that put it the right way up.
    pub turns: u8,
    /// How far the building runs across the picture and up it, outside to
    /// outside, ft.
    pub size_ft: [Option<f64>; 2],
    /// The box round the building, drawn on the squared picture
    /// ([`squared`]): left, top, right, bottom, 0 to 1. What is outside it
    /// (schedules, the title block, the table) is not read.
    pub frame: Option<[f64; 4]>,
}

/// The picture squared up, its light evened out, as a JPEG: what a person
/// draws the box round the building on. `turns`: quarter turns clockwise.
pub fn squared(bytes: &[u8], turns: u8) -> Result<Vec<u8>, String> {
    let mut g = open(bytes)?;
    if let Some(q) = paper(&g) {
        g = flatten(&g, q);
    }
    jpeg_of(&even(&turned(g, turns)))
}

fn turned(g: GrayImage, turns: u8) -> GrayImage {
    match turns % 4 {
        1 => image::imageops::rotate90(&g),
        2 => image::imageops::rotate180(&g),
        3 => image::imageops::rotate270(&g),
        _ => g,
    }
}

fn jpeg_of(g: &GrayImage) -> Result<Vec<u8>, String> {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(g).map_err(|e| format!("The picture could not be kept: {e}"))?;
    Ok(jpeg)
}

/// Make `bytes` a page. `size_ft`: how far the building runs across the
/// picture and up it, outside to outside.
pub fn picture_pdf(bytes: &[u8], About { title, sketch, turns, size_ft, frame }: About) -> Result<Pictured, String> {
    let mut notes = Vec::new();
    if sketch && (frame.is_none() || size_ft[0].is_none()) {
        return Err("To read a hand drawing, draw the box round the building and type its overall width.".into());
    }
    let mut g = open(bytes)?;
    if let Some(q) = paper(&g) {
        g = flatten(&g, q);
        notes.push("The sheet's four corners were found in the photo and pulled out square.".to_string());
    }
    let mut g = even(&turned(g, turns));
    // The box is the building; a margin round it keeps its outside lines.
    let mut boxed = None;
    if let Some([x0, y0, x1, y1]) = frame {
        let (w, h) = (f64::from(g.width()), f64::from(g.height()));
        let (x0, x1) = (x0.min(x1).clamp(0.0, 1.0) * w, x0.max(x1).clamp(0.0, 1.0) * w);
        let (y0, y1) = (y0.min(y1).clamp(0.0, 1.0) * h, y0.max(y1).clamp(0.0, 1.0) * h);
        if !(x1 - x0 >= 200.0 && y1 - y0 >= 200.0) {
            return Err("The box round the building is too small to read. Take a closer picture, or draw the box again.".into());
        }
        let m = 0.02 * (x1 - x0).max(y1 - y0);
        let (cx, cy) = ((x0 - m).max(0.0) as u32, (y0 - m).max(0.0) as u32);
        g = image::imageops::crop_imm(&g, cx, cy, ((x1 + m).min(w) as u32) - cx, ((y1 + m).min(h) as u32) - cy).to_image();
        boxed = Some([x0 - f64::from(cx), y0 - f64::from(cy), x1 - f64::from(cx), y1 - f64::from(cy)]);
    }
    let jpeg = jpeg_of(&g)?;
    let (w, h) = g.dimensions();
    let make = |long_in: f64, tall: f64| page(&jpeg, [w, h], long_in, tall, title.as_deref(), None);
    let [want, deep] = size_ft.map(|v| v.filter(|v| v.is_finite() && *v > 0.0));
    let Some(want) = want else {
        notes.push("A picture has no scale. Type the building's overall width when you read it, or its sizes are only a guess.".into());
        return Ok(Pictured { pdf: make(PAGE_IN, 1.0), notes });
    };
    if let Some(bad) = [Some(want), deep].into_iter().flatten().find(|v| !(4.0..=1000.0).contains(v)) {
        return Err(format!("A building {bad} ft across is outside what SES reads from a picture (4 to 1000 ft)."));
    }
    // The box says how many pixels the building is, so its size is known.
    if let Some(b) = boxed {
        let (bw, bh) = (b[2] - b[0], b[3] - b[1]);
        let ft_per_px = want / bw;
        let tall = deep.map_or(1.0, |d| d / (bh * ft_per_px));
        if !(0.75..=1.33).contains(&tall) {
            return Err(format!("The box is {:.1} ft deep when it is {want} ft wide, not {}. Check the box and the two sizes.", bh * ft_per_px, deep.unwrap_or_default()));
        }
        notes.push(format!("Sized by the box drawn round the building: {want} ft wide."));
        let mut faces = Vec::new();
        if sketch {
            let t = crate::sketch::trace(&g, [ft_per_px, ft_per_px * tall]);
            notes.push(if t.once { "Read as a hand drawing with each wall drawn as one line; the walls are taken as 2x6.".into() } else { "Read as a hand drawing; its lines were drawn again straight and square.".to_string() });
            faces = t.faces;
        }
        return Ok(Pictured { pdf: page(&jpeg, [w, h], f64::from(w.max(h)) * ft_per_px / 4.0, tall, title.as_deref(), Some((b, &faces))), notes });
    }
    // The wall reader knows how thick walls are and how wide doors are, so
    // the size matters to what it finds: start from several and keep the one
    // that settles on the typed width with the most found.
    let mut best: Option<(usize, f64)> = None;
    for start in TRY_IN {
        let mut long = start;
        for _ in 0..4 {
            let Some((size, found)) = biggest(&make(long, 1.0)) else { break };
            let k = want / size[0];
            if (k - 1.0).abs() < 0.004 {
                if best.is_none_or(|b| found > b.0) {
                    best = Some((found, long));
                }
                break;
            }
            long = (long * k).clamp(2.0, 400.0);
        }
    }
    match best {
        Some((_, long)) => {
            let mut pdf = make(long, 1.0);
            if let (Some(deep), Some((size, _))) = (deep, biggest(&pdf)) {
                let tall = deep / size[1];
                if !(0.75..=1.33).contains(&tall) {
                    return Err(format!("At {want} ft wide this plan reads {:.1} ft deep, not {deep}. Check the two sizes: width runs across the picture.", size[1]));
                }
                pdf = make(long, tall);
                notes.push(format!("Sized so the plan is {want} x {deep} ft, as typed."));
            } else {
                notes.push(format!("Sized so the plan is {want} ft wide, as typed."));
            }
            Ok(Pictured { pdf, notes })
        }
        None => Err("No walls were found in this picture, so it could not be sized. A picture taken square to the sheet, in even light, with the whole plan in it reads best.".into()),
    }
}

/// The size of the biggest plan on the page, ft, and how much was found.
fn biggest(pdf: &[u8]) -> Option<([f64; 2], usize)> {
    let views = crate::read_set(pdf).ok()?.views;
    let v = views.into_iter().max_by(|a, b| (a.size[0] * a.size[1]).total_cmp(&(b.size[0] * b.size[1])))?;
    (v.size[0] > 0.1 && v.size[1] > 0.1).then_some((v.size, v.finds.len()))
}

fn open(bytes: &[u8]) -> Result<GrayImage, String> {
    let bad = |e: image::ImageError| format!("The picture could not be read: {e}");
    let mut dec = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| format!("The picture could not be read: {e}"))?.into_decoder().map_err(bad)?;
    let (w, h) = dec.dimensions();
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(format!("That picture is {w} x {h} pixels, more than SES reads. Save it smaller and try again."));
    }
    if w.min(h) < 300 {
        return Err(format!("That picture is only {w} x {h} pixels. Send the original, not a preview."));
    }
    let turn = dec.orientation().map_err(bad)?;
    let mut im = DynamicImage::from_decoder(dec).map_err(bad)?;
    im.apply_orientation(turn);
    // Clear paper in a PNG is white, not black.
    let mut g = if im.color().has_alpha() {
        let mut rgba = im.to_rgba8();
        for p in rgba.pixels_mut() {
            let a = u32::from(p.0[3]);
            for c in 0..3 {
                p.0[c] = ((u32::from(p.0[c]) * a + 255 * (255 - a)) / 255) as u8;
            }
        }
        DynamicImage::ImageRgba8(rgba).to_luma8()
    } else {
        im.to_luma8()
    };
    let long = g.width().max(g.height());
    if long > LONG_SIDE {
        let k = f64::from(LONG_SIDE) / f64::from(long);
        g = image::imageops::resize(&g, (f64::from(g.width()) * k) as u32, (f64::from(g.height()) * k) as u32, image::imageops::FilterType::Triangle);
    }
    Ok(g)
}

/// The sheet's corners (top left, top right, bottom right, bottom left) when
/// it lies on something darker. `None`: it fills the picture, or its edge
/// cannot be told.
fn paper(g: &GrayImage) -> Option<[[f64; 2]; 4]> {
    // Small enough that ink melts into the paper.
    let k = (f64::from(g.width().max(g.height())) / 200.0).max(1.0);
    let (w, h) = ((f64::from(g.width()) / k) as u32, (f64::from(g.height()) / k) as u32);
    let small = image::imageops::resize(g, w.max(1), h.max(1), image::imageops::FilterType::Triangle);
    let small = image::imageops::blur(&small, 1.0);
    let (w, h) = (small.width() as usize, small.height() as usize);
    let px = small.as_raw();
    let t = crate::raster::threshold(&crate::raster::Gray { width: w, height: h, px: px.clone() });
    let mean = |bright: bool| {
        let v: Vec<f64> = px.iter().filter(|p| (**p > t) == bright).map(|p| f64::from(*p)).collect();
        v.iter().sum::<f64>() / v.len().max(1) as f64
    };
    if mean(true) - mean(false) < 40.0 {
        return None;
    }
    // The biggest bright patch.
    let mut seen = vec![false; w * h];
    let mut patch: Vec<usize> = Vec::new();
    for s in 0..w * h {
        if seen[s] || px[s] <= t {
            continue;
        }
        seen[s] = true;
        let mut got = vec![s];
        let mut i = 0;
        while i < got.len() {
            let (x, y) = (got[i] % w, got[i] / w);
            i += 1;
            let near = [(x > 0).then(|| y * w + x - 1), (x + 1 < w).then(|| y * w + x + 1), (y > 0).then(|| (y - 1) * w + x), (y + 1 < h).then(|| (y + 1) * w + x)];
            for n in near.into_iter().flatten() {
                if !seen[n] && px[n] > t {
                    seen[n] = true;
                    got.push(n);
                }
            }
        }
        if got.len() > patch.len() {
            patch = got;
        }
    }
    let far = |f: &dyn Fn(f64, f64) -> f64| {
        patch.iter().map(|i| [(i % w) as f64, (i / w) as f64]).max_by(|a, b| f(a[0], a[1]).total_cmp(&f(b[0], b[1])))
    };
    let q = [far(&|x, y| -x - y)?, far(&|x, y| x - y)?, far(&|x, y| x + y)?, far(&|x, y| y - x)?];
    let area = (0..4).map(|i| { let (a, b) = (q[i], q[(i + 1) % 4]); a[0] * b[1] - b[0] * a[1] }).sum::<f64>() / 2.0;
    let all = (w * h) as f64;
    // A sheet: most of the picture but not all of it, and its four corners
    // really bound the patch.
    if !(0.25 * all..0.96 * all).contains(&area) || (patch.len() as f64 - area).abs() > 0.12 * area {
        return None;
    }
    let (sx, sy) = (f64::from(g.width()) / w as f64, f64::from(g.height()) / h as f64);
    Some(sharpen(g, q.map(|p| [(p[0] + 0.5) * sx, (p[1] + 0.5) * sy]), 3.0 * k, t))
}

/// Corners found on the small picture, made exact on the full one: along
/// each side, where paper turns to table is looked for square to the side,
/// a line is put through those places, and the sides meet at the corners.
fn sharpen(g: &GrayImage, q: [[f64; 2]; 4], reach: f64, t: u8) -> [[f64; 2]; 4] {
    let mean = |c: [f64; 2], along: [f64; 2]| {
        // A few pixels along the side, so grain does not decide.
        let v: Vec<f64> = (-3..=3)
            .filter_map(|i| {
                let (x, y) = (c[0] + along[0] * f64::from(i), c[1] + along[1] * f64::from(i));
                (x >= 0.0 && y >= 0.0 && x < f64::from(g.width()) && y < f64::from(g.height())).then(|| f64::from(g.get_pixel(x as u32, y as u32).0[0]))
            })
            .collect();
        if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 }
    };
    // Each side as a point on it and the way it runs.
    let sides: Vec<([f64; 2], [f64; 2])> = (0..4)
        .map(|i| {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1.0);
            let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            // The corners go round clockwise with y down: out is to the left.
            let out = [u[1], -u[0]];
            let mut at: Vec<(f64, f64)> = Vec::new();
            for j in 5..=95 {
                let s = len * f64::from(j) / 100.0;
                let c = [a[0] + u[0] * s, a[1] + u[1] * s];
                let m = reach.ceil() as i32;
                // In from the table: the first place as bright as paper.
                let hit = (-m..=m).rev().find(|d| mean([c[0] + out[0] * f64::from(*d), c[1] + out[1] * f64::from(*d)], u) > f64::from(t));
                if let Some(d) = hit.filter(|d| d.abs() < m) {
                    at.push((s, f64::from(d)));
                }
            }
            // The line through most of them: fit, drop the far ones, fit.
            let (mut c0, mut c1) = (0.0, 0.0);
            for keep in [f64::MAX, reach / 2.0, 3.0] {
                let near: Vec<&(f64, f64)> = at.iter().filter(|(s, d)| (d - c0 - c1 * s).abs() <= keep).collect();
                let n = near.len() as f64;
                if n < 10.0 {
                    break;
                }
                let (ms, md) = (near.iter().map(|p| p.0).sum::<f64>() / n, near.iter().map(|p| p.1).sum::<f64>() / n);
                let var = near.iter().map(|p| (p.0 - ms).powi(2)).sum::<f64>();
                c1 = near.iter().map(|p| (p.0 - ms) * (p.1 - md)).sum::<f64>() / var.max(1e-9);
                c0 = md - c1 * ms;
            }
            ([a[0] + out[0] * c0, a[1] + out[1] * c0], [u[0] + out[0] * c1, u[1] + out[1] * c1])
        })
        .collect();
    std::array::from_fn(|i| {
        let ((p, u), (r, v)) = (sides[(i + 3) % 4], sides[i]);
        let den = u[0] * v[1] - u[1] * v[0];
        if den.abs() < 1e-6 {
            return q[i];
        }
        let k = ((r[0] - p[0]) * v[1] - (r[1] - p[1]) * v[0]) / den;
        [p[0] + u[0] * k, p[1] + u[1] * k]
    })
}

/// The turn from a unit square to `q` (a projective map), as `[a..h]`:
/// x = (a u + b v + c) / (g u + h v + 1).
fn square_to(q: [[f64; 2]; 4]) -> [f64; 8] {
    let [p0, p1, p2, p3] = q;
    let d = |i: usize| p0[i] - p1[i] + p2[i] - p3[i];
    let (dx1, dx2, dy1, dy2) = (p1[0] - p2[0], p3[0] - p2[0], p1[1] - p2[1], p3[1] - p2[1]);
    let den = dx1 * dy2 - dx2 * dy1;
    let g = (d(0) * dy2 - dx2 * d(1)) / den;
    let h = (dx1 * d(1) - d(0) * dy1) / den;
    [p1[0] - p0[0] + g * p1[0], p3[0] - p0[0] + h * p3[0], p0[0], p1[1] - p0[1] + g * p1[1], p3[1] - p0[1] + h * p3[1], p0[1], g, h]
}

fn flatten(img: &GrayImage, q: [[f64; 2]; 4]) -> GrayImage {
    let m = square_to(q);
    let len = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let w = len(q[0], q[1]).max(len(q[3], q[2]));
    let h = w / sheet_ratio(ratio(q, [f64::from(img.width()) / 2.0, f64::from(img.height()) / 2.0]));
    let (w, h) = (w.round().max(1.0) as u32, h.round().max(1.0) as u32);
    GrayImage::from_fn(w, h, |x, y| {
        let (u, v) = ((f64::from(x) + 0.5) / f64::from(w), (f64::from(y) + 0.5) / f64::from(h));
        let k = m[6] * u + m[7] * v + 1.0;
        let (sx, sy) = ((m[0] * u + m[1] * v + m[2]) / k - 0.5, (m[3] * u + m[4] * v + m[5]) / k - 0.5);
        let at = |x: f64, y: f64| f64::from(img.get_pixel((x.max(0.0) as u32).min(img.width() - 1), (y.max(0.0) as u32).min(img.height() - 1)).0[0]);
        let (fx, fy) = (sx - sx.floor(), sy - sy.floor());
        let (x0, y0) = (sx.floor(), sy.floor());
        let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1.0, y0) * fx;
        let low = at(x0, y0 + 1.0) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0) * fx;
        image::Luma([(top * (1.0 - fy) + low * fy).round() as u8])
    })
}

/// Width over height of the flat sheet `q` is a photo of. A sheet leaning
/// away looks shorter than it is; the way its sides run together says by how
/// much, once the lens is known. A sheet leaning two ways tells the lens
/// too (square pixels, the lens over the picture's middle); one leaning only
/// away from the camera does not, and a phone's usual lens is taken.
fn ratio(q: [[f64; 2]; 4], mid: [f64; 2]) -> f64 {
    let m = square_to(q.map(|p| [p[0] - mid[0], p[1] - mid[1]]));
    let (h1, h2) = ([m[0], m[3], m[6]], [m[1], m[4], m[7]]);
    let ff = -(h1[0] * h2[0] + h1[1] * h2[1]) / (h1[2] * h2[2]);
    let size = mid[0].hypot(mid[1]);
    let known = ff.is_finite() && h1[2].abs().min(h2[2].abs()) > 0.05 && (0.8 * size..4.0 * size).contains(&ff.max(0.0).sqrt());
    let ff = if known { ff } else { (PHONE_LENS * size).powi(2) };
    let n = |h: [f64; 3]| (h[0] * h[0] / ff + h[1] * h[1] / ff + h[2] * h[2]).sqrt();
    n(h1) / n(h2)
}

/// A drawing sheet is nearly always a standard one: a ratio close to one
/// of theirs is that one.
fn sheet_ratio(r: f64) -> f64 {
    // Letter and D, 24 x 18 and 48 x 36, A sizes, 36 x 24, tabloid and C.
    let standard = [11.0 / 8.5, 4.0 / 3.0, std::f64::consts::SQRT_2, 1.5, 17.0 / 11.0];
    standard.into_iter().flat_map(|s| [s, 1.0 / s]).min_by(|a, b| (a / r - 1.0).abs().total_cmp(&(b / r - 1.0).abs())).filter(|s| (s / r - 1.0).abs() < 0.04).unwrap_or(r)
}

/// Paper made white all over: each spot over the brightness of the paper
/// round it (the bright end of a square big enough to hold some paper).
fn even(g: &GrayImage) -> GrayImage {
    let cell = (g.width().max(g.height()) / 64).max(8);
    let (cw, ch) = (g.width().div_ceil(cell), g.height().div_ceil(cell));
    let mut paper = vec![0f32; (cw * ch) as usize];
    for cy in 0..ch {
        for cx in 0..cw {
            let mut hist = [0u32; 256];
            let mut n = 0;
            for y in (cy * cell..((cy + 1) * cell).min(g.height())).step_by(2) {
                for x in (cx * cell..((cx + 1) * cell).min(g.width())).step_by(2) {
                    hist[g.get_pixel(x, y).0[0] as usize] += 1;
                    n += 1;
                }
            }
            let (mut left, mut v) = (n / 5, 255usize);
            while v > 0 && hist[v] <= left {
                left -= hist[v];
                v -= 1;
            }
            paper[(cy * cw + cx) as usize] = v.max(1) as f32;
        }
    }
    let at = |x: i64, y: i64| paper[(y.clamp(0, i64::from(ch) - 1) * i64::from(cw) + x.clamp(0, i64::from(cw) - 1)) as usize];
    GrayImage::from_fn(g.width(), g.height(), |x, y| {
        let (u, v) = ((x as f32 + 0.5) / cell as f32 - 0.5, (y as f32 + 0.5) / cell as f32 - 0.5);
        let (x0, y0) = (u.floor(), v.floor());
        let (fx, fy) = (u - x0, v - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let p = (at(x0, y0) * (1.0 - fx) + at(x0 + 1, y0) * fx) * (1.0 - fy) + (at(x0, y0 + 1) * (1.0 - fx) + at(x0 + 1, y0 + 1) * fx) * fy;
        image::Luma([(f32::from(g.get_pixel(x, y).0[0]) / p * 245.0).min(255.0) as u8])
    })
}

/// One page holding the picture, its long side `long_in` inches, then
/// stretched up by `tall`. `known`: the box round the building, px, and a
/// sketch's traced lines, ft. They and the title are on the page unseen.
fn page(jpeg: &[u8], [w, h]: [u32; 2], long_in: f64, tall: f64, title: Option<&str>, known: Option<([f64; 4], &[crate::sketch::Line])>) -> Vec<u8> {
    let k = long_in * 72.0 / f64::from(w.max(h));
    let (pw, ph) = (f64::from(w) * k, f64::from(h) * k * tall);
    let mut c = format!("q {pw:.3} 0 0 {ph:.3} 0 0 cm /Im0 Do Q\nq /Unseen gs\n");
    let mut line = |layer: &str, a: [f64; 2], b: [f64; 2]| c.push_str(&format!("/OC /{layer} BDC\n{:.3} {:.3} m {:.3} {:.3} l S\nEMC\n", a[0], ph - a[1], b[0], ph - b[1]));
    if let Some(([x0, y0, x1, y1], faces)) = known {
        line("ocF", [x0 * k, y0 * k * tall], [x1 * k, y1 * k * tall]);
        // 1/4" = 1'-0".
        for l in faces {
            let at = |s: f64| if l.x { [s * 18.0, l.c * 18.0] } else { [l.c * 18.0, s * 18.0] };
            line("ocS", at(l.s[0]), at(l.s[1]));
        }
    }
    c.push_str("Q\n");
    if let Some(t) = title {
        let t: String = t.chars().filter(|c| c.is_ascii_alphanumeric() || " .&-".contains(*c)).collect();
        c.push_str(&format!("BT 3 Tr /F1 18 Tf 1 0 0 1 10 -20 Tm ({t}) Tj 1 0 0 1 10 -40 Tm (SCALE: 1/4\" = 1'-0\") Tj ET\n"));
    }
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let im = doc.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(w), "Height" => i64::from(h), "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8, "Filter" => "DCTDecode" },
        jpeg.to_vec(),
    ));
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let [solid, frame] = [crate::raster::SOLID, crate::raster::FRAME].map(|n| doc.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal(n) }));
    let content = doc.add_object(Stream::new(dictionary! {}, c.into_bytes()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), Object::Real(pw as f32), Object::Real(ph as f32)],
        "Contents" => content,
        "Resources" => dictionary! {
            "XObject" => dictionary! { "Im0" => im },
            "Font" => dictionary! { "F1" => font },
            "ExtGState" => dictionary! { "Unseen" => dictionary! { "CA" => 0, "ca" => 0 } },
            "Properties" => dictionary! { "ocS" => solid, "ocF" => frame },
        },
    });
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).expect("writing to memory");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sample plan, flat, as a grey picture.
    fn flat() -> GrayImage {
        let pdf = crate::sample::scanned_plan_pdf(150.0, 0.0);
        let doc = Document::load_mem(&pdf).unwrap();
        let sheet = crate::pdf::read_doc_page(&doc, 1).unwrap();
        let g = crate::raster::decode(&doc, &sheet.images[0]).unwrap();
        GrayImage::from_raw(g.width as u32, g.height as u32, g.px).unwrap()
    }

    fn png(g: &GrayImage) -> Vec<u8> {
        let mut out = Vec::new();
        g.write_with_encoder(image::codecs::png::PngEncoder::new(&mut out)).unwrap();
        out
    }

    /// The sheet on a dark table, seen by a camera leaning over it, with a
    /// shadow across one side.
    fn photo(sheet: &GrayImage) -> GrayImage {
        let (w, h) = (3000u32, 2250u32);
        let f = 3000.0f64;
        let (sw, sh) = (f64::from(sheet.width()), f64::from(sheet.height()));
        let lean = 22f64.to_radians();
        let far = 1.45 * sw;
        GrayImage::from_fn(w, h, |x, y| {
            // A ray from the camera to the sheet's plane, leaning about x.
            let (dx, dy) = ((f64::from(x) - 1500.0) / f, (f64::from(y) - 1125.0) / f);
            let t = far / (1.0 - dy * lean.tan());
            let (u, v) = (dx * t + sw / 2.0, dy * t / lean.cos() + sh / 2.0);
            let shade = if x > 1700 { 0.55 } else { 0.95 };
            let p = if u >= 0.0 && v >= 0.0 && u < sw && v < sh { f64::from(sheet.get_pixel(u as u32, v as u32).0[0]) } else { 40.0 };
            image::Luma([(p * shade) as u8])
        })
    }

    #[test]
    fn a_pictures_first_bytes_say_so() {
        assert!(is_picture(&png(&GrayImage::new(2, 2))));
        assert!(!is_picture(&crate::sample::cad_plan_pdf()));
    }

    #[test]
    fn a_png_reads_like_the_scan_at_the_width_typed() {
        let scan = crate::read_set(&crate::sample::scanned_plan_pdf(150.0, 0.0)).unwrap().views;
        let wide = scan[0].size[0];
        let p = picture_pdf(&png(&flat()), About { size_ft: [Some(wide), None], frame: None, ..About::default() }).unwrap();
        let v = crate::read_set(&p.pdf).unwrap().views;
        assert!((v[0].size[0] - wide).abs() < 0.01 * wide, "{} {wide}", v[0].size[0]);
        assert!((v[0].size[1] - scan[0].size[1]).abs() < 0.3, "{:?} {:?}", v[0].size, scan[0].size);
        let walls = |v: &crate::ViewTakeoff| v.finds.iter().filter(|f| f.kind == "wall").count();
        assert_eq!(walls(&v[0]), walls(&scan[0]));
    }

    #[test]
    fn a_photo_from_an_angle_in_a_shadow_is_squared_and_evened() {
        let sheet = flat();
        let scan = crate::read_set(&crate::sample::scanned_plan_pdf(150.0, 0.0)).unwrap().views;
        let p = picture_pdf(&png(&photo(&sheet)), About { size_ft: [Some(scan[0].size[0]), None], frame: None, ..About::default() }).unwrap();
        assert!(p.notes[0].contains("corners"), "{:?}", p.notes);
        let v = &crate::read_set(&p.pdf).unwrap().views[0];
        // Depth was foreshortened by the lean; it comes back within 2%.
        assert!((v.size[1] - scan[0].size[1]).abs() < 0.02 * scan[0].size[1], "{:?} {:?}", v.size, scan[0].size);
        let walls = |v: &crate::ViewTakeoff| v.finds.iter().filter(|f| f.kind == "wall").count();
        assert_eq!(walls(v), walls(&scan[0]), "{:?}", v.notes);
        // A typed depth is taken at its word; one that cannot be is refused.
        let p = picture_pdf(&png(&photo(&sheet)), About { size_ft: [Some(scan[0].size[0]), Some(scan[0].size[1])], frame: None, ..About::default() }).unwrap();
        let v = &crate::read_set(&p.pdf).unwrap().views[0];
        assert!((v.size[1] - scan[0].size[1]).abs() < 0.1, "{:?}", v.size);
        assert!(picture_pdf(&png(&sheet), About { size_ft: [Some(20.0), Some(30.0)], frame: None, ..About::default() }).unwrap_err().contains("Check the two sizes"));
    }

    #[test]
    fn a_picture_with_no_width_says_its_size_is_a_guess() {
        let p = picture_pdf(&png(&flat()), About::default()).unwrap();
        assert!(p.notes.iter().any(|n| n.contains("no scale")), "{:?}", p.notes);
        assert!(picture_pdf(&png(&GrayImage::new(50, 50)), About::default()).unwrap_err().contains("original"));
    }

    /// Where the sample sketch's house is on its picture.
    const HOUSE: [f64; 4] = [90.0 / 1380.0, 90.0 / 900.0, 1290.0 / 1380.0, 810.0 / 900.0];

    #[test]
    fn a_hand_drawing_reads_as_square_walls() {
        for once in [true, false] {
            let about = About { title: Some("MAIN FLOOR PLAN".into()), sketch: true, turns: 0, size_ft: [Some(40.0), Some(24.0)], frame: Some(HOUSE) };
            let p = picture_pdf(&crate::sample::sketch_picture(once), about).unwrap();
            assert_eq!(p.notes.iter().any(|n| n.contains("one line")), once, "{:?}", p.notes);
            let views = crate::read_sets(&[("x.jpg.pdf", p.pdf.as_slice())]).unwrap().views;
            assert_eq!(views.len(), 1);
            let v = &views[0];
            assert_eq!(v.title, "MAIN FLOOR PLAN");
            let said: Vec<String> = v.finds.iter().map(|f| format!("{} {} {:?}", f.key, f.kind, f.shape)).collect();
            assert!((v.size[0] - 40.3).abs() < 0.7 && (v.size[1] - 24.3).abs() < 0.7, "{:?} {said:#?}", v.size);
            let walls = v.finds.iter().filter(|f| f.kind == "wall").count();
            assert!((6..=7).contains(&walls), "{walls} {said:#?}");
            // The 3 ft door is a gap in the wall down the middle.
            assert!(v.finds.iter().any(|f| f.kind == "void/opening"), "{said:#?}");
        }
        assert!(picture_pdf(&crate::sample::sketch_picture(true), About { sketch: true, ..About::default() }).unwrap_err().contains("draw the box"));
    }

    #[test]
    fn a_picture_taken_sideways_is_turned_up() {
        let side = image::imageops::rotate270(&image::load_from_memory(&crate::sample::sketch_picture(true)).unwrap().to_luma8());
        let up = image::load_from_memory(&squared(&png(&side), 1).unwrap()).unwrap();
        assert_eq!((up.width(), up.height()), (1380, 900));
        let p = picture_pdf(&png(&side), About { sketch: true, turns: 1, size_ft: [Some(40.0), None], frame: Some(HOUSE), title: None }).unwrap();
        let v = &crate::read_set(&p.pdf).unwrap().views[0];
        assert!(v.size[0] > 39.0 && v.size[1] < 26.0, "{:?}", v.size);
    }

    #[test]
    fn a_picture_with_no_walls_is_still_a_plan_to_draw_over() {
        let blank = GrayImage::from_pixel(1380, 900, image::Luma([240]));
        for sketch in [true, false] {
            let p = picture_pdf(&png(&blank), About { title: Some("UPPER FLOOR PLAN".into()), sketch, turns: 0, size_ft: [Some(40.0), None], frame: Some(HOUSE) }).unwrap();
            let v = &crate::read_set(&p.pdf).unwrap().views[0];
            assert!(v.finds.is_empty() && v.title == "UPPER FLOOR PLAN");
            assert!((v.size[0] - 40.0).abs() < 0.05 && (v.size[1] - 24.0).abs() < 0.05, "{:?}", v.size);
        }
    }
}
