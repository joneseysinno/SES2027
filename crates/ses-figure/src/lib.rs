//! From picture data to a drawing (ADR 0124).
//!
//! A method says **what is there** as a [`Sketch`](ses_calc::Sketch), in
//! feet, inches or kips. This crate decides **how it looks at one size**:
//! it picks the scale, keeps the text at a readable height on the page,
//! finds a clear spot for each label, and applies one style table. The
//! result is a [`Drawing`]: marks in px, already styled, that a screen or a
//! printed page paints without deciding anything.
//!
//! It is plain Rust with no screen code, so it runs the same on the desktop,
//! the web and the server, and [`check`] can test every picture.

pub mod check;
mod hatch;
mod layout;
pub mod style;
mod svg;
pub mod text;

pub use layout::{Page, layout, layout_print, load_kinds};
pub use svg::{baseline, sketch_svg, strokes_path, svg};

/// One picture laid out for one size. y is down, units are px.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Drawing {
    pub width: f64,
    pub height: f64,
    /// px per model unit. Pass it back as [`Page::hold`] to keep the scale
    /// steady while an input is edited.
    pub scale: f64,
    /// Where the model's 0,0 is: `x = origin.x + scale·X`, `y = origin.y − scale·Y`.
    pub origin: [f64; 2],
    /// The drawing scale, when it is a standard one ("1/4\" = 1'-0\"").
    pub scale_name: Option<String>,
    /// Back to front.
    pub marks: Vec<Mark>,
}

/// One painted thing.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub shape: Shape,
    pub stroke: Option<&'static str>,
    pub width: f64,
    pub dash: Option<[f64; 2]>,
    pub fill: Option<&'static str>,
    pub opacity: f64,
    /// Which item of the sketch this came from.
    pub item: usize,
    /// The input the item shows, for clicking and lighting up.
    pub input: Option<String>,
    /// What it says when pointed at.
    pub tip: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Polygon(Vec<[f64; 2]>),
    Line([f64; 2], [f64; 2]),
    /// Many short strokes painted as one (a hatch).
    Strokes(Vec<[[f64; 2]; 2]>),
    Text(Text),
}

/// A placed label: `at` is the middle of its box.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub at: [f64; 2],
    pub size: f64,
    pub lines: Vec<String>,
    /// Degrees, clockwise on the page. 0 or -90 mostly.
    pub angle: f64,
}

impl Drawing {
    /// What the pointer at `p` is on: a label first, then a line, then the
    /// smallest shape round it. Only things that say something or show an
    /// input count.
    pub fn hit(&self, p: [f64; 2]) -> Option<&Mark> {
        let mut best: Option<(f64, &Mark)> = None;
        for m in self.marks.iter().filter(|m| m.tip.is_some() || m.input.is_some()) {
            let d = match &m.shape {
                Shape::Text(t) => {
                    let a = layout::area(t);
                    if (0..2).any(|k| (p[k] - a.c[k]).abs() > a.h[k] + 3.0) {
                        continue;
                    }
                    0.0
                }
                Shape::Line(a, b) => {
                    let d = apart(p, *a, *b);
                    if d > 6.0 {
                        continue;
                    }
                    1.0 + d
                }
                Shape::Polygon(poly) if hatch::inside(p, poly) => 10.0 + spread(poly),
                _ => continue,
            };
            if best.as_ref().is_none_or(|b| d < b.0) {
                best = Some((d, m));
            }
        }
        best.map(|b| b.1)
    }

    /// The model coordinate along the picture (or up it) at a px position.
    pub fn model(&self, p: [f64; 2]) -> [f64; 2] {
        [(p[0] - self.origin[0]) / self.scale, (self.origin[1] - p[1]) / self.scale]
    }

    /// Where a model point is on the page.
    pub fn place(&self, p: [f64; 2]) -> [f64; 2] {
        [self.origin[0] + self.scale * p[0], self.origin[1] - self.scale * p[1]]
    }
}

/// Distance from `p` to the segment.
fn apart(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// How much page a shape covers.
fn spread(poly: &[[f64; 2]]) -> f64 {
    let n = poly.len();
    (0..n).map(|k| poly[k][0] * poly[(k + 1) % n][1] - poly[(k + 1) % n][0] * poly[k][1]).sum::<f64>().abs() / 2.0
}

/// Whether two input paths speak of the same thing: the same field, or a
/// row and a cell in it.
pub fn same_input(a: &str, b: &str) -> bool {
    let within = |long: &str, short: &str| long.strip_prefix(short).is_some_and(|r| r.is_empty() || r.starts_with('/'));
    !a.is_empty() && !b.is_empty() && (within(a, b) || within(b, a))
}

impl Text {
    /// Width and height before turning.
    pub fn size_px(&self) -> [f64; 2] {
        text::block(&self.lines, self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_calc::Sketch;
    use ses_calc::sketch::{Fill, Item, LoadKind, Unit};

    fn beam(l: f64, loads: usize) -> Sketch {
        let mut items = vec![
            Item::Region { id: "beam".into(), points: vec![[0.0, 0.0], [l, 0.0], [l, 1.0], [0.0, 1.0]], fill: Fill::Structure },
            Item::Dim { id: "l".into(), a: [0.0, 0.0], b: [l, 0.0], offset: -1.0, text: format!("L = {l} ft"), input: Some("/span_ft".into()) },
        ];
        for k in 0..loads {
            let x = l * (k as f64 + 1.0) / (loads as f64 + 1.0);
            items.push(Item::Arrow { id: format!("p{k}"), at: [x, 1.0], dir: [0.0, -2.0], text: format!("P{} D 1,200 + L 3,400 lb", k + 1), input: Some(format!("/loads/{k}/p")) });
        }
        Sketch { items, unit: Unit::Feet, ..Default::default() }.tinted("p0", LoadKind::Dead)
    }

    #[test]
    fn text_keeps_its_size_and_the_picture_fits_at_any_width() {
        for l in [2.0, 20.0, 400.0] {
            for w in [240.0, 480.0, 900.0] {
                let page = Page::screen(w);
                let d = layout(&beam(l, 4), &page).unwrap();
                let f = check::faults(&d, w);
                assert!(d.width <= w + 0.5 && d.height <= page.height + 0.5, "{l} at {w}: {} x {}", d.width, d.height);
                assert!(f.smallest >= style::SMALL && f.overlaps == 0 && f.cut_off == 0, "{l} at {w}: {f:?}");
            }
        }
    }

    #[test]
    fn a_small_edit_keeps_the_scale_and_a_large_one_moves_it() {
        let page = Page::screen(500.0);
        let first = layout(&beam(20.0, 1), &page).unwrap();
        let held = Page { hold: Some(first.scale), ..page };
        assert_eq!(layout(&beam(18.0, 1), &held).unwrap().scale, first.scale);
        assert_ne!(layout(&beam(60.0, 1), &held).unwrap().scale, first.scale);
        assert_ne!(layout(&beam(4.0, 1), &held).unwrap().scale, first.scale);
    }

    #[test]
    fn paper_uses_a_standard_scale() {
        let d = layout(&beam(20.0, 1), &Page::print()).unwrap();
        assert!(d.scale_name.as_deref().is_some_and(|n| n.ends_with("1'-0\"")), "{:?}", d.scale_name);
        // 96 px is one inch of paper: the beam measures what the scale says.
        assert!((d.scale / 96.0 - 0.25).abs() < 1e-9 || (d.scale / 96.0 - 0.1875).abs() < 1e-9 || (d.scale / 96.0 - 0.375).abs() < 1e-9 || (d.scale / 96.0 - 0.125).abs() < 1e-9, "{}", d.scale);
    }

    #[test]
    fn the_pointer_finds_a_label_and_its_input() {
        let d = layout(&beam(20.0, 2), &Page::screen(600.0)).unwrap();
        let t = d.marks.iter().find_map(|m| if let Shape::Text(t) = &m.shape { t.lines[0].starts_with("P2").then_some(t.at) } else { None }).unwrap();
        assert_eq!(d.hit(t).unwrap().input.as_deref(), Some("/loads/1/p"));
        assert!(d.hit([-50.0, -50.0]).is_none());
        let [x, _] = d.model(d.place([5.0, 0.0]));
        assert!((x - 5.0).abs() < 1e-9);
    }

    #[test]
    fn a_row_lights_its_cells_and_not_its_neighbours() {
        assert!(same_input("/loads/1", "/loads/1/x_ft") && same_input("/loads/1/x_ft", "/loads/1"));
        assert!(!same_input("/loads/1", "/loads/10") && !same_input("", "/loads/1"));
    }

    #[test]
    fn nothing_draws_nothing_and_bad_numbers_do_not_break_it() {
        assert!(layout(&Sketch::default(), &Page::screen(400.0)).is_none());
        let mut s = beam(20.0, 1);
        s.items.push(Item::Region { id: "bad".into(), points: vec![[f64::NAN, 0.0], [1.0, f64::INFINITY]], fill: Fill::Soil });
        let out = svg(&layout(&s, &Page::screen(400.0)).unwrap());
        assert!(!out.contains("NaN") && !out.contains("inf"));
    }
}
