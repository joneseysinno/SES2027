//! Kinds are data. A kind offers faces and may be another kind (`is-a`).
//!
//! A child inherits the faces of its parents. A cycle in `is-a` is walked
//! once and then stopped. Step 2 stores this graph; the walk is the same.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The six faces of a rectangular body, named in its own frame.
pub const RECT_FACES: [&str; 6] = ["bottom", "top", "left", "right", "front", "back"];

/// Names a kind. The library step gives this a content-addressed node.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct KindRef(String);

impl KindRef {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for KindRef {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

impl std::fmt::Display for KindRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One kind in a library: the faces it offers and the kinds it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kind {
    pub id: KindRef,
    pub parents: Vec<KindRef>,
    /// Face names this kind adds. Inherited faces are not repeated here.
    pub faces: Vec<String>,
}

impl Kind {
    /// A kind whose body is a rectangular box, offering [`RECT_FACES`].
    pub fn rectangular(id: impl Into<KindRef>) -> Self {
        Self {
            id: id.into(),
            parents: Vec::new(),
            faces: RECT_FACES.iter().map(|s| (*s).to_string()).collect(),
        }
    }
}

/// The kinds a model may use. Membership is by [`KindRef`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Library {
    pub kinds: Vec<Kind>,
}

impl Library {
    pub fn new(kinds: Vec<Kind>) -> Self {
        Self { kinds }
    }

    pub fn get(&self, id: &KindRef) -> Option<&Kind> {
        self.kinds.iter().find(|k| &k.id == id)
    }

    /// `kind` is `ancestor`, or a descendant of it. Reflexive.
    pub fn is_a(&self, kind: &KindRef, ancestor: &KindRef) -> bool {
        if kind == ancestor {
            return true;
        }
        let mut seen = BTreeSet::new();
        self.reaches(kind, ancestor, &mut seen)
    }

    fn reaches(&self, kind: &KindRef, ancestor: &KindRef, seen: &mut BTreeSet<KindRef>) -> bool {
        if !seen.insert(kind.clone()) {
            return false;
        }
        let Some(k) = self.get(kind) else {
            return false;
        };
        for parent in &k.parents {
            if parent == ancestor || self.reaches(parent, ancestor, seen) {
                return true;
            }
        }
        false
    }

    /// Faces this kind offers, its own first, then its parents'. A cycle
    /// contributes each face once.
    pub fn faces(&self, kind: &KindRef) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        self.collect_faces(kind, &mut seen, &mut out);
        out
    }

    fn collect_faces(&self, kind: &KindRef, seen: &mut BTreeSet<KindRef>, out: &mut Vec<String>) {
        if !seen.insert(kind.clone()) {
            return;
        }
        let Some(k) = self.get(kind) else {
            return;
        };
        for face in &k.faces {
            if !out.iter().any(|e| e == face) {
                out.push(face.clone());
            }
        }
        for parent in &k.parents {
            self.collect_faces(parent, seen, out);
        }
    }

    pub fn offers(&self, kind: &KindRef, face: &str) -> bool {
        self.faces(kind).iter().any(|f| f == face)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> Library {
        Library::new(vec![
            Kind::rectangular("box"),
            Kind {
                id: KindRef::new("child"),
                parents: vec![KindRef::new("box")],
                faces: vec!["seam".into()],
            },
            Kind {
                id: KindRef::new("left"),
                parents: vec![KindRef::new("right")],
                faces: vec![],
            },
            Kind {
                id: KindRef::new("right"),
                parents: vec![KindRef::new("left")],
                faces: vec!["mark".into()],
            },
        ])
    }

    #[test]
    fn a_child_is_its_parent_and_inherits_faces() {
        let lib = lib();
        let child = KindRef::new("child");
        let box_k = KindRef::new("box");
        assert!(lib.is_a(&child, &box_k));
        assert!(lib.is_a(&child, &child));
        assert!(!lib.is_a(&box_k, &child));
        let faces = lib.faces(&child);
        assert!(faces.iter().any(|f| f == "seam"));
        assert!(faces.iter().any(|f| f == "top"));
        assert!(lib.offers(&child, "bottom"));
    }

    #[test]
    fn an_is_a_cycle_is_walked_once() {
        let lib = lib();
        let left = KindRef::new("left");
        let right = KindRef::new("right");
        assert!(lib.is_a(&left, &right));
        assert!(lib.is_a(&right, &left));
        assert!(!lib.is_a(&left, &KindRef::new("box")));
        assert_eq!(lib.faces(&left), vec!["mark".to_string()]);
    }
}
