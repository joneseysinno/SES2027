//! The original sheet as a picture, to lay behind what was read from it
//! (ADR 0172): a person sees a misread mark by eye.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{RasterizerSettings, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings};

/// The longest side drawn, pixels.
const MOST: f64 = 6000.0;

/// Part of a page as a PNG. `page` counts from 1; `part` is left, bottom,
/// right, top in points from the page's bottom left corner; `dpi` is of the
/// paper.
pub fn page_png(bytes: &[u8], page: u32, part: [f64; 4], dpi: f64) -> Result<Vec<u8>, String> {
    let pdf = Pdf::new(bytes.to_vec()).map_err(|_| "The PDF could not be drawn.".to_string())?;
    let page = (page as usize).checked_sub(1).and_then(|i| pdf.pages().get(i)).ok_or("The set has no such page.")?;
    let (w, h) = (part[2] - part[0], part[3] - part[1]);
    if !(w > 1.0 && h > 1.0) {
        return Err("There is nothing of the sheet to draw.".into());
    }
    let k = (dpi / 72.0).min(MOST / w.max(h));
    // The page as the reader takes it: its own axes, y up, turned over once.
    let at = Affine::new([k, 0.0, 0.0, -k, -part[0] * k, part[3] * k]);
    let (pw, ph) = ((w * k).round().max(1.0) as u16, (h * k).round().max(1.0) as u16);
    let mut ctx = hayro::vello_cpu::RenderContext::new(pw, ph);
    hayro::render_into(page, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &mut ctx, at);
    ctx.flush();
    let mut out = hayro::vello_cpu::Pixmap::new(pw, ph);
    let paper = RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..Default::default() };
    ctx.render_with(&mut out, &mut Resources::default(), paper);
    out.into_png().map_err(|e| format!("The sheet could not be drawn: {e}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_part_of_a_page_is_drawn_where_it_was_asked() {
        let pdf = crate::sample::cad_plan_pdf();
        let v = &crate::read_takeoff(&pdf).unwrap()[0];
        // The box of the plan: its outside walls are its edges.
        let k = v.ft_per_pt;
        let part = [v.at_pt[0], v.at_pt[1], v.at_pt[0] + v.size[0] / k, v.at_pt[1] + v.size[1] / k];
        let png = super::page_png(&pdf, v.page, part, 144.0).unwrap();
        let im = image::load_from_memory(&png).unwrap().to_luma8();
        let (w, h) = im.dimensions();
        assert!((f64::from(w) / f64::from(h) - v.size[0] / v.size[1]).abs() < 0.02);
        let dark = |xs: std::ops::Range<u32>, ys: std::ops::Range<u32>| xs.flat_map(|x| ys.clone().map(move |y| (x, y))).filter(|(x, y)| im.get_pixel(*x, *y).0[0] < 160).count();
        assert!(dark(0..4, 0..h) as f64 > 0.5 * f64::from(h), "the west wall is the left edge");
        assert!(dark(0..w, h - 4..h) as f64 > 0.5 * f64::from(w), "the south wall is the bottom edge");
        assert!(super::page_png(&pdf, 99, part, 72.0).is_err());
    }
}
