//! A method's `Sketch` as a figure on a printed page. `ses-figure` lays it
//! out for the page's width, the same way the screen does, so the words are
//! the same size and in the same clear spots.

use std::fmt::Write;

use ses_calc::sketch::{Sketch, View};
use ses_figure::{Drawing, Page, layout, layout_print, svg};

use crate::esc;

/// The sketch as `<svg>…</svg>` followed by its scale and notes. Empty when
/// the sketch draws nothing.
pub fn sketch_html(sketch: &Sketch) -> String {
    figure(sketch, layout_print(sketch))
}

/// The same, laid out for `page`.
pub fn sketch_html_for(sketch: &Sketch, page: &Page) -> String {
    figure(sketch, layout(sketch, page))
}

fn figure(sketch: &Sketch, d: Option<Drawing>) -> String {
    let Some(d) = d else {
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
    named(v, sketch_html(&v.sketch))
}

/// The same, laid out for `page`.
pub fn view_html_for(v: &View, page: &Page) -> String {
    named(v, sketch_html_for(&v.sketch, page))
}

fn named(v: &View, body: String) -> String {
    if body.is_empty() {
        return String::new();
    }
    // "Plan (click a line to edit it)": paper cannot be clicked.
    let title = v.title.split(" (click ").next().unwrap_or_default();
    format!(r#"<figure class="fig">{body}<figcaption>{}</figcaption></figure>"#, esc(title))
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
