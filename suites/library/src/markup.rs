//! Marks people draw over a filed PDF (ADR 0199): what travels between the
//! screen and the server, and how marks not yet sent lie over stored ones.
//!
//! A place is in points from the top left of the page as shown (ADR 0195).

use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkKind {
    /// A line through every point.
    Pen,
    /// A wide see-through line.
    Highlight,
    /// A revision cloud: two opposite corners.
    Cloud,
    /// From the first point to the head at the second.
    Arrow,
    /// Words with their box's top left at the first point. A second point is
    /// what the note points at.
    Text,
    /// The building's length between two points, by the scale there.
    Dimension,
}

impl MarkKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pen => "Pen",
            Self::Highlight => "Highlight",
            Self::Cloud => "Cloud",
            Self::Arrow => "Arrow",
            Self::Text => "Note",
            Self::Dimension => "Dimension",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub kind: MarkKind,
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub text: String,
    /// `#rrggbb`.
    pub color: String,
    /// Line width on paper, points.
    pub width: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkDto {
    pub id: NodeRef,
    pub shape: Shape,
    /// Who drew it.
    pub author: NodeRef,
    pub made_ms: i64,
    /// Who changed it last, and when.
    pub changed_by: NodeRef,
    pub changed_ms: i64,
    /// Taken off the sheet; it can be put back.
    #[serde(default)]
    pub removed: bool,
}

/// One stored version of a mark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkVersion {
    pub shape: Shape,
    pub removed: bool,
    pub by: NodeRef,
    pub at_ms: i64,
}

impl MarkVersion {
    /// What this version did, to follow the name of who did it.
    pub fn did(&self, before: Option<&MarkVersion>) -> String {
        let Some(was) = before else { return "drew it".into() };
        let mut did = Vec::new();
        if self.removed != was.removed {
            did.push(if self.removed { "removed it" } else { "put it back" }.to_string());
        }
        if self.shape.points != was.shape.points {
            did.push("moved it".into());
        }
        if self.shape.text != was.shape.text {
            did.push(if self.shape.text.is_empty() { "cleared the note".into() } else { format!("wrote \u{201c}{}\u{201d}", self.shape.text) });
        }
        if self.shape.color != was.shape.color {
            did.push("changed the color".into());
        }
        did.join(", ")
    }
}

/// The marks on one page of a filing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageMarks {
    /// Goes up with every change to any mark on the page.
    pub revision: u64,
    /// The caller may draw here.
    pub can_work: bool,
    /// Removed ones too, marked so.
    pub marks: Vec<MarkDto>,
}

/// What to change about a mark. What is `None` stays as it is, so a new
/// place and a new color sent apart both land.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MarkEdit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<[f64; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl MarkEdit {
    pub fn change(&self, shape: &mut Shape) {
        if let Some(p) = &self.points {
            shape.points.clone_from(p);
        }
        if let Some(t) = &self.text {
            shape.text.clone_from(t);
        }
        if let Some(c) = &self.color {
            shape.color.clone_from(c);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Add(Shape),
    Edit(MarkEdit),
    Remove,
    Restore,
}

/// One change to one mark. The screen picks a new mark's id, so the same
/// change sent twice makes one mark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub mark: NodeRef,
    pub what: What,
}

/// The server's answer to a list of changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Changed {
    pub revision: u64,
    /// For each change in order: why it was refused, or nothing.
    pub refused: Vec<Option<String>>,
}

/// An area of a sheet and the scale it is drawn at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScaleView {
    pub name: String,
    /// Left, top, right, bottom.
    pub rect: [f64; 4],
    /// Feet of building to an inch of paper: 4 for 1/4" = 1'-0".
    pub ft_per_in: f64,
}

/// The scales of one page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SheetScales {
    pub views: Vec<ScaleView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScalesDto {
    pub version: u64,
    pub scales: SheetScales,
}

/// The scale at a place: of the smallest view round it, so a detail set
/// inside a plan has its own.
pub fn scale_at(views: &[ScaleView], at: [f64; 2]) -> Option<f64> {
    let area = |r: &[f64; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    views
        .iter()
        .filter(|v| at[0] >= v.rect[0] && at[0] <= v.rect[2] && at[1] >= v.rect[1] && at[1] <= v.rect[3])
        .min_by(|a, b| area(&a.rect).total_cmp(&area(&b.rect)))
        .map(|v| v.ft_per_in)
}

/// Stored marks with the changes still on their way laid over them, as
/// `me` should see the page now. Removed ones stay in the list, marked so.
pub fn lay_over<'a>(stored: &[MarkDto], waiting: impl IntoIterator<Item = &'a Change>, me: NodeRef, now_ms: i64) -> Vec<MarkDto> {
    let mut out = stored.to_vec();
    for c in waiting {
        let have = out.iter_mut().find(|m| m.id == c.mark);
        match (&c.what, have) {
            (What::Add(shape), None) => out.push(MarkDto { id: c.mark, shape: shape.clone(), author: me, made_ms: now_ms, changed_by: me, changed_ms: now_ms, removed: false }),
            (What::Add(_), Some(_)) | (_, None) => {}
            (what, Some(m)) => {
                match what {
                    What::Edit(e) => e.change(&mut m.shape),
                    What::Remove => m.removed = true,
                    _ => m.removed = false,
                }
                (m.changed_by, m.changed_ms) = (me, now_ms);
            }
        }
    }
    out
}

/// The change that takes `change` back, given the marks before it.
pub fn undo_of(change: &Change, before: &[MarkDto]) -> Option<Change> {
    let what = match &change.what {
        What::Add(_) | What::Restore => What::Remove,
        What::Remove => What::Restore,
        What::Edit(e) => {
            let was = &before.iter().find(|m| m.id == change.mark)?.shape;
            What::Edit(MarkEdit {
                points: e.points.as_ref().map(|_| was.points.clone()),
                text: e.text.as_ref().map(|_| was.text.clone()),
                color: e.color.as_ref().map(|_| was.color.clone()),
            })
        }
    };
    Some(Change { mark: change.mark, what })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrow(x: f64) -> Shape {
        Shape { kind: MarkKind::Arrow, points: vec![[x, 0.0], [x, 9.0]], text: String::new(), color: "#d32f2f".into(), width: 1.5 }
    }

    #[test]
    fn changes_on_their_way_show_at_once_and_undo_takes_them_back() {
        let me = NodeRef::new(1, 1);
        let id = NodeRef::new(90, 5);
        let stored = vec![MarkDto { id, shape: arrow(1.0), author: me, made_ms: 0, changed_by: me, changed_ms: 1, removed: false }];
        let moved = Change { mark: id, what: What::Edit(MarkEdit { points: Some(arrow(7.0).points), ..Default::default() }) };
        let red = Change { mark: id, what: What::Edit(MarkEdit { color: Some("#000000".into()), ..Default::default() }) };
        let added = Change { mark: NodeRef::new(90, 6), what: What::Add(arrow(3.0)) };
        let seen = lay_over(&stored, [&moved, &red, &added], me, 1);
        assert_eq!(seen.len(), 2);
        assert_eq!((seen[0].shape.points[0][0], seen[0].shape.color.as_str()), (7.0, "#000000"));

        let back = undo_of(&moved, &stored).unwrap();
        assert_eq!(lay_over(&stored, [&moved, &back], me, 1), stored);
        let gone = Change { mark: id, what: What::Remove };
        assert!(lay_over(&stored, [&gone], me, 1)[0].removed);
        assert_eq!(lay_over(&stored, [&gone, &undo_of(&gone, &stored).unwrap()], me, 1), stored);
        // Already stored and still waiting for the answer: one mark.
        let again = Change { mark: id, what: What::Add(arrow(1.0)) };
        assert_eq!(lay_over(&stored, [&again], me, 1), stored);
    }

    #[test]
    fn a_version_says_what_it_did() {
        let v = |shape: Shape, removed| MarkVersion { shape, removed, by: NodeRef::new(1, 1), at_ms: 0 };
        let (one, two) = (v(arrow(1.0), false), v(Shape { text: "B2-3".into(), ..arrow(5.0) }, false));
        assert_eq!(one.did(None), "drew it");
        assert_eq!(two.did(Some(&one)), "moved it, wrote \u{201c}B2-3\u{201d}");
        assert_eq!(v(arrow(1.0), true).did(Some(&one)), "removed it");
    }

    #[test]
    fn a_detail_inside_a_plan_has_its_own_scale() {
        let views = [
            ScaleView { name: "Plan".into(), rect: [0.0, 0.0, 1000.0, 1000.0], ft_per_in: 4.0 },
            ScaleView { name: "Detail".into(), rect: [100.0, 100.0, 300.0, 300.0], ft_per_in: 1.0 },
        ];
        assert_eq!(scale_at(&views, [50.0, 50.0]), Some(4.0));
        assert_eq!(scale_at(&views, [200.0, 200.0]), Some(1.0));
        assert_eq!(scale_at(&views, [2000.0, 0.0]), None);
    }
}
