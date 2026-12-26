//! The words on each page of a PDF, to search in. Text nobody sees counts
//! too: a scanned catalog has its words in hidden text behind the picture.

use hayro::hayro_interpret::font::GlyphRun;
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask, TransformExt,
    interpret_page,
};
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::{Affine, BezPath, Point, Rect};

/// The most of one page's words that is kept, bytes.
const MOST: usize = 1 << 20;

/// Read page after page. `page` hears each one's words, in the order the
/// file has them.
pub fn each_page(bytes: &[u8], mut page: impl FnMut(String)) -> Result<(), String> {
    let pdf = Pdf::new(bytes.to_vec()).map_err(|_| "The PDF could not be opened.".to_string())?;
    let cache = InterpreterCache::new();
    for p in pdf.pages().iter() {
        let (w, h) = p.render_dimensions();
        let at = p.initial_transform(true).to_kurbo();
        let mut ctx = Context::new(at, Rect::new(0.0, 0.0, w.into(), h.into()), &cache, p.xref(), InterpreterSettings::default());
        let mut words = Words::default();
        interpret_page(p, &mut ctx, &mut words);
        page(words.out);
    }
    Ok(())
}

/// Takes the letters and lets the drawing go.
#[derive(Default)]
struct Words {
    out: String,
    /// Where the next letter comes if it belongs to the same word.
    next: Option<Point>,
}

impl Words {
    fn letter(&mut self, text: &str, at: Affine, wide: f64) {
        if self.out.len() + text.len() > MOST {
            return;
        }
        let from = at * Point::ZERO;
        // A letter's height on the page, along its own up.
        let em = ((at * Point::new(0.0, 1000.0)) - from).hypot();
        if let Some(next) = self.next {
            let along = (at * Point::new(1.0, 0.0)) - from;
            let long = along.hypot().max(f64::MIN_POSITIVE);
            let off = from - next;
            let gap = (off.x * along.x + off.y * along.y) / long;
            let up = (off.x * along.y - off.y * along.x).abs() / long;
            // Letters come out a little apart when a line is spread to fit.
            let apart = if up > 0.5 * em || gap < -0.5 * em { '\n' } else { ' ' };
            if (apart == '\n' || gap > 0.17 * em) && !self.out.ends_with(char::is_whitespace) && !text.starts_with(char::is_whitespace) {
                self.out.push(apart);
            }
        }
        self.out.extend(text.chars().map(|c| if c.is_control() { ' ' } else { c }));
        self.next = Some(at * Point::new(wide, 0.0));
    }
}

impl<'a> Device<'a> for Words {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for glyph in run.glyphs() {
            let text = match glyph.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => continue,
            };
            let wide = match &**glyph {
                hayro::hayro_interpret::font::Glyph::Outline(g) => g.advance_width(),
                hayro::hayro_interpret::font::Glyph::Type3(g) => g.advance_width(),
            };
            self.letter(&text, props.transform * glyph.transform(), f64::from(wide.unwrap_or(500.0)));
        }
    }
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pdf(content: &str) -> Vec<u8> {
        use lopdf::{Document, Object, Stream, dictionary};
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let content = doc.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
        });
        doc.objects.insert(pages, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
        let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", root);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    fn words(content: &str) -> String {
        let mut all = Vec::new();
        each_page(&pdf(content), |w| all.push(w)).unwrap();
        all.join("|")
    }

    #[test]
    fn letters_become_words_and_lines() {
        // Set letter by letter, with a gap where the space is, as CAD does.
        let kerned = "BT /F1 12 Tf 72 700 Td [(LU) 20 (S28) -400 (Hanger)] TJ 0 -14 Td (Joist) Tj ET";
        assert_eq!(words(kerned), "LUS28 Hanger\nJoist");
    }

    #[test]
    fn hidden_text_behind_a_scan_is_read() {
        assert_eq!(words("BT /F1 12 Tf 3 Tr 72 700 Td (Allowable uplift) Tj ET"), "Allowable uplift");
    }

    #[test]
    fn a_sideways_line_is_one_line() {
        assert_eq!(words("BT /F1 12 Tf 0 1 -1 0 300 300 Tm (Column) Tj ( C4) Tj ET"), "Column C4");
    }

    #[test]
    fn what_is_no_pdf_is_refused() {
        assert!(each_page(b"not a pdf", |_| {}).is_err());
    }
}
