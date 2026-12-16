//! SVG to PDF (ADR 0092): krilla draws a `usvg` tree onto a page of the
//! SVG's own size, text kept as selectable text in the system's fonts.

/// One page, the size of `svg` (its width and height in points).
pub fn from_svg(svg: &str) -> Result<Vec<u8>, String> {
    use krilla_svg::{SurfaceExt, SvgSettings};
    let mut opt = usvg::Options::default();
    opt.fontdb_mut().load_system_fonts();
    let tree = usvg::Tree::from_str(svg, &opt)
        .map_err(|e| format!("The sheet's drawing could not be read: {e}"))?;
    let size = tree.size();
    let mut doc = krilla::Document::new();
    let settings = krilla::page::PageSettings::from_wh(size.width(), size.height())
        .ok_or("The sheet has no size")?;
    let mut page = doc.start_page_with(settings);
    let mut surface = page.surface();
    let ksize =
        krilla::geom::Size::from_wh(size.width(), size.height()).ok_or("The sheet has no size")?;
    surface
        .draw_svg(&tree, ksize, SvgSettings::default())
        .ok_or("The sheet could not be drawn")?;
    surface.finish();
    page.finish();
    doc.finish()
        .map_err(|e| format!("The PDF could not be written: {e:?}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_svg_prints_as_a_one_page_pdf() {
        let pdf = super::from_svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"200\" height=\"100\" viewBox=\"0 0 200 100\"><rect x=\"10\" y=\"10\" width=\"50\" height=\"20\"/><text x=\"10\" y=\"60\" font-family=\"Arial, sans-serif\">S1</text></svg>",
        )
        .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let text = String::from_utf8_lossy(&pdf);
        assert_eq!(
            text.matches("/Type /Page\n").count()
                + text.matches("/Type /Page ").count()
                + text.matches("/Type/Page").count()
                >= 1,
            true
        );
    }
}
