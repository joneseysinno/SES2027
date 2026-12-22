//! A method's `Sketch` as a figure on a printed page. `ses-figure` lays it
//! out for the page's width, the same way the screen does, so the words are
//! the same size and in the same clear spots.

use std::fmt::Write;

use ses_calc::sketch::{Sketch, View};
use ses_figure::{Page, layout, svg};

use crate::esc;

/// The sketch as `<svg>…</svg>` followed by its scale and notes. Empty when
/// the sketch draws nothing.
pub fn sketch_html(sketch: &Sketch) -> String {
    sketch_html_for(sketch, &Page::print())
}

/// The same, laid out for `page`.
pub fn sketch_html_for(sketch: &Sketch, page: &Page) -> String {
    let Some(d) = layout(sketch, page) else {
        return String::new();
    };
    let mut s = svg(&d);
    if let Some(scale) = &d.scale_name {
        let _ = write!(s, r#"<p class="cap">Scale {}</p>"#, esc(scale));
    }
    for w in &sketch.warnings {
        let _ = write!(s, r#"<p class="cap">{}</p>"#, esc(w));
    }
    s
}

/// A named picture as a figure with its caption.
pub fn view_html(v: &View) -> String {
    view_html_for(v, &Page::print())
}

/// The same, laid out for `page`.
pub fn view_html_for(v: &View, page: &Page) -> String {
    let body = sketch_html_for(&v.sketch, page);
    if body.is_empty() {
        return String::new();
    }
    format!(r#"<figure class="fig">{body}<figcaption>{}</figcaption></figure>"#, esc(&v.title))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_calc::sketch::{Fill, Item, Stroke, Unit};

    #[test]
    fn draws_every_item_with_balanced_tags() {
        let sk = Sketch {
            items: vec![
                Item::Region { id: "r".into(), points: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 1.0]], fill: Fill::Concrete },
                Item::Line { a: [0.0, 0.0], b: [10.0, 0.0], stroke: Stroke::Rebar },
                Item::Dim { id: "d".into(), a: [0.0, 0.0], b: [10.0, 0.0], offset: -1.0, text: "10 ft".into(), input: None },
                Item::Arrow { id: "a".into(), at: [5.0, 1.0], dir: [0.0, -1.0], text: "P < 5".into(), input: None },
            ],
            warnings: vec!["Not to scale".into()],
            unit: Unit::Feet,
            ..Default::default()
        };
        let h = sketch_html(&sk);
        assert!(h.starts_with("<svg") && h.contains("</svg>"));
        assert!(h.contains("P &lt; 5") && h.contains("Not to scale"));
        assert_eq!(h.matches("<text").count(), h.matches("</text>").count());
        assert!(h.contains("Scale 1/2&quot; = 1'-0&quot;"), "a real thing prints to a named scale: {h}");
        assert!(sketch_html(&Sketch::default()).is_empty());
    }
}
