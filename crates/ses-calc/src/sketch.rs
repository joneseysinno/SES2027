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
}

impl Item {
    pub fn id(&self) -> Option<&str> {
        match self {
            Item::Region { id, .. }
            | Item::Dim { id, .. }
            | Item::Arrow { id, .. }
            | Item::Label { id, .. } => Some(id),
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

impl Sketch {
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
