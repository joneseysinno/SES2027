//! A thing is one record: a kind, a level, a body, and how it is placed.
//!
//! The id is stable for the life of the thing. The store (a later step)
//! keeps it as the node's id. This crate does not allocate graph nodes.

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

/// A rectangular body in its own frame, from its corner along +x, +y, +z.
///
/// Other bodies (a rod, a profile) stay with the suite that draws them
/// until that suite reads this solver. The six face names are [`crate::RECT_FACES`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "body", rename_all = "snake_case")]
pub enum Body {
    Box { x: Length, y: Length, z: Length },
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

    pub fn sizes(&self) -> [Length; 3] {
        match self {
            Body::Box { x, y, z } => [*x, *y, *z],
        }
    }

    /// A box with a side that is not positive cannot be placed. The solver
    /// draws a 1" cube in its place and flags this.
    pub fn checked(self) -> Result<Body, String> {
        if self.sizes().iter().any(|l| l.quanta() <= 0) {
            Err("a box size must be more than zero; drawn as a 1\" cube".into())
        } else {
            Ok(self)
        }
    }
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Constraint {
    pub meaning: Meaning,
    pub own_face: String,
    pub to: ThingId,
    pub face: String,
    pub offset: Length,
    pub locked: bool,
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
        assert!(model.within(&ThingId::new("piece"), &ThingId::new("outer")));
        assert!(model.within(&ThingId::new("outer"), &ThingId::new("outer")));

        model.things[0].parent = Some(ThingId::new("piece"));
        let flags = model.containment();
        assert_eq!(flags.len(), 1);
        assert_eq!(flags[0].thing.as_str(), "outer");
    }
}
