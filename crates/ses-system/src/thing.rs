//! A thing is one record: a kind, a level, a body, and how it is placed.
//!
//! The id is stable for the life of the thing. `ses-system-store` keeps it
//! as the node's id. This crate does not allocate graph nodes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use ses_units::Length;

use crate::kind::KindRef;
use crate::level::Level;
use crate::vocab::Meaning;

/// Identity of a thing inside a model.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ThingId(String);

impl ThingId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ThingId {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

impl fmt::Display for ThingId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A body in its own frame, from its corner along +x, +y, +z.
///
/// Every body has a box round it from its own origin ([`Body::sizes`]);
/// the placement solver places and relates that box, so the six face
/// names are [`crate::RECT_FACES`] for every body. What is inside the box
/// is the body's own business: a box fills it, a section is a named
/// cross-section running one way, a prism is a flat outline with a depth.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "body", rename_all = "snake_case")]
pub enum Body {
    Box {
        x: Length,
        y: Length,
        z: Length,
    },
    /// A named cross-section `w` across and `d` deep, running `length`
    /// along its own axis `along` (0 x, 1 y, 2 z). The name is library
    /// data (a catalog shape); the core keeps only its outline box.
    Section {
        shape: String,
        w: Length,
        d: Length,
        length: Length,
        along: u8,
    },
    /// A flat outline in its own x, y (corners from its own origin, none
    /// below zero), `depth` up its z.
    Prism {
        outline: Vec<[Length; 2]>,
        depth: Length,
    },
}

impl Body {
    pub fn new_box(x: Length, y: Length, z: Length) -> Self {
        Self::Box { x, y, z }
    }

    pub fn cube(side: Length) -> Self {
        Self::Box {
            x: side,
            y: side,
            z: side,
        }
    }

    /// The box round the body, from its own origin.
    pub fn sizes(&self) -> [Length; 3] {
        match self {
            Body::Box { x, y, z } => [*x, *y, *z],
            Body::Section {
                w,
                d,
                length,
                along,
                ..
            } => match along {
                0 => [*length, *w, *d],
                1 => [*w, *length, *d],
                _ => [*w, *d, *length],
            },
            Body::Prism { outline, depth } => {
                let mut x = Length::ZERO;
                let mut y = Length::ZERO;
                for [a, b] in outline {
                    x = x.max(*a);
                    y = y.max(*b);
                }
                [x, y, *depth]
            }
        }
    }

    /// A body that cannot be placed: a size that is not positive, a
    /// section along no axis, a prism with fewer than three corners or a
    /// corner below zero. The solver draws a 1" cube in its place and
    /// flags this.
    pub fn checked(self) -> Result<Body, String> {
        let fallback = "drawn as a 1\" cube";
        if let Body::Section { along, .. } = &self
            && *along > 2
        {
            return Err(format!("a section runs along x, y or z; {fallback}"));
        }
        if let Body::Prism { outline, .. } = &self {
            if outline.len() < 3 {
                return Err(format!("an outline needs three corners; {fallback}"));
            }
            if outline
                .iter()
                .any(|[a, b]| a.quanta() < 0 || b.quanta() < 0)
            {
                return Err(format!("an outline corner is below zero; {fallback}"));
            }
            if area2(outline) == 0 {
                return Err(format!("an outline has no area; {fallback}"));
            }
        }
        if self.sizes().iter().any(|l| l.quanta() <= 0) {
            Err(format!("a size must be more than zero; {fallback}"))
        } else {
            Ok(self)
        }
    }

    /// The same body with its size along `axis` (0 x, 1 y, 2 z) set to
    /// `to`. A box changes any size; a section only its length; a prism
    /// only its depth.
    pub fn resized(&self, axis: usize, to: Length) -> Result<Body, String> {
        match self {
            Body::Box { .. } => {
                let mut size = self.sizes();
                size[axis.min(2)] = to;
                Ok(Body::new_box(size[0], size[1], size[2]))
            }
            Body::Section {
                shape, w, d, along, ..
            } if *along as usize == axis => Ok(Body::Section {
                shape: shape.clone(),
                w: *w,
                d: *d,
                length: to,
                along: *along,
            }),
            Body::Section { .. } => Err("a section only changes its length".into()),
            Body::Prism { outline, .. } if axis == 2 => Ok(Body::Prism {
                outline: outline.clone(),
                depth: to,
            }),
            Body::Prism { .. } => Err("an outline only changes its depth".into()),
        }
    }
}

/// Twice the outline's signed area, in quanta squared.
fn area2(outline: &[[Length; 2]]) -> i128 {
    let n = outline.len();
    (0..n)
        .map(|i| {
            let [x0, y0] = outline[i];
            let [x1, y1] = outline[(i + 1) % n];
            x0.quanta() as i128 * y1.quanta() as i128 - x1.quanta() as i128 * y0.quanta() as i128
        })
        .sum()
}

/// The relationship that sets a thing's pose: it meets `face` of `on`.
///
/// `at` is along that face's two directions from the face's corner. `gap`
/// is along the face's outward direction (negative goes into the face).
/// `turn` is quarter turns about the outward axis. `flip` grows into the
/// face instead of out of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub on: ThingId,
    pub face: String,
    pub at: [Length; 2],
    pub gap: Length,
    pub turn: u8,
    pub flip: bool,
    pub locked: bool,
}

/// A relationship after the place. It moves the thing or changes its size.
/// The meaning is a [`Meaning`] the placement solver knows how to apply
/// (flush, up to, centered). Any other meaning is flagged and left out.
///
/// `said` is what the writer keeps on the relationship itself: the words
/// it was typed with, its place in a list, where it came from. The solver
/// never reads it; it is stored on the relationship's edge (as `said.*`
/// attributes), so a relationship carries its own record instead of the
/// thing's properties holding a numbered copy of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Constraint {
    pub meaning: Meaning,
    pub own_face: String,
    pub to: ThingId,
    pub face: String,
    pub offset: Length,
    pub locked: bool,
    #[serde(default)]
    pub said: BTreeMap<String, String>,
}

impl Constraint {
    /// The same relationship for the solver: everything but `said`.
    pub fn same_as(&self, other: &Constraint) -> bool {
        self.meaning == other.meaning
            && self.own_face == other.own_face
            && self.to == other.to
            && self.face == other.face
            && self.offset == other.offset
            && self.locked == other.locked
    }
}

/// Something the model or the solver could not accept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flag {
    pub thing: ThingId,
    pub message: String,
}

/// One thing. `props` holds material, form and any other property: those
/// are data, not kinds. `plays` is the role name, when a type gave it one.
/// `parent` is containment, not a pose.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Thing {
    pub id: ThingId,
    pub kind: KindRef,
    pub level: Level,
    pub name: String,
    pub parent: Option<ThingId>,
    pub props: BTreeMap<String, String>,
    pub body: Body,
    pub place: Option<Place>,
    pub rels: Vec<Constraint>,
    pub plays: Option<String>,
}

impl Thing {
    pub fn new(id: impl Into<ThingId>, kind: impl Into<KindRef>, level: Level) -> Self {
        Self {
            id: id.into(),
            kind: kind.into(),
            level,
            name: String::new(),
            parent: None,
            props: BTreeMap::new(),
            body: Body::cube(Length::inches(1)),
            place: None,
            rels: Vec::new(),
            plays: None,
        }
    }
}

/// An in-memory system: the things, nothing else. Flows, types and views
/// are records beside it, not fields that name a suite.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub things: Vec<Thing>,
}

impl Model {
    pub fn get(&self, id: &ThingId) -> Option<&Thing> {
        self.things.iter().find(|t| &t.id == id)
    }

    pub fn index(&self, id: &ThingId) -> Option<usize> {
        self.things.iter().position(|t| &t.id == id)
    }

    /// `thing` is `ancestor`, or sits inside it by `parent` links.
    pub fn within(&self, thing: &ThingId, ancestor: &ThingId) -> bool {
        let mut id = Some(thing.clone());
        let mut seen = BTreeSet::new();
        while let Some(cur) = id {
            if &cur == ancestor {
                return true;
            }
            if !seen.insert(cur.clone()) {
                return false;
            }
            id = self.get(&cur).and_then(|t| t.parent.clone());
        }
        false
    }

    /// Give each of `fresh` the rank it already has here, when it is still
    /// the same kind. A library may rank a kind anew; a thing saved before
    /// that keeps its rank, so its record (and every check that reads it)
    /// does not change for a word.
    pub fn keep_ranks(&self, fresh: &mut [Thing]) {
        for thing in fresh {
            if let Some(was) = self.get(&thing.id)
                && was.kind == thing.kind
            {
                thing.level = was.level;
            }
        }
    }

    /// Parents exist, and each parent's rank may contain the child.
    pub fn containment(&self) -> Vec<Flag> {
        let mut flags = Vec::new();
        for thing in &self.things {
            let Some(parent_id) = &thing.parent else {
                continue;
            };
            let Some(parent) = self.get(parent_id) else {
                flags.push(Flag {
                    thing: thing.id.clone(),
                    message: format!("{parent_id} is not in this system"),
                });
                continue;
            };
            if !parent.level.may_contain(thing.level) {
                flags.push(Flag {
                    thing: thing.id.clone(),
                    message: format!(
                        "a {} cannot contain a {}",
                        parent.level.name(),
                        thing.level.name()
                    ),
                });
            }
        }
        flags
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing(id: &str, level: Level) -> Thing {
        let mut t = Thing::new(id, "box", level);
        t.name = id.into();
        t
    }

    #[test]
    fn a_system_may_hold_a_system_and_a_part_may_not() {
        let mut model = Model {
            things: vec![
                thing("outer", Level::System),
                thing("inner", Level::System),
                thing("piece", Level::Part),
            ],
        };
        model.things[1].parent = Some(ThingId::new("outer"));
        model.things[2].parent = Some(ThingId::new("inner"));
        assert!(model.containment().is_empty());
        // A thing already here keeps its rank; a new one, or one that became
        // another kind, takes the rank it came with.
        let mut fresh = vec![thing("inner", Level::Element), thing("other", Level::Element)];
        model.keep_ranks(&mut fresh);
        assert_eq!(fresh[0].level, Level::System);
        assert_eq!(fresh[1].level, Level::Element);
        fresh[0].kind = "elsewhere".into();
        fresh[0].level = Level::Element;
        model.keep_ranks(&mut fresh);
        assert_eq!(fresh[0].level, Level::Element);
        assert!(model.within(&ThingId::new("piece"), &ThingId::new("outer")));
        assert!(model.within(&ThingId::new("outer"), &ThingId::new("outer")));

        model.things[0].parent = Some(ThingId::new("piece"));
        let flags = model.containment();
        assert_eq!(flags.len(), 1);
        assert_eq!(flags[0].thing.as_str(), "outer");
    }
}
