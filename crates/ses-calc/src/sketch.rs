//! A parametric sketch: drawing primitives a method computes from its
//! inputs, in model units (ft), y up.
//!
//! It is data, not SVG, so each platform draws it its own way and the
//! links stay live: an item that shows an input names its path, so a
//! screen can focus the field when the item is clicked and highlight the
//! item when the field is focused.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Sketch {
    pub items: Vec<Item>,
    /// Short notes drawn under the picture ("Not to scale: toe is negative").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// One named picture of a set (plan, an elevation, a section at a step).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub id: String,
    pub title: String,
    pub sketch: Sketch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Item {
    /// A closed region.
    Region { id: String, points: Vec<[f64; 2]>, fill: Fill },
    Line { a: [f64; 2], b: [f64; 2], stroke: Stroke },
    /// A dimension between two points, drawn `offset` ft to the left of a→b.
    Dim {
        id: String,
        a: [f64; 2],
        b: [f64; 2],
        offset: f64,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<String>,
    },
    /// A load arrow ending at `at`, pointing along `dir`.
    Arrow {
        id: String,
        at: [f64; 2],
        dir: [f64; 2],
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<String>,
    },
    Label {
        id: String,
        at: [f64; 2],
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<String>,
    },
    /// Text at a fixed height in model units, for pictures that place many
    /// words and must keep them apart. `anchor` is where `at` sits on the line.
    Note {
        id: String,
        at: [f64; 2],
        text: String,
        size: f64,
        #[serde(default)]
        anchor: Anchor,
    },
    /// A key table drawn under the picture, not in it: short tags on the
    /// drawing (P1, L1) point to a row here, so numbers never crowd the lines.
    Key {
        id: String,
        head: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    Start,
    #[default]
    Middle,
    End,
}

/// Rough width of `text` drawn `size` tall, in the same units.
pub fn text_width(text: &str, size: f64) -> f64 {
    text.chars().count() as f64 * size * 0.56
}

impl Item {
    pub fn id(&self) -> Option<&str> {
        match self {
            Item::Region { id, .. }
            | Item::Dim { id, .. }
            | Item::Arrow { id, .. }
            | Item::Label { id, .. }
            | Item::Note { id, .. }
            | Item::Key { id, .. } => Some(id),
            Item::Line { .. } => None,
        }
    }

    /// The input path this item shows, if any.
    pub fn input(&self) -> Option<&str> {
        match self {
            Item::Dim { input, .. } | Item::Arrow { input, .. } | Item::Label { input, .. } => {
                input.as_deref()
            }
            _ => None,
        }
    }

    fn points(&self) -> Vec<[f64; 2]> {
        match self {
            Item::Region { points, .. } => points.clone(),
            Item::Line { a, b, .. } => vec![*a, *b],
            Item::Dim { a, b, offset, .. } => {
                let (nx, ny) = normal(*a, *b);
                vec![
                    *a,
                    *b,
                    [a[0] + nx * offset, a[1] + ny * offset],
                    [b[0] + nx * offset, b[1] + ny * offset],
                ]
            }
            Item::Arrow { at, dir, .. } => vec![*at, [at[0] - dir[0], at[1] - dir[1]]],
            Item::Label { at, .. } => vec![*at],
            Item::Key { .. } => Vec::new(),
            Item::Note {
                at,
                text,
                size,
                anchor,
            ..
            } => {
                let w = text_width(text, *size);
                let x0 = match anchor {
                    Anchor::Start => at[0],
                    Anchor::Middle => at[0] - w / 2.0,
                    Anchor::End => at[0] - w,
                };
                vec![[x0, at[1] - size / 2.0], [x0 + w, at[1] + size / 2.0]]
            }
        }
    }
}

/// Unit normal to the left of a→b.
pub fn normal(a: [f64; 2], b: [f64; 2]) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt().max(1e-9);
    (-dy / len, dx / len)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fill {
    Concrete,
    Soil,
    Structure,
    /// Snow on a roof (balanced, drift, sliding), drawn at its depth.
    Snow,
    /// A force diagram (shear, moment, a load block or a pressure).
    Diagram,
    /// A hole through the member (a window or door), drawn open.
    Opening,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stroke {
    Ground,
    Outline,
    Hidden,
    /// A reinforcing bar, drawn heavy.
    Rebar,
    /// A compression strut of a strut-and-tie model (dashed).
    Strut,
    /// A tension tie of a strut-and-tie model.
    Tie,
}

/// How a sketch is laid on the page: the SVG view box and the sizes of
/// text, lines and arrow heads in model units. Every renderer (screen,
/// report) uses this, so a picture reads the same everywhere and its text
/// stays small and even however large the structure is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// `x y w h` of the SVG view box (SVG y is down: `y = -model y`).
    pub view: [f64; 4],
    /// Text height.
    pub fs: f64,
    /// Hairline stroke width.
    pub sw: f64,
    /// Dimension tick half-length.
    pub tick: f64,
    /// Arrow head length.
    pub head: f64,
    /// Factor applied to `Note` sizes the method chose.
    pub note_scale: f64,
}

impl Frame {
    /// Widest the picture is drawn, px. Renderers cap the SVG at this width.
    pub const MAX_W: f64 = 760.0;
    /// Tallest the picture is drawn, px.
    pub const MAX_H: f64 = 320.0;
    /// Text height on the page at full size, px.
    pub const TEXT_PX: f64 = 10.5;

    /// `w` and `h` of the view box as SVG attribute text.
    pub fn view_box(&self) -> String {
        let f = |v: f64| format!("{v:.3}");
        format!("{} {} {} {}", f(self.view[0]), f(self.view[1]), f(self.view[2]), f(self.view[3]))
    }
}

impl Sketch {
    /// The frame for drawing this sketch, or `None` when it is empty.
    pub fn frame(&self) -> Option<Frame> {
        let [x0, y0, x1, y1] = self.bounds()?;
        let size = (x1 - x0).max(y1 - y0).max(1.0);
        let pad = size * 0.10;
        let w = x1 - x0 + 2.0 * pad;
        let h = y1 - y0 + 2.0 * pad;
        // Model units per px when drawn as large as allowed.
        let per_px = (w / Frame::MAX_W).max(h / Frame::MAX_H);
        let fs = Frame::TEXT_PX * per_px;
        // What earlier pictures used, so a method's own note sizes shrink
        // in step with the rest of the text.
        let old_fs = size * 0.035;
        Some(Frame {
            view: [x0 - pad, -y1 - pad, w, h],
            fs,
            sw: 1.1 * per_px,
            tick: 4.0 * per_px,
            head: 8.0 * per_px,
            note_scale: (fs / old_fs).min(1.0),
        })
    }

    /// Bounding box `[min_x, min_y, max_x, max_y]` of every item, or `None`
    /// when empty.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut b: Option<[f64; 4]> = None;
        for p in self.items.iter().flat_map(Item::points) {
            if !p[0].is_finite() || !p[1].is_finite() {
                continue;
            }
            b = Some(match b {
                None => [p[0], p[1], p[0], p[1]],
                Some(b) => [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])],
            });
        }
        b
    }

    pub fn item_for_input(&self, path: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.input() == Some(path))
    }
}
