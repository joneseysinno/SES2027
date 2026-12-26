//! A sheet cut into tiles, for a screen that zooms over it (ADR 0195).
//!
//! Tiles come from the page as a person sees it: turned as the PDF says,
//! cut to its crop box, counted from the top left corner. The same place is
//! `(x, y)` in points for a mark drawn over the sheet, at every level.
//!
//! Reading a dense CAD page costs about the same for one tile as for many,
//! so tiles are drawn a block at a time.

use hayro::hayro_interpret::{InterpreterSettings, TransformExt};
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};

/// A tile is this many pixels on a side.
pub const TILE: u32 = 512;
/// A block is this many tiles on a side.
pub const BLOCK: u32 = 4;
/// Zoom levels, each twice as fine as the one before.
pub const LEVELS: u32 = 5;
/// Dots per inch of paper at level 0.
const BASE_DPI: f64 = 25.0;

/// Dots per inch of paper at a level: 25, 50, 100, 200, 400.
pub fn dpi(level: u32) -> f64 {
    BASE_DPI * f64::from(1u32 << level.min(LEVELS - 1))
}

/// Width and height of each page in points, as shown.
pub fn page_sizes(bytes: &[u8]) -> Result<Vec<[f64; 2]>, String> {
    let pdf = open(bytes)?;
    Ok(pdf.pages().iter().map(size).collect())
}

/// How many tiles across and down cover a page of this size.
pub fn tiles_across(size: [f64; 2], level: u32) -> [u32; 2] {
    let k = dpi(level) / 72.0;
    size.map(|s| ((s * k / f64::from(TILE)).ceil() as u32).max(1))
}

/// The tiles of one block, each a PNG with its column and row on the sheet.
/// `page` counts from 1; `block` counts blocks from the top left.
pub fn block(bytes: &[u8], page: u32, level: u32, block: [u32; 2]) -> Result<Vec<([u32; 2], Vec<u8>)>, String> {
    let pdf = open(bytes)?;
    let page = (page as usize).checked_sub(1).and_then(|i| pdf.pages().get(i)).ok_or("The PDF has no such page.")?;
    if level >= LEVELS {
        return Err("There is no such zoom level.".into());
    }
    let all = tiles_across(size(page), level);
    let first = [block[0].saturating_mul(BLOCK), block[1].saturating_mul(BLOCK)];
    if first[0] >= all[0] || first[1] >= all[1] {
        return Err("That is off the sheet.".into());
    }
    let count = [(all[0] - first[0]).min(BLOCK), (all[1] - first[1]).min(BLOCK)];
    let drawn = draw(page, dpi(level) / 72.0, first.map(|t| f64::from(t * TILE)), count.map(|t| t * TILE));

    let spots: Vec<[u32; 2]> = (0..count[1]).flat_map(|y| (0..count[0]).map(move |x| [x, y])).collect();
    let each = spots.len().div_ceil(4);
    let drawn = &drawn;
    std::thread::scope(|s| {
        let work: Vec<_> = spots
            .chunks(each)
            .map(|part| s.spawn(move || part.iter().map(|at| Ok(([first[0] + at[0], first[1] + at[1]], png(drawn, *at)?))).collect::<Result<Vec<_>, String>>()))
            .collect();
        let mut out = Vec::with_capacity(spots.len());
        for w in work {
            out.extend(w.join().map_err(|_| "The sheet could not be drawn.".to_string())??);
        }
        Ok(out)
    })
}

/// A page as one small PNG, its longer side `side` pixels.
pub fn small(bytes: &[u8], page: u32, side: u32) -> Result<Vec<u8>, String> {
    let pdf = open(bytes)?;
    let page = (page as usize).checked_sub(1).and_then(|i| pdf.pages().get(i)).ok_or("The PDF has no such page.")?;
    let [w, h] = size(page);
    let k = f64::from(side) / w.max(h).max(1.0);
    let px = [w, h].map(|s| ((s * k).round() as u32).clamp(1, side));
    draw(page, k, [0.0, 0.0], px).into_png().map_err(|e| format!("The page could not be drawn: {e}"))
}

fn open(bytes: &[u8]) -> Result<Pdf, String> {
    Pdf::new(bytes.to_vec()).map_err(|_| "The PDF could not be opened.".to_string())
}

fn size(page: &Page) -> [f64; 2] {
    let (w, h) = page.render_dimensions();
    [f64::from(w), f64::from(h)]
}

fn draw(page: &Page, k: f64, from: [f64; 2], px: [u32; 2]) -> Pixmap {
    let (w, h) = (px[0] as u16, px[1] as u16);
    let at = Affine::translate((-from[0], -from[1])) * Affine::scale(k) * page.initial_transform(true).to_kurbo();
    let mut ctx = RenderContext::new(w, h);
    hayro::render_into(page, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &mut ctx, at);
    ctx.flush();
    let mut out = Pixmap::new(w, h);
    let paper = RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..Default::default() };
    ctx.render_with(&mut out, &mut Resources::default(), paper);
    out
}

/// One tile of a drawn block. Most sheets are black on white, and grey takes
/// a third of the bytes.
fn png(drawn: &Pixmap, at: [u32; 2]) -> Result<Vec<u8>, String> {
    let (side, wide) = (TILE as usize, usize::from(drawn.width()));
    let (x0, y0) = (at[0] as usize * side, at[1] as usize * side);
    let rows = || (y0..y0 + side).flat_map(|y| &drawn.data()[y * wide + x0..y * wide + x0 + side]);
    let grey = rows().all(|p| p.r == p.g && p.g == p.b);
    let (raw, kind): (Vec<u8>, _) = if grey {
        (rows().map(|p| p.r).collect(), ExtendedColorType::L8)
    } else {
        (rows().flat_map(|p| [p.r, p.g, p.b]).collect(), ExtendedColorType::Rgb8)
    };
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Up)
        .write_image(&raw, TILE, TILE, kind)
        .map_err(|e| format!("The sheet could not be drawn: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dark(png: &[u8]) -> usize {
        image::load_from_memory(png).unwrap().to_luma8().pixels().filter(|p| p.0[0] < 160).count()
    }

    #[test]
    fn tiles_cover_the_sheet_once_and_match_the_whole_page() {
        let pdf = crate::sample::cad_plan_pdf();
        let size = page_sizes(&pdf).unwrap()[0];
        let level = 2;
        let all = tiles_across(size, level);
        let mut seen = std::collections::BTreeMap::new();
        for by in 0..all[1].div_ceil(BLOCK) {
            for bx in 0..all[0].div_ceil(BLOCK) {
                for (at, png) in block(&pdf, 1, level, [bx, by]).unwrap() {
                    assert!(seen.insert(at, dark(&png)).is_none(), "tile {at:?} came twice");
                }
            }
        }
        assert_eq!(seen.len() as u32, all[0] * all[1]);
        let whole = crate::picture::page_png(&pdf, 1, [0.0, 0.0, size[0], size[1]], dpi(level)).unwrap();
        let (tiles, whole) = (seen.values().sum::<usize>() as f64, dark(&whole) as f64);
        assert!(whole > 1000.0 && (tiles - whole).abs() < 0.02 * whole, "{tiles} dark in tiles, {whole} on the page");
    }

    #[test]
    fn a_turned_page_is_shown_turned() {
        let mut doc = lopdf::Document::load_mem(&crate::sample::cad_plan_pdf()).unwrap();
        let flat = page_sizes(&crate::sample::cad_plan_pdf()).unwrap()[0];
        let page = *doc.get_pages().values().next().unwrap();
        doc.get_object_mut(page).unwrap().as_dict_mut().unwrap().set("Rotate", 90);
        let mut turned = Vec::new();
        doc.save_to(&mut turned).unwrap();
        assert_eq!(page_sizes(&turned).unwrap()[0], [flat[1], flat[0]]);
        let ink = |pdf: &[u8]| {
            let a = tiles_across(page_sizes(pdf).unwrap()[0], 0);
            assert!(a[0] <= BLOCK && a[1] <= BLOCK);
            block(pdf, 1, 0, [0, 0]).unwrap().iter().map(|(_, p)| dark(p)).sum::<usize>() as f64
        };
        let (a, b) = (ink(&crate::sample::cad_plan_pdf()), ink(&turned));
        assert!(a > 50.0 && (a - b).abs() < 0.1 * a, "{a} dark before, {b} after turning");
    }

    #[test]
    fn what_is_not_there_is_refused() {
        let pdf = crate::sample::cad_plan_pdf();
        assert!(block(&pdf, 0, 0, [0, 0]).is_err());
        assert!(block(&pdf, 99, 0, [0, 0]).is_err());
        assert!(block(&pdf, 1, LEVELS, [0, 0]).is_err());
        assert!(block(&pdf, 1, 0, [u32::MAX, 0]).is_err());
        assert!(page_sizes(b"not a pdf").is_err());
    }
}
