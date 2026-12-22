//! A parametric sketch: drawing primitives a method computes from its
//! inputs, in model units (ft), y up.
//!
//! It is data, not SVG, so each platform draws it its own way and the
//! links stay live: an item that shows an input names its path, so a
//! screen can focus the field when the item is clicked and highlight the
//! item when the field is focused.
//!
//! Numbers go on the drawing, in the item's own text. There is no table
//! under a picture; how it is laid out is `ses-figure`'s work (ADR 0124).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Sketch {
    #[serde(deserialize_with = "items_still_drawn")]
    pub items: Vec<Item>,
    /// Short notes drawn under the picture ("Not to scale: toe is negative").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// What one model unit is on the real thing. A printed picture of a real
    /// thing uses a standard scale; a chart or an exaggerated shape has none.
    #[serde(default, skip_serializing_if = "Unit::is_none")]
    pub unit: Unit,
    /// Item id to the kind of load it draws, for its color.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub loads: BTreeMap<String, LoadKind>,
    /// Item id to what it says when pointed at.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tips: BTreeMap<String, String>,
    /// Values to read off along the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe: Option<Probe>,
}

/// Results saved before ADR 0124 hold a table under some pictures (`key`).
/// It is not drawn any more; the rest of the picture still opens.
fn items_still_drawn<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Item>, D::Error> {
    Vec::<serde_json::Value>::deserialize(d)?
        .into_iter()
        .filter(|v| v["type"] != "key")
        .map(|v| serde_json::from_value(v).map_err(serde::de::Error::custom))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// Not to scale: a chart, a model, an exaggerated shape.
    #[default]
    None,
    Feet,
    Inches,
}

impl Unit {
    pub fn is_none(&self) -> bool {
        *self == Unit::None
    }
}

/// The kinds of load a picture colors. The combination letter always goes
/// with the color, in the item's own text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadKind {
    Dead,
    Live,
    RoofLive,
    Snow,
    Wind,
    Seismic,
    Earth,
    /// More than one kind, or a factored combination.
    Combined,
    Reaction,
}

impl LoadKind {
    pub const ALL: [LoadKind; 9] = [
        LoadKind::Dead,
        LoadKind::Live,
        LoadKind::RoofLive,
        LoadKind::Snow,
        LoadKind::Wind,
        LoadKind::Seismic,
        LoadKind::Earth,
        LoadKind::Combined,
        LoadKind::Reaction,
    ];

    /// The one kind in amounts given in D, L, S, Lr, W, E order, or
    /// [`Combined`](LoadKind::Combined) when there are several.
    pub fn of_cases(w: &[f64]) -> Option<LoadKind> {
        const ORDER: [LoadKind; 6] = [LoadKind::Dead, LoadKind::Live, LoadKind::Snow, LoadKind::RoofLive, LoadKind::Wind, LoadKind::Seismic];
        let mut on = w.iter().zip(ORDER).filter(|(v, _)| v.abs() > 1e-9).map(|(_, k)| k);
        let first = on.next()?;
        Some(if on.next().is_some() { LoadKind::Combined } else { first })
    }
}

/// Values along the picture (V, M and deflection along a beam), read where
/// the pointer is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Probe {
    /// Read up the picture instead of along it.
    #[serde(default)]
    pub up: bool,
    /// Model coordinates of the readings, increasing.
    pub at: Vec<f64>,
    /// What the distance is called, and its unit ("x", "ft").
    pub name: String,
    pub unit: String,
    pub series: Vec<Series>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Series {
    pub name: String,
    pub unit: String,
    /// One value for each of [`Probe::at`].
    pub values: Vec<f64>,
}

impl Probe {
    /// The reading at `x`, straight between the two nearest: the distance
    /// from the first reading, then each series.
    pub fn read(&self, x: f64) -> Option<(f64, Vec<(String, f64, String)>)> {
        let (first, last) = (*self.at.first()?, *self.at.last()?);
        let x = x.clamp(first, last);
        let k = self.at.partition_point(|a| *a < x).clamp(1, self.at.len().max(2) - 1);
        let (a, b) = (*self.at.get(k - 1)?, *self.at.get(k)?);
        let t = if b > a { (x - a) / (b - a) } else { 0.0 };
        let vals = self
            .series
            .iter()
            .filter_map(|s| {
                let (p, q) = (*s.values.get(k - 1)?, *s.values.get(k)?);
                Some((s.name.clone(), p + (q - p) * t, s.unit.clone()))
            })
            .collect();
        Some((x - first, vals))
    }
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
            | Item::Note { id, .. } => Some(id),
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

    /// Color every item whose id starts with `prefix` as this kind of load.
    pub fn tinted(mut self, prefix: &str, kind: LoadKind) -> Self {
        for id in self.items.iter().filter_map(Item::id).filter(|id| id.starts_with(prefix)) {
            self.loads.insert(id.to_string(), kind);
        }
        self
    }

    /// The same picture without some items: `"p"` is the item with that id,
    /// `"load*"` every id that starts so. A pod shows its own part of a
    /// picture this way, drawn by the same code as the whole.
    pub fn without(mut self, ids: &[&str]) -> Self {
        let gone = |id: &str| ids.iter().any(|g| g.strip_suffix('*').map_or(id == *g, |start| id.starts_with(start)));
        self.items.retain(|i| !i.id().is_some_and(gone));
        self.loads.retain(|id, _| !gone(id));
        self.tips.retain(|id, _| !gone(id));
        self
    }

    /// Say that this is a real thing drawn in `unit`, so it prints to scale.
    pub fn in_units(mut self, unit: Unit) -> Self {
        self.unit = unit;
        self
    }

    pub fn item_for_input(&self, path: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.input() == Some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pod_can_leave_part_of_a_picture_out() {
        let note = |id: &str| Item::Note { id: id.into(), at: [0.0, 0.0], text: id.into(), size: 1.0, anchor: Anchor::Middle };
        let s = Sketch { items: vec![note("p"), note("pu"), note("load-0"), note("load-1")], ..Default::default() }.tinted("load", LoadKind::Snow);
        let left = s.without(&["p", "load*"]);
        assert_eq!(left.items.iter().filter_map(Item::id).collect::<Vec<_>>(), ["pu"]);
        assert!(left.loads.is_empty());
    }

    #[test]
    fn a_saved_picture_with_the_old_table_still_opens() {
        let old = serde_json::json!({ "items": [
            { "type": "line", "a": [0.0, 0.0], "b": [1.0, 0.0], "stroke": "outline" },
            { "type": "key", "id": "k", "head": ["Tag"], "rows": [["w1"]] },
        ] });
        assert_eq!(serde_json::from_value::<Sketch>(old).unwrap().items.len(), 1);
        let unknown = serde_json::json!({ "items": [{ "type": "nonsense" }] });
        assert!(serde_json::from_value::<Sketch>(unknown).is_err());
    }
}
